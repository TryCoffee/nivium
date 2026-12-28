//! Keeping the user's computers alike, over a server of their own that can read none of it (`server/`). Off until the
//! user names one in Settings > Sync.
//!
//! One thread waits for news from the server, another one brings both sides together (`round.rs`) when there are any,
//! or when something has changed here. `docs/SYNC.md` has what goes over, and what does not.

pub mod code;
pub mod history;
pub mod merge;
pub mod page;
pub mod round;
pub mod server;

use crate::settings::Settings;
use code::Secret;
use iced::futures::channel::mpsc;
use merge::Marks;
use crate::places::Visit;
use history::Kept;
use round::{BOOKMARKS, COMPUTER, Computer, Known, Local, OpenTab, SETTINGS, What};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use server::{List, Server, Trouble};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Not while the first page loads.
const FIRST: Duration = Duration::from_secs(3);
/// Changes come several at a time; tabs all the time.
const SOON: Duration = Duration::from_secs(2);
const TABS: Duration = Duration::from_secs(15);
const HISTORY: Duration = Duration::from_secs(60);
/// After something went wrong.
const AGAIN: Duration = Duration::from_secs(120);

/// What `sync.json` in the data folder has.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Joined {
    pub server: String,
    secret: Secret,
    /// This computer's name on the server.
    device: String,
    /// And for the user.
    pub name: String,
    pub bookmarks: bool,
    pub settings: bool,
    pub tabs: bool,
    /// Came later: who synced before switches it on themselves.
    #[serde(default)]
    pub history: bool,
}

struct State {
    on: Option<Joined>,
    /// Counts the times it was switched on or off: the threads of an earlier time end.
    run: u64,
    trouble: Option<Trouble>,
    /// Both sides were the same once since the start.
    done: bool,
    others: Vec<(String, Computer)>,
    /// The browser's, as they are now.
    now: Option<Settings>,
    windows: Vec<Vec<OpenTab>>,
    /// News from the server.
    list: Option<List>,
    /// When to bring both sides together next.
    due: Option<Instant>,
    /// When to tell what was visited here.
    history: Option<Instant>,
    /// The user does not want to wait for the next try.
    hurry: bool,
}

static STATE: Mutex<State> =
    Mutex::new(State { on: None, run: 0, trouble: None, done: false, others: vec![], now: None, windows: vec![], list: None, due: None, history: None, hurry: false });
/// Something in it has changed.
static NEWS: Condvar = Condvar::new();
static ON: AtomicBool = AtomicBool::new(false);
static UI: Mutex<Option<mpsc::UnboundedSender<Event>>> = Mutex::new(None);

/// For the UI.
#[derive(Debug, Clone)]
pub enum Event {
    /// There is something new to show.
    Changed,
    /// Settings from another computer: what they were made of, what they are now, and that version's name.
    Settings(Arc<(Value, Value, String)>),
}

/// What Settings > Sync shows.
#[derive(Debug, Clone, Default)]
pub struct View {
    pub on: Option<Joined>,
    pub trouble: Option<Trouble>,
    pub done: bool,
    pub others: Vec<(String, Computer)>,
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap()
}

fn say(event: Event) -> bool {
    UI.lock().unwrap().as_ref().is_some_and(|ui| ui.unbounded_send(event).is_ok())
}

pub fn watch() -> impl iced::futures::Stream<Item = Event> {
    let (tx, rx) = mpsc::unbounded();
    *UI.lock().unwrap() = Some(tx);
    rx
}

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn view() -> View {
    let s = state();
    View { on: s.on.clone(), trouble: s.trouble.clone(), done: s.done, others: s.others.clone() }
}

impl State {
    /// Not later than in this time.
    fn due_in(&mut self, time: Duration) {
        let at = Instant::now() + time;
        self.due = Some(self.due.map_or(at, |due| due.min(at)));
        NEWS.notify_all();
    }
}

fn file(name: &str) -> PathBuf {
    crate::chromium::data_dir().with_file_name(name)
}

/// The state last in common with the server, by the part's name.
fn kept(part: &str) -> PathBuf {
    file(&format!("sync-{part}.json"))
}

