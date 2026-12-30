//! Chromium as the browser has it on Linux: a program of its own (`engines/chromium`, with the code in `mod.rs` and `far.rs`),
//! which starts with the first page that needs it, and ends some time after the last one ([`Chromium::rest`]). So a browser
//! without a Chromium tab carries nothing of it, and one that crashes takes only its own tabs along.
//!
//! What shows every engine's pages, our compositor, is here in any case. It passes the engines' finished GPU buffers on to the
//! desktop (`desktop.rs`): no capture, no copy, no UI redraw.

mod compose;
pub mod compositor;
mod desktop;
pub mod label;
pub mod widevine;
mod wire;

use crate::downloads::{self, Download, State};
use crate::engine::{Command, Event, Privacy, ViewId};
use crate::http::{Answer, Part, Request};
use crate::profile::{self, data_dir};
use crate::pulse::Pulse;
use crate::{blocker, passwords, pick};
use compositor::ToCompositor;
use iced::futures::channel::mpsc::UnboundedSender;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use wire::{Blocker, FromChromium, Start, ToChromium};

const PROGRAM: &str = "browser-chromium";
const CLOSING: &str = "the browser is closing";
const DIED: &str = "Chromium has stopped working";

static CHROMIUM: OnceLock<Chromium> = OnceLock::new();
static FAILURE: OnceLock<String> = OnceLock::new();

pub fn get() -> Option<&'static Chromium> {
    CHROMIUM.get()
}

/// No engine's pages can be shown, and why.
pub fn failed(why: String) {
    let _ = FAILURE.set(why);
}

/// What a page says then.
pub fn unavailable() -> Event {
    Event::Crashed(format!("Chromium is not available: {}", FAILURE.get().map_or("it did not start", String::as_str)))
}

type Events = Arc<Mutex<Option<UnboundedSender<(ViewId, Event)>>>>;

pub struct Chromium {
    compositor: compositor::Handle,
    /// Where our compositor tells what it sees.
    events: Events,
    lock: Mutex<Option<profile::Lock>>,
    link: Mutex<Link>,
}

/// What the browser knows of Chromium's program, whether that runs or not.
struct Link {
    events: Option<UnboundedSender<(ViewId, Event)>>,
    /// What it is told, while it runs.
    to: Option<Sender<ToChromium>>,
    /// It has said that it is there.
    up: bool,
    /// Of the one that runs.
    pulse: Option<Pulse>,
    /// How many times it has been started.
    count: u64,
    /// Those that may still be there.
    processes: Vec<Process>,
    pages: HashMap<ViewId, Page>,
    /// The downloads under way.
    downloads: HashMap<u64, (ViewId, Download)>,
    /// Requests of the browser's own that it works on.
    waiting: HashMap<u64, Waiting>,
    next: u64,
    /// The other engines' pages, for the answer to [`Chromium::who_asks`].
    asked: Option<Vec<ViewId>>,
    /// What it was told of `compose::LAST_SIZE`.
    size: u64,
    privacy: Privacy,
    blocker: Blocker,
    search: String,
    plain: Vec<String>,
    protected: bool,
    /// The browser ends: it is not started any more.
    ended: bool,
}

#[derive(Default)]
struct Page {
    private: bool,
    /// It has had its first address: from then on Chromium has it.
    made: bool,
    /// What came before that.
    pending: Vec<Command>,
    /// It is on screen.
    shown: bool,
    /// Of the login field that had the keyboard last.
    origin: Option<String>,
}

enum Waiting {
    Answer(Sender<Result<Answer, String>>),
    Parts(Sender<Part>),
}

struct Process {
    child: Arc<Mutex<Option<Child>>>,
    /// Nobody sends anything: it is over once the other end is gone.
    over: Receiver<()>,
}

impl Process {
    fn wait(self, patience: Duration) {
        if self.over.recv_timeout(patience) == Err(RecvTimeoutError::Timeout) {
            eprintln!("Chromium did not end by itself");
            if let Some(child) = self.child.lock().unwrap().as_mut() {
                let _ = child.kill();
            }
            let _ = self.over.recv_timeout(Duration::from_secs(2));
        }
    }
}

