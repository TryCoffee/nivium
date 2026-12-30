//! The contract between the browser UI and its engines.
//!
//! Every tab owns one *view* in one engine. The UI sends [`Command`]s; engines answer with
//! [`Event`]s on a channel the UI listens to. Pages are windows in our own Wayland compositor
//! (`chromium/compositor.rs`), which passes them on to the desktop: the UI never draws them, it only
//! leaves room ([`Event::Painted`]).
//!
//! The UI thread never waits for an engine (`engines.rs`). On Linux Chromium's own program includes this file, too: there
//! these go between the two as they are (`chromium/wire.rs`), but for what neither has to do with, which is marked.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

    /// Whether the user can hide parts of its pages.
    pub fn hides(self) -> bool {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ViewId(pub u64);

/// Something a page must ask the user for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, Serialize, Deserialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Instead {
    /// Its engine cannot play protected media: Gecko.
    Gecko,
    /// Chromium can after a restart, Gecko now.
    Restart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Answer {
    Allow,
    Block,
    /// Neither: the page may ask again.
    NotNow,
}

/// An entry of a page's dropdown or menu that the UI draws.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MenuItem {
    Entry { label: String, enabled: bool, chosen: bool },
    Heading(String),
    Line,
}

/// alert(), confirm() and prompt().
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtensionMore {
    pub version: String,
    /// What it is for, in its own words.
    pub about: String,
    /// It has settings.
    pub options: bool,
    /// Why the engine does not let it run.
    pub broken: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ExtensionIcon {
    File(std::path::PathBuf),
    #[serde(skip)]
    Png(iced::widget::image::Handle),
}

/// How an extension's button looks while a certain page is on screen.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionButton {
    pub id: String,
    pub icon: Option<ExtensionIcon>,
    /// Another one for a dark toolbar.
    pub dark: Option<ExtensionIcon>,
    pub badge: Option<Badge>,
    /// It has something to do on this page.
    pub on: bool,
}
pub use crate::remote::protocol::Badge;

/// What the user wants of Chromium's pages in general.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Privacy {
    /// Cookies and storage of other sites embedded in a page are blocked,
    pub block_cookies: bool,
    /// except on pages of these sites (as in `site::site`).
    pub allowed: Vec<String>,
    pub https_only: bool,
    pub resist_fingerprinting: bool,
    /// Sites (as above) that get the true values.
    pub fingerprinting_allowed: Vec<String>,
    /// Not privacy, but a profile's setting like the others: pages, menus and dialogs are dark.
    pub dark: bool,
}

impl Privacy {
    /// Before the settings are known.
    pub const FIRST: Self = Self { block_cookies: true, allowed: vec![], https_only: true, resist_fingerprinting: true, fingerprinting_allowed: vec![], dark: false };
}

/// What the UI asks of a view.
#[derive(Debug, Clone, Serialize, Deserialize)]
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
    #[serde(skip)]
    Input(Input),
    Find { query: String, forward: bool },
    StopFind,
    /// The user hides parts of the page: answered by [`Event::Hiding`].
    Hide(Hide),
    /// Shown in this window of ours, or hidden: hidden views may throttle or sleep.
    #[serde(skip)]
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

/// What the user does to hide parts of a page for good (`parts.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Hide {
    /// They are about to point at something: the page marks what is under the pointer, and a click hides it.
    Choose,
    /// The same, beginning with what is at this place, as [`Event::HideHere`] has told it.
    At([f32; 2]),
    /// What was hidden last is to take the box around it along.
    Wider,
    Back,
    Done,
}

impl Hide {
    /// As `parts.js` calls it.
    pub fn step(self) -> (&'static str, [f32; 2]) {
        match self {
            Hide::Choose => ("choose", [0.0; 2]),
            Hide::At(place) => ("at", place),
            Hide::Wider => ("wider", [0.0; 2]),
            Hide::Back => ("back", [0.0; 2]),
            Hide::Done => ("done", [0.0; 2]),
        }
    }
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageKey {
    Print,
    Save,
}

/// What a view tells the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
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
    #[serde(skip)]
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
    /// The user wants to hide what is at this place, says the page's menu: a [`Command::Hide`] is to follow.
    HideHere([f32; 2]),
    /// All that has been hidden since then, as selectors (`parts::is_one`), and whether the last one can take more along.
    Hiding { parts: Vec<String>, wider: bool },
    /// The user is done with it, or the page is gone.
    HideOver,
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
    #[serde(skip)]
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
    /// The answer to `Engines::who_asks` (not from a view).
    WouldAsk(Vec<ViewId>),
    /// The blocker has read its rules anew (not from a view).
    Rules,
    /// An engine does not answer any more, or does again (not from a view): see `Engines::is_stuck`.
    Stuck,
    /// The user has had the page's engine ended, and its view is gone: the page loads again, in a new one.
    Restarted,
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
    /// This page is one to warn the user of: it was not opened (`blocker::Verdict::Barred`).
    Barred(String),
    /// The page is gone: it crashed, or its engine cannot run.
    Crashed(String),
    /// The page closed itself.
    Closed,
}
