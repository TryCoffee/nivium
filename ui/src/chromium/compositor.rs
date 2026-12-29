//! Our own small Wayland compositor, on its own thread. Chromium (a program beside this one, Ozone Wayland)
//! connects to it instead of the desktop: each tab is one Chromium window (an xdg_toplevel whose
//! app id is "browser-view-N"). Committed DMA-BUFs go on to the desktop (`desktop.rs`), each window of the
//! UI's showing one page; input from the UI goes back through our own seat.

use super::desktop::{Cut, Desktop, Grid, Info, Picture, Showing};
use crate::engine::{Event, ViewId};
use iced::futures::channel::mpsc;
use iced::mouse::Interaction;
use iced::window::Id as WindowId;
use smithay::backend::allocator::{Buffer, Format, Fourcc, Modifier, dmabuf::Dmabuf};
use smithay::backend::drm::DrmDeviceFd;
use smithay::input::keyboard::{FilterResult, Keycode};
use smithay::input::dnd::{DnDGrab, DndGrabHandler, GrabType, Source};
use smithay::input::pointer::{AxisFrame, ButtonEvent, CursorIcon, CursorImageStatus, Focus, MotionEvent};
use smithay::input::{Seat, SeatHandler, SeatState};
use smithay::output::{Mode as OutputMode, Output, PhysicalProperties, Scale, Subpixel};
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::calloop::{EventLoop, Interest, LoopHandle, Mode, PostAction, channel, generic::Generic};
use smithay::reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel;
use smithay::reexports::wayland_server::backend::{ClientData, ClientId, DisconnectReason};
use smithay::reexports::wayland_server::protocol::{wl_buffer::WlBuffer, wl_callback::WlCallback, wl_seat, wl_surface::WlSurface};
use smithay::reexports::wayland_server::{Client, Display, DisplayHandle, Resource};
use smithay::utils::{Buffer as Pixels, DeviceFd, Logical, Point, Rectangle, SERIAL_COUNTER, Serial, Size, Transform};
use smithay::wayland::buffer::BufferHandler;
use smithay::wayland::compositor::{
    BufferAssignment, CompositorClientState, Damage, CompositorHandler, CompositorState, SubsurfaceCachedState, SurfaceAttributes, add_blocker,
    add_pre_commit_hook, get_parent, with_states,
};
use smithay::wayland::cursor_shape::CursorShapeManagerState;
use smithay::wayland::dmabuf::{DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier, get_dmabuf};
use smithay::wayland::drm_syncobj::{
    DrmSyncPoint, DrmSyncobjCachedState, DrmSyncobjHandler, DrmSyncobjState, supports_syncobj_eventfd,
};
use smithay::wayland::fractional_scale::{FractionalScaleHandler, FractionalScaleManagerState, with_fractional_scale};
use smithay::wayland::output::OutputHandler;
use smithay::wayland::presentation::{PresentationFeedbackCachedState, PresentationFeedbackCallback, PresentationState, Refresh};
use smithay::wayland::selection::data_device::{DataDeviceHandler, DataDeviceState, WaylandDndGrabHandler, set_data_device_focus};
use smithay::wayland::selection::primary_selection::{PrimarySelectionHandler, PrimarySelectionState, set_primary_focus};
use smithay::wayland::selection::{SelectionHandler, SelectionSource, SelectionTarget};
use smithay::wayland::shell::xdg::{
    PopupSurface, PositionerState, SurfaceCachedState, ToplevelSurface, XdgShellHandler, XdgShellState, XdgToplevelSurfaceData,
};
use smithay::wayland::shm::{ShmHandler, ShmState};
use smithay::wayland::socket::ListeningSocketSource;
use smithay::wayland::viewporter::{ViewportCachedState, ViewporterState};
use std::collections::{BTreeMap, HashMap};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod keyboard;
mod transfer;

/// What the rest of the engine asks of the compositor.
pub enum ToCompositor {
    /// Page size of a view, in the window's own units, as everything here is but the pixels of pictures.
    Size(ViewId, u32, u32),
    Motion(ViewId, f64, f64),
    Button(ViewId, u32, bool),
    /// Scroll on whichever page the pointer is over (a Motion comes first).
    Wheel(f64, f64),
    Leave,
    Key(ViewId, u32, bool),
    /// The view on screen in this window of the UI's now. It gets the keyboard if the window has it.
    Shown(WindowId, ViewId),
    /// Takes the keyboard from the view, if it has it, and gives it back.
    Refocus(ViewId),
    /// The view is no longer on screen: without the keyboard, until it is again.
    Hidden(ViewId),
    /// The window of a page out of sight may be tiny until it is shown: its engine then gives back what it has drawn. The
    /// last picture stays here, and is on screen until the first new one.
    Small(ViewId),
    /// A page shown again has drawn itself (`Window::held`).
    Whole(ViewId),
    /// The desktop gave this window of the UI's the keyboard.
    Focus(WindowId),
    /// This window has something to ask: to the front with it, if the desktop allows.
    Activate(WindowId),
    /// A page window for `view` is about to be made. Chromium creates them one at a time, in the
    /// order asked, and does not pass our app id on, so windows are matched in that order.
    Expect(ViewId),
    /// Chromium's program has ended: none of the windows expected of it will come.
    ChromiumGone,
    /// A window of the UI's exists: its `wl_display` and `wl_surface`.
    Attach(WindowId, usize, usize),
    /// Where the page area begins in the window.
    Place(WindowId, i32, i32),
    /// The scale of the monitor a window is on: its pages are drawn in that many pixels for each unit.
    Scale(WindowId, f64),
    /// The next bubble of this page is an extension's popup: it goes under the toolbar's buttons.
    Corner(ViewId),
    /// Chromium is about to open the developer tools of this page. Its windows do not say what they are.
    DevTools(ViewId),
    /// Where the link under the pointer leads; `None`: there is none.
    Label(ViewId, Option<super::label::Label>),
    /// The window's own picture shows in the page area (or no longer does). Answered once the
    /// request is on its way, so that it precedes the UI's next frame.
    Beneath(WindowId, bool, std::sync::mpsc::Sender<()>),
    /// Whether a page is on screen in this window at all, or one of the browser's own. Answered like `Beneath`.
    Page(WindowId, bool, std::sync::mpsc::Sender<()>),
    /// The window is about to go: leave it alone, then answer.
    Detach(WindowId, std::sync::mpsc::Sender<()>),
    /// Close the page's dropdowns and menus.
    Dismiss(ViewId),
    Forget(ViewId),
    Quit,
}

pub use crate::remote::protocol::APP_ID_PREFIX;

/// The process that is Chromium.
pub static CHROMIUM: AtomicU32 = AtomicU32::new(0);

/// The pages that show an extension's popup now: its button closes it again (see `Chromium::send`).
pub static EXTENSION_POPUPS: Mutex<Vec<ViewId>> = Mutex::new(Vec::new());

/// The scale each page is drawn at, for others who draw something over it.
static SCALES: Mutex<BTreeMap<u64, f64>> = Mutex::new(BTreeMap::new());

/// The width and height of a window that nobody sees (`ToCompositor::Small`). In Gecko's layer, too (`view.sys.mjs`).
const SMALL: i32 = 64;

pub fn scale(view: ViewId) -> f64 {
    SCALES.lock().unwrap().get(&view.0).copied().unwrap_or(1.0)
}

/// One frame of a page (`popup` 0) or of one of its popups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameId {
    pub view: ViewId,
    pub popup: u64,
    pub frame: u64,
}

/// What a window of the UI's shows, and how: kept for when it is attached.
struct Screen {
    view: Option<ViewId>,
    /// Where the page area begins.
    place: (i32, i32),
    /// See `ToCompositor::Scale`.
    scale: Option<f64>,
    beneath: bool,
    /// The view was told that it is not on screen.
    away: bool,
    /// One of the browser's own pages is on screen in its place.
    ours: bool,
}

impl Default for Screen {
    fn default() -> Self {
        Self { view: None, place: (0, 0), scale: None, beneath: true, away: false, ours: false }
    }
}

struct Window {
    toplevel: ToplevelSurface,
    /// A helper's page may be on a surface of its own that lies over the window (Ladybird's is);
    /// what the window itself draws is then nothing to show.
    page: Option<WlSurface>,
    /// The size of page the UI was last told is showing.
    painted: Option<(i32, i32)>,
    /// See `State::pace`.
    answered: Option<Instant>,
    /// See `ToCompositor::Small`.
    small: bool,
    /// Its engine says when the page has drawn itself (`ToCompositor::Whole`): Gecko does.
    tells: bool,
    held: Option<Held>,
    layer: Layer,
    /// Dropdowns, menus, tooltips; later ones lie on top.
    popups: Vec<PagePopup>,
}

/// Gecko draws nothing of a page out of sight: its window is blank from the moment it is hidden until the page has drawn
/// itself anew. The picture from before stays the one to show until then, or for `HOLD` at most.
struct Held {
    /// Since when it is shown again; nothing: out of sight.
    since: Option<Instant>,
    /// The newest frame that came since.
    next: Option<InFlight>,
}

const HOLD: Duration = Duration::from_millis(400);

/// The frames of one surface.
struct Layer {
    /// The latest frame, kept to show it again after a tab switch, and older ones the desktop
    /// still holds.
    inflight: Vec<InFlight>,
    next_frame: u64,
    /// What changed since the last frame that was shown.
    damage: Vec<Rectangle<i32, Pixels>>,
    /// The latest picture, if it was drawn in plain memory: Gecko draws its menus so.
    picture: Option<Picture>,
}

