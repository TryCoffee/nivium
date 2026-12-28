//! What goes between pages and other programs: the clipboard, the primary selection (middle-click
//! paste) and dragging.
//!
//! Pages are clients of our compositor; on the desktop we are one client, through the UI's connection.
//! So we stand in for the pages there and for the desktop here: a page's selection is offered on the
//! desktop, the desktop's is offered to the pages, in all their types. A drag from the desktop over one of
//! our windows becomes a drag of our own over its page; a page's drag goes out as a drag of ours on the
//! desktop, its picture with it. A drag from one of our pages to another goes the desktop's way too.
//!
//! Data never passes through here: the reader's end of a pipe goes on to whoever writes, on the other
//! side. Large pictures cost the UI nothing.

use super::super::desktop::{Cut, Picture};
use super::{State, cut_of};
use crate::engine::ViewId;
use iced::window::Id as WindowId;
use smithay::backend::input::{ButtonState, InputTime};
use smithay::input::dnd::{DnDGrab, DndAction, Source, SourceMetadata};
use smithay::input::pointer::{ButtonEvent, Focus, GrabStartData, MotionEvent};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface as PageSurface;
use smithay::utils::{IsAlive, SERIAL_COUNTER};
use smithay::wayland::compositor::{BufferAssignment, SurfaceAttributes, with_states};
use smithay::wayland::selection::SelectionTarget;
use smithay::wayland::viewporter::ViewportCachedState;
use smithay::wayland::selection::data_device::{clear_data_device_selection, request_data_device_client_selection, set_data_device_selection};
use smithay::wayland::selection::primary_selection::{clear_primary_selection, request_primary_client_selection, set_primary_selection};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Mutex;
use wayland_client::globals::GlobalList;
use wayland_client::protocol::wl_data_device_manager::{DndAction as Actions, WlDataDeviceManager};
use wayland_client::protocol::{wl_data_device, wl_data_offer, wl_data_source, wl_keyboard, wl_pointer, wl_seat, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, event_created_child};
use wayland_protocols::xdg::activation::v1::client::{xdg_activation_token_v1 as activation_token, xdg_activation_v1 as activation};
use wayland_protocols::wp::viewporter::client::wp_viewport;
use wayland_protocols::wp::primary_selection::zv1::client::{
    zwp_primary_selection_device_manager_v1 as primary_manager, zwp_primary_selection_device_v1 as primary_device,
    zwp_primary_selection_offer_v1 as primary_offer, zwp_primary_selection_source_v1 as primary_source,
};

/// The left button, which drags.
const LEFT: u32 = 0x110;

/// How Chromium names a dragged link (or picture): UTF-16, its address, a line break, its title. File
/// managers and most other programs want a list of addresses.
const MOZ_URL: &str = "text/x-moz-url";
const URI_LIST: &str = "text/uri-list";

/// Writes the address the page names into the reader's pipe, as a list of one, on a thread of its own:
/// the page writes when it likes.
fn uri_list(source: &dyn Source, fd: OwnedFd) {
    let Ok((mut from, to)) = std::io::pipe() else { return };
    source.send(MOZ_URL, to.into());
    let _ = std::thread::Builder::new().name("drag-link".into()).spawn(move || {
        use std::io::{Read, Write};
        let mut bytes = vec![];
        if (&mut from).take(1 << 20).read_to_end(&mut bytes).is_err() {
            return;
        }
        if let Some(list) = uri_list_of(&bytes) {
            let _ = std::fs::File::from(fd).write_all(list.as_bytes());
        }
    });
}

/// `text/x-moz-url` as `text/uri-list`.
fn uri_list_of(moz_url: &[u8]) -> Option<String> {
    let units: Vec<u16> = moz_url.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    let text = String::from_utf16_lossy(&units);
    text.lines().next().filter(|a| !a.is_empty()).map(|a| format!("{a}\r\n"))
}

/// The desktop's current offer of its clipboard or primary selection, as our pages are offered it.
#[derive(Debug, Clone)]
pub enum Offered {
    Clipboard(wl_data_offer::WlDataOffer),
    Primary(primary_offer::ZwpPrimarySelectionOfferV1),
}

