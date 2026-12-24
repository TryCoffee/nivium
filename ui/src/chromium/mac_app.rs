//! What CEF needs of the application on macOS: an `NSApplication` that says when it is handling an
//! event, and its work done from a timer on the main run loop.

use crate::engine::{Event, ViewId};
use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{ClassType, DefinedClass, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSEvent, NSEventType};
use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes, NSTimer};
use std::cell::Cell;

thread_local! {
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

define_class!(
    #[unsafe(super(NSApplication))]
    #[name = "TheBrowserApplication"]
    #[ivars = Cell<bool>]
    struct Application;

    impl Application {
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            let kind = event.r#type();
            if kind == NSEventType::LeftMouseDown || kind == NSEventType::RightMouseDown || kind == NSEventType::OtherMouseDown {
                super::compositor::pressed(event.windowNumber());
            }
            let was = self.ivars().replace(true);
            let _: () = unsafe { msg_send![super(self), sendEvent: event] };
            self.ivars().set(was);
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
    }
}

/// From here on the timer leaves CEF alone.
pub fn stop() {
    BUSY.set(true);
}

/// Runs this shortly, from the run loop: outside the window library's handlers.
pub fn soon(f: impl Fn() + 'static) {
    let block = block2::RcBlock::new(move |_: std::ptr::NonNull<NSTimer>| f());
    // SAFETY: a timer of the main run loop, made and fired on the main thread.
    let timer = unsafe { NSTimer::timerWithTimeInterval_repeats_block(0.05, false, &block) };
    unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
}

/// CEF's work, from a timer of its own: run from inside the window library's handlers, the two would
/// re-enter each other.
pub fn pump() {
    let work = block2::RcBlock::new(|_: std::ptr::NonNull<NSTimer>| {
        super::compositor::keep_see_through();
        super::compositor::keep_pointer();
        super::compositor::keep_bubbles();
        work();
    });
    // SAFETY: the block only calls CEF, on the main thread, where the timer runs.
    let timer = unsafe { NSTimer::timerWithTimeInterval_repeats_block(0.004, true, &work) };
    // In all modes: pages go on while a window is dragged or a menu is open.
    // SAFETY: the mode is a constant of the system's.
    unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
}
