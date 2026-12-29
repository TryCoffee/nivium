//! The Chromium engine: CEF in this process, drawing into our own Wayland compositor
//! (`compositor.rs`), which passes its finished GPU buffers on to the desktop (`desktop.rs`): no
//! capture, no copy, no UI redraw.
//!
//! Start-up order matters: `subprocess()` first in `main` (CEF runs its helper processes from this
//! binary), then `start()` (compositor, then CEF pointed at it), then the UI.

pub mod ask;
mod asks;
#[cfg(target_os = "linux")]
pub mod compositor;
// The same orders, carried out with AppKit.
#[cfg(target_os = "macos")]
#[path = "mac.rs"]
pub mod compositor;
#[cfg(windows)]
#[path = "win.rs"]
pub mod compositor;
#[cfg(target_os = "linux")]
mod desktop;
#[cfg(target_os = "macos")]
mod mac_app;
#[cfg(target_os = "macos")]
use compositor as mac;
#[cfg(target_os = "macos")]
mod mac_input;
#[cfg(target_os = "macos")]
mod mac_page;
#[cfg(target_os = "macos")]
mod mac_pointer;
#[cfg(target_os = "macos")]
mod mac_still;
mod devtools;
mod download;
mod extensions;
pub mod fetch;
mod hide;
mod leave;
pub mod label;
#[cfg(target_os = "linux")]
pub mod life;
mod logins;
pub mod protected;
pub mod privacy;
mod uncover;

use crate::engine::{Command, EngineKind, Event, Input, MouseButton, ViewId};
use crate::profile;
use cef::{args::Args, *};
use compositor::ToCompositor;
use iced::futures::channel::mpsc;
use crate::blocker::{self, Verdict};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

type Events = Arc<Mutex<Option<mpsc::UnboundedSender<(ViewId, Event)>>>>;

static CHROMIUM: OnceLock<Chromium> = OnceLock::new();

/// Chromium is shutting down: no new requests of ours (starting one then crashes it).
static ENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The size the last page was told, width << 32 | height.
static LAST_SIZE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Browsers (CEF's) that exist: ours and Chromium's own. CEF must not shut down before all are gone.
static ALIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static FAILURE: OnceLock<String> = OnceLock::new();

/// Why there is no Chromium, if there is none.
pub fn failure() -> Option<&'static str> {
    FAILURE.get().map(String::as_str)
}

pub fn failed(why: String) {
    let _ = FAILURE.set(why);
}

/// The data folders of all engines.
fn data_dirs() -> impl Iterator<Item = std::path::PathBuf> {
    let others = EngineKind::ALL.into_iter().filter(|e| *e != EngineKind::Chromium);
    std::iter::once(data_dir()).chain(others.map(crate::remote::data_dir))
}

/// Before the engines start: deletes what is not to be there any more.
fn clear_old(clear: bool) -> Result<(), String> {
    for dir in data_dirs() {
        let cleared = if clear { profile::clear(&dir) } else { profile::finish_clearing(&dir) };
        cleared.map_err(|e| format!("the old data cannot be deleted: {e}"))?;
        profile::forget_visits(&dir);
    }
    // Of Servo, an engine here until 0.4.0: cookies and the like that nothing reads.
    let _ = std::fs::remove_dir_all(data_dir().with_file_name("servo"));
    Ok(())
}

pub fn get() -> Option<&'static Chromium> {
    CHROMIUM.get()
}

pub struct Chromium {
    compositor: compositor::Handle,
    shared: Arc<Shared>,
    lock: Mutex<Option<profile::Lock>>,
}

struct Shared {
    events: Events,
    views: Mutex<HashMap<ViewId, View>>,
    downloads: Mutex<Vec<download::Active>>,
    next_download: std::sync::atomic::AtomicU64,
    asks: Mutex<Vec<asks::Pending>>,
    questions: Mutex<Vec<leave::Question>>,
    parting: Mutex<Vec<leave::Parting>>,
    next_ask: std::sync::atomic::AtomicU64,
}

#[derive(Default)]
struct View {
    browser: Option<Browser>,
    /// Commands that arrived before the page existed.
    pending: Vec<Command>,
    private: bool,
    created: bool,
    last_find: String,
    /// The user asked for another page (its address is shown already), and none has come yet.
    awaited: bool,
    /// The page has been sent to the first place where that is.
    found: bool,
    /// Hosts whose requests were blocked on the current page.
    blocked: HashSet<String>,
    /// What its site has been given or refused, as last told to the UI.
    permissions: Vec<(crate::engine::Permission, bool)>,
    /// It has shown a page.
    shown: bool,
    /// Its tab is closed; it only waits for its downloads.
    closing: bool,
    /// Since when it is on its way to an empty page, to be closed there (`leave.rs`); it has got there.
    leaving: Option<std::time::Instant>,
    empty: bool,
    /// The https address we sent the tab to, until it answers.
    hoping: Option<String>,
    /// The frame whose login field had the keyboard last.
    login_frame: Option<Frame>,
    /// The page in the tab, or the one just arriving there.
    page: String,
    /// The page wanted to play something protected and was told "no".
    protected: bool,
    /// It has given its memory back.
    asleep: bool,
}

impl Shared {
    fn send(&self, view: ViewId, event: Event) {
        if let Some(tx) = self.events.lock().unwrap().as_ref() {
            let _ = tx.unbounded_send((view, event));
        }
    }

    /// Tells how the page's connection is protected. On CEF's UI thread.
    fn tell_connection(&self, view: ViewId, browser: Option<&Browser>) {
        let status = browser.and_then(|b| b.host()).and_then(|h| h.visible_navigation_entry()).and_then(|e| e.sslstatus());
        let connection = status.filter(|s| s.is_secure_connection() == 1 || s.x509_certificate().is_some()).map(|s| Box::new(connection(&s)));
        self.send(view, Event::Connection(connection));
    }

    /// Whether this is the tab's own page (or will be, before it is there).
    fn owns(&self, view: ViewId, browser: &Browser) -> bool {
        let own = self.views.lock().unwrap().get(&view).map(|v| v.browser.as_ref().map(|b| b.identifier()));
        own.is_some_and(|own| own.is_none_or(|id| id == browser.identifier()))
    }

    /// The tab has another page (`new`: certainly, even at the same address): its count of blocked
    /// trackers starts over.
    fn page_changed(&self, id: ViewId, view: &mut View, url: String, new: bool) {
        let new = new || crate::address::site(&url) != crate::address::site(&view.page);
        view.page = url;
        if new {
            self.page_left(id);
        }
        if new && !view.blocked.is_empty() {
            view.blocked.clear();
            self.send(id, Event::Blocked(0));
        }
    }
}

// ---------------------------------------------------------------- process start

/// Features of Chromium that are off.
const OFF: [&str; 20] = [
    // Windows: pages are parts of our window, which this takes for covered.
    "CalculateNativeWinOcclusion",
    // Replaced by ours: this turn to https ends on a question that CEF cannot show (see `privacy.rs`).
    "HttpsUpgrades",
    "HttpsFirstBalancedMode",
    "HttpsFirstBalancedModeAutoEnable",
    "HttpsFirstModeV2ForEngagedSites",
    "HttpsFirstModeIncognito",
    // They ask Google: what the fields of each form are for, the time, whether to offer its AI search,
    // hints for pages; and look for Chromecasts in the network.
    "AutofillServerCommunication",
    "NetworkTimeServiceQuerying",
    "AimEnabled",
    "AimServerEligibilityEnabled",
    "AimServerRequestOnStartupEnabled",
    "AimServerRequestOnIdentityChangeEnabled",
    "OptimizationHints",
    // Google's AI models on the computer: three minutes after each start it measures the graphics card for them.
    "OptimizationGuideModelExecution",
    "MediaRouter",
    // They keep a connection to Google open, as Chromium's own search engine, from a few seconds after the start.
    "PreconnectToSearch",
    "PreconnectFromKeyedService",
    // Guesses from the pages visited what kind of user this is, and keeps a list of them for that.
    "SegmentationPlatform",
    "SegmentationPlatformUkmEngine",
    // A page process kept ready for the next tab outlives the tabs at shutdown, and CEF then waits.
    "SpareRendererForSitePerProcess",
];

/// A right click connected to Google at once, in case its picture search is chosen next (the menu does not even offer it).
/// Switched off, the feature would still do it: that is what its setting says when nothing is set.
const LENS: &str = "LensStandalone:lens-issue-preconnect/false/lens-issue-process-prewarming/false";

/// Switches against what else Chromium does behind the user's back. Without all this a fresh browser
/// made about 50 requests to Google in 100 seconds; check with `--log-net-log=FILE` after updates of
/// CEF, for some minutes and with a form on the page. Component updates also brought the list of revoked certificates (it comes with CEF now),
/// spelling dictionaries and Widevine.
const QUIET: [&str; 6] = [
    "disable-background-networking",
    "disable-component-update",
    "disable-default-apps",
    "disable-sync",
    "disable-domain-reliability",
    "disable-client-side-phishing-detection",
];

wrap_app! {
    struct BrowserApp {
        ready: Option<std::sync::mpsc::Sender<()>>,
    }

    impl App {
        fn on_before_command_line_processing(&self, _process_type: Option<&CefStringUtf16>, command_line: Option<&mut CommandLine>) {
            let Some(cl) = command_line else { return };
            if cfg!(target_os = "linux") {
                cl.append_switch_with_value(Some(&"ozone-platform".into()), Some(&"wayland".into()));
            } else if cfg!(target_os = "macos") {
                // No keychain prompts (an app that is not signed asks again after every build).
                cl.append_switch(Some(&"use-mock-keychain".into()));
            }
            // No desktop keyring prompts; the browser will keep its own password store.
            cl.append_switch_with_value(Some(&"password-store".into()), Some(&"basic".into()));
            if devtools::ready() && _process_type.is_none_or(|t| t.to_string().is_empty()) {
                cl.append_switch(Some(&"remote-debugging-pipe".into()));
                #[cfg(windows)]
                cl.append_switch_with_value(Some(&"remote-debugging-io-pipes".into()), Some(&devtools::ends().as_str().into()));
            }
            // Pages are not told that a program drives the browser, which is what that usually means.
            // Nor do they get speech recognition: Chromium does it by sending the sound to Google.
            cl.append_switch_with_value(Some(&"disable-blink-features".into()), Some(&"AutomationControlled,ScriptedSpeechRecognition,UnprefixedSpeechRecognition".into()));
            for switch in QUIET {
                cl.append_switch(Some(&switch.into()));
            }
            // Keeps what was asked for on our own command line.
            let off = CefString::from(&cl.switch_value(Some(&"disable-features".into()))).to_string();
            let off = OFF.iter().copied().chain((!off.is_empty()).then_some(off.as_str())).collect::<Vec<_>>().join(",");
            cl.append_switch_with_value(Some(&"disable-features".into()), Some(&off.as_str().into()));
            let on = CefString::from(&cl.switch_value(Some(&"enable-features".into()))).to_string();
            let on = [LENS, "WebContentsDiscard", on.as_str()].into_iter().filter(|f| !f.is_empty()).collect::<Vec<_>>().join(",");
            cl.append_switch_with_value(Some(&"enable-features".into()), Some(&on.as_str().into()));
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            self.ready.clone().map(Ready::new)
        }

        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(hide::Renderer::new())
        }
    }
}

