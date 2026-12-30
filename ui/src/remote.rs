//! Engines that run as helper processes (`engines/`): one process for all normal tabs of an engine,
//! one for its private tabs, which keeps nothing on disk. Started when first needed; if one
//! crashes, only its tabs are gone.
//!
//! A helper's pages are windows in our own compositor, like Chromium's, so input, frames and the
//! tab switch work the same way (`Chromium::send`). The rest goes over `engines/protocol.rs`.

#[path = "../../engines/protocol.rs"]
pub mod protocol;

use crate::downloads::{Download, State};
use crate::engine::{Answer, Ask, Command, DialogKind, EngineKind, Event, Extension, ExtensionButton, ExtensionIcon, ExtensionMore, MenuItem, PageKey, Permission, ViewId};
use crate::passwords;
use crate::pick::{self, Kind, Wanted};
use crate::pulse::Pulse;
use iced::futures::channel::mpsc;
use protocol::{FromHelper, Manage, Printout, ToHelper, Wish};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The helper program of an engine, if it is installed next to the browser.
#[cfg(windows)]
pub fn program(engine: EngineKind) -> Option<PathBuf> {
    // Firefox's own program, which starts the engine: what makes it our helper is said as it is started (`gecko`).
    let path = std::env::current_exe().ok()?.with_file_name("gecko").join("firefox.exe");
    (engine == EngineKind::Gecko && path.is_file()).then_some(path)
}

/// The helper program of an engine, if it is installed next to the browser.
#[cfg(not(windows))]
pub fn program(engine: EngineKind) -> Option<PathBuf> {
    let name = match engine {
        EngineKind::Ladybird => "browser-ladybird",
        EngineKind::Gecko => "browser-gecko",
        EngineKind::Chromium => return None,
    };
    let own = std::env::current_exe().ok()?;
    let path = own.with_file_name(name);
    // In a Mac app they lie beside the program's folder: Nivium.app/Contents/Helpers.
    #[cfg(target_os = "macos")]
    let path = if path.is_file() { path } else { own.parent()?.with_file_name("Helpers").join(name) };
    path.is_file().then_some(path)
}

/// Where an engine keeps its data.
pub fn data_dir(engine: EngineKind) -> PathBuf {
    crate::profile::data_dir().with_file_name(engine.name().to_lowercase())
}

/// What every helper must know about the settings.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    pub https_only: bool,
    pub dark: bool,
    pub block: bool,
    /// Trackers and foreign cookies on pages of these sites.
    pub allowed: Vec<String>,
    pub block_cookies: bool,
    pub resist_fingerprinting: bool,
    pub fingerprinting_allowed: Vec<String>,
    pub protected_media: bool,
}

/// Gecko, but for private tabs.
const GECKO_ITSELF: (EngineKind, bool) = (EngineKind::Gecko, false);

pub struct Remotes {
    events: mpsc::UnboundedSender<(ViewId, Event)>,
    /// By engine, and whether for private tabs.
    helpers: HashMap<(EngineKind, bool), Helper>,
    views: HashMap<ViewId, (EngineKind, bool)>,
    rules: Rules,
    /// It ends without the browser ending: nobody needed it any more, or it did not answer. The next one waits for it, as it
    /// has the data.
    resting: Option<std::thread::JoinHandle<()>>,
    /// What that one had only in its memory.
    cookies: Option<String>,
}

/// To a helper: messages, a line each. A thread writes them, so that one that has stopped listening holds up nobody.
type Pipe = std::sync::mpsc::Sender<String>;

fn pipe(mut to: ChildStdin, engine: EngineKind) -> std::io::Result<Pipe> {
    let (pipe, lines) = std::sync::mpsc::channel::<String>();
    let write = move || {
        for line in lines {
            // A dead helper shows by the end of its output.
            if to.write_all(line.as_bytes()).is_err() {
                return;
            }
        }
    };
    std::thread::Builder::new().name(format!("to-{}", engine.name())).spawn(write)?;
    Ok(pipe)
}

/// Tells a helper for private tabs where the module for protected media is. (Its sandbox reads this, too.)
pub const WIDEVINE: &str = "NIVIUM_WIDEVINE";

/// The newest that Gecko has downloaded.
pub fn widevine(engine: EngineKind) -> Option<PathBuf> {
    let versions = std::fs::read_dir(data_dir(engine).join("profile").join("gmp-widevinecdm")).ok()?;
    let whole = versions.flatten().map(|v| v.path()).filter(|v| v.join("manifest.json").is_file());
    whole.max_by_key(|v| v.metadata().and_then(|m| m.modified()).ok())
}

/// The origin of the login field that had the keyboard last, for each view.
type LoginFields = Arc<Mutex<HashMap<u64, String>>>;

/// Who wants to know which of a helper's pages may have unsaved changes.
type Objections = Arc<Mutex<Option<std::sync::mpsc::Sender<Vec<ViewId>>>>>;

/// What the desktop shows for a helper, and goes with it.
#[derive(Default)]
struct Desk {
    notes: HashMap<u64, crate::notify::Hold>,
    /// Who waits for a PDF or a saved page, by the view and the question.
    made: HashMap<(u64, u64), std::sync::mpsc::Sender<bool>>,
    /// The downloads under way.
    downloads: HashMap<u64, Download>,
}

struct Helper {
    child: Child,
    /// First of what goes with it: nothing may use the folders any more.
    #[cfg(windows)]
    _leash: Option<crate::windows::Leash>,
    to: Pipe,
    /// Its open views; told if it dies.
    views: Arc<Mutex<HashSet<ViewId>>>,
    logins: LoginFields,
    objections: Objections,
    /// It has been asked for Widevine, and has not answered.
    fetching: Arc<AtomicBool>,
    pulse: Pulse,
    _folders: Folders,
}

/// Folders made for one helper, gone with it. Helpers are locked out of the user's own files.
struct Folders {
    /// In memory: also the storage of private tabs.
    temp: PathBuf,
    /// Copies of the files the user gives to pages.
    uploads: PathBuf,
}

