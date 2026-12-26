//! The short way for page input. A message to the UI makes it redraw its whole window, at the very
//! moment the page's answer needs the GPU; so input that changes nothing in the UI goes straight
//! to the engine, and the UI says beforehand when that is so ([`aim`]).
//!
//! Also keeps track of the keys a page was told are down: each page must hear the release, even if
//! the keyboard has moved on (else Ctrl stays down after Ctrl+T).

use crate::engine::{Command, Input, ViewId};
use iced::window::Id as WindowId;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What may reach one window's page directly.
struct Aim {
    window: WindowId,
    /// The page that may get pointer movement.
    pointer: Option<ViewId>,
    /// The page that may get keys and clicks: it has the keyboard, and nothing of the UI's is open.
    focus: Option<ViewId>,
    /// Where the page area begins, and the pointer's last place in the window.
    corner: (f32, f32),
    place: (f32, f32),
}

struct State {
    aims: Vec<Aim>,
    held: Vec<(u32, ViewId)>,
    /// Keys on their way through the UI, and since when the last one is. Others must not overtake them: a
    /// release before its press leaves the key down for the page, which then repeats it.
    queued: usize,
    queued_at: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State { aims: vec![], held: vec![], queued: 0, queued_at: None });

/// The side tab bar is being dragged wider or narrower: pointer movement goes to the UI.
pub static RESIZING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// A tab is being dragged to another place.
pub static DRAGGING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The left mouse button is down. After a very short click its release comes before the UI knows of the drag
/// that the press began: that drag is none.
pub static LEFT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Ctrl is held: the wheel zooms.
pub static CTRL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The modifier keys held, as `MODIFIER_KEYS`' bits.
static MODIFIERS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// Shift, Ctrl, Alt, Super (the left ones' evdev codes).
const MODIFIER_KEYS: [u32; 4] = [42, 29, 56, 125];

pub fn modifiers(m: iced::keyboard::Modifiers) {
    let bits = [m.shift(), m.control(), m.alt(), m.logo()].iter().enumerate().fold(0, |b, (i, on)| b | (*on as u8) << i);
    MODIFIERS.store(bits, std::sync::atomic::Ordering::Relaxed);
}

/// The modifier keys held now. A page that gets the keyboard with a click (Shift+click on a link, say) must
/// know them first: it was not told when they went down.
pub fn held_modifiers() -> Vec<u32> {
    keys_of(MODIFIERS.load(std::sync::atomic::Ordering::Relaxed))
}

fn keys_of(bits: u8) -> Vec<u32> {
    MODIFIER_KEYS.iter().enumerate().filter(|(i, _)| bits & 1 << i != 0).map(|(_, k)| *k).collect()
}

impl State {
    fn aim(&mut self, window: WindowId) -> &mut Aim {
        let at = match self.aims.iter().position(|a| a.window == window) {
            Some(at) => at,
            None => {
                self.aims.push(Aim { window, pointer: None, focus: None, corner: (0.0, 0.0), place: (0.0, 0.0) });
                self.aims.len() - 1
            }
        };
        &mut self.aims[at]
    }
}

/// From the UI, after everything that happens: which page of a window may be reached directly.
pub fn aim(window: WindowId, pointer: Option<ViewId>, focus: Option<ViewId>) {
    let mut s = STATE.lock().unwrap();
    let aim = s.aim(window);
    (aim.pointer, aim.focus) = (pointer, focus);
}

/// The window has closed.
pub fn forget(window: WindowId) {
    STATE.lock().unwrap().aims.retain(|a| a.window != window);
}

pub fn page_corner(window: WindowId, x: f32, y: f32) {
    STATE.lock().unwrap().aim(window).corner = (x, y);
}

pub fn pointer_at(window: WindowId, x: f32, y: f32) {
    STATE.lock().unwrap().aim(window).place = (x, y);
}

/// The pointer's last place in this window; while a button is held, also outside it.
pub fn pointer_place(window: WindowId) -> iced::Point {
    let (x, y) = STATE.lock().unwrap().aim(window).place;
    iced::Point::new(x, y)
}

/// Whether the pointer is over the browser's own controls, when it is pressed in this window.
pub fn over_controls(window: WindowId) -> bool {
    let mut s = STATE.lock().unwrap();
    let aim = s.aim(window);
    let ((x, y), (left, top)) = (aim.place, aim.corner);
    y < top || x < left
}

/// Which page a piece of input is for, coming from `view`; `None` if it is not to be sent: a key
/// already down, or a release of one the page never saw.
pub fn track(input: &Input, view: ViewId) -> Option<ViewId> {
    let held = &mut STATE.lock().unwrap().held;
    let at = |code: &u32| held.iter().position(|(c, _)| c == code);
    match input {
        Input::Key { code, pressed: true } if at(code).is_some() => None,
        Input::Key { code, pressed: true } => {
            held.push((*code, view));
            Some(view)
        }
        Input::Key { code, pressed: false } => at(code).map(|i| held.remove(i).1),
        _ => Some(view),
    }
}

