//! The contract between the browser UI and its engines.
//!
//! Every tab owns one *view* in one engine. The UI sends [`Command`]s; engines answer with
//! [`Event`]s on a channel the UI listens to. Pages are windows in our own Wayland compositor
//! (`chromium/compositor.rs`), which passes them on to the desktop: the UI never draws them, it only
//! leaves room ([`Event::Painted`]).
//!
//! The UI thread never waits for an engine. Chromium runs in this process (`crate::chromium`), the
//! others in helper processes (`crate::remote`).

use iced::futures::channel::mpsc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum EngineKind {
    /// Servo, which was an engine here until 0.4.0, may still be named in settings and sessions.
    #[serde(alias = "Servo")]
    Chromium,
    Ladybird,
    Gecko,
}

impl EngineKind {
    pub const ALL: [EngineKind; 3] = [EngineKind::Chromium, EngineKind::Gecko, EngineKind::Ladybird];

    pub fn name(self) -> &'static str {
        match self {
            EngineKind::Chromium => "Chromium",
            EngineKind::Ladybird => "Ladybird",
            EngineKind::Gecko => "Gecko",
        }
    }

    /// Whether it can show real pages here. If not, its tabs say so.
    pub fn available(self) -> bool {
        self == EngineKind::Chromium || crate::remote::program(self).is_some()
    }

    /// Whether its pages can be protected from fingerprinting. Of the builds of CEF only our own can.
    pub fn resists_fingerprinting(self) -> bool {
        match self {
            EngineKind::Chromium => crate::chromium::privacy::can_resist_fingerprinting(),
            EngineKind::Gecko | EngineKind::Ladybird => true,
        }
    }

    /// Whether it can print.
    pub fn prints(self) -> bool {
        matches!(self, EngineKind::Chromium | EngineKind::Gecko)
    }

    /// Whether it can save pages.
    pub fn saves(self) -> bool {
        self.prints()
    }

    /// Whether it can show developer tools.
    pub fn has_tools(self) -> bool {
        matches!(self, EngineKind::Chromium | EngineKind::Gecko)
    }

    /// Whether it can search in the page.
    pub fn finds(self) -> bool {
        matches!(self, EngineKind::Chromium | EngineKind::Gecko)
    }

    /// One line for menus: what the engine is good for today.
    pub fn note(self) -> &'static str {
        match self {
            EngineKind::Chromium => "Best compatibility",
            EngineKind::Ladybird => "Experimental, independent",
            EngineKind::Gecko if cfg!(target_os = "linux") => "Experimental, from Firefox",
            EngineKind::Gecko => "Experimental, from Firefox, protected media",
        }
    }
}

impl std::fmt::Display for EngineKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ViewId(pub u64);

/// Something a page must ask the user for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Camera,
    Microphone,
    CameraControl,
    ShareScreen,
    Notifications,
    Clipboard,
    Midi,
    Idle,
    Fonts,
    Downloads,
    Screens,
    LocalNetwork,
    ThisComputer,
    Embedded,
    Files,
    Storage,
    Protected,
    Widevine,
}

impl Permission {
    /// A short name, for lists; and how a site's wish reads ("example.com wants to ...").
    pub fn texts(self) -> (&'static str, &'static str) {
        match self {
            Permission::Camera => ("Camera", "use your camera"),
            Permission::Microphone => ("Microphone", "use your microphone"),
            Permission::CameraControl => ("Camera control", "move and zoom your camera"),
            Permission::ShareScreen => ("Screen", "see your screen"),
            Permission::Notifications => ("Notifications", "show notifications"),
            Permission::Clipboard => ("Clipboard", "read what you have copied"),
            Permission::Midi => ("MIDI devices", "control your MIDI devices"),
            Permission::Idle => ("Presence", "know when you are away from the computer"),
            Permission::Fonts => ("Fonts", "see which fonts you have installed"),
            Permission::Downloads => ("Several downloads", "download several files"),
            Permission::Screens => ("Windows", "see and use all your monitors"),
            Permission::LocalNetwork => ("Local network", "reach other devices on your network"),
            Permission::ThisComputer => ("Programs on this computer", "reach programs running on this computer"),
            Permission::Embedded => ("Embedded cookies", "use its cookies inside this page"),
            Permission::Files => ("Files", "change the files you opened with it"),
            Permission::Storage => ("Storage", "store a lot of data on this computer"),
            Permission::Protected => ("Protected media", "play protected video and music"),
            Permission::Widevine => ("Widevine", "download Widevine for that, once: a closed program by Google, about 20 MB"),
        }
    }
}

