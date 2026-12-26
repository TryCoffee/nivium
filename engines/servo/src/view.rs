//! One view: a window in the browser's compositor with a page of Servo's in it.

use crate::blocker::Hidden;
#[cfg(target_os = "linux")]
use crate::protocol::APP_ID_PREFIX;
use crate::protocol::{DialogKind, FromHelper, Item};
use crate::{Shared, block, blocker, keys, tell};
use servo::{
    ClipboardDelegate, ContextMenuAction, ContextMenuItem, CreateNewWebViewRequest, Cursor, DeviceIntRect,
    DevicePoint, EmbedderControl, EmbedderControlId, InputEvent, JSValue, LoadStatus, MouseButton,
    MouseButtonAction, MouseButtonEvent, MouseLeftViewportEvent, MouseMoveEvent, NavigationRequest, PermissionRequest,
    RenderingContext, SelectElementOptionOrOptgroup, SimpleDialog, SoftwareRenderingContext, StringRequest, WebResourceLoad,
    WebView, WebViewBuilder, WebViewDelegate, WheelDelta, WheelEvent, WheelMode, WindowRenderingContext,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};
use url::Url;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::ModifiersState;
#[cfg(target_os = "linux")]
use winit::platform::wayland::WindowAttributesExtWayland;
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
#[cfg(target_os = "linux")]
use winit::window::CursorIcon;
use winit::window::Window;

/// How far one notch of the wheel scrolls, in logical pixels.
const NOTCH: f64 = 100.0;

const ANIMATION_STEP: Duration = Duration::from_micros(16_600);

pub struct View {
    pub id: u64,
    shared: Rc<Shared>,
    /// Before the window: it draws there. Gone once the view is closed.
    page: RefCell<Option<WebView>>,
    rendering: Rc<WindowRenderingContext>,
    #[cfg(target_os = "macos")]
    pub lent: Option<crate::mac::Lent>,
    /// Of the screen the browser's window is on.
    #[cfg(target_os = "macos")]
    pub scale: Cell<f64>,
    pub window: Window,
    visible: Cell<bool>,
    pointer: Cell<DevicePoint>,
    /// How many buttons are down.
    held: Cell<u32>,
    drawn: Cell<Instant>,
    /// When the user last did something here.
    used: Cell<Instant>,
    /// When an animation may draw next (see `redraw`).
    due: Cell<Option<Instant>>,
    /// The last press asks for links to open behind this tab (middle button, Ctrl).
    pub behind: Cell<bool>,
    /// When the last press was; taken by its one repetition (see `hide_embedder_control`).
    pub pressed: Cell<Option<Instant>>,
    modifiers: Cell<ModifiersState>,
    url: RefCell<String>,
    /// Hosts whose requests were blocked on this page.
    blocked: RefCell<HashSet<String>>,
    /// Menus, dialogs and pickers that wait for the user.
    waiting: RefCell<HashMap<u64, Waiting>>,
    next: Cell<u64>,
    ads: RefCell<Ads>,
    me: Weak<View>,
}

/// Hiding what blocked ads leave behind (`hide.js`).
#[derive(Default)]
struct Ads {
    /// When the page was there, and how many looks it had since.
    since: Option<Instant>,
    looks: usize,
    /// Look as soon as possible. Never from within a call of Servo's: it cannot run a script then.
    now: bool,
    seen: HashSet<String>,
    selectors: Vec<String>,
}

/// When to look at a page for ad boxes, in milliseconds after it is there. Looking at every change
/// would slow it down.
const LOOKS: [u64; 9] = [0, 150, 500, 1000, 2000, 4000, 8000, 15_000, 30_000];

struct Waiting {
    control: EmbedderControl,
    /// For menus: what each entry stands for.
    entries: Vec<Entry>,
}

enum Entry {
    Nothing,
    Option(usize),
    Action(ContextMenuAction),
}

