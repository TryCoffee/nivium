//! Chromium's own program on Linux (`engines/chromium/main.rs`), the other end of `near.rs`: starts CEF, does what the browser
//! says, one message after the other, and ends with it. Its pages are windows in the browser's compositor. Unlike the other
//! engines' programs it is not locked in: Chromium locks in the processes that run pages itself, and does by itself much of
//! what those leave to the browser (sharing the screen, notifications, media keys).

use super::wire::{FromChromium, Start, ToChromium};
use super::*;
use crate::pick;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::sync::mpsc::{Sender, channel};

pub use crate::remote::protocol::APP_ID_PREFIX;

static OUT: OnceLock<Mutex<File>> = OnceLock::new();
/// Whoever waits for [`ToChromium::Ready`].
static READY: Mutex<Option<Sender<()>>> = Mutex::new(None);
/// The browser's own downloads that it still wants.
static WANTED: Mutex<Vec<u64>> = Mutex::new(vec![]);

pub fn tell(message: FromChromium) {
    let line = match serde_json::to_string(&message) {
        Ok(line) => line + "\n",
        Err(e) => return eprintln!("the browser cannot be told something: {e}"),
    };
    if let Some(out) = OUT.get() {
        let _ = out.lock().unwrap().write_all(line.as_bytes());
    }
}

/// What the browser's compositor has to know, as elsewhere where that is in the same process.
pub enum ToCompositor {
    DevTools(ViewId),
    Refocus(ViewId),
    Dismiss(ViewId),
    Forget(ViewId),
}

pub struct Handle;

impl Handle {
    pub fn send(&self, message: ToCompositor) {
        match message {
            ToCompositor::DevTools(view) => {
                let (ready, wait) = channel();
                *READY.lock().unwrap() = Some(ready);
                tell(FromChromium::Tools(view));
                let _ = wait.recv_timeout(Duration::from_millis(500));
            }
            ToCompositor::Refocus(view) => tell(FromChromium::Refocus(view)),
            ToCompositor::Dismiss(view) => tell(FromChromium::Dismiss(view)),
            ToCompositor::Forget(view) => tell(FromChromium::Forget(view)),
        }
    }
}

/// The browser shows where a link leads (`label.rs`).
pub fn hover(view: ViewId, address: String) {
    tell(FromChromium::Link(view, address));
}

/// Takes the two ends of the line for itself: what else in here prints something, or reads, gets others. The processes that
/// Chromium starts do not get them either, or the browser would not notice the end of this one.
fn take_line() -> std::io::Result<(File, File)> {
    let null = File::options().read(true).open("/dev/null")?;
    // SAFETY: descriptors 0 to 2, which are there, and new ones of our own.
    unsafe {
        let ends = [0, 1].map(|end| libc::fcntl(end, libc::F_DUPFD_CLOEXEC, 10));
        if ends.iter().any(|end| *end < 0) || libc::dup2(null.as_raw_fd(), 0) < 0 || libc::dup2(2, 1) < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok((File::from_raw_fd(ends[0]), File::from_raw_fd(ends[1])))
    }
}