impl Layer {
    fn new() -> Self {
        Self { inflight: vec![], next_frame: 1, damage: vec![], picture: None }
    }

    /// Gives back every frame but the latest that the desktop does not hold.
    /// Returns which of them the engine has destroyed since: nobody else tells the desktop that those are gone.
    #[must_use]
    fn retire(&mut self, now: u32) -> Vec<(u64, u64)> {
        let latest = self.next_frame - 1;
        let mut gone = vec![];
        self.inflight.retain_mut(|f| {
            if f.id == latest || f.uses > 0 {
                return true;
            }
            f.callbacks.drain(..).for_each(|c| c.done(now));
            f.feedback.drain(..).for_each(|f| f.discarded());
            give_back(&f.buffer, &f.release);
            if !f.buffer.is_alive() {
                gone.push(f.key);
            }
            false
        });
        gone
    }
}

/// What Chromium made something over the page from.
enum Shell {
    Popup(PopupSurface),
    /// A subsurface of the window: extensions' popups, and questions of Chromium's own. `corner`: it
    /// hangs in the page's top right corner, whatever place it asks for.
    Bubble { surface: WlSurface, corner: bool },
    /// A window of its own, that belongs to the page's: "Add this extension?" and the like. In the
    /// middle, and it has the keyboard.
    Dialog(ToplevelSurface),
}

impl Shell {
    fn wl_surface(&self) -> &WlSurface {
        match self {
            Shell::Popup(p) => p.wl_surface(),
            Shell::Bubble { surface, .. } => surface,
            Shell::Dialog(d) => d.wl_surface(),
        }
    }
}

struct PagePopup {
    id: u64,
    surface: Shell,
    layer: Layer,
    /// Where the surface's top left corner lies on the page, and its size.
    place: Rectangle<i32, Logical>,
    /// It asked for the keyboard (menus do).
    grabbed: bool,
    /// Where the user, or we, put a dialog; else it is in the middle.
    put: Option<Point<i32, Logical>>,
}

/// A dialog (the developer tools, say) the user moves or resizes by its frame.
struct Dragged {
    view: ViewId,
    popup: u64,
    /// Where the pointer and the dialog (without its shadow) were at first.
    from: Point<f64, Logical>,
    place: Rectangle<i32, Logical>,
    /// The edges pulled (left, top, right, bottom); none: it is moved.
    edges: [bool; 4],
}

struct InFlight {
    id: u64,
    buffer: WlBuffer,
    dmabuf: Dmabuf,
    cut: Cut,
    key: (u64, u64),
    /// Times shown on the desktop and not released yet.
    uses: u32,
    /// Signalled when we are done with the buffer (explicit sync); else the buffer is released.
    release: Option<DrmSyncPoint>,
    callbacks: Vec<WlCallback>,
    feedback: Vec<PresentationFeedbackCallback>,
}


pub struct State {
    dh: DisplayHandle,
    compositor: CompositorState,
    xdg: XdgShellState,
    shm: ShmState,
    seat_state: SeatState<State>,
    seat: Seat<State>,
    dmabuf: DmabufState,
    _dmabuf_global: DmabufGlobal,
    _presentation: PresentationState,
    output: Output,
    refresh: Duration,
    device: Option<DrmDeviceFd>,
    desktop: Option<Desktop>,
    /// The UI's windows.
    screens: HashMap<WindowId, Screen>,
    /// The window each page was shown in last.
    homes: HashMap<ViewId, WindowId>,
    grid: Grid,
    /// The scale all monitors have, until a window knows its own.
    likely: f64,
    /// The offer to draw at the monitor's scale, if the desktop can take that.
    _scales: Option<(ViewporterState, FractionalScaleManagerState)>,
    /// The one the desktop gave the keyboard, and how other programs may refer to each (for dialogs that
    /// belong to it).
    focused: Option<WindowId>,
    handles: HashMap<WindowId, String>,
    /// See `ToCompositor::Corner`.
    corner: Option<(ViewId, Instant)>,
    /// See `ToCompositor::DevTools`.
    tools_coming: Option<(ViewId, Instant)>,
    /// Chromium's requests for display times, by the frame they ask about.
    awaiting: HashMap<FrameId, Vec<PresentationFeedbackCallback>>,
    /// Windows by view, once their app id has told us which view they are.
    windows: HashMap<ViewId, Window>,
    /// Toplevels whose view we do not know yet.
    unmapped: Vec<ToplevelSurface>,
    /// Toplevels that Chromium made, not matched yet.
    ours: Vec<smithay::reexports::wayland_server::backend::ObjectId>,
    /// Views whose window is on its way, oldest first.
    expected: std::collections::VecDeque<ViewId>,
    sizes: HashMap<ViewId, (i32, i32)>,
    /// The page with the keyboard, and the one the pointer was on last.
    active: Option<ViewId>,
    pointed: Option<ViewId>,
    next_popup: u64,
    dragged: Option<Dragged>,
    data_device: DataDeviceState,
    primary: PrimarySelectionState,
    /// Our side of the clipboard and of dragging on the desktop, while a window of the UI's is there.
    desk: Option<transfer::Desk>,
    /// The desktop's keyboard layout and lock keys.
    desktops: keyboard::Desktops,
    _cursor_shape: CursorShapeManagerState,
    /// Explicit sync (linux-drm-syncobj): the GPU tells us when the client's drawing is done.
    /// Without it a frame can be copied before it is drawn (seen on NVIDIA: a black page).
    syncobj: Option<DrmSyncobjState>,
    handle: LoopHandle<'static, State>,
    events: Arc<Mutex<Option<mpsc::UnboundedSender<(ViewId, Event)>>>>,
    start: Instant,
    quit: bool,
}

#[derive(Default)]
struct ClientState {
    compositor: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

fn identity(fd: std::os::fd::BorrowedFd<'_>) -> Option<(u64, u64)> {
    let mut st = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: fstat on a valid borrowed fd into our own buffer.
    (unsafe { libc::fstat(fd.as_raw_fd(), st.as_mut_ptr()) } == 0).then(|| {
        let st = unsafe { st.assume_init() };
        (st.st_dev, st.st_ino)
    })
}

/// Gives a buffer back to the client: we are done with it, or will not show it.
fn give_back(buffer: &WlBuffer, release: &Option<DrmSyncPoint>) {
    match release {
        Some(point) => {
            let _ = point.signal();
        }
        None => buffer.release(),
    }
}

fn view_of(surface: &WlSurface) -> Option<ViewId> {
    with_states(surface, |s| {
        let data = s.data_map.get::<XdgToplevelSurfaceData>()?.lock().unwrap();
        data.app_id.as_deref()?.strip_prefix(APP_ID_PREFIX)?.parse().ok().map(ViewId)
    })
}

impl State {
    fn send(&self, view: ViewId, event: Event) {
        if let Some(tx) = self.events.lock().unwrap().as_ref() {
            let _ = tx.unbounded_send((view, event));
        }
    }

    fn configure(&self, toplevel: &ToplevelSurface, view: ViewId) {
        let small = self.windows.get(&view).is_some_and(|w| w.small);
        let size = if small { (SMALL, SMALL) } else { self.sizes.get(&view).copied().unwrap_or((1280, 800)) };
        toplevel.with_pending_state(|s| {
            s.size = Some(size.into());
            s.states.set(xdg_toplevel::State::Activated);
            s.states.set(xdg_toplevel::State::Maximized);
        });
    }

    /// The scale to draw a page at: that of the window it is in, or for one never shown of the window in use.
    fn scale_of(&self, view: Option<ViewId>) -> f64 {
        let known = |w: &WindowId| self.screens.get(w).and_then(|s| s.scale);
        let home = view.and_then(|v| self.homes.get(&v)).and_then(known);
        home.or_else(|| self.focused.as_ref().and_then(known)).or_else(|| self.screens.values().find_map(|s| s.scale)).unwrap_or(self.likely)
    }

    /// Tells a page's client the scale it is to draw at, for the page and all that lies on it.
    fn rescale(&self, view: ViewId) {
        let Some(win) = self.windows.get(&view) else { return };
        let scale = self.scale_of(Some(view));
        SCALES.lock().unwrap().insert(view.0, scale);
        let popups = win.popups.iter().map(|p| p.surface.wl_surface());
        [win.toplevel.wl_surface()].into_iter().chain(&win.page).chain(popups).for_each(|s| tell_scale(s, scale));
    }

    fn map(&mut self, view: ViewId, toplevel: ToplevelSurface) {
        self.output.enter(toplevel.wl_surface());
        self.configure(&toplevel, view);
        // It was answered before we knew whose it is, without a size: the page would keep one of its own.
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
        self.windows.insert(view, Window { toplevel, page: None, painted: None, answered: None, small: false, tells: false, held: None, layer: Layer::new(), popups: vec![] });
        self.rescale(view);
        if self.active == Some(view) || (self.active.is_none() && self.screens.values().any(|s| s.view == Some(view) && !s.away)) {
            self.active = Some(view);
            self.focus();
        }
    }

    /// See `Held`.
    fn hold(&mut self, view: ViewId, shown: bool) {
        let since = shown.then(Instant::now);
        let Some(win) = self.windows.get_mut(&view).filter(|w| w.tells && !w.layer.inflight.is_empty()) else { return };
        if let Some(frame) = win.held.replace(Held { since, next: None }).and_then(|h| h.next) {
            self.set_aside(view, frame);
        }
        if shown {
            let _ = self.handle.insert_source(Timer::from_duration(HOLD), move |_, _, state: &mut State| {
                if state.windows.get(&view).and_then(|w| w.held.as_ref()).is_some_and(|h| h.since == since) {
                    state.whole(view);
                }
                TimeoutAction::Drop
            });
        }
    }