impl Offered {
    /// Has the desktop's owner write the data into the reader's pipe.
    pub fn receive(&self, mime_type: String, fd: OwnedFd) {
        match self {
            Offered::Clipboard(o) => o.receive(mime_type, fd.as_fd()),
            Offered::Primary(o) => o.receive(mime_type, fd.as_fd()),
        }
    }

    fn types(&self) -> Vec<String> {
        let info: Option<&OfferInfo> = match self {
            Offered::Clipboard(o) => o.data(),
            Offered::Primary(o) => o.data(),
        };
        info.map(|i| i.types.lock().unwrap().clone()).unwrap_or_default()
    }

    fn destroy(self) {
        match self {
            Offered::Clipboard(o) => o.destroy(),
            Offered::Primary(o) => o.destroy(),
        }
    }
}

/// What the desktop said of an offer before handing it over.
#[derive(Default)]
pub struct OfferInfo {
    types: Mutex<Vec<String>>,
    actions: Mutex<Option<Actions>>,
}

/// What a source of ours on the desktop stands for.
pub enum Purpose {
    Selection,
    Drag,
}

/// Our side on the desktop.
pub struct Desk {
    conn: Connection,
    qh: QueueHandle<State>,
    manager: WlDataDeviceManager,
    seat: wl_seat::WlSeat,
    device: wl_data_device::WlDataDevice,
    primary: Option<(primary_manager::ZwpPrimarySelectionDeviceManagerV1, primary_device::ZwpPrimarySelectionDeviceV1)>,
    /// For bringing one of our windows to the front, where the desktop allows it.
    activation: Option<activation::XdgActivationV1>,
    /// Ours too: the desktop accepts a selection or a drag only with the serial of input it sent us.
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    /// The latest input's serial, and the latest press's.
    serial: Option<u32>,
    press: Option<u32>,
    /// A page's selections, on the desktop until another program takes it.
    clipboard: Option<wl_data_source::WlDataSource>,
    primary_source: Option<primary_source::ZwpPrimarySelectionSourceV1>,
    /// The desktop's selections, which our pages are offered.
    offered: [Option<Offered>; 2],
    /// A page's drag out on the desktop.
    out: Option<Out>,
    /// A drag from the desktop is over this window of ours.
    arriving: Option<WindowId>,
}

struct Out {
    /// The page's own source.
    source: Box<dyn Source>,
    ours: wl_data_source::WlDataSource,
    /// It offers `text/uri-list` made from the page's `text/x-moz-url`.
    links: bool,
    /// The page's picture of what it drags, and ours of it on the desktop.
    icon: Option<(PageSurface, wl_surface::WlSurface, Option<wp_viewport::WpViewport>)>,
}

impl Desk {
    pub fn new(globals: &GlobalList, qh: &QueueHandle<State>, conn: &Connection) -> Option<Self> {
        let manager: WlDataDeviceManager = globals.bind(qh, 3..=3, ()).ok()?;
        let seat: wl_seat::WlSeat = globals.bind(qh, 1..=7, ()).ok()?;
        let device = manager.get_data_device(&seat, qh, ());
        let primary = globals.bind::<primary_manager::ZwpPrimarySelectionDeviceManagerV1, _, _>(qh, 1..=1, ()).ok().map(|m| {
            let device = m.get_device(&seat, qh, ());
            (m, device)
        });
        let _ = conn.flush();
        Some(Self {
            activation: globals.bind(qh, 1..=1, ()).ok(),
            conn: conn.clone(),
            qh: qh.clone(),
            manager,
            seat,
            device,
            primary,
            keyboard: None,
            pointer: None,
            serial: None,
            press: None,
            clipboard: None,
            primary_source: None,
            offered: [None, None],
            out: None,
            arriving: None,
        })
    }

    /// A key, or the keyboard itself, came to one of our windows.
    pub fn heard(&mut self, serial: u32) {
        self.serial = Some(serial);
    }

