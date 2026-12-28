//! What CEF needs of the application on macOS: an `NSApplication` that says when it is handling an
//! event, and its work done from a timer on the main run loop.
//!
//! That work asks for events itself, whoever they are meant for. AppKit takes that for the end of a
//! press on one of the window's buttons (close, minimise, zoom), and the click does nothing. So such
//! a press is not handled from within the work, and the work waits until the button is let go
//! (`Press`). Nothing that ends CEF may be called from within it either (`last`).

use crate::engine::{Event, ViewId};
use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{ClassType, DefinedClass, MainThreadMarker, Message, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSEvent, NSEventMask, NSEventType, NSWindowButton};
use objc2_foundation::{NSDate, NSRunLoop, NSRunLoopCommonModes, NSRunLoopMode, NSTimer};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

/// A press on one of the window's buttons.
struct Press {
    /// Since when it lasts.
    since: Cell<Option<Instant>>,
    /// It, and what the mouse did after it, as CEF's work came upon them: for when that is over.
    kept: RefCell<Vec<Retained<NSEvent>>>,
}

impl Press {
    /// Whether the button is still down. The end of a press can get lost, with its window for one:
    /// pages do not wait for that.
    fn lasts(&self) -> bool {
        let lasts = self.since.get().is_some_and(|t| t.elapsed() < Duration::from_millis(500) || NSEvent::pressedMouseButtons() & 1 != 0);
        if !lasts {
            self.since.set(None);
        }
        lasts
    }
}

thread_local! {
    /// CEF's work is being done, or CEF has gone.
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static PRESS: Press = const { Press { since: Cell::new(None), kept: RefCell::new(Vec::new()) } };
    /// What ends the program, once asked to.
    static LAST: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSApplication))]
    #[name = "NiviumApplication"]
    #[ivars = Cell<bool>]
    struct Application;

    impl Application {
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            let kind = event.r#type();
            if keep(event) {
                return;
            }
            super::mac_input::note(event);
            if kind == NSEventType::LeftMouseDown || kind == NSEventType::RightMouseDown || kind == NSEventType::OtherMouseDown {
                super::compositor::pressed(event.windowNumber());
            }
            if kind == NSEventType::LeftMouseDown && on_title_button(event) {
                PRESS.with(|p| p.since.set(Some(Instant::now())));
            }
            let was = self.ivars().replace(true);
            let _: () = unsafe { msg_send![super(self), sendEvent: event] };
            self.ivars().set(was);
        }

        /// The end of a press is seen here: a button that waits for it takes it from here itself.
        #[unsafe(method_id(nextEventMatchingMask:untilDate:inMode:dequeue:))]
        fn next_event(&self, mask: NSEventMask, until: Option<&NSDate>, mode: &NSRunLoopMode, take: bool) -> Option<Retained<NSEvent>> {
            // SAFETY: the arguments as they came.
            let event: Option<Retained<NSEvent>> =
                unsafe { msg_send![super(self), nextEventMatchingMask: mask, untilDate: until, inMode: mode, dequeue: take] };
            if take && event.as_ref().is_some_and(|e| e.r#type() == NSEventType::LeftMouseUp) {
                PRESS.with(|p| p.since.set(None));
            }
            event
        }

        /// The window library's stays, once it is there: it looks for its own at every event, and the
        /// program ends if it finds another. Chromium sets one, too.
        #[unsafe(method(setDelegate:))]
        fn set_delegate(&self, delegate: Option<&AnyObject>) {
            // SAFETY: the application's own property.
            let now: Option<Retained<AnyObject>> = unsafe { msg_send![super(self), delegate] };
            if !now.is_some_and(|d| d.class().name().to_bytes().starts_with(b"Winit")) {
                let _: () = unsafe { msg_send![super(self), setDelegate: delegate] };
            }
        }

        /// Cmd+Q, the Dock's Quit, logging out: the windows close first, as they do when the browser
        /// itself is asked to quit. Pages may have unsaved changes, and the tabs are kept.
        #[unsafe(method(terminate:))]
        fn terminate(&self, sender: Option<&AnyObject>) {
            match super::get() {
                Some(c) => c.shared.send(ViewId(0), Event::Quit),
                None => unsafe { msg_send![super(self), terminate: sender] },
            }
        }
    }

    unsafe impl CrAppProtocol for Application {
        #[unsafe(method(isHandlingSendEvent))]
        unsafe fn is_handling_send_event(&self) -> Bool {
            Bool::new(self.ivars().get())
        }
    }

    unsafe impl CrAppControlProtocol for Application {
        #[unsafe(method(setHandlingSendEvent:))]
        unsafe fn set_handling_send_event(&self, handling: Bool) {
            self.ivars().set(handling.as_bool());
        }
    }

    unsafe impl CefAppProtocol for Application {}
);