// ---------------------------------------------------------------- the browser's start and end

pub enum Started {
    Here,
    /// The browser was running already; it has the address now.
    Elsewhere,
}

/// The data folders of all engines.
fn data_dirs() -> impl Iterator<Item = std::path::PathBuf> {
    use crate::engine::EngineKind;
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
    // Of helpers that did not end properly.
    let _ = std::fs::remove_dir_all(data_dir().with_file_name("uploads"));
    Ok(())
}

/// Starts our compositor. `clear`: nothing of earlier sessions may remain (the last one may have ended without clearing).
/// `at_once`: Chromium, too, which else waits until something needs it. Without a Wayland desktop or a usable GPU, no page can
/// be shown, and tabs say why.
pub fn start(clear: bool, at_once: bool) -> Result<Started, String> {
    let root = data_dir();
    let home = root.parent().unwrap();
    let file = root.with_file_name("lock");
    let patience = Instant::now() + Duration::from_secs(15);
    let lock = loop {
        if let Some(lock) = profile::Lock::take(&file).map_err(|e| format!("no access to its data folder: {e}"))? {
            break lock;
        }
        if !profile::Lock::takes(&file) {
            return Err("an earlier version of the browser is still running: close that first".into());
        }
        match crate::again::tell(home, crate::given().as_deref()) {
            Ok(()) => return Ok(Started::Elsewhere),
            // It may be just starting, or ending.
            Err(_) if Instant::now() < patience => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => {
                eprintln!("the browser is running, but does not answer: {e}");
                return Ok(Started::Elsewhere);
            }
        }
    };
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return Err("not a Wayland session".into());
    }
    let info = desktop::info()?;
    clear_old(clear)?;
    let events = Events::default();
    let compositor = compositor::start(info, events.clone())?;
    let (on, allowed, parts) = blocker::settings();
    let link = Link {
        events: None,
        to: None,
        up: false,
        pulse: None,
        count: 0,
        processes: vec![],
        pages: HashMap::new(),
        downloads: HashMap::new(),
        waiting: HashMap::new(),
        next: 0,
        asked: None,
        size: 0,
        privacy: Privacy::FIRST,
        blocker: Blocker { on, allowed, parts },
        search: String::new(),
        plain: vec![],
        protected: false,
        ended: false,
    };
    let _ = CHROMIUM.set(Chromium { compositor, events, lock: Mutex::new(Some(lock)), link: Mutex::new(link) });
    let c = get().unwrap();
    if at_once {
        c.link().need();
    }
    blocker::on_load(|| {
        let link = c.link();
        link.tell(ViewId(0), Event::Rules);
        link.post(ToChromium::Rules);
    });
    if let Err(e) = crate::again::listen(home, |address| c.link().tell(ViewId(0), Event::OpenedAgain(address))) {
        eprintln!("addresses from other programs will not open here: {e}");
    }
    blocker::start(root.with_file_name("filters"), fetch_public, crate::scriptlets::renew);
    Ok(Started::Here)
}

/// After the UI has closed: ends Chromium, then our compositor, and, if asked, deletes all that pages have left.
pub fn shutdown(clear: bool) {
    let Some(c) = get() else { return };
    let mut lock = c.lock.lock().unwrap().take();
    if let Some(lock) = &mut lock {
        lock.closing();
    }
    let patience;
    let processes = {
        let mut link = c.link();
        link.ended = true;
        link.post(ToChromium::Quit);
        link.to = None;
        link.waiting.clear();
        // It ends itself after about ten seconds, whatever happens; but not if it hangs.
        patience = Duration::from_secs(if link.pulse.take().is_some_and(|p| p.is_stuck()) { 0 } else { 13 });
        std::mem::take(&mut link.processes)
    };
    processes.into_iter().for_each(|p| p.wait(patience));
    c.compositor.quit();
    profile::forget_visits(&data_dir());
    if clear {
        for dir in data_dirs() {
            if let Err(e) = profile::clear(&dir) {
                eprintln!("not all data could be deleted (the next start tries again): {e}");
            }
        }
    }
    // The lock goes with the process.
    std::mem::forget(lock);
}