impl View {
    pub fn new(id: u64, url: Url, events: &ActiveEventLoop, shared: Rc<Shared>) -> Result<Rc<Self>, String> {
        let attributes = Window::default_attributes()
            .with_title("Servo")
            .with_decorations(false)
            .with_inner_size(PhysicalSize::new(1280u32, 800));
        #[cfg(target_os = "linux")]
        let attributes = attributes.with_name(format!("{APP_ID_PREFIX}{id}"), "");
        #[cfg(target_os = "macos")]
        let attributes = attributes.with_visible(false);
        let window = events.create_window(attributes).map_err(|e| e.to_string())?;
        #[cfg(target_os = "macos")]
        crate::mac::hide(&window);
        let display = events.display_handle().map_err(|e| e.to_string())?;
        let handle = window.window_handle().map_err(|e| e.to_string())?;
        let rendering = WindowRenderingContext::new(display, handle, window.inner_size()).map_err(|e| format!("no GPU context: {e:?}"))?;
        let rendering = Rc::new(rendering);
        rendering.make_current().map_err(|e| format!("no GPU context: {e:?}"))?;
        #[cfg(target_os = "linux")]
        never_wait_in_swap();
        #[cfg(target_os = "macos")]
        let lent = crate::mac::lend(id, &window);
        let view = Rc::new_cyclic(|me| View {
            id,
            shared: shared.clone(),
            page: RefCell::default(),
            rendering: rendering.clone(),
            #[cfg(target_os = "macos")]
            lent,
            #[cfg(target_os = "macos")]
            scale: Cell::new(window.scale_factor()),
            window,
            visible: Cell::new(true),
            held: Cell::new(0),
            pointer: Cell::default(),
            drawn: Cell::new(Instant::now()),
            used: Cell::new(Instant::now()),
            due: Cell::default(),
            behind: Cell::default(),
            pressed: Cell::default(),
            modifiers: Cell::default(),
            url: RefCell::new(url.to_string()),
            blocked: RefCell::default(),
            waiting: RefCell::default(),
            next: Cell::new(1),
            ads: RefCell::default(),
            me: me.clone(),
        });
        let page = WebViewBuilder::new(&shared.servo, rendering)
            .url(url)
            .hidpi_scale_factor(euclid::Scale::new(view.window.scale_factor() as f32))
            .delegate(view.clone())
            .clipboard_delegate(view.clone())
            .user_content_manager(shared.style.clone())
            .build();
        page.notify_theme_change(shared.theme.get());
        page.set_focused(true);
        page.show();
        *view.page.borrow_mut() = Some(page);
        Ok(view)
    }

    pub fn page(&self) -> WebView {
        self.page.borrow().clone().expect("the view is open")
    }

    /// Ends the page. (It holds its view as its delegate: without this they would keep each other.)
    pub fn close(&self) {
        self.waiting.borrow_mut().clear();
        if let Some(page) = self.page.borrow_mut().take() {
            net_traits::privacy::forget(page.id());
        }
    }

    fn tell_connection(&self) {
        let url = Url::parse(&self.url.borrow()).ok().filter(|u| u.scheme() == "https");
        if let Some((protocol, chain)) = url.and_then(|u| net_traits::privacy::connection(u.host_str()?)) {
            let hex = |der: &Vec<u8>| der.iter().map(|b| format!("{b:02x}")).collect();
            tell(FromHelper::Connection { view: self.id, protocol, chain: chain.iter().map(hex).collect() });
        }
    }

    /// Looks for ad boxes if it is time; else tells when it will be.
    fn look(&self) -> Option<Instant> {
        let next = |ads: &Ads| Some(ads.since? + Duration::from_millis(*LOOKS.get(ads.looks)?));
        let due = next(&self.ads.borrow()).is_some_and(|when| when <= Instant::now());
        if due {
            self.ads.borrow_mut().looks += 1;
        }
        if std::mem::take(&mut self.ads.borrow_mut().now) || due {
            self.hide_ads();
        }
        next(&self.ads.borrow())
    }

    fn hide_ads(&self) {
        let url = self.url.borrow().clone();
        if !url.starts_with("http") {
            return;
        }
        let first = self.ads.borrow().seen.is_empty();
        if first {
            // The rules for the site itself.
            let Some(Hidden { selectors, .. }) = blocker::hide(&url, &url, "", "") else { return };
            self.ads.borrow_mut().selectors = selectors;
        }
        let Some(page) = self.page.borrow().clone() else { return };
        let me = self.me.clone();
        let script = format!("{}({})", include_str!("hide.js"), serde_json::json!(self.ads.borrow().selectors));
        page.evaluate_javascript(script, move |result| {
            let (Ok(JSValue::String(there)), Some(view)) = (result, me.upgrade()) else { return };
            // Another page by now.
            if *view.url.borrow() == url && view.more_ads(&url, &there) {
                view.ads.borrow_mut().now = true;
            }
        });
    }