    /// The page has drawn itself: its newest frame takes the place of the last picture.
    fn whole(&mut self, view: ViewId) {
        // (It may have been hidden again in the meantime.)
        let Some(win) = self.windows.get_mut(&view).filter(|w| w.held.as_ref().is_some_and(|h| h.since.is_some())) else { return };
        let Some(mut frame) = win.held.take().and_then(|h| h.next) else { return };
        frame.id = win.layer.next_frame;
        win.layer.next_frame += 1;
        win.layer.damage.clear();
        win.layer.inflight.push(frame);
        let gone = win.layer.retire(self.start.elapsed().as_millis() as u32);
        self.forget(gone);
        self.show(view, 0, true);
    }

    /// Gives back a frame that is not to be shown.
    fn set_aside(&mut self, view: ViewId, frame: InFlight) {
        give_back(&frame.buffer, &frame.release);
        frame.feedback.into_iter().for_each(|f| f.discarded());
        self.pace(view, frame.callbacks);
        if !frame.buffer.is_alive() {
            self.forget(vec![frame.key]);
        }
    }

    /// See `ToCompositor::Small`.
    fn resize(&mut self, view: ViewId, small: bool) {
        if let Some(win) = self.windows.get_mut(&view).filter(|w| w.small != small) {
            win.small = small;
            let win = &self.windows[&view];
            self.configure(&win.toplevel, view);
            win.toplevel.send_pending_configure();
        }
    }