// ---------------------------------------------------------------- the program

/// Has Chromium start, if it does not run.
pub fn need() {
    if let Some(c) = get() {
        c.link().need();
    }
}

fn spawn() -> std::io::Result<Child> {
    let mut command = std::process::Command::new(std::env::current_exe()?.with_file_name(PROGRAM));
    // Chromium's own switches.
    command.args(std::env::args_os().skip(1).filter(|a| a.as_encoded_bytes().starts_with(b"--")));
    command.env_remove("WAYLAND_SOCKET").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()
}

/// Starts it and writes what it is told, until nobody has anything to tell it any more: then it ends.
fn run(number: u64, mut first: Start, orders: Receiver<ToChromium>, child: Arc<Mutex<Option<Child>>>, over: Sender<()>) {
    let Some(c) = get() else { return };
    first.widevine = widevine::prepare();
    protected::LOADED.store(first.widevine, Relaxed);
    let mut program = match spawn() {
        Ok(program) => program,
        Err(e) => {
            eprintln!("{PROGRAM}: {e}");
            return c.gone(number);
        }
    };
    // Before it can have a window.
    compositor::CHROMIUM.store(program.id(), Relaxed);
    let (mut to, from) = (program.stdin.take().unwrap(), BufReader::new(program.stdout.take().unwrap()));
    *child.lock().unwrap() = Some(program);
    let listens = std::thread::Builder::new().name("from-chromium".into()).spawn(move || {
        for line in from.lines().map_while(Result::ok) {
            match serde_json::from_str(&line) {
                Ok(message) => c.receive(message),
                Err(e) => eprintln!("Chromium: not understood ({e})"),
            }
        }
        if let Some(mut program) = child.lock().unwrap().take() {
            // Its end of the line goes with it, so there is little to wait for.
            let _ = program.wait();
        }
        c.gone(number);
        drop(over);
    });
    if let Err(e) = listens {
        eprintln!("{PROGRAM}: {e}");
        return c.gone(number);
    }
    for message in std::iter::once(ToChromium::Start(first)).chain(orders) {
        let line = match serde_json::to_string(&message) {
            Ok(line) => line + "\n",
            Err(e) => {
                eprintln!("Chromium cannot be told something: {e}");
                continue;
            }
        };
        if to.write_all(line.as_bytes()).is_err() {
            return;
        }
    }
}

