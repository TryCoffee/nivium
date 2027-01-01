//! A minimal, private, fast browser with a choice of engine per site. This crate is its UI.
//! The engines sit behind `engine.rs`: Chromium in this process (`chromium/`), others in helpers (`remote.rs`).

mod address;
#[cfg(target_os = "linux")]
mod again;
mod blocker;
mod bookmarks;
mod certificate;
#[cfg(not(target_os = "linux"))]
mod chromium;
// There Chromium is a program of its own.
#[cfg(target_os = "linux")]
#[path = "chromium/near.rs"]
mod chromium;
mod clock;
#[cfg(target_os = "linux")]
mod confine;
#[cfg(target_os = "linux")]
mod confined;
mod content;
mod direct;
mod downloads;
mod engine;
mod engines;
mod field;
mod glass;
mod http;
mod icons;
mod import;
mod desktop_file;
mod keys;
mod lists;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
mod motion;
#[cfg(target_os = "linux")]
mod net;
mod notify;
mod outside;
mod pages;
mod parts;
mod scene;
mod scriptlets;
mod session;
mod passwords;
mod places;
mod pick;
mod print;
mod profile;
mod pulse;
mod remote;
mod settings;
mod site;
mod sleep;
mod style;
mod sync;
mod updates;
mod updating;
mod view;

use engine::{Command, EngineKind, Event as EngineEvent, ViewId};
use engines::Engines;
use iced::futures::channel::mpsc;
use iced::futures::{SinkExt, StreamExt};
use iced::keyboard::{self, Key, key::Named};
use iced::advanced::widget::operation::{self, focusable, scrollable, text_input};
use iced::{Size, Subscription, Task, Widget, window};
use settings::{Drm, Settings, ThemeChoice, WebsiteTheme};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use style::Look;

/// The name people see.
pub const NAME: &str = "Nivium";
/// The name of its folders and of its key in the keyring. It must stay as it is: settings, passwords and
/// history are found by it.
pub const ID: &str = "browser";

pub const ADDRESS: &str = "address";
pub const NEW_TAB_SEARCH: &str = "new-tab-search";
pub const FIND: &str = "find";
pub const DIALOG: &str = "dialog";
pub const DIALOG_SECRET: &str = "dialog-secret";
pub const SETTINGS: &str = "settings";

/// On Windows the program is a library: CEF's starter (Nivium.exe) loads it, having made ready the sandbox for
/// Chromium's page processes.
#[cfg(all(windows, feature = "library"))]
#[unsafe(no_mangle)]
extern "C" fn RunWinMain(_program: *mut u8, _arguments: *const u16, _show: i32, sandbox: *mut u8, _version: *const u8) -> i32 {
    use ::windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    // SAFETY: a setting of this process. We draw in the screen's own pixels.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    chromium::SANDBOX.store(sandbox, std::sync::atomic::Ordering::Relaxed);
    main().is_err() as i32
}

/// Large blocks of memory go back to the system as soon as they are freed. Left to itself, glibc keeps them for the next one
/// once a few have come and gone (it raises these limits as it goes): 40 MB after the start page's picture was drawn.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn give_back() {
    // SAFETY: before there is another thread.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 1 << 20);
        libc::mallopt(libc::M_TRIM_THRESHOLD, 1 << 20);
    }
}

fn main() -> iced::Result {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    give_back();
    #[cfg(target_os = "linux")]
    if std::env::args_os().nth(1).is_some_and(|a| a == confined::FLAG) {
        eprintln!("ladybird: {}", confined::run(std::env::args_os().skip(2).collect()));
        std::process::exit(3);
    }
    // Only an answer, without a window or the profile.
    match std::env::args_os().nth(1).as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("--version" | "-V") => {
            println!("Nivium {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--help" | "-h") => {
            println!("usage: nivium [ADDRESS or words to search for]\n       nivium --version");
            return Ok(());
        }
        _ => {}
    }
    // CEF runs its helper processes (renderer, GPU, ...) from this same binary.
    #[cfg(not(target_os = "linux"))]
    if let Some(code) = chromium::subprocess() {
        std::process::exit(code);
    }
    let settings = Settings::load();
    // With another engine for new pages, only once something needs it.
    let at_once = settings.default_engine == EngineKind::Chromium || !settings.default_engine.available();
    match chromium::start(settings.clear_on_exit, at_once) {
        Ok(chromium::Started::Here) => {}
        Ok(chromium::Started::Elsewhere) => return Ok(()),
        Err(e) => {
            eprintln!("Chromium is not available: {e}");
            chromium::failed(e);
        }
    }
    let result = run();
    chromium::shutdown(Settings::load().clear_on_exit);
    result
}

/// The address (or words to search for) that the browser was started with.
pub fn given() -> Option<String> {
    std::env::args().skip(1).find(|a| !a.starts_with("--"))
}

fn run() -> iced::Result {
    iced::daemon(App::new, App::update, App::view).title(App::title).theme(App::theme).style(App::style).subscription(App::subscription).run()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TabId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    NewTab,
    Settings(Category),
    Web,
}

/// A part of the settings, chosen in their column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    General,
    Engines,
    Extensions,
    Privacy,
    /// Which filter lists to block by.
    Filters,
    Passwords,
    Bookmarks,
    History,
    Sync,
    Appearance,
}

impl Category {
    pub const ALL: [Category; 10] = [Category::General, Category::Engines, Category::Extensions, Category::Privacy, Category::Filters, Category::Passwords, Category::Bookmarks, Category::History, Category::Sync, Category::Appearance];

    pub fn name(self) -> &'static str {
        match self {
            Category::General => "General",
            Category::Engines => "Engines",
            Category::Extensions => "Extensions",
            Category::Privacy => "Privacy",
            Category::Filters => "Filter lists",
            Category::Passwords => "Passwords",
            Category::Bookmarks => "Bookmarks",
            Category::History => "History",
            Category::Sync => "Sync",
            Category::Appearance => "Appearance",
        }
    }

    pub fn icon(self) -> icons::Icon {
        use icons::Icon;
        match self {
            Category::General => Icon::Sliders,
            Category::Engines => Icon::Layers,
            Category::Extensions => Icon::Puzzle,
            Category::Privacy => Icon::Shield,
            Category::Filters => Icon::Funnel,
            Category::Passwords => Icon::Key,
            Category::Bookmarks => Icon::Star,
            Category::History => Icon::Clock,
            Category::Sync => Icon::Sync,
            Category::Appearance => Icon::Palette,
        }
    }

    pub fn address(self) -> &'static str {
        match self {
            Category::General => "browser://settings/general",
            Category::Engines => "browser://settings/engines",
            Category::Extensions => "browser://settings/extensions",
            Category::Privacy => "browser://settings/privacy",
            Category::Filters => "browser://settings/filters",
            Category::Passwords => "browser://settings/passwords",
            Category::Bookmarks => "browser://settings/bookmarks",
            Category::History => "browser://settings/history",
            Category::Sync => "browser://settings/sync",
            Category::Appearance => "browser://settings/appearance",
        }
    }

    /// The category of a settings address; the pages it once had of its own are in it, too.
    fn at(url: &str) -> Option<Category> {
        let url = url.trim_end_matches('/');
        if url == "browser://settings" {
            return Some(Category::General);
        }
        let old = |c: &Category| matches!(c, Category::Filters | Category::Passwords | Category::Bookmarks | Category::History) && url.strip_prefix("browser://") == c.address().strip_prefix("browser://settings/");
        Category::ALL.into_iter().find(|c| url == c.address() || old(c))
    }
}

/// A dropdown or menu of the page that we draw.
pub struct PageMenu {
    pub id: u64,
    /// Its box on the page (x, y, width, height) in pixels.
    pub at: [i32; 4],
    pub items: Vec<engine::MenuItem>,
    /// The entry the arrow keys are on.
    pub current: Option<usize>,
}

/// alert() and its like.
pub struct PageDialog {
    pub id: u64,
    pub kind: engine::DialogKind,
    pub message: String,
    pub text: String,
    /// The password of a login.
    pub secret: String,
    pub since: Instant,
    /// The browser's own question, about this link for another program.
    pub link: Option<String>,
}

/// The saved logins offered under a login field.
pub struct LoginMenu {
    pub origin: String,
    pub at: [i32; 4],
    pub names: Vec<String>,
    /// It wants a new password: one can be made up.
    pub fresh: bool,
}

/// A login form sent something new: keep it?
pub struct SaveLogin {
    pub origin: String,
    pub username: String,
    pub password: String,
    pub update: bool,
}

/// A line under the address bar.
#[derive(Debug, Clone, PartialEq)]
pub enum Offer {
    /// An open tab with this address.
    Tab(TabId, String, String),
    Place(places::Suggestion),
    /// A search the search engine suggests.
    Search(String),
}

/// A profile of another browser, in the settings.
pub struct Import {
    pub profile: import::Profile,
    pub state: ImportState,
}

pub enum ImportState {
    Ready,
    Running,
    /// What came of it.
    Done(String),
}

struct Leaving {
    tab: Tab,
    index: usize,
    /// The empty tab opened in its place, if it was the last one.
    instead: Option<TabId>,
}

struct Quitting {
    since: Instant,
    /// Pages to ask yet; none while the engine looks for them.
    left: Option<Vec<ViewId>>,
    /// The open tabs, for the next start or Ctrl+Shift+T.
    session: Vec<session::Saved>,
    /// Tabs whose pages closed without a question: they come back if another page's user wants to stay.
    gone: Vec<(usize, Tab)>,
}

/// The user hides parts of a page.
pub struct Hiding {
    pub site: String,
    /// What was hidden there before.
    before: Vec<String>,
    /// How many parts since then, and whether the last one can take the box around it along.
    pub parts: usize,
    pub wider: bool,
}

/// A page that does not open before the user has been asked.
pub struct Held {
    pub url: String,
    /// The page before is gone already.
    left: bool,
    /// It is one to warn of (`blocker::Verdict::Barred`); else it cannot be had over https, and `url` is without.
    pub barred: bool,
}

pub struct Tab {
    opened: Instant,
    /// The address last written into the history.
    recorded: String,
    pub login_menu: Option<LoginMenu>,
    pub save_login: Option<SaveLogin>,
    pub hiding: Option<Hiding>,
    /// Its page has asked for another program.
    outside: bool,
    /// The engine the user picked for this tab.
    pub picked: Option<EngineKind>,
    pub menu: Option<PageMenu>,
    pub dialog: Option<PageDialog>,
    /// Its page was asked to close, and has not answered or its user has not.
    leaving: bool,
    /// Its user agreed to leave it.
    agreed: bool,
    /// What opens in the tab once its page has closed: another engine takes over.
    then: Option<(String, EngineKind)>,
    /// A page that waits for the user's word.
    pub held: Option<Held>,
    /// The address of the page that its engine shows; `url` is ahead of it while another loads.
    there: Option<String>,
    /// The page that opened it, and when, until the user does something in it: an ad may take a few steps to get there.
    by: Option<(ViewId, String, Instant)>,
    /// The addresses of ads that its page wanted to open as pages of their own.
    pub turned_away: Vec<String>,
    /// Why there is no page any more.
    pub crashed: Option<String>,
    /// Its page uses the camera, the microphone or the screen.
    pub recording: bool,
    /// What it needs for protected media is being downloaded.
    pub fetching: bool,
    /// Questions of its page, oldest first.
    pub asks: Vec<engine::Ask>,
    /// The site whose protected media the user wants to play here, and whether it has been let already.
    protected: Option<(String, bool)>,
    /// The address, or in Ladybird the site, where the user did not want what the browser offered for that.
    declined: Option<String>,
    /// The user wants the site in Gecko from now on, if the tab goes there.
    pub always_gecko: bool,
    /// What its site has been given or refused.
    pub permissions: Vec<(engine::Permission, bool)>,
    pub id: TabId,
    pub page: Page,
    pub private: bool,
    /// The engine view, once the tab has shown a web page.
    pub view: Option<ViewId>,
    /// Its page is not loaded: it has given its memory back, or not been loaded since the browser started (then there is
    /// no view either). It loads when the tab is shown.
    pub asleep: bool,
    /// What its engine needs to bring the page back as it was (`EngineEvent::Slept`).
    kept: Option<String>,
    /// When it was last on screen, or refused to sleep.
    idle: Instant,
    /// A new tab: what was typed there, until it is on screen again.
    draft: Option<String>,
    /// Its page has changed its title since: a message that came, an upload that is done. It stays, so as not to miss more.
    news: bool,
    pub engine: EngineKind,
    pub url: String,
    /// The address as the address bar shows it.
    pub shown: String,
    pub title: String,
    pub progress: Option<f32>,
    pub back: bool,
    pub forward: bool,
    /// The size of page the engine shows beneath the window, once it does.
    pub painted: Option<(u32, u32)>,
    /// The page's open dropdowns and menus.
    pub popups: Vec<u64>,
    /// How extensions' buttons look on it, where the page's engine says so (Gecko).
    pub buttons: std::collections::HashMap<String, engine::ExtensionButton>,
    pub cursor: iced::mouse::Interaction,
    pub blocked: u32,
    pub zoom: f32,
    /// Its view is to be told that once the new page is there: Chromium sets it for the site of the page it shows.
    zoom_due: bool,
    /// The site's icon.
    pub icon: Option<places::Picture>,
    /// How its page is encrypted.
    pub connection: Option<Box<certificate::Connection>>,
    pub pinned: bool,
    pub muted: bool,
}

/// Whether Chromium has what Gecko has downloaded of Widevine: at the next start it can use it.
fn widevine_ready() -> bool {
    #[cfg(target_os = "linux")]
    return chromium::protected::module::place().is_some();
    #[cfg(not(target_os = "linux"))]
    false
}

/// So long an ad may take to get to its address, in a page that another has opened.
const DETOUR: Duration = Duration::from_secs(5);

impl Tab {
    /// Asks the user before this harmful page opens.
    fn warn(&mut self, url: String) {
        self.shown = address::display(&url);
        self.progress = None;
        self.held = Some(Held { url, left: false, barred: true });
    }

    /// Its page wanted to open this ad.
    fn turn_away(&mut self, url: String) {
        const MOST: usize = 5;
        if !self.private {
            places::blocked_more(1);
        }
        if !self.turned_away.contains(&url) && self.turned_away.len() < MOST {
            self.turned_away.push(url);
        }
    }

    /// Whether it comes back at the next start: pages do, private ones never.
    fn kept(&self) -> bool {
        self.page == Page::Web && !self.private
    }

    /// Its view is gone, or about to go, and with it all that the page has said and asked.
    fn forget_page(&mut self) {
        (self.view, self.there) = (None, None);
        (self.menu, self.dialog, self.crashed, self.painted, self.login_menu, self.hiding) = (None, None, None, None, None, None);
        (self.recording, self.fetching, self.back, self.forward) = (false, false, false, false);
        self.popups.clear();
        self.buttons.clear();
        self.asks.clear();
        self.permissions.clear();
        self.cursor = iced::mouse::Interaction::Idle;
    }

    /// A page at `url` is coming. If its site is another one, nothing stays of the last, and the zoom kept for it applies.
    /// Whether that is another zoom.
    fn moves_to(&mut self, url: &str, zooms: &std::collections::BTreeMap<String, f32>) -> bool {
        let site = address::site(url);
        if site == address::site(&self.url) {
            return false;
        }
        (self.icon, self.connection, self.declined) = (None, None, None);
        let zoom = site.and_then(|s| zooms.get(&s).copied()).filter(|_| !self.private).unwrap_or(1.0);
        std::mem::replace(&mut self.zoom, zoom) != zoom
    }

    /// Its page asked for protected media, and its engine said "no": the browser asks what to do about it. Many pages
    /// only look what there is, as they load: where nobody has clicked yet, there is just a button for it, except on
    /// sites that play little else. `forgets`: a restart would delete what it is for.
    fn wants_protected(&mut self, clicked: bool, allowed: bool, forgets: bool) {
        let Some(site) = self.site().filter(|_| EngineKind::Gecko.available() && !self.fetching) else { return };
        let wanted = self.protected.as_ref().is_some_and(|(s, _)| *s == site);
        let quiet = !(clicked || wanted || address::streams(&self.url)) || self.declined.as_ref().is_some_and(|d| *d == self.url || *d == site);
        let (mut wishes, mut instead) = (vec![], None);
        if self.engine != EngineKind::Chromium || !cfg!(target_os = "linux") || forgets {
            instead = Some(engine::Instead::Gecko);
        } else if allowed && remote::widevine(EngineKind::Gecko).is_some() {
            instead = Some(engine::Instead::Restart);
        } else {
            wishes.push(engine::Permission::Protected);
            if remote::widevine(EngineKind::Gecko).is_none() {
                wishes.push(engine::Permission::Widevine);
            }
        }
        // One on screen stays there.
        let quiet = quiet && !self.asks.iter().any(|a| a.id == engine::Ask::PROTECTED && !a.quiet);
        self.asks.retain(|a| a.id != engine::Ask::PROTECTED);
        self.asks.push(engine::Ask { id: engine::Ask::PROTECTED, site, wishes, quiet, instead });
    }

    /// What its page wants to know from the user right now.
    pub fn question(&self) -> Option<&engine::Ask> {
        self.asks.iter().find(|a| !a.quiet)
    }

    /// Whether its page may be unloaded now, as far as the browser knows, after so long without a look.
    fn may_sleep(&self, after: Duration) -> bool {
        let still = self.page == Page::Web && self.view.is_some() && !self.asleep && !self.pinned && self.progress.is_none();
        let quiet = self.dialog.is_none() && self.asks.iter().all(|a| a.quiet) && !self.recording && !self.fetching && !self.news;
        still && quiet && !self.leaving && self.crashed.is_none() && self.held.is_none() && self.idle.elapsed() >= after
    }

    /// Just opened: what it shows arrives.
    pub fn is_fresh(&self) -> bool {
        motion::on() && self.opened.elapsed() < Duration::from_millis(350)
    }

    pub fn key(&self) -> u64 {
        self.id.0
    }

    /// Whether the question on screen is about closing it, not only about its page.
    pub fn closes(&self) -> bool {
        self.leaving && self.then.is_none()
    }

    pub fn label(&self) -> &str {
        match self.page {
            Page::NewTab => "New tab",
            Page::Settings(_) => "Settings",
            Page::Web if !self.title.is_empty() => &self.title,
            Page::Web => &self.url,
        }
    }

    pub fn site(&self) -> Option<String> {
        (self.page == Page::Web).then(|| address::site(&self.url)).flatten()
    }

    /// Whether the user can hide parts of its page.
    pub fn hides(&self, settings: &Settings) -> bool {
        let web = self.view.is_some() && self.crashed.is_none() && self.held.is_none() && self.url.starts_with("http");
        web && self.engine.hides() && settings.block_trackers && self.site().is_some_and(|site| !settings.trackers_allowed.contains(&site))
    }

