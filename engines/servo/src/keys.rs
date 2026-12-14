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
