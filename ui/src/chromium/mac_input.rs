//! Input for the pages of helper processes (`mac.rs`): what the window library leaves out of its events is
//! noted here from the system's own, and what only the system knows (key codes, text) is put back.

use crate::remote::protocol::{Input, ToHelper};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

/// A key as the system told of it: what it types, what it would without Ctrl and Cmd, and which of those were down.
#[derive(Clone, Default)]
struct Typed {
    text: String,
    plain: String,
    keys: u8,
}

thread_local! {
    /// By the Mac's code of the key.
    static TYPED: RefCell<HashMap<u16, Typed>> = RefCell::default();
    static CLICKS: Cell<u8> = const { Cell::new(1) };
}

/// The Mac's codes of keys, at their place in Linux's (as `keys.rs` has them); 255: none.
const CODES: [u8; 128] = [
    255, 53, 18, 19, 20, 21, 23, 22, 26, 28, 25, 29, 27, 24, 51, 48, // Esc 1-0 - = Backspace Tab
    12, 13, 14, 15, 17, 16, 32, 34, 31, 35, 33, 30, 36, 59, // Q-P [ ] Enter Ctrl
    0, 1, 2, 3, 5, 4, 38, 40, 37, 41, 39, 50, 56, 42, // A-L ; ' ` Shift backslash
    6, 7, 8, 9, 11, 45, 46, 43, 47, 44, 60, 67, 58, 49, 57, // Z-M , . / Shift * Alt Space Caps
    122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 71, 255, // F1-F10 NumLock (Clear)
    89, 91, 92, 78, 86, 87, 88, 69, 83, 84, 85, 82, 65, 255, 255, 10, // the number pad, then the key beside Shift
    103, 111, 255, 255, 255, 255, 255, 255, 255, // F11 F12
    76, 62, 75, 255, 61, 255, 115, 126, 116, 123, 124, 119, 125, 121, 114, 117, // Enter Ctrl / Alt Home ... Delete
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 55, 54, 110, // Cmd Cmd Menu
];

/// Shift, Ctrl, Alt (Option), Cmd, as `protocol::Input` has them.
fn held(flags: NSEventModifierFlags) -> u8 {
    [NSEventModifierFlags::Shift, NSEventModifierFlags::Control, NSEventModifierFlags::Option, NSEventModifierFlags::Command]
        .iter()
        .enumerate()
        .fold(0, |bits, (i, flag)| bits | (flags.contains(*flag) as u8) << i)
}

pub fn modifiers() -> u8 {
    held(NSEvent::modifierFlags_class())
}

pub fn clicks() -> u8 {
    CLICKS.get()
}

/// Every event the application gets, before the window library does.
pub fn note(event: &NSEvent) {
    match event.r#type() {
        NSEventType::LeftMouseDown | NSEventType::RightMouseDown | NSEventType::OtherMouseDown => CLICKS.set(event.clickCount().clamp(1, 3) as u8),
        NSEventType::KeyDown => {
            let of = |text: Option<objc2::rc::Retained<objc2_foundation::NSString>>| text.map(|t| t.to_string()).unwrap_or_default();
            let typed = Typed { text: of(event.characters()), plain: of(event.charactersIgnoringModifiers()), keys: held(event.modifierFlags()) };
            let code = event.keyCode();
            TYPED.with_borrow_mut(|t| t.insert(code, typed));
            // A held key: the UI tells pages of the first press only.
            if event.isARepeat()
                && let Some(linux) = CODES.iter().position(|c| *c as u16 == code)
                && let Some(view) = crate::direct::holder(linux as u32)
            {
                crate::remote::tell(view, |view| ToHelper::Input { view, input: key(linux as u32, true, true) });
            }
        }
        NSEventType::KeyUp | NSEventType::FlagsChanged => TYPED.with_borrow_mut(|t| t.entry(event.keyCode()).or_default().keys = held(event.modifierFlags())),
        _ => {}
    }
}

/// A key by its Linux code, with what it types.
pub fn key(code: u32, pressed: bool, repeat: bool) -> Input {
    let code = CODES.get(code as usize).copied().unwrap_or(255) as u16;
    let typed = TYPED.with_borrow(|t| t.get(&code).cloned()).unwrap_or_default();
    Input::Key { code, pressed, repeat, text: typed.text, plain: typed.plain, keys: typed.keys }
}

#[cfg(test)]
mod tests {
    #[test]
    fn codes() {
        use iced::keyboard::key::{Code, Physical};
        for (key, code) in [(Code::KeyA, 0), (Code::KeyM, 46), (Code::Space, 49), (Code::Enter, 36), (Code::F10, 109), (Code::NumpadDecimal, 65), (Code::F12, 111), (Code::ArrowUp, 126), (Code::Delete, 117), (Code::SuperLeft, 55), (Code::IntlBackslash, 10), (Code::ShiftRight, 60), (Code::NumpadDivide, 75), (Code::Digit0, 29), (Code::Backquote, 50)] {
            assert_eq!(super::CODES[crate::keys::evdev(Physical::Code(key)).unwrap() as usize], code, "{key:?}");
        }
    }
}