/// Whether the pointer is on the close, minimise or zoom button of the event's window.
fn on_title_button(event: &NSEvent) -> bool {
    let Some(window) = MainThreadMarker::new().and_then(|main| event.window(main)) else { return false };
    let at = event.locationInWindow();
    [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton]
        .into_iter()
        .filter_map(|b| window.standardWindowButton(b))
        .any(|b| b.mouse_inRect(b.convertPoint_fromView(at, None), b.bounds()))
}

/// Keeps a press on one of the window's buttons, and what follows it, if CEF's work came upon it.
fn keep(event: &NSEvent) -> bool {
    let kind = event.r#type();
    let mouse = [NSEventType::LeftMouseDown, NSEventType::LeftMouseDragged, NSEventType::LeftMouseUp].contains(&kind);
    mouse
        && BUSY.get()
        && PRESS.with(|p| {
            let mut kept = p.kept.borrow_mut();
            let keep = !kept.is_empty() || (kind == NSEventType::LeftMouseDown && on_title_button(event));
            if keep {
                kept.push(event.retain());
            }
            keep
        })
}

/// Gives the kept ones back, to be handled next. CEF's work waits from here on, or it would come upon
/// them again.
fn give_back() {
    let kept = PRESS.with(|p| p.kept.take());
    let Some(main) = MainThreadMarker::new().filter(|_| !kept.is_empty()) else { return };
    PRESS.with(|p| p.since.set(Some(Instant::now())));
    for event in kept.iter().rev() {
        NSApplication::sharedApplication(main).postEvent_atStart(event, true);
    }
}

/// Before anything else makes the application object (the window library would).
pub fn create() {
    // SAFETY: the usual way to make the application object, of our class.
    let _: Retained<Application> = unsafe { msg_send![Application::class(), sharedApplication] };
}

/// CEF's work, unless it is being done already (it runs the run loop, where the timer is) or CEF
/// has gone.
pub fn work() {
    if !BUSY.replace(true) {
        cef::do_message_loop_work();
        BUSY.set(false);
        give_back();
    }
}

/// From here on the timer leaves CEF alone.
pub fn stop() {
    BUSY.set(true);
}

/// Ends the program with this, shortly: from the run loop, outside the window library's handlers, and
/// not from within CEF's work, which runs the run loop itself. CEF cannot do what its shutdown waits
/// for while that is still under way, and would then go from under it.
pub fn last(f: impl FnOnce() + 'static) {
    LAST.set(Some(Box::new(f)));
}

/// CEF's work, from a timer of its own: run from inside the window library's handlers, the two would
/// re-enter each other.
pub fn pump() {
    let work = block2::RcBlock::new(|_: std::ptr::NonNull<NSTimer>| {
        super::compositor::keep_see_through();
        super::compositor::keep_pointer();
        super::compositor::keep_bubbles();
        super::compositor::keep_stills();
        if PRESS.with(Press::lasts) {
            return;
        }
        work();
        if !BUSY.get()
            && let Some(last) = LAST.take()
        {
            last();
        }
    });
    // SAFETY: the block only calls CEF, on the main thread, where the timer runs.
    let timer = unsafe { NSTimer::timerWithTimeInterval_repeats_block(0.004, true, &work) };
    // In all modes: pages go on while a window is dragged or a menu is open.
    // SAFETY: the mode is a constant of the system's.
    unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
}