wrap_browser_process_handler! {
    struct Ready {
        tx: std::sync::mpsc::Sender<()>,
    }

    impl BrowserProcessHandler {
        // For windows that Chromium opens on its own, for an extension: they become tabs of ours.
        fn default_client(&self) -> Option<Client> {
            get().map(|c| PageClient::new(ViewId(0), c.shared.clone()))
        }

        fn on_context_initialized(&self) {
            let _ = self.tx.send(());
        }

        // The browser was started again: that one hands us its address and ends.
        fn on_already_running_app_relaunch(&self, command_line: Option<&mut CommandLine>, _current_directory: Option<&CefString>) -> ::std::os::raw::c_int {
            let mut arguments = CefStringList::new();
            if let Some(cl) = command_line {
                cl.arguments(Some(&mut arguments));
            }
            if let Some(c) = get() {
                c.shared.send(ViewId(0), Event::OpenedAgain(arguments.into_iter().next()));
            }
            1
        }
    }
}

/// Windows: what CEF's starter has made ready for locking in Chromium's page processes (`RunWinMain` in `main.rs`).
#[cfg(windows)]
pub static SANDBOX: std::sync::atomic::AtomicPtr<u8> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

fn sandbox() -> *mut u8 {
    #[cfg(windows)]
    return SANDBOX.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(windows))]
    std::ptr::null_mut()
}

/// In one of CEF's helper processes (renderer, GPU, ...), runs it and returns its exit code.
/// In the browser process, returns `None` at once.
pub fn subprocess() -> Option<i32> {
    // CEF is a framework in the app, loaded before anything of it is called.
    #[cfg(target_os = "macos")]
    {
        let helper = std::env::args().any(|a| a.starts_with("--type="));
        // Locks this process in, as Chromium's arguments say, before it does anything else; until it ends.
        if helper {
            let mut sandbox = cef::sandbox::Sandbox::new();
            sandbox.initialize(Box::leak(Box::new(Args::new())).as_main_args());
            std::mem::forget(sandbox);
        }
        let loaded = std::env::current_exe().ok().is_some_and(|exe| {
            let loader = library_loader::LibraryLoader::new(&exe, helper);
            let loaded = loader.load();
            // For as long as the process lives.
            std::mem::forget(loader);
            loaded
        });
        if !loaded {
            eprintln!("Chromium's framework is not in the app");
            std::process::exit(1);
        }
    }
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = Args::new();
    let mut app = BrowserApp::new(None);
    let code = execute_process(Some(args.as_main_args()), Some(&mut app), sandbox());
    (code >= 0).then_some(code)
}

#[cfg(target_os = "macos")]
pub fn data_dir() -> std::path::PathBuf {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("Library/Application Support").join(crate::ID).join("chromium")
}

#[cfg(target_os = "linux")]
pub fn data_dir() -> std::path::PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join(crate::ID).join("chromium")
}

#[cfg(windows)]
pub fn data_dir() -> std::path::PathBuf {
    crate::windows::folder().join("chromium")
}

pub enum Started {
    Here,
    /// The browser was running already; it has the address now.
    Elsewhere,
}

/// Starts our compositor and CEF. `clear`: nothing of earlier sessions may remain (the last one may
/// have ended without clearing). `at_once`: CEF, too, which else waits until something needs it (Linux). Without a Wayland desktop or a usable GPU, Chromium is not
/// available and its tabs say why.
#[cfg(target_os = "linux")]
pub fn start(clear: bool, at_once: bool) -> Result<Started, String> {
    let root = data_dir();
    let home = root.parent().unwrap();
    let file = root.with_file_name("lock");
    let mut lock;
    let patience = std::time::Instant::now() + Duration::from_secs(15);
    loop {
        lock = profile::Lock::take(&file).map_err(|e| format!("no access to its data folder: {e}"))?;
        // An earlier version is told by Chromium, below.
        if lock.is_some() || !profile::Lock::takes(&file) {
            break;
        }
        match crate::again::tell(home, crate::given().as_deref()) {
            Ok(()) => return Ok(Started::Elsewhere),
            // It may be just starting, or ending.
            Err(_) if std::time::Instant::now() < patience => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => {
                eprintln!("the browser is running, but does not answer: {e}");
                return Ok(Started::Elsewhere);
            }
        }
    }
    let real = std::env::var_os("WAYLAND_DISPLAY").ok_or("not a Wayland session")?;
    let info = desktop::info()?;
    if lock.is_some() {
        clear_old(clear)?;
        // Of helpers that did not end properly.
        let _ = std::fs::remove_dir_all(root.with_file_name("uploads"));
    }
    // Not under a browser that is running: this one only hands it an address.
    if lock.is_some() {
        privacy::prepare(&root);
        protected::module::prepare();
    }
    let events: Events = Arc::new(Mutex::new(None));
    if let Err(e) = devtools::prepare() {
        eprintln!("extension buttons will not work: {e}");
    }
    let compositor = compositor::start(info, events.clone())?;
    life::prepare(compositor.socket.clone(), real, root.clone());
    if at_once || lock.is_none() {
        let began = life::start();
        if !matches!(began, Ok(true)) {
            compositor.quit();
            return began.map(|_| Started::Elsewhere);
        }
    }
    if lock.is_none() {
        // The other browser ended just now.
        lock = profile::Lock::take(&root.with_file_name("lock")).ok().flatten();
    }
    let shared = Arc::new(Shared { events, views: Default::default(), downloads: Default::default(), next_download: Default::default(), asks: Default::default(), questions: Default::default(), parting: Default::default(), next_ask: Default::default() });
    let told = shared.clone();
    blocker::on_load(move || told.send(ViewId(0), Event::Rules));
    let again = shared.clone();
    if let Err(e) = crate::again::listen(home, move |address| again.send(ViewId(0), Event::OpenedAgain(address))) {
        eprintln!("addresses from other programs will not open here: {e}");
    }
    let _ = CHROMIUM.set(Chromium { compositor, shared, lock: Mutex::new(lock) });
    blocker::start(root.with_file_name("filters"), fetch, crate::scriptlets::renew);
    Ok(Started::Here)
}

#[cfg(target_os = "macos")]
pub fn start(clear: bool, _at_once: bool) -> Result<Started, String> {
    mac_app::create();
    let root = data_dir();
    std::fs::create_dir_all(&root).map_err(|e| format!("no access to its data folder: {e}"))?;
    let mut lock = profile::Lock::take(&root.with_file_name("lock")).map_err(|e| format!("no access to its data folder: {e}"))?;
    if lock.is_some() {
        clear_old(clear)?;
        privacy::prepare(&root);
    }
    let events: Events = Arc::new(Mutex::new(None));
    if let Err(e) = devtools::prepare() {
        eprintln!("extension buttons will not work: {e}");
    }
    let compositor = compositor::start(events.clone());
    let (ready_tx, ready) = std::sync::mpsc::channel();
    let mut app = BrowserApp::new(Some(ready_tx));
    let root_s = root.to_string_lossy().into_owned();
    let profile = root.join("default").to_string_lossy().into_owned();
    // CEF's UI thread is ours: its work runs from a timer (`mac_app::pump`).
    let settings = Settings { root_cache_path: root_s.as_str().into(), cache_path: profile.as_str().into(), persist_session_cookies: 1, ..Default::default() };
    let args = Args::new();
    let ok = initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), std::ptr::null_mut()) == 1;
    if !ok && get_exit_code() == Resultcode::NORMAL_EXIT_PROCESS_NOTIFIED.get_raw() as i32 {
        return Ok(Started::Elsewhere);
    }
    if !ok {
        return Err("CEF did not start".into());
    }
    // No waiting for it to be ready: its work done before the window library has started would take the
    // application's launch from it, and no window would ever open. What we ask of CEF is queued, and
    // runs once it is ready.
    if lock.is_none() {
        lock = profile::Lock::take(&root.with_file_name("lock")).ok().flatten();
    }
    let shared = Arc::new(Shared { events, views: Default::default(), downloads: Default::default(), next_download: Default::default(), asks: Default::default(), questions: Default::default(), parting: Default::default(), next_ask: Default::default() });
    let told = shared.clone();
    blocker::on_load(move || told.send(ViewId(0), Event::Rules));
    let _ = CHROMIUM.set(Chromium { compositor, shared, lock: Mutex::new(lock) });
    mac_app::pump();
    blocker::start(root.with_file_name("filters"), fetch, crate::scriptlets::renew);
    page_scripts();
    uncover::watch_sockets();
    Ok(Started::Here)
}

