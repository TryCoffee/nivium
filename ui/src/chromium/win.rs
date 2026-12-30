//! Pages on Windows. Each is a window of Chromium's own (Chrome style, which extensions need), made a child of ours
//! and laid over the page area. The UI's picture always lies above it (vendor/wgpu-hal), see-through where nothing of
//! ours is drawn. So "beneath" is only about input here: while something of ours is over the page, the page's
//! window is switched off, the system gives us what is meant for it, and what falls on the page goes on from here.
//! Takes the same orders as the Linux compositor (`compositor.rs`).
//!
//! A helper's page (`remote.rs`) is a window of its process: that one is told where it belongs and whether it has the
//! keyboard, and does it itself (`win.sys.mjs` in `engines/gecko`), so that nothing here ever waits for a helper. Around it
//! lies a frame of ours, which is what we move, switch off and take away: that works whatever the helper does.
//!
//! All of it happens on CEF's UI thread, to which the pages' windows belong. Our own windows belong to another, which
//! must never wait for this one: the system carries messages between a window and its child.

use crate::engine::{Event, ViewId};
use crate::remote;
use crate::remote::protocol::{Input, ToHelper};
use cef::ImplWindow;
use iced::window::Id as WindowId;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::MapWindowPoints;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId, OpenThread, THREAD_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, GetKeyState, MAPVK_VSC_TO_VK_EX, MapVirtualKeyW, SetFocus, VK_CONTROL, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_SHIFT};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// Linux only.
pub const APP_ID_PREFIX: &str = "";
/// Which pages show an extension's popup.
pub static EXTENSION_POPUPS: Mutex<Vec<ViewId>> = Mutex::new(Vec::new());

/// As on Linux.
#[allow(dead_code)]
pub enum ToCompositor {
    Size(ViewId, u32, u32),
    Motion(ViewId, f64, f64),
    Button(ViewId, u32, bool),
    Wheel(f64, f64),
    Leave,
    Key(ViewId, u32, bool),
    Shown(WindowId, ViewId),
    Focus(WindowId),
    Activate(WindowId),
    Expect(ViewId),
    /// A window of the UI's exists: its handle.
    Attach(WindowId, usize, usize),
    Place(WindowId, i32, i32),
    Corner(ViewId),
    DevTools(ViewId),
    Label(ViewId, Option<super::label::Label>),
    Beneath(WindowId, bool, std::sync::mpsc::Sender<()>),
    Detach(WindowId, std::sync::mpsc::Sender<()>),
    Blur(WindowId, Vec<[i32; 4]>),
    Dismiss(ViewId),
    Forget(ViewId),
    Quit,
    /// The UI wants the keyboard (its address bar, a field of a menu).
    KeysToUi(WindowId),
    /// It does no longer.
    KeysToPage(WindowId),
    /// The window of a helper's page.
    Layer(ViewId, u32),
    /// The user has pressed a mouse button there.
    Pressed(ViewId),
    /// Whether the helper with this page has stopped answering, and whether the page is to go away for that.
    Stuck(ViewId, bool, bool),
}

/// A window of the UI's. What it shows and where may be told before the window itself is there.
#[derive(Default)]
struct Screen {
    window: HWND,
    view: Option<ViewId>,
    /// Where the page area begins, in pixels.
    place: (i32, i32),
    beneath: bool,
    /// The UI has the keyboard, not the page.
    typing: bool,
}

#[derive(Default)]
struct Page {
    window: Option<cef::Window>,
    /// Instead of that: a helper's window.
    theirs: Option<HWND>,
    /// Ours around it.
    frame: HWND,
    /// The helper does not answer.
    stuck: bool,
    /// So the UI has something in its place. Over it would not do: the system hands a click to the thread of the lowest window
    /// there, also if that is switched off, and leaves it to that thread to pass it on.
    away: bool,
    /// The helper has been told that it has the keyboard.
    keyboard: bool,
    /// Of the page area, in pixels.
    size: (u32, u32),
    /// Which of our windows it is in.
    on: Option<WindowId>,
    /// The size the UI has been told of.
    painted: (u32, u32),
}