    /// The user begins with that; `false`: it cannot be.
    fn hide(&mut self, settings: &Settings) -> bool {
        let Some(site) = self.site().filter(|_| self.hides(settings)) else { return false };
        if self.hiding.is_none() {
            self.hiding = Some(Hiding { before: settings.hidden.get(&site).cloned().unwrap_or_default(), site, parts: 0, wider: false });
        }
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Popup {
    Engine,
    Site,
    Shield,
    Downloads,
    Extensions,
    Menu,
    /// The box under the star.
    Bookmark,
    /// A list or menu of the bookmarks bar.
    BookmarksBar,
}

/// A tab's own menu (right click), where the pointer was.
pub struct TabMenu {
    pub id: TabId,
    pub at: iced::Point,
}

pub struct Find {
    pub query: String,
    pub matches: u32,
    pub active: u32,
}

/// The whole browser: its windows, and what they share.
struct App {
    windows: std::collections::BTreeMap<window::Id, Browser>,
    shared: Shared,
    /// The window used last: addresses from other programs open there.
    used: Option<window::Id>,
    /// Ctrl+Q: all windows close, one after the other.
    quitting: Option<QuitAll>,
    /// Its windows are closing, for good: nothing counts any more but [`Message::Ended`].
    ended: bool,
    /// The open tabs as the other computers were last told of them, as a hash.
    told: u64,
    /// The open tabs as they were last kept for the next start, likewise.
    kept: u64,
}

struct QuitAll {
    since: Instant,
    /// The windows still to close, the one closing now first; the tabs of those closed already, for the
    /// next start.
    left: Vec<window::Id>,
    closed: Vec<Vec<session::Saved>>,
}

/// What all windows share.
pub struct Shared {
    /// Newest first; gone when the browser closes.
    pub downloads: Vec<downloads::Download>,
    /// Chromium's, and Gecko's.
    pub extensions: Vec<engine::Extension>,
    pub gecko_extensions: Vec<engine::Extension>,
    /// The start page's picture, kept ready: new tabs open with it at once.
    pub scene: Option<iced::widget::image::Allocation>,
    /// The one before, while they melt into each other, and since when.
    pub scene_before: Option<iced::widget::image::Allocation>,
    pub scene_since: Instant,
    scene_wanted: Option<scene::Scene>,
    /// True glass: what lies behind it, and the picture (and theme) that is, or will be, made from.
    backdrop: std::sync::Arc<glass::Backdrop>,
    /// The picture, whether it is for the dark theme, and for True glass.
    backdrop_wanted: Option<(Option<scene::Scene>, bool, bool)>,
    /// What can be imported from other browsers; looked for when the settings open.
    pub imports: Vec<Import>,
    /// Downloads ended since the list was last open.
    pub downloads_news: bool,
    /// Closing the last window was asked for while downloads run; asking again closes.
    pub quit_asked: bool,
    /// Whether there is a newer Widevine has been looked up since the start.
    #[cfg(target_os = "linux")]
    widevine_checked: bool,
    /// A newer version that is out, the user not having put it off.
    pub update: Option<updates::Release>,
    /// How far the browser is with getting it, once asked to (an AppImage).
    pub updating: Option<updating::State>,
    /// Stops that.
    updating_stop: Option<iced::task::Handle>,
    /// Quitting is for starting again, as the new version.
    restart: bool,
    /// An installer ends the browser to put a new version in its place (Windows): the tabs come back as after a restart.
    updated: bool,
    engines: Engines,
    /// Recently closed (not private) tabs and windows, newest last.
    closed: Vec<Closed>,
    pub settings: Settings,
    system_dark: bool,
    next_tab: u64,
}

/// What Ctrl+Shift+T brings back.
enum Closed {
    Tab(String, EngineKind),
    /// A window, with its tabs.
    Window(Vec<session::Saved>),
}

/// One window.
pub struct Browser {
    id: window::Id,
    /// A field was being edited when last looked.
    #[cfg(not(target_os = "linux"))]
    editing_was: bool,
    /// A new tab is on screen again with what was typed there: its field gets the keyboard.
    resumed: bool,
    /// A shortcut came from the page's own window, and the keys with it.
    #[cfg(windows)]
    chorded: bool,
    /// Its widgets are inside this: operations on them must not reach those of other windows.
    root: iced::widget::Id,
    /// Tabs opened behind the one on screen since it was selected.
    opened_behind: usize,
    /// The page area, in logical pixels.
    pub page_size: (f32, f32),
    /// Where the page begins in the window (logical pixels).
    #[cfg(not(target_os = "linux"))]
    page_at: (f32, f32),
    /// The question on screen and since when: one that pops up under a click must not take it.
    asking: Option<(u64, std::time::Instant)>,
    /// What the address bar offers for the text being typed, and the line picked with the arrows.
    pub offers: Vec<Offer>,
    pub offer: Option<usize>,
    /// The search engine's suggestions for this text.
    suggested: (String, Vec<String>),
    /// The settings' search.
    pub settings_query: String,
    /// When another category of the settings was chosen: its content arrives.
    pub settings_switched: Option<Instant>,
    /// The history, bookmarks and filter lists: their search.
    pub places_query: String,
    /// "Clear all history" was pressed, and asks once more.
    pub history_sure: bool,
    pub sync: sync::page::Form,
    /// Slim side tabs: the pointer is on them; they are open, or about to be; they lie over the page
    /// (also while they close).
    side_hovered: bool,
    pub side_open: bool,
    side_over: bool,
    /// A filter list or rule being typed.
    pub filter_typed: String,
    /// The window is fullscreen: for a page (a video), or by F11.
    pub fullscreen: bool,
    pub tab_menu: Option<TabMenu>,
    pub field_menu: Option<field::Menu>,
    /// A tab being dragged to another place.
    dragging: Option<TabId>,
    /// The width tabs had in the strip, for dragging.
    pub tab_width: std::cell::Cell<f32>,
    /// How much lies above the page.
    top: f32,
    /// What making it the default browser came to.
    pub default_note: Option<String>,
    /// The passwords page: its search, and the login whose password shows.
    pub passwords_query: String,
    pub password_shown: Option<(String, String)>,
    /// The extension of Gecko's that is about to be removed.
    pub removing: Option<String>,
    /// The bookmarks bar's lists and menus, and the bookmark being edited.
    pub bookmarks: bookmarks::State,
    /// The lock shows all about the certificate.
    pub certificate_details: bool,
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// Tabs closed by the user whose pages have not agreed yet. They are off the screen already and
    /// come back only if there is something to ask.
    leaving: Vec<Leaving>,
    /// The window is to close, once no page objects.
    quitting: Option<Quitting>,
    /// The address bar's text while the user edits it.
    pub editing: Option<String>,
    pub popup: Option<Popup>,
    /// The message about a newer version is on the page; its command was copied.
    pub update_open: bool,
    pub update_copied: bool,
    pub find: Option<Find>,
    pub maximized: bool,
    /// The pointer over the title bar's empty part, and, while the button is held there, where
    /// it was pressed: the window moves only once the pointer does, so that a double click
    /// still reaches us.
    grip_at: Option<iced::Point>,
    grip_held: Option<Option<iced::Point>>,
    scale: f32,
    /// The page has the keyboard (clicked into); keys no field took go to it.
    page_focused: bool,
    /// The page got the keyboard without a click on it: no field of ours may keep it (`settle`).
    entered: bool,
    /// The address bar was just asked to take the keyboard (Ctrl+L): keys typed before it has it
    /// are its. `Some(false)` until the first one, which replaces the selected address.
    address_pending: Option<bool>,
    /// Logical size of the window, for laying out tabs.
    pub size: Size,
    /// The page area shows our own window, not (or not only) the page.
    covered: bool,
    /// Whether a page is on screen at all, as the compositor was last told.
    #[cfg(target_os = "linux")]
    page_here: Option<bool>,
}

#[derive(Debug, Clone)]
pub enum Message {
    /// A message of one window.
    In(window::Id, Box<Message>),
    Engine(ViewId, EngineEvent),
    /// The window is there: pages can be shown in it.
    Opened,
    Scale(f32),
    WindowSize(Size),
    /// Whether it is, whoever made it so: our button, or the desktop.
    #[cfg(not(target_os = "macos"))]
    Maximized(bool),
    SystemDark(bool),
    /// The desktop asks for less motion.
    LessMotion(bool),
    Shortcut(Shortcut),
    /// A key press no field took: its evdev code, and its text if it types any.
    Unclaimed { code: Option<u32>, text: Option<String>, repeat: bool },
    FieldMenu(field::Menu, bool),
    /// A field of ours was pressed.
    #[cfg(windows)]
    FieldPressed,
    FieldAct(field::Act),
    CloseFieldMenu,
    PasteAndGo,
    /// What was typed in no field: from the clipboard.
    GoTo(String),
    /// The desktop said that other modifiers are held, while keys before that were on their way here.
    ModifiersChanged,
    /// A key release (evdev code): for the page when it has the keyboard.
    KeyReleased(u32),
    WindowFocus(bool),
    /// A mouse press on the browser's own controls.
    ControlsPressed,

    NewTab { private: bool },
    NewWindow,
    SelectTab(TabId),
    CloseTab(TabId),
    ReopenTab,

    AddressEdited(String),
    AddressSubmitted,
    Navigate(String),
    Back,
    Forward,
    Reload,
    ReloadFresh,
    Stop,
    Print,
    SavePage,
    DevTools,
    /// All there is to know about the certificate, or only the main things.
    CertificateDetails,

    Page(engine::Input),
    PagePlace(ViewId, iced::Rectangle<u32>),
    ZoomBy(f32),
    ZoomReset,

    Toggle(Popup),
    ClosePopup,
    UseEngine(EngineKind),
    RememberEngine(bool),
    AllowTrackers(bool),
    AllowFingerprinting(bool),
    /// To hide parts of the page, from the first step to the last.
    Hide(engine::Hide),
    /// All that was hidden on this site is to be seen again.
    ShowHidden(String),
    /// The page's engine does not answer: end it, or give it more time.
    RestartEngine,
    WaitForEngine,

    /// Opens the page without encryption, or gives up.
    OpenHeld(bool),
    /// A pop-up that was closed (`Tab::turned_away`).
    OpenPopup(String),
    MenuPick(u64, Option<usize>),
    DialogText(String),
    DialogSecret(String),
    /// From the name of a login on to the password, or back.
    DialogField(bool),
    /// The answer of `outside::question` for a tab's page.
    Outside { tab: TabId, url: String, title: String, open: Option<&'static str>, clicked: bool },
    /// With OK, or cancelled.
    DialogDone(u64, bool),
    Answer(u64, engine::Answer),
    /// The user wants to see what the page only hinted at.
    ShowQuestion,
    AlwaysGecko(bool),
    ForgetPermission(engine::Permission),

    OpenDownload(u64),
    ShowDownload(u64),
    CancelDownload(u64),
    ClearDownloads,

    FindOpen,
    FindEdited(String),
    FindNext(bool),
    FindClose,

    PressExtension(String),
    /// Does something with an extension of Gecko's.
    ManageExtension(String, remote::protocol::Manage),
    /// Asks whether this one of Gecko's should really go; `None`: it stays.
    RemoveExtension(Option<String>),
    /// A right click on a tab.
    TabMenu(TabId),
    /// A press on a tab: it is selected, and may be dragged.
    TabPress(TabId),
    TabAction(TabId, TabAction),
    TabDragStart(TabId),
    /// Where the pointer is while a tab is dragged.
    TabDragTo(f32, f32),
    TabDragEnd,
    ToggleFullscreen,
    ViewSource,
    MakeDefault,
    /// The search engine's suggestions for this text.
    Suggested(String, Vec<String>),
    /// The arrows in the address bar's list: down, or up.
    OfferMove(bool),
    TakeOffer(usize),
    Bookmarks(bookmarks::Act),
    PlacesQuery(String),
    /// A filter list (by its id) is switched on or off.
    ChooseList(&'static str, bool),
    FilterEdited(String),
    /// Adds what was typed: the address of a list, or a rule.
    AddFilter,
    ForgetFilter(String),
    /// A picture of the user's own for the start page was picked, or not.
    OwnPicture(Option<std::path::PathBuf>),
    NextPicture,
    /// The start page's picture is ready to be shown.
    Scene(scene::Scene, Option<iced::widget::image::Allocation>),
    /// The same picture, taking less memory.
    ScenePacked(scene::Scene, iced::widget::image::Allocation),
    /// The user's own picture, out of focus.
    Backdrop((Option<scene::Scene>, bool, bool), Option<std::sync::Arc<glass::Backdrop>>),
    /// It has replaced the one before.
    SceneShown,
    /// A site is taken off the start page.
    HideTop(String),
    /// A minute has passed while the start page is shown.
    Minute,
    /// Time to look for tabs that nobody has looked at for long.
    Rest,
    /// Gecko has had no tab for some time.
    Idle,
    ForgetVisit(String),
    ForgetHistory,
    /// A saved login picked under a login field; `None`: a new password.
    PickLogin(Option<String>),
    /// Keep the login a form sent (`Some(true)`), not now (`Some(false)`), never for this site (`None`).
    SaveLogin(Option<bool>),
    PasswordsQuery(String),
    ShowPassword(String, String),
    CopyPassword(String, String),
    /// Settings > Sync.
    Sync(sync::page::Act),
    /// Not from a window.
    SyncNews(sync::Event),
    ForgetPassword(String, String),
    PinExtension(String, bool),
    /// A page of Chromium's own, or any other in a new tab.
    OpenNew(&'static str),
    /// The same in this engine.
    OpenIn(EngineKind, &'static str),
    /// A newer version is out.
    UpdateFound(updates::Release),
    /// Its page (what is new, its files), in a new tab.
    OpenRelease(String),
    /// "Not now": this version is not shown again.
    PutOffUpdate,
    /// The message about it, from the menu; closing it leaves the dot.
    ShowUpdate(bool),
    CopyUpdateCommand(&'static str),
    /// Gets the new AppImage and puts it in place of this one.
    GetUpdate,
    StopUpdate,
    Updating(updating::State),
    /// Quits and starts the new version, with the same tabs.
    Restart,

    /// Opens the settings, or brings them to the front, at this category.
    OpenSettings(Category),
    SettingsQuery(String),
    ImportsFound(Vec<import::Profile>),
    /// Imports from this profile (its id).
    Import(String),
    /// It is done, and what came of it.
    Imported(String, String),
    Set(SettingChange),
    ForgetSite(String),

    /// The side tab bar's edge: pressed, moved to, let go.
    /// The pointer came onto the slim side tabs, or left them.
    SideHover(bool),
    /// They have opened or closed.
    SideSettled,
    SideResizeStart,
    SideResize(f32),
    SideResizeEnd,
    GripPress,
    GripMove(iced::Point),
    GripLeave,
    GripRelease,
    DragResize(window::Direction),
    Minimize,
    ToggleMaximize,
    /// The window's close button, or the desktop closes it.
    CloseWindow,
    /// All pages of the closing window have let go of it.
    PagesGone,
    /// The last windows have gone, and the engines in helper processes.
    Ended,
    /// The user stays with a page that closing would have left.
    Stayed,
    /// All windows close.
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TabAction {
    Reload,
    Duplicate,
    /// The tab goes on in a window of its own, page and all.
    NewWindow,
    Pin,
    Mute,
    CloseOthers,
    CloseRight,
    Close,
}

#[derive(Debug, Clone)]
pub enum SettingChange {
    DefaultEngine(EngineKind),
    SiteEngine(String, EngineKind),
    Search(settings::SearchEngine),
    BlockTrackers(bool),
    ForeignCookies(bool),
    HttpsOnly(bool),
    ResistFingerprinting(bool),
    SleepAfter(f32),
    Drm(bool),
    ClearOnExit(bool),
    Theme(ThemeChoice),
    WebsiteTheme(WebsiteTheme),
    Compact(bool),
    Animations(bool),
    Glass(settings::GlassChoice),
    SideTabs(bool),
    SideRest(settings::SideRest),
    SearchSuggestions(bool),
    RestoreTabs(bool),
    CheckUpdates(bool),
    StartPicture(settings::StartPicture),
    StartSites(bool),
    StartClock(bool),
    StartCount(bool),
    BookmarksBar(settings::BookmarksBar),
}

#[derive(Debug, Clone, Copy)]
pub enum Shortcut {
    NewTab,
    NewWindow,
    NewPrivateTab,
    CloseTab,
    ReopenTab,
    NextTab,
    PreviousTab,
    Tab(usize),
    LastTab,
    FocusAddress,
    Back,
    Forward,
    Reload,
    Escape,
    Find,
    Settings,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Downloads,
    Bookmark,
    History,
    Bookmarks,
    BookmarksBar,
    Fullscreen,
    ViewSource,
    ReloadFresh,
    Print,
    Save,
    DevTools,
    FindNext(bool),
    CloseWindow,
    Quit,
}

impl Shortcut {
    /// Web apps may want these for themselves: see [`engine::PageKey`].
    pub fn page_first(self) -> bool {
        matches!(self, Shortcut::Print | Shortcut::Save)
    }
}

/// Engine events reach the UI through this channel; the subscription takes the receiving end.
static EVENTS: Mutex<Option<mpsc::UnboundedReceiver<(ViewId, EngineEvent)>>> = Mutex::new(None);

impl App {
    fn new() -> (Self, Task<Message>) {
        let (tx, rx) = mpsc::unbounded();
        *EVENTS.lock().unwrap() = Some(rx);
        let settings = Settings::load();
        blocker::configure(settings.block_trackers, &settings.trackers_allowed, &settings.hidden);
        blocker::choose(lists::files(&settings.filter_lists, &settings.own_lists), settings.own_rules.clone());
        let mut shared = Shared::new(settings, Engines::start(tx));
        shared.configure_engines();
        passwords::open(|| {});
        places::load();
        if shared.settings.clear_on_exit {
            places::forget_history(false);
        }
        // Chromium's switches may stand among them, as when it is started again.
        let mut url = given().map(|a| address::resolve(&a, shared.settings.search));
        let kept = session::take(shared.settings.restore_tabs, !shared.settings.clear_on_exit);
        sync::start(&shared.settings);
        updating::tidy();
        shared.closed = kept.closed.into_iter().map(Closed::Window).collect();
        let mut windows = kept.windows;
        if windows.is_empty() {
            windows.push(vec![]);
        }
        shared.update = updates::known().filter(|_| shared.settings.check_updates);
        let mut app = Self { windows: Default::default(), shared, used: None, quitting: None, ended: false, told: 0, kept: 0 };
        let last = windows.len() - 1;
        let mut tasks: Vec<_> = app.shared.next_backdrop().into_iter().collect();
        for (i, tabs) in windows.into_iter().enumerate() {
            // An address given opens in the window opened last, which the desktop shows in front.
            let url = url.take_if(|_| i == last);
            tasks.push(app.open_window(FIRST_SIZE, move |w, shared| w.fill(shared, tabs, url)));
        }
        app.tell_update();
        (app, Task::batch(tasks))
    }

    /// The message about a newer version, once for each, in the window used last.
    fn tell_update(&mut self) {
        if let Some(update) = &self.shared.update
            && let Some(w) = self.used().and_then(|id| self.windows.get_mut(&id))
            && updates::tell(&update.version)
        {
            w.update_open = true;
        }
    }

    /// Opens a window of this size; `fill` gives it its first tabs.
    fn open_window(&mut self, size: Size, fill: impl FnOnce(&mut Browser, &mut Shared)) -> Task<Message> {
        // Windows does neither fit a window to the screen nor choose a place where it is all to be seen.
        #[cfg(windows)]
        let (size, position) = windows::fitted(size);
        let (id, open) = window::open(window::Settings {
            size,
            #[cfg(windows)]
            position,
            // The tab strip is the title bar. macOS keeps its own three buttons, drawn over it.
            decorations: cfg!(target_os = "macos"),
            // Pages show through from beneath the window.
            transparent: true,
            // Closing goes through `Message::CloseWindow`: the pages let go of the window first.
            exit_on_close_request: false,
            // The desktop finds our entry (name, icon) by it.
            #[cfg(target_os = "linux")]
            platform_specific: window::settings::PlatformSpecific { application_id: desktop_file::APP_ID.into(), ..Default::default() },
            #[cfg(target_os = "macos")]
            platform_specific: window::settings::PlatformSpecific { title_hidden: true, titlebar_transparent: true, fullsize_content_view: true },
            #[cfg(windows)]
            platform_specific: window::settings::PlatformSpecific { undecorated_shadow: true, ..Default::default() },
            ..Default::default()
        });
        let mut browser = Browser::new(id, size);
        fill(&mut browser, &mut self.shared);
        self.windows.insert(id, browser);
        self.used = Some(id);
        open.map(|id| Message::In(id, Box::new(Message::Opened)))
    }

    /// The window used last, or any.
    fn used(&self) -> Option<window::Id> {
        self.used.filter(|id| self.windows.contains_key(id)).or_else(|| self.windows.keys().next_back().copied())
    }

    fn used_size(&self) -> Size {
        self.used().and_then(|id| self.windows.get(&id)).map_or(FIRST_SIZE, |w| w.size)
    }

    fn title(&self, id: window::Id) -> String {
        self.windows.get(&id).map_or_else(|| NAME.to_owned(), Browser::title)
    }

    fn view(&self, id: window::Id) -> iced::Element<'_, Message> {
        match self.windows.get(&id) {
            Some(w) => w.view(&self.shared).map(of(id)).boxed(),
            // It is closing.
            None => iced::widget::space().boxed(),
        }
    }

    /// The window's own background, beneath everything.
    fn style(&self, theme: &iced::Theme) -> iced::theme::Style {
        let look = self.shared.look();
        let background_color = if look.glass { look.chrome } else { iced::theme::Base::base(theme).background_color };
        iced::theme::Style { background_color, text_color: look.text }
    }

    fn theme(&self, _window: window::Id) -> iced::Theme {
        self.shared.look().theme()
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        if self.ended {
            return if matches!(message, Message::Ended) { self.end() } else { Task::none() };
        }
        let key = matches!(&message, Message::In(_, m) if matches!(**m, Message::Unclaimed { .. } | Message::KeyReleased(_) | Message::ModifiersChanged));
        let task = match message {
            Message::In(id, message) => self.in_window(id, *message),
            message => self.handle(message),
        };
        if self.ended {
            return task;
        }
        let settled: Vec<_> = self.windows.values_mut().filter_map(|w| w.settle(&mut self.shared)).collect();
        let task = if settled.is_empty() { task } else { Task::batch(std::iter::once(task).chain(settled)) };
        if key {
            direct::arrived();
        }
        // While a window closes, its tabs go one after the other: what was open is known already.
        if self.quitting.is_none() && self.windows.values().all(|w| w.quitting.is_none()) {
            self.tell_tabs();
            self.keep_tabs();
        }
        let shown = self.used().and_then(|id| self.windows.get(&id)).map(Browser::tab);
        let scene = self.shared.next_scene(shown);
        Task::batch([task].into_iter().chain(scene).chain(self.shared.next_backdrop()))
    }

    /// Tells the user's other computers what is open here, if they want to know and it is not the same as before.
    fn tell_tabs(&mut self) {
        use std::hash::{Hash, Hasher};
        if !sync::is_on() {
            return;
        }
        let of = |w: &Browser| w.tabs.iter().filter(|t| t.kept() && t.url.starts_with("http")).map(|t| (t.url.clone(), t.title.clone())).collect::<Vec<_>>();
        let mut hash = std::hash::DefaultHasher::new();
        for w in self.windows.values() {
            for t in w.tabs.iter().filter(|t| t.kept()) {
                (&t.url, &t.title).hash(&mut hash);
            }
            hash.write_u8(0);
        }
        if std::mem::replace(&mut self.told, hash.finish()) != self.told {
            let windows = self.windows.values().map(of).filter(|w| !w.is_empty());
            sync::tabs(windows.map(|w| w.into_iter().map(|(url, title)| sync::round::OpenTab { url, title }).collect()).collect());
        }
    }

    /// Keeps the open tabs for the next start, should this one end in a crash.
    fn keep_tabs(&mut self) {
        use std::hash::{Hash, Hasher};
        if self.shared.settings.clear_on_exit {
            // Switched on just now: nothing stays.
            if std::mem::take(&mut self.kept) != 0 {
                session::forget();
            }
            return;
        }
        let mut hash = std::hash::DefaultHasher::new();
        for w in self.windows.values() {
            for (i, t) in w.tabs.iter().enumerate().filter(|(_, t)| t.kept()) {
                (&t.url, std::mem::discriminant(&t.engine), t.pinned, i == w.active).hash(&mut hash);
            }
            hash.write_u8(0);
        }
        // They come and go one at a time.
        self.shared.closed.iter().filter(|c| matches!(c, Closed::Window(_))).count().hash(&mut hash);
        if std::mem::replace(&mut self.kept, hash.finish()) != self.kept {
            session::now(self.windows.values().map(Browser::open_tabs).filter(|w| !w.is_empty()).collect(), self.shared.closed_windows());
        }
    }

    /// What comes from no window: the engines, the desktop.
    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Engine(_, EngineEvent::OpenedAgain(address)) => {
                let url = address.map(|a| address::resolve(&a, self.shared.settings.search)).filter(|u| !u.is_empty());
                // An address opens as a tab in the window used last; without one, a window opens.
                if let (Some(url), Some(id)) = (&url, self.used())
                    && let Some(w) = self.windows.get_mut(&id)
                {
                    let tab = w.new_tab(&mut self.shared, false, Some(url.clone())).map(of(id));
                    return Task::batch([tab, window::request_user_attention(id, Some(window::UserAttention::Informational))]);
                }
                let size = self.used_size();
                return self.open_window(size, move |w, shared| w.fill(shared, vec![], url));
            }
            Message::Engine(_, EngineEvent::Extensions(EngineKind::Gecko, list)) => self.shared.gecko_extensions = list,
            Message::Engine(_, EngineEvent::Extensions(_, list)) => self.shared.extensions = list,
            // A page opens an ad: it stays closed.
            Message::Engine(by, EngineEvent::NewTab { url, behind: false } | EngineEvent::NewWindow(url)) if self.opens_ad(by, None, &url) => {}
            Message::Engine(view, EngineEvent::Url(url)) if self.became_ad(view, &url) => {
                let others = self.windows.len() > 1;
                let Some((&id, w)) = self.windows.iter_mut().find(|(_, w)| w.owns(view)) else { return Task::none() };
                if others && w.tabs.len() == 1 {
                    return self.close_window(id);
                }
                return w.handle(&mut self.shared, Message::Engine(view, EngineEvent::NothingToShow)).map(of(id));
            }
            Message::Engine(by, EngineEvent::Opened { view, url, behind, alone, private }) => {
                self.shared.engines.adopt(view, private);
                if !behind && self.opens_ad(by, None, &url) {
                    self.shared.engines.send(view, Command::Close);
                    return Task::none();
                }
                if alone && address::site(&url).is_some() && self.shared.engine_for(&url, Some(EngineKind::Gecko)) != EngineKind::Gecko {
                    // Its site has a rule.
                    self.shared.engines.send(view, Command::Close);
                    return self.update(Message::Engine(by, EngineEvent::NewTab { url, behind }));
                }
                // Next to the page it is from, else in the window used last.
                let id = self.windows.iter().find(|(_, w)| w.owns(by)).map(|(id, _)| *id).or_else(|| self.used());
                match id.and_then(|id| self.windows.get_mut(&id)) {
                    Some(w) => w.adopt(&mut self.shared, by, view, url, behind, private),
                    None => self.shared.engines.send(view, Command::Close),
                }
            }
            #[cfg(target_os = "macos")]
            Message::Engine(_, EngineEvent::Quit) => {
                return match self.used() {
                    Some(id) => self.quit(id),
                    None => self.quit_now(),
                };
            }
            #[cfg(windows)]
            Message::Engine(_, EngineEvent::Ended { update }) => {
                self.shared.updated = update;
                return self.quit_now();
            }
            // (And the windows are drawn again: the lists' page shows them.)
            Message::Engine(_, EngineEvent::Stuck) => {
                #[cfg(windows)]
                self.shared.engines.tell_stuck();
            }
            Message::Engine(_, EngineEvent::Rules) => self.windows.values_mut().for_each(|w| w.wake(&mut self.shared)),
            Message::Engine(_, EngineEvent::Widevine(there)) => {
                let ready = there && widevine_ready();
                let waited = self.windows.values_mut().fold(false, |waited, w| w.widevine(ready) | waited);
                // It only looked for a newer one.
                if !waited {
                    self.shared.engines.rest(EngineKind::Gecko);
                }
            }
            Message::Engine(_, EngineEvent::Rested(cookies)) => self.shared.engines.rested(cookies),
            Message::Engine(_, EngineEvent::WouldAsk(pages)) => {
                // For the window that waits for it.
                if let Some((&id, w)) = self.windows.iter_mut().find(|(_, w)| w.quitting.as_ref().is_some_and(|q| q.left.is_none())) {
                    return w.handle(&mut self.shared, Message::Engine(ViewId(0), EngineEvent::WouldAsk(pages))).map(of(id));
                }
            }
            Message::Engine(_, EngineEvent::Download(new)) => {
                let seen = self.windows.values().any(|w| w.popup == Some(Popup::Downloads));
                let s = &mut self.shared;
                s.downloads_news |= new.state != downloads::State::Running && !seen;
                match s.downloads.iter_mut().find(|d| d.id == new.id) {
                    Some(old) => *old = new,
                    None => s.downloads.insert(0, new),
                }
            }
            // An extension's own window: a tab of ours instead.
            Message::Engine(ViewId(0), EngineEvent::NewTab { url, .. }) => {
                if let Some(id) = self.used()
                    && let Some(w) = self.windows.get_mut(&id)
                {
                    return w.open_like(&mut self.shared, url, false, Some(EngineKind::Chromium)).map(of(id));
                }
            }
            Message::Engine(view, EngineEvent::NewWindow(url)) => {
                let from = self.windows.values().find_map(|w| w.tabs.iter().find(|t| t.view == Some(view)).map(|t| (t.private, t.picked, w.size, t.url.clone())));
                if let Some((private, picked, size, page)) = from {
                    return self.open_window(size, move |w, shared| {
                        drop(w.open_like(shared, url, private, picked));
                        w.tab_mut().by = Some((view, page, Instant::now()));
                    });
                }
            }
            #[cfg(not(target_os = "linux"))]
            Message::Engine(view, EngineEvent::Layer(context)) => {
                if let Some(c) = chromium::get() {
                    c.layer(view, context);
                }
            }
            // To the window of the page.
            Message::Engine(view, event) => {
                let asks = matches!(event, EngineEvent::Dialog { .. } | EngineEvent::Activate);
                if let Some((&id, w)) = self.windows.iter_mut().find(|(_, w)| w.owns(view)) {
                    let task = w.handle(&mut self.shared, Message::Engine(view, event)).map(of(id));
                    // Over a page in another window than the one in use: to the front with it, or at least the
                    // desktop points to it.
                    if asks && (self.used != Some(id) || notify::clicked()) {
                        if let Some(c) = chromium::get() {
                            c.activate(id);
                        }
                        return Task::batch([task, window::request_user_attention(id, Some(window::UserAttention::Informational))]);
                    }
                    return task;
                }
            }
            Message::LessMotion(less) => motion::set_still(less),
            Message::SystemDark(dark) => {
                self.shared.system_dark = dark;
                self.shared.configure_engines();
            }
            // An engine takes a while to start again (Gecko a second and a half): only if nobody is about to need it, or the
            // computer needs the memory. (Gecko's private tabs are in a process of their own.)
            Message::Idle => {
                for engine in [EngineKind::Gecko, EngineKind::Chromium] {
                    let mut tabs = self.windows.values().flat_map(|w| &w.tabs);
                    let mine = |t: &Tab| t.page == Page::Web && t.engine == engine && !(t.private && engine == EngineKind::Gecko);
                    if sleep::low() || self.shared.settings.default_engine != engine && !tabs.any(mine) {
                        self.shared.engines.rest(engine);
                    }
                }
            }
            Message::Rest => {
                if let Some(after) = sleep::after(self.shared.settings.sleep_after) {
                    self.windows.values_mut().for_each(|w| w.rest(&mut self.shared, after));
                }
            }
            Message::Scene(scene, picture) => {
                let s = &mut self.shared;
                // Another one may be wanted by now.
                if s.scene_wanted.as_ref() == Some(&scene) {
                    s.scene_before = std::mem::replace(&mut s.scene, picture);
                    s.scene_since = Instant::now();
                    if let Some(picture) = s.scene.as_ref().map(|p| p.handle().clone()) {
                        return Task::perform(scene::packed(picture), |packed| packed).then(move |packed| {
                            let scene = scene.clone();
                            packed.map_or_else(Task::none, |p| {
                                iced::widget::image::allocate(p).then(move |a| a.map_or_else(|_| Task::none(), |a| Task::done(Message::ScenePacked(scene.clone(), a))))
                            })
                        });
                    }
                }
            }
            Message::ScenePacked(scene, picture) => {
                let s = &mut self.shared;
                if s.scene_wanted.as_ref() == Some(&scene) && s.scene.is_some() {
                    s.scene = Some(picture);
                }
            }
            Message::SceneShown => self.shared.scene_before = None,
            Message::Backdrop(wanted, made) => {
                if let Some(made) = made.filter(|_| self.shared.backdrop_wanted == Some(wanted)) {
                    self.shared.put_behind(made);
                }
            }
            // Only to draw the windows again.
            Message::SyncNews(sync::Event::Changed) => {}
            Message::SyncNews(sync::Event::Settings(new)) => {
                self.shared.settings = sync::take(&self.shared.settings, &new);
                self.shared.save();
            }
            Message::UpdateFound(release) => {
                let s = &mut self.shared;
                // Not while one is on its way: what was said about that one would then be about this.
                if s.settings.check_updates && !matches!(s.updating, Some(updating::State::Getting(_) | updating::State::Ready)) {
                    (s.update, s.updating) = (Some(release), None);
                    self.tell_update();
                }
            }
            // A last word may come after it was stopped.
            Message::Updating(state) if self.shared.updating.is_some() => self.shared.updating = Some(state),
            _ => {}
        }
        Task::none()
    }

    /// A message of one window: most are its own, some concern others.
    fn in_window(&mut self, id: window::Id, message: Message) -> Task<Message> {
        match message {
            Message::NewWindow => {
                let size = self.windows.get(&id).map_or(FIRST_SIZE, |w| w.size);
                self.open_window(size, |w, shared| w.fill(shared, vec![], None))
            }
            Message::TabAction(tab, TabAction::NewWindow) => self.move_out(id, tab),
            Message::ReopenTab if matches!(self.shared.closed.last(), Some(Closed::Window(_))) => match self.shared.closed.pop() {
                Some(Closed::Window(tabs)) => {
                    let size = self.windows.get(&id).map_or(FIRST_SIZE, |w| w.size);
                    self.open_window(size, move |w, shared| w.fill(shared, tabs, None))
                }
                _ => Task::none(),
            },
            Message::CloseWindow => self.close_window(id),
            Message::PagesGone => self.window_closed(id),
            Message::Stayed => {
                // Ctrl+Q stops; the windows it closed already come back with Ctrl+Shift+T.
                self.quitting = None;
                self.shared.restart = false;
                Task::none()
            }
            Message::Quit => self.quit(id),
            Message::Restart => {
                self.shared.restart = true;
                self.quit(id)
            }
            // The browser's, not this window's, which may close meanwhile.
            Message::GetUpdate => {
                let s = &mut self.shared;
                let Some(update) = s.update.clone().filter(|_| !matches!(s.updating, Some(updating::State::Getting(_) | updating::State::Ready))) else { return Task::none() };
                let (get, stop) = Task::run(updating::get(update), Message::Updating).abortable();
                (s.updating, s.updating_stop) = (Some(updating::State::Getting(0.0)), Some(stop));
                get
            }
            // Let go over another window, perhaps: the drag is the window's where it began.
            Message::TabDragEnd => {
                let id = self.windows.iter().find(|(_, w)| w.dragging.is_some()).map_or(id, |(id, _)| *id);
                let Some(w) = self.windows.get_mut(&id) else { return Task::none() };
                w.handle(&mut self.shared, message).map(of(id))
            }
            message => {
                if let Message::WindowFocus(true) = message {
                    self.used = Some(id);
                    if let Some(c) = chromium::get() {
                        c.focused(id);
                    }
                }
                let Some(w) = self.windows.get_mut(&id) else { return Task::none() };
                w.handle(&mut self.shared, message).map(of(id))
            }
        }
    }

    /// A tab goes on in a window of its own, page and all.
    fn move_out(&mut self, from: window::Id, tab: TabId) -> Task<Message> {
        let Some(w) = self.windows.get_mut(&from) else { return Task::none() };
        let size = w.size;
        w.tab_menu = None;
        let Some(tab) = w.take_out(&mut self.shared, tab) else { return Task::none() };
        self.open_window(size, move |w, shared| {
            w.tabs.push(tab);
            w.select(shared, 0);
        })
    }

    /// The window's close button, or the desktop closes it: its pages may object first.
    fn close_window(&mut self, id: window::Id) -> Task<Message> {
        let last = self.windows.len() == 1;
        let Some(w) = self.windows.get_mut(&id) else { return Task::none() };
        let s = &mut self.shared;
        if last && !s.quit_asked && s.downloads.iter().any(|d| d.state == downloads::State::Running) {
            s.quit_asked = true;
            w.popup = Some(Popup::Downloads);
            return Task::none();
        }
        if let Some(q) = &w.quitting {
            // A question is on screen, or the engine has had its time to answer.
            if let Some(asked) = w.asked() {
                w.select(s, asked);
            } else if q.since.elapsed() > Duration::from_secs(2) {
                return self.window_closed(id);
            }
            return Task::none();
        }
        if !s.engines.who_asks() {
            return self.window_closed(id);
        }
        w.quitting = Some(Quitting { since: Instant::now(), left: None, session: w.open_tabs(), gone: vec![] });
        Task::none()
    }

    /// All pages of a closing window have let go of it.
    fn window_closed(&mut self, id: window::Id) -> Task<Message> {
        if self.windows.len() == 1 {
            return self.quit_now();
        }
        let Some(mut w) = self.windows.remove(&id) else { return Task::none() };
        let tabs = w.quitting.take().map_or_else(|| w.open_tabs(), |q| q.session);
        w.close_pages(&mut self.shared);
        direct::forget(id);
        // It may close by a key that is still down (Alt+F4), and does not hear any more that it comes up.
        direct::modifiers(keyboard::Modifiers::empty());
        direct::release_all();
        if let Some(c) = chromium::get() {
            c.detach(id);
        }
        let close = window::close(id);
        // Ctrl+Q: it goes, and the next window asks its pages; its tabs are kept for the next start.
        if let Some(q) = &mut self.quitting
            && let Some(at) = q.left.iter().position(|w| *w == id)
        {
            q.left.remove(at);
            if !tabs.is_empty() {
                q.closed.push(tabs);
            }
        } else if !tabs.is_empty() {
            // Closed by the user: it comes back with Ctrl+Shift+T only, also after the next start.
            self.shared.closed.push(Closed::Window(tabs));
        }
        if self.quitting.is_some() {
            return Task::batch([close, self.close_next()]);
        }
        close
    }

    /// Whether the page `url`, which that of the tab `by` opens, is an ad; its tab then remembers. `from`: the page's address, if it
    /// may have changed since.
    fn opens_ad(&mut self, by: ViewId, from: Option<&str>, url: &str) -> bool {
        let tab = self.windows.values_mut().flat_map(|w| &mut w.tabs).find(|t| t.view == Some(by));
        let ad = from.or(tab.as_ref().map(|t| t.url.as_str())).is_some_and(|from| blocker::popup(url, from));
        if let Some(tab) = tab.filter(|_| ad) {
            tab.turn_away(url.to_owned());
        }
        ad
    }

    /// Whether a page that another has just opened has now come to the address of an ad.
    fn became_ad(&mut self, view: ViewId, url: &str) -> bool {
        let tab = self.windows.values().flat_map(|w| &w.tabs).find(|t| t.view == Some(view));
        let Some((by, from, _)) = tab.and_then(|t| t.by.clone()).filter(|(_, _, at)| at.elapsed() < DETOUR) else { return false };
        self.opens_ad(by, Some(&from), url)
    }

    /// Ctrl+Q and the menu's Quit: the windows close one after the other, this one first. Each asks
    /// its pages, as closing it would.
    fn quit(&mut self, from: window::Id) -> Task<Message> {
        let s = &mut self.shared;
        if !s.quit_asked && s.downloads.iter().any(|d| d.state == downloads::State::Running) {
            s.quit_asked = true;
            s.restart = false;
            if let Some(w) = self.windows.get_mut(&from) {
                w.popup = Some(Popup::Downloads);
            }
            return Task::none();
        }
        if let Some(q) = &self.quitting {
            // A question is on screen, or the engine has had its time to answer.
            let since = q.since;
            if let Some(w) = q.left.first().and_then(|id| self.windows.get_mut(id))
                && let Some(asked) = w.asked()
            {
                w.select(&mut self.shared, asked);
            } else if since.elapsed() > Duration::from_secs(2) {
                return self.quit_now();
            }
            return Task::none();
        }
        self.quitting = Some(QuitAll { since: Instant::now(), left: quit_order(from, self.windows.keys().copied()), closed: vec![] });
        self.close_next()
    }

    /// Ctrl+Q: the next window closes; the browser, once all have.
    fn close_next(&mut self) -> Task<Message> {
        let next = self.quitting.as_mut().and_then(|q| {
            q.left.retain(|id| self.windows.contains_key(id));
            q.left.first().copied()
        });
        match next {
            Some(id) => self.close_window(id),
            None => self.quit_now(),
        }
    }

    fn quit_now(&mut self) -> Task<Message> {
        let closed = self.quitting.take().map(|q| q.closed).unwrap_or_default();
        let open = self.windows.values_mut().map(|w| w.quitting.take().map_or_else(|| w.open_tabs(), |q| q.session));
        let windows: Vec<_> = closed.into_iter().chain(open).filter(|tabs| !tabs.is_empty()).collect();
        if let Some(c) = chromium::get() {
            c.closing();
        }
        places::flush();
        let s = &mut self.shared;
        let again = s.restart || s.updated;
        let keep = (s.settings.restore_tabs || again) && !s.settings.clear_on_exit;
        session::end(keep.then_some((&windows, &s.closed_windows(), again)));
        if s.settings.clear_on_exit {
            places::forget_history(false);
            places::flush();
        }
        updating::tidy();
        if s.restart {
            updating::start_after_this();
        }
        // The windows go at once: the user need not wait for the engines, Gecko above all, to put everything away.
        self.ended = true;
        let engines = s.engines.close_all();
        for id in self.windows.keys() {
            direct::forget(*id);
            if let Some(c) = chromium::get() {
                c.detach(*id);
            }
        }
        // (A task begins on this thread: waiting in it would keep the windows there.)
        let (done, ended) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || done.send(engines()));
        let ended = Task::perform(ended, |_| Message::Ended);
        Task::batch(self.windows.keys().map(|id| window::close(*id)).chain([ended]))
    }

    /// Nothing is on screen any more.
    fn end(&mut self) -> Task<Message> {
        #[cfg(target_os = "macos")]
        if chromium::get().is_some() {
            chromium::quit(Settings::load().clear_on_exit);
            return Task::none();
        }
        #[cfg(windows)]
        crate::windows::wake();
        iced::exit()
    }

    fn subscription(&self) -> Subscription<Message> {
        let clock = self.shared.settings.start_clock && self.windows.values().any(|w| w.tabs.get(w.active).is_some_and(|t| t.page == Page::NewTab));
        Subscription::batch([
            if clock { Subscription::run(clock::minutes).map(|_| Message::Minute) } else { Subscription::none() },
            Subscription::run(engine_events),
            match (Duration::try_from_secs_f32(self.shared.settings.sleep_after * 60.0), self.windows.values().any(Browser::has_idle)) {
                (Ok(after), true) if !after.is_zero() => Subscription::run_with(after.as_secs(), sleep::rounds).map(|()| Message::Rest),
                _ => Subscription::none(),
            },
            if self.shared.engines.is_idle() { Subscription::run_with(sleep::patience(self.shared.settings.sleep_after), sleep::idle).map(|()| Message::Idle) } else { Subscription::none() },
            // Off: not a single request.
            if self.shared.settings.check_updates { Subscription::run(updates::watch).map(Message::UpdateFound) } else { Subscription::none() },
            Subscription::run(less_motion).map(Message::LessMotion),
            Subscription::run(sync::watch).map(Message::SyncNews),
            iced::event::listen_with(window_events),
            window::close_requests().map(|id| Message::In(id, Box::new(Message::CloseWindow))),
            // Not the toolkit's: each new window reports its own guess, light where it cannot know.
            Subscription::run(system_dark).map(Message::SystemDark),
        ])
    }
}

/// The size of the first window.
/// How far the pointer goes with the button held on the title bar before the window follows it.
const DRAG_SLOP: f32 = 4.0;
const FIRST_SIZE: Size = Size::new(1440.0, 900.0);

/// Marks messages as those of a window.
fn of(id: window::Id) -> impl Fn(Message) -> Message + Clone {
    move |m| Message::In(id, Box::new(m))
}

/// Ctrl+Q closes this window first, then the others in the order they were opened.
fn quit_order(from: window::Id, all: impl Iterator<Item = window::Id>) -> Vec<window::Id> {
    std::iter::once(from).chain(all.filter(|id| *id != from)).collect()
}

impl Shared {
    /// Those of an engine that has any; other engines' pages show Chromium's.
    pub fn extensions_of(&self, engine: EngineKind) -> &[engine::Extension] {
        if engine == EngineKind::Gecko { &self.gecko_extensions } else { &self.extensions }
    }

    fn new(settings: Settings, engines: Engines) -> Self {
        Self {
            downloads: vec![],
            extensions: vec![],
            gecko_extensions: vec![],
            scene: None,
            scene_before: None,
            scene_since: Instant::now(),
            scene_wanted: None,
            backdrop: std::sync::Arc::new(glass::Backdrop::plain(true)),
            backdrop_wanted: None,
            imports: vec![],
            downloads_news: false,
            quit_asked: false,
            #[cfg(target_os = "linux")]
            widevine_checked: false,
            update: None,
            updating: None,
            updating_stop: None,
            restart: false,
            updated: false,
            engines,
            closed: vec![],
            settings,
            system_dark: true,
            next_tab: 1,
        }
    }

    fn closed_windows(&self) -> Vec<Vec<session::Saved>> {
        self.closed.iter().filter_map(|c| if let Closed::Window(tabs) = c { Some(tabs.clone()) } else { None }).collect()
    }

    fn stop_update(&mut self) {
        if let Some(stop) = self.updating_stop.take() {
            stop.abort();
        }
        self.updating = None;
    }

    pub fn look(&self) -> Look {
        let dark = match self.settings.theme {
            ThemeChoice::System => self.system_dark,
            ThemeChoice::Dark => true,
            ThemeChoice::Light => false,
        };
        let look = if dark { Look::DARK } else { Look::LIGHT };
        if self.settings.glass { look.glassed(self.backdrop.tone, self.true_glass()) } else { look }
    }

    fn pages_dark(&self) -> bool {
        match self.settings.website_theme {
            WebsiteTheme::Browser => self.look().dark,
            WebsiteTheme::Light => false,
            WebsiteTheme::Dark => true,
        }
    }

    fn configure_engines(&mut self) {
        motion::set_wanted(self.settings.animations);
        blocker::configure(self.settings.block_trackers, &self.settings.trackers_allowed, &self.settings.hidden);
        blocker::choose(lists::files(&self.settings.filter_lists, &self.settings.own_lists), self.settings.own_rules.clone());
        chromium::label::DARK.store(self.look().dark, std::sync::atomic::Ordering::Relaxed);
        chromium::privacy::set_search_name(self.settings.search.to_string());
        if let Some(c) = chromium::get() {
            c.configure(chromium::privacy::Privacy {
                block_cookies: self.settings.block_foreign_cookies,
                allowed: self.settings.trackers_allowed.clone(),
                https_only: self.settings.https_only,
                resist_fingerprinting: self.settings.resist_fingerprinting,
                fingerprinting_allowed: self.settings.fingerprinting_allowed.clone(),
                dark: self.pages_dark(),
            });
        }
        chromium::protected::allow(self.settings.drm == Drm::Ask);
        let rules = remote::Rules {
            https_only: self.settings.https_only,
            dark: self.pages_dark(),
            block: self.settings.block_trackers,
            allowed: self.settings.trackers_allowed.clone(),
            block_cookies: self.settings.block_foreign_cookies,
            resist_fingerprinting: self.settings.resist_fingerprinting,
            fingerprinting_allowed: self.settings.fingerprinting_allowed.clone(),
            protected_media: self.settings.drm == Drm::Ask,
        };
        self.engines.configure(rules);
    }

    /// A rule for the site, else what was picked for the tab, else the default. Settings may come from a computer that has
    /// more engines: then it is Chromium here.
    fn engine_for(&self, url: &str, picked: Option<EngineKind>) -> EngineKind {
        let here = |e: &EngineKind| e.available();
        // Some pages are an engine's own, or its extensions'.
        match url.split_once(':').map(|(scheme, _)| scheme) {
            Some("chrome" | "chrome-extension") => return EngineKind::Chromium,
            Some("moz-extension") if here(&EngineKind::Gecko) => return EngineKind::Gecko,
            _ => {}
        }
        let rule = address::site(url).and_then(|s| self.settings.site_engines.get(&s).copied()).filter(here);
        rule.or(picked).or(Some(self.settings.default_engine).filter(here)).unwrap_or(EngineKind::Chromium)
    }

    fn save(&mut self) {
        self.configure_engines();
        if let Err(e) = self.settings.save() {
            eprintln!("could not save settings: {e}");
        }
        sync::settings(&self.settings);
    }

    /// The number of the mountains to show, and whether in the dark.
    pub fn mountains(&self) -> (u64, bool) {
        (clock::day() + self.settings.start_next, self.look().dark)
    }

    fn true_glass(&self) -> bool {
        self.settings.glass && self.settings.glass_kind == settings::GlassKind::True
    }

    /// Glass: what lies behind it follows the start page's picture and the theme.
    fn next_backdrop(&mut self) -> Option<Task<Message>> {
        if !self.settings.glass {
            return None;
        }
        let (number, dark) = self.mountains();
        let scene = match self.settings.start_picture {
            settings::StartPicture::Mountains => Some(scene::Scene::Drawn(number, dark)),
            settings::StartPicture::Own => Some(scene::Scene::Own(self.settings.start_own.clone())),
            settings::StartPicture::None => None,
        };
        let sharp = self.true_glass();
        let wanted = (scene, dark, sharp);
        if self.backdrop_wanted.as_ref() == Some(&wanted) {
            return None;
        }
        self.backdrop_wanted = Some(wanted.clone());
        let plain = if sharp { glass::Backdrop::plain_sharp } else { glass::Backdrop::plain };
        match &wanted.0 {
            // Drawn at once: it takes about a millisecond. The sharper one follows.
            Some(scene::Scene::Drawn(number, dark)) => {
                self.put_behind(scene::backdrop(*number, *dark, sharp).into());
                if sharp {
                    return Some(Task::perform(scene::sharp_backdrop(*number, *dark), move |made| Message::Backdrop(wanted.clone(), made.map(Into::into))));
                }
            }
            Some(scene::Scene::Own(path)) => {
                self.put_behind(plain(dark).into());
                return Some(Task::perform(scene::own_backdrop(path.clone(), dark, sharp), move |made| Message::Backdrop(wanted.clone(), made.map(Into::into))));
            }
            None => self.put_behind(plain(dark).into()),
        }
        None
    }

    fn put_behind(&mut self, backdrop: std::sync::Arc<glass::Backdrop>) {
        glass::set(backdrop.clone());
        self.backdrop = backdrop;
    }

    /// Gets the start page's picture ready if another one is wanted than before.
    /// `shown`: the tab on screen in the window used last.
    fn next_scene(&mut self, shown: Option<&Tab>) -> Option<Task<Message>> {
        let wanted = match self.settings.start_picture {
            settings::StartPicture::Mountains => {
                let (number, dark) = self.mountains();
                Some(scene::Scene::Drawn(number, dark))
            }
            settings::StartPicture::Own => Some(scene::Scene::Own(self.settings.start_own.clone())),
            settings::StartPicture::None => None,
        };
        if wanted == self.scene_wanted {
            return None;
        }
        // A browser started with a page shows that first.
        if wanted.is_some() && shown.is_some_and(|tab| tab.page == Page::Web && (tab.painted.is_none() || tab.progress.is_some())) {
            return None;
        }
        self.scene_wanted.clone_from(&wanted);
        let Some(scene) = wanted else {
            self.scene = None;
            return None;
        };
        Some(Task::perform(scene.clone().picture(), |handle| handle).then(move |handle| {
            let scene = scene.clone();
            match handle {
                Some(handle) => iced::widget::image::allocate(handle).map(move |a| Message::Scene(scene.clone(), a.ok())),
                None => Task::done(Message::Scene(scene, None)),
            }
        }))
    }

}

impl Browser {
    fn new(id: window::Id, size: Size) -> Self {
        Self {
            id,
            root: iced::widget::Id::unique(),
            opened_behind: 0,
            page_size: (0.0, 0.0),
            #[cfg(not(target_os = "linux"))]
            page_at: (0.0, 0.0),
            asking: None,
            offers: vec![],
            offer: None,
            suggested: (String::new(), vec![]),
            settings_query: String::new(),
            settings_switched: None,
            places_query: String::new(),
            history_sure: false,
            sync: Default::default(),
            side_hovered: false,
            side_open: false,
            side_over: false,
            filter_typed: String::new(),
            fullscreen: false,
            tab_menu: None,
            field_menu: None,
            dragging: None,
            tab_width: std::cell::Cell::new(220.0),
            top: 48.0,
            default_note: None,
            passwords_query: String::new(),
            password_shown: None,
            removing: None,
            certificate_details: false,
            bookmarks: Default::default(),
            tabs: vec![],
            active: 0,
            leaving: vec![],
            quitting: None,
            editing: None,
            popup: None,
            update_open: false,
            update_copied: false,
            find: None,
            maximized: false,
            grip_at: None,
            grip_held: None,
            scale: 1.0,
            page_focused: false,
            entered: false,
            #[cfg(not(target_os = "linux"))]
            editing_was: false,
            resumed: false,
            #[cfg(windows)]
            chorded: false,
            address_pending: None,
            size,
            covered: true,
            #[cfg(target_os = "linux")]
            page_here: None,
        }
    }

    /// Its first tabs: these, kept from before, then a new one (with this address) if there is none or an
    /// address is given.
    fn fill(&mut self, app: &mut Shared, kept: Vec<session::Saved>, url: Option<String>) {
        // They load when they are shown.
        let active = kept.iter().position(|t| t.active).or(kept.len().checked_sub(1));
        for saved in kept {
            let mut tab = self.empty_tab(app, false);
            tab.moves_to(&saved.url, &app.settings.site_zoom);
            (tab.title, tab.icon) = places::known(&saved.url);
            (tab.page, tab.asleep, tab.pinned, tab.engine) = (Page::Web, true, saved.pinned, saved.engine);
            (tab.shown, tab.url) = (address::display(&saved.url), saved.url);
            self.tabs.push(tab);
        }
        // Without loading what a new tab covers at once.
        self.active = active.unwrap_or(self.active);
        if self.tabs.is_empty() || url.is_some() {
            let _ = self.new_tab(app, false, url);
        } else if active.is_some() {
            self.select(app, self.active);
            self.wake(app);
        }
    }

    /// What a page's size and place are counted in, for each of the window's own units: pixels. On Linux in those units
    /// themselves, which stay right whatever monitor the window is on (`compositor.rs` tells the engines its scale).
    pub fn page_scale(&self) -> f32 {
        if cfg!(target_os = "linux") { 1.0 } else { self.scale }
    }

    /// Loads the page of the tab on screen, if it is not loaded.
    fn wake(&mut self, app: &mut Shared) {
        let active = self.active;
        // While a window closes, its tabs are on screen one after the other.
        let Some(tab) = self.tabs.get_mut(active).filter(|t| t.asleep && self.quitting.is_none()) else { return };
        tab.asleep = false;
        if let Some(view) = tab.view {
            // Its engine has it, and loads it.
            app.engines.send(view, Command::Visible(Some(self.id)));
            return;
        }
        let (url, engine, title) = (tab.url.clone(), tab.engine, tab.title.clone());
        self.load_now(app, active, url, engine);
        self.tabs[active].title = title;
    }

    /// Whether it has tabs that may sleep some time.
    fn has_idle(&self) -> bool {
        self.tabs.iter().enumerate().any(|(i, t)| i != self.active && t.view.is_some() && !t.asleep && !t.pinned)
    }

    /// Lets the tabs sleep that nobody has looked at for so long.
    fn rest(&mut self, app: &mut Shared, after: Duration) {
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if i != self.active && let Some(view) = tab.view.filter(|_| tab.may_sleep(after)) {
                // If its page does not want to: again after the same time.
                tab.idle = Instant::now();
                app.engines.send(view, Command::Sleep);
            }
        }
    }

    fn title(&self) -> String {
        match self.tabs.get(self.active) {
            Some(tab) if tab.page == Page::Web => format!("{} - {NAME}", tab.label()),
            _ => NAME.to_owned(),
        }
    }

    /// Whether a page is this window's.
    fn owns(&self, view: ViewId) -> bool {
        self.tabs.iter().chain(self.leaving.iter().map(|l| &l.tab)).any(|t| t.view == Some(view))
    }

    /// The tab whose page asks whether to leave it.
    fn asked(&self) -> Option<usize> {
        self.tabs.iter().position(|t| t.leaving && t.dialog.is_some())
    }

    /// Takes a tab out of the window, page and all, to go on in another; never its last one.
    fn take_out(&mut self, app: &mut Shared, id: TabId) -> Option<Tab> {
        let index = self.tabs.iter().position(|t| t.id == id).filter(|_| self.tabs.len() > 1)?;
        if index == self.active {
            self.keep_draft(index);
        }
        let tab = self.tabs.remove(index);
        self.select_after(app, index);
        Some(tab)
    }

    /// The window goes: so do all the pages it has left.
    fn close_pages(&mut self, app: &mut Shared) {
        for view in self.tabs.iter().chain(self.leaving.iter().map(|l| &l.tab)).filter_map(|t| t.view) {
            app.engines.send(view, Command::Close);
        }
    }

    /// Works on this window's widgets only: an operation would reach those of all windows (and focusing
    /// one field takes the keyboard from all others).
    fn here(&self, operation: impl iced::advanced::widget::Operation<Message> + 'static) -> Task<Message> {
        iced::advanced::widget::operate(iced::advanced::widget::operation::scope(self.root.clone(), operation))
    }

    /// What a popover shows lies outside the window's root, in an overlay: operations reach fields there
    /// through this.
    pub fn in_reach<'a>(&self, content: iced::Element<'a, Message>) -> iced::Element<'a, Message> {
        iced::widget::container(content).id(self.root.clone()).boxed()
    }

    fn focus(&self, id: &'static str) -> Task<Message> {
        self.here(focusable::focus(id.into()))
    }

    /// The user's answer about protected media ([`Tab::wants_protected`]).
    fn protected_answer(&mut self, app: &mut Shared, answer: engine::Answer) -> Task<Message> {
        use engine::{Answer, Ask, Instead};
        let tab = self.tab_mut();
        let (Some(view), Some(ask)) = (tab.view, tab.asks.iter_mut().find(|a| a.id == Ask::PROTECTED)) else { return Task::none() };
        let (site, instead) = (ask.site.clone(), ask.instead);
        if answer == Answer::NotNow {
            // Behind the button in the address bar again.
            ask.quiet = true;
            tab.declined = Some(if tab.engine == EngineKind::Ladybird { site } else { tab.url.clone() });
            return Task::none();
        }
        tab.asks.retain(|a| a.id != Ask::PROTECTED);
        match instead {
            None => {
                app.engines.send(view, Command::Answer(Ask::PROTECTED, answer));
                if answer == Answer::Allow {
                    tab.protected = Some((site, true));
                    if chromium::protected::loaded() {
                        app.engines.send(view, Command::Again);
                    } else if widevine_ready() {
                        tab.wants_protected(true, true, false);
                    } else {
                        tab.fetching = true;
                        app.engines.fetch_widevine();
                    }
                }
                Task::none()
            }
            Some(Instead::Restart) if answer == Answer::Allow => {
                widevine_ready();
                Task::done(Message::Restart)
            }
            Some(instead) => {
                // To Gecko. After a restart was offered, the site has been let already.
                tab.protected = Some((site.clone(), instead == Instead::Restart));
                if instead == Instead::Gecko && tab.always_gecko && !tab.private {
                    app.settings.site_engines.insert(site, EngineKind::Gecko);
                    app.save();
                }
                self.handle(app, Message::UseEngine(EngineKind::Gecko))
            }
        }
    }

    /// Widevine has been downloaded for Chromium, or could not be; whether a tab here waited for it.
    fn widevine(&mut self, ready: bool) -> bool {
        let mut waited = false;
        for tab in self.tabs.iter_mut().filter(|t| t.fetching && t.engine == EngineKind::Chromium) {
            (tab.fetching, waited) = (false, true);
            if tab.protected.as_ref().map(|(site, _)| site) != tab.site().as_ref() {
                continue;
            }
            if ready {
                tab.wants_protected(true, true, false);
            } else if tab.dialog.is_none() {
                let kind = engine::DialogKind::Question { title: "Protected media".into(), yes: "OK".into(), no: String::new() };
                let message = "Widevine could not be downloaded. Check your connection, then load the page again.".into();
                tab.dialog = Some(PageDialog { id: outside::number(), kind, message, text: String::new(), secret: String::new(), since: Instant::now(), link: Some(String::new()) });
            }
        }
        waited
    }

    fn select_all(&self, id: &'static str) -> Task<Message> {
        self.here(text_input::select_all(id.into()))
    }

    fn cursor_to_end(&self, id: &'static str) -> Task<Message> {
        self.here(text_input::move_cursor_to_end(id.into()))
    }

    /// The settings' content back at its top.
    fn settings_top(&self) -> Task<Message> {
        self.here(scrollable::snap_to(SETTINGS.into(), scrollable::RelativeOffset::START.into(), operation::Animation::Instant))
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    /// The keyboard in a page's dropdown or menu.
    fn menu_key(&mut self, app: &mut Shared, code: u32) -> Task<Message> {
        let Some(menu) = &mut self.tab_mut().menu else { return Task::none() };
        let usable = |i: &usize| matches!(menu.items[*i], engine::MenuItem::Entry { enabled: true, .. });
        let n = menu.items.len();
        match code {
            103 => menu.current = (0..menu.current.unwrap_or(n)).rev().find(usable).or(menu.current),
            108 => menu.current = (menu.current.map_or(0, |i| i + 1)..n).find(usable).or(menu.current),
            28 | 57 | 96 => {
                let (id, current) = (menu.id, menu.current);
                return self.handle(app, Message::MenuPick(id, current));
            }
            _ => {}
        }
        Task::none()
    }

    /// Opens a tab after the active one and switches to it.
    fn empty_tab(&mut self, app: &mut Shared, private: bool) -> Tab {
        let id = TabId(app.next_tab);
        app.next_tab += 1;
        Tab {
            recorded: String::new(),
            login_menu: None,
            save_login: None,
            hiding: None,
            outside: false,
            picked: None,
            menu: None,
            opened: Instant::now(),
            dialog: None,
            leaving: false,
            agreed: false,
            then: None,
            held: None,
            there: None,
            by: None,
            turned_away: vec![],
            crashed: None,
            recording: false,
            fetching: false,
            asks: vec![],
            protected: None,
            declined: None,
            always_gecko: false,
            permissions: vec![],
            id,
            page: Page::NewTab,
            private,
            view: None,
            asleep: false,
            kept: None,
            idle: Instant::now(),
            draft: None,
            news: false,
            engine: app.engine_for("", None),
            url: String::new(),
            shown: String::new(),
            title: String::new(),
            progress: None,
            back: false,
            forward: false,
            painted: None,
            popups: vec![],
            buttons: Default::default(),
            cursor: iced::mouse::Interaction::Idle,
            blocked: 0,
            zoom: 1.0,
            zoom_due: false,
            icon: None,
            connection: None,
            pinned: false,
            muted: false,
        }
    }

    fn new_tab(&mut self, app: &mut Shared, private: bool, url: Option<String>) -> Task<Message> {
        let tab = self.empty_tab(app, private);
        let at = if self.tabs.is_empty() { 0 } else { self.active + 1 };
        self.tabs.insert(at, tab);
        self.select(app, at);
        match url {
            Some(url) if !url.is_empty() => self.navigate(app, url),
            _ => self.focus(NEW_TAB_SEARCH),
        }
    }

    /// The lines under the address bar for this text. `longer`: it was just typed further, so the best
    /// match that begins with it may be taken by Enter.
    fn offer_for(&mut self, text: &str, longer: bool) {
        let typed = text.trim().to_lowercase();
        let mut offers = vec![];
        if !typed.is_empty() {
            for (i, t) in self.tabs.iter().enumerate() {
                if i != self.active && t.page == Page::Web && (t.url.to_lowercase().contains(&typed) || t.title.to_lowercase().contains(&typed)) && offers.len() < 2 {
                    offers.push(Offer::Tab(t.id, t.title.clone(), t.url.clone()));
                }
            }
            let places = places::suggest(text, 6);
            let first = places.first().filter(|p| p.begins && longer).cloned();
            offers.extend(places.into_iter().map(Offer::Place));
            if self.suggested.0 == text {
                offers.extend(self.suggested.1.iter().take(4).map(|s| Offer::Search(s.clone())));
            }
            offers.truncate(10);
            self.offer = first.and_then(|f| offers.iter().position(|o| *o == Offer::Place(f.clone())));
        } else {
            self.offer = None;
        }
        self.offers = offers;
    }

    /// The search engine's suggestions, if the user wants them: what is typed goes to it.
    fn ask_engine(&mut self, app: &mut Shared, text: String) -> Task<Message> {
        let Some(url) = app.settings.search.suggestions(&text).filter(|_| app.settings.search_suggestions && !self.tab().private) else { return Task::none() };
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let list = chromium::fetch_public(&url).and_then(|body| serde_json::from_slice::<serde_json::Value>(&body).ok());
            let list = list.and_then(|v| v.get(1).and_then(|l| l.as_array()).map(|l| l.iter().filter_map(|s| s.as_str().map(str::to_owned)).collect()));
            let _ = tx.send(list.unwrap_or_default());
        });
        Task::future(async move { Message::Suggested(text, rx.await.unwrap_or_default()) })
    }

