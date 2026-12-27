//! When Chromium itself runs (Linux). It starts at once if it is the engine for new pages; else once something needs it:
//! with Gecko's pages only, it would take 100 MB for nothing. Our compositor, which shows every engine's pages, is there
//! in any case. Whatever is for Chromium goes through [`post`] and waits here until it is up.
//!
//! It starts and ends on one thread of its own, as CEF wants, so that the window never waits for it.

use super::*;
use std::ffi::OsString;
use std::sync::mpsc::{Receiver, Sender, channel};

pub type Work = Box<dyn FnOnce() + Send>;

enum State {
    /// Not running, with what waits for it.
    Off(Vec<Work>),
    Starting(Vec<Work>),
    Up,
    /// It could not start, or has ended: nothing will be done any more.
    Gone,
}

enum Order {
    Start(Sender<Result<bool, String>>),
    End(Sender<()>),
}

static STATE: Mutex<State> = Mutex::new(State::Off(vec![]));
static ORDERS: OnceLock<Mutex<Sender<Order>>> = OnceLock::new();
/// The desktop's own display, which this process and the programs it starts belong to.
static DESKTOP: OnceLock<OsString> = OnceLock::new();

pub fn desktop() -> Option<&'static OsString> {
    DESKTOP.get()
}

/// To be called once, before anything else here. `socket`: our compositor's.
pub fn prepare(socket: String, desktop: OsString, root: std::path::PathBuf) {
    let _ = DESKTOP.set(desktop);
    let (tx, orders) = channel();
    let _ = ORDERS.set(Mutex::new(tx));
    std::thread::Builder::new().name("chromium".into()).spawn(move || run(orders, &socket, &root)).expect("Chromium's thread");
}

fn run(orders: Receiver<Order>, socket: &str, root: &std::path::Path) {
    let mut up = false;
    for order in orders {
        match order {
            Order::Start(done) => {
                let began = begin(socket, root);
                up = matches!(began, Ok(true));
                if up {
                    run_glib();
                    page_scripts();
                    uncover::watch_sockets();
                }
                let mut state = STATE.lock().unwrap();
                match std::mem::replace(&mut *state, if up { State::Up } else { State::Gone }) {
                    State::Off(waiting) | State::Starting(waiting) if up => waiting.into_iter().for_each(post_now),
                    _ => {}
                }
                drop(state);
                let _ = done.send(began);
            }
            Order::End(done) => {
                if up {
                    cef::shutdown();
                }
                let _ = done.send(());
                return;
            }
        }
    }
}

/// `false`: another browser is running, and has the address now.
fn begin(socket: &str, root: &std::path::Path) -> Result<bool, String> {
    let (ready_tx, ready) = channel();
    let mut app = BrowserApp::new(Some(ready_tx));
    let settings = Settings {
        // CEF's own thread for its work: the UI's event loop never waits for it, nor it for the UI.
        multi_threaded_message_loop: 1,
        root_cache_path: root.to_string_lossy().as_ref().into(),
        cache_path: root.join("default").to_string_lossy().as_ref().into(),
        persist_session_cookies: 1,
        ..Default::default()
    };
    // Chromium connects to the display named here while it starts; everything else belongs to the desktop's, so it goes
    // back once CEF reports that it is up. The UI is connected by then or not yet started, and the programs we start are
    // told the desktop's (`downloads::program`).
    // SAFETY: the variable is there already (`start` has looked), so glibc only puts another pointer in its place, which
    // others may read meanwhile.
    unsafe { std::env::set_var("WAYLAND_DISPLAY", socket) };
    let args = Args::new();
    let ok = initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), std::ptr::null_mut()) == 1;
    let up = ok && ready.recv_timeout(Duration::from_secs(15)).is_ok();
    // SAFETY: as above.
    unsafe { std::env::set_var("WAYLAND_DISPLAY", desktop().unwrap()) };
    match up {
        true => Ok(true),
        false if !ok && get_exit_code() == Resultcode::NORMAL_EXIT_PROCESS_NOTIFIED.get_raw() as i32 => Ok(false),
        false => Err("CEF did not start".into()),
    }
}

fn order<T>(make: impl FnOnce(Sender<T>) -> Order) -> Receiver<T> {
    let (done, answer) = channel();
    if let Some(orders) = ORDERS.get() {
        let _ = orders.lock().unwrap().send(make(done));
    }
    answer
}

/// `false`: it is starting, up or gone already.
fn starts() -> bool {
    let mut state = STATE.lock().unwrap();
    let State::Off(waiting) = &mut *state else { return false };
    *state = State::Starting(std::mem::take(waiting));
    true
}

/// Starts it and waits for that.
pub fn start() -> Result<bool, String> {
    starts();
    order(Order::Start).recv().unwrap_or_else(|_| Err("CEF did not start".into()))
}

/// Something cannot be done without it: it starts now, if it does not run. Nobody waits here.
pub fn need() {
    if !starts() {
        return;
    }
    let began = order(Order::Start);
    std::thread::spawn(move || {
        let why = match began.recv() {
            Ok(Ok(true)) => return,
            Ok(Err(e)) => e,
            _ => "it did not start".into(),
        };
        eprintln!("Chromium is not available: {why}");
        failed(why);
        // Those that wait for their pages.
        if let Some(c) = get() {
            let views: Vec<_> = c.shared.views.lock().unwrap().keys().copied().collect();
            views.into_iter().for_each(|view| c.shared.send(view, unavailable()));
        }
    });
}

pub fn is_up() -> bool {
    matches!(*STATE.lock().unwrap(), State::Up)
}

pub fn post(work: Work) {
    match &mut *STATE.lock().unwrap() {
        State::Off(waiting) | State::Starting(waiting) => waiting.push(work),
        State::Up => post_now(work),
        State::Gone => {}
    }
}

/// The browser ends: from here on it does not start any more. Whether it runs (one that is just starting is waited for).
pub fn last_call() -> bool {
    let patience = std::time::Instant::now() + Duration::from_secs(16);
    loop {
        let mut state = STATE.lock().unwrap();
        match &*state {
            State::Up => return true,
            State::Starting(_) if std::time::Instant::now() < patience => {}
            _ => {
                *state = State::Gone;
                return false;
            }
        }
        drop(state);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Ends it, and waits for that.
pub fn end() {
    let _ = order(Order::End).recv();
}
