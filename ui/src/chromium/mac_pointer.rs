//! The pointer over our own window while a page's window has the keyboard. macOS then tells the
//! window library nothing of the mouse moving over ours, and does not apply the pointer it asks for:
//! so our window tracks the mouse always, and its pointer is set from here.

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{AnyThread, ClassType, MainThreadMarker, ffi, msg_send, sel};
use objc2_app_kit::{NSApplication, NSCursor, NSEvent, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindow};
use objc2_foundation::NSRect;
use std::cell::RefCell;

thread_local! {
    /// The pointer a view of ours asked for when last asked.
    static ASKED: RefCell<Option<Retained<NSCursor>>> = RefCell::default();
}

/// `addCursorRect:cursor:` of our view: notes the pointer, then does as usual.
unsafe extern "C-unwind" fn add_cursor_rect(this: &AnyObject, sel: Sel, rect: NSRect, cursor: &NSCursor) {
    // SAFETY: the pointer is alive during the call.
    ASKED.set(unsafe { Retained::retain(cursor as *const NSCursor as *mut NSCursor) });
    if let Some(method) = NSView::class().instance_method(sel) {
        // SAFETY: the implementation of the same method in the superclass.
        unsafe { std::mem::transmute::<Imp, unsafe extern "C-unwind" fn(&AnyObject, Sel, NSRect, &NSCursor)>(method.implementation())(this, sel, rect, cursor) }
    }
}

/// Once per window of ours: its view hears of the mouse also while the window has no keyboard.
pub fn watch(view: &NSView) {
    let options = NSTrackingAreaOptions::MouseMoved | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect;
    // SAFETY: the owner is the view itself, which handles `mouseMoved:`; the area lives as long as it.
    unsafe {
        let area = NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), view.bounds(), options, Some(view), None);
        view.addTrackingArea(&area);
        let class: &AnyClass = msg_send![view, class];
        let imp = std::mem::transmute::<unsafe extern "C-unwind" fn(&AnyObject, Sel, NSRect, &NSCursor), Imp>(add_cursor_rect);
        // A class that has the method already is left as it is.
        ffi::class_addMethod(class as *const AnyClass as *mut AnyClass, sel!(addCursorRect:cursor:), imp, c"v@:{CGRect={CGPoint=dd}{CGSize=dd}}@".as_ptr());
    }
}

/// With the mouse over one of these windows of ours, and the keyboard elsewhere in the app: its
/// pointer. Called all the time, as the page's window keeps setting its own.
pub fn keep<'a>(mut windows: impl Iterator<Item = &'a Retained<NSWindow>>) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if !NSApplication::sharedApplication(mtm).isActive() {
        return;
    }
    let under = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(NSEvent::mouseLocation(), 0, mtm);
    let Some(window) = windows.find(|w| w.windowNumber() == under && !w.isKeyWindow()) else { return };
    let Some(view) = window.contentView() else { return };
    ASKED.set(None);
    // SAFETY: the view says which pointer it wants by adding its rectangle.
    let _: () = unsafe { msg_send![&*view, resetCursorRects] };
    if let Some(cursor) = ASKED.take() {
        cursor.set();
    }
}