/// CEF on a thread of its own, as on Linux; its windows become parts of ours (`win.rs`).
#[cfg(windows)]
pub fn start(clear: bool, _at_once: bool) -> Result<Started, String> {
    let root = data_dir();
    std::fs::create_dir_all(&root).map_err(|e| format!("no access to its data folder: {e}"))?;
    let mut lock = profile::Lock::take(&root.with_file_name("lock")).map_err(|e| format!("no access to its data folder: {e}"))?;
    if lock.is_some() {
        clear_old(clear)?;
        privacy::prepare(&root);
    }
    let events: Events = Arc::new(Mutex::new(None));
    if let Err(e) = devtools::prepare() {
        eprintln!("extension buttons will not work: {e}");
    }
    let (ready_tx, ready) = std::sync::mpsc::channel();
    let mut app = BrowserApp::new(Some(ready_tx));
    let root_s = root.to_string_lossy().into_owned();
    let profile = root.join("default").to_string_lossy().into_owned();
    // Without the starter (a plain program, for development only) there is no sandbox.
    let settings = Settings { no_sandbox: sandbox().is_null() as _, multi_threaded_message_loop: 1, root_cache_path: root_s.as_str().into(), cache_path: profile.as_str().into(), persist_session_cookies: 1, ..Default::default() };
    let args = Args::new();
    let ok = initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), sandbox()) == 1;
    if !(ok && ready.recv_timeout(Duration::from_secs(15)).is_ok()) {
        if !ok && get_exit_code() == Resultcode::NORMAL_EXIT_PROCESS_NOTIFIED.get_raw() as i32 {
            return Ok(Started::Elsewhere);
        }
        return Err("CEF did not start".into());
    }
    let compositor = compositor::start(events.clone());
    if lock.is_none() {
        // The other browser ended just now.
        lock = profile::Lock::take(&root.with_file_name("lock")).ok().flatten();
    }
    let shared = Arc::new(Shared { events, views: Default::default(), downloads: Default::default(), next_download: Default::default(), asks: Default::default(), questions: Default::default(), parting: Default::default(), next_ask: Default::default() });
    let told = shared.clone();
    blocker::on_load(move || told.send(ViewId(0), Event::Rules));
    let _ = CHROMIUM.set(Chromium { compositor, shared, lock: Mutex::new(lock) });
    blocker::start(root.with_file_name("filters"), fetch, crate::scriptlets::renew);
    page_scripts();
    uncover::watch_sockets();
    Ok(Started::Here)
}

/// Ends the program. On macOS the engine shuts down while the window library still runs: its hooks
/// stay on the run loop after it has ended, and panic when CEF's last work runs it.
#[cfg(target_os = "macos")]
pub fn quit(clear: bool) {
    // Asked again meanwhile: the first one ends the program.
    static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ASKED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    mac_app::last(move || {
        shutdown(clear);
        std::process::exit(0);
    });
}

/// Waits on the main thread, which on macOS is also CEF's: its work goes on meanwhile. `false`: not
/// within this time.
fn wait(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let until = std::time::Instant::now() + limit;
    loop {
        #[cfg(target_os = "macos")]
        mac_app::work();
        if done() {
            return true;
        }
        if std::time::Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A function that only our own CEF has (`engines/cef/fingerprint.patch`).
fn own(name: &std::ffi::CStr) -> Option<*mut libc::c_void> {
    #[cfg(target_os = "linux")]
    let library = libc::RTLD_DEFAULT;
    // The framework keeps its names to itself, so it has to be asked, not everything that is loaded.
    #[cfg(target_os = "macos")]
    let library = {
        use std::os::unix::ffi::OsStrExt;
        let path = std::env::current_exe().ok()?.parent()?.join("../Frameworks/Chromium Embedded Framework.framework/Chromium Embedded Framework");
        let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
        // SAFETY: a path; with RTLD_NOLOAD this only finds what `subprocess` has loaded.
        let library = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_LAZY | libc::RTLD_NOLOAD) };
        if library.is_null() {
            return None;
        }
        library
    };
    #[cfg(windows)]
    let found: *mut libc::c_void = {
        use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
        // SAFETY: a library that stays loaded, and names that end in 0.
        unsafe { std::mem::transmute(GetProcAddress(GetModuleHandleW(windows::core::w!("libcef.dll")).ok()?, windows::core::PCSTR(name.as_ptr().cast()))) }
    };
    // SAFETY: a library that stays loaded, and a name.
    #[cfg(unix)]
    let found = unsafe { libc::dlsym(library, name.as_ptr()) };
    (!found.is_null()).then_some(found)
}

/// Has our own CEF ask for a script for each page (`blocker::script`), which it runs before any of the
/// page's. Other builds of CEF do not know this, and get none.
fn page_scripts() {
    use std::ffi::{CStr, CString, c_char};
    type Source = extern "C" fn(*const c_char, *const c_char) -> *mut c_char;
    type Release = extern "C" fn(*mut c_char);
    extern "C" fn source(url: *const c_char, page: *const c_char) -> *mut c_char {
        // SAFETY: CEF passes two strings that live as long as this call.
        let [url, page] = [url, page].map(|s| unsafe { CStr::from_ptr(s) }.to_string_lossy());
        let script = blocker::script(&page, &url).and_then(|s| CString::new(s).ok());
        script.map_or(std::ptr::null_mut(), CString::into_raw)
    }
    extern "C" fn release(script: *mut c_char) {
        // SAFETY: it comes from `source`.
        drop(unsafe { CString::from_raw(script) });
    }
    if let Some(set) = own(c"cef_set_page_script_source") {
        // SAFETY: the function has this signature.
        unsafe { std::mem::transmute::<*mut libc::c_void, extern "C" fn(Source, Release)>(set)(source, release) }
    }
}

#[cfg(target_os = "linux")]
/// Runs GLib's main loop. Parts of Chromium (screen sharing, for one) wait for their D-Bus answers
/// there; Chromium's own browser runs it on its main thread, which here belongs to our UI.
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

/// After the UI has closed: closes the pages, stops the compositor, shuts CEF down and, if asked,
/// deletes all that pages have left.
pub fn shutdown(clear: bool) {
    #[cfg(target_os = "macos")]
    if ENDING.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let Some(c) = get() else { return };
    ENDING.store(true, std::sync::atomic::Ordering::SeqCst);
    #[cfg(target_os = "linux")]
    let up = life::last_call();
    #[cfg(not(target_os = "linux"))]
    let up = true;
    on_ui(ask::stop);
    let mut lock = c.lock.lock().unwrap().take();
    if let Some(lock) = &mut lock {
        lock.closing();
    }
    extensions::stop();
    c.shared.part_all();
    // Cookies are written now: Chromium's shutdown, which would, may not get that far (below).
    let (flushed, wait_flushed) = std::sync::mpsc::channel();
    on_ui(move || {
        let manager = request_context_get_global_context().and_then(|c| c.cookie_manager(None));
        if manager.is_none_or(|m| m.flush_store(Some(&mut Flushed::new(flushed.clone()))) == 0) {
            let _ = flushed.send(());
        }
    });
    wait(Duration::from_secs(if up { 3 } else { 0 }), || wait_flushed.try_recv().is_ok());
    let browsers: Vec<Browser> = c.shared.views.lock().unwrap().values().filter_map(|v| v.browser.clone()).collect();
    browsers.into_iter().for_each(leave::shut);
    // Every browser gone first: CEF requires it.
    wait(Duration::from_secs(5), || ALIVE.load(std::sync::atomic::Ordering::SeqCst) == 0);
    // The lock goes with the process (it is a file lock): only whether it was ours matters here.
    let ours = lock.is_some();
    std::mem::forget(lock);
    let finish = Arc::new(std::sync::Once::new());
    let last = {
        let finish = finish.clone();
        move || {
            finish.call_once(|| {
                c.shared.drop_downloads();
                c.compositor.quit();
                if ours {
                    profile::forget_visits(&data_dir());
                }
                if clear && ours {
                    for dir in data_dirs() {
                        if let Err(e) = profile::clear(&dir) {
                            eprintln!("not all data could be deleted (the next start tries again): {e}");
                        }
                    }
                }
            })
        }
    };
    // A safety net: Chromium ends only once nothing in it asks to be kept alive (a window left open,
    // a download of its own ...). Every page is closed and cookies are on disk by now, so if that does
    // not happen, the process ends without it. Its helper processes then end on their own; a signal
    // to them would look like a crash to Chromium.
    let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let (ended, last) = (ended.clone(), last.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(8));
            if !ended.load(std::sync::atomic::Ordering::SeqCst) {
                eprintln!("Chromium did not shut down by itself");
                last();
                // SAFETY: ends the process at once, without running anything more of it.
                unsafe { libc::_exit(0) };
            }
        });
    }
    // CEF first: its windows still talk to our compositor while they close.
    #[cfg(target_os = "macos")]
    mac_app::stop();
    #[cfg(target_os = "linux")]
    life::end();
    #[cfg(not(target_os = "linux"))]
    cef::shutdown();
    ended.store(true, std::sync::atomic::Ordering::SeqCst);
    last();
}

wrap_completion_callback! {
    struct Flushed {
        done: std::sync::mpsc::Sender<()>,
    }

    impl CompletionCallback {
        fn on_complete(&self) {
            let _ = self.done.send(());
        }
    }
}

// ---------------------------------------------------------------- running work on CEF's thread

wrap_task! {
    struct Run {
        f: Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>,
    }

    impl Task {
        fn execute(&self) {
            if let Some(f) = self.f.lock().unwrap().take() {
                f();
            }
        }
    }
}

/// Once Chromium runs, if it does not yet: this does not start it.
fn on_ui(f: impl FnOnce() + Send + 'static) {
    #[cfg(target_os = "linux")]
    life::post(Box::new(f));
    #[cfg(not(target_os = "linux"))]
    post_now(Box::new(f));
}

/// Has Chromium start, if it does not run.
pub fn need() {
    #[cfg(target_os = "linux")]
    life::need();
}

fn is_up() -> bool {
    #[cfg(target_os = "linux")]
    return life::is_up();
    #[cfg(not(target_os = "linux"))]
    true
}

/// What a page says that waits for a Chromium that cannot run.
pub fn unavailable() -> Event {
    Event::Crashed(format!("Chromium is not available: {}", failure().unwrap_or("it did not start")))
}

fn post_now(f: Box<dyn FnOnce() + Send>) {
    post_task(ThreadId::UI, Some(&mut Run::new(Arc::new(Mutex::new(Some(f))))));
}

/// Something that only our own build of CEF can do (`engines/cef/fingerprint.patch`: `SleepPage`); whether it did.
fn patched(browser: &Browser, what: &str) -> bool {
    browser.host().is_some_and(|h| h.execute_dev_tools_method(0, Some(&what.into()), None) == -100)
}

// ---------------------------------------------------------------- requests: tracker blocking

wrap_request_context_handler! {
    struct Network;

    impl RequestContextHandler {
        // Every request of every page and worker comes through here, except WebSockets: those
        // come through `uncover`.
        fn resource_request_handler(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _is_navigation: ::std::os::raw::c_int,
            _is_download: ::std::os::raw::c_int,
            request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            let initiator = request_initiator.map(|s| s.to_string()).unwrap_or_default();
            // Neither a page nor a worker: the browser's own (the blocklists themselves).
            (browser.is_some() || !initiator.is_empty()).then(|| PageRequest::new(initiator))
        }
    }
}