/// For the user's eyes only, and whole or not at all.
fn write(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&tmp)?.write_all(data)?;
    std::fs::rename(tmp, path)
}

fn save(joined: &Joined) -> std::io::Result<()> {
    write(&file("sync.json"), &serde_json::to_vec_pretty(joined)?)
}

// ---------------------------------------------------------------- what the browser tells

/// At the start, once bookmarks and settings are there.
pub fn start(settings: &Settings) {
    let joined: Option<Joined> = std::fs::read(file("sync.json")).ok().and_then(|d| serde_json::from_slice(&d).inspect_err(|e| eprintln!("sync.json cannot be read: {e}")).ok());
    state().now = Some(settings.clone());
    if let Some(joined) = joined {
        run(joined, FIRST);
    }
}

/// Bookmarks have changed.
pub fn changed() {
    if is_on() {
        state().due_in(SOON);
    }
}

pub fn shares_history() -> bool {
    state().on.as_ref().is_some_and(|j| j.history)
}

/// The history has changed; `soon`: something was forgotten.
pub fn visited(soon: bool) {
    if is_on() {
        let mut s = state();
        if s.on.as_ref().is_some_and(|j| j.history) {
            let at = Instant::now() + if soon { SOON } else { HISTORY };
            s.history = Some(s.history.map_or(at, |due| due.min(at)));
            NEWS.notify_all();
        }
    }
}

/// The settings are these now.
pub fn settings(now: &Settings) {
    let mut s = state();
    let same = s.now.as_ref().is_some_and(|before| before.shared(None) == now.shared(None) && before.clear_on_exit == now.clear_on_exit);
    s.now = Some(now.clone());
    if s.on.is_some() && !same {
        s.due_in(SOON);
    }
    NEWS.notify_all();
}

/// The tabs open in each window are these now, without private ones.
pub fn tabs(windows: Vec<Vec<OpenTab>>) {
    let mut s = state();
    if s.windows != windows {
        s.windows = windows;
        if s.on.is_some() {
            s.due_in(TABS);
        }
    }
}

// ---------------------------------------------------------------- what the user does

fn server(joined: &Joined) -> Server {
    Server { address: joined.server.clone(), secret: joined.secret.clone(), wire: Arc::new(crate::chromium::ask::ask) }
}

fn joined(server: String, secret: Secret) -> Joined {
    Joined { server, secret, device: code::random_name(8), name: computer_name(), bookmarks: true, settings: true, tabs: true, history: true }
}

/// "laptop", as the system calls it.
fn computer_name() -> String {
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    #[cfg(unix)]
    let name = {
        let mut name = [0u8; 256];
        // SAFETY: a buffer of this length, of which the last byte stays 0.
        unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len() - 1) };
        String::from_utf8_lossy(&name[..name.iter().position(|b| *b == 0).unwrap_or(0)]).into_owned()
    };
    let short = name.split('.').next().unwrap_or_default();
    if short.is_empty() { "Computer".into() } else { short.into() }
}

/// The first computer: makes a place on the server. Asks it, so not on the UI thread.
pub fn set_up(address: &str, password: &str) -> Result<(), String> {
    let joined = joined(code::address(address)?, Secret::new());
    server(&joined).create(password).map_err(|t| t.to_string())?;
    save(&joined).map_err(|e| format!("It could not be saved here: {e}."))?;
    run(joined, Duration::ZERO);
    Ok(())
}

/// Another one, with the code the first one shows.
pub fn join(code: &str) -> Result<(), String> {
    let (address, secret) = code::read_code(code)?;
    let joined = joined(address, secret);
    server(&joined).list(None).map_err(|t| t.to_string())?;
    save(&joined).map_err(|e| format!("It could not be saved here: {e}."))?;
    run(joined, Duration::ZERO);
    Ok(())
}

/// The code for another computer.
pub fn code() -> Option<String> {
    state().on.as_ref().map(|j| code::code(&j.server, &j.secret))
}

/// The name, or what is synced.
pub fn change(how: impl FnOnce(&mut Joined)) {
    let mut s = state();
    if let Some(joined) = &mut s.on {
        how(joined);
        if let Err(e) = save(joined) {
            eprintln!("sync.json not saved: {e}");
        }
        s.history = Some(Instant::now());
        s.due_in(SOON);
    }
}