    /// A page's selection goes on the desktop.
    fn offer(&mut self, target: SelectionTarget, types: Vec<String>) {
        let Some(serial) = self.serial else { return };
        match target {
            SelectionTarget::Clipboard => {
                let source = self.manager.create_data_source(&self.qh, Purpose::Selection);
                types.into_iter().for_each(|t| source.offer(t));
                self.device.set_selection(Some(&source), serial);
                if let Some(old) = self.clipboard.replace(source) {
                    old.destroy();
                }
            }
            SelectionTarget::Primary => {
                let Some((manager, device)) = &self.primary else { return };
                let source = manager.create_source(&self.qh, ());
                types.into_iter().for_each(|t| source.offer(t));
                device.set_selection(Some(&source), serial);
                if let Some(old) = self.primary_source.replace(source) {
                    old.destroy();
                }
            }
        }
        let _ = self.conn.flush();
    }

    /// Asks the desktop to bring this window to the front, on behalf of the one that has the keyboard
    /// (`from`), if any.
    pub fn activate(&self, target: wl_surface::WlSurface, from: Option<&wl_surface::WlSurface>) {
        let Some(activation) = &self.activation else { return };
        // After a click on a page's notification the desktop has given its leave already.
        if let Some(token) = crate::notify::token() {
            activation.activate(token, &target);
            return self.flush();
        }
        let Some(serial) = self.serial else { return };
        let token = activation.get_activation_token(&self.qh, target);
        token.set_serial(serial, &self.seat);
        if let Some(from) = from {
            token.set_surface(from);
        }
        token.commit();
        let _ = self.conn.flush();
    }

    pub fn flush(&self) {
        let _ = self.conn.flush();
    }

    pub fn is_icon(&self, surface: &PageSurface) -> bool {
        self.out.as_ref().and_then(|o| o.icon.as_ref()).is_some_and(|(page, ..)| page == surface)
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.offered.iter_mut().filter_map(Option::take).for_each(Offered::destroy);
        if let Some(s) = self.clipboard.take() {
            s.destroy();
        }
        if let Some(s) = self.primary_source.take() {
            s.destroy();
        }
        if let Some((manager, device)) = self.primary.take() {
            device.destroy();
            manager.destroy();
        }
        self.device.release();
        if let Some(k) = self.keyboard.take() {
            k.release();
        }
        if let Some(p) = self.pointer.take() {
            p.release();
        }
        if let Some(a) = self.activation.take() {
            a.destroy();
        }
        self.seat.release();
        let _ = self.conn.flush();
    }
}

/// A drag from the desktop, as our pages are offered it.
struct FromDesktop {
    offer: wl_data_offer::WlDataOffer,
    serial: u32,
    conn: Connection,
    metadata: SourceMetadata,
}

impl IsAlive for FromDesktop {
    fn alive(&self) -> bool {
        self.offer.is_alive()
    }
}

impl Source for FromDesktop {
    fn metadata(&self) -> Option<SourceMetadata> {
        Some(self.metadata.clone())
    }

    fn accepted(&self, mime_type: Option<String>) {
        self.offer.accept(self.serial, mime_type);
        let _ = self.conn.flush();
    }

    fn choose_action(&self, action: DndAction) {
        let action = to_desktop(action);
        // Nothing to do there: nothing taken either, so that the desktop shows it.
        if action.is_empty() {
            self.offer.accept(self.serial, None);
        }
        self.offer.set_actions(action, action);
        let _ = self.conn.flush();
    }

    fn send(&self, mime_type: &str, fd: OwnedFd) {
        self.offer.receive(mime_type.to_owned(), fd.as_fd());
        let _ = self.conn.flush();
    }

    fn drop_performed(&self) {}

    fn cancel(&self) {
        self.offer.destroy();
        let _ = self.conn.flush();
    }

    fn finished(&self) {
        self.offer.finish();
        self.offer.destroy();
        let _ = self.conn.flush();
    }
}

fn to_desktop(action: DndAction) -> Actions {
    match action {
        DndAction::Copy => Actions::Copy,
        DndAction::Move => Actions::Move,
        DndAction::Ask => Actions::Ask,
        DndAction::None => Actions::empty(),
    }
}

fn from_desktop(actions: Actions) -> impl Iterator<Item = DndAction> {
    [(Actions::Copy, DndAction::Copy), (Actions::Move, DndAction::Move), (Actions::Ask, DndAction::Ask)]
        .into_iter()
        .filter(move |(a, _)| actions.contains(*a))
        .map(|(_, ours)| ours)
}

