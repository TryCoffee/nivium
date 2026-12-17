//! A minimal, private, fast browser with a choice of engine per site. This crate is its UI.
//! The engines sit behind `engine.rs`: Chromium in this process (`chromium/`), others in helpers (`remote.rs`).

mod address;
mod blocker;
mod bookmarks;
mod certificate;
mod chromium;
mod clock;
mod content;
mod direct;
mod downloads;
mod engine;
mod icons;
mod import;
mod desktop_file;
mod keys;
mod lists;
mod motion;
mod scene;
mod scriptlets;
mod session;
mod passwords;
mod places;
mod pick;
mod profile;
mod remote;
mod settings;
mod site;
mod style;
mod view;

use engine::{Command, EngineKind, Engines, Event as EngineEvent, ViewId};
use iced::futures::channel::mpsc;
use iced::futures::{SinkExt, StreamExt};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::operation;
use iced::{Size, Subscription, Task, window};
use settings::{Drm, Settings, ThemeChoice};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use style::Look;

/// Working name; one place to change it.
pub const NAME: &str = "Browser";

pub const ADDRESS: &str = "address";
pub const NEW_TAB_SEARCH: &str = "new-tab-search";
pub const FIND: &str = "find";
pub const DIALOG: &str = "dialog";
pub const SETTINGS: &str = "settings";