impl Page {
    fn handle(&self) -> Option<HWND> {
        self.theirs.or_else(|| self.window.as_ref().map(|w| HWND(w.window_handle().0.cast())))
    }
}

#[derive(Default)]
struct State {
    screens: HashMap<WindowId, Screen>,
    pages: HashMap<ViewId, Page>,
    events: Option<super::Events>,
    /// The page the pointer is on, and where.
    pointer: Option<(ViewId, f64, f64)>,
    /// The last press handed on, for double clicks: when, where, which button.
    press: Option<(Instant, f64, f64, u32)>,
    /// Frames of pages that are gone.
    frames: Vec<HWND>,
    /// Which threads take their input apart from each other for now, and how often they had been joined.
    apart: HashMap<(u32, u32), u32>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    /// Orders given while one is being carried out: a window that is moved or hidden calls back into CEF, and CEF into us.
    static LATER: RefCell<std::collections::VecDeque<ToCompositor>> = RefCell::default();
    static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A window nobody sees: the parent of pages that are not shown.
    static PARK: std::cell::Cell<HWND> = const { std::cell::Cell::new(HWND(std::ptr::null_mut())) };
    /// The button of an extension was pressed: its popup is the next window that opens. For which page, that one's
    /// window, and when.
    static CORNER: std::cell::Cell<Option<(ViewId, HWND, Instant)>> = const { std::cell::Cell::new(None) };
    /// The extensions' popups that are open.
    static BUBBLES: RefCell<Vec<(ViewId, HWND)>> = const { RefCell::new(Vec::new()) };
}

pub struct Handle {
    pub socket: String,
}

/// Once CEF runs.
pub fn start(events: super::Events) -> Handle {
    super::on_ui(move || {
        STATE.with_borrow_mut(|s| s.events = Some(events));
        // SAFETY: a hook on this very thread, whose function lives as long as the program.
        let _ = unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(seen), None, GetCurrentThreadId()) };
        // SAFETY: the same.
        let _ = unsafe { SetWindowsHookExW(WH_CBT, Some(made), None, GetCurrentThreadId()) };
        // SAFETY: a window of this thread, and a function as above.
        let _ = unsafe { SetWindowSubclass(park(), Some(ending), 0, 0) };
        // SAFETY: a function as above, called on this thread as it looks for messages.
        let _ = unsafe { SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(in_front), 0, 0, WINEVENT_OUTOFCONTEXT) };
    });
    Handle { socket: String::new() }
}

impl Handle {
    pub fn quit(&self) {
        self.send(ToCompositor::Quit);
    }

    pub fn send(&self, message: ToCompositor) {
        // Nobody draws the page's label yet, and the UI must not wait: see above.
        match message {
            ToCompositor::Label(..) => {}
            ToCompositor::Beneath(id, beneath, done) => {
                let _ = done.send(());
                let (tx, _) = std::sync::mpsc::channel();
                super::on_ui(move || on_main(ToCompositor::Beneath(id, beneath, tx)));
            }
            message => super::on_ui(move || on_main(message)),
        }
    }
}

/// Waits for this on the thread of our windows, answering meanwhile what the system asks them on behalf of their children.
pub fn wait(done: std::sync::mpsc::Receiver<()>, most: Duration) {
    let until = Instant::now() + most;
    while let Err(std::sync::mpsc::TryRecvError::Empty) = done.try_recv() {
        if Instant::now() > until {
            return;
        }
        let mut message = MSG::default();
        // SAFETY: takes nothing out of the queue; what other threads have sent is delivered by the call.
        let _ = unsafe { PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE) };
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn park() -> HWND {
    let known = PARK.get();
    if !known.is_invalid() {
        return known;
    }
    // SAFETY: a plain window of a class the system has.
    let made = unsafe {
        CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP, -32000, -32000, 1, 1, None, None, GetModuleHandleW(None).ok().map(Into::into), None)
    };
    let made = made.unwrap_or_default();
    PARK.set(made);
    made
}