    /// Gives the keyboard to the page on screen, or to the menu it has open.
    fn focus(&mut self) {
        let surface = self.active.and_then(|v| self.windows.get(&v)).map(|w| {
            let menu = w.popups.iter().rev().find(|p| p.grabbed);
            menu.map_or(w.toplevel.wl_surface(), |p| p.surface.wl_surface()).clone()
        });
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, surface, SERIAL_COUNTER.next_serial());
        }
    }

    fn handle(&mut self, message: ToCompositor) {
        let serial = SERIAL_COUNTER.next_serial();
        let time = smithay::backend::input::InputTime::now();
        match message {
            ToCompositor::Size(view, w, h) => {
                self.sizes.insert(view, (w as i32, h as i32));
                if let Some(win) = self.windows.get(&view) {
                    self.configure(&win.toplevel, view);
                    win.toplevel.send_pending_configure();
                    // Until Chromium has drawn the new size, the old frame must not stick out.
                    if let (Some(window), Some(desktop), Some(latest)) = (self.screen_of(view), &self.desktop, win.layer.inflight.last()) {
                        desktop.refit(window, latest.cut.within((w as i32, h as i32).into()).on_grid(self.screens[&window].place.into(), scale(view), self.grid));
                    }
                }
            }
            ToCompositor::Motion(view, x, y) => {
                if self.dragged.is_some() {
                    return self.drag((x, y).into());
                }
                self.pointed = Some(view);
                let Some(pointer) = self.seat.get_pointer() else { return };
                let focus = self.under(view, x, y);
                pointer.motion(self, focus, &MotionEvent { location: (x, y).into(), serial, time });
                pointer.frame(self);
            }
            ToCompositor::Leave => {
                let Some(pointer) = self.seat.get_pointer() else { return };
                pointer.motion(self, None, &MotionEvent { location: (-1.0, -1.0).into(), serial, time });
                pointer.frame(self);
            }
            ToCompositor::Button(view, button, pressed) => {
                let Some(pointer) = self.seat.get_pointer() else { return };
                if pressed && self.active != Some(view) {
                    self.active = Some(view);
                    self.focus();
                }
                use smithay::backend::input::ButtonState;
                self.dragged = None;
                let state = if pressed { ButtonState::Pressed } else { ButtonState::Released };
                pointer.button(self, &ButtonEvent { serial, time, button, state });
                pointer.frame(self);
            }
            ToCompositor::Wheel(dx, dy) => {
                let Some(pointer) = self.seat.get_pointer() else { return };
                use smithay::backend::input::{Axis, AxisSource};
                let mut frame = AxisFrame::new(time).source(AxisSource::Wheel);
                if dy != 0.0 {
                    frame = frame.value(Axis::Vertical, -dy).v120(Axis::Vertical, (-dy / 40.0 * 120.0) as i32);
                }
                if dx != 0.0 {
                    frame = frame.value(Axis::Horizontal, -dx).v120(Axis::Horizontal, (-dx / 40.0 * 120.0) as i32);
                }
                pointer.axis(self, frame);
                pointer.frame(self);
            }
            ToCompositor::Key(view, code, pressed) => {
                let Some(keyboard) = self.seat.get_keyboard() else { return };
                // A release may be for a page just left: it must not take the keyboard back.
                if pressed && self.active != Some(view) {
                    self.active = Some(view);
                    self.focus();
                }
                use smithay::backend::input::KeyState;
                let state = if pressed { KeyState::Pressed } else { KeyState::Released };
                keyboard.input::<(), _>(self, Keycode::new(code + 8), state, serial, time, |_, _, _| FilterResult::Forward);
                self.keep_locks();
            }
            ToCompositor::Expect(view) => self.expected.push_back(view),
            ToCompositor::ChromiumGone => {
                self.expected.clear();
                self.ours.clear();
                (self.tools_coming, self.corner) = (None, None);
            }
            ToCompositor::Shown(window, view) => {
                let before = self.screen(window).view.filter(|v| *v != view);
                // The questions and bubbles of the tab before wait for it, out of sight.
                if let (Some(before), Some(d)) = (before, &mut self.desktop) {
                    if let Some(win) = self.windows.get(&before) {
                        win.popups.iter().filter(|p| !matches!(p.surface, Shell::Popup(_))).for_each(|p| d.close_popup(p.id));
                    }
                    d.label(window, None);
                }
                // A page moved here from another window has left that one.
                if let Some(other) = self.screen_of(view).filter(|w| *w != window) {
                    self.screen(other).view = None;
                    if let Some(d) = &mut self.desktop {
                        d.clear(other);
                    }
                }
                self.screen(window).view = Some(view);
                self.screen(window).away = false;
                self.homes.insert(view, window);
                self.rescale(view);
                self.resize(view, false);
                self.hold(view, true);
                self.show_page(window);
                if self.focused.is_none_or(|f| f == window) {
                    self.active = Some(view);
                    self.focus();
                }
            }
            ToCompositor::Refocus(view) => {
                if self.active == Some(view) {
                    self.active = None;
                    self.focus();
                    self.active = Some(view);
                    self.focus();
                }
            }
            ToCompositor::Hidden(view) => {
                if let Some(window) = self.screen_of(view) {
                    self.screen(window).away = true;
                }
                self.hold(view, false);
                if self.active == Some(view) {
                    self.active = None;
                    self.focus();
                }
            }
            ToCompositor::Whole(view) => {
                if let Some(win) = self.windows.get_mut(&view) {
                    win.tells = true;
                }
                self.whole(view);
            }
            // Unless it is shown again already.
            ToCompositor::Small(view) => {
                if self.screen_of(view).is_none_or(|w| self.screens[&w].away) {
                    self.resize(view, true);
                }
            }
            ToCompositor::Focus(window) => {
                self.focused = Some(window);
                super::window_in_use(self.handles.get(&window).cloned());
                let screen = self.screen(window);
                if let Some(view) = screen.view.filter(|_| !screen.away) {
                    self.active = Some(view);
                    self.focus();
                }
            }
            ToCompositor::Activate(window) => {
                let surfaces = self.desktop.as_ref().map(|d| (d.surface(window).cloned(), self.focused.and_then(|f| d.surface(f).cloned())));
                if let (Some(desk), Some((Some(target), from))) = (&self.desk, surfaces) {
                    desk.activate(target, from.as_ref());
                }
            }
            ToCompositor::Attach(window, display, surface) => {
                if self.desktop.is_none() {
                    // SAFETY: the UI sends its live display, and detaches its last window before that goes.
                    match unsafe { Desktop::new(display as _, self.device.clone(), self.handle.clone()) } {
                        Ok(d) => {
                            self.desk = transfer::Desk::new(d.globals(), d.queue(), d.connection());
                            self.desktop = Some(d);
                        }
                        Err(e) => return eprintln!("pages cannot be shown: {e}"),
                    }
                }
                let likely = self.likely;
                let screen = self.screen(window);
                // What a window has until its monitor says otherwise; not what the window in use has.
                screen.scale.get_or_insert(likely);
                let (place, beneath) = (screen.place, screen.beneath);
                let d = self.desktop.as_mut().unwrap();
                // SAFETY: the UI sends its live window, and Detach before that window goes.
                match unsafe { d.attach(window, surface as _) } {
                    Ok(()) => {
                        d.place(window, place.0, place.1);
                        if beneath {
                            d.beneath(window, true);
                        }
                        self.show_page(window);
                    }
                    Err(e) => eprintln!("pages cannot be shown: {e}"),
                }
            }
            ToCompositor::Corner(view) => self.corner = Some((view, Instant::now())),
            ToCompositor::Label(view, label) => {
                let Some(window) = self.screen_of(view) else { return };
                let at = self.seat.get_pointer().map(|p| p.current_location()).unwrap_or_default();
                let (w, h) = self.sizes.get(&view).copied().unwrap_or((1280, 800));
                if let Some(d) = &mut self.desktop {
                    d.label(window, label.as_ref().map(|l| {
                        // In the other corner if the pointer is in this one.
                        let near = at.y as i32 > h - l.size.1 - 30 && (at.x as i32) < l.size.0 + 30;
                        (l, if near { w - l.size.0 } else { 0 }, h - l.size.1)
                    }));
                }
            }
            ToCompositor::DevTools(view) => self.tools_coming = Some((view, Instant::now())),
            ToCompositor::Place(window, x, y) => {
                self.screen(window).place = (x, y);
                if let Some(d) = &self.desktop {
                    d.place(window, x, y);
                }
            }
            ToCompositor::Scale(window, scale) => {
                self.screen(window).scale = Some(scale);
                self.windows.keys().for_each(|v| self.rescale(*v));
            }
            ToCompositor::Beneath(window, beneath, answer) => {
                self.screen(window).beneath = beneath;
                if let Some(d) = &self.desktop {
                    d.beneath(window, beneath);
                }
                let _ = answer.send(());
            }
            ToCompositor::Page(window, page, answer) => {
                self.screen(window).ours = !page;
                if page {
                    self.show_page(window);
                } else if let Some(d) = &mut self.desktop {
                    d.empty(window);
                }
                let _ = answer.send(());
            }
            ToCompositor::Detach(window, answer) => {
                self.screens.remove(&window);
                self.handles.remove(&window);
                if self.focused.take_if(|f| *f == window).is_some() {
                    super::window_in_use(None);
                }
                if let Some(d) = &mut self.desktop {
                    d.detach(window);
                }
                if let Some(d) = self.desktop.take_if(|d| d.is_empty()) {
                    self.desk = None;
                    d.close();
                }
                let _ = answer.send(());
            }
            ToCompositor::Dismiss(view) => {
                if let Some(win) = self.windows.get(&view) {
                    // The protocol wants the topmost closed first.
                    win.popups.iter().rev().for_each(|p| {
                        if let Shell::Popup(p) = &p.surface {
                            p.send_popup_done();
                        }
                    });
                }
            }
            ToCompositor::Forget(view) => {
                EXTENSION_POPUPS.lock().unwrap().retain(|v| *v != view);
                if let (Some(window), Some(d)) = (self.screen_of(view), self.desktop.as_mut()) {
                    d.label(window, None);
                }
                if let (Some(win), Some(d)) = (self.windows.remove(&view), &mut self.desktop) {
                    win.popups.iter().for_each(|p| d.close_popup(p.id));
                    // (The others go as the engine destroys them.)
                    let layers = win.popups.iter().map(|p| &p.layer).chain([&win.layer]);
                    layers.flat_map(|l| &l.inflight).filter(|f| !f.buffer.is_alive()).for_each(|f| d.forget(f.key));
                }
                self.sizes.remove(&view);
                self.homes.remove(&view);
                SCALES.lock().unwrap().remove(&view.0);
            }
            ToCompositor::Quit => self.quit = true,
        }
    }

    fn dialog(&mut self, view: ViewId, dialog: ToplevelSurface, tools: bool) {
        let id = self.next_popup;
        self.next_popup += 1;
        // Chromium would make the developer tools small. They get the lower half of the page.
        let half = tools.then(|| {
            let (w, h) = self.sizes.get(&view).copied().unwrap_or((1280, 800));
            Rectangle::<i32, Logical>::new((0, h / 2).into(), (w, h - h / 2).into())
        });
        dialog.with_pending_state(|s| {
            s.states.set(xdg_toplevel::State::Activated);
            s.size = half.map(|h| h.size);
        });
        let put = half.map(|h| h.loc);
        let popup = PagePopup { id, surface: Shell::Dialog(dialog), layer: Layer::new(), place: Rectangle::default(), grabbed: true, put };
        self.windows.get_mut(&view).unwrap().popups.push(popup);
        self.rescale(view);
        self.focus();
    }

    /// The pointer moved while a dialog's frame is held.
    fn drag(&mut self, to: Point<f64, Logical>) {
        let Some(d) = &self.dragged else { return };
        let moved: Point<i32, Logical> = (to - d.from).to_i32_round();
        let ([left, top, right, bottom], mut at, mut size) = (d.edges, d.place.loc, d.place.size);
        let area = self.sizes.get(&d.view).copied().unwrap_or((1280, 800));
        if d.edges == [false; 4] {
            // Some of its title bar must stay in reach.
            at = ((at.x + moved.x).clamp(100 - size.w, area.0 - 100), (at.y + moved.y).clamp(0, area.1 - 40)).into();
        } else {
            let (w, h) = (size.w, size.h);
            size.w = (w + if right { moved.x } else if left { -moved.x } else { 0 }).max(300);
            size.h = (h + if bottom { moved.y } else if top { -moved.y } else { 0 }).max(200);
            at.x += if left { w - size.w } else { 0 };
            at.y += if top { h - size.h } else { 0 };
        }
        let (view, popup, moves) = (d.view, d.popup, d.edges == [false; 4]);
        let Some(p) = self.windows.get_mut(&view).and_then(|w| w.popups.iter_mut().find(|p| p.id == popup)) else { return };
        p.put = Some(at);
        if moves {
            p.place.loc = at - window_geometry(p.surface.wl_surface());
            if let Some(desktop) = &self.desktop {
                desktop.move_popup(popup, p.place.loc.x, p.place.loc.y);
            }
        } else if let Shell::Dialog(dialog) = &p.surface {
            // It moves with its next frame, which has the new size.
            dialog.with_pending_state(|s| s.size = Some(size));
            dialog.send_pending_configure();
        }
    }

    fn start_drag(&mut self, surface: &WlSurface, edges: [bool; 4]) {
        let Some((view, popup)) = self.layer_of(surface).filter(|l| l.1 != 0) else { return };
        let (Some(p), Some(pointer)) = (self.windows[&view].popups.iter().find(|p| p.id == popup), self.seat.get_pointer()) else { return };
        let window = with_states(surface, |s| s.cached_state.get::<SurfaceCachedState>().current().geometry).unwrap_or(Rectangle::from_size(p.place.size));
        let place = Rectangle::new(p.place.loc + window.loc, window.size);
        self.dragged = Some(Dragged { view, popup, from: pointer.current_location(), place, edges });
    }

    /// The surface under a point of the page, and its corner: the topmost popup there, or the page.
    fn under(&self, view: ViewId, x: f64, y: f64) -> Option<(WlSurface, Point<f64, Logical>)> {
        let win = self.windows.get(&view)?;
        let at = Point::<f64, Logical>::from((x, y)).to_i32_floor();
        for popup in win.popups.iter().rev().filter(|p| p.place.contains(at)) {
            let surface = popup.surface.wl_surface();
            // A menu's shadow belongs to its picture but takes no input.
            let takes = with_states(surface, |s| {
                s.cached_state.get::<SurfaceAttributes>().current().input_region.as_ref().is_none_or(|r| r.contains(at - popup.place.loc))
            });
            if takes {
                return Some((surface.clone(), popup.place.loc.to_f64()));
            }
        }
        Some((win.toplevel.wl_surface().clone(), (0.0, 0.0).into()))
    }

    /// The page's view and, for a popup surface, the popup's id.
    fn layer_of(&self, surface: &WlSurface) -> Option<(ViewId, u64)> {
        self.windows.iter().find_map(|(view, w)| {
            if w.toplevel.wl_surface() == surface || w.page.as_ref() == Some(surface) {
                return Some((*view, 0));
            }
            w.popups.iter().find(|p| p.surface.wl_surface() == surface).map(|p| (*view, p.id))
        })
    }

    /// Where the window part of a surface (without its shadow) begins on the page.
    fn window_corner(&self, view: ViewId, surface: &WlSurface) -> Point<i32, Logical> {
        let place = self.windows[&view].popups.iter().find(|p| p.surface.wl_surface() == surface);
        place.map(|p| p.place.loc).unwrap_or_default() + window_geometry(surface)
    }

    /// Where a popup's top left corner lies: its parent's, plus where it was placed, minus its own shadow.
    fn popup_corner(&self, view: ViewId, popup: u64, surface: &WlSurface, size: (i32, i32)) -> Point<i32, Logical> {
        let popups = &self.windows[&view].popups;
        let area = self.sizes.get(&view).copied().unwrap_or((1280, 800));
        let Some(p) = popups.iter().find(|p| p.id == popup) else { return Point::default() };
        match &p.surface {
            Shell::Popup(shell) => {
                let placed = shell.with_committed_state(|s| s.map(|s| s.geometry.loc)).unwrap_or_default();
                let parent = shell.get_parent_surface().map(|s| self.window_corner(view, &s)).unwrap_or_default();
                parent + placed - window_geometry(surface)
            }
            Shell::Dialog(_) => match p.put {
                Some(put) => put - window_geometry(surface),
                None => Point::from(((area.0 - size.0).max(0) / 2, (area.1 - size.1).max(0) / 3)),
            },
            Shell::Bubble { corner: true, .. } => Point::from(((area.0 - size.0).max(0), 0)),
            Shell::Bubble { .. } => {
                let parent = get_parent(surface).and_then(|s| popups.iter().find(|p| *p.surface.wl_surface() == s));
                let at = with_states(surface, |s| s.cached_state.get::<SubsurfaceCachedState>().current().location) + parent.map(|p| p.place.loc).unwrap_or_default();
                Point::from((at.x.min(area.0 - size.0).max(0), at.y.min(area.1 - size.1).max(0)))
            }
        }
    }

    /// A popup drawn in plain memory has a new picture.
    fn popup_picture(&mut self, view: ViewId, popup: u64, surface: &WlSurface, picture: Picture) {
        let place = Rectangle::new(self.popup_corner(view, popup, surface, picture.cut.size.into()), picture.cut.size);
        let now = self.start.elapsed().as_millis() as u32;
        let Some(p) = self.windows.get_mut(&view).and_then(|w| w.popups.iter_mut().find(|p| p.id == popup)) else { return };
        let (moved, first) = (p.place.loc != place.loc, p.layer.next_frame == 1);
        p.place = place;
        p.layer.picture = Some(picture);
        p.layer.next_frame += 1;
        let gone = p.layer.retire(now);
        self.forget(gone);
        if first {
            self.send(view, Event::PopupOpened(popup));
        }
        self.show(view, popup, false);
        // What lies on it was drawn first, before its place was known.
        if moved {
            let popups = &self.windows[&view].popups;
            let on_it = popups.iter().filter(|p| matches!(p.surface, Shell::Bubble { .. }) && get_parent(p.surface.wl_surface()).as_ref() == Some(surface));
            let places = on_it.map(|p| (p.id, self.popup_corner(view, p.id, p.surface.wl_surface(), (p.place.size.w, p.place.size.h)))).collect::<Vec<_>>();
            for (id, at) in places {
                if let Some(p) = self.windows.get_mut(&view).and_then(|w| w.popups.iter_mut().find(|p| p.id == id)) {
                    p.place.loc = at;
                }
                if let Some(desktop) = &self.desktop {
                    desktop.move_popup(id, at.x, at.y);
                }
            }
        }
    }

    /// Places a popup by its client's rules, moved or flipped to stay inside the page.
    fn place_popup(&self, view: ViewId, parent: &WlSurface, positioner: PositionerState) -> Rectangle<i32, Logical> {
        let corner = self.window_corner(view, parent);
        let page = self.sizes.get(&view).copied().unwrap_or((1280, 800));
        positioner.get_unconstrained_geometry(Rectangle::new(Point::from((-corner.x, -corner.y)), page.into()))
    }

    fn close_popup(&mut self, surface: &WlSurface) {
        let Some((view, id)) = self.layer_of(surface) else { return };
        if id == 0 {
            return;
        }
        // What lies on it goes too, even if its client keeps that surface (Gecko does, for its menus).
        let on_it = self.windows[&view].popups.iter().filter(|p| matches!(p.surface, Shell::Bubble { .. }));
        let on_it = on_it.map(|p| p.surface.wl_surface().clone()).filter(|s| get_parent(s).as_ref() == Some(surface)).collect::<Vec<_>>();
        on_it.iter().for_each(|s| self.close_popup(s));
        if let Some(win) = self.windows.get_mut(&view) {
            if win.popups.iter().any(|p| p.id == id && matches!(p.surface, Shell::Bubble { corner: true, .. })) {
                EXTENSION_POPUPS.lock().unwrap().retain(|v| *v != view);
            }
            win.popups.retain(|p| p.id != id);
        }
        if let Some(d) = &mut self.desktop {
            d.close_popup(id);
        }
        self.send(view, Event::PopupClosed(id));
        self.focus();
    }

    /// The window showing a view, if one does.
    fn screen_of(&self, view: ViewId) -> Option<WindowId> {
        self.screens.iter().find(|(_, s)| s.view == Some(view)).map(|(w, _)| *w)
    }

    fn screen(&mut self, window: WindowId) -> &mut Screen {
        self.screens.entry(window).or_default()
    }

    /// How other programs may refer to a window of the UI's.
    pub fn exported(&mut self, window: WindowId, handle: String) {
        if self.focused.is_none_or(|f| f == window) {
            super::window_in_use(Some(handle.clone()));
        }
        self.handles.insert(window, handle);
    }

    /// Shows a window's page again in full, after a tab switch.
    fn show_page(&mut self, window: WindowId) {
        let Some(view) = self.screens.get(&window).filter(|s| !s.ours).and_then(|s| s.view) else { return };
        // It has drawn nothing yet: not the page before in its place, either.
        if self.windows.get(&view).is_none_or(|w| w.layer.inflight.is_empty())
            && let Some(d) = &mut self.desktop
        {
            d.empty(window);
        }
        if let Some(win) = self.windows.get_mut(&view) {
            win.layer.damage.clear();
            let kept: Vec<u64> = win.popups.iter().filter(|p| !matches!(p.surface, Shell::Popup(_))).map(|p| p.id).collect();
            self.show(view, 0, true);
            for id in kept {
                self.show(view, id, true);
            }
        }
    }

    /// Hands the latest frame of a page or popup to the desktop, if its tab is the one on screen in a
    /// window. Other tabs get no answer to their frames, so Chromium stops drawing them.
    fn show(&mut self, view: ViewId, popup: u64, all: bool) {
        let Some(window) = self.screen_of(view).filter(|w| !self.screens[w].ours) else { return };
        let place = Point::<i32, Logical>::from(self.screens[&window].place);
        let at = (popup != 0).then(|| self.windows[&view].popups.iter().find(|p| p.id == popup).map(|p| p.place.loc)).flatten();
        let area: Size<i32, Logical> = self.sizes.get(&view).copied().unwrap_or((i32::MAX, i32::MAX)).into();
        // Not before the window is attached: the frame would wait for an answer that never comes.
        let (Some(desktop), Some(win)) = (self.desktop.as_mut().filter(|d| d.has(window)), self.windows.get_mut(&view)) else { return };
        let layer = match popup {
            0 => &mut win.layer,
            id => match win.popups.iter_mut().find(|p| p.id == id) {
                Some(p) => &mut p.layer,
                None => return,
            },
        };
        if let (Some(picture), Some(at)) = (&layer.picture, at) {
            return desktop.show_picture(window, popup, at, picture);
        }
        let Some(f) = layer.inflight.last_mut() else { return };
        let id = FrameId { view, popup, frame: f.id };
        let damage = (!all).then_some(&layer.damage[..]);
        let cut = if popup == 0 { f.cut.within(area) } else { f.cut }.on_grid(place + at.unwrap_or_default(), scale(view), self.grid);
        if let Err(e) = desktop.show(window, Showing { id, key: f.key, dmabuf: &f.dmabuf, damage, cut, at }) {
            eprintln!("page frame not shown: {e}");
            return;
        }
        f.uses += 1;
        layer.damage.clear();
        let feedback = std::mem::take(&mut f.feedback);
        if desktop.reports_times() {
            self.awaiting.entry(id).or_default().extend(feedback);
        } else {
            let now = monotonic_now();
            feedback.into_iter().for_each(|f| f.presented(&self.output, now, Refresh::fixed(self.refresh), 0, Kind::Vsync));
        }
        if popup == 0 {
            let painted = cut.size.into();
            if win.painted != Some(painted) {
                win.painted = Some(painted);
                self.send(view, Event::Painted(painted.0 as u32, painted.1 as u32));
            }
        }
    }

    fn layer_mut(&mut self, id: FrameId) -> Option<&mut Layer> {
        let win = self.windows.get_mut(&id.view)?;
        match id.popup {
            0 => Some(&mut win.layer),
            popup => win.popups.iter_mut().find(|p| p.id == popup).map(|p| &mut p.layer),
        }
    }

    /// Answers a window that asked when to draw but showed nothing: at once, but no more often than the screen has
    /// frames. Gecko takes its clock from this, and would ask again and again without an end.
    fn pace(&mut self, view: ViewId, callbacks: Vec<WlCallback>) {
        if callbacks.is_empty() {
            return;
        }
        let Some(win) = self.windows.get_mut(&view) else { return };
        let now = Instant::now();
        let due = win.answered.map_or(now, |at| at + self.refresh);
        win.answered = Some(due.max(now));
        let start = self.start;
        let answer = move |callbacks: Vec<WlCallback>| {
            let now = start.elapsed().as_millis() as u32;
            callbacks.into_iter().for_each(|c| c.done(now));
        };
        if due <= now {
            return answer(callbacks);
        }
        let mut waiting = Some(callbacks);
        let _ = self.handle.insert_source(Timer::from_deadline(due), move |_, _, _| {
            waiting.take().into_iter().for_each(answer);
            TimeoutAction::Drop
        });
    }

    /// The desktop is ready for the next frame after `id`: Chromium may draw it.
    pub fn desktop_ready(&mut self, id: FrameId) {
        let now = self.start.elapsed().as_millis() as u32;
        if let Some(layer) = self.layer_mut(id) {
            layer.inflight.iter_mut().filter(|f| f.id <= id.frame).flat_map(|f| f.callbacks.drain(..)).for_each(|c| c.done(now));
        }
    }

    /// The desktop no longer reads a buffer.
    pub fn desktop_released(&mut self, key: (u64, u64), id: Option<FrameId>) {
        let Some(desktop) = &mut self.desktop else { return };
        let now = self.start.elapsed().as_millis() as u32;
        for id in desktop.released(key, id) {
            if let Some(layer) = self.layer_mut(id) {
                if let Some(f) = layer.inflight.iter_mut().find(|f| f.id == id.frame) {
                    f.uses = f.uses.saturating_sub(1);
                }
                let gone = layer.retire(now);
                self.forget(gone);
            }
        }
    }

    /// These pictures are gone for good.
    fn forget(&mut self, keys: Vec<(u64, u64)>) {
        if let Some(desktop) = &mut self.desktop {
            keys.into_iter().for_each(|k| desktop.forget(k));
        }
    }

    /// When a frame reached the screen (time, refresh, count, flags), or `None` if it never did.
    pub fn desktop_presented(&mut self, id: FrameId, shown: Option<(Duration, Duration, u64, u32)>) {
        for f in self.awaiting.remove(&id).unwrap_or_default() {
            match shown {
                Some((time, refresh, seq, flags)) => {
                    let refresh = if refresh.is_zero() { self.refresh } else { refresh };
                    f.presented(&self.output, time, Refresh::fixed(refresh), seq, Kind::from_bits_truncate(flags));
                }
                None => f.discarded(),
            }
        }
    }
}