/// What filter lists call a kind of request; `None`: the tab's own page, which always loads.
fn kind(t: ResourceType) -> Option<&'static str> {
    Some(match t {
        ResourceType::MAIN_FRAME | ResourceType::NAVIGATION_PRELOAD_MAIN_FRAME => return None,
        ResourceType::SUB_FRAME | ResourceType::NAVIGATION_PRELOAD_SUB_FRAME => "sub_frame",
        ResourceType::STYLESHEET => "stylesheet",
        ResourceType::SCRIPT | ResourceType::WORKER | ResourceType::SHARED_WORKER | ResourceType::SERVICE_WORKER => "script",
        ResourceType::IMAGE | ResourceType::FAVICON => "image",
        ResourceType::FONT_RESOURCE => "font",
        ResourceType::OBJECT | ResourceType::PLUGIN_RESOURCE => "object",
        ResourceType::MEDIA => "media",
        ResourceType::XHR => "xmlhttprequest",
        ResourceType::PING => "ping",
        ResourceType::CSP_REPORT => "csp_report",
        _ => "other",
    })
}

wrap_resource_request_handler! {
    struct PageRequest {
        // Origin of the document that asks ("null" for a sandboxed one).
        initiator: String,
    }

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let Some(request) = request else { return ReturnValue::CONTINUE };
            if let Some(secure) = privacy::secured(&CefString::from(&request.url()).to_string()) {
                if let (ResourceType::MAIN_FRAME, Some(browser)) = (request.resource_type(), browser) {
                    privacy::expect_https(browser.clone(), secure.clone());
                }
                // Chromium takes this for a redirect: the new address comes by here again.
                request.set_url(Some(&secure.as_str().into()));
                return ReturnValue::CONTINUE;
            }
            let kind = match request.resource_type() {
                // Only for tracking codes in it.
                ResourceType::MAIN_FRAME => "document",
                other => match kind(other) {
                    Some(kind) => kind,
                    None => return ReturnValue::CONTINUE,
                },
            };
            let url = CefString::from(&request.url()).to_string();
            if !(url.starts_with("http:") || url.starts_with("https:")) {
                return ReturnValue::CONTINUE;
            }
            let method = CefString::from(&request.method()).to_string();
            let page = match browser.as_ref() {
                Some(browser) => page_of(browser, &CefString::from(&request.first_party_for_cookies()).to_string()),
                None => self.initiator.clone(),
            };
            let source = if self.initiator.starts_with("http") { self.initiator.clone() } else { page.clone() };
            let tab = browser.map(|b| b.identifier());
            let asked = uncover::Asked { tab, url, page, source, kind, method };
            match asked.now() {
                Verdict::Allow => ReturnValue::CONTINUE,
                Verdict::Instead(address) => {
                    request.set_url(Some(&address.as_str().into()));
                    ReturnValue::CONTINUE
                }
                Verdict::Block => ReturnValue::CANCEL,
                // A page itself does not wait for the rules.
                Verdict::Wait if kind == "document" => ReturnValue::CONTINUE,
                Verdict::Wait => {
                    let Some(callback) = callback.map(|c| c.clone()) else { return ReturnValue::CONTINUE };
                    asked.later(move |go| if go { callback.cont() } else { callback.cancel() });
                    ReturnValue::CONTINUE_ASYNC
                }
            }
        }

        // A new page begins; what it loads comes after this.
        fn on_resource_response(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            response: Option<&mut Response>,
        ) -> ::std::os::raw::c_int {
            if let (Some(browser), Some(request)) = (browser, request)
                && request.resource_type() == ResourceType::MAIN_FRAME
            {
                // A download leaves the tab where it is.
                let stays = response.is_some_and(|r| {
                    let disposition = CefString::from(&r.header_by_name(Some(&"Content-Disposition".into()))).to_string();
                    r.status() == 204 || disposition.to_ascii_lowercase().starts_with("attachment")
                });
                with_tab(browser.identifier(), |_, _, view| view.hoping = None);
                if !stays {
                    let url = CefString::from(&request.url()).to_string();
                    with_tab(browser.identifier(), |shared, id, view| shared.page_changed(id, view, url, true));
                }
            }
            0
        }
    }
}

/// The address of the page a request belongs to. `first_party`: what Chromium says, which is only
/// the main domain (example.com for mail.example.com), and nothing at all inside other sites' frames.
fn page_of(browser: &Browser, first_party: &str) -> String {
    let belongs = |url: &str| match (crate::address::site(url), crate::address::site(first_party)) {
        (Some(host), Some(domain)) => host == domain || host.ends_with(&format!(".{domain}")),
        (_, None) => true,
        (None, _) => false,
    };
    let shown = browser.main_frame().map(|f| CefString::from(&f.url()).to_string()).unwrap_or_default();
    if belongs(&shown) {
        return shown;
    }
    // A page just arriving asks for its first files before the tab has switched to it.
    let mut arriving = String::new();
    with_tab(browser.identifier(), |_, _, view| arriving.clone_from(&view.page));
    if belongs(&arriving) { arriving } else { first_party.to_owned() }
}

/// Finds the tab of a CEF browser.
fn with_tab(browser: i32, f: impl FnOnce(&Shared, ViewId, &mut View)) {
    let Some(c) = get() else { return };
    let mut views = c.shared.views.lock().unwrap();
    if let Some((id, view)) = views.iter_mut().find(|(_, v)| v.browser.as_ref().is_some_and(|b| b.identifier() == browser)) {
        f(&c.shared, *id, view);
    }
}

/// Tells the UI only about hosts new to the page: each message costs it a redraw, and some pages
/// retry a blocked request forever.
fn count_blocked(tab: Option<i32>, page: &str, url: &str) {
    let (Some(tab), Some(host)) = (tab, crate::address::site(url)) else { return };
    with_tab(tab, |shared, id, view| {
        // Not a last word from the page the tab has just left.
        if crate::address::site(page) == crate::address::site(&view.page) && view.blocked.insert(host) {
            shared.send(id, Event::Blocked(view.blocked.len() as u32));
        }
    });
}

wrap_urlrequest_client! {
    struct Download {
        body: Arc<Mutex<Vec<u8>>>,
        done: std::sync::mpsc::Sender<Option<Vec<u8>>>,
    }

    impl UrlrequestClient {
        fn on_download_data(&self, _request: Option<&mut Urlrequest>, data: *const u8, data_length: usize) {
            if !data.is_null() {
                // SAFETY: CEF passes a buffer of this length, valid during the call.
                self.body.lock().unwrap().extend_from_slice(unsafe { std::slice::from_raw_parts(data, data_length) });
            }
        }

        fn on_request_complete(&self, request: Option<&mut Urlrequest>) {
            let ok = request.is_some_and(|r| {
                r.request_status() == UrlrequestStatus::SUCCESS && r.response().is_some_and(|r| r.status() == 200)
            });
            let _ = self.done.send(ok.then(|| std::mem::take(&mut *self.body.lock().unwrap())));
        }
    }
}

/// Downloads something public (no cookies) over Chromium's network stack, off the UI thread.
pub fn fetch_public(url: &str) -> Option<Vec<u8>> {
    get()?;
    fetch(url)
}

/// The same, saying who asks (some services want that).
pub fn fetch_public_as(url: &str, agent: &str) -> Option<Vec<u8>> {
    get()?;
    fetch_with(url, Some(agent.to_owned()))
}

/// Downloads a file over Chromium's network stack, without cookies.
fn fetch(url: &str) -> Option<Vec<u8>> {
    fetch_with(url, None)
}

fn fetch_with(url: &str, agent: Option<String>) -> Option<Vec<u8>> {
    #[cfg(target_os = "linux")]
    if !is_up() {
        let headers = agent.iter().map(|a| ("User-Agent", a.clone())).collect();
        let wanted = crate::sync::server::Request { method: "GET", url: url.to_owned(), headers, body: vec![], patience: Duration::from_secs(120) };
        if let Some(answer) = crate::net::ask(&wanted, 10) {
            return answer.ok().filter(|a| a.status == 200).map(|a| a.body);
        }
    }
    need();
    let (done, result) = std::sync::mpsc::channel();
    let url = url.to_owned();
    on_ui(move || {
        if ENDING.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let Some(mut request) = request_create() else { return };
        request.set_url(Some(&url.as_str().into()));
        if let Some(agent) = &agent {
            request.set_header_by_name(Some(&"User-Agent".into()), Some(&agent.as_str().into()), 1);
        }
        urlrequest_create(Some(&mut request), Some(&mut Download::new(Default::default(), done)), None);
    });
    result.recv_timeout(Duration::from_secs(120)).ok().flatten()
}

// ---------------------------------------------------------------- one page per tab

wrap_client! {
    struct PageClient {
        view: ViewId,
        shared: Arc<Shared>,
    }

    impl Client {
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(PageDisplay::new(self.view, self.shared.clone()))
        }
        fn load_handler(&self) -> Option<LoadHandler> {
            Some(PageLoad::new(self.view, self.shared.clone()))
        }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(PageLife::new(self.view, self.shared.clone()))
        }
        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(PageMenu::new(self.view, self.shared.clone()))
        }

        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(leave::PageQuestions::new(self.view, self.shared.clone()))
        }

        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(PageKeys::new(self.view, self.shared.clone()))
        }
        fn request_handler(&self) -> Option<RequestHandler> {
            Some(PageNavigation::new(self.view, self.shared.clone()))
        }
        fn dialog_handler(&self) -> Option<DialogHandler> {
            Some(asks::PageFiles::new())
        }
        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(asks::PagePermissions::new(self.view, self.shared.clone()))
        }
        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(download::PageDownloads::new(self.view, self.shared.clone()))
        }
        fn find_handler(&self) -> Option<FindHandler> {
            Some(PageFind::new(self.view, self.shared.clone()))
        }
        fn on_process_message_received(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, _source: ProcessId, message: Option<&mut ProcessMessage>) -> ::std::os::raw::c_int {
            if let (Some(b), Some(f), Some(m)) = (browser.as_deref(), frame.as_deref(), message.as_deref())
                && (logins::answer(&self.shared, self.view, b, f, m) || protected::answer(&self.shared, self.view, b, f, m))
            {
                return 1;
            }
            hide::answer(browser, frame, message) as _
        }
    }
}