/// A new frame for a helper's page.
fn frame() -> HWND {
    const CLASS: windows::core::PCWSTR = w!("NiviumPage");
    // SAFETY: a class with a function that lives as long as the program (the second time it is there already), and a window of it.
    unsafe {
        let instance = GetModuleHandleW(None).ok().map(Into::into);
        RegisterClassExW(&WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(framed), hInstance: instance.unwrap_or_default(), lpszClassName: CLASS, ..Default::default() });
        CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, w!(""), WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, 0, 0, 1, 1, Some(park()), None, instance, None).unwrap_or_default()
    }
}

/// It draws nothing, and has no use for the keyboard.
unsafe extern "system" fn framed(window: HWND, message: u32, more: WPARAM, details: LPARAM) -> LRESULT {
    // SAFETY: a window of this thread, and the one it is in.
    unsafe {
        match message {
            WM_ERASEBKGND => return LRESULT(1),
            WM_SETFOCUS => {
                if let Ok(around) = GetParent(window)
                    && around != park()
                {
                    let _ = SetFocus(Some(around));
                }
            }
            _ => return DefWindowProcW(window, message, more, details),
        }
    }
    LRESULT(0)
}

/// Those that nothing lies in any more. (With a page still in it, this would wait for the helper.)
fn sweep(frames: &mut Vec<HWND>) {
    // SAFETY: windows of this thread.
    frames.retain(|f| unsafe { GetWindow(*f, GW_CHILD).is_ok_and(|child| !child.is_invalid()) || DestroyWindow(*f).is_err() && IsWindow(Some(*f)).as_bool() });
}

