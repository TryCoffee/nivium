//! What a page window answers differently from Chromium's other windows.
//!
//! It never becomes the "main" window (the keyboard is still its own): ours stays that, and with it
//! keeps its close, minimise and zoom buttons in colour.
//!
//! And it has square top corners. macOS rounds them as it does any window's, and Chromium
//! keeps its own window frame whatever the style mask says: so its window and frame classes are
//! given answers of their own to the (private) questions about corner radius. The bottom corners
//! stay round, as our window's own are.

use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{ffi, msg_send, sel};
use objc2_app_kit::NSWindow;
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::OnceLock;

/// Chromium's own answer, for its other windows.
static CAN_BE_MAIN: OnceLock<Imp> = OnceLock::new();

unsafe extern "C-unwind" fn can_be_main(this: &AnyObject, sel: Sel) -> Bool {
    if is_page(this) {
        return Bool::NO;
    }
    match CAN_BE_MAIN.get() {
        // SAFETY: the implementation this one took the place of, of the same method.
        Some(imp) => unsafe { std::mem::transmute::<Imp, unsafe extern "C-unwind" fn(&AnyObject, Sel) -> Bool>(*imp)(this, sel) },
        None => Bool::YES,
    }
}

thread_local! {
    /// The page windows; Chromium's other windows (bubbles) keep their corners.
    static PAGES: RefCell<HashSet<usize>> = RefCell::default();
}

/// What the class would have answered without ours.
unsafe fn usual(this: &AnyObject, sel: Sel) -> f64 {
    // SAFETY: called only for classes whose superclass answers this.
    unsafe {
        let mut class = this.class();
        // Past the class ours was added to (and any made on top of it by key-value observing).
        while let Some(up) = class.superclass() {
            let ours = class.name().to_bytes().starts_with(b"Cef");
            class = up;
            if ours {
                break;
            }
        }
        match class.instance_method(sel) {
            Some(method) => std::mem::transmute::<Imp, unsafe extern "C-unwind" fn(&AnyObject, Sel) -> f64>(method.implementation())(this, sel),
            None => 0.0,
        }
    }
}

fn is_page(window: *const AnyObject) -> bool {
    PAGES.with_borrow(|p| p.contains(&(window as usize)))
}

unsafe extern "C-unwind" fn of_window(this: &AnyObject, sel: Sel) -> f64 {
    if is_page(this) { 0.0 } else { unsafe { usual(this, sel) } }
}

unsafe extern "C-unwind" fn of_bottom(this: &AnyObject, sel: Sel) -> f64 {
    // As round as our window's.
    if is_page(this) { 16.0 } else { unsafe { usual(this, sel) } }
}

unsafe extern "C-unwind" fn of_frame(this: &AnyObject, sel: Sel) -> f64 {
    // SAFETY: a frame view's `window`.
    let window: *const AnyObject = unsafe { msg_send![this, window] };
    if is_page(window) { 0.0 } else { unsafe { usual(this, sel) } }
}

fn add(class: &AnyClass, sel: Sel, answer: unsafe extern "C-unwind" fn(&AnyObject, Sel) -> f64) {
    // SAFETY: the signature (a `CGFloat`, no arguments) is that of the method. A class that has it
    // already is left as it is.
    unsafe {
        let imp = std::mem::transmute::<unsafe extern "C-unwind" fn(&AnyObject, Sel) -> f64, Imp>(answer);
        ffi::class_addMethod(class as *const AnyClass as *mut AnyClass, sel, imp, c"d@:".as_ptr());
    }
}

pub fn adjust(window: &NSWindow) {
    PAGES.with_borrow_mut(|p| p.insert(window as *const NSWindow as usize));
    // SAFETY: a window's own messages; `class` is the one Chromium declared, not an observing subclass.
    unsafe {
        let class: &AnyClass = msg_send![window, class];
        if CAN_BE_MAIN.get().is_none()
            && let Some(method) = class.instance_method(sel!(canBecomeMainWindow))
        {
            let _ = CAN_BE_MAIN.set(method.implementation());
            let ours = std::mem::transmute::<unsafe extern "C-unwind" fn(&AnyObject, Sel) -> Bool, Imp>(can_be_main);
            ffi::class_replaceMethod(class as *const AnyClass as *mut AnyClass, sel!(canBecomeMainWindow), ours, c"B@:".as_ptr());
        }
        add(class, sel!(_cornerRadius), of_window);
        add(class, sel!(_topCornerRadius), of_window);
        add(class, sel!(_bottomCornerRadius), of_bottom);
        let Some(content) = window.contentView() else { return };
        let Some(frame) = content.superview() else { return };
        let class: &AnyClass = msg_send![&*frame, class];
        add(class, sel!(_cornerRadius), of_frame);
        let changes: bool = msg_send![window, respondsToSelector: sel!(_cornerMaskChanged)];
        if changes {
            let _: () = msg_send![window, _cornerMaskChanged];
        }
    }
}

/// The window is gone: another may get its address.
pub fn forget(window: &NSWindow) {
    PAGES.with_borrow_mut(|p| p.remove(&(window as *const NSWindow as usize)));
}