/// A page's question to the user.
#[derive(Debug, Clone)]
pub struct Ask {
    pub id: u64,
    pub site: String,
    pub wishes: Vec<Permission>,
    /// Shown only once the user wants to see it.
    pub quiet: bool,
    pub instead: Option<Instead>,
}

impl Ask {
    /// The number of the one question of a page about protected media that the browser asks itself.
    pub const PROTECTED: u64 = u64::MAX;
}

/// Instead of what a page wants: what the browser can do for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instead {
    /// Its engine cannot play protected media: Gecko.
    Gecko,
    /// Chromium can after a restart, Gecko now.
    Restart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Allow,
    Block,
    /// Neither: the page may ask again.
    NotNow,
}

/// An entry of a page's dropdown or menu that the UI draws.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuItem {
    Entry { label: String, enabled: bool, chosen: bool },
    Heading(String),
    Line,
}

/// alert(), confirm() and prompt().
#[derive(Debug, Clone, PartialEq)]
pub enum DialogKind {
    Alert,
    Confirm,
    /// With the text to start from.
    Prompt(String),
    /// The page has unsaved changes and is about to be left, or loaded again.
    Leave { reload: bool },
    /// A server wants to know who the user is. `name`: to start from, or none if only the password is asked for; `password`:
    /// one saved for it; `safe`: encrypted. The answer: the name and the password, a line each.
    Login { site: String, origin: String, name: Option<String>, password: String, safe: bool },
    /// Not the page's: about an extension. Without `no` it only tells.
    Question { title: String, yes: String, no: String },
}

