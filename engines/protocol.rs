// What the browser and an engine's helper process tell each other: one JSON message per line, on the
// helper's standard input and output. The helpers: engines/gecko, and UI/Qt/BrowserHelper.cpp in our Ladybird.
//
// Pages themselves do not go this way. A helper is a Wayland client of the browser's own compositor:
// one window per view, with the app id "browser-view-N". Input comes to it there, too. On macOS there is no such
// thing: the helper says which layer (CoreAnimation context) its page is drawn on, and input goes this way. On Windows
// the helper's window becomes a child of the browser's, and gets its input from the system.

use serde::{Deserialize, Serialize};

pub const APP_ID_PREFIX: &str = "browser-view-";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ToHelper {
    /// Save everything and end.
    Quit,
    /// Answered with [`FromHelper::Pong`], by the thread that all pages need.
    Ping,
    /// Makes the view. Its window appears with the first address.
    Open(u64),
    Navigate(u64, String),
    Back(u64),
    Forward(u64),
    Reload(u64),
    // What the browser asks only of helpers that can do it (Gecko's): from here ...
    ReloadFresh(u64),
    Stop(u64),
    /// The page gives its memory back, if nothing is lost by that: a [`FromHelper::Slept`] tells, and it is closed.
    Sleep(u64),
    /// Instead of an address for a new view: what such a page has left behind.
    Restore { view: u64, kept: String },
    /// Nothing is open: is anything still going on? A [`FromHelper::Rested`] says that it may end.
    Rest,
    /// The cookies from such a message, for the next one.
    Cookies(String),
    Mute(u64, bool),
    ExitFullscreen(u64),
    /// Searches in the page; answered by [`FromHelper::Found`].
    Find { view: u64, query: String, forward: bool },
    StopFind(u64),
    /// The user hides parts of the page; `step` as in `parts.js`, `at` from a [`FromHelper::HideHere`].
    Hide { view: u64, step: String, at: [f32; 2] },
    /// Close the page, unless it objects and the user stays: [`FromHelper::Closed`] once it may go.
    AskClose(u64),
    /// Which pages may object to that? For a [`FromHelper::WouldAsk`].
    WhoAsks,
    /// Open the developer tools, or close them.
    Tools(u64),
    /// Save the page: a [`FromHelper::Save`] follows.
    Save(u64),
    /// Where the page goes at first: the browser takes it from there. None: the user does not want to.
    SaveAs { view: u64, id: u64, path: Option<std::path::PathBuf> },
    /// Print the page: a [`FromHelper::Print`] follows.
    Print(u64),
    /// How to print, or not at all.
    Printout { view: u64, id: u64, how: Option<Printout> },
    /// Which of the browser's windows shows the view, by a number of its own.
    Window(u64, u64),
    /// The button of the extension with this id was pressed.
    Extension(u64, String),
    /// Closes an extension's popup.
    Dismiss(u64),
    /// The answer to a [`FromHelper::Ask`]; none: not now.
    Allow { view: u64, id: u64, yes: Option<bool> },
    /// What became of a [`FromHelper::Notify`].
    Notified { id: u64, what: Notice },
    /// The site of the page must ask for this again.
    AskAgain { view: u64, what: Wish },
    /// A login the user picked for the field of a [`FromHelper::LoginField`] of this origin; without a name: a new password.
    Login { view: u64, origin: String, username: Option<String>, password: String },
    Manage { id: String, what: Manage },
    /// For a [`FromHelper::Page`]: CSS (a rule per line), whether to report (more) class names and ids, the
    /// rules that are no CSS, and the script to run before any of the page's.
    Page { ask: u64, css: String, watch: bool, special: Vec<String>, script: String },
    /// The answer to [`FromHelper::Address`]: another address, or none; or it is not to be asked for. `limits`: what the page may
    /// not load, as a Content-Security-Policy. `names`: this cannot be said without the other names of the server, ask again.
    Address { ask: u64, url: Option<String>, stop: bool, limits: Option<String>, names: bool },
    // ... to here.
    Zoom(u64, f32),
    /// Hidden views must not draw: nobody takes their frames.
    Visible(u64, bool),
    Close(u64),
    /// Whether pages should be dark.
    Dark(bool),
    /// Fetch everything over https, except from this computer and its network.
    HttpsOnly(bool),
    /// Block trackers, except on these sites.
    Trackers { on: bool, allowed: Vec<String> },
    /// Cookies and storage of other sites embedded in a page: blocked, except on these sites.
    ForeignCookies { block: bool, allowed: Vec<String> },
    /// Protection from fingerprinting, except on these sites.
    Fingerprinting { resist: bool, allowed: Vec<String> },
    /// Whether sites may ask to play protected video and music. If not, the module for it is deleted.
    ProtectedMedia(bool),
    /// Gecko: download what protected media needs, or a newer one. For a [`FromHelper::Widevine`].
    FetchWidevine,
    /// An entry of a [`FromHelper::Menu`] was picked, or none.
    Picked { view: u64, id: u64, item: Option<usize> },
    /// A [`FromHelper::Dialog`] was closed: with OK (and what was typed), or cancelled.
    Answered { view: u64, id: u64, text: Option<String> },
    /// Stop a [`FromHelper::Download`].
    CancelDownload(u64),
    /// Files for a [`FromHelper::Files`]; none: cancelled.
    Files { view: u64, id: u64, paths: Vec<std::path::PathBuf> },
    /// macOS: the page area's size in pixels, how many pixels a point has, and where its top left corner is on
    /// the screen, in points.
    Place { view: u64, width: u32, height: u32, scale: f64, at: [f64; 2] },
    /// macOS. On Windows only [`Input::Focus`].
    Input { view: u64, input: Input },
    /// Windows: the page belongs into this window of the browser's, there (x, y, width, height; pixels); none: into none.
    /// `under`: something of the browser's is over it, so that the system must give it no input.
    /// `on` is a frame of the browser's for this page alone, `window` the one that frame is in.
    Put { view: u64, on: Option<u64>, window: u64, at: [i32; 4], under: bool },
    /// Windows: the browser's own shortcuts, which are not for the page: a [`FromHelper::Chord`] tells of each.
    Chords(Vec<Chord>),
}