fn window_geometry(surface: &WlSurface) -> Point<i32, Logical> {
    with_states(surface, |s| s.cached_state.get::<SurfaceCachedState>().current().geometry.map(|g| g.loc)).unwrap_or_default()
}

/// How a surface's client wants its next buffer shown, by the size of that.
fn cut_of(surface: &WlSurface) -> impl FnOnce((i32, i32)) -> Cut + use<> {
    let (scale, view) = with_states(surface, |s| (s.cached_state.get::<SurfaceAttributes>().current().buffer_scale, *s.cached_state.get::<ViewportCachedState>().current()));
    move |buffer| Cut::new(buffer, scale, view.src, view.dst)
}

fn tell_scale(surface: &WlSurface, scale: f64) {
    with_states(surface, |s| with_fractional_scale(s, |f| f.set_preferred_scale(scale)));
}

fn interaction(icon: CursorIcon) -> Interaction {
    use CursorIcon as C;
    match icon {
        C::ContextMenu => Interaction::ContextMenu,
        C::Help => Interaction::Help,
        C::Pointer => Interaction::Pointer,
        C::Progress => Interaction::Progress,
        C::Wait => Interaction::Wait,
        C::Cell => Interaction::Cell,
        C::Crosshair => Interaction::Crosshair,
        C::Text | C::VerticalText => Interaction::Text,
        C::Alias => Interaction::Alias,
        C::Copy => Interaction::Copy,
        C::Move => Interaction::Move,
        C::NoDrop => Interaction::NoDrop,
        C::NotAllowed => Interaction::NotAllowed,
        C::Grab => Interaction::Grab,
        C::Grabbing => Interaction::Grabbing,
        C::EResize | C::WResize | C::EwResize => Interaction::ResizingHorizontally,
        C::NResize | C::SResize | C::NsResize => Interaction::ResizingVertically,
        C::NeResize | C::SwResize | C::NeswResize => Interaction::ResizingDiagonallyUp,
        C::NwResize | C::SeResize | C::NwseResize => Interaction::ResizingDiagonallyDown,
        C::ColResize => Interaction::ResizingColumn,
        C::RowResize => Interaction::ResizingRow,
        C::AllScroll => Interaction::AllScroll,
        C::ZoomIn => Interaction::ZoomIn,
        C::ZoomOut => Interaction::ZoomOut,
        _ => Interaction::Idle,
    }
}

