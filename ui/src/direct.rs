//! The short way for page input. A message to the UI makes it redraw its whole window, at the very
//! moment the page's answer needs the GPU; so input that changes nothing in the UI goes straight
//! to the engine, and the UI says beforehand when that is so ([`aim`]).
//!
//! Also keeps track of the keys a page was told are down: each page must hear the release, even if
//! the keyboard has moved on (else Ctrl stays down after Ctrl+T).

use crate::engine::{Command, Input, ViewId};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

struct State {
    /// The page that may get pointer movement directly.
    pointer: Option<ViewId>,
    /// The page that may get keys and clicks directly: it has the keyboard, and nothing of the
    /// UI's is open.
    focus: Option<ViewId>,
    held: Vec<(u32, ViewId)>,
    /// Keys on their way through the UI, and since when the last one is. Others must not overtake them: a
    /// release before its press leaves the key down for the page, which then repeats it.
    queued: usize,
    queued_at: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State { pointer: None, focus: None, held: vec![], queued: 0, queued_at: None });

/// The pointer's last place in the window, and where the page area begins (`f32` bits).
static POINTER: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static PAGE: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

/// The side tab bar is being dragged wider or narrower: pointer movement goes to the UI.
pub static RESIZING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// A tab is being dragged to another place.
pub static DRAGGING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The left mouse button is down. After a very short click its release comes before the UI knows of the drag
/// that the press began: that drag is none.
pub static LEFT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Ctrl is held: the wheel zooms.
pub static CTRL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From the UI, after everything that happens: which page may be reached directly.
pub fn aim(pointer: Option<ViewId>, focus: Option<ViewId>) {
    let mut s = STATE.lock().unwrap();
    (s.pointer, s.focus) = (pointer, focus);
}

pub fn page_corner(x: f32, y: f32) {
    PAGE[0].store(x.to_bits(), Ordering::Relaxed);
    PAGE[1].store(y.to_bits(), Ordering::Relaxed);
}

pub fn pointer_at(x: f32, y: f32) {
    POINTER[0].store(x.to_bits(), Ordering::Relaxed);
    POINTER[1].store(y.to_bits(), Ordering::Relaxed);
}

/// The pointer's last place in the window.
pub fn pointer_place() -> iced::Point {
    let get = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
    iced::Point::new(get(&POINTER[0]), get(&POINTER[1]))
}

/// Whether the pointer is over the browser's own controls.
pub fn over_controls() -> bool {
    let get = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
    get(&POINTER[1]) < get(&PAGE[1]) || get(&POINTER[0]) < get(&PAGE[0])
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

/// The keys still down, which the caller must release.
pub fn take_held() -> Vec<(u32, ViewId)> {
    std::mem::take(&mut STATE.lock().unwrap().held)
}

/// Sends a key directly, if the page has the keyboard. `false`: the UI must decide.
pub fn key(code: u32, pressed: bool) -> bool {
    let view = {
        let s = STATE.lock().unwrap();
        // One that got lost on its way must not close this way for good.
        let waits = s.queued > 0 && s.queued_at.is_some_and(|at| at.elapsed() < Duration::from_secs(1));
        s.focus.filter(|_| !waits)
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
            Input::MouseButton { button: crate::engine::MouseButton::Right, .. } => None,
            Input::MouseButton { .. } => s.focus,
            _ => s.pointer,
        }
    };
    allowed == Some(view) && send(input.clone(), view)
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
    aim(None, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_do_not_overtake() {
        aim(None, Some(ViewId(1)));
        queued();
        // Its press waits in the UI: the release must go the same way.
        assert!(!key(34, false));
        arrived();
        let s = STATE.lock().unwrap();
        assert_eq!((s.queued, s.focus), (0, Some(ViewId(1))));
    }
}