    /// The id of the tab that was at `active` before the tab at `removed` was taken out.
    fn tab_id_at(&self, removed: usize, active: usize) -> Option<TabId> {
        let i = if active > removed { active - 1 } else if active == removed { return None } else { active };
        self.tabs.get(i).map(|t| t.id)
    }

    /// Remembers the zoom for the active tab's site (not for private tabs).
    fn keep_zoom(&mut self, app: &mut Shared, zoom: f32) {
        let tab = self.tab();
        let Some(site) = tab.site().filter(|_| !tab.private) else { return };
        if zoom == 1.0 {
            app.settings.site_zoom.remove(&site);
        } else {
            app.settings.site_zoom.insert(site, zoom);
        }
        app.save();
    }

    fn set_fullscreen(&mut self, on: bool) -> Task<Message> {
        self.fullscreen = on;
        let mode = if on { window::Mode::Fullscreen } else { window::Mode::Windowed };
        window::set_mode(self.id, mode)
    }

    fn select(&mut self, app: &mut Shared, index: usize) {
        self.opened_behind = 0;
        self.unfocus_page();
        self.address_pending = None;
        (self.tab_menu, self.field_menu) = (None, None);
        if let Some(view) = self.tabs.get(self.active).and_then(|t| t.view)
            && index != self.active
        {
            app.engines.send(view, Command::Visible(None));
        }
        if let Some(left) = self.tabs.get_mut(self.active) {
            left.idle = Instant::now();
        }
        self.keep_draft(self.active);
        self.active = index.min(self.tabs.len() - 1);
        self.tabs[self.active].news = false;
        if let Some(view) = self.tab().view {
            app.engines.send(view, Command::Visible(Some(self.id)));
        }
        self.editing = None;
        (self.offers, self.offer) = (vec![], None);
        self.popup = None;
        self.find = None;
        // What was typed there goes on.
        let tab = &mut self.tabs[self.active];
        if let Some(text) = tab.draft.take().filter(|_| tab.page == Page::NewTab) {
            self.offer_for(&text, false);
            self.editing = Some(text);
            self.resumed = true;
        }
        // Typing goes on in the tab shown now, without a click on its page.
        if self.tab().page == Page::Web {
            self.enter_page();
            // Ctrl, if it is still held from Ctrl+Tab, counts for the next key.
            self.lend_modifiers();
        }
    }

