//! The way out: Chromium's finished buffers, handed to the desktop's own compositor as they are.
//!
//! The page is a subsurface on top of the UI's window surface, in each of its windows. While the UI shows something of its
//! own over the page (a menu, the find bar) the page goes beneath the window instead, under a
//! transparent hole the UI leaves; on top is cheaper, as the desktop need not blend the window over
//! every page frame. Page popups (dropdowns, menus) are subsurfaces of the page. A new page frame
//! costs no copy and no UI redraw, and the desktop's display times go back to Chromium.
//!
//! Runs on the compositor thread, over the UI toolkit's own Wayland connection (a surface can only
//! get subsurfaces from the connection that made it), with an event queue of its own.

use super::compositor::{FrameId, State};
use iced::window::Id as WindowId;
use smithay::backend::allocator::{Buffer, dmabuf::Dmabuf};
use smithay::backend::drm::DrmDeviceFd;
use smithay::reexports::calloop::{Interest, LoopHandle, Mode, PostAction, RegistrationToken, generic::Generic};
use smithay::reexports::drm::control::{Device, syncobj};
use smithay::reexports::wayland_server::protocol::{wl_buffer::WlBuffer, wl_shm::Format as ClientFormat};
use smithay::utils::{Logical, Point, Rectangle, Size};
use smithay::wayland::shm::with_buffer_contents;
use std::collections::HashMap;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::time::Duration;
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_output, wl_region, wl_registry, wl_shm, wl_shm_pool, wl_subcompositor, wl_subsurface, wl_surface,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_feedback_v1 as feedback, zwp_linux_dmabuf_v1 as dmabuf_v1,
};
use wayland_protocols::wp::linux_drm_syncobj::v1::client::{
    wp_linux_drm_syncobj_manager_v1 as sync_manager, wp_linux_drm_syncobj_surface_v1 as sync_surface,
    wp_linux_drm_syncobj_timeline_v1 as sync_timeline,
};
use wayland_protocols::wp::presentation_time::client::{wp_presentation, wp_presentation_feedback};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::foreign::zv2::client::{zxdg_exported_v2 as exported, zxdg_exporter_v2 as exporter};

// ---------------------------------------------------------------- what the desktop can show

/// What Chromium must know about the desktop before it starts.
pub struct Info {
    /// The fastest monitor's refresh rate, in millihertz: Chromium paces its frames by it.
    pub refresh_mhz: u32,
    /// The GPU the desktop wants buffers from, and the (fourcc, modifier) pairs it takes.
    pub device: u64,
    pub formats: Vec<(u32, u64)>,
}

#[derive(Default)]
struct Asking {
    refresh: Vec<u32>,
    device: Option<u64>,
    table: Vec<(u32, u64)>,
    picked: Vec<(u32, u64)>,
    done: bool,
}

/// Asks the desktop, over a short connection of our own.
pub fn info() -> Result<Info, String> {
    let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
    let (globals, mut queue) = registry_queue_init::<Asking>(&conn).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    for g in globals.contents().clone_list().iter().filter(|g| g.interface == "wl_output") {
        globals.registry().bind::<wl_output::WlOutput, _, _>(g.name, g.version.min(2), &qh, ());
    }
    let dmabuf: dmabuf_v1::ZwpLinuxDmabufV1 =
        globals.bind(&qh, 4..=4, ()).map_err(|_| "the desktop cannot take GPU buffers (linux-dmabuf 4)")?;
    dmabuf.get_default_feedback(&qh, ());
    let mut asking = Asking::default();
    while !asking.done {
        queue.blocking_dispatch(&mut asking).map_err(|e| e.to_string())?;
    }
    let mut formats = std::mem::take(&mut asking.picked);
    formats.sort_unstable();
    formats.dedup();
    Ok(Info {
        refresh_mhz: asking.refresh.into_iter().max().unwrap_or(60_000),
        device: asking.device.ok_or("the desktop names no GPU")?,
        formats,
    })
}