/// A key, as pages call it, or its letter; `keys`: as for [`Input`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chord {
    pub key: String,
    pub keys: u8,
}

/// What the user does with an extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Manage {
    /// Only asks which there are.
    List,
    On,
    Off,
    Remove,
    /// Opens its settings.
    Options,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum PageKey {
    Print,
    Save,
}

/// A PDF to make, in millimetres. `margins`: top, right, bottom, left.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Printout {
    pub path: std::path::PathBuf,
    pub paper: [f64; 2],
    pub margins: [f64; 4],
}

/// Places are in points from the page area's top left corner. `keys`: Shift 1, Ctrl 2, Alt 4, Cmd 8.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Input {
    Motion { x: f64, y: f64, keys: u8 },
    Leave,
    /// `button`: left 0, middle 1, right 2, back 3, forward 4. `clicks`: 2 for the second of a double click.
    Button { x: f64, y: f64, button: u8, pressed: bool, clicks: u8, keys: u8 },
    Wheel { x: f64, y: f64, dx: f64, dy: f64, keys: u8 },
    /// `code`: the Mac's own. `text`: what it types; `plain`: what it would without Ctrl and Cmd.
    Key { code: u16, pressed: bool, repeat: bool, text: String, plain: String, keys: u8 },
    Focus(bool),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum FromHelper {
    /// See [`ToHelper::Ping`].
    Pong,
    Url(u64, String),
    Title(u64, String),
    /// `None`: loaded.
    Progress(u64, Option<f32>),
    History { view: u64, back: bool, forward: bool },
    /// `behind`: the tab on screen stays.
    NewTab { view: u64, url: String, behind: bool },
    /// How the page is encrypted: the protocol, and the certificates (hexadecimal), the site's first. `mixed`: parts of it
    /// are not. `problem`: what is wrong. Neither protocol nor problem: it is not encrypted.
    Connection { view: u64, protocol: String, chain: Vec<String>, mixed: bool, problem: Option<Problem> },
    /// Where the link under the pointer leads, or nothing.
    Link(u64, String),
    /// A login field has the keyboard, at this box on the page, in pixels. `typed`: the beginning of a name. `fresh`: it
    /// wants a new password.
    LoginField { view: u64, origin: String, at: [i32; 4], typed: String, fresh: bool },
    LoginFieldGone(u64),
    /// What a login form sends.
    LoginSent { view: u64, origin: String, username: String, password: String },
    /// The page must ask the user for these. Withdrawn by [`FromHelper::Gone`]. `quiet`: nobody has clicked in the page
    /// yet, so that it only shows that there is a question.
    Ask { view: u64, id: u64, site: String, wishes: Vec<Wish>, #[serde(default)] quiet: bool },
    /// What protected media needs is being downloaded for the page, or no longer.
    Fetching(u64, bool),
    /// It has looked, and there is one.
    Widevine(bool),
    /// What the page's site has been given (true) or refused.
    Permissions { view: u64, list: Vec<(Wish, bool)> },
    /// The page uses the camera or the microphone.
    Recording(u64, bool),
    /// See [`ToHelper::Sleep`]. `kept`: for a [`ToHelper::Restore`].
    Slept { view: u64, kept: String },
    /// See [`ToHelper::Rest`]. The cookies that sites have set until the browser ends: only the engine's memory has them.
    Rested(String),
    /// Linux: the page has been out of sight for some seconds, and keeps its size whatever its window's is: that may be
    /// tiny until the page is shown again, and what the window has drawn goes.
    Small(u64),
    /// Linux: the page is shown again, and has drawn itself: its window was blank until now.
    Whole(u64),
    /// A page's or an extension's notification. `site`: where it is from, empty for an extension; `icon`: a PNG,
    /// hexadecimal, or nothing; `stays`: until the user closes it.
    Notify { id: u64, site: String, title: String, text: String, icon: String, silent: bool, stays: bool },
    NotifyOver(u64),
    /// How many hosts were blocked on the page.
    Blocked(u64, u32),
    /// The page opened a dropdown or a menu, which the browser draws: at this box on the page, in
    /// pixels.
    Menu { view: u64, id: u64, at: [i32; 4], items: Vec<Item> },
    /// The site's icon: a PNG, hexadecimal.
    Icon(u64, String),
    /// A download began, got further or ended. `state`: "running", "done", "cancelled" or "failed".
    Download { id: u64, path: std::path::PathBuf, received: u64, total: Option<u64>, state: String },
    /// alert(), confirm() or prompt().
    Dialog { view: u64, id: u64, kind: DialogKind, message: String },
    Files { view: u64, id: u64, many: bool, folder: bool, extensions: Vec<String> },
    /// The pages that may have unsaved changes.
    WouldAsk(Vec<u64>),
    /// A key of the browser's that web apps may want for themselves, left alone by the page.
    Unused(u64, PageKey),
    /// The page is to be saved, under this name if the user likes it: a [`ToHelper::SaveAs`] answers.
    Save { view: u64, id: u64, name: String },
    /// The end of a [`ToHelper::SaveAs`] that named a place. `ok`: the page is there.
    Saved { view: u64, id: u64, ok: bool },
    /// The page wants to be printed (or the user wants it): a [`ToHelper::Printout`] answers, once the user has said how.
    Print { view: u64, id: u64, title: String },
    /// The end of a [`ToHelper::Printout`]. `ok`: the PDF is there.
    Printed { view: u64, id: u64, ok: bool },
    /// A page has a link for another program ("mailto:..."). `site`: whose it is; `clicked`: the user has just clicked or typed.
    Outside { view: u64, site: String, url: String, clicked: bool },
    /// The page went fullscreen (a video), or left it.
    Fullscreen(u64, bool),
    Found { view: u64, matches: u32, active: u32 },
    /// The user wants to hide what is at this place on the screen, says the page's menu.
    HideHere(u64, [f32; 2]),
    /// What has been hidden since then, and whether the last one can take more along.
    Hiding { view: u64, parts: Vec<String>, wider: bool },
    HideOver(u64),
    /// What to hide in the document at `url`, inside the tab's `page`: nothing seen in it yet, or these class
    /// names (by spaces) and ids (by lines). Answered by [`ToHelper::Page`].
    Page { ask: u64, page: String, url: String, classes: String, ids: String },
    /// Before anything is asked for (`kind`: "document", "sub_frame", "script", ...): may it be, is there something to give the
    /// page in its place, are there tracking codes in its address, what may it load? `source`: who asks for it, or leads there.
    /// `names`: the other names of its server, if they are known.
    Address { ask: u64, view: Option<u64>, page: String, url: String, source: String, kind: String, method: String, names: Option<Vec<String>> },
    /// macOS: the CoreAnimation context the page is drawn in; 0: none now. Windows: the page's window.
    Layer(u64, u32),
    /// Windows: a mouse button was pressed on the page.
    Pressed(u64),
    Chord(u64, Chord),
    /// macOS: the pointer the page wants, by its name in CSS.
    Cursor(u64, String),
    /// The helper has made the page `new` itself, for one that keeps hold of the window it opens, or for an extension: it
    /// wants a tab, after that of `view` if there is one. `behind`: the tab on screen stays. `alone`: nothing holds on to
    /// it, so that it may as well be opened in another engine.
    Opened { view: u64, new: u64, url: String, behind: bool, alone: bool },
    /// An extension wants this tab in front.
    Activate(u64),
    /// Which extensions there are.
    Extensions(Vec<Extension>),
    /// How an extension's button looks while this view is on screen. `icon`: a PNG, hexadecimal; `dark`: another one for a
    /// dark toolbar.
    Button { view: u64, extension: String, title: String, icon: Option<String>, dark: Option<String>, badge: Option<Badge>, on: bool },
    /// An extension's popup over the page opened, or closed.
    Popup(u64, bool),
    /// A menu, dialog or picker has become pointless.
    Gone { view: u64, id: u64 },
    /// The page crashed, or closed itself.
    Crashed(u64, String),
    Closed(u64),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DialogKind {
    Alert,
    Confirm,
    /// With the text to start from.
    Prompt(String),
    /// The page has unsaved changes and is about to be left, or loaded again.
    Leave { reload: bool },
    /// A server wants to know who the user is, before it sends anything. `site`: as shown; `name`: to start from, or
    /// none if only the password is asked for; `safe`: encrypted. Answered with the name and the password, a line each.
    Login { site: String, origin: String, name: Option<String>, safe: bool },
    /// Not the page's: about an extension. Without `no` it only tells.
    Question { title: String, yes: String, no: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wish {
    Camera,
    Microphone,
    Notifications,
    /// To play protected video and music.
    Protected,
    /// To download the module for that first.
    Widevine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Notice {
    Shown,
    Clicked,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Problem {
    /// The site's certificate is not in order: the engine shows a warning in its place, or the user went on.
    Certificate,
    /// The page did not load.
    NotLoaded,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub version: String,
    /// What it is for, in its own words.
    pub about: String,
    /// A PNG, hexadecimal.
    pub icon: Option<String>,
    pub on: bool,
    /// It has a button.
    pub button: bool,
    /// It has settings.
    pub options: bool,
    /// Why the engine does not let it run.
    pub broken: Option<String>,
}

/// A word or number on an extension's button. Colours: red, green, blue, alpha.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Badge {
    pub text: String,
    pub back: [u8; 4],
    pub front: [u8; 4],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Item {
    Entry { label: String, enabled: bool, chosen: bool },
    Heading(String),
    Line,
}