    /// What is being typed stays with its tab, if that is a new one.
    fn keep_draft(&mut self, index: usize) {
        if let Some(tab) = self.tabs.get_mut(index).filter(|t| t.page == Page::NewTab) {
            tab.draft = self.editing.take().filter(|t| !t.is_empty());
        }
    }

    /// The user closes a tab: its page may object.
    fn close_tab(&mut self, app: &mut Shared, id: TabId) -> Task<Message> {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else { return Task::none() };
        let tab = &self.tabs[index];
        if tab.dialog.as_ref().is_some_and(|d| matches!(d.kind, engine::DialogKind::Leave { .. })) {
            // That is being asked already.
            self.select(app, index);
            return Task::none();
        }
        let page = tab.view.filter(|_| tab.page == Page::Web && tab.crashed.is_none() && tab.held.is_none() && !tab.leaving);
        if !page.is_some_and(|view| app.engines.ask_close(view)) {
            return self.drop_tab(app, id);
        }
        if index == self.active {
            app.engines.send(page.unwrap(), Command::Visible(None));
        }
        let (mut tab, instead, task) = self.take_tab(app, index);
        tab.leaving = true;
        self.leaving.push(Leaving { tab, index, instead });
        task
    }

    /// Closes a tab without asking its page.
    fn drop_tab(&mut self, app: &mut Shared, id: TabId) -> Task<Message> {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else { return Task::none() };
        let (tab, _, task) = self.take_tab(app, index);
        if let Some(view) = tab.view {
            app.engines.send(view, Command::Close);
        }
        task
    }

    /// Closes a tab that never had a page: back to the one it was opened from, which is the one before.
    fn drop_empty(&mut self, app: &mut Shared, id: TabId) -> Task<Message> {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else { return Task::none() };
        self.tabs[index].page = Page::NewTab;
        let was_active = index == self.active;
        let task = self.drop_tab(app, id);
        if was_active && index > 0 {
            self.select(app, index - 1);
        }
        task
    }

    /// Takes a tab off the screen; also: the tab opened instead if it was the last one.
    fn take_tab(&mut self, app: &mut Shared, index: usize) -> (Tab, Option<TabId>, Task<Message>) {
        let tab = self.tabs.remove(index);
        // A closing window is kept as a whole.
        if tab.page == Page::Web && !tab.private && self.quitting.is_none() {
            app.closed.push(Closed::Tab(tab.url.clone(), tab.engine));
        }
        if self.tabs.is_empty() {
            let task = self.new_tab(app, false, None);
            return (tab, Some(self.tab().id), task);
        }
        self.select_after(app, index);
        (tab, None, Task::none())
    }

    /// The tab at `index` has been taken out: the one to show now.
    fn select_after(&mut self, app: &mut Shared, index: usize) {
        // Like other browsers: closing the active tab shows the one after it.
        let next = if index < self.active || self.active == self.tabs.len() { self.active.saturating_sub(1) } else { self.active };
        if index != self.active {
            self.keep_draft(next); // the same tab as before
        }
        self.active = usize::MAX; // force select() to treat it as a change
        self.select(app, next.min(self.tabs.len() - 1));
    }

    /// Puts a tab back where it was.
    fn put_back(&mut self, app: &mut Shared, index: usize, tab: Tab) -> usize {
        if let Some(i) = app.closed.iter().rposition(|c| matches!(c, Closed::Tab(url, _) if *url == tab.url) && !tab.private) {
            app.closed.remove(i);
        }
        let at = index.min(self.tabs.len());
        self.tabs.insert(at, tab);
        if at <= self.active {
            self.active += 1;
        }
        at
    }

    /// A closed tab's page has something to ask: the tab is back on screen with the question.
    fn bring_back(&mut self, app: &mut Shared, which: usize, dialog: PageDialog) {
        let Leaving { mut tab, index, instead } = self.leaving.remove(which);
        (tab.dialog, tab.progress) = (Some(dialog), None);
        let at = self.put_back(app, index, tab);
        let asked = self.tab().dialog.is_some();
        let id = self.tabs[at].id;
        if let Some(blank) = instead.and_then(|id| self.tabs.iter().position(|t| t.id == id && t.page == Page::NewTab)) {
            self.tabs.remove(blank);
            self.active = usize::MAX;
        }
        // Several at once: one after the other.
        if !asked && let Some(at) = self.tabs.iter().position(|t| t.id == id) {
            self.select(app, at);
        }
    }