pub fn hurry() {
    let mut s = state();
    s.hurry = true;
    s.history = Some(Instant::now());
    s.due_in(Duration::ZERO);
}

/// No more on this computer. What is here stays here, and what is on the server there.
pub fn leave() {
    if let Some(joined) = stop() {
        std::thread::spawn(move || forget(&server(&joined), &joined.device));
    }
}

/// Everything on the server goes; the computers keep what they have.
pub fn delete_all() -> Result<(), String> {
    let Some(joined) = state().on.clone() else { return Ok(()) };
    server(&joined).delete_all().map_err(|t| t.to_string())?;
    stop();
    Ok(())
}

/// Takes a computer off the list: one that is no more. (One that still syncs comes back.)
pub fn remove(device: String) {
    let mut s = state();
    s.others.retain(|(d, _)| *d != device);
    if let Some(joined) = s.on.clone() {
        std::thread::spawn(move || forget(&server(&joined), &device));
    }
}

fn forget(server: &Server, device: &str) {
    let part = format!("{COMPUTER}{device}");
    if let Ok(list) = server.list(None)
        && let Some(version) = list.parts.get(&part)
    {
        let _ = server.delete(&part, *version);
    }
}

fn stop() -> Option<Joined> {
    let mut s = state();
    ON.store(false, Ordering::Relaxed);
    s.run += 1;
    (s.trouble, s.done, s.others, s.list, s.due, s.history) = (None, false, vec![], None, None, None);
    for path in [file("sync.json"), kept(BOOKMARKS), kept(SETTINGS)] {
        let _ = std::fs::remove_file(path);
    }
    crate::places::unshare();
    NEWS.notify_all();
    s.on.take()
}

// ---------------------------------------------------------------- the work

fn run(joined: Joined, after: Duration) {
    let (server, device) = (server(&joined), joined.device.clone());
    let mut s = state();
    s.run += 1;
    s.on = Some(joined);
    // What this browser had seen before it was last closed.
    s.history = Some(Instant::now());
    ON.store(true, Ordering::Relaxed);
    let run = s.run;
    drop(s);
    let listens = server.clone();
    std::thread::spawn(move || {
        std::thread::sleep(after);
        listen(run, &listens);
    });
    std::thread::spawn(move || work(run, &server, &device));
}

/// Waits for news from the server, all the time.
fn listen(run: u64, server: &Server) {
    const PAUSE: Duration = Duration::from_secs(5);
    let (mut after, mut pause) = (None, PAUSE);
    loop {
        let asked = Instant::now();
        let answer = server.list(after);
        let mut s = state();
        if s.run != run {
            return;
        }
        match answer {
            Ok(list) => {
                pause = PAUSE;
                // The same again: the server only wanted to end the wait. But if it could not be reached before, there
                // may be something to do.
                let new = after != Some(list.count) || matches!(s.trouble, Some(Trouble::Offline(_)));
                after = Some(list.count);
                if new {
                    s.list = Some(list);
                    NEWS.notify_all();
                }
                drop(s);
                // Whatever a server answers, it is not asked without end.
                std::thread::sleep(Duration::from_secs(1).saturating_sub(asked.elapsed()));
            }
            Err(trouble) => {
                let gone = trouble == Trouble::Gone;
                let new = s.trouble.as_ref() != Some(&trouble);
                s.trouble = Some(trouble);
                s.hurry = false;
                if new {
                    say(Event::Changed);
                }
                if gone {
                    return;
                }
                after = None;
                drop(NEWS.wait_timeout_while(s, pause, |s| s.run == run && !s.hurry));
                pause = (pause * 2).min(AGAIN);
            }
        }
    }
}