fn monotonic_now() -> Duration {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: writes into our own timespec.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
}

impl CompositorHandler for State {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor
    }

    fn new_surface(&mut self, surface: &WlSurface) {
        // Hold a commit back until the client's GPU work on its buffer has finished.
        add_pre_commit_hook::<Self, _>(surface, |state, _dh, surface| {
            let (acquire, dmabuf) = with_states(surface, |s| {
                let acquire = s.cached_state.get::<DrmSyncobjCachedState>().pending().acquire_point.clone();
                let dmabuf = match &s.cached_state.get::<SurfaceAttributes>().pending().buffer {
                    Some(BufferAssignment::NewBuffer(buffer)) => get_dmabuf(buffer).cloned().ok(),
                    _ => None,
                };
                (acquire, dmabuf)
            });
            let (Some(dmabuf), Some(client)) = (dmabuf, surface.client()) else { return };
            let cleared = move |data: &mut State| {
                let dh = data.dh.clone();
                data.client_compositor_state(&client).blocker_cleared(data, &dh);
            };
            if let Some(point) = acquire {
                if let Ok((blocker, source)) = point.generate_blocker()
                    && state.handle.insert_source(source, move |_, _, data| { cleared(data); Ok(()) }).is_ok()
                {
                    add_blocker(surface, blocker);
                }
            } else if let Ok((blocker, source)) = dmabuf.generate_blocker(Interest::READ)
                && state.handle.insert_source(source, move |_, _, data| { cleared(data); Ok(()) }).is_ok()
            {
                // Clients without explicit sync: the kernel's implicit fence, where the driver has one.
                add_blocker(surface, blocker);
            }
        });
    }

    fn destroyed(&mut self, surface: &WlSurface) {
        self.windows.values_mut().for_each(|w| {
            w.page.take_if(|p| p == surface);
        });
        self.close_popup(surface);
    }

    fn commit(&mut self, surface: &WlSurface) {
        if self.desk.as_ref().is_some_and(|d| d.is_icon(surface)) {
            return self.drag_icon(surface);
        }
        if let Some(parent) = get_parent(surface)
            && self.layer_of(surface).is_none()
        {
            let Some((view, _)) = self.layer_of(&parent) else { return };
            let filled = with_states(surface, |s| matches!(s.cached_state.get::<SurfaceAttributes>().current().buffer, Some(BufferAssignment::NewBuffer(_))));
            if !filled {
                return;
            }
            // Only helpers name their windows after their tabs.
            let page = view_of(&parent) == Some(view) && self.windows[&view].page.is_none();
            if page {
                self.windows.get_mut(&view).unwrap().page = Some(surface.clone());
            } else {
            let corner = self.corner.take_if(|(v, since)| *v == view || since.elapsed() > Duration::from_secs(5)).is_some_and(|(_, since)| since.elapsed() <= Duration::from_secs(5));
            let id = self.next_popup;
            self.next_popup += 1;
            if corner {
                EXTENSION_POPUPS.lock().unwrap().push(view);
            }
            let bubble = PagePopup { id, surface: Shell::Bubble { surface: surface.clone(), corner }, layer: Layer::new(), place: Rectangle::default(), grabbed: false, put: None };
            self.windows.get_mut(&view).unwrap().popups.push(bubble);
            }
            self.rescale(view);
        }
        // A window we could not match yet: by its app id, if the client sets one.
        if let Some(i) = self.unmapped.iter().position(|t| t.wl_surface() == surface) {
            let ours = self.ours.contains(&surface.id());
            let (app, title) = with_states(surface, |s| {
                let d = s.data_map.get::<XdgToplevelSurfaceData>().unwrap().lock().unwrap();
                (d.app_id.clone().unwrap_or_default(), d.title.clone().unwrap_or_default())
            });
            match view_of(surface) {
                // A tab's page: Chromium gives them no title, and makes them in the order asked for.
                // (Their name is empty in 158, "chromium-browser" in 160.)
                None if ours && title.is_empty() && let Some(view) = self.expected.pop_front() => {
                    self.ours.retain(|o| *o != surface.id());
                    let toplevel = self.unmapped.remove(i);
                    self.map(view, toplevel);
                }
                // One we were told about.
                None if ours && let Some((view, since)) = self.tools_coming.take() && since.elapsed() < Duration::from_secs(5) && self.windows.contains_key(&view) => {
                    self.ours.retain(|o| *o != surface.id());
                    let dialog = self.unmapped.remove(i);
                    self.dialog(view, dialog, true);
                }
                // A window of its own for an extension's page: a tab of ours takes over (see
                // `PageNavigation::on_before_browse`); never shown.
                None if ours && app == "chromium-browser" && !title.is_empty() => {
                    if !self.unmapped[i].is_initial_configure_sent() {
                        self.unmapped[i].send_configure();
                    }
                    return;
                }
                // A question of Chromium's own, such as "Add this extension?". It goes over the tab
                // on screen, which it nearly always belongs to.
                None if ours && let Some(view) = self.active.filter(|v| self.windows.contains_key(v)) => {
                    self.ours.retain(|o| *o != surface.id());
                    let dialog = self.unmapped.remove(i);
                    self.dialog(view, dialog, false);
                }
                None if let Some((view, _)) = self.unmapped[i].parent().and_then(|p| self.layer_of(&p)) => {
                    let dialog = self.unmapped.remove(i);
                    self.dialog(view, dialog, false);
                }
                Some(view) => {
                    let toplevel = self.unmapped.remove(i);
                    self.map(view, toplevel);
                }
                None => {
                    // Unknown window: configure it anyway, or it waits for us forever.
                    if !self.unmapped[i].is_initial_configure_sent() {
                        self.unmapped[i].send_configure();
                    }
                    return;
                }
            }
        }
        let Some((view, popup)) = self.layer_of(surface) else { return };
        let win = &self.windows[&view];
        if popup == 0 {
            if !win.toplevel.is_initial_configure_sent() {
                win.toplevel.send_configure();
            }
        } else if let Some(Shell::Dialog(d)) = win.popups.iter().find(|p| p.id == popup).map(|p| &p.surface) {
            if !d.is_initial_configure_sent() {
                d.send_configure();
            }
        } else if let Some(Shell::Popup(p)) = win.popups.iter().find(|p| p.id == popup).map(|p| &p.surface)
            && !p.is_initial_configure_sent()
        {
            let _ = p.send_configure();
        }
        let release = with_states(surface, |s| s.cached_state.get::<DrmSyncobjCachedState>().current().release_point.take());
        let cut = cut_of(surface);
        let (buffer, callbacks, feedback, damage) = with_states(surface, |s| {
            let mut guard = s.cached_state.get::<SurfaceAttributes>();
            let attrs = guard.current();
            let damage = attrs.damage.drain(..).collect::<Vec<_>>();
            let taken = (attrs.buffer.take(), attrs.frame_callbacks.drain(..).collect::<Vec<_>>());
            drop(guard);
            let feedback =
                s.cached_state.get::<PresentationFeedbackCachedState>().current().callbacks.drain(..).collect::<Vec<_>>();
            (taken.0, taken.1, feedback, damage)
        });
        let Some(BufferAssignment::NewBuffer(buffer)) = buffer else {
            if popup != 0 && matches!(buffer, Some(BufferAssignment::Removed)) {
                let bubble = self.windows[&view].popups.iter().any(|p| p.id == popup && !matches!(p.surface, Shell::Popup(_)));
                if bubble {
                    self.close_popup(surface);
                } else {
                    if let Some(d) = &mut self.desktop {
                        d.close_popup(popup);
                    }
                    self.send(view, Event::PopupClosed(popup));
                }
            }
            self.pace(view, callbacks);
            for f in feedback {
                f.discarded();
            }
            return;
        };
        // The frame of a window whose page is on a surface above it.
        let under = popup == 0 && self.windows[&view].page.as_ref().is_some_and(|p| p != surface);
        let known = get_dmabuf(&buffer).ok().filter(|_| !under).and_then(|d| Some((d.clone(), identity(d.handles().next()?)?)));
        let Some((dmabuf, key)) = known else {
            // In plain memory. A popup is copied; a page isn't shown (Ladybird's window is one such, under
            // the surface its page is on), but answered: the client waits for that before it draws on.
            if popup != 0 && let Some(picture) = Picture::of(&buffer, cut) {
                self.popup_picture(view, popup, surface, picture);
            }
            give_back(&buffer, &release);
            self.pace(view, callbacks);
            feedback.into_iter().for_each(|f| f.discarded());
            return;
        };
        let cut = cut((dmabuf.size().w, dmabuf.size().h));
        // See `ToCompositor::Small`: not to be shown, also if it comes late.
        if popup == 0 && cut.size.w <= SMALL && cut.size.h <= SMALL {
            give_back(&buffer, &release);
            self.pace(view, callbacks);
            feedback.into_iter().for_each(|f| f.discarded());
            return;
        }
        let damage = damage.into_iter().map(|d| match d {
            Damage::Surface(r) => cut.pixels(r),
            Damage::Buffer(r) => r,
        });
        let corner = (popup != 0).then(|| self.popup_corner(view, popup, surface, cut.size.into()));
        let win = self.windows.get_mut(&view).unwrap();
        if let Some(held) = win.held.as_mut().filter(|_| popup == 0) {
            // Answered, or the page would not draw on.
            let frame = InFlight { id: 0, buffer, dmabuf, cut, key, uses: 0, release, callbacks: vec![], feedback };
            let before = if held.since.is_some() { held.next.replace(frame) } else { Some(frame) };
            self.pace(view, callbacks);
            if let Some(before) = before {
                self.set_aside(view, before);
            }
            return;
        }
        let layer = match win.popups.iter_mut().find(|p| p.id == popup) {
            Some(p) => {
                p.place = Rectangle::new(corner.unwrap(), cut.size);
                p.layer.picture = None;
                &mut p.layer
            }
            None => &mut win.layer,
        };
        let frame = layer.next_frame;
        layer.next_frame += 1;
        layer.damage.extend(damage);
        layer.inflight.push(InFlight { id: frame, buffer, dmabuf, cut, key, uses: 0, release, callbacks, feedback });
        let gone = layer.retire(self.start.elapsed().as_millis() as u32);
        self.forget(gone);
        if popup != 0 && frame == 1 {
            self.send(view, Event::PopupOpened(popup));
        }
        self.show(view, popup, false);
    }
}