/// Chromium has just made the window for this page (on this thread): it becomes a child window before anybody sees it.
pub fn adopt(view: ViewId, window: &mut cef::Window) {
    let handle = HWND(window.window_handle().0.cast());
    // SAFETY: a window of this thread.
    unsafe {
        let style = GetWindowLongPtrW(handle, GWL_STYLE) as u32;
        let style = style & !(WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX).0 | WS_CHILD.0;
        SetWindowLongPtrW(handle, GWL_STYLE, style as isize);
        let _ = SetParent(handle, Some(park()));
        let _ = SetWindowPos(handle, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    window.show();
    let window = window.clone();
    // After what is going on has ended.
    super::on_ui(move || {
        STATE.with_borrow_mut(|s| s.pages.entry(view).or_default().window = Some(window));
        rearrange(view);
    });
}

/// Puts the page where it belongs, if it is on screen.
fn rearrange(view: ViewId) {
    let id = STATE.with_borrow(|s| s.screens.iter().find(|(_, screen)| screen.view == Some(view)).map(|(id, screen)| (*id, screen.place)));
    if let Some((id, (x, y))) = id {
        on_main(ToCompositor::Place(id, x, y));
    }
}

fn on_main(message: ToCompositor) {
    LATER.with_borrow_mut(|later| later.push_back(message));
    if BUSY.replace(true) {
        return;
    }
    while let Some(message) = LATER.with_borrow_mut(|later| later.pop_front()) {
        STATE.with_borrow_mut(|s| carry_out(s, message));
    }
    BUSY.set(false);
}

fn carry_out(s: &mut State, message: ToCompositor) {
    use ToCompositor as C;
    let showing = |s: &State, view: ViewId| s.screens.iter().find(|(_, screen)| screen.view == Some(view)).map(|(id, _)| *id);
    match message {
        C::Attach(id, _, window) => {
            s.screens.entry(id).or_default().window = HWND(window as *mut _);
            arrange(s, id);
        }
        C::Shown(id, view) => {
            s.pages.entry(view).or_default();
            let before = s.screens.entry(id).or_default().view.replace(view);
            // Moved here from another window.
            for (other, screen) in &mut s.screens {
                if *other != id && screen.view == Some(view) {
                    screen.view = None;
                }
            }
            if before != Some(view) {
                s.screens.entry(id).or_default().typing = false;
                if let Some((view, page)) = before.and_then(|b| Some((b, s.pages.get_mut(&b)?))) {
                    detach(view, page);
                }
            }
            arrange(s, id);
            keyboard(s, id);
        }
        C::Layer(view, window) => {
            let page = s.pages.entry(view).or_default();
            (page.theirs, page.on, page.painted) = (Some(HWND(window as usize as *mut _)), None, (0, 0));
            (page.keyboard, page.stuck, page.away) = (false, false, false);
            if page.frame.is_invalid() {
                page.frame = frame();
            }
            if let Some(id) = showing(s, view) {
                arrange(s, id);
                keyboard(s, id);
            }
        }
        C::Pressed(view) => clicked(s, view),
        C::Stuck(view, stuck, away) => {
            let id = showing(s, view);
            let window = id.and_then(|id| s.screens.get(&id)).map(|screen| screen.window);
            let Some(page) = s.pages.get_mut(&view) else { return };
            let Some(theirs) = page.theirs.filter(|_| (page.stuck, page.away) != (stuck, away)) else { return };
            (page.stuck, page.away, page.keyboard) = (stuck, away, false);
            // A window and its child take their input from one queue: a click that the helper never takes out of it would
            // keep all that follow from our windows.
            // SAFETY: questions about windows and threads, and orders about these threads' input.
            unsafe {
                // Of helpers that are gone.
                s.apart.retain(|(its, _), _| OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, *its).is_ok_and(|t| CloseHandle(t).is_ok()));
                let its = GetWindowThreadProcessId(theirs, None);
                for ours in [Some(GetCurrentThreadId()), window.map(|w| GetWindowThreadProcessId(w, None))].into_iter().flatten() {
                    let joined = s.apart.entry((its, ours)).or_default();
                    if stuck {
                        while *joined < 100 && AttachThreadInput(its, ours, false).as_bool() {
                            *joined += 1;
                        }
                    } else {
                        for _ in 0..std::mem::take(joined) {
                            let _ = AttachThreadInput(its, ours, true);
                        }
                    }
                }
            }
            if let Some(id) = id {
                arrange(s, id);
                keyboard(s, id);
            }
        }
        C::Size(view, width, height) => {
            s.pages.entry(view).or_default().size = (width, height);
            if let Some(id) = showing(s, view) {
                arrange(s, id);
            }
        }
        C::Place(id, x, y) => {
            s.screens.entry(id).or_default().place = (x, y);
            arrange(s, id);
        }
        C::Beneath(id, beneath, _) => {
            s.screens.entry(id).or_default().beneath = beneath;
            arrange(s, id);
            keyboard(s, id);
        }
        C::KeysToUi(id) => {
            s.screens.entry(id).or_default().typing = true;
            keyboard(s, id);
        }
        C::KeysToPage(id) => {
            s.screens.entry(id).or_default().typing = false;
            keyboard(s, id);
        }
        // Our window has the keyboard again: the page, if it was the page that had it.
        C::Focus(id) => keyboard(s, id),
        C::Activate(id) => {
            if let Some(screen) = s.screens.get(&id) {
                // SAFETY: a window of ours, or none.
                let _ = unsafe { SetForegroundWindow(screen.window) };
            }
        }
        C::Motion(view, x, y) => {
            s.pointer = Some((view, x, y));
            pass(s, WM_MOUSEMOVE, 0);
        }
        C::Button(view, button, pressed) => {
            if s.pointer.is_none_or(|p| p.0 != view) {
                return;
            }
            let (_, x, y) = s.pointer.unwrap();
            // A click on the page gives it the keyboard.
            if pressed && let Some(id) = showing(s, view) {
                s.screens.entry(id).or_default().typing = false;
                if s.pages.get(&view).is_some_and(|p| p.theirs.is_some()) {
                    keyboard(s, id);
                } else if let Some(page) = s.pages.get(&view).and_then(Page::handle) {
                    // SAFETY: a window of this thread.
                    let _ = unsafe { SetFocus(Some(page)) };
                }
            }
            let double = pressed && s.press.take_if(|(at, px, py, b)| at.elapsed() < Duration::from_millis(500) && (x - *px).abs() < 4.0 && (y - *py).abs() < 4.0 && *b == button).is_some();
            if pressed && !double {
                s.press = Some((Instant::now(), x, y, button));
            }
            let (message, more) = match (button, pressed, double) {
                (0x110, true, false) => (WM_LBUTTONDOWN, 1),
                (0x110, true, true) => (WM_LBUTTONDBLCLK, 1),
                (0x110, false, _) => (WM_LBUTTONUP, 0),
                (0x111, true, false) => (WM_RBUTTONDOWN, 2),
                (0x111, true, true) => (WM_RBUTTONDBLCLK, 2),
                (0x111, false, _) => (WM_RBUTTONUP, 0),
                (0x112, true, false) => (WM_MBUTTONDOWN, 16),
                (0x112, true, true) => (WM_MBUTTONDBLCLK, 16),
                (0x112, false, _) => (WM_MBUTTONUP, 0),
                (b, true, _) => (WM_XBUTTONDOWN, if b == 0x113 { 1 << 16 | 0x20 } else { 2 << 16 | 0x40 }),
                (b, false, _) => (WM_XBUTTONUP, if b == 0x113 { 1 << 16 } else { 2 << 16 }),
            };
            pass(s, message, more);
        }
        C::Wheel(dx, dy) => {
            // 40 pixels are a line here, three of them a notch (120).
            if dy != 0.0 {
                pass(s, WM_MOUSEWHEEL, (dy.clamp(-3000.0, 3000.0) as i16 as u16 as usize) << 16);
            }
            if dx != 0.0 {
                pass(s, WM_MOUSEHWHEEL, (-dx.clamp(-3000.0, 3000.0) as i16 as u16 as usize) << 16);
            }
        }
        C::Leave => s.pointer = None,
        C::Key(view, code, pressed) => {
            let Some(page) = s.pages.get(&view).and_then(Page::handle) else { return };
            if let Some(id) = showing(s, view) {
                s.screens.entry(id).or_default().typing = false;
                keyboard(s, id);
            }
            let (scan, extended) = scan_code(code);
            // SAFETY: messages of the keyboard's, to a window of this thread.
            unsafe {
                let key = MapVirtualKeyW(scan | if extended { 0xe000 } else { 0 }, MAPVK_VSC_TO_VK_EX);
                let details = 1 | scan << 16 | (extended as u32) << 24 | if pressed { 0 } else { 3 << 30 };
                let _ = PostMessageW(Some(page), if pressed { WM_KEYDOWN } else { WM_KEYUP }, WPARAM(key as usize), LPARAM(details as i32 as isize));
            }
        }
        C::Corner(view) => CORNER.set(s.pages.get(&view).and_then(Page::handle).map(|page| (view, page, Instant::now()))),
        C::Dismiss(view) => {
            for (_, bubble) in BUBBLES.with_borrow(|b| b.iter().filter(|(v, _)| *v == view).copied().collect::<Vec<_>>()) {
                // SAFETY: asks a window of this thread to close.
                let _ = unsafe { PostMessageW(Some(bubble), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            }
        }
        C::Detach(id, done) => {
            if let Some(screen) = s.screens.remove(&id)
                && let Some((view, page)) = screen.view.and_then(|v| Some((v, s.pages.get_mut(&v)?)))
            {
                // Our window is about to be gone, and what is in it goes with it.
                detach(view, page);
            }
            let _ = done.send(());
        }
        C::Forget(view) => {
            EXTENSION_POPUPS.lock().unwrap().retain(|v| *v != view);
            if let Some(mut page) = s.pages.remove(&view) {
                detach(view, &mut page);
                s.frames.extend(Some(page.frame).filter(|f| !f.is_invalid()));
            }
            sweep(&mut s.frames);
            for screen in s.screens.values_mut().filter(|screen| screen.view == Some(view)) {
                screen.view = None;
            }
        }
        C::Quit => {
            s.pages.iter_mut().for_each(|(view, page)| detach(*view, page));
            s.pages.clear();
            s.screens.clear();
        }
        _ => {}
    }
}

/// evdev's number of a key to the one Windows' keyboards send.
fn scan_code(code: u32) -> (u32, bool) {
    match code {
        96 => (0x1c, true),
        97 => (0x1d, true),
        98 => (0x35, true),
        99 => (0x37, true),
        100 => (0x38, true),
        102..=111 => ([0x47, 0x48, 0x49, 0x4b, 0x4d, 0x4f, 0x50, 0x51, 0x52, 0x53][code as usize - 102], true),
        125 => (0x5b, true),
        126 => (0x5c, true),
        127 => (0x5d, true),
        code => (code, false),
    }
}

/// Hands on to the page what our window got in its place: a message of the mouse's, at the pointer.
fn pass(s: &State, message: u32, more: usize) {
    let Some((view, x, y)) = s.pointer else { return };
    let Some(page) = s.pages.get(&view).filter(|p| !p.stuck).and_then(Page::handle) else { return };
    let mut at = POINT { x: x as i32, y: y as i32 };
    // SAFETY: messages of the mouse's, to a window of this thread.
    unsafe {
        // The wheel's say where on the screen, all others where in the window.
        if message == WM_MOUSEWHEEL || message == WM_MOUSEHWHEEL {
            MapWindowPoints(Some(page), None, std::slice::from_mut(&mut at));
        }
        let held = [(VK_LBUTTON, 1), (VK_RBUTTON, 2), (VK_SHIFT, 4), (VK_CONTROL, 8), (VK_MBUTTON, 16)];
        let held = held.iter().filter(|(key, _)| GetKeyState(key.0 as i32) < 0).fold(0, |all, (_, bit)| all | bit);
        let at = (at.x as i16 as u16 as u32 | (at.y as i16 as u16 as u32) << 16) as i32 as isize;
        let _ = PostMessageW(Some(page), message, WPARAM(more | held), LPARAM(at));
    }
}

/// The keyboard to the page or to the UI, if our window is the one in use.
fn keyboard(s: &mut State, id: WindowId) {
    let Some(screen) = s.screens.get(&id).filter(|s| !s.window.is_invalid()) else { return };
    // SAFETY: a question about a window.
    let used = unsafe { GetForegroundWindow() } == screen.window;
    let ours = screen.typing || screen.beneath;
    if let Some((view, page)) = screen.view.and_then(|v| Some((v, s.pages.get_mut(&v)?))).filter(|(_, p)| p.theirs.is_some() && p.on == Some(id)) {
        if page.stuck {
            if used {
                // SAFETY: a window of ours.
                let _ = unsafe { SetFocus(Some(screen.window)) };
            }
            return;
        }
        let in_use = used && !screen.typing;
        // While something of ours is over the page, we get the keys (it knows: `Put`), but it is still the page in use: a
        // dropdown would close, and scripts would hear that the user has left. Also if it has them already: the system may
        // have given them to our window since.
        if in_use != page.keyboard || in_use && !screen.beneath {
            remote::tell(view, |view| ToHelper::Input { view, input: Input::Focus(in_use) });
        }
        page.keyboard = in_use;
        return;
    }
    let page = screen.view.and_then(|v| s.pages.get(&v)).filter(|p| p.on == Some(id)).and_then(Page::handle);
    // SAFETY: windows of ours, or none.
    unsafe {
        if !used {
            return;
        }
        let to = page.filter(|_| !ours).unwrap_or(screen.window);
        let now = GetFocus();
        // Within the page is fine, too.
        if now != to && (to == screen.window || !IsChild(to, now).as_bool()) {
            let _ = SetFocus(Some(to));
        }
    }
}

fn detach(view: ViewId, page: &mut Page) {
    if page.theirs.is_some() {
        page.keyboard = false;
        if page.on.take().is_some() {
            // SAFETY: two windows of this thread.
            let _ = unsafe { SetParent(page.frame, Some(park())) };
            remote::tell(view, |view| ToHelper::Put { view, on: None, window: 0, at: [0; 4], under: false });
        }
        return;
    }
    let (Some(handle), Some(window)) = (page.handle(), &mut page.window) else { return };
    if page.on.take().is_some() {
        // SAFETY: a window of this thread.
        unsafe {
            let _ = SetParent(handle, Some(park()));
        }
        window.hide();
    }
}

/// Puts the page of this window where it belongs.
fn arrange(s: &mut State, id: WindowId) {
    let Some(screen) = s.screens.get(&id) else { return };
    let Some(view) = screen.view.filter(|_| !screen.window.is_invalid()) else { return };
    let Some(page) = s.pages.get_mut(&view) else { return };
    let ((x, y), (w, h)) = (screen.place, page.size);
    let Some(handle) = page.handle().filter(|_| w > 0 && h > 0) else { return };
    if page.theirs.is_some() {
        // SAFETY: a frame of this thread, and a live window.
        unsafe {
            page.on = Some(id);
            let around = if page.away { park() } else { screen.window };
            if GetParent(page.frame).ok() != Some(around) {
                let _ = SetParent(page.frame, Some(around));
            }
            let _ = SetWindowPos(page.frame, Some(HWND_TOP), x, y, w as i32, h as i32, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let _ = EnableWindow(page.frame, !screen.beneath);
        }
        let number = |window: HWND| window.0 as usize as u64;
        let (on, window, under) = (Some(number(page.frame)), number(screen.window), screen.beneath);
        remote::tell(view, |view| ToHelper::Put { view, on, window, at: [0, 0, w as i32, h as i32], under });
    } else {
        // SAFETY: two live windows, one of them of this thread.
        unsafe {
            if page.on != Some(id) {
                let _ = SetParent(handle, Some(screen.window));
            }
            let _ = SetWindowPos(handle, Some(HWND_TOP), x, y, w as i32, h as i32, SWP_NOACTIVATE);
            let _ = EnableWindow(handle, !screen.beneath);
            if page.on.replace(id) != Some(id) {
                page.window.as_mut().unwrap().show();
            }
        }
    }
    // The UI leaves a hole for the page from here on.
    if std::mem::replace(&mut page.painted, (w, h)) != (w, h) {
        tell(&s.events, view, Event::Painted(w, h));
    }
}

fn tell(events: &Option<super::Events>, view: ViewId, event: Event) {
    if let Some(events) = events
        && let Some(to) = events.lock().unwrap().as_ref()
    {
        let _ = to.unbounded_send((view, event));
    }
}

/// A window of Chromium's own that is about to be closed: not to be seen or clicked meanwhile.
pub fn hide(window: usize) {
    // SAFETY: a window of this thread.
    unsafe {
        let _ = SetWindowPos(HWND(window as *mut _), None, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW);
    }
}

/// Every message this thread takes out of its queue. A press on a page: the UI is told, which does not see it.
unsafe extern "system" fn seen(code: i32, taken: WPARAM, message: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && taken.0 == PM_REMOVE.0 as usize {
        // SAFETY: the system says so of this argument.
        let message = unsafe { &*(message.0 as *const MSG) };
        if [WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN, WM_XBUTTONDOWN].contains(&message.message) {
            pressed(message.hwnd);
        }
    }
    // SAFETY: as every hook must.
    unsafe { CallNextHookEx(None, code, taken, message) }
}

fn pressed(on: HWND) {
    STATE.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return };
        // SAFETY: a question about two windows.
        let page = s.pages.iter().find(|(_, p)| p.handle().is_some_and(|h| h == on || unsafe { IsChild(h, on) }.as_bool())).map(|(v, _)| *v);
        if let Some(view) = page {
            clicked(&mut s, view);
        }
    });
}

fn clicked(s: &mut State, view: ViewId) {
    let Some(page) = s.pages.get(&view) else { return };
    let (Some(id), theirs) = (page.on, page.theirs.is_some()) else { return };
    // If something of ours is over the page, it came from the UI, which knows.
    let Some(screen) = s.screens.get_mut(&id).filter(|screen| !screen.beneath) else { return };
    screen.typing = false;
    tell(&s.events, view, Event::Pressed);
    if theirs {
        keyboard(s, id);
    }
}

/// Another window is in front now, of any program: a helper's page does not notice by itself.
unsafe extern "system" fn in_front(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let screens = STATE.with(|s| s.try_borrow().map(|s| s.screens.keys().copied().collect::<Vec<_>>()).unwrap_or_default());
    screens.into_iter().for_each(|id| on_main(ToCompositor::Focus(id)));
}

/// Every window of a program hears that it has to end; one that is always there passes it on.
unsafe extern "system" fn ending(window: HWND, message: u32, more: WPARAM, details: LPARAM, _: usize, _: usize) -> LRESULT {
    if message == WM_ENDSESSION && more.0 != 0 {
        STATE.with(|s| {
            if let Ok(s) = s.try_borrow() {
                // An installer that needs our files says so (ENDSESSION_CLOSEAPP).
                tell(&s.events, ViewId(0), Event::Ended { update: details.0 & 1 != 0 });
            }
        });
    }
    // SAFETY: as every such function must.
    unsafe { DefSubclassProc(window, message, more, details) }
}

/// What is about to happen to windows of this thread. An extension's popup opens where Chromium's toolbar, which is not
/// there, would be: from its first moment on it is kept under the right end of ours.
unsafe extern "system" fn made(code: i32, window: WPARAM, more: LPARAM) -> LRESULT {
    if code == HCBT_CREATEWND as i32
        && let Some((view, page, _)) = CORNER.get().filter(|(_, _, since)| since.elapsed() < Duration::from_secs(5))
    {
        let window = HWND(window.0 as *mut _);
        let mut class = [0; 32];
        // SAFETY: a window that is just being made on this thread.
        unsafe {
            let length = GetClassNameW(window, &mut class) as usize;
            let class = String::from_utf16_lossy(&class[..length]);
            if class == "Chrome_WidgetWin_1" && GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_CHILD.0 == 0 {
                let _ = SetWindowSubclass(window, Some(popup), view.0 as usize, page.0 as usize);
            }
        }
    }
    // SAFETY: as every hook must.
    unsafe { CallNextHookEx(None, code, window, more) }
}

fn closed(view: ViewId, bubble: HWND) {
    let known = BUBBLES.with_borrow_mut(|b| {
        let before = b.len();
        b.retain(|(_, w)| *w != bubble);
        b.len() < before
    });
    if known {
        // The press on the extension's button that has closed it must not open it again when the button is let go.
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            let mut open = EXTENSION_POPUPS.lock().unwrap();
            if let Some(i) = open.iter().position(|v| *v == view) {
                open.remove(i);
            }
        });
    }
}

