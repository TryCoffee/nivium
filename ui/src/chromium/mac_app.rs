//! What CEF needs of the application on macOS: an `NSApplication` that says when it is handling an
//! event, and its work done from a timer on the main run loop.

use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::{ClassType, DefinedClass, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSEvent};
use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes, NSTimer};
use std::cell::Cell;

define_class!(
    #[unsafe(super(NSApplication))]
    #[name = "TheBrowserApplication"]
    #[ivars = Cell<bool>]
    struct Application;

    impl Application {
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            let was = self.ivars().replace(true);
            let _: () = unsafe { msg_send![super(self), sendEvent: event] };
            self.ivars().set(was);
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

/// CEF's work, from a timer of its own: run from inside the window library's handlers, the two would
/// re-enter each other.
pub fn pump() {
    let work = block2::RcBlock::new(|_: std::ptr::NonNull<NSTimer>| cef::do_message_loop_work());
    // SAFETY: the block only calls CEF, on the main thread, where the timer runs.
    let timer = unsafe { NSTimer::timerWithTimeInterval_repeats_block(0.004, true, &work) };
    // In all modes: pages go on while a window is dragged or a menu is open.
    // SAFETY: the mode is a constant of the system's.
    unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
}