/// One Chromium at a time has the profile. The one before may still be putting things away: Chromium itself would hand that one
/// its address, and end.
fn alone() -> Result<File, String> {
    let file = File::create(data_dir().with_file_name("chromium.lock")).map_err(|e| format!("no access to its data folder: {e}"))?;
    let until = std::time::Instant::now() + Duration::from_secs(15);
    while file.try_lock().is_err() {
        if std::time::Instant::now() > until {
            return Err("another Chromium has its data".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(file)
}

fn begin(socket: &str) -> Result<(), String> {
    let (ready_tx, ready) = channel();
    let mut app = BrowserApp::new(Some(ready_tx));
    let root = data_dir();
    let settings = Settings {
        // CEF's own thread for its work; this one reads what the browser says.
        multi_threaded_message_loop: 1,
        root_cache_path: root.to_string_lossy().as_ref().into(),
        cache_path: root.join("default").to_string_lossy().as_ref().into(),
        persist_session_cookies: 1,
        ..Default::default()
    };
    // Chromium connects to the display named here while it starts; the programs it starts later belong to the desktop's.
    let desktop = std::env::var_os("WAYLAND_DISPLAY").ok_or("not a Wayland session")?;
    // SAFETY: the variable is there already, so glibc only puts another pointer in its place, which others may read meanwhile.
    unsafe { std::env::set_var("WAYLAND_DISPLAY", socket) };
    let args = Args::new();
    let ok = initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), std::ptr::null_mut()) == 1;
    let up = ok && ready.recv_timeout(Duration::from_secs(15)).is_ok();
    // SAFETY: as above.
    unsafe { std::env::set_var("WAYLAND_DISPLAY", desktop) };
    if up { Ok(()) } else { Err("CEF did not start".into()) }
}

/// The program, but for CEF's helper processes (`subprocess`).
pub fn run() -> Result<(), String> {
    let (from, to) = take_line().map_err(|e| e.to_string())?;
    let _ = OUT.set(Mutex::new(to));
    // Before any other thread, or file: it takes two descriptors by their numbers.
    if let Err(e) = devtools::prepare() {
        eprintln!("extension buttons will not work: {e}");
    }
    let mut messages = BufReader::new(from).lines().map_while(Result::ok).filter_map(|line| {
        serde_json::from_str::<ToChromium>(&line).inspect_err(|e| eprintln!("not understood ({e})")).ok()
    });
    let Some(ToChromium::Start(start)) = messages.next() else { return Err("this is a part of Nivium, which starts it".into()) };
    let _alone = alone()?;
    let root = data_dir();
    std::fs::create_dir_all(&root).map_err(|e| format!("no access to its data folder: {e}"))?;
    let filters = root.with_file_name("filters");
    blocker::follow(filters.clone());
    privacy::prepare(&root);
    let Start { socket, number, widevine, blocker: block, privacy: wanted, search, plain, opened, protected: ask, window } = start;
    blocker::configure(block.on, &block.allowed, &block.parts);
    privacy::set_search_name(search);
    plain.iter().for_each(|url| privacy::allow_plain(url));
    opened.iter().for_each(|url| privacy::open_anyway(url));
    protected::allow(ask);
    if widevine {
        protected::has_it();
    }
    pick::set_window(window);
    let shared = Arc::new(Shared { next_download: number.into(), ..Default::default() });
    let _ = CHROMIUM.set(Chromium { compositor: Handle, shared: shared.clone() });
    let c = get().unwrap();
    privacy::want(wanted);
    begin(&socket)?;
    run_glib();
    page_scripts();
    uncover::watch_sockets();
    extensions::watch(shared);
    on_ui(|| {
        let context = request_context_get_global_context();
        context.iter().for_each(privacy::apply);
        tell(FromChromium::Up(context.is_some_and(|context| privacy::resists(&context))));
    });
    for message in messages {
        if let ToChromium::Quit = message {
            break;
        }
        handle(c, message, &filters);
    }
    shutdown(false);
    Ok(())
}

fn handle(c: &'static Chromium, message: ToChromium, filters: &std::path::Path) {
    match message {
        ToChromium::Start(_) | ToChromium::Quit => {}
        ToChromium::Size(size) => LAST_SIZE.store(size, std::sync::atomic::Ordering::Relaxed),
        ToChromium::Do(view, command) => c.send(view, command),
        ToChromium::Shown(view) => c.wake(view),
        ToChromium::Fill { view, origin, username, password } => c.shared.fill_login(view, &origin, username, password),
        ToChromium::CancelDownload(id) => c.cancel_download(id),
        ToChromium::WhoAsks(others) => c.who_asks(others),
        ToChromium::Privacy(wanted) => c.configure(wanted),
        ToChromium::Blocker(b) => blocker::configure(b.on, &b.allowed, &b.parts),
        ToChromium::Rules => {
            let filters = filters.to_owned();
            std::thread::spawn(move || blocker::renewed(&filters));
        }
        ToChromium::Search(name) => privacy::set_search_name(name),
        ToChromium::Plain(url) => privacy::allow_plain(&url),
        ToChromium::Opened(url) => privacy::open_anyway(&url),
        ToChromium::Protected(on) => protected::allow(on),
        ToChromium::Window(handle) => pick::set_window(handle),
        ToChromium::Ask { number, wanted, on } => {
            std::thread::spawn(move || {
                let answer = if on { follow(wanted) } else { ask::ask(wanted) };
                tell(FromChromium::Answered { number, answer });
            });
        }
        ToChromium::Get { number, url } => {
            WANTED.lock().unwrap().push(number);
            std::thread::spawn(move || {
                for part in fetch::parts(&url) {
                    if !WANTED.lock().unwrap().contains(&number) {
                        return;
                    }
                    tell(FromChromium::Part { number, part });
                }
                WANTED.lock().unwrap().retain(|n| *n != number);
            });
        }
        ToChromium::Enough(number) => WANTED.lock().unwrap().retain(|n| *n != number),
        ToChromium::Ping => on_ui(|| tell(FromChromium::Pong)),
        ToChromium::Ready => drop(READY.lock().unwrap().take().map(|ready| ready.send(()))),
        ToChromium::Rest => {
            if c.shared.rests() {
                tell(FromChromium::Rested);
            }
        }
    }
}

fn follow(wanted: crate::http::Request) -> Result<crate::http::Answer, String> {
    let agent = wanted.headers.into_iter().find(|(name, _)| name == "User-Agent").map(|(_, agent)| agent);
    let body = fetch_with(&wanted.url, agent).ok_or("the download did not finish")?;
    Ok(crate::http::Answer { status: 200, etag: String::new(), body })
}

/// Runs GLib's main loop. Parts of Chromium (screen sharing, for one) wait for their D-Bus answers
/// there; Chromium's own browser runs it on its main thread, which here does something else.
fn run_glib() {
    #[link(name = "glib-2.0")]
    unsafe extern "C" {
        fn g_main_loop_new(context: *mut libc::c_void, is_running: libc::c_int) -> *mut libc::c_void;
        fn g_main_loop_run(main_loop: *mut libc::c_void);
    }
    let run = || {
        // SAFETY: plain GLib calls; no context means the default one. The loop runs for as long as
        // the process does.
        unsafe { g_main_loop_run(g_main_loop_new(std::ptr::null_mut(), 0)) }
    };
    std::thread::Builder::new().name("glib".into()).spawn(run).expect("glib thread");
}