/// An extension of Chromium's or Gecko's.
#[derive(Debug, Clone, PartialEq)]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub icon: Option<ExtensionIcon>,
    /// It has something to do when its button is pressed.
    pub button: bool,
    /// Switched on.
    pub on: bool,
    /// More of Gecko's, which the browser lists itself.
    pub more: Option<ExtensionMore>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExtensionMore {
    pub version: String,
    /// What it is for, in its own words.
    pub about: String,
    /// It has settings.
    pub options: bool,
    /// Why the engine does not let it run.
    pub broken: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExtensionIcon {
    File(std::path::PathBuf),
    Png(iced::widget::image::Handle),
}

/// How an extension's button looks while a certain page is on screen.
#[derive(Debug, Clone)]
pub struct ExtensionButton {
    pub id: String,
    pub icon: Option<ExtensionIcon>,
    /// Another one for a dark toolbar.
    pub dark: Option<ExtensionIcon>,
    pub badge: Option<Badge>,
    /// It has something to do on this page.
    pub on: bool,
}
pub use crate::remote::protocol::{Badge, Manage};

/// What the UI asks of a view.
#[derive(Debug, Clone)]
pub enum Command {
    /// Creates the view. `private`: no disk storage, nothing kept after the view closes.
    Open { private: bool },
    Navigate(String),
    Back,
    Forward,
    Reload,
    /// For something the browser has done, not the user (Chromium).
    Again,
    /// Also what is kept from before is fetched again.
    ReloadFresh,
    Stop,
    Print,
    /// Asks where to save the page.
    Save,
    /// Shows the developer tools, or closes them.
    DevTools,
    /// Size in physical pixels.
    Resize { width: u32, height: u32 },
    Zoom(f32),
    /// Fills the saved login with this name into the login field that had the keyboard; `None`: a new
    /// password, made up, into the new-password fields.
    FillLogin(Option<String>),
    /// Leaves the page's fullscreen (a video's, say).
    ExitFullscreen,
    Mute(bool),
    /// The button of the extension with this id was pressed.
    Extension(String),
    Input(Input),
    Find { query: String, forward: bool },
    StopFind,
    /// Shown in this window of ours, or hidden: hidden views may throttle or sleep.
    Visible(Option<iced::window::Id>),
    /// Nobody has looked at the page for long: it gives its memory back, if nothing is lost by that ([`Event::Slept`]).
    /// It comes back when it is shown, or loaded again.
    Sleep,
    /// Instead of an address for a new view: what [`Event::Slept`] has brought.
    Restore(String),
    /// The user clicked outside the page: its dropdowns and menus close.
    DismissPopups,
    /// Stay with the page there is.
    Stay,
    /// The answer to an [`Event::Ask`].
    Answer(u64, Answer),
    /// The site of the view's page must ask for this again.
    ForgetPermission(Permission),
    /// The entry picked in an [`Event::Menu`], if any.
    Pick(u64, Option<usize>),
    /// The end of an [`Event::Dialog`]: OK, with the text typed, or cancelled.
    Reply(u64, Option<String>),
    Close,
    /// Close unless the page has unsaved changes: [`Event::Closed`], or a question to the user first.
    AskClose,
}

/// Input for the page, in logical pixels relative to the page's top left corner.
#[derive(Debug, Clone)]
pub enum Input {
    MouseMove { x: f32, y: f32 },
    MouseButton { x: f32, y: f32, button: MouseButton, pressed: bool },
    Wheel { x: f32, y: f32, dx: f32, dy: f32 },
    MouseLeave,
    /// A key, as a Linux evdev code (layout-independent; the engine applies the keymap).
    Key { code: u32, pressed: bool },
}

#[derive(Debug, Clone, Copy)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    Back,
    Forward,
}

/// Keys of ours that web apps may want for themselves (an editor's Ctrl+S): the page gets them first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKey {
    Print,
    Save,
}

