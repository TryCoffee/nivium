//! Pages on macOS. Each is a window of Chromium's own (Chrome style, which extensions need) attached
//! to ours as a child window, over the page area. While ours shows something of its own there (a
//! menu, suggestions, the start page), the page's window goes beneath ours, which is see-through where
//! it draws nothing. Takes the same orders as the Linux compositor (`compositor.rs`).
//!
//! All of it happens on the main thread, where AppKit and CEF's UI thread both are.

use crate::engine::{Event, ViewId};
use iced::window::Id as WindowId;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{NSColor, NSView, NSWindow, NSWindowOrderingMode, NSWindowStyleMask};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;

pub use crate::remote::protocol::APP_ID_PREFIX;

/// Linux only: which pages show an extension's popup.
pub static EXTENSION_POPUPS: Mutex<Vec<ViewId>> = Mutex::new(Vec::new());

/// As on Linux (most of it is for input, which here reaches the page's window by itself).
#[allow(dead_code)]
pub enum ToCompositor {
    Size(ViewId, u32, u32),
    Motion(ViewId, f64, f64),
    Button(ViewId, u32, bool),
    Wheel(f64, f64),
    Leave,
    Key(ViewId, u32, bool),
    Shown(WindowId, ViewId),
    Focus(WindowId),
    Activate(WindowId),
    Expect(ViewId),
    /// A window of the UI's exists: its `NSView`.
    Attach(WindowId, usize, usize),
    Place(WindowId, i32, i32),
    Corner(ViewId),
    DevTools(ViewId),
    Label(ViewId, Option<super::label::Label>),
    Beneath(WindowId, bool, std::sync::mpsc::Sender<()>),
    Detach(WindowId, std::sync::mpsc::Sender<()>),
    Blur(WindowId, Vec<[i32; 4]>),
    Dismiss(ViewId),
    Forget(ViewId),
    Quit,
    /// The window Chromium has made for this page: its `NSView`.
    Page(ViewId, usize),
    /// The UI wants the keyboard (its address bar, a field of a menu).
    KeysToUi(WindowId),
}

/// A window of the UI's. What it shows and where may be told before the window itself is there.
#[derive(Default)]
struct Screen {
    window: Option<Retained<NSWindow>>,
    view: Option<ViewId>,
    /// Where the page area begins, in pixels.
    place: (i32, i32),
    beneath: bool,
}

#[derive(Default)]
struct Page {
    window: Option<Retained<NSWindow>>,
    /// Of the page area, in pixels.
    size: (u32, u32),
    /// Which of ours it is attached to, and whether beneath it.
    on: Option<(WindowId, bool)>,
    /// The size of the picture the UI has been told of.
    painted: (u32, u32),
    /// Of its corners, as last set.
    radius: f64,
    /// An extension's button was pressed for this page: its popup is coming.
    pressed: Option<std::time::Instant>,
    /// The page window's child windows at that moment (Chromium keeps some of its own, such as the
    /// one naming the link under the pointer): the popup is one that was not among them.
    before: Vec<isize>,
    bubble: Option<Retained<NSWindow>>,
}

#[derive(Default)]
struct State {
    screens: HashMap<WindowId, Screen>,
    pages: HashMap<ViewId, Page>,
    events: Option<super::Events>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    /// Orders given while one is being carried out: AppKit can call back into CEF, and CEF into us.
    static LATER: RefCell<std::collections::VecDeque<ToCompositor>> = RefCell::default();
    static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub struct Handle {
    pub socket: String,
}

pub fn start(events: super::Events) -> Handle {
    STATE.with_borrow_mut(|s| s.events = Some(events));
    Handle { socket: String::new() }
}

fn window_of(view: usize) -> Option<Retained<NSWindow>> {
    // SAFETY: the `NSView` of a window that exists, handed over by its owner on this thread.
    let view: &NSView = unsafe { (view as *const NSView).as_ref()? };
    view.window()
}

impl Handle {
    pub fn quit(&self) {
        STATE.with_borrow_mut(|s| {
            s.pages.values_mut().for_each(detach);
            s.screens.clear();
        });
    }