    /// The page has these class names (by spaces) and ids (by lines): whether that gives new selectors.
    fn more_ads(&self, url: &str, there: &str) -> bool {
        let mut ads = self.ads.borrow_mut();
        let (classes, ids) = there.split_once('\n').unwrap_or((there, ""));
        let classes: Vec<_> = classes.split(' ').filter(|c| !c.is_empty() && ads.seen.insert(format!(".{c}"))).collect();
        let ids: Vec<_> = ids.lines().filter(|i| !i.is_empty() && ads.seen.insert(format!("#{i}"))).collect();
        if classes.is_empty() && ids.is_empty() {
            return false;
        }
        let Some(Hidden { selectors, .. }) = blocker::hide(url, url, &classes.join(" "), &ids.join("\n")) else { return false };
        let more = !selectors.is_empty();
        ads.selectors.extend(selectors);
        more
    }

    /// Draws as soon as the desktop takes a frame. But Servo lays out and paints the whole page for
    /// every step of the smallest animation, so those it runs by itself get only 60 steps a second:
    /// at 180 an idle Wikipedia article kept more than one processor core busy.
    fn redraw(&self) {
        let next = self.drawn.get() + ANIMATION_STEP;
        if self.page().animating() && self.used.get().elapsed() > Duration::from_millis(300) && next > Instant::now() {
            self.due.set(Some(next));
        } else {
            self.window.request_redraw();
        }
    }

    /// Does what is due; tells when there will be more.
    pub fn wait_until(&self) -> Option<Instant> {
        self.look().into_iter().chain(self.draw()).min()
    }

    fn draw(&self) -> Option<Instant> {
        let due = self.due.get().filter(|_| self.visible.get())?;
        if due > Instant::now() {
            return Some(due);
        }
        self.due.set(None);
        self.window.request_redraw();
        None
    }

    pub fn show(&self, on: bool) {
        self.visible.set(on);
        if on {
            self.page().show();
            self.page().set_focused(true);
            self.window.request_redraw();
        } else {
            self.page().hide();
        }
    }

    pub fn input(&self, event: InputEvent) {
        self.used.set(Instant::now());
        self.page().notify_input_event(event);
    }

    /// Where the pointer is now. With a button held it stays on the page: Servo tells a page nothing of what happens
    /// outside, so that it would never hear that the button was let go.
    pub fn point_at(&self, x: f32, y: f32) -> DevicePoint {
        let size = self.rendering.size();
        let (x, y) = match self.held.get() {
            0 => (x, y),
            _ => (x.clamp(0.0, size.width as f32 - 1.0), y.clamp(0.0, size.height as f32 - 1.0)),
        };
        let point = DevicePoint::new(x, y);
        self.pointer.set(point);
        point
    }

    pub fn button(&self, action: MouseButtonAction, button: MouseButton) {
        self.held.set(if let MouseButtonAction::Down = action { self.held.get() + 1 } else { self.held.get().saturating_sub(1) });
        self.input(InputEvent::MouseButton(MouseButtonEvent::new(action, button, self.pointer.get().into())));
    }

