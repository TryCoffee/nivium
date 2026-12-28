//! Our window on its way into the Dock and back. macOS takes the windows attached to it off the screen
//! first, and a page of Chromium's is one: only our bar would be seen shrinking, and lie in the Dock. So a
//! still picture of the page stands in for it, inside our own window (`shrink` in `mac.rs`).

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSWindow, NSWindowDidDeminiaturizeNotification, NSWindowWillMiniaturizeNotification};
use objc2_foundation::{NSArray, NSNotification, NSNotificationCenter, NSNotificationName};
use std::ptr::NonNull;

/// From here on our windows are watched.
pub fn watch() {
    // SAFETY: names that AppKit exports.
    let names = unsafe { [NSWindowWillMiniaturizeNotification, NSWindowDidDeminiaturizeNotification] };
    tell(names[0], super::compositor::shrink);
    tell(names[1], super::compositor::back);
}

/// At once, on the thread that says it, the main one: what is changed then is still seen shrinking.
fn tell(name: &NSNotificationName, what: fn(&NSWindow)) {
    let told = RcBlock::new(move |note: NonNull<NSNotification>| {
        // SAFETY: a notification is there while it is told of.
        if let Some(window) = unsafe { note.as_ref() }.object().and_then(|w| w.downcast::<NSWindow>().ok()) {
            what(&window);
        }
    });
    // SAFETY: the block takes what the centre hands over. It is there as long as the browser is.
    std::mem::forget(unsafe { NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(Some(name), None, None, &told) });
}

/// The window as it is on the screen, with what other processes draw in it. Private, as WebKit takes its own
/// for swiping back; a program needs nobody's leave for its own windows. `None`: macOS has it no more.
pub fn picture(window: &NSWindow) -> Option<Retained<NSArray<AnyObject>>> {
    type Connection = unsafe extern "C" fn() -> i32;
    type Capture = unsafe extern "C" fn(i32, *const u32, i32, u32) -> *mut NSArray<AnyObject>;
    /// `kCGSCaptureIgnoreGlobalClipShape`, `kCGSWindowCaptureBestResolution`.
    const OPTIONS: u32 = 1 << 11 | 1 << 8;
    let number = u32::try_from(window.windowNumber()).ok()?;
    // SAFETY: the functions' types are those WebKit declares; the list is ours to release.
    unsafe {
        let connection = libc::dlsym(libc::RTLD_DEFAULT, c"CGSMainConnectionID".as_ptr());
        let capture = libc::dlsym(libc::RTLD_DEFAULT, c"CGSHWCaptureWindowList".as_ptr());
        if connection.is_null() || capture.is_null() {
            return None;
        }
        let connection = std::mem::transmute::<*mut libc::c_void, Connection>(connection)();
        let capture = std::mem::transmute::<*mut libc::c_void, Capture>(capture);
        Retained::from_raw(capture(connection, &number, 1, OPTIONS)).filter(|list| list.count() > 0)
    }
}