impl State {
    /// A page set a selection: other programs get it, too. One that clears its selection leaves the
    /// desktop's as it is.
    pub(super) fn page_selection(&mut self, target: SelectionTarget, types: Vec<String>) {
        if let Some(desk) = &mut self.desk {
            desk.offer(target, types);
        }
    }

    /// The desktop has another selection, or none: so do our pages. Our own coming back is left alone:
    /// the page that made it still has it.
    fn desktop_selection(&mut self, target: SelectionTarget, offered: Option<Offered>) {
        let Some(desk) = &mut self.desk else { return };
        let primary = target == SelectionTarget::Primary;
        let ours = if primary { desk.primary_source.is_some() } else { desk.clipboard.is_some() };
        if let Some(old) = std::mem::replace(&mut desk.offered[primary as usize], offered.clone()) {
            old.destroy();
        }
        if ours {
            return;
        }
        match (offered, primary) {
            (Some(o), false) => set_data_device_selection(&self.dh, &self.seat, o.types(), o),
            (Some(o), true) => set_primary_selection(&self.dh, &self.seat, o.types(), o),
            (None, false) => clear_data_device_selection(&self.dh, &self.seat),
            (None, true) => clear_primary_selection(&self.dh, &self.seat),
        }
    }

    /// A page began to drag: the desktop takes over, so that the drag may leave our window. Whether it did.
    pub(super) fn drag_out<S: Source>(&mut self, source: S, icon: Option<PageSurface>) -> Result<(), S> {
        let window = self.pointed.and_then(|v| self.screen_of(v));
        let (Some(desktop), Some(window)) = (&self.desktop, window) else { return Err(source) };
        let (Some(desk), Some(origin)) = (&mut self.desk, desktop.surface(window)) else { return Err(source) };
        let (Some(serial), Some(metadata)) = (desk.press, source.metadata()) else { return Err(source) };
        let ours = desk.manager.create_data_source(&desk.qh, Purpose::Drag);
        let links = metadata.mime_types.iter().any(|t| t == MOZ_URL) && !metadata.mime_types.iter().any(|t| t == URI_LIST);
        metadata.mime_types.into_iter().chain(links.then(|| URI_LIST.to_owned())).for_each(|t| ours.offer(t));
        ours.set_actions(metadata.dnd_actions.iter().fold(Actions::empty(), |all, a| all | to_desktop(*a)));
        let icon = icon.map(|page| {
            let (ours, viewport) = desktop.new_surface();
            (page, ours, viewport)
        });
        desk.device.start_drag(Some(&ours), origin, icon.as_ref().map(|(_, ours, _)| ours), serial);
        if let Some(old) = desk.out.replace(Out { source: Box::new(source), ours, links, icon }) {
            old.ours.destroy();
            old.source.cancel();
        }
        desk.flush();
        Ok(())
    }

    /// The page drew another picture for its drag.
    pub(super) fn drag_icon(&mut self, surface: &PageSurface) {
        let cut = cut_of(surface);
        // Gecko draws it in the monitor's pixels, too, but leaves the size to GTK, which knows nothing of that.
        let said = with_states(surface, |s| s.cached_state.get::<ViewportCachedState>().current().dst.is_some() || s.cached_state.get::<SurfaceAttributes>().current().buffer_scale > 1);
        let scale = if said { 1.0 } else { self.scale_of(self.pointed) };
        let (buffer, delta, callbacks) = with_states(surface, |s| {
            let mut guard = s.cached_state.get::<SurfaceAttributes>();
            let attrs = guard.current();
            (attrs.buffer.take(), std::mem::take(&mut attrs.buffer_delta), attrs.frame_callbacks.drain(..).collect::<Vec<_>>())
        });
        let now = self.start.elapsed().as_millis() as u32;
        callbacks.into_iter().for_each(|c| c.done(now));
        let Some(BufferAssignment::NewBuffer(buffer)) = buffer else { return };
        let (Some(desktop), Some(Out { icon: Some((_, ours, viewport)), .. })) = (&self.desktop, self.desk.as_ref().and_then(|d| d.out.as_ref())) else {
            buffer.release();
            return;
        };
        let moved = delta.map_or((0, 0), |d| ((d.x as f64 / scale).round() as i32, (d.y as f64 / scale).round() as i32));
        if let Some(picture) = Picture::of(&buffer, |size| if scale == 1.0 { cut(size) } else { Cut::in_pixels(size, scale) }) {
            desktop.picture(ours, viewport.as_ref(), &picture, moved);
        }
        // Copied: the page may draw into it again.
        buffer.release();
    }