    pub fn event(&self, event: WindowEvent) {
        // Its size and all input come from the browser (mac.rs).
        #[cfg(target_os = "macos")]
        if !matches!(event, WindowEvent::RedrawRequested) {
            return;
        }
        match event {
            WindowEvent::RedrawRequested if self.visible.get() => {
                self.page().paint();
                // The next redraw waits until the desktop has taken this one.
                self.window.pre_present_notify();
                self.rendering.present();
                self.drawn.set(Instant::now());
                if self.page().animating() {
                    self.redraw();
                }
            }
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                self.page().resize(size);
                self.window.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let point = self.point_at(position.x as f32, position.y as f32);
                self.input(InputEvent::MouseMove(MouseMoveEvent::new(point.into())));
            }
            WindowEvent::CursorLeft { .. } => {
                self.input(InputEvent::MouseLeftViewport(MouseLeftViewportEvent::default()));
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    winit::event::MouseButton::Left => MouseButton::Primary,
                    winit::event::MouseButton::Right => MouseButton::Secondary,
                    winit::event::MouseButton::Middle => MouseButton::Auxiliary,
                    winit::event::MouseButton::Back => MouseButton::Back,
                    winit::event::MouseButton::Forward => MouseButton::Forward,
                    winit::event::MouseButton::Other(n) => MouseButton::Other(n),
                };
                let action = if state == ElementState::Pressed { MouseButtonAction::Down } else { MouseButtonAction::Up };
                if state == ElementState::Pressed {
                    self.pressed.set(Some(Instant::now()));
                    self.behind.set(button == MouseButton::Auxiliary || self.modifiers.get().control_key());
                }
                self.button(action, button);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x as f64 * NOTCH, y as f64 * NOTCH),
                    MouseScrollDelta::PixelDelta(d) => (d.x, d.y),
                };
                let delta = WheelDelta { x, y, z: 0.0, mode: WheelMode::DeltaPixel };
                let modifiers = keys::modifiers(self.modifiers.get());
                self.input(InputEvent::Wheel(WheelEvent::new(delta, self.pointer.get().into(), modifiers)));
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers.set(m.state()),
            WindowEvent::KeyboardInput { event, .. } => {
                self.input(InputEvent::Keyboard(keys::event(&event, self.modifiers.get())));
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.page().set_hidpi_scale_factor(euclid::Scale::new(scale_factor as f32));
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ what the browser draws for us

    fn wait(&self, control: EmbedderControl, entries: Vec<Entry>) -> u64 {
        let id = self.next.replace(self.next.get() + 1);
        self.waiting.borrow_mut().insert(id, Waiting { control, entries });
        id
    }

    fn menu(&self, at: DeviceIntRect, items: Vec<Item>, entries: Vec<Entry>, control: EmbedderControl) {
        let id = self.wait(control, entries);
        tell(FromHelper::Menu { view: self.id, id, at: [at.min.x, at.min.y, at.width(), at.height()], items });
    }

    pub fn picked(&self, id: u64, item: Option<usize>) {
        let Some(waiting) = self.waiting.borrow_mut().remove(&id) else { return };
        let entry = item.and_then(|i| waiting.entries.into_iter().nth(i));
        match (waiting.control, entry) {
            (EmbedderControl::SelectElement(mut select), Some(Entry::Option(option))) => {
                let mut chosen = vec![option];
                if select.allow_select_multiple() {
                    let mut before = select.selected_options();
                    if before.contains(&option) {
                        before.retain(|o| *o != option);
                        chosen.clear();
                    }
                    chosen.extend(before);
                }
                select.select(chosen);
                select.submit();
            }
            (EmbedderControl::SelectElement(select), _) => select.submit(),
            (EmbedderControl::ContextMenu(menu), Some(Entry::Action(action))) => menu.select(action),
            (EmbedderControl::ContextMenu(menu), _) => menu.dismiss(),
            _ => {}
        }
    }

    pub fn answered(&self, id: u64, text: Option<String>) {
        let Some(waiting) = self.waiting.borrow_mut().remove(&id) else { return };
        let EmbedderControl::SimpleDialog(dialog) = waiting.control else { return };
        match (dialog, text) {
            (SimpleDialog::Alert(d), _) => d.confirm(),
            (SimpleDialog::Confirm(d), Some(_)) => d.confirm(),
            (SimpleDialog::Confirm(d), None) => d.dismiss(),
            (SimpleDialog::Prompt(mut d), Some(text)) => {
                d.set_current_value(&text);
                d.confirm();
            }
            (SimpleDialog::Prompt(d), None) => d.dismiss(),
        }
    }

    pub fn files(&self, id: u64, paths: Vec<PathBuf>) {
        let Some(waiting) = self.waiting.borrow_mut().remove(&id) else { return };
        let EmbedderControl::FilePicker(mut picker) = waiting.control else { return };
        if paths.is_empty() {
            return picker.dismiss();
        }
        picker.select(&paths);
        picker.submit();
    }
}

#[cfg(target_os = "linux")]
/// Waiting for the desktop is the window's business (`pre_present_notify`). Here it would stop all
/// other views, too, and for good if this one gets hidden.
fn never_wait_in_swap() {
    #[link(name = "EGL")]
    unsafe extern "C" {
        fn eglGetCurrentDisplay() -> *mut std::ffi::c_void;
        fn eglSwapInterval(display: *mut std::ffi::c_void, interval: i32) -> u32;
    }
    // SAFETY: plain EGL calls about the context that was just made current on this thread.
    unsafe { eglSwapInterval(eglGetCurrentDisplay(), 0) };
}

/// "EwResize" -> "ew-resize".
pub fn css_name(cursor: Cursor) -> String {
    let mut name = String::new();
    for c in format!("{cursor:?}").chars() {
        if c.is_uppercase() && !name.is_empty() {
            name.push('-');
        }
        name.push(c.to_ascii_lowercase());
    }
    name
}

