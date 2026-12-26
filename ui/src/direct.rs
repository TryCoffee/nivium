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
    /// Those of them that we pressed for the page, because the desktop said that the modifier is held. The user may
    /// hold another key than these (the right one), so its release is not theirs.
    lent: Vec<u32>,
    /// Keys on their way through the UI, and since when the last one is. Others must not overtake them: a
    /// release before its press leaves the key down for the page, which then repeats it.
    queued: usize,
    queued_at: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State { aims: vec![], held: vec![], lent: vec![], queued: 0, queued_at: None });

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

/// From the desktop: which modifiers are held. `false`: keys before this are still on their way through the UI, which
/// must call [`return_modifiers`] after them.
pub fn modifiers(m: iced::keyboard::Modifiers) -> bool {
    let bits = [m.shift(), m.control(), m.alt(), m.logo()].iter().enumerate().fold(0, |b, (i, on)| b | (*on as u8) << i);
    MODIFIERS.store(bits, std::sync::atomic::Ordering::Relaxed);
    let on_time = !STATE.lock().unwrap().waits();
    if on_time {
        return_modifiers();
    }
    on_time
}

/// Lets go of the keys that [`lend_modifiers`] pressed and whose modifiers are over.
pub fn return_modifiers() {
    let on = keys_of(MODIFIERS.load(std::sync::atomic::Ordering::Relaxed));
    let over = STATE.lock().unwrap().take_lent(&on);
    release(over);
}

/// Presses the modifier keys held now, for a page that gets the keyboard with a click (Shift+click on a link,
/// say) or a change of tabs: it was not told when they went down.
pub fn lend_modifiers(view: ViewId) {
    for code in keys_of(MODIFIERS.load(std::sync::atomic::Ordering::Relaxed)) {
        STATE.lock().unwrap().lent.push(code);
        send(Input::Key { code, pressed: true }, view);
    }
}

fn keys_of(bits: u8) -> Vec<u32> {
    MODIFIER_KEYS.iter().enumerate().filter(|(i, _)| bits & 1 << i != 0).map(|(_, k)| *k).collect()
}

impl State {
    /// The keys we pressed whose modifiers are not `on` any more, if they are still down.
    fn take_lent(&mut self, on: &[u32]) -> Vec<(u32, ViewId)> {
        let over: Vec<_> = self.lent.extract_if(.., |code| !on.contains(code)).collect();
        self.held.extract_if(.., |(code, _)| over.contains(code)).collect()
    }

    /// Whether keys are on their way through the UI. One that got lost there must not close the short way for good.
    fn waits(&self) -> bool {
        self.queued > 0 && self.queued_at.is_some_and(|at| at.elapsed() < Duration::from_secs(1))
    }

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

/// Lets go of all keys that pages were told are down.
pub fn release_all() {
    let held = {
        let s = &mut *STATE.lock().unwrap();
        s.lent.clear();
        std::mem::take(&mut s.held)
    };
    release(held);
}

/// Also for a page that is gone: all pages have one keyboard, and a key left down there is down for all of them.
fn release(keys: Vec<(u32, ViewId)>) {
    let Some(chromium) = crate::chromium::get() else { return };
    for (code, view) in keys {
        chromium.send(view, Command::Input(Input::Key { code, pressed: false }));
    }
}

/// Sends a key of this window directly, if its page has the keyboard. `false`: the UI must decide.
pub fn key(window: WindowId, code: u32, pressed: bool) -> bool {
    let view = {
        let s = STATE.lock().unwrap();
        s.aims.iter().find(|a| a.window == window).and_then(|a| a.focus).filter(|_| !s.waits())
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
    fn lent_modifiers_go_with_the_desktops() {
        let (page, shift, ctrl) = (ViewId(1), (42, ViewId(1)), (29, ViewId(1)));
        assert_eq!(keys_of(0b0011), [42, 29]);
        // Ctrl and Shift lent, "a" pressed by the user: letting go of Shift takes back ours only.
        let mut s = State { aims: vec![], held: vec![shift, ctrl, (30, page)], lent: vec![42, 29], queued: 0, queued_at: None };
        assert_eq!(s.take_lent(&keys_of(0b0010)), [shift]);
        assert_eq!((s.held.as_slice(), s.lent.as_slice()), ([ctrl, (30, page)].as_slice(), [29].as_slice()));
        // The user's own key came up first: nothing is left to do.
        s.held.remove(0);
        assert!(s.take_lent(&[]).is_empty() && s.lent.is_empty());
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