    /// The desktop is done with the page's drag, dropped (`true`) or not.
    fn drag_out_ended(&mut self, dropped: bool) {
        let Some(out) = self.desk.as_mut().and_then(|d| d.out.take()) else { return };
        if dropped {
            out.source.finished();
        } else {
            out.source.cancel();
        }
        out.ours.destroy();
        if let Some((_, ours, viewport)) = out.icon {
            viewport.into_iter().for_each(|v| v.destroy());
            ours.destroy();
        }
        // The page's button went up out there, which it never heard.
        if let Some(pointer) = self.seat.get_pointer()
            && self.desk.as_ref().is_none_or(|d| d.arriving.is_none())
        {
            pointer.button(self, &ButtonEvent { serial: SERIAL_COUNTER.next_serial(), time: InputTime::now(), button: LEFT, state: ButtonState::Released });
            pointer.frame(self);
        }
        if let Some(d) = &self.desk {
            d.flush();
        }
    }

    /// Where a point of a window is on the page shown in it, if it is on the page.
    fn page_point(&self, window: WindowId, x: f64, y: f64) -> Option<(ViewId, f64, f64)> {
        let screen = self.screens.get(&window)?;
        let view = screen.view?;
        let (px, py) = (x - screen.place.0 as f64, y - screen.place.1 as f64);
        let (w, h) = self.sizes.get(&view).copied()?;
        (px >= 0.0 && py >= 0.0 && px < w as f64 && py < h as f64).then_some((view, px, py))
    }

    /// The pointer of a drag over a window moves: over its page, or off it.
    fn drag_over(&mut self, window: WindowId, x: f64, y: f64) {
        let Some(pointer) = self.seat.get_pointer() else { return };
        let point = self.page_point(window, x, y);
        let focus = point.and_then(|(view, px, py)| self.under(view, px, py));
        let location = point.map_or((-1.0, -1.0), |(_, px, py)| (px, py));
        pointer.motion(self, focus, &MotionEvent { location: location.into(), serial: SERIAL_COUNTER.next_serial(), time: InputTime::now() });
        pointer.frame(self);
    }

    fn drag_entered(&mut self, serial: u32, surface: &wl_surface::WlSurface, x: f64, y: f64, offer: Option<wl_data_offer::WlDataOffer>) {
        let window = self.desktop.as_ref().and_then(|d| d.window_at(surface));
        let (Some(window), Some(offer), Some(desk), Some(pointer)) = (window, offer, &mut self.desk, self.seat.get_pointer()) else { return };
        let info: Option<&OfferInfo> = offer.data();
        let metadata = SourceMetadata {
            mime_types: info.map(|i| i.types.lock().unwrap().clone()).unwrap_or_default(),
            dnd_actions: info.and_then(|i| *i.actions.lock().unwrap()).map(|a| from_desktop(a).collect()).unwrap_or_default(),
        };
        desk.arriving = Some(window);
        // Nothing taken until a page takes it.
        offer.set_actions(Actions::empty(), Actions::empty());
        let source = FromDesktop { offer, serial, conn: desk.conn.clone(), metadata };
        let start = GrabStartData { focus: None, button: LEFT, location: (-1.0, -1.0).into() };
        let grab = DnDGrab::new_pointer(&self.dh, start, source, self.seat.clone());
        pointer.set_grab(self, grab, SERIAL_COUNTER.next_serial(), Focus::Keep);
        self.drag_over(window, x, y);
    }

    fn drag_moved(&mut self, x: f64, y: f64) {
        if let Some(window) = self.desk.as_ref().and_then(|d| d.arriving) {
            self.drag_over(window, x, y);
        }
    }