    /// A page has closed by itself or because it was asked to.
    fn page_closed(&mut self, app: &mut Shared, view: ViewId) -> Task<Message> {
        if let Some(i) = self.leaving.iter().position(|l| l.tab.view == Some(view)) {
            self.leaving.remove(i);
            app.engines.send(view, Command::Close);
            return Task::none();
        }
        let Some(index) = self.tabs.iter().position(|t| t.view == Some(view)) else { return Task::none() };
        let tab = &mut self.tabs[index];
        tab.leaving = false;
        if let Some((url, engine)) = tab.then.take() {
            // `load` closes what is left of the old view, as the engine differs.
            self.load_now(app, index, url, engine);
            return Task::none();
        }
        if self.quitting.is_some() {
            let silent = !std::mem::take(&mut tab.agreed);
            app.engines.send(view, Command::Close);
            let (mut tab, _, _) = self.take_tab(app, index);
            tab.view = None;
            if silent && let Some(q) = &mut self.quitting {
                q.gone.push((index, tab));
            }
            return self.quit_on(app);
        }
        let id = tab.id;
        self.drop_tab(app, id)
    }

    /// Asks the next page that may object; closes the browser after the last.
    fn quit_on(&mut self, app: &mut Shared) -> Task<Message> {
        while let Some(left) = self.quitting.as_mut().and_then(|q| q.left.as_mut()) {
            if left.is_empty() {
                break;
            }
            let view = left.remove(0);
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.view == Some(view)) {
                tab.leaving = true;
                if app.engines.ask_close(view) {
                    return Task::none();
                }
            }
        }
        Task::done(Message::PagesGone)
    }

    /// The user stays with a page: the browser stays open, and so do the tabs closed for that.
    fn stay(&mut self, app: &mut Shared) {
        for (index, tab) in self.quitting.take().map(|q| q.gone).unwrap_or_default().into_iter().rev() {
            let (url, engine) = (tab.url.clone(), tab.engine);
            let at = self.put_back(app, index, tab);
            self.load(app, at, url, engine);
        }
    }

    fn open_tabs(&self) -> Vec<session::Saved> {
        let kept = self.tabs.iter().enumerate().filter(|(_, t)| t.kept());
        kept.map(|(i, t)| session::Saved { url: t.url.clone(), engine: t.engine, pinned: t.pinned, active: i == self.active }).collect()
    }

    /// Loads an address in the active tab, in the engine its site asks for.
    fn navigate(&mut self, app: &mut Shared, url: String) -> Task<Message> {
        if let Some(category) = Category::at(&url) {
            return self.handle(app, Message::OpenSettings(category));
        }
        let wanted = app.engine_for(&url, self.tab().picked);
        self.load(app, self.active, url, wanted);
        self.editing = None;
        self.popup = None;
        if self.tab().page == Page::Web {
            self.enter_page();
        }
        Task::none()
    }

    /// Loads an address in a tab, in this engine.
    fn load(&mut self, app: &mut Shared, index: usize, url: String, engine: EngineKind) {
        let tab = &mut self.tabs[index];
        // Another engine takes over: the page there is may have unsaved changes. (An engine that stays
        // asks by itself.)
        if let Some(view) = tab.view.filter(|_| tab.engine != engine && tab.crashed.is_none() && tab.held.is_none() && !tab.leaving)
            && app.engines.ask_close(view)
        {
            (tab.leaving, tab.then) = (true, Some((url, engine)));
            return;
        }
        self.load_now(app, index, url, engine);
    }

    fn load_now(&mut self, app: &mut Shared, index: usize, url: String, engine: EngineKind) {
        let shown = index == self.active;
        let scale = self.page_scale();
        let tab = &mut self.tabs[index];
        if engine == EngineKind::Ladybird && blocker::barred(&url) {
            if tab.page != Page::Web {
                (tab.page, tab.engine, tab.url) = (Page::Web, engine, url.clone());
            }
            tab.warn(url);
            return;
        }
        let mut kept = tab.kept.take().filter(|_| tab.view.is_none() && tab.engine == engine && tab.url == url);
        if tab.view.is_none() || tab.engine != engine || tab.crashed.is_some() {
            if let Some(old) = tab.view.take() {
                app.engines.send(old, Command::Close);
            }
            tab.engine = engine;
            tab.forget_page();
            // On the very first start the filter lists are still on their way: the page is loaded once they are there
            // (`wake`), or nothing on it would be blocked. (Chromium itself holds back its requests until then.)
            if engine != EngineKind::Chromium && blocker::pending(&url) {
                (tab.page, tab.asleep, tab.progress, tab.kept) = (Page::Web, true, Some(0.0), kept);
                tab.moves_to(&url, &app.settings.site_zoom);
                (tab.shown, tab.url) = (address::display(&url), url);
                tab.title.clear();
                return;
            }
            let view = app.engines.open(engine, tab.private);
            tab.view = Some(view);
            if tab.muted {
                app.engines.send(view, Command::Mute(true));
            }
            if !shown {
                // A tab on screen tells its size itself.
                let [width, height] = [self.page_size.0, self.page_size.1].map(|v| (v * scale).round() as u32);
                if width > 0 && height > 0 {
                    app.engines.send(view, Command::Resize { width, height });
                }
            }
        }
        (tab.page, tab.asleep) = (Page::Web, false);
        let zooms = tab.moves_to(&url, &app.settings.site_zoom);
        tab.url = url.clone();
        tab.shown = address::display(&url);
        tab.title.clear();
        tab.blocked = 0;
        tab.held = None;
        if tab.hiding.take().is_some() {
            app.engines.send(tab.view.unwrap(), Command::Hide(engine::Hide::Done));
        }
        tab.zoom_due = zooms || tab.zoom != 1.0;
        let view = tab.view.unwrap();
        if shown {
            app.engines.send(view, Command::Visible(Some(self.id)));
        }
        app.engines.send(view, kept.take().map_or(Command::Navigate(url), Command::Restore));
        if !shown {
            app.engines.send(view, Command::Visible(None));
        }
    }

    /// Opens an address in a new tab with the engine picked for another.
    fn open_like(&mut self, app: &mut Shared, url: String, private: bool, picked: Option<EngineKind>) -> Task<Message> {
        // Without its usual focus on the search field.
        let _ = self.new_tab(app, private, None);
        self.tab_mut().picked = picked;
        self.navigate(app, url)
    }

    /// Opens an address in a new tab behind the one on screen: middle clicks and the like.
    fn open_behind(&mut self, app: &mut Shared, from: usize, url: String) {
        let tab = self.empty_tab(app, self.tabs[from].private);
        // Next to the tab it comes from, after others from there.
        let at = (from + 1 + self.opened_behind).min(self.tabs.len());
        self.opened_behind += 1;
        let picked = self.tabs[from].picked;
        let engine = app.engine_for(&url, picked);
        self.tabs.insert(at, tab);
        self.tabs[at].picked = picked;
        if at <= self.active {
            self.active += 1;
        }
        self.load(app, at, url, engine);
    }

    /// Gives a page that the engine has made itself a tab, after that of the page it is from.
    fn adopt(&mut self, app: &mut Shared, by: ViewId, view: ViewId, url: String, behind: bool, private: bool) {
        let from = self.tabs.iter().position(|t| t.view == Some(by));
        let mut tab = self.empty_tab(app, private);
        (tab.view, tab.engine, tab.page) = (Some(view), EngineKind::Gecko, Page::Web);
        (tab.shown, tab.url) = (address::display(&url), url);
        tab.picked = from.and_then(|i| self.tabs[i].picked).or(Some(EngineKind::Gecko));
        tab.by = from.filter(|_| !behind).map(|i| (by, self.tabs[i].url.clone(), Instant::now()));
        let at = (from.unwrap_or(self.active) + 1 + if behind { self.opened_behind } else { 0 }).min(self.tabs.len());
        self.opened_behind += behind as usize;
        self.tabs.insert(at, tab);
        if at <= self.active {
            self.active += 1;
        }
        let [width, height] = [self.page_size.0, self.page_size.1].map(|v| (v * self.page_scale()).round() as u32);
        if width > 0 && height > 0 {
            app.engines.send(view, Command::Resize { width, height });
        }
        if behind {
            app.engines.send(view, Command::Visible(None));
        } else {
            self.select(app, at);
        }
    }

    fn unfocus_page(&mut self) {
        self.page_focused = false;
        direct::release_all();
    }

    fn lend_modifiers(&self) {
        if let Some(view) = self.tab().view {
            direct::lend_modifiers(view);
        }
    }

    fn page_input(&mut self, app: &mut Shared, input: engine::Input) {
        if let Some(view) = self.tab().view.and_then(|v| direct::track(&input, v)) {
            app.engines.send(view, Command::Input(input));
        }
    }

    fn send_active(&mut self, app: &mut Shared, command: Command) {
        if let Some(view) = self.tab().view {
            app.engines.send(view, command);
        }
    }

    fn focus_address(&self) -> Task<Message> {
        Task::batch([self.focus(ADDRESS), self.select_all(ADDRESS)])
    }

    /// The page on screen has the keyboard from now on, as after a click on it.
    fn enter_page(&mut self) {
        (self.page_focused, self.entered) = (true, true);
    }

    /// After every message: what this window's page may get directly, and what lies over it. What is left to do
    /// where a page has just got the keyboard.
    fn settle(&mut self, app: &mut Shared) -> Option<Task<Message>> {
        self.wake(app);
        // Open as long as something is done with them, wherever the pointer goes meanwhile.
        let busy = self.dragging.is_some() || self.tab_menu.is_some() || direct::RESIZING.load(std::sync::atomic::Ordering::Relaxed);
        self.side_open = app.settings.side_tabs && app.settings.side_slim && !self.fullscreen && (self.side_hovered || self.side_open && busy);
        self.side_over = self.side_open || self.side_over && motion::on() && app.settings.side_slim && app.settings.side_tabs && !self.fullscreen;
        let entered = std::mem::take(&mut self.entered) && self.page_focused;
        let tab = self.tabs.get(self.active)?;
        let page = tab.view.filter(|_| tab.page == Page::Web && tab.crashed.is_none() && tab.engine.available());
        let drawn = tab.menu.is_some() || tab.dialog.is_some() || tab.held.is_some();
        let ours = drawn || self.popup.is_some() || self.tab_menu.is_some() || self.field_menu.is_some() || self.editing.is_some() || self.address_pending.is_some();
        let offering = self.editing.is_some() && !self.offers.is_empty() && tab.page == Page::Web;
        direct::aim(self.id, page.filter(|_| !drawn), page.filter(|_| self.page_focused && !ours));
        #[cfg(windows)]
        if std::mem::take(&mut self.chorded) && page.is_some() && self.page_focused && !ours && let Some(c) = chromium::get() {
            c.keys_to_page(self.id);
        }
        // The page's window has the keyboard by itself; ours takes it when a field of ours wants it.
        #[cfg(not(target_os = "linux"))]
        if std::mem::replace(&mut self.editing_was, self.editing.is_some()) != self.editing.is_some()
            && self.editing.is_some()
            && let Some(c) = chromium::get()
        {
            c.keys_to_ui(self.id);
        }
        // The page lies on top of our window only while it is there and nothing of ours is over it.
        // Fullscreen: a page over all of our window would leave it unseen, and the desktop then stops
        // giving it frames (seen with sway): beneath it, the page still shows through the hole.
        let covered = page.is_none_or(|_| tab.painted.is_none()) || drawn || offering || self.tab_menu.is_some() || self.field_menu.is_some() || self.fullscreen && !cfg!(windows) || self.update_open && app.update.is_some() || tab.login_menu.is_some() || tab.save_login.is_some() || tab.hiding.is_some() || page.is_some_and(|v| app.engines.is_stuck(v)) || self.popup.is_some() || self.find.is_some() || tab.question().is_some() || self.side_over
            // Glass: our window draws the page's round corners (the Mac: the page's own window has them; Windows: ours
            // is always above).
            || app.settings.glass && cfg!(target_os = "linux");
        #[cfg(target_os = "macos")]
        chromium::compositor::GLASS.store(app.settings.glass, std::sync::atomic::Ordering::Relaxed);
        let front = tab.question().map(|a| a.id).filter(|_| tab.page == Page::Web);
        if self.asking.map(|a| a.0) != front {
            self.asking = front.map(|id| (id, std::time::Instant::now()));
        }
        // A question's own field keeps it.
        let entered = entered && tab.dialog.is_none();
        // As `view::page` decides it.
        #[cfg(target_os = "linux")]
        {
            let here = Some(page.is_some() && tab.held.is_none());
            if here != self.page_here
                && let Some(c) = chromium::get()
            {
                self.page_here = here;
                c.page(self.id, here == Some(true));
            }
        }
        if covered != self.covered {
            self.covered = covered;
            if let Some(c) = chromium::get() {
                c.beneath(self.id, covered);
            }
        }
        if std::mem::take(&mut self.resumed) && self.editing.is_some() {
            return Some(Task::batch([self.focus(NEW_TAB_SEARCH), self.cursor_to_end(NEW_TAB_SEARCH)]));
        }
        // Focusing no field takes the keyboard from ours.
        entered.then(|| self.focus("no-field"))
    }

    fn handle(&mut self, app: &mut Shared, message: Message) -> Task<Message> {
        match message {
            Message::Engine(_, EngineEvent::WouldAsk(pages)) => {
                if let Some(q) = self.quitting.as_mut().filter(|q| q.left.is_none()) {
                    // From left to right.
                    q.left = Some(self.tabs.iter().filter_map(|t| t.view).filter(|v| pages.contains(v)).collect());
                    return self.quit_on(app);
                }
            }
            Message::Engine(view, event) if self.leaving.iter().any(|l| l.tab.view == Some(view)) => match event {
                EngineEvent::Closed | EngineEvent::Crashed(_) | EngineEvent::Restarted => return self.page_closed(app, view),
                EngineEvent::Dialog { id, kind, message } => {
                    let which = self.leaving.iter().position(|l| l.tab.view == Some(view)).unwrap();
                    self.bring_back(app, which, PageDialog { id, kind, message, text: String::new(), secret: String::new(), since: Instant::now(), link: None });
                }
                _ => {}
            },
            Message::Engine(view, event) => {
                let shown = self.tabs.get(self.active).is_some_and(|t| t.view == Some(view));
                let Some(tab) = self.tabs.iter_mut().find(|t| t.view == Some(view)) else { return Task::none() };
                match event {
                    EngineEvent::LoginField { origin, at, names, fresh } => {
                        tab.login_menu = (!names.is_empty() || fresh).then_some(LoginMenu { origin, at, names, fresh });
                    }
                    EngineEvent::LoginFieldGone => tab.login_menu = None,
                    EngineEvent::LoginSent { origin, username, password, update } => {
                        tab.save_login = Some(SaveLogin { origin, username, password, update });
                    }
                    // This engine does not ask before it opens a page, as the others do: the page goes as a whole.
                    EngineEvent::Url(url) if tab.engine == EngineKind::Ladybird && blocker::barred(&url) => {
                        app.engines.send(view, Command::Close);
                        (tab.view, tab.there, tab.back, tab.forward, tab.progress) = (None, None, false, false, None);
                        tab.warn(url);
                    }
                    EngineEvent::Url(url) => {
                        tab.there = Some(url.clone());
                        tab.login_menu = None;
                        let due = std::mem::take(&mut tab.zoom_due);
                        if tab.moves_to(&url, &app.settings.site_zoom) || due {
                            app.engines.send(view, Command::Zoom(tab.zoom));
                        }
                        if !tab.private && url != tab.recorded {
                            places::visited(&url);
                            tab.recorded.clone_from(&url);
                        }
                        // While the user is asked about another, that one is in the address bar.
                        if tab.held.is_none() {
                            tab.shown = address::display(&url);
                        }
                        tab.outside &= tab.url == url;
                        if tab.url != url {
                            tab.turned_away.clear();
                        }
                        tab.url = url;
                        // Its pages have nothing to ask with.
                        if tab.engine == EngineKind::Ladybird {
                            tab.asks.retain(|a| a.id != engine::Ask::PROTECTED);
                            if app.settings.drm == Drm::Ask && address::streams(&tab.url) {
                                tab.wants_protected(true, false, false);
                            }
                        }
                    }
                    EngineEvent::Icon(png) => {
                        if !tab.private {
                            places::marked(&tab.url, &png);
                        }
                        tab.icon = Some(places::Picture::new(png));
                    }
                    EngineEvent::Fullscreen(on) => {
                        if shown && on != self.fullscreen {
                            return self.set_fullscreen(on);
                        }
                    }
                    EngineEvent::Title(title) => {
                        if !tab.private {
                            places::titled(&tab.url, &title);
                        }
                        // While it loads, and when it goes to sleep or wakes, that is no news.
                        tab.news |= !shown && !tab.asleep && tab.progress.is_none() && tab.title != title;
                        tab.title = title;
                    }
                    // One that closes loads an empty page last.
                    // Chromium says that a page loads when it is put to sleep: it does so only once it wakes.
                    EngineEvent::Progress(p) => tab.progress = p.filter(|_| !tab.leaving && !tab.asleep),
                    EngineEvent::Connection(c) => tab.connection = c,
                    // One that is on screen again meanwhile wakes at once (`settle`).
                    EngineEvent::Slept(None) => (tab.asleep, tab.progress) = (true, None),
                    // One that is on screen again meanwhile has never been away.
                    EngineEvent::Slept(kept) => {
                        if !shown {
                            (tab.asleep, tab.progress, tab.kept, tab.view) = (true, None, kept, None);
                            app.engines.send(view, Command::Close);
                        }
                    }
                    EngineEvent::Unused(key) => {
                        return self.handle(app, match key {
                            engine::PageKey::Print => Message::Print,
                            engine::PageKey::Save => Message::SavePage,
                        });
                    }
                    EngineEvent::Search(text) => {
                        let (url, private) = (app.settings.search.url(&text), tab.private);
                        return self.open_like(app, url, private, None);
                    }
                    EngineEvent::OpenPrivate(url) => return self.open_like(app, url, true, None),
                    EngineEvent::Source => return self.handle(app, Message::ViewSource),
                    EngineEvent::History { back, forward } => (tab.back, tab.forward) = (back, forward),
                    EngineEvent::Blocked(n) => {
                        if !tab.private {
                            places::blocked_more(if n > tab.blocked { n - tab.blocked } else { n });
                        }
                        tab.blocked = n;
                    }
                    EngineEvent::HideHere(place) => {
                        if tab.hide(&app.settings) {
                            app.engines.send(view, Command::Hide(engine::Hide::At(place)));
                        }
                    }
                    EngineEvent::Hiding { parts, wider } => {
                        // Not unless the user is at it.
                        if let Some(h) = &mut tab.hiding {
                            let mut all = h.before.clone();
                            all.extend(parts.into_iter().filter(|p| parts::is_one(p) && !h.before.contains(p)));
                            all.truncate(parts::MOST.max(h.before.len()));
                            (h.parts, h.wider) = (parts::count(&all[h.before.len()..]), wider);
                            let site = h.site.clone();
                            if all.is_empty() {
                                app.settings.hidden.remove(&site);
                            } else {
                                app.settings.hidden.insert(site, all);
                            }
                            app.save();
                        }
                    }
                    EngineEvent::HideOver => {
                        if tab.hiding.take().is_some() {
                            // Its page may still be there.
                            app.engines.send(view, Command::Hide(engine::Hide::Done));
                        }
                    }
                    EngineEvent::Find { matches, active } => {
                        if let Some(find) = &mut self.find {
                            (find.matches, find.active) = (matches, active);
                        }
                    }
                    EngineEvent::Menu { id, at, items } => {
                        let current = items.iter().position(|i| matches!(i, engine::MenuItem::Entry { chosen: true, .. }));
                        tab.menu = Some(PageMenu { id, at, items, current });
                    }
                    EngineEvent::Dialog { id, kind, message } => {
                        let (text, secret, field) = match &kind {
                            engine::DialogKind::Prompt(text) => (text.clone(), String::new(), Some(DIALOG)),
                            engine::DialogKind::Login { name: Some(name), password, .. } => (name.clone(), password.clone(), Some(DIALOG)),
                            engine::DialogKind::Login { .. } => (String::new(), String::new(), Some(DIALOG_SECRET)),
                            _ => (String::new(), String::new(), None),
                        };
                        if let engine::DialogKind::Login { .. } = kind {
                            // Asked again: what was typed before was wrong.
                            tab.save_login = None;
                        }
                        tab.dialog = Some(PageDialog { id, kind, message, text, secret, since: Instant::now(), link: None });
                        if tab.leaving {
                            let id = tab.id;
                            let at = self.tabs.iter().position(|t| t.id == id).unwrap_or(0);
                            if at != self.active {
                                self.select(app, at);
                            }
                        }
                        if let Some(field) = field {
                            return Task::batch([self.focus(field), self.select_all(field)]);
                        }
                    }
                    EngineEvent::Gone(id) => {
                        tab.menu.take_if(|m| m.id == id);
                        tab.dialog.take_if(|d| d.id == id);
                        tab.asks.retain(|a| a.id != id);
                    }
                    EngineEvent::NoHttps { url, left } => {
                        tab.shown = address::display(&url);
                        tab.held = Some(Held { url, left, barred: false });
                    }
                    EngineEvent::Barred(url) => tab.warn(url),
                    EngineEvent::Crashed(why) => {
                        (tab.menu, tab.dialog, tab.progress, tab.painted) = (None, None, None, None);
                        tab.asks.clear();
                        (tab.recording, tab.fetching, tab.hiding) = (false, false, None);
                        tab.crashed = Some(why);
                    }
                    EngineEvent::Restarted if tab.leaving => return self.page_closed(app, view),
                    EngineEvent::Restarted => {
                        app.engines.send(view, Command::Close);
                        // The one on screen wakes at once (`settle`), the others when they are looked at.
                        tab.forget_page();
                        (tab.asleep, tab.progress) = (true, None);
                        if shown && self.fullscreen {
                            return self.set_fullscreen(false);
                        }
                    }
                    EngineEvent::Closed => return self.page_closed(app, view),
                    EngineEvent::Ask(mut ask) => {
                        if ask.wishes.contains(&engine::Permission::Protected) {
                            let wanted = tab.protected.as_ref().filter(|(site, _)| tab.site().as_ref() == Some(site));
                            // The user has said yes before the tab came to this engine.
                            if wanted.is_some_and(|(_, given)| *given) {
                                tab.protected = None;
                                app.engines.send(view, Command::Answer(ask.id, engine::Answer::Allow));
                                return Task::none();
                            }
                            ask.quiet &= wanted.is_none() && !address::streams(&tab.url);
                        }
                        tab.asks.push(ask);
                    }
                    EngineEvent::AskOver(id) => {
                        tab.asks.retain(|a| a.id != id);
                        if id == engine::Ask::PROTECTED {
                            tab.declined = None;
                        }
                    }
                    EngineEvent::Protected { plays: true, .. } => {
                        #[cfg(target_os = "linux")]
                        if !std::mem::replace(&mut app.widevine_checked, true) && chromium::protected::module::is_old() {
                            app.engines.fetch_widevine();
                        }
                    }
                    EngineEvent::Protected { clicked, allowed, .. } => tab.wants_protected(clicked, allowed, app.settings.clear_on_exit),
                    EngineEvent::Recording(on) => tab.recording = on,
                    EngineEvent::Fetching(on) => tab.fetching = on,
                    EngineEvent::Permissions(list) => tab.permissions = list,
                    EngineEvent::Widevine(_) | EngineEvent::Rested(_) | EngineEvent::Download(_) | EngineEvent::OpenedAgain(_) | EngineEvent::Extensions(..) | EngineEvent::Opened { .. } | EngineEvent::Rules | EngineEvent::Stuck | EngineEvent::WouldAsk(_) | EngineEvent::NewWindow(_) => {}
                    #[cfg(target_os = "macos")]
                    EngineEvent::Quit => {}
                    #[cfg(not(target_os = "linux"))]
                    EngineEvent::Layer(_) => {}
                    #[cfg(windows)]
                    EngineEvent::Ended { .. } => {}
                    EngineEvent::NothingToShow => {
                        let id = tab.id;
                        return self.drop_empty(app, id);
                    }
                    EngineEvent::Outside { site, url, clicked } => {
                        let Some(scheme) = outside::scheme(&url) else { return Task::none() };
                        let mut id = tab.id;
                        // Without a click, a page may ask only once.
                        if tab.dialog.is_some() || (tab.outside && !clicked) {
                            return Task::none();
                        }
                        // A tab made just for the link: it is asked about in the one it was opened from, which is the one before.
                        let mut back = Task::none();
                        let at = self.tabs.iter().position(|t| t.id == id).unwrap_or(0);
                        if at > 0 && (outside::scheme(&self.tabs[at].url).is_some() || matches!(self.tabs[at].url.as_str(), "" | "about:blank")) {
                            id = self.tabs[at - 1].id;
                            back = self.handle(app, Message::Engine(view, EngineEvent::NothingToShow));
                        }
                        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                            tab.outside = true;
                        }
                        let (to, from) = iced::futures::channel::oneshot::channel();
                        std::thread::spawn(move || to.send(outside::question(&site, &scheme)));
                        let ask = Task::future(from).then(move |q| q.map_or(Task::none(), |(title, open)| Task::done(Message::Outside { tab: id, url: url.clone(), title, open, clicked })));
                        return Task::batch([back, ask]);
                    }
                    EngineEvent::NewTab { url, behind } => {
                        let id = tab.id;
                        let from = self.tabs.iter().position(|t| t.id == id).unwrap_or(self.active);
                        if behind || from != self.active {
                            self.open_behind(app, from, url);
                        } else {
                            let page = self.tabs[from].url.clone();
                            let task = self.open_like(app, url, self.tabs[from].private, self.tabs[from].picked);
                            self.tab_mut().by = Some((view, page, Instant::now()));
                            return task;
                        }
                    }
                    EngineEvent::Painted(w, h) => tab.painted = Some((w, h)),
                    // As a press on the page does where the UI sees it (`Message::Page`).
                    EngineEvent::Pressed => {
                        self.popup = None;
                        (self.tab_mut().login_menu, self.tab_mut().by) = (None, None);
                        self.editing = None;
                        self.address_pending = None;
                        self.page_focused = true;
                        // No field of ours keeps a caret.
                        return self.focus("page");
                    }
                    EngineEvent::Chord(key, modifiers) => {
                        if let Some(shortcut) = shortcut_for(&key, modifiers) {
                            #[cfg(not(target_os = "linux"))]
                            if let Some(c) = chromium::get() {
                                c.keys_to_ui(self.id);
                            }
                            #[cfg(windows)]
                            (self.chorded = true);
                            return self.handle(app, Message::Shortcut(shortcut));
                        }
                    }
                    EngineEvent::ExtensionButton(button) => drop(tab.buttons.insert(button.id.clone(), button)),
                    EngineEvent::Activate => {
                        let id = tab.id;
                        if let Some(at) = self.tabs.iter().position(|t| t.id == id).filter(|at| *at != self.active) {
                            self.select(app, at);
                        }
                    }
                    EngineEvent::PopupOpened(id) => tab.popups.push(id),
                    EngineEvent::PopupClosed(id) => tab.popups.retain(|p| *p != id),
                    EngineEvent::Cursor(cursor) => tab.cursor = cursor,
                }
            }
            Message::Opened => {
                let id = self.id;
                // On the main thread, where the window's handles are valid.
                let attach = window::run(id, move |w| {
                    if let Some(c) = chromium::get() {
                        c.attach(id, w);
                    }
                });
                let search = if self.tab().page == Page::NewTab { self.focus(NEW_TAB_SEARCH) } else { Task::none() };
                // Only on Linux the scale of a new window comes by itself.
                #[cfg(not(target_os = "linux"))]
                return Task::batch([attach.discard(), search, window::scale_factor(id).map(Message::Scale)]);
                #[cfg(target_os = "linux")]
                return Task::batch([attach.discard(), search]);
            }
            Message::Scale(scale) => {
                self.scale = scale;
                #[cfg(target_os = "linux")]
                if let Some(c) = chromium::get() {
                    c.scale(self.id, scale);
                }
                // The page was placed and sized in pixels of the old scale.
                #[cfg(not(target_os = "linux"))]
                if self.page_size.0 > 0.0 {
                    if let Some(c) = chromium::get() {
                        c.place(self.id, (self.page_at.0 * scale).round() as i32, (self.page_at.1 * scale).round() as i32);
                    }
                    let [width, height] = [self.page_size.0, self.page_size.1].map(|v| (v * scale).round() as u32);
                    self.send_active(app, Command::Resize { width, height });
                }
            }
            Message::WindowSize(size) => {
                self.size = size;
                #[cfg(not(target_os = "macos"))]
                return window::is_maximized(self.id).map(Message::Maximized);
            }
            #[cfg(not(target_os = "macos"))]
            Message::Maximized(maximized) => self.maximized = maximized,
            Message::Shortcut(s) => return self.shortcut(app, s),
            Message::Unclaimed { code: Some(code), .. } if self.tab().menu.is_some() => return self.menu_key(app, code),
            Message::Unclaimed { code: Some(28 | 96), .. } if self.tab().dialog.is_some() => {
                let id = self.tab().dialog.as_ref().unwrap().id;
                return self.handle(app, Message::DialogDone(id, true));
            }
            // Tab.
            Message::Unclaimed { code: Some(15), .. } if matches!(self.tab().dialog, Some(PageDialog { kind: engine::DialogKind::Login { name: Some(_), .. }, .. })) => {
                return self.here(focusable::focus_next());
            }
            Message::Unclaimed { .. } if self.tab().dialog.is_some() => {}
            Message::Unclaimed { code: Some(c @ (103 | 108)), .. } if self.editing.is_some() && !self.offers.is_empty() => {
                return self.handle(app, Message::OfferMove(c == 108));
            }
            Message::Unclaimed { code: Some(code), repeat, .. } if self.page_focused && self.tab().page == Page::Web => {
                let key = engine::Input::Key { code, pressed: true };
                // The engine repeats held keys itself.
                if !repeat {
                    self.page_input(app, key);
                }
            }
            Message::Unclaimed { text: None, .. } => {}
            Message::Unclaimed { text: Some(text), .. } => {
                if let Some(typed) = self.address_pending {
                    let field = self.editing.get_or_insert_with(String::new);
                    if !typed {
                        field.clear(); // Ctrl+L selected the address: the first key replaces it
                    }
                    field.push_str(&text);
                    self.address_pending = Some(true);
                    return Task::batch([self.focus(ADDRESS), self.cursor_to_end(ADDRESS)]);
                }
                // Keys typed before a field that is about to be focused has the focus (right
                // after Ctrl+T or Ctrl+F) are not lost; on a new tab page typing anywhere searches.
                if let Some(find) = &mut self.find {
                    find.query.push_str(&text);
                    let query = find.query.clone();
                    self.send_active(app, Command::Find { query, forward: true });
                    return Task::batch([self.focus(FIND), self.cursor_to_end(FIND)]);
                }
                if self.tab().page == Page::NewTab {
                    self.editing.get_or_insert_with(String::new).push_str(&text);
                    return Task::batch([
                        self.focus(NEW_TAB_SEARCH),
                        self.cursor_to_end(NEW_TAB_SEARCH),
                    ]);
                }
            }

            Message::NewTab { private } => return self.new_tab(app, private, None),
            // The page is a window of its own there, and keeps the keyboard when ours is pressed. Nor may it get the keys
            // the field leaves alone: with the Ctrl of Ctrl+V the keyboard would be the page's again.
            #[cfg(windows)]
            Message::FieldPressed => {
                self.unfocus_page();
                if let Some(c) = chromium::get() {
                    c.keys_to_ui(self.id);
                }
            }
            // `fresh`: the field did not have the keyboard.
            Message::FieldMenu(menu, fresh) => {
                let name = menu.field;
                self.field_menu = Some(menu);
                if fresh {
                    return self.here(field::Take(name));
                }
            }
            Message::FieldAct(act) => {
                if let Some(menu) = self.field_menu.take() {
                    field::ask(self.id, &menu, act);
                }
            }
            Message::CloseFieldMenu => self.field_menu = None,
            Message::PasteAndGo => {
                self.field_menu = None;
                return iced::clipboard::read_text().map(|text| Message::GoTo(text.map(|t| t.lines().collect()).unwrap_or_default()));
            }
            Message::GoTo(text) => {
                if !text.trim().is_empty() {
                    (self.offers, self.offer) = (vec![], None);
                    self.editing = Some(text);
                    return self.handle(app, Message::AddressSubmitted);
                }
            }
            Message::TabMenu(id) => self.tab_menu = Some(TabMenu { id, at: direct::pointer_place(self.id) }),
            Message::TabPress(id) => {
                self.tab_menu = None;
                if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                    self.select(app, i);
                }
                return self.handle(app, Message::TabDragStart(id));
            }
            Message::TabAction(id, action) => {
                self.tab_menu = None;
                let Some(i) = self.tabs.iter().position(|t| t.id == id) else { return Task::none() };
                match action {
                    TabAction::Reload => {
                        let tab = &mut self.tabs[i];
                        if std::mem::take(&mut tab.asleep) && tab.view.is_none() {
                            let (url, engine) = (tab.url.clone(), tab.engine);
                            self.load_now(app, i, url, engine);
                        } else if let Some(view) = tab.view {
                            app.engines.send(view, Command::Reload);
                        }
                    }
                    TabAction::Duplicate => {
                        let (url, private, engine) = (self.tabs[i].url.clone(), self.tabs[i].private, self.tabs[i].engine);
                        if self.tabs[i].page == Page::Web {
                            self.select(app, i);
                            return self.open_like(app, url, private, Some(engine));
                        }
                    }
                    TabAction::Pin => {
                        let mut tab = self.tabs.remove(i);
                        tab.pinned = !tab.pinned;
                        let at = self.tabs.iter().take_while(|t| t.pinned).count();
                        let active = self.tab_id_at(i, self.active);
                        self.tabs.insert(at, tab);
                        self.active = active.and_then(|a| self.tabs.iter().position(|t| t.id == a)).unwrap_or(at);
                    }
                    TabAction::Mute => {
                        let tab = &mut self.tabs[i];
                        tab.muted = !tab.muted;
                        let (view, muted) = (tab.view, tab.muted);
                        if let Some(view) = view {
                            app.engines.send(view, Command::Mute(muted));
                        }
                    }
                    TabAction::CloseOthers => {
                        let others: Vec<TabId> = self.tabs.iter().filter(|t| t.id != id && !t.pinned).map(|t| t.id).collect();
                        let tasks: Vec<_> = others.into_iter().map(|o| self.close_tab(app, o)).collect();
                        return Task::batch(tasks);
                    }
                    TabAction::CloseRight => {
                        let right: Vec<TabId> = self.tabs[i + 1..].iter().map(|t| t.id).collect();
                        let tasks: Vec<_> = right.into_iter().map(|o| self.close_tab(app, o)).collect();
                        return Task::batch(tasks);
                    }
                    TabAction::Close => return self.close_tab(app, id),
                    // The App's.
                    TabAction::NewWindow => {}
                }
            }
            Message::TabDragStart(id) => {
                self.dragging = Some(id);
                direct::DRAGGING.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            Message::TabDragTo(x, y) => {
                let Some(id) = self.dragging else { return Task::none() };
                let Some(from) = self.tabs.iter().position(|t| t.id == id) else { return Task::none() };
                let at = if app.settings.side_tabs { ((y - self.top - 6.0) / 36.0).max(0.0) as usize } else { ((x - 8.0) / (self.tab_width.get() + 2.0)) as usize };
                // Pinned tabs stay among themselves.
                let pinned = self.tabs.iter().filter(|t| t.pinned).count();
                let range = if self.tabs[from].pinned { 0..pinned } else { pinned..self.tabs.len() };
                let to = at.clamp(range.start, range.end.saturating_sub(1));
                if to != from {
                    let active = self.tabs[self.active].id;
                    let tab = self.tabs.remove(from);
                    self.tabs.insert(to, tab);
                    self.active = self.tabs.iter().position(|t| t.id == active).unwrap_or(0);
                }
            }
            Message::TabDragEnd => {
                direct::DRAGGING.store(false, std::sync::atomic::Ordering::Relaxed);
                // Let go well outside the window: the tab goes on in a window of its own.
                let (at, out) = (direct::pointer_place(self.id), 40.0);
                let away = at.x < -out || at.y < -out || at.x > self.size.width + out || at.y > self.size.height + out;
                if let Some(id) = self.dragging.take().filter(|_| away && self.tabs.len() > 1) {
                    return Task::done(Message::TabAction(id, TabAction::NewWindow));
                }
            }
            Message::ToggleFullscreen => {
                let on = !self.fullscreen;
                if !on && let Some(view) = self.tab().view {
                    app.engines.send(view, Command::ExitFullscreen);
                }
                return self.set_fullscreen(on);
            }
            Message::ViewSource => {
                let tab = self.tab();
                if tab.page == Page::Web && tab.engine == EngineKind::Chromium && !tab.url.starts_with("view-source:") {
                    let (url, private) = (format!("view-source:{}", tab.url), tab.private);
                    return self.open_like(app, url, private, Some(EngineKind::Chromium));
                }
            }
            Message::MakeDefault => {
                self.default_note = Some(match desktop_file::make_default() {
                    Ok(()) => "This is your default browser now.".into(),
                    Err(e) => format!("Could not make it the default browser: {e}"),
                });
            }
            Message::SelectTab(id) => {
                if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                    self.select(app, i);
                }
            }
            Message::CloseTab(id) => return self.close_tab(app, id),
            Message::ReopenTab => {
                // A closed window is the App's.
                if let Some(Closed::Tab(url, engine)) = app.closed.pop() {
                    return self.open_like(app, url, false, Some(engine));
                }
            }

            Message::AddressEdited(text) => {
                self.unfocus_page();
                self.address_pending = None;
                let longer = self.editing.as_ref().is_some_and(|old| text.len() > old.len() && text.starts_with(old.as_str()));
                self.editing = Some(text.clone());
                self.offer_for(&text, longer);
                return self.ask_engine(app, text);
            }
            Message::Suggested(query, list) => {
                if self.editing.as_deref() == Some(query.as_str()) {
                    self.suggested = (query.clone(), list);
                    let longer = self.offer.is_some();
                    self.offer_for(&query, longer);
                }
            }
            Message::OfferMove(down) => {
                let n = self.offers.len();
                self.offer = match (self.offer, down) {
                    (None, true) => Some(0),
                    (Some(i), true) => Some((i + 1).min(n - 1)),
                    (Some(0), false) | (None, false) => None,
                    (Some(i), false) => Some(i - 1),
                };
            }
            Message::TakeOffer(i) => {
                self.offer = Some(i);
                return self.handle(app, Message::AddressSubmitted);
            }
            Message::Bookmarks(act) => return self.bookmark(app, act),
            Message::PlacesQuery(q) => (self.places_query, self.history_sure) = (q, false),
            Message::ChooseList(id, on) => {
                app.settings.filter_lists.insert(id.to_owned(), on);
                app.save();
            }
            Message::FilterEdited(text) => self.filter_typed = text,
            Message::OwnPicture(Some(path)) => {
                app.settings.start_own = path;
                app.settings.start_picture = settings::StartPicture::Own;
                app.save();
            }
            Message::OwnPicture(None) => {}
            Message::NextPicture => {
                app.settings.start_next += 1;
                app.save();
                return self.focus(NEW_TAB_SEARCH);
            }
            Message::HideTop(host) => places::hide_top(&host),
            Message::AddFilter => {
                let typed = std::mem::take(&mut self.filter_typed).trim().to_owned();
                let to = if typed.starts_with("https://") { &mut app.settings.own_lists } else { &mut app.settings.own_rules };
                // "http://" would let others on the network write the rules; "!" begins a remark.
                if !typed.is_empty() && !typed.starts_with("http://") && !typed.starts_with('!') && !to.contains(&typed) {
                    to.push(typed);
                    app.save();
                }
            }
            Message::ForgetFilter(filter) => {
                app.settings.own_lists.retain(|f| *f != filter);
                app.settings.own_rules.retain(|f| *f != filter);
                app.save();
            }
            Message::ForgetVisit(url) => places::forget(&url),
            // On all computers there is no way back.
            Message::ForgetHistory if !self.history_sure && sync::shares_history() => self.history_sure = true,
            Message::ForgetHistory => {
                self.history_sure = false;
                places::forget_history(true);
            }
            Message::AddressSubmitted => {
                self.address_pending = None;
                let offer = self.offer.and_then(|i| self.offers.get(i).cloned());
                (self.offers, self.offer) = (vec![], None);
                let text = self.editing.take().unwrap_or_else(|| self.tab().url.clone());
                if let Some(Offer::Tab(id, ..)) = offer {
                    return self.handle(app, Message::SelectTab(id));
                }
                let text = match offer {
                    Some(Offer::Place(p)) => p.url,
                    Some(Offer::Search(q)) => app.settings.search.url(&q),
                    _ => text,
                };
                let url = address::resolve(&text, app.settings.search);
                if !url.is_empty() {
                    return self.navigate(app, url);
                }
            }
            Message::Navigate(url) => return self.navigate(app, url),
            Message::Back if self.tab().held.is_some() => return self.handle(app, Message::OpenHeld(false)),
            Message::Back => self.send_active(app, Command::Back),
            Message::Forward => {
                self.tab_mut().held = None;
                self.send_active(app, Command::Forward);
            }
            Message::Reload if self.tab().held.is_some() => {
                let url = self.tab().held.as_ref().map(|h| h.url.clone()).unwrap_or_default();
                return self.navigate(app, url);
            }
            Message::Reload if self.tab().crashed.is_some() => {
                let url = self.tab().url.clone();
                return self.navigate(app, url);
            }
            Message::Reload => self.send_active(app, Command::Reload),
            Message::ReloadFresh => self.send_active(app, Command::ReloadFresh),
            Message::Stop => self.send_active(app, Command::Stop),
            Message::Print | Message::SavePage | Message::DevTools => {
                self.popup = None;
                let engine = self.tab().engine;
                let (can, command) = match message {
                    Message::Print => (engine.prints(), Command::Print),
                    Message::SavePage => (engine.saves(), Command::Save),
                    _ => (engine.has_tools(), Command::DevTools),
                };
                if self.tab().page == Page::Web && can {
                    self.send_active(app, command);
                }
            }
            Message::CertificateDetails => self.certificate_details ^= true,

            Message::Page(input) => {
                if let engine::Input::MouseButton { pressed: true, .. } = input {
                    self.popup = None;
                    (self.tab_menu, self.field_menu) = (None, None);
                    (self.tab_mut().login_menu, self.tab_mut().by) = (None, None);
                    self.editing = None;
                    self.address_pending = None;
                    let entered = !std::mem::replace(&mut self.page_focused, true);
                    // Shift, Ctrl and the like went down while the page did not have the keyboard: with this click
                    // they count (a link opens in a window, a tab ...).
                    if entered {
                        self.lend_modifiers();
                    }
                }
                self.page_input(app, input);
            }
            Message::KeyReleased(code) => self.page_input(app, engine::Input::Key { code, pressed: false }),
            Message::ModifiersChanged => direct::return_modifiers(),
            Message::WindowFocus(true) => {}
            Message::WindowFocus(false) => direct::release_all(),
            // Closes the page's menus; a press on the page is the engine's to judge.
            Message::ControlsPressed => {
                // On Windows the page's popups are windows of its own, of which only extensions' do not close by themselves.
                if cfg!(windows) || !self.tab().popups.is_empty() {
                    self.send_active(app, Command::DismissPopups);
                }
            }
            Message::PagePlace(view, size) => {
                direct::page_corner(self.id, size.x as f32, size.y as f32);
                self.top = size.y as f32;
                self.page_size = (size.width as f32, size.height as f32);
                #[cfg(not(target_os = "linux"))]
                {
                    self.page_at = (size.x as f32, size.y as f32);
                }
                if let Some(c) = chromium::get() {
                    let [x, y] = [size.x, size.y].map(|v| (v as f32 * self.page_scale()).round() as i32);
                    c.place(self.id, x, y);
                }
                let scale = self.page_scale();
                app.engines.send(view, Command::Resize {
                    width: (size.width as f32 * scale).round() as u32,
                    height: (size.height as f32 * scale).round() as u32,
                });
            }
            Message::ZoomBy(step) => {
                let tab = self.tab_mut();
                tab.zoom = ((tab.zoom + step) * 10.0).round().clamp(3.0, 30.0) / 10.0;
                let zoom = tab.zoom;
                self.keep_zoom(app, zoom);
                self.send_active(app, Command::Zoom(zoom));
            }
            Message::ZoomReset => {
                self.tab_mut().zoom = 1.0;
                self.keep_zoom(app, 1.0);
                self.send_active(app, Command::Zoom(1.0));
            }

            Message::Toggle(popup) => {
                self.popup = if self.popup == Some(popup) { None } else { Some(popup) };
                app.quit_asked = false;
                // The menu says it, too, and in the same place.
                self.update_open &= popup != Popup::Menu;
                if popup == Popup::Downloads {
                    app.downloads_news = false;
                }
            }
            Message::ClosePopup => {
                self.popup = None;
                (self.tab_menu, self.field_menu) = (None, None);
                app.quit_asked = false;
            }
            Message::UseEngine(engine) => {
                // Same page, other engine: the old view goes, a new one loads the address.
                self.popup = None;
                let tab = self.tab_mut();
                tab.picked = Some(engine);
                if tab.engine != engine && tab.page == Page::Web {
                    let url = tab.url.clone();
                    // A remembered choice follows the user's new pick.
                    if let Some(site) = self.tab().site()
                        && app.settings.site_engines.contains_key(&site)
                    {
                        app.settings.site_engines.insert(site, engine);
                        app.save();
                    }
                    self.load(app, self.active, url, engine);
                }
            }
            Message::RememberEngine(remember) => {
                if let Some(site) = self.tab().site() {
                    if remember {
                        app.settings.site_engines.insert(site, self.tab().engine);
                    } else {
                        app.settings.site_engines.remove(&site);
                    }
                    app.save();
                }
            }
            Message::AllowTrackers(allow) => {
                if let Some(site) = self.tab().site() {
                    toggle_site(&mut app.settings.trackers_allowed, site, allow);
                    app.save();
                    self.send_active(app, Command::Reload);
                }
            }

            Message::AllowFingerprinting(allow) => {
                if let Some(site) = self.tab().site() {
                    toggle_site(&mut app.settings.fingerprinting_allowed, site, allow);
                    app.save();
                    self.send_active(app, Command::Reload);
                }
            }
            Message::Hide(step) => {
                self.popup = None;
                let tab = self.tab_mut();
                let on = match step {
                    engine::Hide::Choose | engine::Hide::At(_) => tab.hide(&app.settings),
                    engine::Hide::Done => tab.hiding.take().is_some(),
                    engine::Hide::Wider | engine::Hide::Back => tab.hiding.is_some(),
                };
                if on {
                    self.send_active(app, Command::Hide(step));
                }
            }
            Message::RestartEngine | Message::WaitForEngine => {
                if let Some(view) = self.tab().view {
                    match message {
                        Message::RestartEngine => app.engines.restart(view),
                        _ => app.engines.wait_for(view),
                    }
                }
            }
            Message::ShowHidden(site) => {
                app.settings.hidden.remove(&site);
                app.save();
                if self.tab().site() == Some(site) {
                    self.popup = None;
                    self.send_active(app, Command::Reload);
                }
            }
            Message::OpenPopup(url) => {
                chromium::privacy::open_anyway(&url);
                app.configure_engines();
                let tab = self.tab_mut();
                tab.turned_away.retain(|u| *u != url);
                let (private, picked) = (tab.private, tab.picked);
                self.popup = None;
                return self.open_like(app, url, private, picked);
            }
            Message::OpenHeld(yes) => {
                let tab = self.tab_mut();
                if let Some(Held { url, left, barred }) = tab.held.take() {
                    if yes {
                        let engine = tab.engine;
                        if barred {
                            chromium::privacy::open_anyway(&url);
                            app.configure_engines();
                        } else {
                            chromium::privacy::allow_plain(&url);
                        }
                        self.load(app, self.active, url, engine);
                    } else if barred && let Some(there) = tab.there.clone() {
                        (tab.shown, tab.url) = (address::display(&there), there);
                    } else if barred && tab.url != url {
                        let (url, engine) = (tab.url.clone(), tab.engine);
                        self.load(app, self.active, url, engine);
                    } else if barred {
                        let id = tab.id;
                        return self.drop_empty(app, id);
                    } else if !left {
                        self.send_active(app, Command::Stay);
                    } else if tab.back {
                        self.send_active(app, Command::Back);
                    } else {
                        let id = tab.id;
                        return self.close_tab(app, id);
                    }
                }
            }
            Message::MenuPick(id, item) => {
                self.tab_mut().menu.take_if(|m| m.id == id);
                self.send_active(app, Command::Pick(id, item));
            }
            Message::DialogText(text) => {
                if let Some(d) = &mut self.tab_mut().dialog {
                    d.text = text;
                }
            }
            Message::DialogSecret(secret) => {
                if let Some(d) = &mut self.tab_mut().dialog {
                    d.secret = secret;
                }
            }
            Message::Outside { tab, url, title, open, clicked } => {
                // Nothing opens it: worth a word only if the user wanted it.
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab && t.dialog.is_none()).filter(|_| open.is_some() || clicked) {
                    let kind = engine::DialogKind::Question { title, yes: open.unwrap_or("OK").into(), no: if open.is_some() { "Cancel".into() } else { String::new() } };
                    let message = url.chars().take(500).collect();
                    tab.dialog = Some(PageDialog { id: outside::number(), kind, message, text: String::new(), secret: String::new(), since: Instant::now(), link: Some(url) });
                }
            }
            Message::DialogField(secret) => {
                let field = if secret { DIALOG_SECRET } else { DIALOG };
                return Task::batch([self.focus(field), self.select_all(field)]);
            }
            Message::DialogDone(id, ok) => {
                let tab = self.tab_mut();
                // An Enter meant for the page must not agree to what has just come up.
                if ok && tab.dialog.as_ref().is_some_and(|d| d.id == id && matches!(d.kind, engine::DialogKind::Question { .. }) && d.since.elapsed().as_millis() < 500) {
                    return Task::none();
                }
                if let Some(d) = tab.dialog.take_if(|d| d.id == id) {
                    if let Some(link) = &d.link {
                        // With nothing to refuse, it only told that no program opens it.
                        if ok && matches!(&d.kind, engine::DialogKind::Question { no, .. } if !no.is_empty()) {
                            downloads::open(std::path::Path::new(link));
                        }
                        return Task::none();
                    }
                    let leaving = tab.leaving;
                    if leaving {
                        (tab.leaving, tab.agreed) = (ok, ok);
                        tab.then.take_if(|_| !ok);
                    }
                    if let engine::DialogKind::Login { origin, name, .. } = &d.kind
                        && ok
                    {
                        let origin = passwords::origin(origin).filter(|_| name.is_some() && !tab.private);
                        let update = origin.as_ref().and_then(|o| passwords::news(o, &d.text, &d.secret));
                        if let (Some(origin), Some(update)) = (origin, update) {
                            tab.save_login = Some(SaveLogin { origin, username: d.text.clone(), password: d.secret.clone(), update });
                        }
                        self.send_active(app, Command::Reply(id, Some(format!("{}\n{}", d.text, d.secret))));
                        return Task::none();
                    }
                    self.send_active(app, Command::Reply(id, ok.then_some(d.text)));
                    let closing = self.quitting.is_some();
                    if leaving && !ok {
                        self.stay(app);
                    }
                    // Another one that waits, from closing several tabs at once.
                    if leaving && let Some(next) = self.asked() {
                        self.select(app, next);
                    }
                    if leaving && !ok && closing {
                        return Task::done(Message::Stayed);
                    }
                }
            }
            Message::Answer(id, answer) => {
                if self.asking.is_some_and(|(shown, since)| shown == id && since.elapsed().as_millis() >= 500) {
                    if id == engine::Ask::PROTECTED {
                        return self.protected_answer(app, answer);
                    }
                    self.tab_mut().asks.retain(|a| a.id != id);
                    self.send_active(app, Command::Answer(id, answer));
                }
            }
            Message::AlwaysGecko(on) => self.tab_mut().always_gecko = on,
            Message::ShowQuestion => self.tab_mut().asks.iter_mut().for_each(|a| a.quiet = false),
            Message::ForgetPermission(permission) => self.send_active(app, Command::ForgetPermission(permission)),

            Message::OpenDownload(id) => {
                if let Some(d) = app.downloads.iter_mut().find(|d| d.id == id) {
                    if d.path.exists() {
                        downloads::open(&d.path);
                        self.popup = None;
                    } else {
                        d.state = downloads::State::Failed("the file is no longer there".into());
                    }
                }
            }
            Message::ShowDownload(id) => {
                if let Some(folder) = app.downloads.iter().find(|d| d.id == id).and_then(|d| d.path.parent()) {
                    downloads::open(folder);
                    self.popup = None;
                }
            }
            Message::CancelDownload(id) => app.engines.cancel_download(id),
            Message::ClearDownloads => app.downloads.retain(|d| d.state == downloads::State::Running),

            Message::FindOpen => {
                if self.tab().page == Page::Web && self.tab().engine.finds() {
                    self.unfocus_page();
                    self.find.get_or_insert(Find { query: String::new(), matches: 0, active: 0 });
                    return Task::batch([self.focus(FIND), self.select_all(FIND)]);
                }
            }
            Message::FindEdited(query) => {
                if let Some(find) = &mut self.find {
                    find.query = query.clone();
                    self.send_active(app, Command::Find { query, forward: true });
                }
            }
            Message::FindNext(forward) => {
                if let Some(find) = &self.find {
                    self.send_active(app, Command::Find { query: find.query.clone(), forward });
                }
            }
            Message::FindClose => {
                self.find = None;
                self.send_active(app, Command::StopFind);
            }

            Message::PickLogin(name) => {
                self.tab_mut().login_menu = None;
                self.send_active(app, Command::FillLogin(name));
            }
            Message::SaveLogin(answer) => {
                if let Some(s) = self.tab_mut().save_login.take() {
                    match answer {
                        Some(true) => passwords::keep(s.origin, s.username, s.password),
                        Some(false) => {}
                        None => passwords::never(s.origin),
                    }
                }
            }
            Message::Sync(act) => return self.sync_act(app, act),
            Message::PasswordsQuery(q) => self.passwords_query = q,
            Message::ShowPassword(origin, name) => {
                let pair = (origin, name);
                self.password_shown = if self.password_shown.as_ref() == Some(&pair) { None } else { Some(pair) };
            }
            Message::CopyPassword(origin, name) => {
                if let Some(l) = passwords::all().into_iter().find(|l| l.origin == origin && l.username == name) {
                    return iced::clipboard::write(l.password).discard();
                }
            }
            Message::ForgetPassword(origin, name) => passwords::forget(&origin, &name),
            Message::PressExtension(id) => {
                self.popup = None;
                self.send_active(app, Command::Extension(id));
            }
            Message::ManageExtension(id, what) => {
                (self.popup, self.removing) = (None, None);
                app.engines.manage(id, what);
            }
            Message::RemoveExtension(id) => self.removing = id,
            Message::PinExtension(id, pin) => {
                toggle_site(&mut app.settings.unpinned, id, !pin);
                app.save();
            }
            Message::OpenRelease(url) => {
                self.popup = None;
                // Its file: the list of downloads goes on from here.
                self.update_open &= app.update.as_ref().is_none_or(|u| u.file.as_ref() != Some(&url));
                return self.open_like(app, url, false, None);
            }
            Message::PutOffUpdate => {
                self.update_open = false;
                app.stop_update();
                if let Some(update) = app.update.take() {
                    updates::put_off(&update.version);
                }
            }
            Message::ShowUpdate(on) => {
                self.popup = None;
                (self.update_open, self.update_copied) = (on, false);
            }
            Message::CopyUpdateCommand(command) => {
                self.update_copied = true;
                return iced::clipboard::write(command.to_owned()).discard();
            }
            Message::StopUpdate => app.stop_update(),
            Message::OpenNew(url) => return self.handle(app, Message::OpenIn(EngineKind::Chromium, url)),
            Message::OpenIn(engine, url) => {
                self.popup = None;
                if let Some(i) = self.tabs.iter().position(|t| t.page == Page::Web && t.url == url && t.engine == engine) {
                    self.select(app, i);
                } else {
                    return self.open_like(app, url.into(), false, Some(engine));
                }
            }

            Message::OpenSettings(category) => {
                if category == Category::Extensions {
                    // Only a running Chromium says which it has.
                    chromium::need();
                }
                self.popup = None;
                // Each category starts without a search, and with no password shown.
                (self.places_query, self.history_sure, self.passwords_query, self.password_shown) = (String::new(), false, String::new(), None);
                self.removing = None;
                // Only the engine knows which it has.
                if category == Category::Extensions && EngineKind::Gecko.available() {
                    app.engines.manage(String::new(), remote::protocol::Manage::List);
                }
                self.sync_opened();
                let searched = !std::mem::take(&mut self.settings_query).is_empty();
                let top = self.settings_top();
                if let Some(i) = self.tabs.iter().position(|t| matches!(t.page, Page::Settings(_))) {
                    self.select(app, i);
                    let tab = self.tab_mut();
                    if searched || tab.page != Page::Settings(category) {
                        tab.page = Page::Settings(category);
                        self.settings_switched = Some(Instant::now());
                    }
                    return top;
                }
                let task = self.new_tab(app, false, None);
                self.tab_mut().page = Page::Settings(category);
                let (done, found) = iced::futures::channel::oneshot::channel();
                std::thread::spawn(move || drop(done.send(import::found())));
                return Task::batch([task.discard(), Task::perform(found, |found| Message::ImportsFound(found.unwrap_or_default()))]);
            }
            Message::SettingsQuery(query) => {
                self.settings_query = query;
                return self.settings_top();
            }
            Message::ImportsFound(found) => {
                let mut before = std::mem::take(&mut app.imports);
                let import = |profile: import::Profile| {
                    let state = before.iter().position(|i| i.profile.id == profile.id).map_or(ImportState::Ready, |at| before.swap_remove(at).state);
                    Import { profile, state }
                };
                app.imports = found.into_iter().map(import).collect();
            }
            Message::Import(id) => {
                let Some(import) = app.imports.iter_mut().find(|i| i.profile.id == id) else { return Task::none() };
                import.state = ImportState::Running;
                let profile = import.profile.clone();
                let (done, came) = iced::futures::channel::oneshot::channel();
                std::thread::spawn(move || drop(done.send(import::run(&profile))));
                return Task::perform(came, move |came| Message::Imported(id.clone(), came.unwrap_or_else(|_| "Importing failed.".into())));
            }
            Message::Imported(id, came) => {
                if let Some(import) = app.imports.iter_mut().find(|i| i.profile.id == id) {
                    import.state = ImportState::Done(came);
                }
            }
            Message::Set(change) => {
                let s = &mut app.settings;
                match change {
                    SettingChange::DefaultEngine(e) => s.default_engine = e,
                    SettingChange::SiteEngine(site, e) => {
                        s.site_engines.insert(site, e);
                    }
                    SettingChange::Search(e) => s.search = e,
                    SettingChange::BlockTrackers(on) => s.block_trackers = on,
                    SettingChange::ForeignCookies(on) => s.block_foreign_cookies = on,
                    SettingChange::HttpsOnly(on) => s.https_only = on,
                    SettingChange::ResistFingerprinting(on) => s.resist_fingerprinting = on,
                    SettingChange::Drm(ask) => s.drm = if ask { Drm::Ask } else { Drm::Never },
                    SettingChange::ClearOnExit(on) => s.clear_on_exit = on,
                    SettingChange::Theme(t) => s.theme = t,
                    SettingChange::WebsiteTheme(t) => s.website_theme = t,
                    SettingChange::Compact(on) => s.compact = on,
                    SettingChange::Animations(on) => s.animations = on,
                    SettingChange::Glass(settings::GlassChoice(kind)) => {
                        s.glass = kind.is_some();
                        s.glass_kind = kind.unwrap_or(s.glass_kind);
                    }
                    SettingChange::SideTabs(on) => s.side_tabs = on,
                    SettingChange::SideRest(rest) => (s.side_slim, s.side_hidden) = (rest != settings::SideRest::Open, rest == settings::SideRest::Hidden),
                    SettingChange::SearchSuggestions(on) => s.search_suggestions = on,
                    SettingChange::RestoreTabs(on) => s.restore_tabs = on,
                    SettingChange::SleepAfter(minutes) => s.sleep_after = minutes,
                    SettingChange::CheckUpdates(on) => {
                        s.check_updates = on;
                        // Off: no word of it any more, either.
                        app.update = app.update.take().filter(|_| on);
                        if !on {
                            app.stop_update();
                        }
                    }
                    SettingChange::StartPicture(settings::StartPicture::Own) => {
                        let wanted = pick::Wanted { kind: pick::Kind::File, title: "Picture for the start page".into(), name: String::new(), accept: vec!["image/*".into()], label: "Pictures".into() };
                        let (done, picked) = iced::futures::channel::oneshot::channel();
                        pick::pick(wanted, move |paths| drop(done.send(paths)));
                        return Task::perform(picked, |paths| Message::OwnPicture(paths.ok().and_then(|p| p.into_iter().next())));
                    }
                    SettingChange::StartPicture(p) => s.start_picture = p,
                    SettingChange::StartSites(on) => s.start_sites = on,
                    SettingChange::StartClock(on) => s.start_clock = on,
                    SettingChange::StartCount(on) => s.start_count = on,
                    SettingChange::BookmarksBar(when) => s.bookmarks_bar = when,
                }
                app.save();
            }
            Message::ForgetSite(site) => {
                app.settings.site_engines.remove(&site);
                app.save();
            }

            Message::SideResizeStart => direct::RESIZING.store(true, std::sync::atomic::Ordering::Relaxed),
            Message::SideHover(on) => self.side_hovered = on,
            Message::SideSettled => self.side_over = self.side_open,
            Message::SideResize(x) if app.settings.side_slim => app.settings.side_width = settings::open_width(x),
            Message::SideResize(x) => app.settings.side_width = settings::side_width(x),
            Message::SideResizeEnd => {
                direct::RESIZING.store(false, std::sync::atomic::Ordering::Relaxed);
                app.save();
            }
            // The App's.
            Message::In(..) | Message::NewWindow | Message::CloseWindow | Message::PagesGone | Message::Ended | Message::Stayed | Message::Quit | Message::LessMotion(_) | Message::SystemDark(_) | Message::Minute | Message::Rest | Message::Idle | Message::Scene(..) | Message::ScenePacked(..) | Message::SceneShown | Message::Backdrop(..) | Message::SyncNews(_) | Message::UpdateFound(_) | Message::GetUpdate | Message::Updating(_) | Message::Restart => {}
            Message::GripPress => self.grip_held = Some(self.grip_at),
            Message::GripRelease => self.grip_held = None,
            Message::GripMove(at) => {
                self.grip_at = Some(at);
                match self.grip_held {
                    Some(Some(from)) if from.distance(at) > DRAG_SLOP => {
                        self.grip_held = None;
                        return window::drag(self.id);
                    }
                    Some(None) => self.grip_held = Some(Some(at)),
                    _ => {}
                }
            }
            // Out of the bar with the button held: a drag, however short.
            Message::GripLeave => {
                self.grip_at = None;
                if self.grip_held.take().is_some() {
                    return window::drag(self.id);
                }
            }
            Message::DragResize(direction) => return window::drag_resize(self.id, direction),
            Message::Minimize => return window::minimize(self.id, true),
            Message::ToggleMaximize => {
                self.grip_held = None;
                self.maximized = !self.maximized;
                return window::toggle_maximize(self.id);
            }
        }
        Task::none()
    }

    fn shortcut(&mut self, app: &mut Shared, shortcut: Shortcut) -> Task<Message> {
        let index = |i: usize| self.tabs.get(i).map(|t| Message::SelectTab(t.id));
        let n = self.tabs.len();
        let message = match shortcut {
            Shortcut::NewTab => Some(Message::NewTab { private: false }),
            // These may concern other windows: they go through the App.
            Shortcut::NewWindow => return Task::done(Message::NewWindow),
            Shortcut::ReopenTab => return Task::done(Message::ReopenTab),
            Shortcut::CloseWindow => return Task::done(Message::CloseWindow),
            Shortcut::Quit => return Task::done(Message::Quit),
            Shortcut::NewPrivateTab => Some(Message::NewTab { private: true }),
            Shortcut::CloseTab => Some(Message::CloseTab(self.tab().id)),
            Shortcut::NextTab => index((self.active + 1) % n),
            Shortcut::PreviousTab => index((self.active + n - 1) % n),
            Shortcut::Tab(i) => index(i),
            Shortcut::LastTab => index(n - 1),
            Shortcut::FocusAddress => {
                self.unfocus_page();
                self.address_pending = Some(false);
                return self.focus_address();
            }
            Shortcut::Back => Some(Message::Back),
            Shortcut::Forward => Some(Message::Forward),
            Shortcut::Reload => Some(Message::Reload),
            Shortcut::Escape => {
                if self.tab_menu.is_some() || self.field_menu.is_some() {
                    (self.tab_menu, self.field_menu) = (None, None);
                    None
                } else if self.fullscreen {
                    Some(Message::ToggleFullscreen)
                } else if self.popup.is_some() {
                    Some(Message::ClosePopup)
                } else if self.tab().hiding.is_some() && self.tab().menu.is_none() && self.editing.is_none() {
                    Some(Message::Hide(engine::Hide::Done))
                } else if let Some(menu) = &self.tab().menu {
                    Some(Message::MenuPick(menu.id, None))
                } else if let Some(dialog) = &self.tab().dialog {
                    Some(Message::DialogDone(dialog.id, false))
                } else if self.find.is_some() {
                    Some(Message::FindClose)
                } else if self.editing.is_some() {
                    self.editing = None;
                    (self.offers, self.offer) = (vec![], None);
                    self.address_pending = None;
                    None
                } else if self.tab().popups.is_empty() && self.tab().progress.is_some() {
                    Some(Message::Stop)
                } else {
                    if self.page_focused {
                        self.page_input(app, engine::Input::Key { code: 1, pressed: true });
                        self.page_input(app, engine::Input::Key { code: 1, pressed: false });
                    }
                    // Out of a field of ours, back to the page.
                    #[cfg(windows)]
                    if !self.page_focused && self.tab().page == Page::Web {
                        self.enter_page();
                        self.chorded = true;
                    }
                    None
                }
            }
            Shortcut::Find => Some(Message::FindOpen),
            Shortcut::Settings => Some(Message::OpenSettings(Category::General)),
            Shortcut::ZoomIn => Some(Message::ZoomBy(0.1)),
            Shortcut::ZoomOut => Some(Message::ZoomBy(-0.1)),
            Shortcut::ZoomReset => Some(Message::ZoomReset),
            Shortcut::Downloads => Some(Message::Toggle(Popup::Downloads)),
            Shortcut::Bookmark => Some(Message::Bookmarks(bookmarks::Act::Star)),
            Shortcut::BookmarksBar => Some(Message::Bookmarks(bookmarks::Act::ToggleBar)),
            Shortcut::Fullscreen => Some(Message::ToggleFullscreen),
            Shortcut::ViewSource => Some(Message::ViewSource),
            Shortcut::ReloadFresh => Some(Message::ReloadFresh),
            Shortcut::DevTools => Some(Message::DevTools),
            Shortcut::FindNext(forward) => Some(if self.find.is_some() { Message::FindNext(forward) } else { Message::FindOpen }),
            // Where the keys come from our window, and not from the page's own, which has had it then.
            shortcut if shortcut.page_first() && self.page_focused && (cfg!(target_os = "linux") || cfg!(target_os = "macos") && self.tab().engine != EngineKind::Chromium) => {
                let code = if matches!(shortcut, Shortcut::Print) { 25 } else { 31 };
                self.page_input(app, engine::Input::Key { code, pressed: true });
                self.page_input(app, engine::Input::Key { code, pressed: false });
                None
            }
            Shortcut::Print => Some(Message::Print),
            Shortcut::Save => Some(Message::SavePage),
            Shortcut::History => Some(Message::OpenSettings(Category::History)),
            Shortcut::Bookmarks => Some(Message::OpenSettings(Category::Bookmarks)),
        };
        message.map_or_else(Task::none, |m| self.handle(app, m))
    }
}