/// Brings both sides together whenever there is a reason to.
fn work(run: u64, server: &Server, device: &str) {
    let mut known = Known::default();
    let mut heard = false;
    loop {
        let mut s = state();
        let what = loop {
            if s.run != run {
                return;
            }
            let now = Instant::now();
            if let Some(list) = s.list.take() {
                known.parts = list.parts;
                heard = true;
                break s.what();
            }
            let wait = match [s.due, s.history].into_iter().flatten().min() {
                // Nothing is known of the server before it has answered once.
                _ if !heard => Duration::MAX,
                Some(due) if due <= now => break s.what(),
                Some(due) => due - now,
                None => Duration::MAX,
            };
            s = NEWS.wait_timeout(s, wait.min(Duration::from_secs(3600))).unwrap().0;
        };
        s.due = None;
        let Some(what) = what else { return };
        if what.tell {
            s.history = None;
        }
        // While nobody can switch it off or on.
        if what.history { crate::places::share() } else { crate::places::unshare() }
        drop(s);
        let result = known.round(server, &Here { run }, device, what);
        let mut s = state();
        if s.run != run {
            return;
        }
        s.others = known.others.iter().map(|(device, (_, computer))| (device.clone(), computer.clone())).collect();
        match result {
            Ok(()) => {
                (s.trouble, s.done) = (None, true);
                if known.lost {
                    s.history = Some(Instant::now() + SOON);
                }
            }
            Err(trouble) => {
                if trouble != Trouble::Gone {
                    s.due_in(AGAIN);
                    if what.tell {
                        s.history = Some(Instant::now() + AGAIN);
                    }
                }
                s.trouble = Some(trouble);
            }
        }
        drop(s);
        say(Event::Changed);
    }
}

impl State {
    fn what(&self) -> Option<What> {
        let joined = self.on.as_ref()?;
        // Who wants no traces here leaves none elsewhere.
        let history = joined.history && self.now.as_ref().is_some_and(|n| !n.clear_on_exit);
        Some(What { bookmarks: joined.bookmarks, settings: joined.settings, history, tell: self.history.is_some_and(|due| due <= Instant::now()) })
    }
}

/// This browser.
struct Here {
    run: u64,
}

impl Local for Here {
    fn marks(&self) -> (Marks, String) {
        crate::places::marks()
    }

    fn take_marks(&self, was: &Marks, all: &Marks, id: &str) {
        crate::places::take_marks(was, all, id);
    }

    fn settings(&self, base: Option<&Value>) -> (Value, String) {
        let s = state();
        let now = s.now.as_ref().expect("set at the start");
        (now.shared(base), now.synced.clone())
    }

    fn history<T>(&self, act: impl FnOnce(&mut Vec<Visit>, &mut Kept) -> T) -> T {
        crate::places::shared(act)
    }

    /// They are the UI's: it is told, and answers through `settings`.
    fn take_settings(&self, was: &Value, all: &Value, id: &str) {
        if say(Event::Settings(Arc::new((was.clone(), all.clone(), id.to_owned())))) {
            drop(NEWS.wait_timeout_while(state(), Duration::from_secs(10), |s| s.run == self.run && s.now.as_ref().is_some_and(|n| n.synced != id)));
        }
    }

    fn read(&self, part: &str) -> Option<Vec<u8>> {
        std::fs::read(kept(part)).ok()
    }

    fn write(&self, part: &str, data: &[u8]) {
        if let Err(e) = write(&kept(part), data) {
            eprintln!("sync-{part}.json not saved: {e}");
        }
    }

    fn computer(&self) -> Computer {
        let s = state();
        // Who wants no traces here leaves none elsewhere.
        let shown = s.on.as_ref().is_some_and(|j| j.tabs) && s.now.as_ref().is_some_and(|n| !n.clear_on_exit);
        let system = match std::env::consts::OS {
            "macos" => "macOS",
            "windows" => "Windows",
            _ => "Linux",
        };
        Computer {
            name: s.on.as_ref().map(|j| j.name.trim().to_owned()).filter(|n| !n.is_empty()).unwrap_or_else(computer_name),
            system: system.into(),
            seen: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            windows: if shown { s.windows.clone() } else { vec![] },
        }
    }
}

/// Settings from another computer, taken in by the UI: what the user has changed in between stays.
pub fn take(now: &Settings, (was, all, id): &(Value, Value, String)) -> Settings {
    let ours = now.shared(Some(was));
    let all = if ours == *was { Some(all.clone()) } else { merge::values(Some(was), Some(&ours), Some(all), true) };
    let mut new = now.with_shared(&all.unwrap_or_default());
    new.synced = id.clone();
    new
}