impl DrmSyncobjHandler for State {
    fn drm_syncobj_state(&mut self) -> Option<&mut DrmSyncobjState> {
        self.syncobj.as_mut()
    }
}

impl BufferHandler for State {
    fn buffer_destroyed(&mut self, buffer: &WlBuffer) {
        if let Some(key) = get_dmabuf(buffer).ok().and_then(|d| identity(d.handles().next()?))
            && let Some(desktop) = &mut self.desktop
        {
            desktop.forget(key);
        }
    }
}

impl ShmHandler for State {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}

impl FractionalScaleHandler for State {
    /// At once, so that the first picture is right: whose surface it is may only show later.
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let above = std::iter::successors(Some(surface.clone()), get_parent);
        let view = above.into_iter().find_map(|s| self.layer_of(&s)).map(|(view, _)| view);
        tell_scale(&surface, self.scale_of(view));
    }
}

impl DmabufHandler for State {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf
    }

    fn dmabuf_imported(&mut self, _global: &DmabufGlobal, _dmabuf: Dmabuf, notifier: ImportNotifier) {
        // Chromium was only offered what the desktop takes.
        let _ = notifier.successful::<State>();
    }
}

impl XdgShellHandler for State {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        // Which windows are Chromium's. The other engines name theirs (see `commit`).
        let ours = surface.wl_surface().client().and_then(|c| c.get_credentials(&self.dh).ok()).is_some_and(|c| c.pid as u32 == CHROMIUM.load(Ordering::Relaxed));
        if ours {
            self.ours.push(surface.wl_surface().id());
        }
        // Which it is shows at its first commit, by its name.
        self.unmapped.push(surface);
    }

    /// Gecko names a page's window right after its first commit. Not only at the next one: by then it has drawn the
    /// page in the wrong size.
    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        if let Some(view) = view_of(surface.wl_surface())
            && let Some(i) = self.unmapped.iter().position(|t| *t == surface)
        {
            let toplevel = self.unmapped.remove(i);
            self.map(view, toplevel);
        }
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.unmapped.retain(|t| t != &surface);
        self.ours.retain(|o| *o != surface.wl_surface().id());
        self.close_popup(surface.wl_surface());
        self.windows.retain(|_, w| w.toplevel != surface);
    }

    fn move_request(&mut self, surface: ToplevelSurface, _seat: wl_seat::WlSeat, _serial: Serial) {
        self.start_drag(surface.wl_surface(), [false; 4]);
    }

    fn resize_request(&mut self, surface: ToplevelSurface, _seat: wl_seat::WlSeat, _serial: Serial, edges: xdg_toplevel::ResizeEdge) {
        use xdg_toplevel::ResizeEdge as E;
        let has = |sides: &[E]| sides.contains(&edges);
        let sides = [has(&[E::Left, E::TopLeft, E::BottomLeft]), has(&[E::Top, E::TopLeft, E::TopRight]), has(&[E::Right, E::TopRight, E::BottomRight]), has(&[E::Bottom, E::BottomLeft, E::BottomRight])];
        self.start_drag(surface.wl_surface(), sides);
    }

    // Chromium asks for this too when a page goes fullscreen (the UI does the real thing). Not told
    // that its window is, and later is no longer, it keeps the page in fullscreen for good.
    fn fullscreen_request(&mut self, surface: ToplevelSurface, _output: Option<smithay::reexports::wayland_server::protocol::wl_output::WlOutput>) {
        surface.with_pending_state(|s| s.states.set(xdg_toplevel::State::Fullscreen));
        surface.send_configure();
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        surface.with_pending_state(|s| s.states.unset(xdg_toplevel::State::Fullscreen));
        surface.send_configure();
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        let parent = surface.get_parent_surface();
        let Some((parent, (view, _))) = parent.and_then(|p| self.layer_of(&p).map(|l| (p, l))) else {
            surface.send_popup_done(); // not one of our pages
            return;
        };
        let geometry = self.place_popup(view, &parent, positioner);
        surface.with_pending_state(|s| {
            s.geometry = geometry;
            s.positioner = positioner;
        });
        let id = self.next_popup;
        self.next_popup += 1;
        let popup = PagePopup { id, surface: Shell::Popup(surface), layer: Layer::new(), place: Rectangle::default(), grabbed: false, put: None };
        self.windows.get_mut(&view).unwrap().popups.push(popup);
        self.rescale(view);
    }

    fn popup_destroyed(&mut self, surface: PopupSurface) {
        self.close_popup(surface.wl_surface());
    }

    fn grab(&mut self, surface: PopupSurface, _seat: wl_seat::WlSeat, _serial: Serial) {
        let Some((view, id)) = self.layer_of(surface.wl_surface()) else { return };
        if let Some(p) = self.windows.get_mut(&view).and_then(|w| w.popups.iter_mut().find(|p| p.id == id)) {
            p.grabbed = true;
        }
        self.focus();
    }

    fn reposition_request(&mut self, surface: PopupSurface, positioner: PositionerState, token: u32) {
        let parent = surface.get_parent_surface();
        let Some((parent, (view, _))) = parent.and_then(|p| self.layer_of(&p).map(|l| (p, l))) else { return };
        let geometry = self.place_popup(view, &parent, positioner);
        surface.with_pending_state(|s| {
            s.geometry = geometry;
            s.positioner = positioner;
        });
        surface.send_repositioned(token);
    }
}