    pub fn send(&self, message: ToCompositor) {
        use ToCompositor as C;
        // Link labels come from a thread of their own (and are not shown here yet).
        if MainThreadMarker::new().is_none() {
            return;
        }
        LATER.with_borrow_mut(|later| later.push_back(message));
        if BUSY.replace(true) {
            return;
        }
        while let Some(message) = LATER.with_borrow_mut(|later| later.pop_front()) {
            carry_out(message);
        }
        BUSY.set(false);
    }
}

fn carry_out(message: ToCompositor) {
    use ToCompositor as C;
    STATE.with_borrow_mut(|s| match message {
        C::Attach(id, _, view) => {
            if let Some(window) = window_of(view) {
                window.setOpaque(false);
                window.setBackgroundColor(Some(&NSColor::clearColor()));
                // Said at all, it also keeps clicks on the see-through part ours, not the page's below.
                window.setIgnoresMouseEvents(false);
                if let Some(view) = window.contentView() {
                    super::mac_pointer::watch(&view);
                }
                s.screens.entry(id).or_default().window = Some(window);
                arrange(s, id);
            }
        }
        C::Page(view, nsview) => {
            let page = s.pages.entry(view).or_default();
            page.window = window_of(nsview);
            if let Some(window) = &page.window {
                window.setHasShadow(false);
                // No title bar of the system's, and no rounded corners at the top.
                window.setStyleMask(NSWindowStyleMask::Borderless);
                super::mac_page::adjust(window);
                window.setOpaque(false);
                window.setBackgroundColor(Some(&NSColor::clearColor()));
                // Not on screen before it has its place.
                window.orderOut(None);
            }
            if let Some(id) = s.screens.iter().find(|(_, screen)| screen.view == Some(view)).map(|(id, _)| *id) {
                arrange(s, id);
            }
        }
        C::Shown(id, view) => {
            s.pages.entry(view).or_default();
            let screen = s.screens.entry(id).or_default();
            let before = screen.view.replace(view);
            // Moved here from another window.
            for (other, screen) in &mut s.screens {
                if *other != id && screen.view == Some(view) {
                    screen.view = None;
                }
            }
            if let Some(page) = before.filter(|b| *b != view).and_then(|b| s.pages.get_mut(&b)) {
                detach(page);
            }
            // (A tab without a page yet: nothing behind.)
            if let Some(window) = s.screens.get(&id).and_then(|s| s.window.as_ref()) {
                window.setHasShadow(true);
            }
            arrange(s, id);
        }
        C::Size(view, width, height) => {
            s.pages.entry(view).or_default().size = (width, height);
            if let Some(id) = s.screens.iter().find(|(_, screen)| screen.view == Some(view)).map(|(id, _)| *id) {
                arrange(s, id);
            }
        }
        C::Place(id, x, y) => {
            s.screens.entry(id).or_default().place = (x, y);
            arrange(s, id);
        }
        C::Beneath(id, beneath, done) => {
            let screen = s.screens.entry(id).or_default();
            screen.beneath = beneath;
            if beneath && let Some(window) = &screen.window {
                window.makeKeyWindow();
            }
            arrange(s, id);
            let _ = done.send(());
        }
        C::KeysToUi(id) => {
            if let Some(window) = s.screens.get(&id).and_then(|s| s.window.as_ref()) {
                window.makeKeyWindow();
            }
        }
        C::Activate(id) => {
            if let Some(window) = s.screens.get(&id).and_then(|s| s.window.as_ref()) {
                window.makeKeyAndOrderFront(None);
            }
        }
        C::Detach(id, done) => {
            if let Some(screen) = s.screens.remove(&id) {
                if let Some(page) = screen.view.and_then(|v| s.pages.get_mut(&v)) {
                    detach(page);
                }
                // Gone from the screen at once: the engine may take a while to end.
                if let Some(window) = screen.window {
                    window.orderOut(None);
                }
            }
            let _ = done.send(());
        }
        C::Forget(view) => {
            if let Some(mut page) = s.pages.remove(&view) {
                if let Some(window) = &page.window {
                    super::mac_page::forget(window);
                }
                detach(&mut page);
            }
            for screen in s.screens.values_mut().filter(|screen| screen.view == Some(view)) {
                screen.view = None;
            }
        }
        C::Corner(view) => {
            let page = s.pages.entry(view).or_default();
            page.pressed = Some(std::time::Instant::now());
            page.before = page.window.as_ref().and_then(|w| w.childWindows()).map_or_else(Vec::new, |w| w.iter().filter(|w| w.isVisible()).map(|w| w.windowNumber()).collect());
            // The extension asks for the window used last: that has to be this page's, not another
            // tab's (our toolbar, just clicked, is no window of Chromium's).
            if let Some(window) = &page.window {
                window.makeKeyWindow();
            }
        }
        _ => {}
    });
}

fn detach(page: &mut Page) {
    if let Some(window) = &page.window {
        // SAFETY: a window of ours may or may not be its parent; AppKit keeps track.
        if let Some(parent) = unsafe { window.parentWindow() } {
            parent.removeChildWindow(window);
        }
        window.orderOut(None);
    }
    page.on = None;
}

/// Our windows' own picture is see-through where the UI draws nothing: the graphics library, finding
/// no way it knows to ask for that here, makes its layer solid every time it sets the surface up.
pub fn keep_see_through() {
    STATE.with(|s| {
        let Ok(s) = s.try_borrow() else { return };
        for window in s.screens.values().filter_map(|s| s.window.as_ref()) {
            let Some(view) = window.contentView() else { continue };
            // SAFETY: `CALayer`'s own properties, on the main thread.
            unsafe {
                let Some(layer): Option<Retained<AnyObject>> = msg_send![&*view, layer] else { continue };
                let below: Option<Retained<NSArray<AnyObject>>> = msg_send![&*layer, sublayers];
                for layer in std::iter::once(layer).chain(below.iter().flat_map(|a| a.iter())) {
                    let solid: bool = msg_send![&*layer, isOpaque];
                    if solid {
                        let _: () = msg_send![&*layer, setOpaque: false];
                    }
                }
            }
        }
    });
}

/// A window of Chromium's own that is about to be closed: not to be seen or clicked meanwhile.
pub fn hide(view: usize) {
    if let Some(window) = window_of(view) {
        window.setAlphaValue(0.0);
        window.setIgnoresMouseEvents(true);
    }
}

/// An extension's popup opens where Chromium's toolbar, which is not there, would be: it is moved
/// under the right end of ours, and kept there while its size settles. Called all the time.
pub fn keep_bubbles() {
    STATE.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return };
        for page in s.pages.values_mut() {
            let Some(window) = &page.window else { continue };
            // Closed, not merely hidden (as while the page is moved beneath our window): a closed
            // popup no longer hangs under the page's window.
            // SAFETY: a window of Chromium's may or may not be its parent; AppKit keeps track.
            if let Some(bubble) = page.bubble.take_if(|b| !b.isVisible() && unsafe { b.parentWindow() }.is_none()) {
                super::mac_page::unpin(&bubble);
            }
            if page.bubble.is_none() && page.pressed.is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(5)) {
                page.bubble = window.childWindows().and_then(|w| w.iter().find(|w| w.isVisible() && w.frame().size.height > 30.0 && !page.before.contains(&w.windowNumber())));
                if let Some(bubble) = &page.bubble {
                    super::mac_page::pin(bubble, window);
                    page.pressed = None;
                }
            }
        }
    });
}