/// What a view tells the UI.
#[derive(Debug, Clone)]
pub enum Event {
    Url(String),
    Title(String),
    /// `None` when the page has finished loading.
    Progress(Option<f32>),
    /// How the connection to the page is protected; `None`: not encrypted.
    Connection(Option<Box<crate::certificate::Connection>>),
    /// The page had these keys and did nothing with them.
    Unused(PageKey),
    /// One of the browser's shortcuts, pressed in a page that has the keyboard (macOS).
    Chord(iced::keyboard::Key, iced::keyboard::Modifiers),
    /// A mouse button went down on the page, in its own window (macOS).
    Pressed,
    /// Search for this text, which the user selected on the page.
    Search(String),
    /// The user wants this address in a private tab.
    OpenPrivate(String),
    /// The user asked for the page's source, in its menu.
    Source,
    History { back: bool, forward: bool },
    /// How many trackers (distinct hosts) were blocked on the page so far.
    Blocked(u32),
    Find { matches: u32, active: u32 },
    /// The page wants a new window (a link with target=_blank, window.open), or the user wants a link
    /// in one (middle click, Ctrl+click: behind the tab on screen): open it as a tab.
    NewTab { url: String, behind: bool },
    /// The page wants a window of its own (window.open with window features), or the user wants a link in one
    /// (Shift+click, the page's menu).
    NewWindow(String),
    /// The engine shows the page itself, beneath our window, in this size (pixels) from the page
    /// area's top left corner: the UI leaves a hole there. Engines that do this send no frames.
    Painted(u32, u32),
    /// The page opened a dropdown or a menu (the engine shows those itself, too).
    PopupOpened(u64),
    PopupClosed(u64),
    /// The layer (CoreAnimation context) a helper process draws the page on; 0: none now. On Windows: its window.
    #[cfg(not(target_os = "linux"))]
    Layer(u32),
    /// The mouse cursor the page wants while the pointer is over it.
    Cursor(iced::mouse::Interaction),
    /// A download began, got further or ended (also after its tab was closed).
    Download(crate::downloads::Download),
    /// A tab opened for a page got a download instead: there is nothing in it.
    NothingToShow,
    /// The page wants something only the user can give.
    Ask(Ask),
    /// That question is settled or has become pointless.
    AskOver(u64),
    /// A page in Chromium asked for protected media. `clicked`: by then the user had clicked in it; `allowed`: the site
    /// may; `plays`: and it works. If not, the page was told "no".
    Protected { clicked: bool, allowed: bool, plays: bool },
    /// Gecko has looked for Widevine, and there is one (not from a view).
    Widevine(bool),
    /// A login field has the keyboard, at this box on the page (pixels). `names`: logins saved for
    /// its site. `fresh`: it wants a new password.
    LoginField { origin: String, at: [i32; 4], names: Vec<String>, fresh: bool },
    LoginFieldGone,
    /// A login form sent something the password manager does not know; `update`: a new password for a
    /// saved name.
    LoginSent { origin: String, username: String, password: String, update: bool },
    /// The site's icon, as PNG.
    Icon(Vec<u8>),
    /// The page went fullscreen (a video), or left it.
    Fullscreen(bool),
    /// Which extensions there are in Chromium, or in Gecko (not from a view).
    Extensions(EngineKind, Vec<Extension>),
    /// How an extension's button looks on this page.
    ExtensionButton(ExtensionButton),
    /// The engine has made a page itself (`view`), for this one or for an extension: it wants a tab. `behind`: the tab
    /// on screen stays. `alone`: nothing holds on to it, so that another engine may have it.
    Opened { view: ViewId, url: String, behind: bool, alone: bool, private: bool },
    /// An extension wants the page's tab in front.
    Activate,
    /// The answer to [`Engines::who_asks`] (not from a view).
    WouldAsk(Vec<ViewId>),
    /// The blocker has read its rules anew (not from a view).
    Rules,
    /// The browser was started once more, with this address (not from a view).
    OpenedAgain(Option<String>),
    /// The system asks the browser to quit: Cmd+Q, the Dock, logging out (not from a view).
    #[cfg(target_os = "macos")]
    Quit,
    /// Windows ends the program, without time for questions: the user signs out, or an update is being installed.
    #[cfg(windows)]
    Ended { update: bool },
    /// The page uses the camera, the microphone or the screen right now, or has stopped.
    Recording(bool),
    /// See [`Command::Sleep`]. With what is left of the page if its view is to be closed: a new one brings it back.
    Slept(Option<String>),
    /// An engine without a page may end (`Remotes::rest`), with its cookies.
    Rested(String),
    /// What protected media needs is being downloaded for the page, or no longer.
    Fetching(bool),
    /// What the page's site has been given (`true`) or refused.
    Permissions(Vec<(Permission, bool)>),
    /// The page opened a dropdown or menu that the UI must draw, at this box on the page (x, y, width,
    /// height in pixels).
    Menu { id: u64, at: [i32; 4], items: Vec<MenuItem> },
    /// The page shows a message and waits.
    Dialog { id: u64, kind: DialogKind, message: String },
    /// A page has a link for another program ("mailto:..."). `site`: whose it is; `clicked`: the user has just clicked or typed.
    Outside { site: String, url: String, clicked: bool },
    /// That menu or dialog has become pointless.
    Gone(u64),
    /// The site seems to have no https. `url`: its address without. `left`: the page before is gone
    /// already, from the screen if not from the history.
    NoHttps { url: String, left: bool },
    /// The page is gone: it crashed, or its engine cannot run.
    Crashed(String),
    /// The page closed itself.
    Closed,
}

/// The UI's handle to all engines.
pub struct Engines {
    events: mpsc::UnboundedSender<(ViewId, Event)>,
    chromium: Option<&'static crate::chromium::Chromium>,
    remotes: crate::remote::Remotes,
    /// Which engine each open view lives in.
    views: std::collections::HashMap<ViewId, EngineKind>,
    next: u64,
}