/// Lower than this is not a popup but the strip with a link's address.
const STRIP: i32 = 40;

unsafe extern "system" fn popup(window: HWND, message: u32, more: WPARAM, details: LPARAM, view: usize, page: usize) -> LRESULT {
    let view = ViewId(view as _);
    // SAFETY: windows of this thread; what `details` points to is as the system says for each message.
    unsafe {
        let height = || {
            let mut area = RECT::default();
            let _ = GetWindowRect(window, &mut area);
            area.bottom - area.top
        };
        match message {
            WM_WINDOWPOSCHANGING => {
                let result = DefSubclassProc(window, message, more, details);
                let to = &mut *(details.0 as *mut WINDOWPOS);
                let mut now = RECT::default();
                let _ = GetWindowRect(window, &mut now);
                let (width, height) = if to.flags.contains(SWP_NOSIZE) { (now.right - now.left, now.bottom - now.top) } else { (to.cx, to.cy) };
                let mut area = RECT::default();
                if height > STRIP && GetWindowRect(HWND(page as *mut _), &mut area).is_ok() {
                    (to.x, to.y) = (area.right - width, area.top);
                    to.flags &= !SWP_NOMOVE;
                }
                return result;
            }
            WM_WINDOWPOSCHANGED => {
                let done = (*(details.0 as *const WINDOWPOS)).flags;
                if done.contains(SWP_HIDEWINDOW) {
                    closed(view, window);
                } else if height() > STRIP && IsWindowVisible(window).as_bool() && !BUBBLES.with_borrow(|b| b.contains(&(view, window))) {
                    // Not only as it is shown: it may get its size after that.
                    CORNER.set(None);
                    BUBBLES.with_borrow_mut(|b| b.push((view, window)));
                    EXTENSION_POPUPS.lock().unwrap().push(view);
                }
            }
            WM_NCDESTROY => {
                closed(view, window);
                let _ = RemoveWindowSubclass(window, Some(popup), view.0 as usize);
            }
            _ => {}
        }
        DefSubclassProc(window, message, more, details)
    }
}