fn toggle_site(list: &mut Vec<String>, site: String, on: bool) {
    list.retain(|s| *s != site);
    if on {
        list.push(site);
    }
}

#[cfg(target_os = "macos")]
use macos::{dark as system_dark, less_motion};
#[cfg(windows)]
use windows::{dark as system_dark, less_motion};

/// Whether the desktop asks programs to move less, now and whenever that changes.
#[cfg(target_os = "linux")]
fn less_motion() -> impl iced::futures::Stream<Item = bool> {
    use ashpd::desktop::settings::Settings;
    const APPEARANCE: (&str, &str) = ("org.freedesktop.appearance", "reduced-motion");
    const GNOME: (&str, &str) = ("org.gnome.desktop.interface", "enable-animations");
    iced::stream::channel(4, async |mut output| {
        let Ok(portal) = Settings::new().await else { return };
        let Ok(mut changes) = portal.receive_setting_changed().await else { return };
        loop {
            let less = portal.read::<u32>(APPEARANCE.0, APPEARANCE.1).await.is_ok_and(|v| v == 1) || portal.read::<bool>(GNOME.0, GNOME.1).await.is_ok_and(|on| !on);
            if output.send(less).await.is_err() {
                return;
            }
            // Others of its settings change, too.
            loop {
                let Some(change) = changes.next().await else { return };
                if [APPEARANCE, GNOME].contains(&(change.namespace(), change.key())) {
                    break;
                }
            }
        }
    })
}