wrap_display_handler! {
    struct PageDisplay {
        view: ViewId,
        shared: Arc<Shared>,
    }

    impl DisplayHandler {
        fn on_address_change(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            if let (Some(frame), Some(url)) = (frame, url)
                && browser.as_deref().is_some_and(|b| self.shared.owns(self.view, b))
                && frame.is_main() == 1
            {
                let url = url.to_string();
                // Pages that come without a request (kept in memory for Back, for one).
                if let Some(view) = self.shared.views.lock().unwrap().get_mut(&self.view) {
                    if view.leaving.is_some() && url == "about:blank" {
                        return;
                    }
                    (view.shown, view.awaited) = (true, false);
                    self.shared.page_changed(self.view, view, url.clone(), false);
                }
                self.shared.send(self.view, Event::Url(url));
                self.shared.tell_connection(self.view, browser.as_deref());
                self.shared.tell_permissions(self.view);
            }
        }

        fn on_status_message(&self, browser: Option<&mut Browser>, value: Option<&CefString>) {
            if browser.is_some_and(|b| self.shared.owns(self.view, b)) {
                label::hover(self.view, value.map(|v| v.to_string()).unwrap_or_default());
            }
        }

        fn on_media_access_change(&self, _browser: Option<&mut Browser>, has_video_access: ::std::os::raw::c_int, has_audio_access: ::std::os::raw::c_int) {
            self.shared.send(self.view, Event::Recording(has_video_access == 1 || has_audio_access == 1));
        }

        fn on_favicon_urlchange(&self, browser: Option<&mut Browser>, icon_urls: Option<&mut CefStringList>) {
            let (Some(browser), Some(urls)) = (browser, icon_urls) else { return };
            if !self.shared.owns(self.view, browser) {
                return;
            }
            let Some(url) = std::mem::replace(urls, CefStringList::new()).into_iter().next() else { return };
            let (view, shared) = (self.view, self.shared.clone());
            if let Some(host) = browser.host() {
                host.download_image(Some(&url.as_str().into()), 1, 64, 0, Some(&mut IconArrived::new(view, shared)));
            }
        }

        fn on_fullscreen_mode_change(&self, browser: Option<&mut Browser>, fullscreen: ::std::os::raw::c_int) {
            if browser.is_some_and(|b| self.shared.owns(self.view, b)) {
                self.shared.send(self.view, Event::Fullscreen(fullscreen == 1));
            }
        }

        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            if let Some(title) = title
                && browser.is_some_and(|b| self.shared.owns(self.view, b))
            {
                let title = title.to_string();
                let leaving = self.shared.views.lock().unwrap().get(&self.view).is_some_and(|v| v.leaving.is_some());
                if !(leaving && title == "about:blank") {
                    self.shared.send(self.view, Event::Title(title));
                }
            }
        }

        fn on_loading_progress_change(&self, browser: Option<&mut Browser>, progress: f64) {
            if progress < 1.0 && browser.is_some_and(|b| self.shared.owns(self.view, b)) {
                self.shared.send(self.view, Event::Progress(Some(progress as f32)));
            }
        }
    }
}

wrap_download_image_callback! {
    struct IconArrived {
        view: ViewId,
        shared: Arc<Shared>,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(&self, _image_url: Option<&CefString>, _http_status_code: ::std::os::raw::c_int, image: Option<&mut Image>) {
            let (mut w, mut h) = (0, 0);
            let Some(png) = image.and_then(|i| i.as_png(2.0, 1, Some(&mut w), Some(&mut h))) else { return };
            let mut bytes = vec![0; png.size()];
            png.data(Some(&mut bytes), 0);
            self.shared.send(self.view, Event::Icon(bytes));
        }
    }
}

wrap_load_handler! {
    struct PageLoad {
        view: ViewId,
        shared: Arc<Shared>,
    }

    impl LoadHandler {
        fn on_load_error(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, error_code: Errorcode, _error_text: Option<&CefString>, failed_url: Option<&CefString>) {
            if let (Some(frame), Some(url)) = (frame, failed_url)
                && frame.is_main() == 1
            {
                self.shared.load_failed(self.view, &url.to_string(), error_code, true);
            }
        }

        fn on_load_start(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, _transition_type: TransitionType) {
            if let (Some(browser), Some(frame)) = (browser, frame) && frame.is_main() == 1 {
                self.shared.page_begins(self.view, browser, &CefString::from(&frame.url()).to_string());
                let asked = self.shared.views.lock().unwrap().get_mut(&self.view).is_some_and(|v| std::mem::take(&mut v.protected));
                if asked {
                    self.shared.send(self.view, Event::AskOver(crate::engine::Ask::PROTECTED));
                }
            }
        }

        fn on_loading_state_change(&self, browser: Option<&mut Browser>, is_loading: ::std::os::raw::c_int, can_go_back: ::std::os::raw::c_int, can_go_forward: ::std::os::raw::c_int) {
            if browser.as_deref().is_none_or(|b| !self.shared.owns(self.view, b)) {
                return;
            }
            self.shared.send(self.view, Event::History { back: can_go_back == 1, forward: can_go_forward == 1 });
            self.shared.tell_connection(self.view, browser.as_deref());
            if is_loading == 0 {
                self.shared.send(self.view, Event::Progress(None));
                // Stopped, or an answer that is no page.
                let same = self.shared.views.lock().unwrap().get_mut(&self.view).is_some_and(|v| std::mem::take(&mut v.awaited) && v.shown);
                if same {
                    self.shared.still_here(self.view, browser.map(|b| b.clone()));
                }
            }
        }
    }
}

impl Shared {
    /// Whether this is a link for another program. The user is asked about it then, and the page stays as it is.
    fn outside(&self, view: ViewId, url: &str, browser: Option<&Browser>, frame: Option<&Frame>, clicked: bool) -> bool {
        if crate::outside::scheme(url).is_none() {
            return false;
        }
        let host = |frame: &Frame| url::Url::parse(&CefString::from(&frame.url()).to_string()).ok().and_then(|u| Some(u.host_str()?.to_owned()));
        let site = frame.and_then(host).or_else(|| browser.and_then(|b| b.main_frame()).and_then(|f| host(&f))).unwrap_or_default();
        self.send(view, Event::Outside { site, url: url.to_owned(), clicked });
        true
    }
}

wrap_request_handler! {
    struct PageNavigation {
        view: ViewId,
        shared: Arc<Shared>,
    }

    impl RequestHandler {
        // Links for other programs; and a page Chromium opened next to ours, for an extension: a tab of ours takes over.
        fn on_before_browse(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, request: Option<&mut Request>, user_gesture: ::std::os::raw::c_int, _is_redirect: ::std::os::raw::c_int) -> ::std::os::raw::c_int {
            let (Some(browser), Some(frame), Some(request)) = (browser, frame, request) else { return 0 };
            let url = CefString::from(&request.url()).to_string();
            if self.shared.owns(self.view, browser) {
                return self.shared.outside(self.view, &url, Some(browser), Some(frame), user_gesture == 1).into();
            }
            if frame.is_main() != 1 || self.shared.is_parting(browser) {
                return 0;
            }
            let browser = browser.clone();
            // Its window goes at once on Linux, where our compositor never shows it; here it is made
            // see-through before Chromium puts it on screen.
            #[cfg(windows)]
            compositor::hide(browser.host().map_or(0, |h| h.window_handle().0 as usize));
            #[cfg(target_os = "macos")]
            mac::hide(browser.host().map_or(std::ptr::null_mut(), |h| h.window_handle()) as usize);
            // Chrome's empty new tab, on the way to where the extension sends it next.
            if url.starts_with("chrome://newtab") || url.starts_with("chrome://new-tab-page") || url == "about:blank" {
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    on_ui(move || {
                        if let Some(host) = browser.host() {
                            host.close_browser(1);
                        }
                    });
                });
                return 0;
            }
            self.shared.send(self.view, Event::NewTab { url, behind: false });
            on_ui(move || {
                if let Some(host) = browser.host() {
                    host.close_browser(1);
                }
            });
            1
        }

        // A link clicked with the middle button, Ctrl, Shift or Alt; window.open with window features.
        fn on_open_urlfrom_tab(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            target_url: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            use WindowOpenDisposition as W;
            let Some(url) = target_url else { return 0 };
            if self.shared.outside(self.view, &url.to_string(), browser.as_deref(), frame.as_deref(), user_gesture == 1) {
                return 1;
            }
            match target_disposition {
                W::NEW_BACKGROUND_TAB => self.shared.send(self.view, Event::NewTab { url: url.to_string(), behind: true }),
                W::NEW_FOREGROUND_TAB => self.shared.send(self.view, Event::NewTab { url: url.to_string(), behind: false }),
                W::NEW_WINDOW | W::NEW_POPUP => self.shared.send(self.view, Event::NewWindow(url.to_string())),
                W::SAVE_TO_DISK => {
                    if let Some(host) = browser.and_then(|b| b.host()) {
                        host.start_download(Some(url));
                    }
                }
                _ => return 0,
            }
            1
        }
    }
}