/// A mouse button went down in the window with this number: if it is a page's, the UI is told, which
/// does not see such clicks.
pub fn pressed(number: isize) {
    STATE.with(|s| {
        let Ok(s) = s.try_borrow() else { return };
        let Some((view, window)) = s.pages.iter().filter_map(|(v, p)| Some((*v, p.window.as_ref()?))).find(|(_, w)| w.windowNumber() == number) else { return };
        // Ours is the main window while the page has the keyboard, also if the page was clicked first.
        // SAFETY: a window of ours may or may not be its parent; AppKit keeps track.
        if let Some(ours) = unsafe { window.parentWindow() } {
            ours.makeMainWindow();
        }
        if let Some(events) = &s.events
            && let Some(to) = events.lock().unwrap().as_ref()
        {
            let _ = to.unbounded_send((view, Event::Pressed));
        }
    });
}

/// The pointer over our windows (`mac_pointer.rs`).
pub fn keep_pointer() {
    STATE.with(|s| {
        let Ok(s) = s.try_borrow() else { return };
        super::mac_pointer::keep(s.screens.values().filter_map(|s| s.window.as_ref()));
    });
}

/// True glass: the page has round corners.
pub static GLASS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn round(window: &NSWindow, radius: f64) {
    let Some(view) = window.contentView() else { return };
    view.setWantsLayer(true);
    // SAFETY: `CALayer`'s own properties, on the main thread.
    unsafe {
        let Some(layer): Option<Retained<AnyObject>> = msg_send![&*view, layer] else { return };
        let _: () = msg_send![&*layer, setCornerRadius: radius];
        let _: () = msg_send![&*layer, setCornerCurve: objc2_foundation::ns_string!("continuous")];
        let _: () = msg_send![&*layer, setMasksToBounds: radius > 0.0];
    }
}