/// Whether the desktop prefers dark, now and whenever that changes. "No preference" is light, as elsewhere;
/// without the desktop's settings at all it stays as it starts (dark).
#[cfg(target_os = "linux")]
fn system_dark() -> impl iced::futures::Stream<Item = bool> {
    use ashpd::desktop::settings::{ColorScheme, Settings};
    iced::stream::channel(4, async |mut output| {
        let Ok(portal) = Settings::new().await else { return };
        let dark = |scheme| scheme == ColorScheme::PreferDark;
        if let Ok(scheme) = portal.color_scheme().await
            && output.send(dark(scheme)).await.is_err()
        {
            return;
        }
        let Ok(mut changes) = portal.receive_color_scheme_changed().await else { return };
        while let Some(scheme) = changes.next().await {
            if output.send(dark(scheme)).await.is_err() {
                return;
            }
        }
    })
}

fn engine_events() -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(256, async |mut output| {
        let Some(mut rx) = EVENTS.lock().unwrap().take() else { return };
        while let Some((view, event)) = rx.next().await {
            if output.send(Message::Engine(view, event)).await.is_err() {
                return;
            }
        }
    })
}

/// Input and the like, as messages of the window they come from.
fn window_events(event: iced::Event, status: iced::event::Status, window: window::Id) -> Option<Message> {
    shortcuts(event, status, window).map(of(window))
}