/// What filter lists call the kind of a request.
pub fn kind(destination: &impl std::fmt::Debug) -> &'static str {
    match format!("{destination:?}").as_str() {
        "Script" | "Worker" | "SharedWorker" | "ServiceWorker" | "AudioWorklet" | "PaintWorklet" => "script",
        "Style" => "stylesheet",
        "Image" => "image",
        "Font" => "font",
        "Audio" | "Video" | "Track" => "media",
        "Document" | "Frame" | "IFrame" => "sub_frame",
        "Object" | "Embed" => "object",
        "Report" => "csp_report",
        // fetch() and XMLHttpRequest.
        "None" => "xmlhttprequest",
        _ => "other",
    }
}

impl WebViewDelegate for View {
    fn notify_new_frame_ready(&self, _: WebView) {
        if self.visible.get() {
            self.redraw();
        }
    }

    fn notify_animating_changed(&self, _: WebView, animating: bool) {
        if animating && self.visible.get() {
            self.redraw();
        }
    }

    fn notify_url_changed(&self, _: WebView, url: Url) {
        *self.url.borrow_mut() = url.to_string();
        tell(FromHelper::Url(self.id, url.into()));
    }

    fn notify_status_text_changed(&self, _: WebView, text: Option<String>) {
        tell(FromHelper::Link(self.id, text.unwrap_or_default()));
    }

    fn notify_page_title_changed(&self, _: WebView, title: Option<String>) {
        tell(FromHelper::Title(self.id, title.unwrap_or_default()));
    }

    fn notify_load_status_changed(&self, _: WebView, status: LoadStatus) {
        let progress = match status {
            LoadStatus::Started => {
                if !self.blocked.borrow().is_empty() {
                    self.blocked.borrow_mut().clear();
                    tell(FromHelper::Blocked(self.id, 0));
                }
                *self.ads.borrow_mut() = Ads::default();
                Some(0.1)
            }
            LoadStatus::HeadParsed => {
                self.tell_connection();
                self.ads.borrow_mut().since = Some(Instant::now());
                Some(0.5)
            }
            LoadStatus::Complete | LoadStatus::Stopped => {
                self.ads.borrow_mut().now = true;
                None
            }
        };
        tell(FromHelper::Progress(self.id, progress));
    }

    fn notify_history_changed(&self, _: WebView, entries: Vec<Url>, current: usize) {
        tell(FromHelper::History { view: self.id, back: current > 0, forward: current + 1 < entries.len() });
    }

    fn notify_cursor_changed(&self, _: WebView, cursor: Cursor) {
        #[cfg(target_os = "macos")]
        self.tell_cursor(cursor);
        #[cfg(target_os = "linux")]
        self.window.set_cursor_visible(cursor != Cursor::None);
        #[cfg(target_os = "linux")]
        if let Ok(icon) = css_name(cursor).parse::<CursorIcon>() {
            self.window.set_cursor(icon);
        }
    }

    fn notify_crashed(&self, _: WebView, reason: String, _: Option<String>) {
        tell(FromHelper::Crashed(self.id, reason));
    }

    fn notify_closed(&self, _: WebView) {
        tell(FromHelper::Closed(self.id));
    }

    fn load_web_resource(&self, _: WebView, load: WebResourceLoad) {
        let page = self.url.borrow().clone();
        if let Some(host) = block(load, &page)
            && self.blocked.borrow_mut().insert(host)
        {
            tell(FromHelper::Blocked(self.id, self.blocked.borrow().len() as u32));
        }
    }

    // Servo does not say which address a new window is for. So it gets a page nobody sees, which
    // tells where it wants to go and ends there; the browser opens that as a tab.
    fn request_create_new(&self, _: WebView, request: CreateNewWebViewRequest) {
        let Ok(rendering) = SoftwareRenderingContext::new(PhysicalSize::new(64, 64)) else { return };
        let scout = Rc::new(Scout { parent: self.id, behind: self.behind.get(), page: RefCell::default() });
        let page = request.builder(Rc::new(rendering)).delegate(scout.clone()).build();
        *scout.page.borrow_mut() = Some(page);
    }

    fn request_navigation(&self, _: WebView, request: NavigationRequest) {
        self.shared.heading_for(&request.url);
        request.allow();
    }

    fn request_permission(&self, _: WebView, request: PermissionRequest) {
        request.deny();
    }