wrap_life_span_handler! {
    struct PageLife {
        view: ViewId,
        shared: Arc<Shared>,
    }

    impl LifeSpanHandler {
        // The page is closed; the window around it is ours to close. Left open it would stay in memory
        // for good, and keep Chromium from shutting down.
        fn on_before_close(&self, browser: Option<&mut Browser>) {
            let id = browser.as_ref().map(|b| b.identifier());
            if let Some(window) = browser_view_get_for_browser(browser).and_then(|v| v.window()) {
                on_ui(move || window.close());
            }
            ALIVE.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            // Closed by itself (`window.close()`) or when asked to, not by `Command::Close`.
            let mut views = self.shared.views.lock().unwrap();
            if let (Some(id), Some(v)) = (id, views.get_mut(&self.view)) && v.browser.as_ref().is_some_and(|b| b.identifier() == id) {
                v.browser = None;
                drop(views);
                self.shared.send(self.view, Event::Closed);
            }
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            ALIVE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let pending = {
                let mut views = self.shared.views.lock().unwrap();
            // One that Chromium opened itself: see `on_before_browse`.
                if self.view == ViewId(0) || views.get(&self.view).is_some_and(|v| v.browser.is_some()) {
                    return;
                }
                let Some(v) = views.get_mut(&self.view) else {
                    // Its tab was closed or given another engine meanwhile.
                    drop(views);
                    if let Some(host) = browser.host() {
                        host.close_browser(1);
                    }
                    return;
                };
                v.browser = Some(browser.clone());
                std::mem::take(&mut v.pending)
            };
            if let Some(c) = get() {
                for command in pending {
                    c.send(self.view, command);
                }
            }
        }

        // New windows (target=_blank, window.open) become tabs of ours instead, or windows of ours where the page
        // asks for one with window features.
        fn on_before_popup(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _popup_id: ::std::os::raw::c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: ::std::os::raw::c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            use WindowOpenDisposition as W;
            if let Some(url) = target_url.map(|u| u.to_string())
                && !self.shared.outside(self.view, &url, browser.as_deref(), frame.as_deref(), user_gesture == 1)
            {
                self.shared.send(self.view, match target_disposition {
                    W::NEW_WINDOW | W::NEW_POPUP => Event::NewWindow(url),
                    _ => Event::NewTab { url, behind: target_disposition == W::NEW_BACKGROUND_TAB },
                });
            }
            1
        }
    }
}

/// Chromium's numbers for entries of the page's menu (`chrome/app/chrome_command_ids.h`).
mod menu_ids {
    pub const VIEW_SOURCE: i32 = 35002;
    pub const OPEN_WINDOW: i32 = 50101;
    pub const OPEN_PRIVATE: i32 = 50102;
    pub const SEARCH: i32 = 50191;
    pub const INSPECT: i32 = 50162;
    /// What we have no place for (a split view), and what hands the page or a picture on it to Google
    /// (image search, Lens, Gemini, translation).
    pub const NOT_OURS: [i32; 12] = [50111, 50124, 50127, 50128, 50134, 50135, 50161, 50174, 50193, 50234, 50235, 54034];
}

wrap_context_menu_handler! {
    struct PageMenu {
        view: ViewId,
        shared: Arc<Shared>,
    }

    impl ContextMenuHandler {
        fn on_before_context_menu(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, _params: Option<&mut ContextMenuParams>, model: Option<&mut MenuModel>) {
            let Some(model) = model else { return };
            for id in menu_ids::NOT_OURS {
                model.remove(id);
            }
            // Ours, not Chromium's (Google).
            if model.index_of(menu_ids::SEARCH) >= 0 {
                let label = CefString::from(&model.label(menu_ids::SEARCH)).to_string();
                let label = label.replace("Google", &privacy::search_name());
                model.set_label(menu_ids::SEARCH, Some(&label.as_str().into()));
            }
        }

        fn on_context_menu_command(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            params: Option<&mut ContextMenuParams>,
            command_id: ::std::os::raw::c_int,
            _event_flags: EventFlags,
        ) -> ::std::os::raw::c_int {
            let Some(params) = params else { return 0 };
            let event = match command_id {
                menu_ids::INSPECT => {
                    if let Some(host) = browser.and_then(|b| b.host()) {
                        show_dev_tools(self.view, &host, Some(Point { x: params.xcoord(), y: params.ycoord() }));
                    }
                    return 1;
                }
                menu_ids::VIEW_SOURCE => Event::Source,
                menu_ids::OPEN_WINDOW => Event::NewWindow(CefString::from(&params.link_url()).to_string()),
                menu_ids::OPEN_PRIVATE => Event::OpenPrivate(CefString::from(&params.link_url()).to_string()),
                menu_ids::SEARCH => Event::Search(CefString::from(&params.selection_text()).to_string()),
                _ => return 0,
            };
            self.shared.send(self.view, event);
            1
        }
    }
}

/// On CEF's UI thread. `at`: the element there is picked.
fn show_dev_tools(view: ViewId, host: &BrowserHost, at: Option<Point>) {
    if let Some(c) = get().filter(|_| host.has_dev_tools() != 1) {
        c.compositor.send(ToCompositor::DevTools(view));
    }
    host.show_dev_tools(None, None, None, at.as_ref());
}

wrap_keyboard_handler! {
    struct PageKeys {
        view: ViewId,
        shared: Arc<Shared>,
    }

    impl KeyboardHandler {
        /// The page's window has the keyboard on macOS: the browser's shortcuts are taken out here.
        #[cfg(target_os = "macos")]
        fn on_pre_key_event(&self, _browser: Option<&mut Browser>, event: Option<&KeyEvent>, _os_event: *mut u8, _is_keyboard_shortcut: Option<&mut ::std::os::raw::c_int>) -> ::std::os::raw::c_int {
            chord(&self.shared, self.view, event)
        }

        /// As it has on Windows.
        #[cfg(windows)]
        fn on_pre_key_event(&self, _browser: Option<&mut Browser>, event: Option<&KeyEvent>, _os_event: Option<&mut cef::sys::MSG>, _is_keyboard_shortcut: Option<&mut ::std::os::raw::c_int>) -> ::std::os::raw::c_int {
            chord(&self.shared, self.view, event)
        }
        #[cfg(target_os = "linux")]
        fn on_key_event(&self, _browser: Option<&mut Browser>, event: Option<&KeyEvent>, _os_event: Option<&mut cef::sys::_XEvent>) -> ::std::os::raw::c_int {
            unused(&self.shared, self.view, event)
        }
        #[cfg(target_os = "macos")]
        fn on_key_event(&self, _browser: Option<&mut Browser>, event: Option<&KeyEvent>, _os_event: *mut u8) -> ::std::os::raw::c_int {
            unused(&self.shared, self.view, event)
        }
        #[cfg(windows)]
        fn on_key_event(&self, _browser: Option<&mut Browser>, event: Option<&KeyEvent>, _os_event: Option<&mut cef::sys::MSG>) -> ::std::os::raw::c_int {
            unused(&self.shared, self.view, event)
        }
    }
}

/// A key the page has seen and left alone. 1: it was one of ours that pages get first.
fn unused(shared: &Shared, view: ViewId, event: Option<&KeyEvent>) -> std::os::raw::c_int {
    // `cef_event_flags_t`: shift, control, alt, command.
    const HELD: u32 = 0b1000_1110;
    const ACCEL: u32 = if cfg!(target_os = "macos") { 1 << 7 } else { 1 << 2 };
    let Some(event) = event.filter(|e| e.type_ == KeyEventType::RAWKEYDOWN && e.modifiers & HELD == ACCEL) else { return 0 };
    let key = match event.windows_key_code as u8 {
        b'P' => crate::engine::PageKey::Print,
        b'S' => crate::engine::PageKey::Save,
        _ => return 0,
    };
    shared.send(view, Event::Unused(key));
    1
}

/// Takes the browser's own shortcuts out of what a page's window is given. 1: it was one.
#[cfg(not(target_os = "linux"))]
fn chord(shared: &Shared, view: ViewId, event: Option<&KeyEvent>) -> std::os::raw::c_int {
    use iced::keyboard::{Key, Modifiers, key::Named};
    // `cef_event_flags_t`.
    const SHIFT: u32 = 1 << 1;
    const CONTROL: u32 = 1 << 2;
    const ALT: u32 = 1 << 3;
    const COMMAND: u32 = 1 << 7;
    let Some(event) = event.filter(|e| e.type_ == KeyEventType::RAWKEYDOWN) else { return 0 };
    let has = |bit| event.modifiers & bit != 0;
    let mut modifiers = Modifiers::empty();
    modifiers.set(Modifiers::SHIFT, has(SHIFT));
    modifiers.set(Modifiers::CTRL, has(CONTROL));
    modifiers.set(Modifiers::LOGO, has(COMMAND));
    modifiers.set(Modifiers::ALT, has(ALT));
    let named = match event.windows_key_code {
        9 => Some(Named::Tab),
        0x21 => Some(Named::PageUp),
        0x22 => Some(Named::PageDown),
        0x25 => Some(Named::ArrowLeft),
        0x27 => Some(Named::ArrowRight),
        0x72 => Some(Named::F3),
        0x73 => Some(Named::F4),
        0x74 => Some(Named::F5),
        0x75 => Some(Named::F6),
        0x7a => Some(Named::F11),
        0x7b => Some(Named::F12),
        _ => None,
    };
    // Windows says which key, not which sign is on it.
    let sign = match event.windows_key_code {
        code @ (0x30..=0x39 | 0x41..=0x5a) if cfg!(windows) => char::from_u32(code as u32).map(|c| c.to_ascii_lowercase()),
        code @ 0x60..=0x69 if cfg!(windows) => char::from_u32(code as u32 - 0x30),
        0xbb | 0x6b if cfg!(windows) => Some('='),
        0xbd | 0x6d if cfg!(windows) => Some('-'),
        0xbc if cfg!(windows) => Some(','),
        _ if cfg!(windows) => None,
        _ => char::from_u32(event.unmodified_character as u32).filter(|c| !c.is_control()),
    };
    let key = match (named, sign) {
        (Some(named), _) => Key::Named(named),
        (None, Some(sign)) => Key::Character(sign.to_string().into()),
        (None, None) => return 0,
    };
    if crate::shortcut_for(&key, modifiers).is_none_or(|s| s.page_first()) {
        return 0;
    }
    shared.send(view, Event::Chord(key, modifiers));
    1
}

wrap_find_handler! {
    struct PageFind {
        view: ViewId,
        shared: Arc<Shared>,
    }

    impl FindHandler {
        fn on_find_result(&self, browser: Option<&mut Browser>, _identifier: ::std::os::raw::c_int, count: ::std::os::raw::c_int, _selection_rect: Option<&Rect>, active_match_ordinal: ::std::os::raw::c_int, final_update: ::std::os::raw::c_int) {
            // The first answer only counts. Off to the first place then, as the user expects; that answer says which it is.
            if final_update == 1 && count > 0 && active_match_ordinal == 0 {
                let query = self.shared.views.lock().unwrap().get_mut(&self.view).and_then(|v| (!v.last_find.is_empty() && !std::mem::replace(&mut v.found, true)).then(|| v.last_find.clone()));
                if let (Some(query), Some(host)) = (query, browser.and_then(|b| b.host())) {
                    return host.find(Some(&query.as_str().into()), 1, 0, 1);
                }
            }
            if final_update == 1 {
                self.shared.send(self.view, Event::Find { matches: count.max(0) as u32, active: active_match_ordinal.max(0) as u32 });
            }
        }
    }
}