/// Browser shortcuts, also while a text field has the keyboard.
fn shortcuts(event: iced::Event, status: iced::event::Status, window: window::Id) -> Option<Message> {
    if let iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left) | iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) = event {
        let down = matches!(event, iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_)));
        direct::LEFT.store(down, std::sync::atomic::Ordering::Relaxed);
    }
    match event {
        iced::Event::Window(window::Event::Rescaled(scale)) => return Some(Message::Scale(scale)),
        // A press does not say where it was.
        iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
            direct::pointer_at(window, position.x, position.y);
            let held = direct::LEFT.load(std::sync::atomic::Ordering::Relaxed);
            if !held && direct::RESIZING.load(std::sync::atomic::Ordering::Relaxed) {
                return Some(Message::SideResizeEnd);
            }
            if !held && direct::DRAGGING.load(std::sync::atomic::Ordering::Relaxed) {
                return Some(Message::TabDragEnd);
            }
            if direct::RESIZING.load(std::sync::atomic::Ordering::Relaxed) {
                return Some(Message::SideResize(position.x));
            }
            if direct::DRAGGING.load(std::sync::atomic::Ordering::Relaxed) {
                return Some(Message::TabDragTo(position.x, position.y));
            }
        }
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) if direct::RESIZING.load(std::sync::atomic::Ordering::Relaxed) => {
            return Some(Message::SideResizeEnd);
        }
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) if direct::DRAGGING.load(std::sync::atomic::Ordering::Relaxed) => {
            return Some(Message::TabDragEnd);
        }
        iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
            direct::CTRL.store(m.command(), std::sync::atomic::Ordering::Relaxed);
            if !direct::modifiers(m) {
                direct::queued();
                return Some(Message::ModifiersChanged);
            }
        }
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_)) if direct::over_controls(window) => {
            return Some(Message::ControlsPressed);
        }
        // Beside every menu. (With the left button they notice it themselves.)
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Right)) if status == iced::event::Status::Ignored => {
            return Some(Message::ClosePopup);
        }
        iced::Event::Window(window::Event::Focused) => {
            // Whatever happened before: nothing is down for a page that the user has not pressed in this window.
            direct::release_all();
            return Some(Message::WindowFocus(true));
        }
        iced::Event::Window(window::Event::Unfocused) => return Some(Message::WindowFocus(false)),
        iced::Event::Window(window::Event::Resized(size)) => return Some(Message::WindowSize(size)),
        iced::Event::Keyboard(keyboard::Event::KeyReleased { physical_key, .. }) => {
            return keys::evdev(physical_key).filter(|code| !direct::key(window, *code, false)).map(|code| {
                direct::queued();
                Message::KeyReleased(code)
            });
        }
        iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers: m, text, physical_key, repeat, .. }) => {
            // Our own window closes without this: one request is enough.
            if let Some(s) = shortcut_for(&key, m).filter(|s| !matches!(s, Shortcut::CloseWindow)) {
                direct::pause();
                return Some(Message::Shortcut(s));
            }
            // Keys no field took: the page's if it has the keyboard, else text for a field about
            // to be focused (decided in update).
            if status == iced::event::Status::Ignored {
                let code = keys::evdev(physical_key);
                let text = text.filter(|t| t.chars().all(|c| !c.is_control()) && !m.command() && !m.alt());
                // The engine repeats held keys itself; `key` drops the repeats.
                if code.is_some_and(|code| direct::key(window, code, true)) {
                    return None;
                }
                direct::queued();
                return Some(Message::Unclaimed { code, text: text.map(|t| t.to_string()), repeat });
            }
        }
        _ => {}
    }
    None
}

/// The browser's own shortcuts. Everything else (Ctrl+C, Ctrl+A, ...) is the page's.
fn shortcut_for(key: &Key, m: keyboard::Modifiers) -> Option<Shortcut> {
    use Shortcut as S;
    let ctrl = m.command();
    if cfg!(target_os = "macos") {
        match key.as_ref() {
            Key::Character("[") if ctrl && !m.shift() => return Some(S::Back),
            Key::Character("]") if ctrl && !m.shift() => return Some(S::Forward),
            Key::Character("[" | "{") if ctrl => return Some(S::PreviousTab),
            Key::Character("]" | "}") if ctrl => return Some(S::NextTab),
            Key::Character("f") if ctrl && m.control() => return Some(S::Fullscreen),
            Key::Character("y") if ctrl => return Some(S::History),
            Key::Named(Named::Tab) if m.control() => return Some(if m.shift() { S::PreviousTab } else { S::NextTab }),
            Key::Named(Named::ArrowLeft) if ctrl && m.alt() => return Some(S::PreviousTab),
            Key::Named(Named::ArrowRight) if ctrl && m.alt() => return Some(S::NextTab),
            // The system's own, for hiding the program.
            Key::Character("h") if ctrl => return None,
            // Option belongs to text: with an arrow it goes a word on, with a letter it types another.
            _ if m.alt() => return None,
            _ => {}
        }
    }
    // To Windows, AltGr is Ctrl and Alt together. It types: ł with L, or @ with Q.
    if ctrl && m.alt() && matches!(key, Key::Character(_)) {
        return None;
    }
    Some(match key.as_ref() {
        Key::Character(c) if ctrl => match (c.to_lowercase().as_str(), m.shift()) {
            ("t", false) => S::NewTab,
            ("t", true) => S::ReopenTab,
            ("n", false) => S::NewWindow,
            ("p", true) | ("n", true) => S::NewPrivateTab,
            ("w", _) => S::CloseTab,
            ("l", _) => S::FocusAddress,
            ("r", false) => S::Reload,
            ("r", true) => S::ReloadFresh,
            ("p", false) => S::Print,
            ("s", false) => S::Save,
            ("i", true) => S::DevTools,
            ("g", back) => S::FindNext(!back),
            ("k", false) => S::FocusAddress,
            ("f", _) => S::Find,
            ("j", _) => S::Downloads,
            ("d", false) => S::Bookmark,
            ("u", false) => S::ViewSource,
            ("h", false) => S::History,
            ("o", true) => S::Bookmarks,
            ("b", true) => S::BookmarksBar,
            (",", _) => S::Settings,
            ("=", _) | ("+", _) => S::ZoomIn,
            ("-", _) => S::ZoomOut,
            ("0", _) => S::ZoomReset,
            ("q", _) => S::Quit,
            ("9", _) => S::LastTab,
            (d, _) if d.len() == 1 && ("1".."9").contains(&d) => S::Tab(d.parse::<usize>().ok()? - 1),
            _ => return None,
        },
        Key::Character("d") if m.alt() => S::FocusAddress,
        Key::Named(Named::Tab) if ctrl => if m.shift() { S::PreviousTab } else { S::NextTab },
        Key::Named(Named::PageDown) if ctrl => S::NextTab,
        Key::Named(Named::PageUp) if ctrl => S::PreviousTab,
        Key::Named(Named::ArrowLeft) if m.alt() => S::Back,
        Key::Named(Named::ArrowRight) if m.alt() => S::Forward,
        // Windows leaves these to the window with the keyboard, which may be a page's.
        Key::Named(Named::F4) if cfg!(windows) && m.alt() && !ctrl => S::CloseWindow,
        Key::Named(Named::F4) if cfg!(windows) && ctrl && !m.alt() => S::CloseTab,
        Key::Named(Named::F5) if ctrl => S::ReloadFresh,
        Key::Named(Named::F5) => S::Reload,
        Key::Named(Named::F3) => S::FindNext(!m.shift()),
        Key::Named(Named::F12) => S::DevTools,
        Key::Named(Named::F11) => S::Fullscreen,
        Key::Named(Named::F6) => S::FocusAddress,
        Key::Named(Named::Escape) => S::Escape,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No engine runs: pages are only numbers here, and closing asks nobody.
    fn browser() -> App {
        let (events, _) = mpsc::unbounded();
        App { windows: Default::default(), shared: Shared::new(Settings::default(), Engines::start(events)), used: None, quitting: None, ended: false, told: 0, kept: 0 }
    }

    /// A window with private tabs (they leave no history behind) at these addresses, or a new tab.
    fn window(app: &mut App, urls: &[&str]) -> window::Id {
        let urls: Vec<String> = urls.iter().map(|u| u.to_string()).collect();
        let _ = app.open_window(FIRST_SIZE, move |w, shared| {
            urls.into_iter().for_each(|u| drop(w.new_tab(shared, true, Some(u))));
            w.fill(shared, vec![], None);
        });
        app.used.unwrap()
    }

    fn send(app: &mut App, window: window::Id, message: Message) {
        let _ = app.update(Message::In(window, Box::new(message)));
    }

    #[test]
    fn altgr_types() {
        use keyboard::Modifiers as M;
        for c in "abcdefghijklmnopqrstuvwxyz0123456789,=-+[]".chars() {
            for held in [M::COMMAND | M::ALT, M::COMMAND | M::ALT | M::SHIFT] {
                assert!(shortcut_for(&Key::Character(c.to_string().into()), held).is_none(), "{c} {held:?}");
            }
        }
        assert!(matches!(shortcut_for(&Key::Character("l".into()), M::COMMAND), Some(Shortcut::FocusAddress)));
    }

    #[test]
    fn option_belongs_to_text_on_a_mac() {
        use keyboard::Modifiers as M;
        let back = |m| shortcut_for(&Key::Named(Named::ArrowLeft), m).is_some();
        assert_eq!((back(M::ALT), back(M::empty()), back(M::ALT | M::COMMAND)), (cfg!(not(target_os = "macos")), false, true));
        assert_eq!(shortcut_for(&Key::Character("[".into()), M::COMMAND).is_some(), cfg!(target_os = "macos"));
        assert!(shortcut_for(&Key::Character("t".into()), M::COMMAND).is_some());
        // Alt+F4 pressed in a page: on Windows it reaches nobody else.
        let f4 = |held| shortcut_for(&Key::Named(Named::F4), held);
        assert_eq!(matches!(f4(M::ALT), Some(Shortcut::CloseWindow)), cfg!(windows));
        assert_eq!(matches!(f4(M::CTRL), Some(Shortcut::CloseTab)), cfg!(windows));
        assert!(f4(M::empty()).is_none());
    }

    #[test]
    fn a_tab_moves_with_its_page() {
        let mut app = browser();
        let a = window(&mut app, &["https://a.example/", "https://b.example/"]);
        let (tab, view) = (app.windows[&a].tab().id, app.windows[&a].tab().view);
        send(&mut app, a, Message::TabAction(tab, TabAction::NewWindow));
        assert_eq!(app.windows.len(), 2);
        let b = app.used.unwrap();
        assert_eq!(app.windows[&a].tabs.iter().map(|t| t.url.as_str()).collect::<Vec<_>>(), ["https://a.example/"]);
        let moved = app.windows[&b].tab();
        assert_eq!((moved.id, moved.view, moved.url.as_str()), (tab, view, "https://b.example/"));
        // A window's last tab stays.
        let last = app.windows[&a].tab().id;
        send(&mut app, a, Message::TabAction(last, TabAction::NewWindow));
        assert_eq!((app.windows.len(), app.windows[&a].tabs.len()), (2, 1));
    }

    #[test]
    fn kept_tabs_load_when_they_are_shown() {
        let mut app = browser();
        let saved = |url: &str, active| session::Saved { url: url.into(), engine: EngineKind::Chromium, pinned: false, active };
        let kept = vec![saved("https://a.example/", false), saved("https://b.example/", true), saved("https://c.example/", false)];
        let _ = app.open_window(FIRST_SIZE, move |w, shared| w.fill(shared, kept, None));
        let a = app.used.unwrap();
        let loaded = |app: &App| app.windows[&a].tabs.iter().map(|t| t.view.is_some() && !t.asleep).collect::<Vec<_>>();
        assert_eq!((app.windows[&a].active, loaded(&app)), (1, vec![false, true, false]));
        assert_eq!(app.windows[&a].open_tabs().iter().map(|t| t.active).collect::<Vec<_>>(), [false, true, false]);
        // Reloaded from its menu: without being shown.
        let first = app.windows[&a].tabs[0].id;
        send(&mut app, a, Message::TabAction(first, TabAction::Reload));
        assert_eq!((app.windows[&a].active, loaded(&app)), (1, vec![true, true, false]));
        // One that sleeps wakes when it is shown, with the view it had.
        let view = app.windows[&a].tabs[0].view.unwrap();
        for event in [EngineEvent::Progress(Some(0.1)), EngineEvent::Slept(None), EngineEvent::Progress(Some(0.1))] {
            let _ = app.update(Message::Engine(view, event));
        }
        assert_eq!((loaded(&app), app.windows[&a].tabs[0].progress), (vec![false, true, false], None));
        send(&mut app, a, Message::TabPress(first));
        assert_eq!((app.windows[&a].tab().view, loaded(&app)), (Some(view), vec![true, true, false]));
    }

    #[test]
    fn after_a_restart_of_the_engine_only_the_tab_on_screen_loads() {
        let mut app = browser();
        let a = window(&mut app, &["https://a.example/", "https://b.example/", "https://c.example/"]);
        let views: Vec<_> = app.windows[&a].tabs.iter().map(|t| t.view.unwrap()).collect();
        let other = window(&mut app, &["https://d.example/"]);
        let there = app.windows[&other].tab().view;
        app.windows.get_mut(&a).unwrap().tabs[2].hiding = Some(Hiding { site: "c.example".into(), before: vec![], parts: 0, wider: false });
        // One is closing meanwhile, and nobody answers for its page any more.
        app.windows.get_mut(&a).unwrap().tabs[1].leaving = true;
        for view in &views {
            let _ = app.update(Message::Engine(*view, EngineEvent::Restarted));
        }
        let tabs = &app.windows[&a].tabs;
        assert_eq!(tabs.iter().map(|t| t.url.as_str()).collect::<Vec<_>>(), ["https://a.example/", "https://c.example/"]);
        assert_eq!((tabs[0].view, tabs[0].asleep, tabs[0].progress), (None, true, None));
        assert!(tabs[1].view.is_some_and(|v| !views.contains(&v)) && !tabs[1].asleep && tabs[1].hiding.is_none());
        assert_eq!(app.windows[&other].tab().view, there);
    }

    #[test]
    fn a_page_that_hands_itself_over_is_closed_and_kept() {
        let mut app = browser();
        let a = window(&mut app, &["https://a.example/", "https://b.example/"]);
        let [behind, shown] = [0, 1].map(|i| app.windows[&a].tabs[i].view.unwrap());
        for view in [behind, shown] {
            let _ = app.update(Message::Engine(view, EngineEvent::Slept(Some("all of it".into()))));
        }
        let state = |app: &App, i: usize| { let t = &app.windows[&a].tabs[i]; (t.view, t.asleep, t.kept.clone()) };
        assert_eq!(state(&app, 0), (None, true, Some("all of it".into())));
        // One that is on screen again meanwhile stays.
        assert_eq!(state(&app, 1), (Some(shown), false, None));
        // It comes back in another view, and what was kept is used up.
        let first = app.windows[&a].tabs[0].id;
        send(&mut app, a, Message::TabPress(first));
        let (view, asleep, kept) = state(&app, 0);
        assert!(view.is_some_and(|v| v != behind) && !asleep && kept.is_none());
    }

    #[test]
    fn what_is_typed_in_a_new_tab_stays_in_it() {
        let mut app = browser();
        let a = window(&mut app, &["https://a.example/", "https://b.example/"]);
        let [page, behind] = [0, 1].map(|i| app.windows[&a].tabs[i].id);
        let typed = |app: &App| app.windows[&a].editing.clone();
        send(&mut app, a, Message::NewTab { private: false });
        let first = app.windows[&a].tab().id;
        send(&mut app, a, Message::AddressEdited("how to".into()));
        // Another tab has none of it, and what is typed over its address does not stay.
        send(&mut app, a, Message::TabPress(page));
        assert_eq!(typed(&app), None);
        send(&mut app, a, Message::AddressEdited("else".into()));
        send(&mut app, a, Message::TabPress(first));
        assert_eq!(typed(&app).as_deref(), Some("how to"));
        send(&mut app, a, Message::TabPress(page));
        assert_eq!(typed(&app), None);
        // Two new tabs: each its own.
        send(&mut app, a, Message::NewTab { private: false });
        assert_eq!(typed(&app), None);
        let second = app.windows[&a].tab().id;
        send(&mut app, a, Message::AddressEdited("second".into()));
        send(&mut app, a, Message::TabPress(first));
        assert_eq!(typed(&app).as_deref(), Some("how to"));
        // A tab behind it closes.
        send(&mut app, a, Message::CloseTab(behind));
        assert_eq!((app.windows[&a].tab().id, typed(&app).as_deref()), (first, Some("how to")));
        // It closes itself: nothing of it is left.
        send(&mut app, a, Message::CloseTab(first));
        assert!(typed(&app).is_none_or(|t| t == "second"));
        send(&mut app, a, Message::TabPress(second));
        assert_eq!(typed(&app).as_deref(), Some("second"));
    }

    #[test]
    fn a_tab_with_news_stays_awake() {
        let mut app = browser();
        let a = window(&mut app, &["https://a.example/", "https://b.example/"]);
        let (id, view) = (app.windows[&a].tabs[0].id, app.windows[&a].tabs[0].view.unwrap());
        let sleeps = |app: &App| app.windows[&a].tabs[0].may_sleep(Duration::ZERO);
        // The title it loads with is none.
        for event in [EngineEvent::Progress(Some(0.5)), EngineEvent::Title("Chat".into()), EngineEvent::Progress(None), EngineEvent::Title("Chat".into())] {
            let _ = app.update(Message::Engine(view, event));
        }
        assert!(sleeps(&app));
        let _ = app.update(Message::Engine(view, EngineEvent::Title("(1) Chat".into())));
        assert!(!sleeps(&app));
        // Seen, and left again.
        let other = app.windows[&a].tabs[1].id;
        send(&mut app, a, Message::TabPress(id));
        let _ = app.update(Message::Engine(view, EngineEvent::Title("Chat".into())));
        send(&mut app, a, Message::TabPress(other));
        assert!(sleeps(&app));
    }

    #[test]
    fn engine_events_go_to_the_window_of_the_page() {
        let mut app = browser();
        let a = window(&mut app, &["https://a.example/"]);
        let b = window(&mut app, &["https://b.example/"]);
        let view = app.windows[&b].tab().view.unwrap();
        let _ = app.update(Message::Engine(view, EngineEvent::Title("Bravo".into())));
        assert_eq!((app.windows[&a].tab().title.as_str(), app.windows[&b].tab().title.as_str()), ("", "Bravo"));
        // An address from another program opens in the window used last.
        let _ = app.update(Message::Engine(ViewId(0), EngineEvent::OpenedAgain(Some("https://c.example/".into()))));
        assert_eq!((app.windows[&a].tabs.len(), app.windows[&b].tab().url.as_str()), (1, "https://c.example/"));
    }

    #[test]
    fn a_closed_window_comes_back() {
        let mut app = browser();
        let a = window(&mut app, &["https://a.example/"]);
        let b = window(&mut app, &[]);
        let _ = app.open_window(FIRST_SIZE, |w, shared| {
            w.fill(shared, vec![], Some("https://c.example/".into()));
            let _ = w.new_tab(shared, false, Some("https://d.example/".into()));
        });
        let c = app.used.unwrap();
        send(&mut app, c, Message::CloseWindow);
        assert!(!app.windows.contains_key(&c) && app.windows.contains_key(&b));
        send(&mut app, a, Message::ReopenTab);
        let back = &app.windows[&app.used.unwrap()];
        assert_eq!(back.tabs.iter().map(|t| t.url.as_str()).collect::<Vec<_>>(), ["https://c.example/", "https://d.example/"]);
        assert!(app.shared.closed.is_empty());
    }

    #[test]
    fn quitting_begins_with_the_window_asked() {
        let ids: Vec<window::Id> = (0..3).map(|_| window::Id::unique()).collect();
        assert_eq!(quit_order(ids[1], ids.iter().copied()), [ids[1], ids[0], ids[2]]);
    }

    #[test]
    fn settings_addresses() {
        for c in Category::ALL {
            assert_eq!(Category::at(c.address()), Some(c));
        }
        assert_eq!(Category::at("browser://settings"), Some(Category::General));
        assert_eq!(Category::at("browser://settings/"), Some(Category::General));
        // The pages of their own there once were.
        assert_eq!(Category::at("browser://passwords"), Some(Category::Passwords));
        assert_eq!(Category::at("browser://filters/"), Some(Category::Filters));
        assert_eq!(Category::at("browser://general"), None);
        assert_eq!(Category::at("browser://settings/nothing"), None);
        assert_eq!(Category::at("https://example.com/settings/history"), None);
    }
}