    /// The drag left the window: the page under it no longer has it.
    fn drag_left(&mut self) {
        if self.desk.as_mut().and_then(|d| d.arriving.take()).is_some()
            && let Some(pointer) = self.seat.get_pointer()
        {
            pointer.unset_grab(self, SERIAL_COUNTER.next_serial(), InputTime::now());
        }
    }

    /// Dropped: as if the button had gone up over the page.
    fn drag_dropped(&mut self) {
        if self.desk.as_mut().and_then(|d| d.arriving.take()).is_some()
            && let Some(pointer) = self.seat.get_pointer()
        {
            pointer.button(self, &ButtonEvent { serial: SERIAL_COUNTER.next_serial(), time: InputTime::now(), button: LEFT, state: ButtonState::Released });
            pointer.frame(self);
        }
    }
}

// ---------------------------------------------------------------- the desktop's events

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(s: &mut Self, seat: &wl_seat::WlSeat, e: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        let (wl_seat::Event::Capabilities { capabilities: WEnum::Value(c) }, Some(desk)) = (e, &mut s.desk) else { return };
        if c.contains(wl_seat::Capability::Keyboard) && desk.keyboard.is_none() {
            desk.keyboard = Some(seat.get_keyboard(qh, ()));
        }
        if c.contains(wl_seat::Capability::Pointer) && desk.pointer.is_none() {
            desk.pointer = Some(seat.get_pointer(qh, ()));
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(s: &mut Self, _: &wl_pointer::WlPointer, e: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let Some(desk) = &mut s.desk else { return };
        match e {
            wl_pointer::Event::Enter { serial, .. } => desk.serial = Some(serial),
            wl_pointer::Event::Button { serial, state: WEnum::Value(wl_pointer::ButtonState::Pressed), .. } => {
                (desk.serial, desk.press) = (Some(serial), Some(serial));
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_data_device::WlDataDevice, ()> for State {
    fn event(s: &mut Self, _: &wl_data_device::WlDataDevice, e: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            wl_data_device::Event::Selection { id } => s.desktop_selection(SelectionTarget::Clipboard, id.map(Offered::Clipboard)),
            wl_data_device::Event::Enter { serial, surface, x, y, id } => s.drag_entered(serial, &surface, x, y, id),
            wl_data_device::Event::Motion { x, y, .. } => s.drag_moved(x, y),
            wl_data_device::Event::Leave => s.drag_left(),
            wl_data_device::Event::Drop => s.drag_dropped(),
            _ => {}
        }
    }

    event_created_child!(State, wl_data_device::WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (wl_data_offer::WlDataOffer, OfferInfo::default()),
    ]);
}

impl Dispatch<wl_data_offer::WlDataOffer, OfferInfo> for State {
    fn event(_: &mut Self, _: &wl_data_offer::WlDataOffer, e: wl_data_offer::Event, info: &OfferInfo, _: &Connection, _: &QueueHandle<Self>) {
        match e {
            wl_data_offer::Event::Offer { mime_type } => info.types.lock().unwrap().push(mime_type),
            wl_data_offer::Event::SourceActions { source_actions: WEnum::Value(a) } => *info.actions.lock().unwrap() = Some(a),
            _ => {}
        }
    }
}

impl Dispatch<wl_data_source::WlDataSource, Purpose> for State {
    fn event(s: &mut Self, source: &wl_data_source::WlDataSource, e: wl_data_source::Event, purpose: &Purpose, _: &Connection, _: &QueueHandle<Self>) {
        match (purpose, e) {
            (Purpose::Selection, wl_data_source::Event::Send { mime_type, fd }) => {
                let _ = request_data_device_client_selection(&s.seat, mime_type, fd);
            }
            (Purpose::Selection, wl_data_source::Event::Cancelled) => {
                if let Some(desk) = &mut s.desk
                    && desk.clipboard.as_ref() == Some(source)
                {
                    desk.clipboard = None;
                }
                source.destroy();
            }
            (Purpose::Drag, wl_data_source::Event::Send { mime_type, fd }) => {
                match s.desk.as_ref().and_then(|d| d.out.as_ref()).filter(|o| o.ours == *source) {
                    Some(out) if out.links && mime_type == URI_LIST => uri_list(&*out.source, fd),
                    Some(out) => out.source.send(&mime_type, fd),
                    None => {}
                }
            }
            (Purpose::Drag, wl_data_source::Event::Action { dnd_action: WEnum::Value(a) }) => {
                if let Some(out) = s.desk.as_ref().and_then(|d| d.out.as_ref()).filter(|o| o.ours == *source) {
                    out.source.choose_action(from_desktop(a).next().unwrap_or(DndAction::None));
                }
            }
            (Purpose::Drag, wl_data_source::Event::DndDropPerformed) => {
                if let Some(out) = s.desk.as_ref().and_then(|d| d.out.as_ref()).filter(|o| o.ours == *source) {
                    out.source.drop_performed();
                }
            }
            (Purpose::Drag, wl_data_source::Event::DndFinished) => s.drag_out_ended(true),
            (Purpose::Drag, wl_data_source::Event::Cancelled) => s.drag_out_ended(false),
            _ => {}
        }
    }
}

impl Dispatch<primary_device::ZwpPrimarySelectionDeviceV1, ()> for State {
    fn event(s: &mut Self, _: &primary_device::ZwpPrimarySelectionDeviceV1, e: primary_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let primary_device::Event::Selection { id } = e {
            s.desktop_selection(SelectionTarget::Primary, id.map(Offered::Primary));
        }
    }

    event_created_child!(State, primary_device::ZwpPrimarySelectionDeviceV1, [
        primary_device::EVT_DATA_OFFER_OPCODE => (primary_offer::ZwpPrimarySelectionOfferV1, OfferInfo::default()),
    ]);
}

impl Dispatch<primary_offer::ZwpPrimarySelectionOfferV1, OfferInfo> for State {
    fn event(_: &mut Self, _: &primary_offer::ZwpPrimarySelectionOfferV1, e: primary_offer::Event, info: &OfferInfo, _: &Connection, _: &QueueHandle<Self>) {
        if let primary_offer::Event::Offer { mime_type } = e {
            info.types.lock().unwrap().push(mime_type);
        }
    }
}

impl Dispatch<primary_source::ZwpPrimarySelectionSourceV1, ()> for State {
    fn event(s: &mut Self, source: &primary_source::ZwpPrimarySelectionSourceV1, e: primary_source::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            primary_source::Event::Send { mime_type, fd } => {
                let _ = request_primary_client_selection(&s.seat, mime_type, fd);
            }
            primary_source::Event::Cancelled => {
                if let Some(desk) = &mut s.desk
                    && desk.primary_source.as_ref() == Some(source)
                {
                    desk.primary_source = None;
                }
                source.destroy();
            }
            _ => {}
        }
    }
}

/// The token for bringing a window to the front: it is used at once.
impl Dispatch<activation_token::XdgActivationTokenV1, wl_surface::WlSurface> for State {
    fn event(s: &mut Self, token: &activation_token::XdgActivationTokenV1, e: activation_token::Event, target: &wl_surface::WlSurface, _: &Connection, _: &QueueHandle<Self>) {
        if let (activation_token::Event::Done { token: done }, Some(desk)) = (e, &s.desk) {
            if let Some(activation) = &desk.activation {
                activation.activate(done, target);
            }
            token.destroy();
            desk.flush();
        }
    }
}

impl Dispatch<activation::XdgActivationV1, ()> for State {
    fn event(_: &mut Self, _: &activation::XdgActivationV1, _: activation::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlDataDeviceManager, ()> for State {
    fn event(_: &mut Self, _: &WlDataDeviceManager, _: <WlDataDeviceManager as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<primary_manager::ZwpPrimarySelectionDeviceManagerV1, ()> for State {
    fn event(_: &mut Self, _: &primary_manager::ZwpPrimarySelectionDeviceManagerV1, _: primary_manager::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

#[cfg(test)]
mod tests {
    #[test]
    fn links_for_file_managers() {
        let moz: Vec<u8> = "https://example.com/a.png\nA picture".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(super::uri_list_of(&moz).as_deref(), Some("https://example.com/a.png\r\n"));
        assert_eq!(super::uri_list_of(&[]), None);
    }
}