/// Puts the page of this window where it belongs.
fn arrange(s: &mut State, id: WindowId) {
    let Some(screen) = s.screens.get(&id) else { return };
    let (Some(view), Some(ours)) = (screen.view, screen.window.clone()) else { return };
    let Some(page) = s.pages.get_mut(&view) else { return };
    let Some(window) = page.window.clone() else { return };
    let ((x, y), (w, h)) = (screen.place, page.size);
    if w == 0 || h == 0 {
        return;
    }
    let scale = ours.backingScaleFactor();
    let [x, y, width, height] = [x as f64, y as f64, w as f64, h as f64].map(|v| v / scale);
    // AppKit counts from the bottom left; our window's content is all of its frame.
    let frame = ours.frame();
    let place = NSRect::new(NSPoint::new(frame.origin.x + x, frame.origin.y + frame.size.height - y - height), NSSize::new(width, height));
    window.setFrame_display(place, true);
    // Not in fullscreen, where nothing is around it.
    let radius = if GLASS.load(std::sync::atomic::Ordering::Relaxed) && x > 0.0 { crate::view::PAGE_RADIUS as f64 } else { 0.0 };
    if std::mem::replace(&mut page.radius, radius) != radius {
        round(&window, radius);
    }
    // Behind our window, the page would have our window's shadow on it.
    ours.setHasShadow(!screen.beneath);
    ours.invalidateShadow();
    if page.on != Some((id, screen.beneath)) {
        detach(page);
        let order = if screen.beneath { NSWindowOrderingMode::Below } else { NSWindowOrderingMode::Above };
        // SAFETY: two live windows, on the main thread.
        unsafe { ours.addChildWindow_ordered(&window, order) };
        page.on = Some((id, screen.beneath));
        // The page has the keyboard again once nothing of ours is over it.
        if !screen.beneath && ours.isKeyWindow() {
            window.makeKeyWindow();
        }
    }
    if std::mem::replace(&mut page.painted, (w, h)) != (w, h)
        && let Some(events) = &s.events
        && let Some(to) = events.lock().unwrap().as_ref()
    {
        let _ = to.unbounded_send((view, Event::Painted(w, h)));
    }
}