fn main() -> iced::Result {
    // CEF runs its helper processes (renderer, GPU, ...) from this same binary.
    if let Some(code) = chromium::subprocess() {
        std::process::exit(code);
    }
    match chromium::start(Settings::load().clear_on_exit) {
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

fn run() -> iced::Result {
    iced::application(Browser::new, Browser::update, Browser::view)
        .title(Browser::title)
        .theme(Browser::theme)
        .style(Browser::style)
        .subscription(Browser::subscription)
        .decorations(false)
        // Pages show through from beneath the window.
        .transparent(true)
        // Closing goes through Quit: the pages let go of the window first.
        .exit_on_close_request(false)
        .window_size((1440.0, 900.0))
        .run()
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
    Privacy,
    /// Which filter lists to block by.
    Filters,
    Passwords,
    Bookmarks,
    History,
    Appearance,
}

impl Category {
    pub const ALL: [Category; 8] = [Category::General, Category::Engines, Category::Privacy, Category::Filters, Category::Passwords, Category::Bookmarks, Category::History, Category::Appearance];

    pub fn name(self) -> &'static str {
        match self {
            Category::General => "General",
            Category::Engines => "Engines",
            Category::Privacy => "Privacy",
            Category::Filters => "Filter lists",
            Category::Passwords => "Passwords",
            Category::Bookmarks => "Bookmarks",
            Category::History => "History",
            Category::Appearance => "Appearance",
        }
    }

    pub fn icon(self) -> icons::Icon {
        use icons::Icon;
        match self {
            Category::General => Icon::Sliders,
            Category::Engines => Icon::Layers,
            Category::Privacy => Icon::Shield,
            Category::Filters => Icon::Funnel,
            Category::Passwords => Icon::Key,
            Category::Bookmarks => Icon::Star,
            Category::History => Icon::Clock,
            Category::Appearance => Icon::Palette,
        }
    }

    pub fn address(self) -> &'static str {
        match self {
            Category::General => "browser://settings/general",
            Category::Engines => "browser://settings/engines",
            Category::Privacy => "browser://settings/privacy",
            Category::Filters => "browser://settings/filters",
            Category::Passwords => "browser://settings/passwords",
            Category::Bookmarks => "browser://settings/bookmarks",
            Category::History => "browser://settings/history",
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
    /// The open tabs, for the next start.
    session: Vec<session::Saved>,
    /// Tabs whose pages closed without a question: they come back if another page's user wants to stay.
    gone: Vec<(usize, Tab)>,
}

pub struct Tab {
    opened: Instant,
    /// The address last written into the history.
    recorded: String,
    pub login_menu: Option<LoginMenu>,
    pub save_login: Option<SaveLogin>,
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
    /// The page cannot be had over https; its address without.
    pub plain: Option<(String, bool)>,
    /// Why there is no page any more.
    pub crashed: Option<String>,
    /// Its page uses the camera, the microphone or the screen.
    pub recording: bool,
    /// Questions of its page, oldest first.
    pub asks: Vec<engine::Ask>,
    /// What its site has been given or refused.
    pub permissions: Vec<(engine::Permission, bool)>,
    pub id: TabId,
    pub page: Page,
    pub private: bool,
    /// The engine view, once the tab has shown a web page.
    pub view: Option<ViewId>,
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
    pub cursor: iced::mouse::Interaction,
    pub blocked: u32,
    pub zoom: f32,
    /// The site's icon.
    pub icon: Option<iced::widget::image::Handle>,
    /// How its page is encrypted.
    pub connection: Option<Box<certificate::Connection>>,
    pub pinned: bool,
    pub muted: bool,
}

impl Tab {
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

pub struct Browser {
    /// Tabs opened behind the one on screen since it was selected.
    opened_behind: usize,
    /// The page area, in logical pixels.
    pub page_size: (f32, f32),
    /// The question on screen and since when: one that pops up under a click must not take it.
    asking: Option<(u64, std::time::Instant)>,
    /// Newest first; gone when the browser closes.
    pub downloads: Vec<downloads::Download>,
    pub extensions: Vec<engine::Extension>,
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
    /// The start page's picture, kept ready: new tabs open with it at once.
    pub scene: Option<iced::widget::image::Allocation>,
    /// The one before, while they melt into each other, and since when.
    pub scene_before: Option<iced::widget::image::Allocation>,
    pub scene_since: Instant,
    /// Slim side tabs: the pointer is on them; they are open, or about to be; they lie over the page
    /// (also while they close).
    side_hovered: bool,
    pub side_open: bool,
    side_over: bool,
    scene_wanted: Option<scene::Scene>,
    /// A filter list or rule being typed.
    pub filter_typed: String,
    /// The window is fullscreen: for a page (a video), or by F11.
    pub fullscreen: bool,
    pub tab_menu: Option<TabMenu>,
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
    /// What can be imported from other browsers; looked for when the settings open.
    pub imports: Vec<Import>,
    pub bookmarks: bookmarks::State,
    /// Downloads ended since the list was last open.
    pub downloads_news: bool,
    /// The lock shows all about the certificate.
    pub certificate_details: bool,
    /// Closing was asked for while downloads run; asking again closes.
    pub quit_asked: bool,
    engines: Engines,
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// Recently closed (not private) tabs, newest last.
    closed: Vec<(String, EngineKind)>,
    /// Tabs closed by the user whose pages have not agreed yet. They are off the screen already and
    /// come back only if there is something to ask.
    leaving: Vec<Leaving>,
    /// The browser is to close, once no page objects.
    quitting: Option<Quitting>,
    pub settings: Settings,
    system_dark: bool,
    /// The address bar's text while the user edits it.
    pub editing: Option<String>,
    pub popup: Option<Popup>,
    pub find: Option<Find>,
    window: Option<window::Id>,
    pub maximized: bool,
    scale: f32,
    /// The page has the keyboard (clicked into); keys no field took go to it.
    page_focused: bool,
    /// The address bar was just asked to take the keyboard (Ctrl+L): keys typed before it has it
    /// are its. `Some(false)` until the first one, which replaces the selected address.
    address_pending: Option<bool>,
    /// Page input waiting for the desktop's clipboard, since a paste or a right click.
    waiting: Option<(Instant, Vec<engine::Input>)>,
    /// The clipboard text the engine has.
    page_clipboard: Option<Arc<String>>,
    /// Logical size of the window, for laying out tabs.
    pub size: Size,
    /// The page's box in the window (logical pixels), and what was last asked to be blurred.
    page_rect: [i32; 4],
    blurred: Option<Vec<[i32; 4]>>,
    /// The page area shows our own window, not (or not only) the page.
    covered: bool,
    next_tab: u64,
}

#[derive(Debug, Clone)]
pub enum Message {
    Engine(ViewId, EngineEvent),
    Window(window::Id),
    Scale(f32),
    WindowSize(Size),
    SystemDark(bool),
    /// The desktop asks for less motion.
    LessMotion(bool),
    Shortcut(Shortcut),
    /// A key press no field took: its evdev code, and its text if it types any.
    Unclaimed { code: Option<u32>, text: Option<String>, repeat: bool, paste: bool },
    /// A key release (evdev code): for the page when it has the keyboard.
    KeyReleased(u32),
    /// The desktop's clipboard text, if it holds text.
    Clipboard(Option<Arc<String>>),
    WindowFocus(bool),
    /// A mouse press on the browser's own controls.
    ControlsPressed,

    NewTab { private: bool },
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

    /// Opens the page without encryption, or gives up.
    OpenPlain(bool),
    MenuPick(u64, Option<usize>),
    DialogText(String),
    /// With OK, or cancelled.
    DialogDone(u64, bool),
    Answer(u64, engine::Answer),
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
    /// It has replaced the one before.
    SceneShown,
    /// A site is taken off the start page.
    HideTop(String),
    /// A minute has passed while the start page is shown.
    Minute,
    ForgetVisit(String),
    ForgetHistory,
    /// A saved login picked under a login field; `None`: a new password.
    PickLogin(Option<String>),
    /// Keep the login a form sent (`Some(true)`), not now (`Some(false)`), never for this site (`None`).
    SaveLogin(Option<bool>),
    PasswordsQuery(String),
    ShowPassword(String, String),
    CopyPassword(String, String),
    ForgetPassword(String, String),
    PinExtension(String, bool),
    /// A page of Chromium's own, or any other in a new tab.
    OpenNew(&'static str),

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
    Drag,
    DragResize(window::Direction),
    Minimize,
    ToggleMaximize,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TabAction {
    Reload,
    Duplicate,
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
    Drm(bool),
    ClearOnExit(bool),
    Theme(ThemeChoice),
    Compact(bool),
    Animations(bool),
    Glass(bool),
    SideTabs(bool),
    SideSlim(bool),
    SearchSuggestions(bool),
    RestoreTabs(bool),
    StartPicture(settings::StartPicture),
    StartSites(bool),
    StartClock(bool),
    StartCount(bool),
    BookmarksBar(settings::BookmarksBar),
}

#[derive(Debug, Clone, Copy)]
pub enum Shortcut {
    NewTab,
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
    Quit,
}

/// Engine events reach the UI through this channel; the subscription takes the receiving end.
static EVENTS: Mutex<Option<mpsc::UnboundedReceiver<(ViewId, EngineEvent)>>> = Mutex::new(None);

impl Browser {
    fn new() -> (Self, Task<Message>) {
        let (tx, rx) = mpsc::unbounded();
        *EVENTS.lock().unwrap() = Some(rx);
        let settings = Settings::load();
        blocker::configure(settings.block_trackers, &settings.trackers_allowed);
        blocker::choose(lists::files(&settings.filter_lists, &settings.own_lists), settings.own_rules.clone());
        let mut browser = Self {
            opened_behind: 0,
            page_size: (0.0, 0.0),
            asking: None,
            downloads: vec![],
            extensions: vec![],
            downloads_news: false,
            certificate_details: false,
            passwords_query: String::new(),
            fullscreen: false,
            default_note: None,
            tab_menu: None,
            dragging: None,
            tab_width: std::cell::Cell::new(220.0),
            top: 48.0,
            offers: vec![],
            offer: None,
            suggested: (String::new(), vec![]),
            places_query: String::new(),
            settings_query: String::new(),
            settings_switched: None,
            scene: None,
            scene_before: None,
            scene_since: Instant::now(),
            side_hovered: false,
            side_open: false,
            side_over: false,
            scene_wanted: None,
            filter_typed: String::new(),
            password_shown: None,
            imports: vec![],
            bookmarks: Default::default(),
            quit_asked: false,
            engines: Engines::start(tx),
            tabs: vec![],
            active: 0,
            closed: vec![],
            leaving: vec![],
            quitting: None,
            settings,
            system_dark: true,
            editing: None,
            popup: None,
            find: None,
            window: None,
            maximized: false,
            scale: 1.0,
            page_focused: false,
            address_pending: None,
            waiting: None,
            page_clipboard: None,
            size: Size::new(1440.0, 900.0),
            covered: true,
            page_rect: [0; 4],
            blurred: None,
            next_tab: 1,
        };
        browser.configure_engines();
        passwords::open(|| {});
        places::load();
        if browser.settings.clear_on_exit {
            places::forget_history();
        }
        let url = std::env::args().nth(1).map(|a| address::resolve(&a, browser.settings.search));
        let kept = if browser.settings.restore_tabs && !browser.settings.clear_on_exit { session::take() } else { session::forget(); vec![] };
        for saved in kept {
            let _ = browser.new_tab(false, None);
            browser.tab_mut().pinned = saved.pinned;
            browser.load(browser.active, saved.url, saved.engine);
        }
        let focus = if browser.tabs.is_empty() || url.is_some() { browser.new_tab(false, url) } else { Task::none() };
        let window = window::latest().and_then(|id| Task::done(Message::Window(id)));
        let theme = iced::system::theme().map(|mode| Message::SystemDark(mode == iced::theme::Mode::Dark));
        (browser, Task::batch([focus, window, theme]))
    }

    fn title(&self) -> String {
        match self.tabs.get(self.active) {
            Some(tab) if tab.page == Page::Web => format!("{} - {NAME}", tab.label()),
            _ => NAME.to_owned(),
        }
    }

    pub fn look(&self) -> Look {
        let dark = match self.settings.theme {
            ThemeChoice::System => self.system_dark,
            ThemeChoice::Dark => true,
            ThemeChoice::Light => false,
        };
        if dark { Look::DARK } else { Look::LIGHT }.glassed(self.settings.glass)
    }

    /// The window's own background, beneath everything: none for True glass (the desktop shows through).
    fn style(&self, theme: &iced::Theme) -> iced::theme::Style {
        let look = self.look();
        let background_color = if look.glass { iced::Color::TRANSPARENT } else { iced::theme::Base::base(theme).background_color };
        iced::theme::Style { background_color, text_color: look.text }
    }

    fn theme(&self) -> iced::Theme {
        self.look().theme()
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    fn configure_engines(&mut self) {
        motion::set_wanted(self.settings.animations);
        blocker::configure(self.settings.block_trackers, &self.settings.trackers_allowed);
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
                dark: self.look().dark,
            });
        }
        let rules = remote::Rules {
            https_only: self.settings.https_only,
            dark: self.look().dark,
            block: self.settings.block_trackers,
            allowed: self.settings.trackers_allowed.clone(),
            block_cookies: self.settings.block_foreign_cookies,
            resist_fingerprinting: self.settings.resist_fingerprinting,
            fingerprinting_allowed: self.settings.fingerprinting_allowed.clone(),
        };
        self.engines.configure(rules);
    }

    /// The keyboard in a page's dropdown or menu.
    fn menu_key(&mut self, code: u32) -> Task<Message> {
        let Some(menu) = &mut self.tab_mut().menu else { return Task::none() };
        let usable = |i: &usize| matches!(menu.items[*i], engine::MenuItem::Entry { enabled: true, .. });
        let n = menu.items.len();
        match code {
            103 => menu.current = (0..menu.current.unwrap_or(n)).rev().find(usable).or(menu.current),
            108 => menu.current = (menu.current.map_or(0, |i| i + 1)..n).find(usable).or(menu.current),
            28 | 57 | 96 => {
                let (id, current) = (menu.id, menu.current);
                return self.handle(Message::MenuPick(id, current));
            }
            _ => {}
        }
        Task::none()
    }

    fn save(&mut self) {
        self.configure_engines();
        if let Err(e) = self.settings.save() {
            eprintln!("could not save settings: {e}");
        }
    }

    /// Opens a tab after the active one and switches to it.
    fn empty_tab(&mut self, private: bool) -> Tab {
        let id = TabId(self.next_tab);
        self.next_tab += 1;
        Tab {
            recorded: String::new(),
            login_menu: None,
            save_login: None,
            picked: None,
            menu: None,
            opened: Instant::now(),
            dialog: None,
            leaving: false,
            agreed: false,
            then: None,
            plain: None,
            crashed: None,
            recording: false,
            asks: vec![],
            permissions: vec![],
            id,
            page: Page::NewTab,
            private,
            view: None,
            engine: self.settings.default_engine,
            url: String::new(),
            shown: String::new(),
            title: String::new(),
            progress: None,
            back: false,
            forward: false,
            painted: None,
            popups: vec![],
            cursor: iced::mouse::Interaction::Idle,
            blocked: 0,
            zoom: 1.0,
            icon: None,
            connection: None,
            pinned: false,
            muted: false,
        }
    }

    fn new_tab(&mut self, private: bool, url: Option<String>) -> Task<Message> {
        let tab = self.empty_tab(private);
        let at = if self.tabs.is_empty() { 0 } else { self.active + 1 };
        self.tabs.insert(at, tab);
        self.select(at);
        match url {
            Some(url) if !url.is_empty() => self.navigate(url),
            _ => operation::focus(NEW_TAB_SEARCH),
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
    fn ask_engine(&mut self, text: String) -> Task<Message> {
        let Some(url) = self.settings.search.suggestions(&text).filter(|_| self.settings.search_suggestions && !self.tab().private) else { return Task::none() };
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
    fn keep_zoom(&mut self, zoom: f32) {
        let tab = self.tab();
        let Some(site) = tab.site().filter(|_| !tab.private) else { return };
        if zoom == 1.0 {
            self.settings.site_zoom.remove(&site);
        } else {
            self.settings.site_zoom.insert(site, zoom);
        }
        self.save();
    }

    fn set_fullscreen(&mut self, on: bool) -> Task<Message> {
        self.fullscreen = on;
        let mode = if on { window::Mode::Fullscreen } else { window::Mode::Windowed };
        self.window.map_or_else(Task::none, |w| window::set_mode(w, mode))
    }

    fn select(&mut self, index: usize) {
        self.opened_behind = 0;
        self.unfocus_page();
        self.address_pending = None;
        if let Some(view) = self.tabs.get(self.active).and_then(|t| t.view)
            && index != self.active
        {
            self.engines.send(view, Command::Visible(false));
        }
        self.active = index.min(self.tabs.len() - 1);
        if let Some(view) = self.tab().view {
            self.engines.send(view, Command::Visible(true));
        }
        self.editing = None;
        self.popup = None;
        self.find = None;
    }

    /// The user closes a tab: its page may object.
    fn close_tab(&mut self, id: TabId) -> Task<Message> {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else { return Task::none() };
        let tab = &self.tabs[index];
        if tab.dialog.as_ref().is_some_and(|d| matches!(d.kind, engine::DialogKind::Leave { .. })) {
            // That is being asked already.
            self.select(index);
            return Task::none();
        }
        let page = tab.view.filter(|_| tab.page == Page::Web && tab.crashed.is_none() && tab.plain.is_none() && !tab.leaving);
        if !page.is_some_and(|view| self.engines.ask_close(view)) {
            return self.drop_tab(id);
        }
        if index == self.active {
            self.engines.send(page.unwrap(), Command::Visible(false));
        }
        let (mut tab, instead, task) = self.take_tab(index);
        tab.leaving = true;
        self.leaving.push(Leaving { tab, index, instead });
        task
    }

    /// Closes a tab without asking its page.
    fn drop_tab(&mut self, id: TabId) -> Task<Message> {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else { return Task::none() };
        let (tab, _, task) = self.take_tab(index);
        if let Some(view) = tab.view {
            self.engines.send(view, Command::Close);
        }
        task
    }

    /// Takes a tab off the screen; also: the tab opened instead if it was the last one.
    fn take_tab(&mut self, index: usize) -> (Tab, Option<TabId>, Task<Message>) {
        let tab = self.tabs.remove(index);
        if tab.page == Page::Web && !tab.private {
            self.closed.push((tab.url.clone(), tab.engine));
        }
        if self.tabs.is_empty() {
            let task = self.new_tab(false, None);
            return (tab, Some(self.tab().id), task);
        }
        // Like other browsers: closing the active tab shows the one after it.
        let next = if index < self.active || self.active == self.tabs.len() { self.active.saturating_sub(1) } else { self.active };
        self.active = usize::MAX; // force select() to treat it as a change
        self.select(next.min(self.tabs.len() - 1));
        (tab, None, Task::none())
    }

    /// Puts a tab back where it was.
    fn put_back(&mut self, index: usize, tab: Tab) -> usize {
        if let Some(i) = self.closed.iter().rposition(|(url, _)| *url == tab.url && !tab.private) {
            self.closed.remove(i);
        }
        let at = index.min(self.tabs.len());
        self.tabs.insert(at, tab);
        if at <= self.active {
            self.active += 1;
        }
        at
    }

    /// A closed tab's page has something to ask: the tab is back on screen with the question.
    fn bring_back(&mut self, which: usize, dialog: PageDialog) {
        let Leaving { mut tab, index, instead } = self.leaving.remove(which);
        (tab.dialog, tab.progress) = (Some(dialog), None);
        let at = self.put_back(index, tab);
        let asked = self.tab().dialog.is_some();
        let id = self.tabs[at].id;
        if let Some(blank) = instead.and_then(|id| self.tabs.iter().position(|t| t.id == id && t.page == Page::NewTab)) {
            self.tabs.remove(blank);
            self.active = usize::MAX;
        }
        // Several at once: one after the other.
        if !asked && let Some(at) = self.tabs.iter().position(|t| t.id == id) {
            self.select(at);
        }
    }

    /// A page has closed by itself or because it was asked to.
    fn page_closed(&mut self, view: ViewId) -> Task<Message> {
        if let Some(i) = self.leaving.iter().position(|l| l.tab.view == Some(view)) {
            self.leaving.remove(i);
            self.engines.send(view, Command::Close);
            return Task::none();
        }
        let Some(index) = self.tabs.iter().position(|t| t.view == Some(view)) else { return Task::none() };
        let tab = &mut self.tabs[index];
        tab.leaving = false;
        if let Some((url, engine)) = tab.then.take() {
            // `load` closes what is left of the old view, as the engine differs.
            self.load_now(index, url, engine);
            return Task::none();
        }
        if self.quitting.is_some() {
            let silent = !std::mem::take(&mut tab.agreed);
            self.engines.send(view, Command::Close);
            let (mut tab, _, _) = self.take_tab(index);
            tab.view = None;
            if silent && let Some(q) = &mut self.quitting {
                q.gone.push((index, tab));
            }
            return self.quit_on();
        }
        let id = tab.id;
        self.drop_tab(id)
    }

    /// Asks the next page that may object; closes the browser after the last.
    fn quit_on(&mut self) -> Task<Message> {
        while let Some(left) = self.quitting.as_mut().and_then(|q| q.left.as_mut()) {
            if left.is_empty() {
                break;
            }
            let view = left.remove(0);
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.view == Some(view)) {
                tab.leaving = true;
                if self.engines.ask_close(view) {
                    return Task::none();
                }
            }
        }
        self.quit_now()
    }

    /// The user stays with a page: the browser stays open, and so do the tabs closed for that.
    fn stay(&mut self) {
        for (index, tab) in self.quitting.take().map(|q| q.gone).unwrap_or_default().into_iter().rev() {
            let (url, engine) = (tab.url.clone(), tab.engine);
            let at = self.put_back(index, tab);
            self.load(at, url, engine);
        }
    }

    fn open_tabs(&self) -> Vec<session::Saved> {
        self.tabs.iter().filter(|t| t.page == Page::Web && !t.private).map(|t| session::Saved { url: t.url.clone(), engine: t.engine, pinned: t.pinned }).collect()
    }

    fn quit_now(&mut self) -> Task<Message> {
        let session = self.quitting.take().map_or_else(|| self.open_tabs(), |q| q.session);
        if let Some(c) = chromium::get() {
            c.closing();
        }
        places::flush();
        if self.settings.restore_tabs && !self.settings.clear_on_exit {
            session::save(&session);
        } else {
            session::forget();
        }
        if self.settings.clear_on_exit {
            places::forget_history();
            places::flush();
        }
        self.engines.close_all();
        if let Some(c) = chromium::get() {
            c.detach();
        }
        iced::exit()
    }

    /// Loads an address in the active tab, in the engine its site asks for.
    fn navigate(&mut self, url: String) -> Task<Message> {
        if let Some(category) = Category::at(&url) {
            return self.handle(Message::OpenSettings(category));
        }
        let site = address::site(&url);
        // A rule for the site, else what was picked for this tab, else the default.
        let rule = site.and_then(|s| self.settings.site_engines.get(&s).copied());
        let wanted = rule.or(self.tab().picked).unwrap_or(self.settings.default_engine);
        self.load(self.active, url, wanted);
        self.editing = None;
        self.popup = None;
        Task::none()
    }

    /// Loads an address in a tab, in this engine.
    fn load(&mut self, index: usize, url: String, engine: EngineKind) {
        let tab = &mut self.tabs[index];
        // Another engine takes over: the page there is may have unsaved changes. (An engine that stays
        // asks by itself.)
        if let Some(view) = tab.view.filter(|_| tab.engine != engine && tab.crashed.is_none() && tab.plain.is_none() && !tab.leaving)
            && self.engines.ask_close(view)
        {
            (tab.leaving, tab.then) = (true, Some((url, engine)));
            return;
        }
        self.load_now(index, url, engine);
    }

    fn load_now(&mut self, index: usize, url: String, engine: EngineKind) {
        let shown = index == self.active;
        let tab = &mut self.tabs[index];
        if tab.view.is_none() || tab.engine != engine || tab.crashed.is_some() {
            if let Some(old) = tab.view.take() {
                self.engines.send(old, Command::Close);
            }
            tab.engine = engine;
            (tab.menu, tab.dialog, tab.crashed, tab.painted) = (None, None, None, None);
            (tab.recording, tab.back, tab.forward) = (false, false, false);
            tab.popups.clear();
            tab.asks.clear();
            tab.permissions.clear();
            tab.cursor = iced::mouse::Interaction::Idle;
            let view = self.engines.open(engine, tab.private);
            tab.view = Some(view);
            if !shown {
                // A tab on screen tells its size itself.
                let [width, height] = [self.page_size.0, self.page_size.1].map(|v| (v * self.scale).round() as u32);
                if width > 0 && height > 0 {
                    self.engines.send(view, Command::Resize { width, height });
                }
            }
        }
        tab.page = Page::Web;
        tab.url = url.clone();
        tab.shown = address::display(&url);
        tab.title.clear();
        tab.blocked = 0;
        tab.plain = None;
        let (view, zoom) = (tab.view.unwrap(), tab.zoom);
        if shown {
            self.engines.send(view, Command::Visible(true));
        }
        if zoom != 1.0 {
            self.engines.send(view, Command::Zoom(zoom));
        }
        self.engines.send(view, Command::Navigate(url));
        if !shown {
            self.engines.send(view, Command::Visible(false));
        }
    }

    /// Opens an address in a new tab with the engine picked for another.
    fn open_like(&mut self, url: String, private: bool, picked: Option<EngineKind>) -> Task<Message> {
        // Without its usual focus on the search field.
        let _ = self.new_tab(private, None);
        self.tab_mut().picked = picked;
        self.navigate(url)
    }

    /// Opens an address in a new tab behind the one on screen: middle clicks and the like.
    fn open_behind(&mut self, from: usize, url: String) {
        let tab = self.empty_tab(self.tabs[from].private);
        // Next to the tab it comes from, after others from there.
        let at = (from + 1 + self.opened_behind).min(self.tabs.len());
        self.opened_behind += 1;
        let (picked, rule) = (self.tabs[from].picked, address::site(&url).and_then(|s| self.settings.site_engines.get(&s).copied()));
        let engine = rule.or(picked).unwrap_or(self.settings.default_engine);
        self.tabs.insert(at, tab);
        self.tabs[at].picked = picked;
        if at <= self.active {
            self.active += 1;
        }
        self.load(at, url, engine);
    }

    fn unfocus_page(&mut self) {
        self.page_focused = false;
        self.release_keys();
    }

    fn release_keys(&mut self) {
        for (code, view) in direct::take_held() {
            self.engines.send(view, Command::Input(engine::Input::Key { code, pressed: false }));
        }
    }

    /// Passes input to the page, in order; behind a pending clipboard read it waits its turn.
    fn page_input(&mut self, input: engine::Input) {
        // A clipboard owner that never answers must not freeze the page.
        if self.waiting.as_ref().is_some_and(|(since, _)| since.elapsed() > Duration::from_millis(300)) {
            self.flush_input();
        }
        match &mut self.waiting {
            Some((_, queue)) => queue.push(input),
            None => self.deliver(input),
        }
    }

    fn flush_input(&mut self) {
        for input in self.waiting.take().map(|w| w.1).unwrap_or_default() {
            self.deliver(input);
        }
    }

    fn deliver(&mut self, input: engine::Input) {
        if let Some(view) = self.tab().view.and_then(|v| direct::track(&input, v)) {
            self.engines.send(view, Command::Input(input));
        }
    }

    /// Holds page input back until the engine has the desktop's current clipboard.
    fn input_after_clipboard(&mut self, input: engine::Input) -> Task<Message> {
        if self.waiting.is_none() {
            self.waiting = Some((Instant::now(), vec![]));
        }
        self.page_input(input);
        Self::read_clipboard()
    }

    fn read_clipboard() -> Task<Message> {
        iced::clipboard::read_text().map(|text| Message::Clipboard(text.ok()))
    }

    fn send_active(&mut self, command: Command) {
        if let Some(view) = self.tab().view {
            self.engines.send(view, command);
        }
    }

    fn focus_address() -> Task<Message> {
        Task::batch([operation::focus(ADDRESS), operation::text_input::select_all(ADDRESS)])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let key = matches!(message, Message::Unclaimed { .. } | Message::KeyReleased(_));
        let task = self.handle(message);
        // Open as long as something is done with them, wherever the pointer goes meanwhile.
        let busy = self.dragging.is_some() || self.tab_menu.is_some() || direct::RESIZING.load(std::sync::atomic::Ordering::Relaxed);
        self.side_open = self.settings.side_tabs && self.settings.side_slim && !self.fullscreen && (self.side_hovered || self.side_open && busy);
        self.side_over = self.side_open || self.side_over && motion::on() && self.settings.side_slim && self.settings.side_tabs && !self.fullscreen;
        let tab = self.tab();
        let page = tab.view.filter(|_| tab.page == Page::Web && tab.crashed.is_none() && tab.engine.available());
        let ready = page.filter(|_| self.waiting.is_none());
        let drawn = tab.menu.is_some() || tab.dialog.is_some() || tab.plain.is_some();
        let ours = drawn || self.popup.is_some() || self.editing.is_some() || self.address_pending.is_some();
        let offering = self.editing.is_some() && !self.offers.is_empty() && tab.page == Page::Web;
        direct::aim(ready.filter(|_| !drawn), ready.filter(|_| self.page_focused && !ours));
        if key {
            direct::arrived();
        }
        // The page lies on top of our window only while it is there and nothing of ours is over it.
        // Fullscreen: a page over all of our window would leave it unseen, and the desktop then stops
        // giving it frames (seen with sway): beneath it, the page still shows through the hole.
        let covered = page.is_none_or(|_| tab.painted.is_none()) || drawn || offering || self.tab_menu.is_some() || self.fullscreen || tab.login_menu.is_some() || tab.save_login.is_some() || self.popup.is_some() || self.find.is_some() || !tab.asks.is_empty() || self.side_over;
        let front = tab.asks.first().map(|a| a.id).filter(|_| tab.page == Page::Web);
        if self.asking.map(|a| a.0) != front {
            self.asking = front.map(|id| (id, std::time::Instant::now()));
        }
        // True glass: the desktop is blurred behind all of our window but the page.
        let blur = if self.settings.glass {
            let (w, h) = (self.size.width as i32, self.size.height as i32);
            let [x, y, pw, ph] = self.page_rect;
            if page.is_some() && pw > 0 {
                vec![[0, 0, w, y], [0, y, x, ph], [x + pw, y, w - x - pw, ph], [0, y + ph, w, h - y - ph]].into_iter().filter(|r| r[2] > 0 && r[3] > 0).collect()
            } else {
                vec![[0, 0, w, h]]
            }
        } else {
            vec![]
        };
        if self.blurred.as_ref() != Some(&blur) {
            if let Some(c) = chromium::get() {
                c.blur(blur.clone());
            }
            self.blurred = Some(blur);
        }
        if covered != self.covered {
            self.covered = covered;
            if let Some(c) = chromium::get() {
                c.beneath(covered);
            }
        }
        match self.next_scene() {
            Some(scene) => Task::batch([task, scene]),
            None => task,
        }
    }

    /// The number of the mountains to show, and whether in the dark.
    pub fn mountains(&self) -> (u64, bool) {
        (clock::day() + self.settings.start_next, self.look().dark)
    }

    /// Gets the start page's picture ready if another one is wanted than before.
    fn next_scene(&mut self) -> Option<Task<Message>> {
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
        let tab = self.tab();
        if wanted.is_some() && tab.page == Page::Web && (tab.painted.is_none() || tab.progress.is_some()) {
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

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Engine(_, EngineEvent::OpenedAgain(address)) => {
                let url = address.map(|a| address::resolve(&a, self.settings.search));
                let attention = self.window.map_or_else(Task::none, |w| window::request_user_attention(w, Some(window::UserAttention::Informational)));
                return Task::batch([self.new_tab(false, url), attention]);
            }
            Message::Engine(_, EngineEvent::Extensions(list)) => self.extensions = list,
            // Only to draw the window again: the lists' page shows them.
            Message::Engine(_, EngineEvent::Rules) => {}
            Message::Engine(_, EngineEvent::WouldAsk(pages)) => {
                if let Some(q) = self.quitting.as_mut().filter(|q| q.left.is_none()) {
                    // From left to right.
                    q.left = Some(self.tabs.iter().filter_map(|t| t.view).filter(|v| pages.contains(v)).collect());
                    return self.quit_on();
                }
            }
            Message::Engine(view, event) if self.leaving.iter().any(|l| l.tab.view == Some(view)) => match event {
                EngineEvent::Closed | EngineEvent::Crashed(_) => return self.page_closed(view),
                EngineEvent::Dialog { id, kind, message } => {
                    let which = self.leaving.iter().position(|l| l.tab.view == Some(view)).unwrap();
                    self.bring_back(which, PageDialog { id, kind, message, text: String::new() });
                }
                _ => {}
            },
            Message::Engine(ViewId(0), EngineEvent::NewTab { url, .. }) => return self.open_like(url, false, Some(EngineKind::Chromium)),
            Message::Engine(_, EngineEvent::Download(new)) => {
                self.downloads_news |= new.state != downloads::State::Running && self.popup != Some(Popup::Downloads);
                match self.downloads.iter_mut().find(|d| d.id == new.id) {
                    Some(old) => *old = new,
                    None => self.downloads.insert(0, new),
                }
            }
            Message::Engine(view, event) => {
                let Some(tab) = self.tabs.iter_mut().find(|t| t.view == Some(view)) else { return Task::none() };
                match event {
                    EngineEvent::LoginField { origin, at, names, fresh } => {
                        tab.login_menu = (!names.is_empty() || fresh).then_some(LoginMenu { origin, at, names, fresh });
                    }
                    EngineEvent::LoginFieldGone => tab.login_menu = None,
                    EngineEvent::LoginSent { origin, username, password, update } => {
                        tab.save_login = Some(SaveLogin { origin, username, password, update });
                    }
                    EngineEvent::Url(url) => {
                        tab.login_menu = None;
                        if address::site(&url) != address::site(&tab.url) {
                            tab.icon = None;
                            tab.connection = None;
                            // The zoom kept for the site, as other browsers do.
                            let zoom = address::site(&url).and_then(|s| self.settings.site_zoom.get(&s).copied()).filter(|_| !tab.private).unwrap_or(1.0);
                            if zoom != tab.zoom {
                                tab.zoom = zoom;
                                self.engines.send(view, Command::Zoom(zoom));
                            }
                        }
                        if !tab.private && url != tab.recorded {
                            places::visited(&url);
                            tab.recorded.clone_from(&url);
                        }
                        tab.shown = address::display(&url);
                        tab.url = url;
                    }
                    EngineEvent::Icon(png) => {
                        if !tab.private {
                            places::marked(&tab.url, &png);
                        }
                        tab.icon = Some(iced::widget::image::Handle::from_bytes(png));
                    }
                    EngineEvent::Fullscreen(on) => {
                        let is_active = self.tabs.get(self.active).is_some_and(|t| t.view == Some(view));
                        if is_active && on != self.fullscreen {
                            return self.set_fullscreen(on);
                        }
                    }
                    EngineEvent::Title(title) => {
                        if !tab.private {
                            places::titled(&tab.url, &title);
                        }
                        tab.title = title;
                    }
                    // One that closes loads an empty page last.
                    EngineEvent::Progress(p) => tab.progress = p.filter(|_| !tab.leaving),
                    EngineEvent::Connection(c) => tab.connection = c,
                    EngineEvent::Unused(key) => {
                        return self.handle(match key {
                            engine::PageKey::Print => Message::Print,
                            engine::PageKey::Save => Message::SavePage,
                        });
                    }
                    EngineEvent::Search(text) => {
                        let (url, private) = (self.settings.search.url(&text), tab.private);
                        return self.open_like(url, private, None);
                    }
                    EngineEvent::OpenPrivate(url) => return self.open_like(url, true, None),
                    EngineEvent::Source => return self.handle(Message::ViewSource),
                    EngineEvent::History { back, forward } => (tab.back, tab.forward) = (back, forward),
                    EngineEvent::Blocked(n) => {
                        if !tab.private {
                            places::blocked_more(if n > tab.blocked { n - tab.blocked } else { n });
                        }
                        tab.blocked = n;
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
                        let text = if let engine::DialogKind::Prompt(text) = &kind { text.clone() } else { String::new() };
                        let types = matches!(kind, engine::DialogKind::Prompt(_));
                        tab.dialog = Some(PageDialog { id, kind, message, text });
                        if tab.leaving {
                            let id = tab.id;
                            let at = self.tabs.iter().position(|t| t.id == id).unwrap_or(0);
                            if at != self.active {
                                self.select(at);
                            }
                        }
                        if types {
                            return Task::batch([operation::focus(DIALOG), operation::text_input::select_all(DIALOG)]);
                        }
                    }
                    EngineEvent::Gone(id) => {
                        tab.menu.take_if(|m| m.id == id);
                        tab.dialog.take_if(|d| d.id == id);
                    }
                    EngineEvent::NoHttps { url, left } => {
                        tab.shown = address::display(&url);
                        tab.plain = Some((url, left));
                    }
                    EngineEvent::Crashed(why) => {
                        (tab.menu, tab.dialog, tab.progress, tab.painted) = (None, None, None, None);
                        tab.asks.clear();
                        tab.recording = false;
                        tab.crashed = Some(why);
                    }
                    EngineEvent::Closed => return self.page_closed(view),
                    EngineEvent::Ask(ask) => tab.asks.push(ask),
                    EngineEvent::AskOver(id) => tab.asks.retain(|a| a.id != id),
                    EngineEvent::Recording(on) => tab.recording = on,
                    EngineEvent::Permissions(list) => tab.permissions = list,
                    EngineEvent::Download(_) | EngineEvent::OpenedAgain(_) | EngineEvent::Extensions(_) | EngineEvent::Rules | EngineEvent::WouldAsk(_) => {}
                    EngineEvent::NothingToShow => {
                        // Back to the tab it was opened from, which is the one before.
                        tab.page = Page::NewTab;
                        let id = tab.id;
                        let index = self.tabs.iter().position(|t| t.id == id).unwrap_or(0);
                        let was_active = index == self.active;
                        let task = self.drop_tab(id);
                        if was_active && index > 0 {
                            self.select(index - 1);
                        }
                        return task;
                    }
                    EngineEvent::NewTab { url, behind } => {
                        let id = tab.id;
                        let from = self.tabs.iter().position(|t| t.id == id).unwrap_or(self.active);
                        if behind || from != self.active {
                            self.open_behind(from, url);
                        } else {
                            return self.open_like(url, self.tabs[from].private, self.tabs[from].picked);
                        }
                    }
                    EngineEvent::Painted(w, h) => tab.painted = Some((w, h)),
                    EngineEvent::PopupOpened(id) => tab.popups.push(id),
                    EngineEvent::PopupClosed(id) => tab.popups.retain(|p| *p != id),
                    EngineEvent::Cursor(cursor) => tab.cursor = cursor,
                    EngineEvent::Copied(text) => {
                        self.page_clipboard = Some(Arc::new(text.clone()));
                        return iced::clipboard::write(text).discard();
                    }
                }
            }
            Message::Window(id) => {
                self.window = Some(id);
                // On the main thread, where the window's handles are valid.
                return window::run(id, |w| {
                    if let Some(c) = chromium::get() {
                        c.attach(w);
                    }
                })
                .discard();
            }
            Message::Scale(scale) => self.scale = scale,
            Message::LessMotion(less) => motion::set_still(less),
            Message::WindowSize(size) => self.size = size,
            Message::SystemDark(dark) => {
                self.system_dark = dark;
                self.configure_engines();
            }
            Message::Shortcut(s) => return self.shortcut(s),
            Message::Unclaimed { code: Some(code), .. } if self.tab().menu.is_some() => return self.menu_key(code),
            Message::Unclaimed { code: Some(28 | 96), .. } if self.tab().dialog.is_some() => {
                let id = self.tab().dialog.as_ref().unwrap().id;
                return self.handle(Message::DialogDone(id, true));
            }
            Message::Unclaimed { .. } if self.tab().dialog.is_some() => {}
            Message::Unclaimed { code: Some(c @ (103 | 108)), .. } if self.editing.is_some() && !self.offers.is_empty() => {
                return self.handle(Message::OfferMove(c == 108));
            }
            Message::Unclaimed { code: Some(code), repeat, paste, .. } if self.page_focused && self.tab().page == Page::Web => {
                let key = engine::Input::Key { code, pressed: true };
                if paste && !repeat {
                    return self.input_after_clipboard(key);
                }
                // The engine repeats held keys itself.
                if !repeat {
                    self.page_input(key);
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
                    return Task::batch([operation::focus(ADDRESS), operation::text_input::move_cursor_to_end(ADDRESS)]);
                }
                // Keys typed before a field that is about to be focused has the focus (right
                // after Ctrl+T or Ctrl+F) are not lost; on a new tab page typing anywhere searches.
                if let Some(find) = &mut self.find {
                    find.query.push_str(&text);
                    let query = find.query.clone();
                    self.send_active(Command::Find { query, forward: true });
                    return Task::batch([operation::focus(FIND), operation::text_input::move_cursor_to_end(FIND)]);
                }
                if self.tab().page == Page::NewTab {
                    self.editing.get_or_insert_with(String::new).push_str(&text);
                    return Task::batch([
                        operation::focus(NEW_TAB_SEARCH),
                        operation::text_input::move_cursor_to_end(NEW_TAB_SEARCH),
                    ]);
                }
            }

            Message::NewTab { private } => return self.new_tab(private, None),
            Message::TabMenu(id) => self.tab_menu = Some(TabMenu { id, at: direct::pointer_place() }),
            Message::TabPress(id) => {
                self.tab_menu = None;
                if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                    self.select(i);
                }
                return self.handle(Message::TabDragStart(id));
            }
            Message::TabAction(id, action) => {
                self.tab_menu = None;
                let Some(i) = self.tabs.iter().position(|t| t.id == id) else { return Task::none() };
                match action {
                    TabAction::Reload => {
                        if let Some(view) = self.tabs[i].view {
                            self.engines.send(view, Command::Reload);
                        }
                    }
                    TabAction::Duplicate => {
                        let (url, private, engine) = (self.tabs[i].url.clone(), self.tabs[i].private, self.tabs[i].engine);
                        if self.tabs[i].page == Page::Web {
                            self.select(i);
                            return self.open_like(url, private, Some(engine));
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
                            self.engines.send(view, Command::Mute(muted));
                        }
                    }
                    TabAction::CloseOthers => {
                        let others: Vec<TabId> = self.tabs.iter().filter(|t| t.id != id && !t.pinned).map(|t| t.id).collect();
                        let tasks: Vec<_> = others.into_iter().map(|o| self.close_tab(o)).collect();
                        return Task::batch(tasks);
                    }
                    TabAction::CloseRight => {
                        let right: Vec<TabId> = self.tabs[i + 1..].iter().map(|t| t.id).collect();
                        let tasks: Vec<_> = right.into_iter().map(|o| self.close_tab(o)).collect();
                        return Task::batch(tasks);
                    }
                    TabAction::Close => return self.close_tab(id),
                }
            }
            Message::TabDragStart(id) => {
                self.dragging = Some(id);
                direct::DRAGGING.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            Message::TabDragTo(x, y) => {
                let Some(id) = self.dragging else { return Task::none() };
                let Some(from) = self.tabs.iter().position(|t| t.id == id) else { return Task::none() };
                let at = if self.settings.side_tabs { ((y - self.top - 6.0) / 36.0).max(0.0) as usize } else { ((x - 8.0) / (self.tab_width.get() + 2.0)) as usize };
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
                self.dragging = None;
                direct::DRAGGING.store(false, std::sync::atomic::Ordering::Relaxed);
            }
            Message::ToggleFullscreen => {
                let on = !self.fullscreen;
                if !on && let Some(view) = self.tab().view {
                    self.engines.send(view, Command::ExitFullscreen);
                }
                return self.set_fullscreen(on);
            }
            Message::ViewSource => {
                let tab = self.tab();
                if tab.page == Page::Web && tab.engine == EngineKind::Chromium && !tab.url.starts_with("view-source:") {
                    let (url, private) = (format!("view-source:{}", tab.url), tab.private);
                    return self.open_like(url, private, Some(EngineKind::Chromium));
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
                    self.select(i);
                }
            }
            Message::CloseTab(id) => return self.close_tab(id),
            Message::ReopenTab => {
                if let Some((url, engine)) = self.closed.pop() {
                    return self.open_like(url, false, Some(engine));
                }
            }

            Message::AddressEdited(text) => {
                self.unfocus_page();
                self.address_pending = None;
                let longer = self.editing.as_ref().is_some_and(|old| text.len() > old.len() && text.starts_with(old.as_str()));
                self.editing = Some(text.clone());
                self.offer_for(&text, longer);
                return self.ask_engine(text);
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
                return self.handle(Message::AddressSubmitted);
            }
            Message::Bookmarks(act) => return self.bookmark(act),
            Message::PlacesQuery(q) => self.places_query = q,
            Message::ChooseList(id, on) => {
                self.settings.filter_lists.insert(id.to_owned(), on);
                self.save();
            }
            Message::FilterEdited(text) => self.filter_typed = text,
            Message::OwnPicture(Some(path)) => {
                self.settings.start_own = path;
                self.settings.start_picture = settings::StartPicture::Own;
                self.save();
            }
            Message::OwnPicture(None) | Message::Minute => {}
            Message::NextPicture => {
                self.settings.start_next += 1;
                self.save();
                return operation::focus(NEW_TAB_SEARCH);
            }
            Message::Scene(scene, picture) => {
                // Another one may be wanted by now.
                if self.scene_wanted.as_ref() == Some(&scene) {
                    self.scene_before = std::mem::replace(&mut self.scene, picture);
                    self.scene_since = Instant::now();
                }
            }
            Message::SceneShown => self.scene_before = None,
            Message::HideTop(host) => places::hide_top(&host),
            Message::AddFilter => {
                let typed = std::mem::take(&mut self.filter_typed).trim().to_owned();
                let to = if typed.starts_with("https://") { &mut self.settings.own_lists } else { &mut self.settings.own_rules };
                // "http://" would let others on the network write the rules; "!" begins a remark.
                if !typed.is_empty() && !typed.starts_with("http://") && !typed.starts_with('!') && !to.contains(&typed) {
                    to.push(typed);
                    self.save();
                }
            }
            Message::ForgetFilter(filter) => {
                self.settings.own_lists.retain(|f| *f != filter);
                self.settings.own_rules.retain(|f| *f != filter);
                self.save();
            }
            Message::ForgetVisit(url) => places::forget(&url),
            Message::ForgetHistory => places::forget_history(),
            Message::AddressSubmitted => {
                self.address_pending = None;
                let offer = self.offer.and_then(|i| self.offers.get(i).cloned());
                (self.offers, self.offer) = (vec![], None);
                let text = self.editing.take().unwrap_or_else(|| self.tab().url.clone());
                if let Some(Offer::Tab(id, ..)) = offer {
                    return self.handle(Message::SelectTab(id));
                }
                let text = match offer {
                    Some(Offer::Place(p)) => p.url,
                    Some(Offer::Search(q)) => self.settings.search.url(&q),
                    _ => text,
                };
                let url = address::resolve(&text, self.settings.search);
                if !url.is_empty() {
                    let task = self.navigate(url);
                    if self.tab().page == Page::Web {
                        // The page has the keyboard now: focusing no field takes it from ours.
                        self.page_focused = true;
                        return Task::batch([task, operation::focus("no-field"), Self::read_clipboard()]);
                    }
                    return task;
                }
            }
            Message::Navigate(url) => return self.navigate(url),
            Message::Back if self.tab().plain.is_some() => return self.handle(Message::OpenPlain(false)),
            Message::Back => self.send_active(Command::Back),
            Message::Forward => self.send_active(Command::Forward),
            Message::Reload if self.tab().crashed.is_some() => {
                let url = self.tab().url.clone();
                return self.navigate(url);
            }
            Message::Reload => self.send_active(Command::Reload),
            Message::ReloadFresh => self.send_active(Command::ReloadFresh),
            Message::Stop => self.send_active(Command::Stop),
            Message::Print | Message::SavePage | Message::DevTools => {
                self.popup = None;
                if self.tab().page == Page::Web && self.tab().engine.has_tools() {
                    self.send_active(match message {
                        Message::Print => Command::Print,
                        Message::SavePage => Command::Save,
                        _ => Command::DevTools,
                    });
                }
            }
            Message::CertificateDetails => self.certificate_details ^= true,

            Message::Page(input) => {
                if let engine::Input::MouseButton { pressed: true, button, .. } = input {
                    self.popup = None;
                    self.tab_mut().login_menu = None;
                    self.editing = None;
                    self.address_pending = None;
                    let entered = !std::mem::replace(&mut self.page_focused, true);
                    // A context menu decides whether "Paste" works when it opens.
                    if matches!(button, engine::MouseButton::Right) {
                        return self.input_after_clipboard(input);
                    }
                    self.page_input(input);
                    return if entered { Self::read_clipboard() } else { Task::none() };
                }
                self.page_input(input);
            }
            Message::KeyReleased(code) => self.page_input(engine::Input::Key { code, pressed: false }),
            Message::Clipboard(text) => {
                if let Some(text) = text
                    && self.tab().page == Page::Web
                    && self.page_clipboard.as_ref() != Some(&text)
                {
                    self.send_active(Command::Clipboard(text.to_string()));
                    self.page_clipboard = Some(text);
                }
                self.flush_input();
            }
            Message::WindowFocus(true) if self.page_focused => return Self::read_clipboard(),
            Message::WindowFocus(true) => {}
            Message::WindowFocus(false) => self.release_keys(),
            // Closes the page's menus; a press on the page is the engine's to judge.
            Message::ControlsPressed => {
                if !self.tab().popups.is_empty() {
                    self.send_active(Command::DismissPopups);
                }
            }
            Message::PagePlace(view, size) => {
                direct::page_corner(size.x as f32, size.y as f32);
                self.top = size.y as f32;
                self.page_rect = [size.x as i32, size.y as i32, size.width as i32, size.height as i32];
                self.page_size = (size.width as f32, size.height as f32);
                if let Some(c) = chromium::get() {
                    let [x, y] = [size.x, size.y].map(|v| (v as f32 * self.scale).round() as i32);
                    c.place(x, y);
                }
                let scale = self.scale;
                self.engines.send(view, Command::Resize {
                    width: (size.width as f32 * scale).round() as u32,
                    height: (size.height as f32 * scale).round() as u32,
                });
            }
            Message::ZoomBy(step) => {
                let tab = self.tab_mut();
                tab.zoom = ((tab.zoom + step) * 10.0).round().clamp(3.0, 30.0) / 10.0;
                let zoom = tab.zoom;
                self.keep_zoom(zoom);
                self.send_active(Command::Zoom(zoom));
            }
            Message::ZoomReset => {
                self.tab_mut().zoom = 1.0;
                self.keep_zoom(1.0);
                self.send_active(Command::Zoom(1.0));
            }

            Message::Toggle(popup) => {
                self.popup = if self.popup == Some(popup) { None } else { Some(popup) };
                self.quit_asked = false;
                if popup == Popup::Downloads {
                    self.downloads_news = false;
                }
            }
            Message::ClosePopup => {
                self.popup = None;
                self.quit_asked = false;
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
                        && self.settings.site_engines.contains_key(&site)
                    {
                        self.settings.site_engines.insert(site, engine);
                        self.save();
                    }
                    self.load(self.active, url, engine);
                }
            }
            Message::RememberEngine(remember) => {
                if let Some(site) = self.tab().site() {
                    if remember {
                        self.settings.site_engines.insert(site, self.tab().engine);
                    } else {
                        self.settings.site_engines.remove(&site);
                    }
                    self.save();
                }
            }
            Message::AllowTrackers(allow) => {
                if let Some(site) = self.tab().site() {
                    toggle_site(&mut self.settings.trackers_allowed, site, allow);
                    self.save();
                    self.send_active(Command::Reload);
                }
            }

            Message::AllowFingerprinting(allow) => {
                if let Some(site) = self.tab().site() {
                    toggle_site(&mut self.settings.fingerprinting_allowed, site, allow);
                    self.save();
                    self.send_active(Command::Reload);
                }
            }
            Message::OpenPlain(yes) => {
                let tab = self.tab_mut();
                if let Some((url, left)) = tab.plain.take() {
                    if yes {
                        chromium::privacy::allow_plain(&url);
                        let engine = tab.engine;
                        self.load(self.active, url, engine);
                    } else if !left {
                        self.send_active(Command::Stay);
                    } else if tab.back {
                        self.send_active(Command::Back);
                    } else {
                        let id = tab.id;
                        return self.close_tab(id);
                    }
                }
            }
            Message::MenuPick(id, item) => {
                self.tab_mut().menu.take_if(|m| m.id == id);
                self.send_active(Command::Pick(id, item));
            }
            Message::DialogText(text) => {
                if let Some(d) = &mut self.tab_mut().dialog {
                    d.text = text;
                }
            }
            Message::DialogDone(id, ok) => {
                let tab = self.tab_mut();
                if let Some(d) = tab.dialog.take_if(|d| d.id == id) {
                    let leaving = tab.leaving;
                    if leaving {
                        (tab.leaving, tab.agreed) = (ok, ok);
                        tab.then.take_if(|_| !ok);
                    }
                    self.send_active(Command::Reply(id, ok.then_some(d.text)));
                    if leaving && !ok {
                        self.stay();
                    }
                    // Another one that waits, from closing several tabs at once.
                    if leaving && let Some(next) = self.tabs.iter().position(|t| t.leaving && t.dialog.is_some()) {
                        self.select(next);
                    }
                }
            }
            Message::Answer(id, answer) => {
                if self.asking.is_some_and(|(shown, since)| shown == id && since.elapsed().as_millis() >= 500) {
                    self.tab_mut().asks.retain(|a| a.id != id);
                    self.send_active(Command::Answer(id, answer));
                }
            }
            Message::ForgetPermission(permission) => self.send_active(Command::ForgetPermission(permission)),

            Message::OpenDownload(id) => {
                if let Some(d) = self.downloads.iter_mut().find(|d| d.id == id) {
                    if d.path.exists() {
                        downloads::open(&d.path);
                        self.popup = None;
                    } else {
                        d.state = downloads::State::Failed("the file is no longer there");
                    }
                }
            }
            Message::ShowDownload(id) => {
                if let Some(folder) = self.downloads.iter().find(|d| d.id == id).and_then(|d| d.path.parent()) {
                    downloads::open(folder);
                    self.popup = None;
                }
            }
            Message::CancelDownload(id) => {
                if let Some(c) = chromium::get() {
                    c.cancel_download(id);
                }
            }
            Message::ClearDownloads => self.downloads.retain(|d| d.state == downloads::State::Running),

            Message::FindOpen => {
                if self.tab().page == Page::Web && self.tab().engine.finds() {
                    self.unfocus_page();
                    self.find.get_or_insert(Find { query: String::new(), matches: 0, active: 0 });
                    return Task::batch([operation::focus(FIND), operation::text_input::select_all(FIND)]);
                }
            }
            Message::FindEdited(query) => {
                if let Some(find) = &mut self.find {
                    find.query = query.clone();
                    self.send_active(Command::Find { query, forward: true });
                }
            }
            Message::FindNext(forward) => {
                if let Some(find) = &self.find {
                    self.send_active(Command::Find { query: find.query.clone(), forward });
                }
            }
            Message::FindClose => {
                self.find = None;
                self.send_active(Command::StopFind);
            }

            Message::PickLogin(name) => {
                self.tab_mut().login_menu = None;
                self.send_active(Command::FillLogin(name));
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
                self.send_active(Command::Extension(id));
            }
            Message::PinExtension(id, pin) => {
                toggle_site(&mut self.settings.unpinned, id, !pin);
                self.save();
            }
            Message::OpenNew(url) => {
                if let Some(i) = self.tabs.iter().position(|t| t.page == Page::Web && t.url == url) {
                    self.select(i);
                } else {
                    return self.open_like(url.into(), false, Some(EngineKind::Chromium));
                }
            }

            Message::OpenSettings(category) => {
                self.popup = None;
                // Each category starts without a search, and with no password shown.
                (self.places_query, self.passwords_query, self.password_shown) = (String::new(), String::new(), None);
                let searched = !std::mem::take(&mut self.settings_query).is_empty();
                let top = operation::scrollable::snap_to(SETTINGS, operation::scrollable::RelativeOffset::START, operation::Animation::Instant);
                if let Some(i) = self.tabs.iter().position(|t| matches!(t.page, Page::Settings(_))) {
                    self.select(i);
                    let tab = self.tab_mut();
                    if searched || tab.page != Page::Settings(category) {
                        tab.page = Page::Settings(category);
                        self.settings_switched = Some(Instant::now());
                    }
                    return top;
                }
                let task = self.new_tab(false, None);
                self.tab_mut().page = Page::Settings(category);
                let (done, found) = iced::futures::channel::oneshot::channel();
                std::thread::spawn(move || drop(done.send(import::found())));
                return Task::batch([task.discard(), Task::perform(found, |found| Message::ImportsFound(found.unwrap_or_default()))]);
            }
            Message::SettingsQuery(query) => {
                self.settings_query = query;
                return operation::scrollable::snap_to(SETTINGS, operation::scrollable::RelativeOffset::START, operation::Animation::Instant);
            }
            Message::ImportsFound(found) => {
                let mut before = std::mem::take(&mut self.imports);
                let import = |profile: import::Profile| {
                    let state = before.iter().position(|i| i.profile.id == profile.id).map_or(ImportState::Ready, |at| before.swap_remove(at).state);
                    Import { profile, state }
                };
                self.imports = found.into_iter().map(import).collect();
            }
            Message::Import(id) => {
                let Some(import) = self.imports.iter_mut().find(|i| i.profile.id == id) else { return Task::none() };
                import.state = ImportState::Running;
                let profile = import.profile.clone();
                let (done, came) = iced::futures::channel::oneshot::channel();
                std::thread::spawn(move || drop(done.send(import::run(&profile))));
                return Task::perform(came, move |came| Message::Imported(id.clone(), came.unwrap_or_else(|_| "Importing failed.".into())));
            }
            Message::Imported(id, came) => {
                if let Some(import) = self.imports.iter_mut().find(|i| i.profile.id == id) {
                    import.state = ImportState::Done(came);
                }
            }
            Message::Set(change) => {
                let s = &mut self.settings;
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
                    SettingChange::Compact(on) => s.compact = on,
                    SettingChange::Animations(on) => s.animations = on,
                    SettingChange::Glass(on) => s.glass = on,
                    SettingChange::SideTabs(on) => s.side_tabs = on,
                    SettingChange::SideSlim(on) => s.side_slim = on,
                    SettingChange::SearchSuggestions(on) => s.search_suggestions = on,
                    SettingChange::RestoreTabs(on) => s.restore_tabs = on,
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
                self.save();
            }
            Message::ForgetSite(site) => {
                self.settings.site_engines.remove(&site);
                self.save();
            }

            Message::SideResizeStart => direct::RESIZING.store(true, std::sync::atomic::Ordering::Relaxed),
            Message::SideHover(on) => self.side_hovered = on,
            Message::SideSettled => self.side_over = self.side_open,
            Message::SideResize(x) if self.settings.side_slim => self.settings.side_width = settings::open_width(x),
            Message::SideResize(x) => self.settings.side_width = settings::side_width(x),
            Message::SideResizeEnd => {
                direct::RESIZING.store(false, std::sync::atomic::Ordering::Relaxed);
                self.save();
            }
            Message::Drag => return self.window.map_or_else(Task::none, window::drag),
            Message::DragResize(direction) => {
                return self.window.map_or_else(Task::none, |w| window::drag_resize(w, direction));
            }
            Message::Minimize => return self.window.map_or_else(Task::none, |w| window::minimize(w, true)),
            Message::ToggleMaximize => {
                self.maximized = !self.maximized;
                return self.window.map_or_else(Task::none, window::toggle_maximize);
            }
            Message::Quit => {
                if !self.quit_asked && self.downloads.iter().any(|d| d.state == downloads::State::Running) {
                    self.quit_asked = true;
                    self.popup = Some(Popup::Downloads);
                    return Task::none();
                }
                if let Some(q) = &self.quitting {
                    // A question is on screen, or the engine has had its time to answer.
                    if let Some(asked) = self.tabs.iter().position(|t| t.leaving && t.dialog.is_some()) {
                        self.select(asked);
                    } else if q.since.elapsed() > Duration::from_secs(2) {
                        return self.quit_now();
                    }
                    return Task::none();
                }
                if !self.engines.who_asks() {
                    return self.quit_now();
                }
                self.quitting = Some(Quitting { since: Instant::now(), left: None, session: self.open_tabs(), gone: vec![] });
            }
        }
        Task::none()
    }

    fn shortcut(&mut self, shortcut: Shortcut) -> Task<Message> {
        let index = |i: usize| self.tabs.get(i).map(|t| Message::SelectTab(t.id));
        let n = self.tabs.len();
        let message = match shortcut {
            Shortcut::NewTab => Some(Message::NewTab { private: false }),
            Shortcut::NewPrivateTab => Some(Message::NewTab { private: true }),
            Shortcut::CloseTab => Some(Message::CloseTab(self.tab().id)),
            Shortcut::ReopenTab => Some(Message::ReopenTab),
            Shortcut::NextTab => index((self.active + 1) % n),
            Shortcut::PreviousTab => index((self.active + n - 1) % n),
            Shortcut::Tab(i) => index(i),
            Shortcut::LastTab => index(n - 1),
            Shortcut::FocusAddress => {
                self.unfocus_page();
                self.address_pending = Some(false);
                return Self::focus_address();
            }
            Shortcut::Back => Some(Message::Back),
            Shortcut::Forward => Some(Message::Forward),
            Shortcut::Reload => Some(Message::Reload),
            Shortcut::Escape => {
                if self.tab_menu.is_some() {
                    self.tab_menu = None;
                    None
                } else if self.fullscreen {
                    Some(Message::ToggleFullscreen)
                } else if self.popup.is_some() {
                    Some(Message::ClosePopup)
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
                        self.page_input(engine::Input::Key { code: 1, pressed: true });
                        self.page_input(engine::Input::Key { code: 1, pressed: false });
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
            // Web apps may want these: see `engine::PageKey`.
            Shortcut::Print | Shortcut::Save if self.page_focused => {
                let code = if matches!(shortcut, Shortcut::Print) { 25 } else { 31 };
                self.page_input(engine::Input::Key { code, pressed: true });
                self.page_input(engine::Input::Key { code, pressed: false });
                None
            }
            Shortcut::Print => Some(Message::Print),
            Shortcut::Save => Some(Message::SavePage),
            Shortcut::History => Some(Message::OpenSettings(Category::History)),
            Shortcut::Bookmarks => Some(Message::OpenSettings(Category::Bookmarks)),
            Shortcut::Quit => Some(Message::Quit),
        };
        message.map_or_else(Task::none, |m| self.handle(m))
    }

    fn subscription(&self) -> Subscription<Message> {
        let clock = self.tabs.get(self.active).is_some_and(|t| t.page == Page::NewTab) && self.settings.start_clock;
        Subscription::batch([
            if clock { Subscription::run(clock::minutes).map(|_| Message::Minute) } else { Subscription::none() },
            Subscription::run(engine_events),
            Subscription::run(less_motion).map(Message::LessMotion),
            iced::event::listen_with(shortcuts),
            window::close_requests().map(|_| Message::Quit),
            iced::system::theme_changes().map(|mode| Message::SystemDark(mode == iced::theme::Mode::Dark)),
        ])
    }
}

fn toggle_site(list: &mut Vec<String>, site: String, on: bool) {
    list.retain(|s| *s != site);
    if on {
        list.push(site);
    }
}

/// Whether the desktop asks programs to move less, now and whenever that changes.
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

/// Browser shortcuts, also while a text field has the keyboard.
fn shortcuts(event: iced::Event, status: iced::event::Status, _window: window::Id) -> Option<Message> {
    if let iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left) | iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) = event {
        let down = matches!(event, iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_)));
        direct::LEFT.store(down, std::sync::atomic::Ordering::Relaxed);
    }
    match event {
        iced::Event::Window(window::Event::Rescaled(scale)) => return Some(Message::Scale(scale)),
        // A press does not say where it was.
        iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
            direct::pointer_at(position.x, position.y);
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
        }
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_)) if direct::over_controls() => {
            return Some(Message::ControlsPressed);
        }
        iced::Event::Window(window::Event::Focused) => return Some(Message::WindowFocus(true)),
        iced::Event::Window(window::Event::Unfocused) => return Some(Message::WindowFocus(false)),
        iced::Event::Window(window::Event::Resized(size)) => return Some(Message::WindowSize(size)),
        iced::Event::Keyboard(keyboard::Event::KeyReleased { physical_key, .. }) => {
            return keys::evdev(physical_key).filter(|code| !direct::key(*code, false)).map(|code| {
                direct::queued();
                Message::KeyReleased(code)
            });
        }
        iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers: m, text, physical_key, repeat, .. }) => {
            if let Some(s) = shortcut_for(&key, m) {
                direct::pause();
                return Some(Message::Shortcut(s));
            }
            // Keys no field took: the page's if it has the keyboard, else text for a field about
            // to be focused (decided in update).
            if status == iced::event::Status::Ignored {
                let code = keys::evdev(physical_key);
                let text = text.filter(|t| t.chars().all(|c| !c.is_control()) && !m.command() && !m.alt());
                // Ctrl+V, Ctrl+Shift+V, Shift+Insert.
                let paste = (m.command() && code == Some(47)) || (m.shift() && code == Some(110));
                // The engine repeats held keys itself; `key` drops the repeats.
                if !paste && code.is_some_and(|code| direct::key(code, true)) {
                    return None;
                }
                if paste {
                    direct::pause();
                }
                direct::queued();
                return Some(Message::Unclaimed { code, text: text.map(|t| t.to_string()), repeat, paste });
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
    Some(match key.as_ref() {
        Key::Character(c) if ctrl => match (c.to_lowercase().as_str(), m.shift()) {
            ("t", false) => S::NewTab,
            ("t", true) => S::ReopenTab,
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
    use super::Category;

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
