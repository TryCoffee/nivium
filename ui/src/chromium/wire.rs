//! What the browser (`near.rs`) and Chromium's own program (`far.rs`) tell each other on Linux: one JSON message per line, on
//! that program's standard input and output. Both come from the same build, so this may change at any time. Pages do not go
//! this way, nor does their input: see `engines/protocol.rs`.

use crate::engine::{Command, Event, Privacy, ViewId};
use crate::http::{Answer, Part, Request};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub enum ToChromium {
    /// The first one.
    Start(Start),
    /// How large the next page's window is to be at first: see `compose::LAST_SIZE`.
    Size(u64),
    Do(ViewId, Command),
    /// The page is on screen again.
    Shown(ViewId),
    /// A saved login, or a new password, for the login field that had the keyboard, if the page is still of this origin.
    Fill { view: ViewId, origin: String, username: Option<String>, password: String },
    CancelDownload(u64),
    /// For an [`Event::WouldAsk`], together with these.
    WhoAsks(Vec<ViewId>),
    Privacy(Privacy),
    Blocker(Blocker),
    /// The filter lists have been read anew.
    Rules,
    /// The name of the user's search engine.
    Search(String),
    /// This site may come without encryption.
    Plain(String),
    /// This site opens without a warning.
    Opened(String),
    /// Whether sites may ask for protected media.
    Protected(bool),
    /// The window in use, as other programs may refer to it: see `pick::window`.
    Window(Option<String>),
    /// A request of the browser's own; `on`: also at another address, if it is sent there.
    Ask { number: u64, wanted: Request, on: bool },
    /// A download of the browser's own.
    Get { number: u64, url: String },
    /// It is not wanted any more.
    Enough(u64),
    /// Answers [`FromChromium::Tools`].
    Ready,
    /// Answered with [`FromChromium::Pong`], by the thread that all pages need.
    Ping,
    /// Is anything still going on? If not: [`FromChromium::Rested`].
    Rest,
    Quit,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Start {
    /// Our compositor's name.
    pub socket: String,
    /// Its downloads get numbers from here on: those of one that ran before are still in the user's list.
    pub number: u64,
    /// It has Widevine.
    pub widevine: bool,
    pub blocker: Blocker,
    pub privacy: Privacy,
    pub search: String,
    pub plain: Vec<String>,
    pub opened: Vec<String>,
    pub protected: bool,
    pub window: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Blocker {
    pub on: bool,
    pub allowed: Vec<String>,
    /// What the user has hidden.
    pub parts: crate::parts::Parts,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum FromChromium {
    /// It is there; whether it can protect from fingerprinting.
    Up(bool),
    Event(ViewId, Event),
    /// A login field has the keyboard: [`Event::LoginField`], once it is known what is saved.
    LoginField { view: ViewId, origin: String, at: [i32; 4], typed: String, fresh: bool },
    /// A login form was sent.
    LoginSent { view: ViewId, origin: String, username: String, password: String },
    /// Where the link under the pointer leads.
    Link(ViewId, String),
    /// The developer tools of this page are about to open. They wait for [`ToChromium::Ready`]: their window does not say
    /// what it is, so our compositor has to know first.
    Tools(ViewId),
    Dismiss(ViewId),
    Forget(ViewId),
    Refocus(ViewId),
    Answered { number: u64, answer: Result<Answer, String> },
    Part { number: u64, part: Part },
    Rested,
    /// See [`ToChromium::Ping`].
    Pong,
}