impl SeatHandler for State {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<State> {
        &mut self.seat_state
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        let Some(view) = self.pointed.or(self.active) else { return };
        let cursor = match image {
            CursorImageStatus::Hidden => Interaction::Hidden,
            CursorImageStatus::Named(icon) => interaction(icon),
            // A page's own cursor picture: the plain arrow stands in for it.
            CursorImageStatus::Surface(_) => Interaction::Idle,
        };
        self.send(view, Event::Cursor(cursor));
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        // The selections follow the keyboard.
        let client = focused.and_then(|s| s.client());
        set_data_device_focus(&self.dh, seat, client.clone());
        set_primary_focus(&self.dh, seat, client);
    }
}

/// The clipboard and the primary selection, which go both ways between pages and the desktop
/// (`transfer.rs`).
impl SelectionHandler for State {
    /// The desktop's selection that pages are offered.
    type SelectionUserData = transfer::Offered;

    fn new_selection(&mut self, ty: SelectionTarget, source: Option<SelectionSource>, _seat: Seat<Self>) {
        if let Some(source) = source {
            self.page_selection(ty, source.mime_types());
        }
    }

    /// A page pastes what another program has: it writes straight into the page's pipe.
    fn send_selection(&mut self, _ty: SelectionTarget, mime: String, fd: std::os::fd::OwnedFd, _seat: Seat<Self>, offered: &transfer::Offered) {
        offered.receive(mime, fd);
        if let Some(desk) = &self.desk {
            desk.flush();
        }
    }
}

impl DataDeviceHandler for State {
    fn data_device_state(&mut self) -> &mut DataDeviceState {
        &mut self.data_device
    }
}

impl PrimarySelectionHandler for State {
    fn primary_selection_state(&mut self) -> &mut PrimarySelectionState {
        &mut self.primary
    }
}

impl DndGrabHandler for State {}

/// A page drags: out on the desktop, with its picture, so that it may go to other programs and windows.
/// Without the desktop's help it stays within our compositor (and goes nowhere but the page).
impl WaylandDndGrabHandler for State {
    fn dnd_requested<S: Source>(&mut self, source: S, icon: Option<WlSurface>, seat: Seat<Self>, serial: Serial, type_: GrabType) {
        let Err(source) = self.drag_out(source, icon) else { return };
        let start = seat.get_pointer().and_then(|p| Some((p.grab_start_data()?, p)));
        match (start, type_) {
            (Some((start, pointer)), GrabType::Pointer) => {
                let grab = DnDGrab::new_pointer(&self.dh, start, source, seat);
                pointer.set_grab(self, grab, serial, Focus::Keep);
            }
            _ => source.cancel(),
        }
    }
}

impl OutputHandler for State {}
// The cursor shape protocol is shared with drawing tablets; we have none.
impl smithay::input::tablet::TabletSeatHandler for State {
    type ToolFocus = WlSurface;
}
impl smithay::wayland::pointer_constraints::PointerConstraintsHandler for State {}

smithay::delegate_dispatch2!(State);

/// The render node of the GPU the desktop uses.
fn open_gpu(device: u64) -> Option<DrmDeviceFd> {
    // The device may be named by its primary node; both nodes hang off the same directory.
    let dir = format!("/sys/dev/char/{}:{}/device/drm", libc::major(device), libc::minor(device));
    let name = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.file_name()).find(|n| n.to_string_lossy().starts_with("renderD"))?;
    let file = std::fs::OpenOptions::new().read(true).write(true).open(std::path::Path::new("/dev/dri").join(name)).ok()?;
    Some(DrmDeviceFd::new(DeviceFd::from(std::os::fd::OwnedFd::from(file))))
}

pub struct Handle {
    pub socket: String,
    pub to: channel::Sender<ToCompositor>,
    done: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl Handle {
    pub fn send(&self, message: ToCompositor) {
        let _ = self.to.send(message);
    }

    /// Stops the thread; its socket files go with it.
    pub fn quit(&self) {
        self.send(ToCompositor::Quit);
        let _ = self.done.lock().unwrap().recv_timeout(Duration::from_secs(1));
    }
}

/// Starts the compositor, offering Chromium what the desktop can show.
pub fn start(
    desktop: Info,
    events: Arc<Mutex<Option<mpsc::UnboundedSender<(ViewId, Event)>>>>,
) -> Result<Handle, String> {
    let (tx, rx) = channel::channel::<ToCompositor>();
    let (name_tx, name_rx) = std::sync::mpsc::channel::<Result<String, String>>();
    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
    std::thread::Builder::new()
        .name("compositor".into())
        .spawn(move || {
            let result = (|| -> Result<(), String> {
                let mut event_loop: EventLoop<State> = EventLoop::try_new().map_err(|e| e.to_string())?;
                let display: Display<State> = Display::new().map_err(|e| e.to_string())?;
                let dh = display.handle();
                let mut seat_state = SeatState::new();
                let mut seat = seat_state.new_wl_seat(&dh, "browser");
                seat.add_keyboard(Default::default(), 400, 30).map_err(|e| e.to_string())?;
                seat.add_pointer();
                let output = Output::new(
                    "browser".into(),
                    PhysicalProperties { size: (600, 340).into(), subpixel: Subpixel::Unknown, make: "browser".into(), model: "page".into(), serial_number: "0".into() },
                );
                output.create_global::<State>(&dh);
                let mode = OutputMode { size: (2560, 1440).into(), refresh: desktop.refresh_mhz as i32 };
                output.change_current_state(Some(mode), Some(Transform::Normal), Some(Scale::Integer(1)), Some((0, 0).into()));
                output.set_preferred(mode);

                let formats: Vec<Format> = desktop
                    .formats
                    .into_iter()
                    .filter_map(|(code, m)| Some(Format { code: Fourcc::try_from(code).ok()?, modifier: Modifier::from(m) }))
                    .collect();
                if formats.is_empty() {
                    return Err("the desktop takes no GPU buffer formats".into());
                }
                let feedback = DmabufFeedbackBuilder::new(desktop.device, formats).build().map_err(|e| e.to_string())?;
                let mut dmabuf = DmabufState::new();
                let dmabuf_global = dmabuf.create_global_with_default_feedback::<State>(&dh, &feedback);

                let device = open_gpu(desktop.device).filter(supports_syncobj_eventfd);
                let syncobj = device.clone().map(|device| DrmSyncobjState::new::<State>(&dh, device));
                if syncobj.is_none() {
                    eprintln!("compositor: no explicit GPU sync here; relying on the driver's implicit fences");
                }

                let mut state = State {
                    dh: dh.clone(),
                    syncobj,
                    handle: event_loop.handle(),
                    compositor: CompositorState::new::<State>(&dh),
                    xdg: XdgShellState::new::<State>(&dh),
                    shm: ShmState::new::<State>(&dh, vec![]),
                    seat_state,
                    seat,
                    dmabuf,
                    _dmabuf_global: dmabuf_global,
                    _presentation: PresentationState::new::<State>(&dh, libc::CLOCK_MONOTONIC as u32),
                    output,
                    refresh: Duration::from_secs_f64(1000.0 / desktop.refresh_mhz.max(1000) as f64),
                    device,
                    desktop: None,
                    screens: HashMap::new(),
                    homes: HashMap::new(),
                    grid: desktop.grid,
                    likely: desktop.scale,
                    _scales: desktop.scales.then(|| (ViewporterState::new::<State>(&dh), FractionalScaleManagerState::new::<State>(&dh))),
                    focused: None,
                    handles: HashMap::new(),
                    corner: None,
                    tools_coming: None,
                    ours: vec![],
                    awaiting: HashMap::new(),
                    windows: HashMap::new(),
                    unmapped: vec![],
                    expected: Default::default(),
                    sizes: HashMap::new(),
                    active: None,
                    pointed: None,
                    next_popup: 1,
                    dragged: None,
                    data_device: DataDeviceState::new::<State>(&dh),
                    primary: PrimarySelectionState::new::<State>(&dh),
                    desk: None,
                    desktops: Default::default(),
                    _cursor_shape: CursorShapeManagerState::new::<State>(&dh),
                    events,
                    start: Instant::now(),
                    quit: false,
                };

                let socket = ListeningSocketSource::new_auto().map_err(|e| e.to_string())?;
                let _ = name_tx.send(Ok(socket.socket_name().to_string_lossy().into_owned()));
                let handle = event_loop.handle();
                handle
                    .insert_source(socket, |stream, _, state| {
                        let _ = state.dh.insert_client(stream, Arc::new(ClientState::default()));
                    })
                    .map_err(|e| e.to_string())?;
                handle
                    .insert_source(Generic::new(display, Interest::READ, Mode::Level), |_, display, state| {
                        // SAFETY: the display is not dropped while the loop runs.
                        unsafe { display.get_mut().dispatch_clients(state).unwrap() };
                        Ok(PostAction::Continue)
                    })
                    .map_err(|e| e.to_string())?;
                handle
                    .insert_source(rx, |event, _, state| {
                        if let channel::Event::Msg(m) = event {
                            state.handle(m);
                        }
                    })
                    .map_err(|e| e.to_string())?;
                while !state.quit {
                    if event_loop.dispatch(Some(Duration::from_millis(100)), &mut state).is_err() {
                        break;
                    }
                    let _ = state.dh.flush_clients();
                }
                Ok(())
            })();
            if let Err(e) = result {
                let _ = name_tx.send(Err(e));
            }
            let _ = done_tx.send(());
        })
        .map_err(|e| e.to_string())?;
    let socket = name_rx.recv().map_err(|e| e.to_string())??;
    Ok(Handle { socket, to: tx, done: Mutex::new(done_rx) })
}