impl Folders {
    fn new() -> std::io::Result<Self> {
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Relaxed);
        // Short: Ladybird puts sockets below it, whose whole path may have 107 bytes.
        let name = format!("nivium-{}-{n}", std::process::id());
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let folders = Self { temp: runtime.join(&name), uploads: crate::profile::data_dir().with_file_name("uploads").join(&name) };
        let make = |path: &PathBuf| {
            std::fs::create_dir_all(path.parent().unwrap())?;
            if n == 0 {
                crate::import::remove_left(path.parent().unwrap(), "nivium-");
            }
            crate::import::private_folder(path)
        };
        make(&folders.temp)?;
        make(&folders.uploads)?;
        Ok(folders)
    }
}

impl Drop for Folders {
    fn drop(&mut self) {
        // Processes that have been ended may hold on to their files for a moment.
        #[cfg(windows)]
        for _ in 0..40 {
            if std::fs::remove_dir_all(&self.temp).is_ok() || !self.temp.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let _ = std::fs::remove_dir_all(&self.temp);
        let _ = std::fs::remove_dir_all(&self.uploads);
    }
}

/// A file, or a folder with what is in it; how large that is.
fn copy(from: &Path, to: &Path) -> std::io::Result<u64> {
    if !from.is_dir() {
        return std::fs::copy(from, to);
    }
    std::fs::create_dir_all(to)?;
    let mut size = 0;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        // No links: they could lead anywhere.
        if !entry.file_type()?.is_symlink() {
            size += copy(&entry.path(), &to.join(entry.file_name()))?;
        }
    }
    Ok(size)
}

/// A saved page goes where the user wants it, with the folder of what belongs to it (see `save.sys.mjs`).
fn take_page(from: &Path, to: &Path) -> std::io::Result<u64> {
    let parts = |page: &Path| page.with_file_name(format!("{}_files", page.file_stem().unwrap_or_default().to_string_lossy()));
    let mut size = copy(from, to)?;
    if parts(from).is_dir() {
        size += copy(&parts(from), &parts(to))?;
    }
    Ok(size)
}

/// Copies what the user picked to where the helper may read it. On most file systems of today a copy
/// takes no space until one of the two changes.
fn hand_over(paths: Vec<PathBuf>, uploads: &Path, id: u64) -> Vec<PathBuf> {
    let copied = paths.iter().enumerate().map(|(i, from)| {
        // A folder each: two files may have the same name.
        let folder = uploads.join(format!("{id}-{i}"));
        std::fs::create_dir_all(&folder)?;
        let to = folder.join(from.file_name().unwrap_or_default());
        copy(from, &to)?;
        Ok(to)
    });
    copied.collect::<std::io::Result<_>>().unwrap_or_else(|e| {
        eprintln!("the files could not be handed to the page: {e}");
        vec![]
    })
}

/// Windows: what `engines/gecko/browser-gecko` does elsewhere: starts Firefox's engine with our own layer in place of its
/// interface.
#[cfg(windows)]
fn gecko(program: &Path, private: bool, lists: &Path, temp: &Path) -> std::io::Result<std::process::Command> {
    use std::os::windows::io::AsRawHandle;
    let profile = if private { temp.to_owned() } else { data_dir(EngineKind::Gecko) }.join("profile");
    std::fs::create_dir_all(&profile)?;
    if private {
        std::fs::write(profile.join("user.js"), "user_pref(\"browser.privatebrowsing.autostart\", true);\n")?;
    }
    let mut command = crate::downloads::program(program);
    command.arg("-app").arg(program.with_file_name("nivium").join("application.ini")).arg("-profile").arg(profile);
    // Its first process starts the real one, and is to stay as long as that does.
    command.args(["-no-remote", "-new-instance", "-wait-for-browser"]);
    command.envs(["MOZ_REMOTE_SETTINGS_DEVTOOLS", "MOZ_CRASHREPORTER_DISABLE", "MOZ_LEGACY_PROFILES", "MOZ_ALLOW_DOWNGRADE"].map(|v| (v, "1")));
    command.env("NIVIUM_LISTS", lists).env("TEMP", temp).env("TMP", temp);
    // Where it writes what is not for us; it must lead somewhere (`pipe.sys.mjs`).
    if std::io::stderr().as_raw_handle().is_null() {
        command.stderr(Stdio::null());
    }
    Ok(command)
}