/// Which page has been told that this key is down.
#[cfg(target_os = "macos")]
pub fn holder(code: u32) -> Option<ViewId> {
    STATE.lock().unwrap().held.iter().find(|(c, _)| *c == code).map(|(_, view)| *view)
}

/// The keys still down, which the caller must release.
pub fn take_held() -> Vec<(u32, ViewId)> {
    std::mem::take(&mut STATE.lock().unwrap().held)
}

/// Sends a key of this window directly, if its page has the keyboard. `false`: the UI must decide.
pub fn key(window: WindowId, code: u32, pressed: bool) -> bool {
    let view = {
        let s = STATE.lock().unwrap();
        // One that got lost on its way must not close this way for good.
        let waits = s.queued > 0 && s.queued_at.is_some_and(|at| at.elapsed() < Duration::from_secs(1));
        s.aims.iter().find(|a| a.window == window).and_then(|a| a.focus).filter(|_| !waits)
    };
    let Some(view) = view else { return false };
    send(Input::Key { code, pressed }, view)
}

/// A key goes through the UI.
pub fn queued() {
    let mut s = STATE.lock().unwrap();
    (s.queued, s.queued_at) = (s.queued + 1, Some(Instant::now()));
}

/// The UI has dealt with one.
pub fn arrived() {
    let mut s = STATE.lock().unwrap();
    s.queued = s.queued.saturating_sub(1);
}

/// Sends pointer input directly, where nothing in the UI depends on it.
pub fn pointer(input: &Input, view: ViewId) -> bool {
    let allowed = {
        let s = STATE.lock().unwrap();
        match input {
            // A right click waits for the desktop's clipboard (see `input_after_clipboard`).
            Input::MouseButton { button: crate::engine::MouseButton::Right, .. } => false,
            Input::MouseButton { .. } => s.aims.iter().any(|a| a.focus == Some(view)),
            _ => s.aims.iter().any(|a| a.pointer == Some(view)),
        }
    };
    allowed && send(input.clone(), view)
}

fn send(input: Input, view: ViewId) -> bool {
    let Some(chromium) = crate::chromium::get() else { return false };
    if let Some(view) = track(&input, view) {
        chromium.send(view, Command::Input(input));
    }
    true
}

/// Until the UI aims again, everything goes through it, in order: a shortcut is on its way that
/// may move the keyboard elsewhere.
pub fn pause() {
    for aim in &mut STATE.lock().unwrap().aims {
        (aim.pointer, aim.focus) = (None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_do_not_overtake() {
        let window = WindowId::unique();
        aim(window, None, Some(ViewId(1)));
        queued();
        // Its press waits in the UI: the release must go the same way.
        assert!(!key(window, 34, false));
        arrived();
        let s = STATE.lock().unwrap();
        assert_eq!((s.queued, s.aims.iter().find(|a| a.window == window).and_then(|a| a.focus)), (0, Some(ViewId(1))));
    }

    #[test]
    fn modifiers_held_for_a_click() {
        let shift_alt = iced::keyboard::Modifiers::SHIFT | iced::keyboard::Modifiers::ALT;
        assert_eq!(keys_of([true, false, true, false].iter().enumerate().fold(0, |b, (i, on)| b | (*on as u8) << i)), [42, 56]);
        modifiers(shift_alt);
        assert_eq!(held_modifiers(), [42, 56]);
        modifiers(iced::keyboard::Modifiers::empty());
        assert!(held_modifiers().is_empty());
    }

    #[test]
    fn each_window_its_own_page() {
        let (a, b) = (WindowId::unique(), WindowId::unique());
        aim(a, Some(ViewId(10)), None);
        aim(b, Some(ViewId(20)), Some(ViewId(20)));
        page_corner(a, 0.0, 80.0);
        pointer_at(a, 300.0, 40.0);
        assert!(over_controls(a));
        // Each has a place of its own.
        pointer_at(b, 20.0, 500.0);
        assert_eq!((pointer_place(a), pointer_place(b)), (iced::Point::new(300.0, 40.0), iced::Point::new(20.0, 500.0)));
        pointer_at(a, 300.0, 400.0);
        assert!(!over_controls(a));
        let s = STATE.lock().unwrap();
        assert!(s.aims.iter().any(|x| x.pointer == Some(ViewId(10))) && s.aims.iter().any(|x| x.pointer == Some(ViewId(20))));
        drop(s);
        forget(a);
        assert!(STATE.lock().unwrap().aims.iter().all(|x| x.window != a));
    }
}