wrap_browser_view_delegate! {
    struct PageViewStyle {
        style: RuntimeStyle,
    }

    impl ViewDelegate {}
    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle {
            self.style
        }

        // Never shown: our own is. But extensions' popups belong to their buttons in it.
        fn chrome_toolbar_type(&self, _browser_view: Option<&mut BrowserView>) -> ChromeToolbarType {
            ChromeToolbarType::NORMAL
        }
    }
}

wrap_window_delegate! {
    struct PageWindow {
        view: ViewId,
        page: Arc<Mutex<Option<BrowserView>>>,
    }

    impl ViewDelegate {}
    impl PanelDelegate {}
    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut cef::Window>) {
            if let (Some(window), Some(page)) = (window, self.page.lock().unwrap().as_ref()) {
                window.add_child_view(Some(&mut cef::View::from(page)));
                #[cfg(windows)]
                compositor::adopt(self.view, window);
                #[cfg(not(windows))]
                window.show();
                page.request_focus();
                #[cfg(target_os = "macos")]
                if let Some(c) = get() {
                    c.compositor.send(ToCompositor::Page(self.view, window.window_handle() as usize));
                }
            }
        }

        fn on_window_destroyed(&self, _window: Option<&mut cef::Window>) {
            *self.page.lock().unwrap() = None;
        }

        // Unanswered, this means no (the bindings' default), and the window would never go.
        fn can_close(&self, _window: Option<&mut cef::Window>) -> ::std::os::raw::c_int {
            1
        }

        fn is_frameless(&self, _window: Option<&mut cef::Window>) -> ::std::os::raw::c_int {
            1
        }

        fn window_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::CHROME
        }

        // On Linux as large as the last page was: ours tells the true size a moment later, but by then the page may
        // have begun to lay itself out.
        fn initial_bounds(&self, _window: Option<&mut cef::Window>) -> Rect {
            let last = if cfg!(target_os = "linux") { LAST_SIZE.load(std::sync::atomic::Ordering::Relaxed) } else { 0 };
            let (width, height) = if last == 0 { (800, 600) } else { ((last >> 32) as i32, last as u32 as i32) };
            Rect { x: 0, y: 0, width, height }
        }

        // A click on a page while our window has the keyboard is a click on the page, not only the
        // one that hands it over.
        #[cfg(target_os = "macos")]
        fn accepts_first_mouse(&self, _window: Option<&mut cef::Window>) -> State {
            State::ENABLED
        }

        // Our compositor knows which tab a window belongs to by its app id.
        #[cfg(not(windows))]
        fn linux_window_properties(&self, _window: Option<&mut cef::Window>, properties: Option<&mut LinuxWindowProperties>) -> ::std::os::raw::c_int {
            let Some(p) = properties else { return 0 };
            let id = format!("{}{}", compositor::APP_ID_PREFIX, self.view.0);
            p.wayland_app_id = id.as_str().into();
            1
        }
    }
}

fn create_page(view: ViewId, url: String, private: bool, shared: Arc<Shared>) {
    if failure().is_some() {
        return shared.send(view, unavailable());
    }
    need();
    on_ui(move || {
        let mut client = PageClient::new(view, shared);
        let mut network = Network::new();
        let mut context = if private {
            // In memory only (no cache path), dropped with the tab.
            request_context_create_context(Some(&RequestContextSettings::default()), Some(&mut network))
        } else {
            // The normal profile. Our own handle to it, as CEF takes a request handler only here.
            request_context_cef_create_context_shared(request_context_get_global_context().as_mut(), Some(&mut network))
        };
        if let Some(context) = &context {
            privacy::apply(context);
            extensions::unpin(context);
        }
        let page = browser_view_create(
            Some(&mut client),
            Some(&url.as_str().into()),
            Some(&BrowserSettings::default()),
            None,
            context.as_mut(),
            Some(&mut PageViewStyle::new(RuntimeStyle::CHROME)),
        );
        window_create_top_level(Some(&mut PageWindow::new(view, Arc::new(Mutex::new(page)))));
    });
}

/// The numbers of Linux. The last two as mice send them (BTN_SIDE, BTN_EXTRA): BTN_BACK and BTN_FORWARD would say it better,
/// but GTK and Qt take those for buttons without a meaning.
const BUTTONS: [(MouseButton, u32); 5] = [
    (MouseButton::Left, 0x110),
    (MouseButton::Right, 0x111),
    (MouseButton::Middle, 0x112),
    (MouseButton::Back, 0x113),
    (MouseButton::Forward, 0x114),
];

impl Chromium {
    /// A window of the UI's exists: pages can be shown in it.
    #[cfg(target_os = "linux")]
    pub fn attach(&self, id: iced::window::Id, window: &dyn iced::window::Window) {
        use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
        let handles = (window.display_handle().map(|h| h.as_raw()), window.window_handle().map(|h| h.as_raw()));
        if let (Ok(RawDisplayHandle::Wayland(d)), Ok(RawWindowHandle::Wayland(w))) = handles {
            self.compositor.send(ToCompositor::Attach(id, d.display.as_ptr() as usize, w.surface.as_ptr() as usize));
        }
    }

    #[cfg(target_os = "macos")]
    pub fn attach(&self, id: iced::window::Id, window: &dyn iced::window::Window) {
        use raw_window_handle::RawWindowHandle;
        if let Ok(RawWindowHandle::AppKit(w)) = window.window_handle().map(|h| h.as_raw()) {
            self.compositor.send(ToCompositor::Attach(id, 0, w.ns_view.as_ptr() as usize));
        }
    }

    #[cfg(windows)]
    pub fn attach(&self, id: iced::window::Id, window: &dyn iced::window::Window) {
        use raw_window_handle::RawWindowHandle;
        if let Ok(RawWindowHandle::Win32(w)) = window.window_handle().map(|h| h.as_raw()) {
            crate::windows::fill(w.hwnd.get());
            self.compositor.send(ToCompositor::Attach(id, 0, w.hwnd.get() as usize));
        }
    }

    /// The UI wants the keyboard: the page's window has it otherwise.
    #[cfg(not(target_os = "linux"))]
    pub fn keys_to_ui(&self, id: iced::window::Id) {
        self.compositor.send(ToCompositor::KeysToUi(id));
    }

    /// A shortcut pressed on the page has been carried out, and the page is still the one in use.
    #[cfg(windows)]
    pub fn keys_to_page(&self, id: iced::window::Id) {
        self.compositor.send(ToCompositor::KeysToPage(id));
    }

    /// The layer a helper process draws this page on, or its window there.
    #[cfg(not(target_os = "linux"))]
    pub fn layer(&self, view: ViewId, context: u32) {
        self.compositor.send(ToCompositor::Layer(view, context));
    }

    /// A page of a helper's was pressed, in its own window.
    #[cfg(windows)]
    pub fn pressed(&self, view: ViewId) {
        self.compositor.send(ToCompositor::Pressed(view));
    }

    /// Where the page area begins in the window, in pixels.
    pub fn place(&self, id: iced::window::Id, x: i32, y: i32) {
        self.compositor.send(ToCompositor::Place(id, x, y));
    }

    /// The scale of the monitor the window is on.
    #[cfg(target_os = "linux")]
    pub fn scale(&self, id: iced::window::Id, scale: f32) {
        self.compositor.send(ToCompositor::Scale(id, scale as f64));
    }

    /// This window has something to ask: to the front with it, if the desktop allows.
    pub fn activate(&self, id: iced::window::Id) {
        self.compositor.send(ToCompositor::Activate(id));
    }

    /// The desktop gave this window the keyboard: its page gets it.
    pub fn focused(&self, id: iced::window::Id) {
        self.compositor.send(ToCompositor::Focus(id));
    }

    /// Closing has been decided: a browser started from here on waits for this one to end, instead of
    /// handing it addresses that nobody would see.
    pub fn closing(&self) {
        if let Some(lock) = self.lock.lock().unwrap().as_mut() {
            lock.closing();
        }
    }