impl Engines {
    /// Starts the engine threads. Their events go to `events`.
    pub fn start(events: mpsc::UnboundedSender<(ViewId, Event)>) -> Self {
        let chromium = crate::chromium::get();
        if let Some(c) = chromium {
            c.set_events(events.clone());
        }
        Self { events: events.clone(), chromium, remotes: crate::remote::Remotes::new(events), views: Default::default(), next: 1 }
    }

    pub fn open(&mut self, engine: EngineKind, private: bool) -> ViewId {
        let id = ViewId(self.next);
        self.next += 1;
        self.views.insert(id, engine);
        match engine {
            EngineKind::Chromium => self.send(id, Command::Open { private }),
            _ => self.remotes.open(id, engine, private),
        }
        id
    }

    /// Takes a page that Gecko has made itself ([`Event::Opened`]).
    pub fn adopt(&mut self, view: ViewId, private: bool) {
        self.views.insert(view, EngineKind::Gecko);
        self.remotes.adopt(view, (EngineKind::Gecko, private));
    }

    /// Does something with an extension of Gecko's.
    /// Has Gecko download Widevine, or a newer one: see [`Event::Widevine`].
    pub fn fetch_widevine(&mut self) {
        self.remotes.fetch_widevine();
    }

    /// Whether Gecko runs without a tab.
    pub fn is_idle(&self) -> bool {
        self.remotes.is_idle()
    }

    /// Ends Gecko if it has no tab and nothing else to do.
    pub fn rest(&mut self) {
        self.remotes.rest();
    }

    pub fn rested(&mut self, cookies: String) {
        self.remotes.rested(cookies);
    }

    pub fn manage(&mut self, id: String, what: Manage) {
        self.remotes.manage(id, what);
    }

    pub fn send(&mut self, view: ViewId, command: Command) {
        let engine = self.views.get(&view).copied();
        if matches!(command, Command::Close) {
            self.views.remove(&view);
        }
        match (engine, self.chromium) {
            (Some(EngineKind::Chromium), Some(chromium)) => chromium.send(view, command),
            (Some(_), _) if engine != Some(EngineKind::Chromium) => self.remotes.send(view, command),
            (Some(EngineKind::Chromium), None) if matches!(command, Command::Open { .. }) => {
                let _ = self.events.unbounded_send((view, crate::chromium::unavailable()));
            }
            _ => {}
        }
    }

    /// Asks a page to close; whether its engine can.
    pub fn ask_close(&mut self, view: ViewId) -> bool {
        let can = match self.views.get(&view) {
            Some(EngineKind::Chromium) => self.chromium.is_some(),
            engine => engine == Some(&EngineKind::Gecko),
        };
        if can {
            self.send(view, Command::AskClose);
        }
        can
    }

    /// Finds out which pages may have unsaved changes; whether there is anybody to ask.
    pub fn who_asks(&self) -> bool {
        if let Some(c) = self.chromium {
            match self.remotes.who_asks() {
                Some(others) => drop(std::thread::spawn(move || c.who_asks(others()))),
                None => c.who_asks(vec![]),
            }
        }
        self.chromium.is_some()
    }

    /// Closes every view. What is returned waits for the engines in helper processes.
    pub fn close_all(&mut self) -> impl FnOnce() + Send + 'static {
        for view in self.views.keys().copied().collect::<Vec<_>>() {
            self.send(view, Command::Close);
        }
        self.remotes.quit()
    }

    pub fn cancel_download(&mut self, id: u64) {
        if !self.remotes.cancel_download(id) {
            if let Some(chromium) = &self.chromium {
                chromium.cancel_download(id);
            }
        }
    }

    /// Passes settings on to the engines in helper processes.
    pub fn configure(&mut self, rules: crate::remote::Rules) {
        self.remotes.configure(rules);
    }
}