macro_rules! ignore {
    ($state:ty: $($proxy:ty => $data:ty),* $(,)?) => {$(
        impl Dispatch<$proxy, $data> for $state {
            fn event(_: &mut Self, _: &$proxy, _: <$proxy as Proxy>::Event, _: &$data, _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
ignore!(Asking: wl_registry::WlRegistry => GlobalListContents, dmabuf_v1::ZwpLinuxDmabufV1 => ());

impl Dispatch<wl_output::WlOutput, ()> for Asking {
    fn event(s: &mut Self, _: &wl_output::WlOutput, e: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Mode { flags, refresh, .. } = e
            && flags.into_result().is_ok_and(|f| f.contains(wl_output::Mode::Current))
        {
            s.refresh.push(refresh as u32);
        }
    }
}

impl Dispatch<feedback::ZwpLinuxDmabufFeedbackV1, ()> for Asking {
    fn event(s: &mut Self, _: &feedback::ZwpLinuxDmabufFeedbackV1, e: feedback::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            feedback::Event::FormatTable { fd, size } => {
                use std::os::unix::fs::FileExt;
                // Entries: fourcc (4 bytes), padding (4), modifier (8).
                let mut bytes = vec![0u8; size as usize];
                if std::fs::File::from(fd).read_exact_at(&mut bytes, 0).is_ok() {
                    s.table = bytes
                        .chunks_exact(16)
                        .map(|e| (u32::from_ne_bytes(e[..4].try_into().unwrap()), u64::from_ne_bytes(e[8..].try_into().unwrap())))
                        .collect();
                }
            }
            feedback::Event::MainDevice { device } => s.device = device.try_into().ok().map(u64::from_ne_bytes),
            feedback::Event::TrancheFormats { indices } => {
                let picked = indices.chunks_exact(2).map(|i| u16::from_ne_bytes([i[0], i[1]]) as usize);
                s.picked.extend(picked.filter_map(|i| s.table.get(i)));
            }
            feedback::Event::Done => s.done = true,
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- showing frames

/// One surface on the desktop: the page, or one of its popups.
struct Layer {
    surface: wl_surface::WlSurface,
    subsurface: wl_subsurface::WlSubsurface,
    viewport: Option<wp_viewport::WpViewport>,
    sync: Option<sync_surface::WpLinuxDrmSyncobjSurfaceV1>,
}

impl Drop for Layer {
    fn drop(&mut self) {
        if let Some(s) = &self.sync {
            s.destroy();
        }
        if let Some(v) = &self.viewport {
            v.destroy();
        }
        self.subsurface.destroy();
        self.surface.destroy();
    }
}

/// A buffer of Chromium's, known to the desktop.
struct Known {
    buffer: wl_buffer::WlBuffer,
    /// GPU signals for this buffer alone, so that uses of different buffers can end in any order.
    timeline: Option<Timeline>,
    /// Frames shown from this buffer that the desktop has not released yet.
    uses: Vec<FrameId>,
}

struct Timeline {
    device: DrmDeviceFd,
    handle: syncobj::Handle,
    proxy: sync_timeline::WpLinuxDrmSyncobjTimelineV1,
    point: u64,
}

impl Drop for Timeline {
    fn drop(&mut self) {
        self.proxy.destroy();
        let _ = self.device.destroy_syncobj(self.handle);
    }
}

pub struct Desktop {
    conn: Connection,
    qh: QueueHandle<State>,
    source: RegistrationToken,
    handle: LoopHandle<'static, State>,
    compositor: wl_compositor::WlCompositor,
    subcompositor: wl_subcompositor::WlSubcompositor,
    dmabuf: dmabuf_v1::ZwpLinuxDmabufV1,
    viewporter: Option<wp_viewporter::WpViewporter>,
    presentation: Option<wp_presentation::WpPresentation>,
    sync: Option<(sync_manager::WpLinuxDrmSyncobjManagerV1, DrmDeviceFd)>,
    shm: Option<wl_shm::WlShm>,
    exporter: Option<exporter::ZxdgExporterV2>,
    windows: HashMap<WindowId, UiWindow>,
    known: HashMap<(u64, u64), Known>,
    /// For what is bound later: the clipboard and dragging (`compositor/transfer.rs`).
    globals: GlobalList,
}

/// One of the UI's windows, and the page on it.
/// A picture in plain memory, copied out of a client's buffer.
pub struct Picture {
    pub size: (i32, i32),
    stride: i32,
    format: wl_shm::Format,
    pixels: Vec<u8>,
}

impl Picture {
    pub fn of(buffer: &WlBuffer) -> Option<Self> {
        with_buffer_contents(buffer, |ptr, len, data| {
            let format = match data.format {
                ClientFormat::Argb8888 => wl_shm::Format::Argb8888,
                ClientFormat::Xrgb8888 => wl_shm::Format::Xrgb8888,
                _ => return None,
            };
            let from = usize::try_from(data.offset).ok()?;
            let bytes = usize::try_from(data.stride).ok()?.checked_mul(usize::try_from(data.height).ok()?)?;
            if bytes == 0 || from.checked_add(bytes)? > len {
                return None;
            }
            // SAFETY: the pool's memory, mapped for this call, and the picture lies within it.
            let pixels = unsafe { std::slice::from_raw_parts(ptr.add(from), bytes) }.to_vec();
            Some(Picture { size: (data.width, data.height), stride: data.stride, format, pixels })
        })
        .ok()?
    }
}

struct UiWindow {
    surface: wl_surface::WlSurface,
    /// Dropped before `page`: they are its children.
    popups: HashMap<u64, Layer>,
    /// Where the link under the pointer leads (`label.rs`).
    label: Option<Layer>,
    page: Layer,
    /// Nothing of a page is to be seen in it, from the window's next frame on.
    empty: bool,
    /// Makes the window known to other programs, for dialogs that belong to it.
    exported: Option<exported::ZxdgExportedV2>,
}

impl UiWindow {
    /// Later popups lie above earlier ones, and all of them above the page.
    fn add_popup(&mut self, popup: u64, layer: Layer) {
        if let Some(above) = self.popups.keys().filter(|p| **p > popup).min() {
            layer.subsurface.place_below(&self.popups[above].surface);
        }
        self.popups.insert(popup, layer);
    }
}

impl Drop for UiWindow {
    fn drop(&mut self) {
        if let Some(e) = self.exported.take() {
            e.destroy();
        }
    }
}

/// A frame on its way to the desktop.
pub struct Showing<'a> {
    pub id: FrameId,
    pub key: (u64, u64),
    pub dmabuf: &'a Dmabuf,
    /// What changed since the last frame shown on this layer; `None` for everything.
    pub damage: Option<&'a [Rectangle<i32, Logical>]>,
    /// The page: the size of the page area, which a frame from before a resize may overshoot.
    pub fit: Option<Size<i32, Logical>>,
    /// A popup: its corner on the page.
    pub at: Option<Point<i32, Logical>>,
}

impl Desktop {
    /// Talks to the desktop over the UI's own connection.
    ///
    /// # Safety
    /// `display` must be the UI's live `wl_display`, and stay so until this is closed.
    pub unsafe fn new(display: *mut std::ffi::c_void, device: Option<DrmDeviceFd>, handle: LoopHandle<'static, State>) -> Result<Self, String> {
        // SAFETY: the caller's promise; a foreign display is never closed by us.
        let conn = Connection::from_backend(unsafe { Backend::from_foreign_display(display.cast()) });
        let (globals, queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
        let qh = queue.handle();
        let need = |what: &str| format!("the desktop lacks {what}");
        let compositor: wl_compositor::WlCompositor = globals.bind(&qh, 4..=6, ()).map_err(|_| need("wl_compositor 4"))?;
        let subcompositor: wl_subcompositor::WlSubcompositor =
            globals.bind(&qh, 1..=1, ()).map_err(|_| need("wl_subcompositor"))?;
        let dmabuf = globals.bind(&qh, 4..=4, ()).map_err(|_| need("linux-dmabuf 4"))?;
        let viewporter = globals.bind(&qh, 1..=1, ()).ok();
        let presentation = globals.bind(&qh, 1..=2, ()).ok();
        let sync = globals.bind(&qh, 1..=1, ()).ok().zip(device);
        let source = calloop_wayland_source::WaylandSource::new(conn.clone(), queue)
            .insert(handle.clone())
            .map_err(|e| e.to_string())?;
        Ok(Self {
            shm: globals.bind(&qh, 1..=1, ()).ok(),
            exporter: globals.bind(&qh, 1..=1, ()).ok(),
            conn, qh, source, handle, compositor, subcompositor, dmabuf, viewporter, presentation, sync,
            windows: HashMap::new(),
            known: HashMap::new(),
            globals,
        })
    }

    pub fn globals(&self) -> &GlobalList {
        &self.globals
    }

    pub fn queue(&self) -> &QueueHandle<State> {
        &self.qh
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// Which window of the UI's this surface is.
    pub fn window_at(&self, surface: &wl_surface::WlSurface) -> Option<WindowId> {
        self.windows.iter().find(|(_, w)| w.surface == *surface).map(|(id, _)| *id)
    }

    pub fn surface(&self, id: WindowId) -> Option<&wl_surface::WlSurface> {
        self.windows.get(&id).map(|w| &w.surface)
    }

    /// A surface with no role yet: the picture that follows a drag.
    pub fn new_surface(&self) -> wl_surface::WlSurface {
        self.compositor.create_surface(&self.qh, ())
    }

    /// Shows a picture on a surface of its own, `moved` from where it was before (4 bytes a pixel).
    pub fn picture(&self, surface: &wl_surface::WlSurface, picture: &Picture, moved: (i32, i32)) {
        let Picture { size, stride, format, pixels } = picture;
        let (Some(shm), Ok(file)) = (&self.shm, memory(pixels)) else { return };
        let pool = shm.create_pool(file.as_fd(), pixels.len() as i32, &self.qh, ());
        let buffer = pool.create_buffer(0, size.0, size.1, *stride, *format, &self.qh, ());
        pool.destroy();
        // Since version 5 a move is said on its own.
        if surface.version() >= 5 {
            surface.attach(Some(&buffer), 0, 0);
            surface.offset(moved.0, moved.1);
        } else {
            surface.attach(Some(&buffer), moved.0, moved.1);
        }
        surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        surface.commit();
        let _ = self.conn.flush();
    }

    /// Shows a popup that was drawn in plain memory.
    pub fn show_picture(&mut self, window: WindowId, popup: u64, at: Point<i32, Logical>, picture: &Picture) {
        let Some(win) = self.windows.get_mut(&window) else { return };
        // A surface with a GPU timeline takes nothing but the GPU's buffers.
        if win.popups.get(&popup).is_none_or(|l| l.sync.is_some()) {
            let made = layer(&self.qh, &self.compositor, &self.subcompositor, self.viewporter.as_ref(), None, &win.page.surface);
            win.popups.remove(&popup);
            win.add_popup(popup, made);
        }
        let win = &self.windows[&window];
        win.popups[&popup].subsurface.set_position(at.x, at.y);
        self.picture(&win.popups[&popup].surface, picture, (0, 0));
        // A subsurface's place belongs to its parent's state.
        win.page.surface.commit();
        let _ = self.conn.flush();
    }

    /// Puts pages below one of the UI's windows.
    ///
    /// # Safety
    /// `window` must be that window's live `wl_surface`, on the display this was made with, and stay so
    /// until it is detached.
    pub unsafe fn attach(&mut self, id: WindowId, window: *mut std::ffi::c_void) -> Result<(), String> {
        let qh = &self.qh;
        // SAFETY: the caller's promise.
        let surface = unsafe { ObjectId::from_ptr(wl_surface::WlSurface::interface(), window.cast()) }.map_err(|e| e.to_string())?;
        let surface = wl_surface::WlSurface::from_id(&self.conn, surface).map_err(|e| e.to_string())?;
        let page = layer(qh, &self.compositor, &self.subcompositor, self.viewporter.as_ref(), self.sync.as_ref(), &surface);
        // Pages are opaque: the desktop can skip what lies beneath.
        let all = self.compositor.create_region(qh, ());
        all.add(0, 0, i32::MAX, i32::MAX);
        page.surface.set_opaque_region(Some(&all));
        all.destroy();
        let exported = self.exporter.as_ref().map(|e| e.export_toplevel(&surface, qh, id));
        self.windows.insert(id, UiWindow { surface, popups: HashMap::new(), label: None, page, empty: false, exported });
        let _ = self.conn.flush();
        Ok(())
    }

    /// Takes everything off one window, which may close after this.
    pub fn detach(&mut self, id: WindowId) {
        self.windows.remove(&id);
        let _ = self.conn.flush();
    }

    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    /// Whether this window of the UI's is attached: frames can be shown in it.
    pub fn has(&self, id: WindowId) -> bool {
        self.windows.contains_key(&id)
    }

    /// Where the page area begins in the window. Takes effect with the UI's next frame.
    pub fn place(&self, id: WindowId, x: i32, y: i32) {
        if let Some(w) = self.windows.get(&id) {
            w.page.subsurface.set_position(x, y);
        }
    }

    /// Puts the page beneath the window, or back on top. Takes effect with the UI's next frame.
    pub fn beneath(&self, id: WindowId, beneath: bool) {
        let Some(w) = self.windows.get(&id) else { return };
        if beneath {
            w.page.subsurface.place_below(&w.surface);
        } else {
            w.page.subsurface.place_above(&w.surface);
        }
        let _ = self.conn.flush();
    }

    /// Whether the desktop will report display times.
    pub fn reports_times(&self) -> bool {
        self.presentation.is_some()
    }

    pub fn show(&mut self, window: WindowId, frame: Showing<'_>) -> Result<(), String> {
        let qh = &self.qh;
        let Some(win) = self.windows.get_mut(&window) else { return Err("the window is not attached".into()) };
        let size = frame.dmabuf.size();
        let known = match self.known.entry(frame.key) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let params = self.dmabuf.create_params(qh, ());
                let modifier: u64 = frame.dmabuf.format().modifier.into();
                let planes = frame.dmabuf.handles().zip(frame.dmabuf.offsets().zip(frame.dmabuf.strides()));
                for (i, (fd, (offset, stride))) in planes.enumerate() {
                    params.add(fd, i as u32, offset, stride, (modifier >> 32) as u32, modifier as u32);
                }
                let fourcc = frame.dmabuf.format().code as u32;
                let buffer = params.create_immed(size.w, size.h, fourcc, params::Flags::empty(), qh, frame.key);
                params.destroy();
                let timeline = match &self.sync {
                    Some((manager, device)) => Some(timeline(qh, manager, device).map_err(|e| format!("GPU timeline: {e}"))?),
                    None => None,
                };
                e.insert(Known { buffer, timeline, uses: vec![] })
            }
        };

        let popup = frame.id.popup;
        if popup != 0 && !win.popups.contains_key(&popup) {
            let made = layer(qh, &self.compositor, &self.subcompositor, self.viewporter.as_ref(), self.sync.as_ref(), &win.page.surface);
            win.add_popup(popup, made);
        }
        if popup == 0 && std::mem::take(&mut win.empty) {
            win.page.subsurface.set_desync();
        }
        let layer = if popup == 0 { &win.page } else { &win.popups[&popup] };
        if let Some(at) = frame.at {
            layer.subsurface.set_position(at.x, at.y);
        }
        layer.surface.attach(Some(&known.buffer), 0, 0);
        match frame.damage {
            Some(rects) => rects.iter().for_each(|r| layer.surface.damage_buffer(r.loc.x, r.loc.y, r.size.w, r.size.h)),
            None => layer.surface.damage_buffer(0, 0, i32::MAX, i32::MAX),
        }
        if let (Some(area), Some(viewport)) = (frame.fit, &layer.viewport) {
            let (w, h) = (size.w.min(area.w).max(1), size.h.min(area.h).max(1));
            viewport.set_source(0.0, 0.0, w as f64, h as f64);
            viewport.set_destination(w, h);
        }
        layer.surface.frame(qh, frame.id);
        if let Some(p) = &self.presentation {
            p.feedback(&layer.surface, qh, frame.id);
        }
        known.uses.push(frame.id);
        if let (Some(t), Some(sync)) = (&mut known.timeline, &layer.sync) {
            // Chromium's drawing has finished (its commit waited for that): an acquire point that
            // is signalled already. The release point tells us when the desktop is done.
            let (acquire, release) = (t.point + 1, t.point + 2);
            t.point = release;
            let watch = t
                .device
                .syncobj_timeline_signal(&[t.handle], &[acquire])
                .and_then(|_| eventfd())
                .and_then(|fd| t.device.syncobj_eventfd(t.handle, release, fd.as_fd(), false).map(|_| fd))
                .map_err(|e| format!("GPU signal: {e}"))?;
            sync.set_acquire_point(&t.proxy, (acquire >> 32) as u32, acquire as u32);
            sync.set_release_point(&t.proxy, (release >> 32) as u32, release as u32);
            let (key, id) = (frame.key, frame.id);
            self.handle
                .insert_source(Generic::new(watch, Interest::READ, Mode::OneShot), move |_, _, state| {
                    state.desktop_released(key, Some(id));
                    Ok(PostAction::Remove)
                })
                .map_err(|e| e.to_string())?;
        }
        layer.surface.commit();
        if frame.at.is_some() {
            // A subsurface's place belongs to its parent's state.
            win.page.surface.commit();
        }
        let _ = self.conn.flush();
        Ok(())
    }

    /// The page area changed while the same frame stays: crop it, so it never sticks out.
    pub fn refit(&self, window: WindowId, buffer: Size<i32, Logical>, area: Size<i32, Logical>) {
        if let Some(viewport) = self.windows.get(&window).and_then(|w| w.page.viewport.as_ref()) {
            let (w, h) = (buffer.w.min(area.w).max(1), buffer.h.min(area.h).max(1));
            viewport.set_source(0.0, 0.0, w as f64, h as f64);
            viewport.set_destination(w, h);
            self.windows[&window].page.surface.commit();
            let _ = self.conn.flush();
        }
    }

    /// Shows a label at this place on the window's page, or none any more.
    pub fn label(&mut self, window: WindowId, label: Option<(&super::label::Label, i32, i32)>) {
        let Some(win) = self.windows.get_mut(&window) else { return };
        win.label = None;
        if let (Some((label, x, y)), Some(shm)) = (label, &self.shm) {
            let Ok(file) = memory(&label.pixels) else { return };
            let size = label.pixels.len() as i32;
            let pool = shm.create_pool(file.as_fd(), size, &self.qh, ());
            let buffer = pool.create_buffer(0, label.width, label.height, label.width * 4, wl_shm::Format::Xrgb8888, &self.qh, ());
            pool.destroy();
            let layer = layer(&self.qh, &self.compositor, &self.subcompositor, None, None, &win.page.surface);
            layer.subsurface.set_position(x, y);
            layer.surface.attach(Some(&buffer), 0, 0);
            layer.surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
            layer.surface.commit();
            win.label = Some(layer);
        }
        // A subsurface's place belongs to its parent's state.
        win.page.surface.commit();
        let _ = self.conn.flush();
    }

    /// The window shows something of its own instead of a page. What was shown of the last one would stick out as soon as the
    /// window gets smaller: it goes, but together with the window's next frame, as there is still a hole above it.
    pub fn empty(&mut self, window: WindowId) {
        let Some(win) = self.windows.get_mut(&window).filter(|w| !w.empty) else { return };
        win.empty = true;
        win.page.subsurface.set_sync();
        win.page.surface.attach(None, 0, 0);
        win.page.surface.commit();
        let _ = self.conn.flush();
    }

    /// The page left this window for another: what was shown of it goes, and its buffers with it.
    pub fn clear(&mut self, window: WindowId) {
        let Some(win) = self.windows.get_mut(&window) else { return };
        win.popups.clear();
        win.label = None;
        win.page.surface.attach(None, 0, 0);
        win.page.surface.commit();
        let _ = self.conn.flush();
    }

    /// Puts a popup elsewhere, with the picture it has.
    pub fn move_popup(&self, popup: u64, x: i32, y: i32) {
        if let Some(win) = self.windows.values().find(|w| w.popups.contains_key(&popup)) {
            win.popups[&popup].subsurface.set_position(x, y);
            // A subsurface's place belongs to its parent's state.
            win.page.surface.commit();
            let _ = self.conn.flush();
        }
    }

    pub fn close_popup(&mut self, popup: u64) {
        for win in self.windows.values_mut() {
            win.popups.remove(&popup);
        }
        let _ = self.conn.flush();
    }

    /// The desktop is done with one use of a buffer (or, without GPU signals, with all of them):
    /// which frames that ends.
    pub fn released(&mut self, key: (u64, u64), id: Option<FrameId>) -> Vec<FrameId> {
        let Some(known) = self.known.get_mut(&key) else { return vec![] };
        match id {
            Some(id) => known.uses.iter().position(|u| *u == id).map(|i| known.uses.remove(i)).into_iter().collect(),
            // With GPU signals the plain release event means nothing.
            None if known.timeline.is_some() => vec![],
            None => std::mem::take(&mut known.uses),
        }
    }

    /// Chromium destroyed a buffer.
    pub fn forget(&mut self, key: (u64, u64)) {
        if let Some(known) = self.known.remove(&key) {
            known.buffer.destroy();
        }
    }

    /// Takes everything off the desktop, after the last window has gone; the UI's connection may close after this.
    pub fn close(mut self) {
        self.windows.clear();
        for (_, known) in self.known.drain() {
            known.buffer.destroy();
        }
        if let Some(e) = self.exporter.take() {
            e.destroy();
        }
        self.handle.remove(self.source);
        let _ = self.conn.flush();
    }
}

fn layer(
    qh: &QueueHandle<State>,
    compositor: &wl_compositor::WlCompositor,
    subcompositor: &wl_subcompositor::WlSubcompositor,
    viewporter: Option<&wp_viewporter::WpViewporter>,
    sync: Option<&(sync_manager::WpLinuxDrmSyncobjManagerV1, DrmDeviceFd)>,
    parent: &wl_surface::WlSurface,
) -> Layer {
    let surface = compositor.create_surface(qh, ());
    let subsurface = subcompositor.get_subsurface(&surface, parent, qh, ());
    // Page frames go out at once, not with the parent's next frame.
    subsurface.set_desync();
    let viewport = viewporter.map(|v| v.get_viewport(&surface, qh, ()));
    let sync = sync.map(|(manager, _)| manager.get_surface(&surface, qh, ()));
    // The pointer passes through to the UI's window, which knows what to do with it.
    let nothing = compositor.create_region(qh, ());
    surface.set_input_region(Some(&nothing));
    nothing.destroy();
    Layer { surface, subsurface, viewport, sync }
}

fn timeline(
    qh: &QueueHandle<State>,
    manager: &sync_manager::WpLinuxDrmSyncobjManagerV1,
    device: &DrmDeviceFd,
) -> std::io::Result<Timeline> {
    let handle = device.create_syncobj(false)?;
    let fd = device.syncobj_to_fd(handle, false)?;
    let proxy = manager.import_timeline(fd.as_fd(), qh, ());
    Ok(Timeline { device: device.clone(), handle, proxy, point: 0 })
}

/// Memory to share with the desktop.
fn memory(bytes: &[u8]) -> std::io::Result<OwnedFd> {
    use std::io::Write;
    // SAFETY: a plain syscall; a valid result is a new fd that only we own.
    let fd = unsafe { libc::memfd_create(c"label".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
    file.write_all(bytes)?;
    Ok(file.into())
}

fn eventfd() -> std::io::Result<OwnedFd> {
    // SAFETY: a plain syscall; a valid result is a new fd that only we own.
    unsafe {
        let fd = libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK);
        if fd < 0 { Err(std::io::Error::last_os_error()) } else { Ok(OwnedFd::from_raw_fd(fd)) }
    }
}

ignore!(State:
    wl_shm::WlShm => (), wl_shm_pool::WlShmPool => (),
    wl_registry::WlRegistry => GlobalListContents, wl_compositor::WlCompositor => (), wl_region::WlRegion => (), wl_subcompositor::WlSubcompositor => (),
    wl_subsurface::WlSubsurface => (), wl_surface::WlSurface => (), dmabuf_v1::ZwpLinuxDmabufV1 => (),
    params::ZwpLinuxBufferParamsV1 => (), wp_viewporter::WpViewporter => (), wp_viewport::WpViewport => (),
    wp_presentation::WpPresentation => (), sync_manager::WpLinuxDrmSyncobjManagerV1 => (),
    sync_surface::WpLinuxDrmSyncobjSurfaceV1 => (), sync_timeline::WpLinuxDrmSyncobjTimelineV1 => (),
    exporter::ZxdgExporterV2 => (),
);

impl Dispatch<exported::ZxdgExportedV2, WindowId> for State {
    fn event(s: &mut Self, _: &exported::ZxdgExportedV2, e: exported::Event, id: &WindowId, _: &Connection, _: &QueueHandle<Self>) {
        if let exported::Event::Handle { handle } = e {
            s.exported(*id, format!("wayland:{handle}"));
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, (u64, u64)> for State {
    fn event(s: &mut Self, _: &wl_buffer::WlBuffer, e: wl_buffer::Event, key: &(u64, u64), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = e {
            s.desktop_released(*key, None);
        }
    }
}

/// A label's buffer: used once.
impl Dispatch<wl_buffer::WlBuffer, ()> for State {
    fn event(_: &mut Self, buffer: &wl_buffer::WlBuffer, e: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = e {
            buffer.destroy();
        }
    }
}

impl Dispatch<wl_callback::WlCallback, FrameId> for State {
    fn event(s: &mut Self, _: &wl_callback::WlCallback, e: wl_callback::Event, id: &FrameId, _: &Connection, _: &QueueHandle<Self>) {
        if let wl_callback::Event::Done { .. } = e {
            s.desktop_ready(*id);
        }
    }
}

impl Dispatch<wp_presentation_feedback::WpPresentationFeedback, FrameId> for State {
    fn event(s: &mut Self, _: &wp_presentation_feedback::WpPresentationFeedback, e: wp_presentation_feedback::Event, id: &FrameId, _: &Connection, _: &QueueHandle<Self>) {
        match e {
            wp_presentation_feedback::Event::Presented { tv_sec_hi, tv_sec_lo, tv_nsec, refresh, seq_hi, seq_lo, flags } => {
                let time = Duration::new((tv_sec_hi as u64) << 32 | tv_sec_lo as u64, tv_nsec);
                let seq = (seq_hi as u64) << 32 | seq_lo as u64;
                s.desktop_presented(*id, Some((time, Duration::from_nanos(refresh as u64), seq, flags.into())));
            }
            wp_presentation_feedback::Event::Discarded => s.desktop_presented(*id, None),
            _ => {}
        }
    }
}