    fn show_embedder_control(&self, _: WebView, control: EmbedderControl) {
        match control {
            EmbedderControl::SelectElement(select) => {
                let (at, chosen) = (select.position(), select.selected_options());
                let (mut items, mut entries) = (vec![], vec![]);
                let mut add = |o: &servo::SelectElementOption| {
                    items.push(Item::Entry { label: o.label.clone(), enabled: !o.is_disabled, chosen: chosen.contains(&o.id) });
                    entries.push(Entry::Option(o.id));
                };
                let mut headings = vec![];
                let mut count = 0;
                for group in select.options() {
                    match group {
                        SelectElementOptionOrOptgroup::Option(o) => {
                            add(o);
                            count += 1;
                        }
                        SelectElementOptionOrOptgroup::Optgroup { label, options } => {
                            headings.push((count, label.clone()));
                            options.iter().for_each(&mut add);
                            count += options.len();
                        }
                    }
                }
                for (i, label) in headings.into_iter().rev().filter(|(_, l)| !l.is_empty()) {
                    items.insert(i, Item::Heading(label));
                    entries.insert(i, Entry::Nothing);
                }
                self.menu(at, items, entries, EmbedderControl::SelectElement(select));
            }
            EmbedderControl::ContextMenu(menu) => {
                let (mut items, mut entries) = (vec![], vec![]);
                for item in menu.items() {
                    match item {
                        ContextMenuItem::Item { label, action, enabled } => {
                            items.push(Item::Entry { label: label.clone(), enabled: *enabled, chosen: false });
                            entries.push(Entry::Action(*action));
                        }
                        ContextMenuItem::Separator => {
                            items.push(Item::Line);
                            entries.push(Entry::Nothing);
                        }
                    }
                }
                self.menu(menu.position(), items, entries, EmbedderControl::ContextMenu(menu));
            }
            EmbedderControl::SimpleDialog(dialog) => {
                let (kind, message) = match &dialog {
                    SimpleDialog::Alert(d) => (DialogKind::Alert, d.message().to_owned()),
                    SimpleDialog::Confirm(d) => (DialogKind::Confirm, d.message().to_owned()),
                    SimpleDialog::Prompt(d) => (DialogKind::Prompt(d.current_value().to_owned()), d.message().to_owned()),
                };
                let id = self.wait(EmbedderControl::SimpleDialog(dialog), vec![]);
                tell(FromHelper::Dialog { view: self.id, id, kind, message });
            }
            EmbedderControl::FilePicker(picker) => {
                let (many, folder) = (picker.allow_select_multiple(), picker.select_directory());
                let extensions = picker.filter_patterns().iter().map(|p| p.0.clone()).collect();
                let id = self.wait(EmbedderControl::FilePicker(picker), vec![]);
                tell(FromHelper::Files { view: self.id, id, many, folder, extensions });
            }
            // Dropped: that is Servo's "cancelled".
            EmbedderControl::ColorPicker(_) | EmbedderControl::InputMethod(_) | EmbedderControl::Tooltip(_) => {}
        }
    }

    fn hide_embedder_control(&self, _: WebView, control: EmbedderControlId) {
        let mut waiting = self.waiting.borrow_mut();
        let gone = waiting.iter().find(|(_, w)| w.control.id() == control).map(|(id, _)| *id);
        if let Some(id) = gone {
            let dropdown = matches!(waiting.remove(&id), Some(Waiting { control: EmbedderControl::SelectElement(_), .. }));
            drop(waiting);
            tell(FromHelper::Gone { view: self.id, id });
            // Servo 0.9 closes a dropdown when its field gets the focus (not when it loses it), so
            // the first press on one opens nothing. The second does.
            if dropdown && self.pressed.take().is_some_and(|t| t.elapsed() < Duration::from_millis(300)) {
                self.button(MouseButtonAction::Down, MouseButton::Primary);
                self.button(MouseButtonAction::Up, MouseButton::Primary);
            }
        }
    }
}

impl ClipboardDelegate for View {
    fn clear(&self, _: WebView) {}

    fn get_text(&self, _: WebView, request: StringRequest) {
        request.success(self.shared.clipboard.borrow().clone());
    }

    fn set_text(&self, _: WebView, text: String) {
        self.shared.clipboard.borrow_mut().clone_from(&text);
        tell(FromHelper::Copied(self.id, text));
    }
}

struct Scout {
    parent: u64,
    behind: bool,
    page: RefCell<Option<WebView>>,
}

impl WebViewDelegate for Scout {
    fn request_navigation(&self, _: WebView, request: NavigationRequest) {
        let url = request.url.to_string();
        if url.starts_with("about:") {
            return request.allow();
        }
        request.deny();
        tell(FromHelper::NewTab { view: self.parent, url, behind: self.behind });
        self.page.borrow_mut().take();
    }
}