impl Link {
    fn need(&mut self) {
        if self.to.is_some() || self.ended {
            return;
        }
        let Some(c) = get() else { return };
        self.processes.retain(|p| matches!(p.over.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
        (self.count, self.up, self.size) = (self.count + 1, false, 0);
        let first = Start {
            socket: c.compositor.socket.clone(),
            number: self.count << 32,
            widevine: false,
            blocker: self.blocker.clone(),
            privacy: self.privacy.clone(),
            search: self.search.clone(),
            plain: self.plain.clone(),
            opened: blocker::opened_anyway(),
            protected: self.protected,
            window: Some(pick::window()).filter(|w| !w.is_empty()),
        };
        let ((to, orders), (sender, over), child) = (channel(), channel(), Arc::new(Mutex::new(None)));
        self.to = Some(to);
        self.processes.push(Process { child: child.clone(), over });
        self.watch(c);
        let number = self.count;
        std::thread::Builder::new().name("to-chromium".into()).spawn(move || run(number, first, orders, child, sender)).expect("Chromium's thread");
    }

    /// It may run before there is anybody to tell.
    fn watch(&mut self, c: &'static Chromium) {
        let Some(events) = self.events.clone().filter(|_| self.to.is_some()) else { return };
        let pulse = Pulse::start(events, || c.link().post(ToChromium::Ping));
        self.pages.iter().filter(|(_, p)| p.shown).for_each(|(view, _)| pulse.shows(*view, true));
        self.pulse = Some(pulse);
    }

    /// Tells it something, if it runs: it is not started for this.
    fn post(&self, message: ToChromium) {
        if let Some(to) = &self.to {
            let _ = to.send(message);
        }
    }

    fn tell(&self, view: ViewId, event: Event) {
        if let Some(events) = &self.events {
            let _ = events.unbounded_send((view, event));
        }
    }

    fn is_idle(&self) -> bool {
        self.to.is_some() && self.up && self.waiting.is_empty() && self.downloads.is_empty() && !self.pages.values().any(|p| p.made)
    }

    /// A new number for something that Chromium is to answer; the program runs.
    fn wait_for(&mut self, what: Waiting) -> u64 {
        self.need();
        self.next += 1;
        self.waiting.insert(self.next, what);
        self.next
    }
}

impl Chromium {
    fn link(&self) -> MutexGuard<'_, Link> {
        self.link.lock().unwrap()
    }

    fn receive(&self, message: FromChromium) {
        let comp = |m| self.compositor.send(m);
        match message {
            FromChromium::Up(resists) => {
                privacy::CAN_RESIST.store(resists, Relaxed);
                self.link().up = true;
            }
            FromChromium::Pong => {
                if let Some(pulse) = &self.link().pulse {
                    pulse.beat().answered();
                }
            }
            FromChromium::Event(view, event) => {
                let mut link = self.link();
                match &event {
                    Event::Download(d) if d.state == State::Running => drop(link.downloads.insert(d.id, (view, d.clone()))),
                    Event::Download(d) => drop(link.downloads.remove(&d.id)),
                    Event::WouldAsk(_) => link.asked = None,
                    _ => {}
                }
                link.tell(view, event);
            }
            FromChromium::LoginField { view, origin, at, typed, fresh } => {
                let names = passwords::names(&origin, &typed);
                let mut link = self.link();
                if let Some(page) = link.pages.get_mut(&view) {
                    page.origin = Some(origin.clone());
                }
                link.tell(view, Event::LoginField { origin, at, names, fresh });
            }
            FromChromium::LoginSent { view, origin, username, password } => {
                if let Some(update) = passwords::news(&origin, &username, &password) {
                    self.link().tell(view, Event::LoginSent { origin, username, password, update });
                }
            }
            FromChromium::Link(view, address) => label::hover(view, address),
            FromChromium::Tools(view) => {
                comp(ToCompositor::DevTools(view));
                self.link().post(ToChromium::Ready);
            }
            FromChromium::Dismiss(view) => comp(ToCompositor::Dismiss(view)),
            FromChromium::Forget(view) => comp(ToCompositor::Forget(view)),
            FromChromium::Refocus(view) => comp(ToCompositor::Refocus(view)),
            FromChromium::Answered { number, answer } => {
                if let Some(Waiting::Answer(to)) = self.link().waiting.remove(&number) {
                    let _ = to.send(answer);
                }
            }
            FromChromium::Part { number, part } => {
                let mut link = self.link();
                let Some(Waiting::Parts(to)) = link.waiting.get(&number) else { return };
                let end = matches!(part, Part::End(_));
                let wanted = to.send(part).is_ok();
                if end || !wanted {
                    link.waiting.remove(&number);
                }
                if !end && !wanted {
                    link.post(ToChromium::Enough(number));
                }
            }
            FromChromium::Rested => {
                let mut link = self.link();
                // Unless there is something again by now.
                if link.is_idle() {
                    link.post(ToChromium::Quit);
                    (link.to, link.pulse) = (None, None);
                }
            }
        }
    }

    /// The one with this number has ended, or never began.
    fn gone(&self, number: u64) {
        let mut link = self.link();
        // One that was to end, and there is another by now.
        if link.count != number {
            return;
        }
        let why = if link.up { DIED } else { "Chromium did not start" };
        self.lost(&mut link, Event::Crashed(why.into()));
    }

    /// All that goes with it, however it has ended; its pages are told of it with `news`.
    fn lost(&self, link: &mut Link, news: Event) {
        (link.to, link.pulse) = (None, None);
        self.compositor.send(ToCompositor::ChromiumGone);
        let views: Vec<ViewId> = link.pages.extract_if(|_, p| p.made).map(|(view, _)| view).collect();
        for view in views {
            self.compositor.send(ToCompositor::Forget(view));
            link.tell(view, news.clone());
        }
        for (view, mut download) in std::mem::take(&mut link.downloads).into_values() {
            let _ = std::fs::remove_file(downloads::part(&download.path));
            download.state = State::Failed(DIED.into());
            link.tell(view, Event::Download(download));
        }
        link.waiting.clear();
        if let Some(others) = link.asked.take() {
            link.tell(ViewId(0), Event::WouldAsk(others));
        }
    }

    /// Whether it has stopped answering.
    pub fn is_stuck(&self) -> bool {
        self.link().pulse.as_ref().is_some_and(Pulse::is_stuck)
    }

    /// The user would rather wait for it.
    pub fn wait_for(&self) {
        self.link().pulse.iter().for_each(|p| p.wait());
    }

    /// Ends one that does not answer: at once, and with all it had. The next page starts another.
    pub fn restart(&self) {
        self.end(&mut self.link());
    }

    fn end(&self, link: &mut Link) {
        if let Some(process) = link.processes.pop() {
            std::thread::spawn(move || process.wait(Duration::ZERO));
        }
        self.lost(link, Event::Restarted);
    }

    /// Whether it runs without anything to do.
    pub fn is_idle(&self) -> bool {
        self.link().is_idle()
    }

    /// Then it ends, unless something is going on there that only it knows about.
    pub fn rest(&self) {
        let link = self.link();
        if link.is_idle() {
            link.post(ToChromium::Rest);
        }
    }

    // ------------------------------------------------------------ for the UI (more in `compose.rs`)

    /// Closing has been decided: a browser started from here on waits for this one to end, instead of
    /// handing it addresses that nobody would see.
    pub fn closing(&self) {
        if let Some(lock) = self.lock.lock().unwrap().as_mut() {
            lock.closing();
        }
    }

    pub fn set_events(&'static self, events: UnboundedSender<(ViewId, Event)>) {
        *self.events.lock().unwrap() = Some(events.clone());
        let mut link = self.link();
        link.events = Some(events);
        link.watch(self);
    }

    pub fn configure(&self, privacy: Privacy) {
        let mut link = self.link();
        let (on, allowed, parts) = blocker::settings();
        let blocker = Blocker { on, allowed, parts };
        if link.privacy != privacy {
            link.privacy = privacy.clone();
            link.post(ToChromium::Privacy(privacy));
        }
        if link.blocker != blocker {
            link.blocker = blocker.clone();
            link.post(ToChromium::Blocker(blocker));
        }
    }

    pub fn cancel_download(&self, id: u64) {
        self.link().post(ToChromium::CancelDownload(id));
    }

    /// Which pages may object to being closed, with those of the `others`: the answer is [`Event::WouldAsk`].
    pub fn who_asks(&self, others: Vec<ViewId>) {
        let mut link = self.link();
        if link.up && link.to.is_some() && !link.pulse.as_ref().is_some_and(Pulse::is_stuck) && link.pages.values().any(|p| p.made) {
            link.asked = Some(others.clone());
            link.post(ToChromium::WhoAsks(others));
        } else {
            link.tell(ViewId(0), Event::WouldAsk(others));
        }
    }

    pub fn send(&self, view: ViewId, command: Command) {
        let comp = |m| self.compositor.send(m);
        let mut link = self.link();
        let made = link.pages.get(&view).is_some_and(|p| p.made);
        if made && matches!(command, Command::Visible(Some(_))) {
            link.post(ToChromium::Shown(view));
        }
        if let Command::Visible(_) | Command::Close = command {
            let on = matches!(command, Command::Visible(Some(_)));
            link.pages.get_mut(&view).iter_mut().for_each(|p| p.shown = on);
            link.pulse.iter().for_each(|p| p.shows(view, on));
        }
        if self.compose(view, &command) {
            return;
        }
        match command {
            Command::Open { private } => {
                link.pages.insert(view, Page { private, ..Default::default() });
            }
            Command::Close => {
                link.pages.remove(&view);
                comp(ToCompositor::Dismiss(view));
                // One with a download lives on for that, unseen.
                if !link.downloads.values().any(|(v, _)| *v == view) {
                    comp(ToCompositor::Forget(view));
                }
                if made {
                    link.post(ToChromium::Do(view, Command::Close));
                }
                // The user has given up on it.
                if link.pulse.as_ref().is_some_and(Pulse::is_stuck) && !link.pages.values().any(|p| p.made) {
                    self.end(&mut link);
                }
            }
            // There is nothing yet that could object.
            Command::AskClose if !made => link.tell(view, Event::Closed),
            Command::Navigate(url) if !made => {
                let Some(page) = link.pages.get_mut(&view) else { return };
                page.made = true;
                let (private, pending) = (page.private, std::mem::take(&mut page.pending));
                link.need();
                comp(ToCompositor::Expect(view));
                let size = compose::LAST_SIZE.load(Relaxed);
                if std::mem::replace(&mut link.size, size) != size {
                    link.post(ToChromium::Size(size));
                }
                let first = [Command::Open { private }].into_iter().chain(pending).chain([Command::Navigate(url)]);
                first.for_each(|command| link.post(ToChromium::Do(view, command)));
            }
            command if !made => {
                if let Some(page) = link.pages.get_mut(&view) {
                    page.pending.push(command);
                }
            }
            Command::FillLogin(name) => {
                let Some(origin) = link.pages.get(&view).and_then(|p| p.origin.clone()) else { return };
                let password = match &name {
                    Some(name) => {
                        let Some(login) = passwords::for_origin(&origin).into_iter().find(|l| l.username == *name) else { return };
                        passwords::used(&origin, name);
                        login.password
                    }
                    None => passwords::generate(),
                };
                link.post(ToChromium::Fill { view, origin, username: name, password });
            }
            // The button again while the page shows an extension's popup closes it, as in Chrome: Esc does.
            Command::Extension(_) if compositor::EXTENSION_POPUPS.lock().unwrap().contains(&view) => {
                comp(ToCompositor::Key(view, 1, true));
                comp(ToCompositor::Key(view, 1, false));
            }
            command => {
                if let Command::Extension(_) = command {
                    comp(ToCompositor::Corner(view));
                }
                link.post(ToChromium::Do(view, command));
            }
        }
    }

    /// A request over Chromium's network stack; waits for the answer.
    fn request(&self, wanted: Request, on: bool) -> Result<Answer, String> {
        // It may have to start first.
        let patience = wanted.patience + Duration::from_secs(20);
        let (done, answer) = channel();
        let number = {
            let mut link = self.link();
            if link.ended {
                return Err(CLOSING.into());
            }
            let number = link.wait_for(Waiting::Answer(done));
            link.post(ToChromium::Ask { number, wanted, on });
            number
        };
        answer.recv_timeout(patience).unwrap_or_else(|e| {
            let mut link = self.link();
            link.waiting.remove(&number);
            Err(match e {
                RecvTimeoutError::Timeout => "it does not answer".into(),
                _ if link.ended => CLOSING.into(),
                _ => DIED.into(),
            })
        })
    }
}

/// The window in use, for dialogs that belong to it.
fn window_in_use(handle: Option<String>) {
    pick::set_window(handle.clone());
    if let Some(c) = get() {
        c.link().post(ToChromium::Window(handle));
    }
}

// ---------------------------------------------------------------- requests of the browser's own

/// Downloads something public (no cookies), off the UI thread.
pub fn fetch_public(url: &str) -> Option<Vec<u8>> {
    fetch(url, vec![])
}

/// The same, saying who asks (some services want that).
pub fn fetch_public_as(url: &str, agent: &str) -> Option<Vec<u8>> {
    fetch(url, vec![("User-Agent".into(), agent.to_owned())])
}

fn fetch(url: &str, headers: Vec<(String, String)>) -> Option<Vec<u8>> {
    let c = get()?;
    let wanted = Request { method: "GET".into(), url: url.to_owned(), headers, body: vec![], patience: Duration::from_secs(120) };
    let answer = crate::net::ask(&wanted, 10).unwrap_or_else(|| c.request(wanted, true));
    answer.ok().filter(|a| a.status == 200).map(|a| a.body)
}

/// Requests that say more than "get this": for the sync server. Without cookies, and never on to another address.
pub mod ask {
    use super::*;