impl Helper {
    fn start(engine: EngineKind, private: bool, rules: &Rules, events: mpsc::UnboundedSender<(ViewId, Event)>) -> Result<Self, String> {
        let program = program(engine).ok_or_else(|| format!("{} is not installed", engine.name()))?;
        let chromium = crate::chromium::get().ok_or("pages cannot be shown here")?;
        let lists = crate::profile::data_dir().with_file_name("filters");
        let folders = Folders::new().map_err(|e| e.to_string())?;
        // Locked in on the way (`confined.rs`).
        #[cfg(target_os = "linux")]
        let mut command = {
            let mut own = crate::downloads::program(std::env::current_exe().map_err(|e| e.to_string())?);
            own.arg(crate::confined::FLAG).arg(program);
            own
        };
        #[cfg(target_os = "macos")]
        let mut command = crate::downloads::program(program);
        #[cfg(windows)]
        let mut command = gecko(&program, private, &lists, &folders.temp).map_err(|e| e.to_string())?;
        #[cfg(not(windows))]
        if private {
            command.arg("--private");
        } else {
            let data = data_dir(engine);
            std::fs::create_dir_all(&data).map_err(|e| e.to_string())?;
            command.arg(data);
        }
        if private {
            // What the other tabs have for protected media, instead of a download for each time.
            if let Some(module) = widevine(engine) {
                command.env(WIDEVINE, module);
            }
        }
        #[cfg(target_os = "macos")]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(not(windows))]
        command.arg(lists).arg(&folders.temp).arg(&folders.uploads);
        let mut child = command
            .env("TMPDIR", &folders.temp)
            .env("XDG_CACHE_HOME", folders.temp.join("cache"))
            .env("NIVIUM_DOWNLOADS", crate::downloads::folder())
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .env("WAYLAND_DISPLAY", chromium.socket())
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        #[cfg(windows)]
        let leash = crate::windows::Leash::on(&child).inspect_err(|e| eprintln!("{} is on no leash: {e}", engine.name())).ok();
        let to = pipe(child.stdin.take().unwrap(), engine).map_err(|e| e.to_string())?;
        let views: Arc<Mutex<HashSet<ViewId>>> = Arc::default();
        let logins = LoginFields::default();
        let objections = Objections::default();
        let fetching = Arc::new(AtomicBool::new(false));
        let pulse = Pulse::start(events.clone(), {
            let to = to.clone();
            move || send(&to, &ToHelper::Ping)
        });
        let beat = pulse.beat();
        let from = BufReader::new(child.stdout.take().unwrap());
        #[cfg(target_os = "macos")]
        let group = child.id() as i32;
        std::thread::Builder::new()
            .name(format!("from-{}", engine.name()))
            .spawn({
                let (to, views, logins, objections, fetching) = (to.clone(), views.clone(), logins.clone(), objections.clone(), fetching.clone());
                let (uploads, temp) = (folders.uploads.clone(), folders.temp.clone());
                move || {
                    let mut desk = Desk::default();
                    for line in from.lines().map_while(Result::ok) {
                        match serde_json::from_str(&line) {
                            Ok(FromHelper::Pong) => beat.answered(),
                            Ok(FromHelper::WouldAsk(pages)) => {
                                if let Some(asked) = objections.lock().unwrap().take() {
                                    let _ = asked.send(pages.into_iter().map(ViewId).collect());
                                }
                            }
                            Ok(FromHelper::Widevine(there)) => {
                                fetching.store(false, Relaxed);
                                let _ = events.unbounded_send((ViewId(0), Event::Widevine(there)));
                            }
                            Ok(message) => receive(message, (engine, private), &to, &events, (&uploads, &temp), &logins, &mut desk),
                            Err(e) => eprintln!("{}: not understood ({e})", engine.name()),
                        }
                    }
                    // It is gone; what it had started must not stay (Ladybird's hub would, for good). On Linux they end with it.
                    #[cfg(target_os = "macos")]
                    // SAFETY: only a signal, to the group of processes made for this helper.
                    unsafe {
                        libc::kill(-group, libc::SIGKILL);
                    }
                    beat.over();
                    if fetching.load(Relaxed) {
                        let _ = events.unbounded_send((ViewId(0), Event::Widevine(false)));
                    }
                    let why = format!("{} has stopped working", engine.name());
                    for mut download in desk.downloads.into_values() {
                        download.state = State::Failed(why.clone());
                        let _ = events.unbounded_send((ViewId(0), Event::Download(download)));
                    }
                    for view in views.lock().unwrap().drain() {
                        let _ = events.unbounded_send((view, Event::Crashed(why.clone())));
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let helper = Self {
            child,
            #[cfg(windows)]
            _leash: leash,
            to,
            views,
            logins,
            objections,
            fetching,
            pulse,
            _folders: folders,
        };
        helper.configure(engine, rules);
        #[cfg(windows)]
        helper.send(&ToHelper::Chords(chords::all()));
        Ok(helper)
    }

    fn configure(&self, engine: EngineKind, rules: &Rules) {
        // Ladybird refuses harmful pages itself: one that the user opens all the same is no longer looked at.
        let opened = if engine == EngineKind::Ladybird { crate::blocker::opened_anyway() } else { vec![] };
        let allowed = rules.allowed.iter().cloned().chain(opened.iter().filter_map(|url| crate::site::site(url))).collect();
        self.send(&ToHelper::Dark(rules.dark));
        self.send(&ToHelper::HttpsOnly(rules.https_only));
        self.send(&ToHelper::Trackers { on: rules.block, allowed });
        self.send(&ToHelper::ForeignCookies { block: rules.block_cookies, allowed: rules.allowed.clone() });
        self.send(&ToHelper::Fingerprinting { resist: rules.resist_fingerprinting, allowed: rules.fingerprinting_allowed.clone() });
        self.send(&ToHelper::ProtectedMedia(rules.protected_media));
    }

    fn send(&self, message: &ToHelper) {
        send(&self.to, message);
    }

    /// Waits until it is gone, at most until then.
    fn wait(&mut self, patience: Instant) {
        while matches!(self.child.try_wait(), Ok(None)) {
            if Instant::now() > patience {
                eprintln!("an engine did not end by itself");
                let _ = self.child.kill();
                let _ = self.child.wait();
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn send(to: &Pipe, message: &ToHelper) {
    if let Ok(line) = serde_json::to_string(message) {
        let _ = to.send(line + "\n");
    }
}

/// Windows: the browser's own shortcuts, for pages that get their keys from the system.
#[cfg(windows)]
mod chords {
    use super::protocol::Chord;
    use iced::keyboard::{Key, Modifiers, key::Named};

    /// By their names on pages. The rest are single signs.
    const NAMED: [(&str, Named); 11] = [
        ("Tab", Named::Tab),
        ("PageUp", Named::PageUp),
        ("PageDown", Named::PageDown),
        ("ArrowLeft", Named::ArrowLeft),
        ("ArrowRight", Named::ArrowRight),
        ("F3", Named::F3),
        ("F4", Named::F4),
        ("F5", Named::F5),
        ("F6", Named::F6),
        ("F11", Named::F11),
        ("F12", Named::F12),
    ];
    const SIGNS: &str = "0123456789abcdefghijklmnopqrstuvwxyz=-,";
    const MODIFIERS: [Modifiers; 4] = [Modifiers::SHIFT, Modifiers::CTRL, Modifiers::ALT, Modifiers::LOGO];

    pub fn read(Chord { key, keys }: &Chord) -> (Key, Modifiers) {
        let named = NAMED.iter().find(|(name, _)| name == key).map(|(_, named)| Key::Named(*named));
        let held = MODIFIERS.iter().enumerate().filter(|(bit, _)| keys & 1 << bit != 0).map(|(_, m)| *m).collect();
        (named.unwrap_or_else(|| Key::Character(key.as_str().into())), held)
    }

    pub fn all() -> Vec<Chord> {
        let names = NAMED.iter().map(|(name, _)| name.to_string()).chain(SIGNS.chars().map(String::from));
        let chords = names.flat_map(|key| (0..16).map(move |keys| Chord { key: key.clone(), keys }));
        chords.filter(|c| { let (key, held) = read(c); crate::shortcut_for(&key, held).is_some_and(|s| !s.page_first()) }).collect()
    }
}

/// Which helper each view is in, for what goes there without the UI (`chromium/mac.rs`, `chromium/win.rs`).
#[cfg(not(target_os = "linux"))]
static PIPES: std::sync::LazyLock<Mutex<HashMap<ViewId, Pipe>>> = std::sync::LazyLock::new(Mutex::default);

/// Tells the helper that has this view something; `false` if none has.
#[cfg(not(target_os = "linux"))]
pub fn tell(view: ViewId, message: impl FnOnce(u64) -> ToHelper) -> bool {
    let pipes = PIPES.lock().unwrap();
    let Some(to) = pipes.get(&view) else { return false };
    send(to, &message(view.0));
    true
}

#[cfg(target_os = "macos")]
fn cursor(name: &str) -> iced::mouse::Interaction {
    use iced::mouse::Interaction as I;
    match name {
        "none" => I::Hidden,
        "context-menu" => I::ContextMenu,
        "help" => I::Help,
        "pointer" => I::Pointer,
        "progress" => I::Progress,
        "wait" => I::Wait,
        "cell" => I::Cell,
        "crosshair" => I::Crosshair,
        "text" | "vertical-text" => I::Text,
        "alias" => I::Alias,
        "copy" => I::Copy,
        "move" => I::Move,
        "no-drop" => I::NoDrop,
        "not-allowed" => I::NotAllowed,
        "grab" => I::Grab,
        "grabbing" => I::Grabbing,
        "e-resize" | "w-resize" | "ew-resize" | "col-resize" => I::ResizingHorizontally,
        "n-resize" | "s-resize" | "ns-resize" | "row-resize" => I::ResizingVertically,
        "ne-resize" | "sw-resize" | "nesw-resize" => I::ResizingDiagonallyUp,
        "nw-resize" | "se-resize" | "nwse-resize" => I::ResizingDiagonallyDown,
        "all-scroll" => I::AllScroll,
        "zoom-in" => I::ZoomIn,
        "zoom-out" => I::ZoomOut,
        _ => I::Idle,
    }
}

/// A helper's downloads are numbered for themselves; the browser's list also holds Chromium's.
const REMOTE: u64 = 1 << 63;
const PRIVATE: u64 = 1 << 62;
const GECKO: u64 = 1 << 61;
/// A page that is saved, numbered by the question about where.
const SAVED: u64 = 1 << 40;

/// Among a page's popups the one an extension shows over it; the compositor counts the others from one.
const EXTENSION_POPUP: u64 = u64::MAX;

fn permission(wish: Wish) -> Permission {
    match wish {
        Wish::Camera => Permission::Camera,
        Wish::Microphone => Permission::Microphone,
        Wish::Notifications => Permission::Notifications,
        Wish::Protected => Permission::Protected,
        Wish::Widevine => Permission::Widevine,
    }
}

fn png(hexadecimal: &str) -> ExtensionIcon {
    ExtensionIcon::Png(iced::widget::image::Handle::from_bytes(hex(hexadecimal)))
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len() / 2).filter_map(|i| u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()).collect()
}

fn receive(message: FromHelper, (engine, private): (EngineKind, bool), to: &Pipe, events: &mpsc::UnboundedSender<(ViewId, Event)>, (uploads, temp): (&Path, &Path), logins: &LoginFields, desk: &mut Desk) {
    let number = |id| REMOTE | if private { PRIVATE } else { 0 } | if engine == EngineKind::Gecko { GECKO } else { 0 } | id;
    let (view, event) = match message {
        FromHelper::Pong => return,
        FromHelper::Url(v, url) => (v, Event::Url(url)),
        FromHelper::Title(v, title) => (v, Event::Title(title)),
        FromHelper::Progress(v, p) => (v, Event::Progress(p)),
        FromHelper::History { view, back, forward } => (view, Event::History { back, forward }),
        FromHelper::NewTab { view, url, behind } => (view, Event::NewTab { url, behind }),
        FromHelper::Icon(v, png) => (v, Event::Icon(hex(&png))),
        FromHelper::Download { id, path, received, total, state } => {
            let state = match state.as_str() {
                "running" => State::Running,
                "done" => State::Done,
                "cancelled" => State::Cancelled,
                _ => State::Failed("the download did not finish".into()),
            };
            let download = Download { id: number(id), path, received, total, state };
            if download.state == State::Running {
                desk.downloads.insert(download.id, download.clone());
            } else {
                desk.downloads.remove(&download.id);
            }
            // Of no tab: it also goes on after its tab is closed.
            (0, Event::Download(download))
        }
        FromHelper::Connection { view, protocol, chain, mixed, problem } => {
            let problem = problem.map(|p| match p {
                protocol::Problem::Certificate => "Not safe: this site's certificate is not in order",
                protocol::Problem::NotLoaded => "This page did not load",
            });
            let encrypted = !protocol.is_empty() || problem.is_some();
            let connection = crate::certificate::Connection::new(protocol, problem, mixed, chain.iter().map(|c| hex(c)));
            (view, Event::Connection(encrypted.then(|| Box::new(connection))))
        }
        #[cfg(target_os = "linux")]
        FromHelper::Small(v) | FromHelper::Whole(v) => {
            if let Some(chromium) = crate::chromium::get() {
                chromium.drawn(ViewId(v), matches!(message, FromHelper::Whole(_)));
            }
            return;
        }
        #[cfg(not(target_os = "linux"))]
        FromHelper::Small(_) | FromHelper::Whole(_) => return,
        FromHelper::Link(v, address) => return crate::chromium::label::hover(ViewId(v), address),
        FromHelper::LoginField { view, origin, at, typed, fresh } => {
            let Some(site) = passwords::origin(&origin) else { return };
            let names = passwords::names(&site, &typed);
            logins.lock().unwrap().insert(view, origin);
            (view, Event::LoginField { origin: site, at, names, fresh })
        }
        FromHelper::LoginFieldGone(v) => (v, Event::LoginFieldGone),
        FromHelper::LoginSent { view, origin, username, password } => {
            let Some(origin) = passwords::origin(&origin) else { return };
            let Some(update) = passwords::news(&origin, &username, &password) else { return };
            (view, Event::LoginSent { origin, username, password, update })
        }
        FromHelper::Outside { view, site, url, clicked } => (view, Event::Outside { site, url, clicked }),
        FromHelper::Ask { view, id, site, wishes, quiet } => (view, Event::Ask(Ask { id, site, wishes: wishes.into_iter().map(permission).collect(), quiet, instead: None })),
        FromHelper::Fetching(v, on) => (v, Event::Fetching(on)),
        FromHelper::Permissions { view, list } => (view, Event::Permissions(list.into_iter().map(|(w, given)| (permission(w), given)).collect())),
        FromHelper::Recording(v, on) => (v, Event::Recording(on)),
        FromHelper::Slept { view, kept } => (view, Event::Slept(Some(kept))),
        FromHelper::Rested(cookies) => (0, Event::Rested(cookies)),
        #[cfg(target_os = "linux")]
        FromHelper::Notify { id, site, title, text, icon, silent, stays } => {
            let to = to.clone();
            let note = crate::notify::Note { site, title, text, icon: hex(&icon), silent, stays };
            desk.notes.insert(id, crate::notify::show(note, move |what| send(&to, &ToHelper::Notified { id, what })));
            return;
        }
        #[cfg(not(target_os = "linux"))]
        FromHelper::Notify { .. } => return,
        FromHelper::NotifyOver(id) => return drop(desk.notes.remove(&id)),
        FromHelper::Blocked(v, n) => (v, Event::Blocked(n)),
        FromHelper::Menu { view, id, at, items } => {
            let items = items
                .into_iter()
                .map(|i| match i {
                    protocol::Item::Entry { label, enabled, chosen } => MenuItem::Entry { label, enabled, chosen },
                    protocol::Item::Heading(label) => MenuItem::Heading(label),
                    protocol::Item::Line => MenuItem::Line,
                })
                .collect();
            (view, Event::Menu { id, at, items })
        }
        FromHelper::Dialog { view, id, kind, message } => {
            let kind = match kind {
                protocol::DialogKind::Alert => DialogKind::Alert,
                protocol::DialogKind::Confirm => DialogKind::Confirm,
                protocol::DialogKind::Prompt(text) => DialogKind::Prompt(text),
                protocol::DialogKind::Leave { reload } => DialogKind::Leave { reload },
                protocol::DialogKind::Question { title, yes, no } => DialogKind::Question { title, yes, no },
                protocol::DialogKind::Login { site, origin, name, safe } => {
                    // Not in private tabs: nothing there should tell of the others.
                    let saved = passwords::origin(&origin).filter(|_| !private).and_then(|o| passwords::for_origin(&o).into_iter().next());
                    match (name, saved) {
                        (Some(name), Some(login)) if name.is_empty() => DialogKind::Login { site, origin, name: Some(login.username), password: login.password, safe },
                        (name, _) => DialogKind::Login { site, origin, name, password: String::new(), safe },
                    }
                }
            };
            (view, Event::Dialog { id, kind, message })
        }
        // Taken out before: see `Objections`.
        FromHelper::WouldAsk(_) | FromHelper::Widevine(_) => return,
        FromHelper::Unused(v, key) => {
            let key = match key {
                protocol::PageKey::Print => PageKey::Print,
                protocol::PageKey::Save => PageKey::Save,
            };
            (v, Event::Unused(key))
        }
        FromHelper::Print { view, id, title } => {
            let (done, made) = std::sync::mpsc::channel();
            desk.made.insert((view, id), done);
            let (to, path) = (to.clone(), temp.join(format!("print-{id}.pdf")));
            return crate::print::run(title, move |paper| {
                let how = paper.map(|p| Printout { path: path.clone(), paper: p.size, margins: p.margins });
                send(&to, &ToHelper::Printout { view, id, how });
                // Also over if the helper is gone.
                made.recv().unwrap_or(false).then_some(path)
            });
        }
        FromHelper::Save { view, id, name } => {
            let (done, made) = std::sync::mpsc::channel();
            desk.made.insert((view, id), done);
            let wanted = Wanted { kind: Kind::Save, title: "Save page".into(), name, accept: vec![], label: String::new() };
            let (to, events, folder) = (to.clone(), events.clone(), temp.join(format!("save-{id}")));
            let number = number(SAVED | id);
            return pick::pick(wanted, move |paths| {
                let places = paths.into_iter().next().and_then(|target| Some((folder.join(target.file_name()?), target)));
                let places = places.filter(|_| std::fs::create_dir_all(&folder).is_ok());
                send(&to, &ToHelper::SaveAs { view, id, path: places.as_ref().map(|(from, _)| from.clone()) });
                let Some((from, target)) = places else { return };
                let tell = |state, received| {
                    let _ = events.unbounded_send((ViewId(0), Event::Download(Download { id: number, path: target.clone(), received, total: None, state })));
                };
                tell(State::Running, 0);
                // Also over if the helper is gone.
                let size = made.recv().unwrap_or(false).then(|| take_page(&from, &target));
                match size {
                    Some(Ok(size)) => tell(State::Done, size),
                    _ => tell(State::Failed("the page could not be saved".into()), 0),
                }
                let _ = std::fs::remove_dir_all(folder);
            });
        }
        FromHelper::Printed { view, id, ok } | FromHelper::Saved { view, id, ok } => {
            if let Some(done) = desk.made.remove(&(view, id)) {
                let _ = done.send(ok);
            }
            return;
        }
        FromHelper::Files { view, id, many, folder, extensions } => {
            let kind = match (folder, many) {
                (true, _) => Kind::Folder,
                (_, true) => Kind::Files,
                _ => Kind::File,
            };
            let accept = extensions.into_iter().map(|e| format!(".{e}")).collect();
            let wanted = Wanted { kind, title: String::new(), name: String::new(), accept, label: String::new() };
            let (to, uploads) = (to.clone(), uploads.join(view.to_string()));
            return pick::pick(wanted, move |paths| send(&to, &ToHelper::Files { view, id, paths: hand_over(paths, &uploads, id) }));
        }
        FromHelper::Address { ask, view, page, url, source, kind, method, names } => {
            use crate::blocker::{Verdict, check, check_names, limits, wants_names, when_read, when_ready};
            let (to, events) = (to.clone(), events.clone());
            let itself = kind == "document";
            let answer = move || {
                let limits = if itself || kind == "sub_frame" { limits(&page, &url, !itself) } else { None };
                let (instead, stop) = match check(&url, &page, &source, &kind, &method) {
                    Verdict::Instead(other) | Verdict::StandIn(other) => (Some(other), false),
                    Verdict::Barred | Verdict::Block => (None, true),
                    _ if itself => (None, false),
                    _ => match names {
                        Some(names) => (None, check_names(&url, &names, &page, &source, &kind, &method)),
                        None if wants_names(&url, &page, &source, &kind) => {
                            return send(&to, &ToHelper::Address { ask, url: None, stop: false, limits: None, names: true });
                        }
                        None => (None, false),
                    },
                };
                send(&to, &ToHelper::Address { ask, url: instead, stop, limits, names: false });
                if let Some(view) = view.filter(|_| stop && itself) {
                    let _ = events.unbounded_send((ViewId(view), Event::Barred(url)));
                }
            };
            return if itself { when_read(answer) } else { when_ready(answer) };
        }
        FromHelper::Page { ask, page, url, classes, ids } => {
            let to = to.clone();
            // On the first start the rules may still be on their way.
            return crate::blocker::when_ready(move || {
                let first = classes.is_empty() && ids.is_empty();
                let hidden = crate::blocker::hide(&page, &url, &classes, &ids);
                let (css, watch, special) = hidden.map_or_else(Default::default, |h| (h.css(), h.watch, h.special));
                let script = if first { crate::blocker::script(&page, &url).unwrap_or_default() } else { String::new() };
                send(&to, &ToHelper::Page { ask, css, watch, special, script });
            });
        }
        FromHelper::Fullscreen(v, on) => (v, Event::Fullscreen(on)),
        FromHelper::HideHere(v, at) => (v, Event::HideHere(at)),
        FromHelper::Hiding { view, parts, wider } => (view, Event::Hiding { parts, wider }),
        FromHelper::HideOver(v) => (v, Event::HideOver),
        FromHelper::Found { view, matches, active } => (view, Event::Find { matches, active }),
        FromHelper::Gone { view, id } => (view, Event::Gone(id)),
        FromHelper::Opened { view, new, url, behind, alone } => (view, Event::Opened { view: ViewId(new), url, behind, alone, private }),
        FromHelper::Activate(v) => (v, Event::Activate),
        // Private tabs have no extensions: their process starts without any.
        FromHelper::Extensions(_) if private => return,
        FromHelper::Extensions(list) => {
            let known = |e: protocol::Extension| Extension {
                id: e.id,
                name: e.name,
                icon: e.icon.map(|i| png(&i)),
                button: e.button,
                on: e.on,
                more: Some(ExtensionMore { version: e.version, about: e.about, options: e.options, broken: e.broken }),
            };
            (0, Event::Extensions(engine, list.into_iter().map(known).collect()))
        }
        FromHelper::Button { view, extension, title: _, icon, dark, badge, on } => {
            let [icon, dark] = [icon, dark].map(|i| i.map(|i| png(&i)));
            (view, Event::ExtensionButton(ExtensionButton { id: extension, icon, dark, badge, on }))
        }
        FromHelper::Popup(v, true) => (v, Event::PopupOpened(EXTENSION_POPUP)),
        FromHelper::Popup(v, false) => (v, Event::PopupClosed(EXTENSION_POPUP)),
        #[cfg(not(target_os = "linux"))]
        FromHelper::Layer(v, context) => (v, Event::Layer(context)),
        #[cfg(target_os = "macos")]
        FromHelper::Cursor(v, name) => (v, Event::Cursor(cursor(&name))),
        #[cfg(windows)]
        FromHelper::Pressed(v) => return crate::chromium::get().into_iter().for_each(|c| c.pressed(ViewId(v))),
        #[cfg(windows)]
        FromHelper::Chord(v, chord) => {
            let (key, held) = chords::read(&chord);
            (v, Event::Chord(key, held))
        }
        #[cfg(target_os = "linux")]
        FromHelper::Layer(..) => return,
        #[cfg(not(target_os = "macos"))]
        FromHelper::Cursor(..) => return,
        #[cfg(not(windows))]
        FromHelper::Pressed(_) | FromHelper::Chord(..) => return,
        FromHelper::Crashed(v, why) => (v, Event::Crashed(why)),
        FromHelper::Closed(v) => (v, Event::Closed),
    };
    let _ = events.unbounded_send((ViewId(view), event));
}

impl Remotes {
    pub fn new(events: mpsc::UnboundedSender<(ViewId, Event)>) -> Self {
        Self { events, helpers: HashMap::new(), views: HashMap::new(), rules: Rules::default(), resting: None, cookies: None }
    }

    /// Whether it was a helper's download.
    pub fn cancel_download(&self, id: u64) -> bool {
        if id & REMOTE == 0 {
            return false;
        }
        let private = id & PRIVATE != 0;
        let from = if id & GECKO != 0 { EngineKind::Gecko } else { EngineKind::Ladybird };
        let helper = self.helpers.iter().find(|((engine, p), _)| *engine == from && *p == private);
        if let Some((_, helper)) = helper {
            helper.send(&ToHelper::CancelDownload(id & !(REMOTE | PRIVATE | GECKO)));
        }
        true
    }

    pub fn configure(&mut self, rules: Rules) {
        self.helpers.iter().for_each(|(key, h)| h.configure(key.0, &rules));
        self.rules = rules;
    }

    /// The helper, started if it is not there.
    fn helper(&mut self, key: (EngineKind, bool)) -> Result<&Helper, String> {
        // One that has died is replaced.
        if self.helpers.get_mut(&key).is_some_and(|h| !matches!(h.child.try_wait(), Ok(None))) {
            self.helpers.remove(&key);
        }
        if !self.helpers.contains_key(&key) {
            let again = key == GECKO_ITSELF;
            // It may hang in the graphics driver, where nothing ends it.
            let patience = Instant::now() + Duration::from_secs(5);
            while again && self.resting.as_ref().is_some_and(|before| !before.is_finished()) {
                if Instant::now() > patience {
                    return Err(format!("The {} from before has not ended yet", key.0.name()));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let helper = Helper::start(key.0, key.1, &self.rules, self.events.clone())?;
            if let Some(cookies) = self.cookies.take_if(|_| again) {
                helper.send(&ToHelper::Cookies(cookies));
            }
            self.helpers.insert(key, helper);
        }
        Ok(&self.helpers[&key])
    }

    pub fn open(&mut self, view: ViewId, engine: EngineKind, private: bool) {
        self.views.insert(view, (engine, private));
        match self.helper((engine, private)) {
            Ok(helper) => helper.send(&ToHelper::Open(view.0)),
            Err(e) => {
                let _ = self.events.unbounded_send((view, Event::Crashed(e)));
                return;
            }
        }
        self.adopt(view, (engine, private));
    }

    /// A view is in this helper.
    pub fn adopt(&mut self, view: ViewId, key: (EngineKind, bool)) {
        self.views.insert(view, key);
        if let Some(helper) = self.helpers.get(&key) {
            helper.views.lock().unwrap().insert(view);
            #[cfg(not(target_os = "linux"))]
            PIPES.lock().unwrap().insert(view, helper.to.clone());
        }
    }

    pub fn fetch_widevine(&mut self) {
        match self.helper((EngineKind::Gecko, false)) {
            Ok(helper) => {
                helper.fetching.store(true, Relaxed);
                helper.send(&ToHelper::FetchWidevine);
            }
            Err(e) => {
                eprintln!("Widevine: {e}");
                let _ = self.events.unbounded_send((ViewId(0), Event::Widevine(false)));
            }
        }
    }

    /// Whether Gecko runs without a tab. (The one for private tabs stays: what they have stored goes with it.)
    pub fn is_idle(&self) -> bool {
        self.helpers.get(&GECKO_ITSELF).is_some_and(|h| h.views.lock().unwrap().is_empty() && !h.fetching.load(Relaxed))
    }

    /// Asks it then whether it may end: an [`Event::Rested`] says so.
    pub fn rest(&mut self) {
        if self.is_idle() {
            self.helpers[&GECKO_ITSELF].send(&ToHelper::Rest);
        }
    }

    pub fn rested(&mut self, cookies: String) {
        // Unless there is a tab again by now.
        if self.is_idle() && let Some(mut helper) = self.helpers.remove(&GECKO_ITSELF) {
            helper.send(&ToHelper::Quit);
            self.cookies = Some(cookies);
            self.resting = Some(std::thread::spawn(move || helper.wait(Instant::now() + Duration::from_secs(3))));
        }
    }

    fn pulse(&self, view: ViewId) -> Option<&Pulse> {
        self.views.get(&view).and_then(|key| self.helpers.get(key)).map(|h| &h.pulse)
    }

    pub fn is_stuck(&self, view: ViewId) -> bool {
        self.pulse(view).is_some_and(Pulse::is_stuck)
    }

    /// Tells the windows of the pages which of them belong to a helper that does not answer.
    #[cfg(windows)]
    pub fn tell_stuck(&self) {
        let Some(chromium) = crate::chromium::get() else { return };
        for helper in self.helpers.values() {
            let (silent, stuck) = (helper.pulse.is_silent(), helper.pulse.is_stuck());
            helper.views.lock().unwrap().iter().for_each(|view| chromium.stuck(*view, silent, stuck));
        }
    }

    pub fn wait_for(&self, view: ViewId) {
        self.pulse(view).iter().for_each(|p| p.wait());
    }

    pub fn restart(&mut self, view: ViewId) {
        if let Some(key) = self.views.get(&view).copied() {
            self.end(key);
        }
    }

    /// Ends a helper that does not answer: at once, and with all it had.
    fn end(&mut self, key: (EngineKind, bool)) {
        let Some(mut helper) = self.helpers.remove(&key) else { return };
        // From here on its end is no news for them.
        for view in std::mem::take(&mut *helper.views.lock().unwrap()) {
            self.views.remove(&view);
            #[cfg(not(target_os = "linux"))]
            PIPES.lock().unwrap().remove(&view);
            crate::chromium::get().iter().for_each(|c| c.forget(view));
            let _ = self.events.unbounded_send((view, Event::Restarted));
        }
        let ended = std::thread::spawn(move || helper.wait(Instant::now()));
        if key == GECKO_ITSELF {
            self.resting = Some(ended);
        }
    }

    pub fn manage(&mut self, id: String, what: Manage) {
        match self.helper((EngineKind::Gecko, false)) {
            Ok(helper) => helper.send(&ToHelper::Manage { id, what }),
            Err(e) => eprintln!("Gecko's extensions: {e}"),
        }
    }

    pub fn send(&mut self, view: ViewId, command: Command) {
        let key = if matches!(command, Command::Close) { self.views.remove(&view) } else { self.views.get(&view).copied() };
        let Some(helper) = key.and_then(|key| self.helpers.get(&key)) else { return };
        if let Command::Visible(_) | Command::Close = command {
            helper.pulse.shows(view, matches!(command, Command::Visible(Some(_))));
        }
        // Size, input and what is on screen are the compositor's business.
        if let Some(chromium) = crate::chromium::get() {
            chromium.compose(view, &command);
        }
        let v = view.0;
        let gecko = key.is_some_and(|(engine, _)| engine == EngineKind::Gecko);
        if gecko && let Command::Visible(Some(window)) = command {
            helper.send(&ToHelper::Window(v, window.to_string().parse().unwrap_or(0)));
        }
        helper.send(&match command {
            Command::ReloadFresh if gecko => ToHelper::ReloadFresh(v),
            Command::ReloadFresh => ToHelper::Reload(v),
            Command::Stop if gecko => ToHelper::Stop(v),
            Command::Sleep if gecko => ToHelper::Sleep(v),
            Command::Mute(on) if gecko => ToHelper::Mute(v, on),
            Command::ExitFullscreen if gecko => ToHelper::ExitFullscreen(v),
            Command::Find { query, forward } if gecko => ToHelper::Find { view: v, query, forward },
            Command::StopFind if gecko => ToHelper::StopFind(v),
            Command::Hide(what) if gecko => {
                let (step, at) = what.step();
                ToHelper::Hide { view: v, step: step.into(), at }
            }
            Command::Extension(id) if gecko => ToHelper::Extension(v, id),
            Command::DismissPopups if gecko => ToHelper::Dismiss(v),
            Command::Answer(id, answer) if gecko => ToHelper::Allow {
                view: v,
                id,
                yes: match answer {
                    Answer::Allow => Some(true),
                    Answer::Block => Some(false),
                    Answer::NotNow => None,
                },
            },
            Command::ForgetPermission(p) if gecko => {
                let Some(what) = [Wish::Camera, Wish::Microphone, Wish::Notifications, Wish::Protected].into_iter().find(|w| permission(*w) == p) else { return };
                ToHelper::AskAgain { view: v, what }
            }
            Command::FillLogin(name) if gecko => {
                let Some(origin) = helper.logins.lock().unwrap().get(&v).cloned() else { return };
                let password = match &name {
                    Some(name) => {
                        let Some(site) = passwords::origin(&origin) else { return };
                        let Some(login) = passwords::for_origin(&site).into_iter().find(|l| l.username == *name) else { return };
                        passwords::used(&site, name);
                        login.password
                    }
                    None => passwords::generate(),
                };
                ToHelper::Login { view: v, origin, username: name, password }
            }
            Command::Navigate(url) => ToHelper::Navigate(v, url),
            Command::Restore(kept) if gecko => ToHelper::Restore { view: v, kept },
            Command::Back => ToHelper::Back(v),
            Command::Forward => ToHelper::Forward(v),
            Command::Reload => ToHelper::Reload(v),
            Command::Zoom(zoom) => ToHelper::Zoom(v, zoom),
            Command::Print => ToHelper::Print(v),
            Command::Save => ToHelper::Save(v),
            Command::DevTools if gecko => ToHelper::Tools(v),
            Command::AskClose => ToHelper::AskClose(v),
            Command::Visible(on) => ToHelper::Visible(v, on.is_some()),
            Command::Pick(id, item) => ToHelper::Picked { view: v, id, item },
            Command::Reply(id, text) => ToHelper::Answered { view: v, id, text },
            Command::Close => {
                helper.views.lock().unwrap().remove(&view);
                helper.logins.lock().unwrap().remove(&v);
                #[cfg(not(target_os = "linux"))]
                PIPES.lock().unwrap().remove(&view);
                if let Some(chromium) = crate::chromium::get() {
                    chromium.forget(view);
                }
                // The user has given up on it.
                if helper.pulse.is_stuck() && helper.views.lock().unwrap().is_empty() {
                    return self.end(key.unwrap());
                }
                ToHelper::Close(v)
            }
            _ => return,
        });
    }

    /// Asks the helpers which pages may have unsaved changes, if there is one that can say. The rest is for another thread:
    /// it waits for the answers, but not long.
    pub fn who_asks(&self) -> Option<impl FnOnce() -> Vec<ViewId> + Send + 'static> {
        let ask = |helper: &Helper| {
            let (to, from) = std::sync::mpsc::channel();
            *helper.objections.lock().unwrap() = Some(to);
            helper.send(&ToHelper::WhoAsks);
            from
        };
        let answers: Vec<_> = self.helpers.iter().filter(|((engine, _), h)| *engine == EngineKind::Gecko && !h.pulse.is_stuck()).map(|(_, h)| ask(h)).collect();
        let until = std::time::Instant::now() + std::time::Duration::from_millis(700);
        (!answers.is_empty()).then_some(move || {
            let left = || until.saturating_duration_since(std::time::Instant::now());
            answers.into_iter().flat_map(|a| a.recv_timeout(left()).unwrap_or_default()).collect()
        })
    }

    /// Ends the helpers; returns when they are gone: they save cookies and the like as they go, and
    /// their data may be deleted next.
    /// What is returned waits until they have ended.
    pub fn quit(&mut self) -> impl FnOnce() + Send + 'static {
        let mut helpers: Vec<Helper> = self.helpers.drain().map(|(_, h)| h).collect();
        let resting = self.resting.take();
        self.cookies = None;
        helpers.iter().for_each(|h| h.send(&ToHelper::Quit));
        let patience = Instant::now() + Duration::from_secs(3);
        move || {
            helpers.iter_mut().for_each(|h| h.wait(if h.pulse.is_stuck() { Instant::now() } else { patience }));
            resting.map(|r| r.join());
        }
    }
}
