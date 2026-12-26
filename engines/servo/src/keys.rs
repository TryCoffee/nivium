//! Keys, from the window system's names to the web's.

use servo::{Code, Key, KeyState, KeyboardEvent, Location, Modifiers, NamedKey};
use winit::event::{ElementState, KeyEvent};
use winit::keyboard::{Key as WKey, KeyLocation, ModifiersState, NamedKey as WNamed, PhysicalKey};

pub fn modifiers(m: ModifiersState) -> Modifiers {
    let mut out = Modifiers::empty();
    out.set(Modifiers::CONTROL, m.control_key());
    out.set(Modifiers::SHIFT, m.shift_key());
    out.set(Modifiers::ALT, m.alt_key());
    out.set(Modifiers::META, m.super_key());
    out
}

pub fn event(e: &KeyEvent, m: ModifiersState) -> KeyboardEvent {
    let key = match &e.logical_key {
        WKey::Character(text) => Key::Character(text.to_string()),
        WKey::Named(WNamed::Space) => Key::Character(" ".into()),
        WKey::Named(WNamed::Super) => Key::Named(NamedKey::Meta),
        WKey::Dead(_) => Key::Named(NamedKey::Dead),
        // Both follow the names of the web's own specification.
        WKey::Named(named) => format!("{named:?}").parse().map_or(Key::Named(NamedKey::Unidentified), Key::Named),
        WKey::Unidentified(_) => Key::Named(NamedKey::Unidentified),
    };
    let code = match e.physical_key {
        PhysicalKey::Code(code) => format!("{code:?}").replace("Super", "Meta").parse().unwrap_or(Code::Unidentified),
        PhysicalKey::Unidentified(_) => Code::Unidentified,
    };
    let location = match e.location {
        KeyLocation::Standard => Location::Standard,
        KeyLocation::Left => Location::Left,
        KeyLocation::Right => Location::Right,
        KeyLocation::Numpad => Location::Numpad,
    };
    let state = if e.state == ElementState::Pressed { KeyState::Down } else { KeyState::Up };
    KeyboardEvent::new_without_event(state, key, code, location, modifiers(m), e.repeat, false)
}

/// Shift 1, Ctrl 2, Alt 4, Cmd 8 (`protocol::Input`).
#[cfg(target_os = "macos")]
pub fn held(keys: u8) -> Modifiers {
    let mut out = Modifiers::empty();
    for (i, key) in [Modifiers::SHIFT, Modifiers::CONTROL, Modifiers::ALT, Modifiers::META].into_iter().enumerate() {
        out.set(key, keys & 1 << i != 0);
    }
    out
}

/// The Mac's numbers of keys, as pages know them (as in engines/gecko/app/content/mac.sys.mjs).
#[cfg(target_os = "macos")]
const CODES: &str = "0 KeyA 1 KeyS 2 KeyD 3 KeyF 4 KeyH 5 KeyG 6 KeyZ 7 KeyX 8 KeyC 9 KeyV 10 IntlBackslash 11 KeyB 12 KeyQ 13 KeyW 14 KeyE 15 KeyR \
    16 KeyY 17 KeyT 18 Digit1 19 Digit2 20 Digit3 21 Digit4 22 Digit6 23 Digit5 24 Equal 25 Digit9 26 Digit7 27 Minus 28 Digit8 29 Digit0 30 BracketRight \
    31 KeyO 32 KeyU 33 BracketLeft 34 KeyI 35 KeyP 36 Enter 37 KeyL 38 KeyJ 39 Quote 40 KeyK 41 Semicolon 42 Backslash 43 Comma 44 Slash 45 KeyN 46 KeyM \
    47 Period 48 Tab 49 Space 50 Backquote 51 Backspace 53 Escape 54 MetaRight 55 MetaLeft 56 ShiftLeft 57 CapsLock 58 AltLeft 59 ControlLeft 60 ShiftRight \
    61 AltRight 62 ControlRight 65 NumpadDecimal 67 NumpadMultiply 69 NumpadAdd 71 NumLock 75 NumpadDivide 76 NumpadEnter 78 NumpadSubtract 82 Numpad0 \
    83 Numpad1 84 Numpad2 85 Numpad3 86 Numpad4 87 Numpad5 88 Numpad6 89 Numpad7 91 Numpad8 92 Numpad9 96 F5 97 F6 98 F7 99 F3 100 F8 101 F9 103 F11 \
    109 F10 111 F12 114 Insert 115 Home 116 PageUp 117 Delete 118 F4 119 End 120 F2 121 PageDown 122 F1 123 ArrowLeft 124 ArrowRight 125 ArrowDown 126 ArrowUp";

#[cfg(target_os = "macos")]
pub fn typed(number: u16, pressed: bool, repeat: bool, text: &str, plain: &str, keys: u8) -> Option<KeyboardEvent> {
    let mut words = CODES.split_whitespace();
    let name = loop {
        let (code, name) = (words.next()?, words.next()?);
        if code.parse() == Ok(number) {
            break name;
        }
    };
    let types = |s: &str| s.chars().next().is_some_and(|c| c >= ' ' && c != '\u{7f}' && !('\u{f700}'..='\u{f8ff}').contains(&c));
    let key = if types(text) {
        Key::Character(if keys & 10 != 0 && !plain.is_empty() { plain } else { text }.to_owned())
    } else if keys & 2 != 0 && types(plain) {
        Key::Character(plain.to_owned())
    } else {
        let side = name.trim_end_matches("Left").trim_end_matches("Right");
        let name = if ["Shift", "Control", "Alt", "Meta"].contains(&side) { side } else { name.trim_start_matches("Numpad") };
        Key::Named(name.parse().unwrap_or(NamedKey::Unidentified))
    };
    let location = if name.starts_with("Numpad") {
        Location::Numpad
    } else if name.starts_with("Arrow") || !(name.ends_with("Left") || name.ends_with("Right")) || name.starts_with("Bracket") {
        Location::Standard
    } else if name.ends_with("Left") {
        Location::Left
    } else {
        Location::Right
    };
    // Option that makes another letter counts as that letter.
    let keys = if keys & 4 != 0 && keys & 10 == 0 && types(text) && text != plain { keys & !4 } else { keys };
    let state = if pressed { KeyState::Down } else { KeyState::Up };
    Some(KeyboardEvent::new_without_event(state, key, name.parse().unwrap_or(Code::Unidentified), location, held(keys), repeat, false))
}