    /// Asks, and waits for the answer: not on the UI thread.
    pub fn ask(wanted: Request) -> Result<Answer, String> {
        let c = get().ok_or("Chromium is not available")?;
        if c.link().ended {
            return Err(CLOSING.into());
        }
        crate::net::ask(&wanted, 0).unwrap_or_else(|| c.request(wanted, false))
    }
}

/// Downloads too big for memory, without cookies: in parts, as they come.
pub mod fetch {
    use super::*;
    pub use crate::http::Part;

    /// Whoever wants no more of it lets go of the receiver, and the download stops.
    pub fn parts(url: &str) -> Receiver<Part> {
        if let Some(parts) = crate::net::parts(url) {
            return parts;
        }
        let (give, take) = channel();
        if let Some(c) = get() {
            let mut link = c.link();
            let number = link.wait_for(Waiting::Parts(give));
            link.post(ToChromium::Get { number, url: url.to_owned() });
        }
        take
    }
}

// ---------------------------------------------------------------- settings

pub mod privacy {
    use super::*;
    pub use crate::engine::Privacy;

    pub(super) static CAN_RESIST: AtomicBool = AtomicBool::new(false);

    /// Whether this CEF has the protection from fingerprinting. Known once Chromium has run.
    pub fn can_resist_fingerprinting() -> bool {
        CAN_RESIST.load(Relaxed)
    }