    /// Whether the window shows something of its own over the page area. Takes effect together with
    /// its next frame.
    pub fn beneath(&self, id: iced::window::Id, beneath: bool) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.compositor.send(ToCompositor::Beneath(id, beneath, tx));
        let _ = rx.recv_timeout(Duration::from_millis(100));
    }

    /// Whether the window shows a page, or one of the browser's own. Takes effect together with its next frame.
    #[cfg(target_os = "linux")]
    pub fn page(&self, id: iced::window::Id, page: bool) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.compositor.send(ToCompositor::Page(id, page, tx));
        let _ = rx.recv_timeout(Duration::from_millis(100));
    }

    /// Must come before a window of the UI's closes; returns once nothing uses it any more.
    pub fn detach(&self, id: iced::window::Id) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.compositor.send(ToCompositor::Detach(id, tx));
        #[cfg(windows)]
        compositor::wait(rx, Duration::from_secs(2));
        #[cfg(not(windows))]
        let _ = rx.recv_timeout(Duration::from_secs(2));
    }

    pub fn cancel_download(&self, id: u64) {
        self.shared.cancel_download(id);
    }

    pub fn set_events(&self, events: mpsc::UnboundedSender<(ViewId, Event)>) {
        *self.shared.events.lock().unwrap() = Some(events);
        // Not before: what is sent while nobody listens is lost.
        extensions::watch(self.shared.clone());
    }

    /// The name of our compositor, for engines in helper processes.
    pub fn socket(&self) -> &str {
        &self.compositor.socket
    }

    /// A helper's view is gone.
    pub fn forget(&self, view: ViewId) {
        self.compositor.send(ToCompositor::Forget(view));
    }

    /// See `ToCompositor::Whole` and `ToCompositor::Small`.
    #[cfg(target_os = "linux")]
    pub fn drawn(&self, view: ViewId, whole: bool) {
        self.compositor.send(if whole { ToCompositor::Whole(view) } else { ToCompositor::Small(view) });
    }

    /// The part of a command that our compositor carries out, for the pages of any engine; `true` if
    /// there is nothing left to do.
    pub fn compose(&self, view: ViewId, command: &Command) -> bool {
        let comp = |m| self.compositor.send(m);
        match command {
            Command::Resize { width, height } => {
                LAST_SIZE.store((*width as u64) << 32 | *height as u64, std::sync::atomic::Ordering::Relaxed);
                comp(ToCompositor::Size(view, *width, *height))
            }
            Command::Visible(Some(window)) => comp(ToCompositor::Shown(*window, view)),
            Command::Visible(None) => {
                comp(ToCompositor::Dismiss(view));
                #[cfg(target_os = "linux")]
                comp(ToCompositor::Hidden(view));
            }
            Command::DismissPopups => comp(ToCompositor::Dismiss(view)),
            Command::Input(input) => {
                comp(match *input {
                    Input::MouseMove { x, y } => ToCompositor::Motion(view, x as f64, y as f64),
                    Input::MouseButton { x, y, button, pressed } => {
                        comp(ToCompositor::Motion(view, x as f64, y as f64));
                        let code = BUTTONS.iter().find(|b| std::mem::discriminant(&b.0) == std::mem::discriminant(&button)).map(|b| b.1).unwrap_or(0x110);
                        ToCompositor::Button(view, code, pressed)
                    }
                    Input::Wheel { x, y, dx, dy } => {
                        comp(ToCompositor::Motion(view, x as f64, y as f64));
                        ToCompositor::Wheel(dx as f64, dy as f64)
                    }
                    Input::MouseLeave => ToCompositor::Leave,
                    Input::Key { code, pressed } => ToCompositor::Key(view, code, pressed),
                });
            }
            _ => return false,
        }
        true
    }

    pub fn send(&self, view: ViewId, command: Command) {
        let comp = |m| self.compositor.send(m);
        if let Command::Visible(Some(_)) = &command {
            let mut views = self.shared.views.lock().unwrap();
            let asleep = views.get_mut(&view).and_then(|v| std::mem::take(&mut v.asleep).then(|| v.browser.clone())?);
            drop(views);
            if let Some(browser) = asleep {
                on_ui(move || {
                    patched(&browser, "Nivium.wake");
                });
            }
        }
        if self.compose(view, &command) {
            return;
        }
        // Commands that do not need the page itself.
        match &command {
            Command::Open { private } => {
                self.shared.views.lock().unwrap().insert(view, View { private: *private, ..Default::default() });
                return;
            }
            Command::Answer(id, answer) => return self.shared.answer(view, *id, *answer),
            Command::Reply(id, text) => return self.shared.answer_question(view, *id, text.is_some()),
            Command::AskClose => return self.ask_close(view),
            Command::ForgetPermission(permission) => return self.shared.forget_permission(view, *permission),
            _ => {}
        }
        if let Command::Close = command {
            self.shared.drop_questions(view);
            self.shared.page_left(view);
        }
        let mut views = self.shared.views.lock().unwrap();
        let Some(v) = views.get_mut(&view) else { return };
        if let Command::Close = command {
            if self.shared.downloading(view) && let Some(browser) = v.browser.clone() {
                let empty = v.empty;
                v.closing = true;
                drop(views);
                comp(ToCompositor::Dismiss(view));
                // The page itself ends now.
                if let Some(frame) = browser.main_frame().filter(|_| !empty) {
                    frame.load_url(Some(&"about:blank".into()));
                }
                return;
            }
            let v = views.remove(&view);
            drop(views);
            comp(ToCompositor::Dismiss(view));
            comp(ToCompositor::Forget(view));
            match v.map(|v| (v.browser, v.shown, v.empty || v.closing)) {
                Some((Some(browser), true, empty)) => self.shared.part(browser, empty),
                Some((Some(browser), false, _)) => leave::shut(browser),
                _ => {}
            }
            return;
        }
        let Some(browser) = v.browser.clone() else {
            // The page window is made by the first navigation.
            if let (Command::Navigate(url), false) = (&command, v.created) {
                v.created = true;
                let (url, private) = (url.clone(), v.private);
                drop(views);
                comp(ToCompositor::Expect(view));
                create_page(view, url, private, self.shared.clone());
            } else {
                v.pending.push(command);
            }
            return;
        };
        v.awaited |= matches!(command, Command::Navigate(_));
        let login_frame = v.login_frame.clone();
        let next_find = match &command {
            Command::Find { query, .. } => {
                let next = std::mem::replace(&mut v.last_find, query.clone()) == *query;
                v.found &= next;
                next
            }
            Command::StopFind => {
                v.last_find.clear();
                false
            }
            _ => false,
        };
        // Not held while CEF is called: on macOS this is CEF's own thread, and it calls back at once.
        drop(views);
        match command {
            Command::Navigate(url) => {
                if let Some(frame) = browser.main_frame() {
                    frame.load_url(Some(&url.as_str().into()));
                }
            }
            Command::Back => browser.go_back(),
            Command::Forward => browser.go_forward(),
            Command::Reload => browser.reload(),
            // One that came from a form by its address alone: nothing is sent twice, nor the user asked about it.
            Command::Again => on_ui(move || {
                let entry = browser.host().and_then(|h| h.visible_navigation_entry());
                match browser.main_frame().filter(|_| entry.is_some_and(|e| e.has_post_data() == 1)) {
                    Some(frame) => {
                        let url = CefString::from(&frame.url()).to_string();
                        frame.load_url(Some(&url.split('#').next().unwrap_or(&url).into()));
                    }
                    None => browser.reload(),
                }
            }),
            Command::ReloadFresh => browser.reload_ignore_cache(),
            Command::Stop => browser.stop_load(),
            Command::Sleep if self.shared.downloading(view) => {}
            Command::Sleep => {
                let shared = self.shared.clone();
                on_ui(move || {
                    if patched(&browser, "Nivium.sleep") {
                        if let Some(v) = shared.views.lock().unwrap().get_mut(&view) {
                            v.asleep = true;
                        }
                        shared.send(view, Event::Slept(None));
                    }
                });
            }
            Command::Print | Command::Save | Command::DevTools => on_ui(move || {
                // Chromium's own command (IDC_SAVE_PAGE): it asks where, through `asks.rs`.
                const SAVE: i32 = 35004;
                let Some(host) = browser.host() else { return };
                match command {
                    Command::Print => host.print(),
                    Command::Save => host.execute_chrome_command(SAVE, WindowOpenDisposition::CURRENT_TAB),
                    _ if host.has_dev_tools() == 1 => host.close_dev_tools(),
                    _ => show_dev_tools(view, &host, None),
                }
            }),
            Command::Stay => {
                let shared = self.shared.clone();
                on_ui(move || shared.still_here(view, Some(browser)));
            }
            Command::FillLogin(name) => {
                let origin = browser.main_frame().and_then(|f| crate::passwords::origin(&CefString::from(&f.url()).to_string()));
                let (Some(frame), Some(origin)) = (login_frame, origin) else { return };
                match name {
                    Some(name) => {
                        let Some(login) = crate::passwords::for_origin(&origin).into_iter().find(|l| l.username == name) else { return };
                        crate::passwords::used(&origin, &name);
                        logins::send_fill(frame, Some(login.username), login.password);
                    }
                    None => logins::send_fill(frame, None, crate::passwords::generate()),
                }
            }
            Command::ExitFullscreen => on_ui(move || {
                if let Some(host) = browser.host() {
                    host.exit_fullscreen(1);
                }
            }),
            Command::Mute(on) => on_ui(move || {
                if let Some(host) = browser.host() {
                    host.set_audio_muted(on as _);
                }
            }),
            // The button again while the page shows an extension's popup closes it, as in Chrome: Esc does.
            #[cfg(windows)]
            Command::Extension(_) if compositor::EXTENSION_POPUPS.lock().unwrap().contains(&view) => comp(ToCompositor::Dismiss(view)),
            Command::Extension(_) if compositor::EXTENSION_POPUPS.lock().unwrap().contains(&view) => {
                comp(ToCompositor::Key(view, 1, true));
                comp(ToCompositor::Key(view, 1, false));
            }
            Command::Extension(id) => {
                comp(ToCompositor::Corner(view));
                extensions::press(browser, id);
            }
            Command::Zoom(z) => on_ui(move || {
                if let Some(host) = browser.host() {
                    host.set_zoom_level((z as f64).ln() / 1.2f64.ln());
                }
            }),
            Command::Find { query, forward } => on_ui(move || {
                if let Some(host) = browser.host() {
                    host.find(Some(&query.as_str().into()), forward as _, 0, next_find as _);
                }
            }),
            Command::StopFind => on_ui(move || {
                if let Some(host) = browser.host() {
                    host.stop_finding(1);
                }
            }),
            _ => {}
        }
    }
}

fn connection(status: &Sslstatus) -> crate::certificate::Connection {
    let bits = status.cert_status().get_raw() as u32;
    // `cef_cert_status_t`; the worst first.
    const PROBLEMS: [(u32, &str); 7] = [
        (1 << 6, "Not safe: this site's certificate has been revoked"),
        (1, "Not safe: this certificate belongs to another site"),
        (1 << 2, "Not safe: nobody trustworthy vouches for this site"),
        (1 << 1, "Not safe: this site's certificate is expired, or not valid yet"),
        (1 << 8 | 1 << 11, "Not safe: this site's certificate is too weak"),
        (1 << 7 | 1 << 14 | 1 << 15, "Not safe: this site's certificate is not valid"),
        (1 << 13, "Not safe: this is not the certificate this site should have"),
    ];
    let problem = PROBLEMS.iter().find(|(mask, _)| bits & mask != 0).map(|p| p.1);
    let protocol = match status.sslversion().get_raw() as u32 {
        3 => "TLS 1.0 (outdated)",
        4 => "TLS 1.1 (outdated)",
        5 => "TLS 1.2",
        6 => "TLS 1.3",
        7 => "QUIC (TLS 1.3)",
        _ => "Unknown",
    };
    let bytes = |value: BinaryValue| {
        let mut bytes = vec![0; value.size()];
        value.data(Some(&mut bytes), 0);
        bytes
    };
    let certificate = status.x509_certificate();
    let own = certificate.as_ref().and_then(|c| c.derencoded()).map(bytes);
    let mut above = vec![None; certificate.as_ref().map_or(0, |c| c.issuer_chain_size())];
    if let Some(c) = certificate.as_ref().filter(|_| !above.is_empty()) {
        c.derencoded_issuer_chain(Some(&mut above));
    }
    let chain = own.into_iter().chain(above.into_iter().flatten().map(bytes));
    crate::certificate::Connection::new(protocol.into(), problem, status.content_status().get_raw() as u32 != 0, chain)
}
