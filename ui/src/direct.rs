//! The short way for page input. A message to the UI makes it redraw its whole window, at the very
//! moment the page's answer needs the GPU; so input that changes nothing in the UI goes straight
//! to the engine, and the UI says beforehand when that is so ([`aim`]).
//!
//! Also keeps track of the keys a page was told are down: each page must hear the release, even if
//! the keyboard has moved on (else Ctrl stays down after Ctrl+T).

use crate::engine::{Command, Input, ViewId};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

struct State {
    /// The page that may get pointer movement directly.
    pointer: Option<ViewId>,
    /// The page that may get keys and clicks directly: it has the keyboard, and nothing of the
    /// UI's is open.
    focus: Option<ViewId>,
    held: Vec<(u32, ViewId)>,
}

static STATE: Mutex<State> = Mutex::new(State { pointer: None, focus: None, held: vec![] });

/// The pointer's last height in the window, and where the page area begins (`f32` bits).
static POINTER_Y: AtomicU32 = AtomicU32::new(0);
static PAGE_TOP: AtomicU32 = AtomicU32::new(0);

/// From the UI, after everything that happens: which page may be reached directly.
pub fn aim(pointer: Option<ViewId>, focus: Option<ViewId>) {
    let mut s = STATE.lock().unwrap();
    (s.pointer, s.focus) = (pointer, focus);
}

pub fn page_top(y: f32) {
    PAGE_TOP.store(y.to_bits(), Ordering::Relaxed);
}

pub fn pointer_at(y: f32) {
    POINTER_Y.store(y.to_bits(), Ordering::Relaxed);
}

/// Whether the pointer is over the browser's own controls.
pub fn over_controls() -> bool {
    f32::from_bits(POINTER_Y.load(Ordering::Relaxed)) < f32::from_bits(PAGE_TOP.load(Ordering::Relaxed))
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
    let Some(view) = STATE.lock().unwrap().focus else { return false };
    send(Input::Key { code, pressed }, view)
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