    /// The user's search engine, for the page's menu.
    pub fn set_search_name(name: String) {
        let Some(c) = get() else { return };
        let mut link = c.link();
        if link.search != name {
            link.search.clone_from(&name);
            link.post(ToChromium::Search(name));
        }
    }

    /// From now on this site may come without encryption, until the browser closes.
    pub fn allow_plain(url: &str) {
        let Some(c) = get() else { return };
        let mut link = c.link();
        link.plain.push(url.to_owned());
        link.post(ToChromium::Plain(url.to_owned()));
    }

    /// From now on this site opens without a warning, until the browser closes.
    pub fn open_anyway(url: &str) {
        blocker::open_anyway(url);
        if let Some(c) = get() {
            c.link().post(ToChromium::Opened(url.to_owned()));
        }
    }
}

pub mod protected {
    use super::*;
    pub use super::widevine as module;

    /// The Chromium that runs has had Widevine since it started.
    pub(super) static LOADED: AtomicBool = AtomicBool::new(false);

    /// Whether a page of a site that may can play now.
    pub fn loaded() -> bool {
        LOADED.load(Relaxed)
    }

    /// The user's switch. Off: what Chromium has of Widevine goes.
    pub fn allow(on: bool) {
        let Some(c) = get() else { return };
        let mut link = c.link();
        if std::mem::replace(&mut link.protected, on) == on {
            return;
        }
        link.post(ToChromium::Protected(on));
        if !on {
            LOADED.store(false, Relaxed);
            module::remove();
        }
    }
}
