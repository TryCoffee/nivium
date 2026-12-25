//! What the browser asks the sync server (`server/src/web.rs` has the protocol).

use super::code::Secret;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Default)]
pub struct Request {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
    pub patience: Duration,
}

#[derive(Debug, Clone, Default)]
pub struct Answer {
    pub status: u16,
    pub etag: String,
    pub body: Vec<u8>,
}

/// How a request gets to the server and its answer back: Chromium's network stack, or a test's. An error is what
/// went wrong in words.
pub type Wire = Arc<dyn Fn(Request) -> Result<Answer, String> + Send + Sync>;

#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    /// No connection, and why.
    Offline(String),
    /// The server does not know us: deleted from another computer, or the server lost it.
    Gone,
    Password,
    Crowded,
    Full,
    /// Written by a newer version of the browser.
    Newer,
    /// Not what one of our computers wrote.
    Damaged,
    /// Others were faster, again and again.
    Busy,
    /// It answers, but not as a sync server does.
    Strange(u16),
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Trouble::Offline(why) => write!(f, "The server cannot be reached: {why}."),
            Trouble::Gone => f.write_str("The server has nothing of yours any more. Somebody deleted it on another computer, or the server was set up anew."),
            Trouble::Password => f.write_str("That is not the server's password."),
            Trouble::Crowded => f.write_str("As many people use the server as it allows."),
            Trouble::Full => f.write_str("The server has no more room for you."),
            Trouble::Newer => f.write_str("Another computer has a newer version of the browser. Update this one, too."),
            Trouble::Damaged => f.write_str("What is on the server cannot be read."),
            Trouble::Busy => f.write_str("The server is busy."),
            Trouble::Strange(404) => f.write_str("There is no sync server at this address."),
            Trouble::Strange(status) => write!(f, "The server does not answer as it should ({status})."),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct List {
    pub count: u64,
    pub parts: BTreeMap<String, u64>,
}

#[derive(Clone)]
pub struct Server {
    /// With a "/" at its end.
    pub address: String,
    pub secret: Secret,
    pub wire: Wire,
}

/// What came of putting something there.
#[derive(Debug, PartialEq)]
pub enum Put {
    Done(u64),
    /// Somebody else has changed it: it is at this version now (0: gone).
    Changed(u64),
}

impl Server {
    fn ask(&self, method: &'static str, place: &str, more: Vec<(&'static str, String)>, body: Vec<u8>, patience: u64) -> Result<Answer, Trouble> {
        let mut headers = vec![("Authorization", format!("Bearer {}", self.secret.token()))];
        headers.extend(more);
        let url = format!("{}v1/{}{place}", self.address, self.secret.vault());
        let answer = (self.wire)(Request { method, url, headers, body, patience: Duration::from_secs(patience) }).map_err(Trouble::Offline)?;
        match answer.status {
            401 => Err(Trouble::Gone),
            507 => Err(Trouble::Full),
            // A web server in front whose sync server is not running, or is being restarted.
            502..=504 => Err(Trouble::Offline("it is not running".into())),
            _ => Ok(answer),
        }
    }

    pub fn create(&self, password: &str) -> Result<(), Trouble> {
        // A header takes no others; it cannot be right then, either.
        if !password.trim().bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Trouble::Password);
        }
        let answer = self.ask("PUT", "", vec![("Nivium-Password", password.trim().to_owned())], vec![], 30)?;
        match (answer.status, &answer.body[..]) {
            (201, _) => Ok(()),
            (403, b"password") => Err(Trouble::Password),
            (403, b"crowded") => Err(Trouble::Crowded),
            (status, _) => Err(Trouble::Strange(status)),
        }
    }

    /// What there is. With `after`, the count it had before, the answer waits until that has changed, or for a minute.
    pub fn list(&self, after: Option<u64>) -> Result<List, Trouble> {
        let place = after.map(|n| format!("?after={n}")).unwrap_or_default();
        let answer = self.ask("GET", &place, vec![], vec![], 75)?;
        serde_json::from_slice(&answer.body).ok().filter(|_| answer.status == 200).ok_or(Trouble::Strange(answer.status))
    }

    /// A part, opened, with its version.
    pub fn get(&self, part: &str) -> Result<Option<(u64, Vec<u8>)>, Trouble> {
        let answer = self.ask("GET", &format!("/{part}"), vec![], vec![], 60)?;
        match answer.status {
            200 => {
                let version = answer.version()?;
                self.secret.open(part, &answer.body).map(|data| Some((version, data))).ok_or(Trouble::Damaged)
            }
            404 => Ok(None),
            status => Err(Trouble::Strange(status)),
        }
    }

    /// Puts a part there in place of the version `seen` (0: there was none).
    pub fn put(&self, part: &str, seen: u64, data: &[u8]) -> Result<Put, Trouble> {
        let answer = self.ask("PUT", &format!("/{part}"), vec![("If-Match", format!("\"{seen}\""))], self.secret.seal(part, data), 60)?;
        match answer.status {
            204 => answer.version().map(Put::Done),
            412 => answer.version().map(Put::Changed),
            413 => Err(Trouble::Full),
            status => Err(Trouble::Strange(status)),
        }
    }

    pub fn delete(&self, part: &str, seen: u64) -> Result<(), Trouble> {
        self.ask("DELETE", &format!("/{part}"), vec![("If-Match", format!("\"{seen}\""))], vec![], 30).map(drop)
    }

    pub fn delete_all(&self) -> Result<(), Trouble> {
        match self.ask("DELETE", "", vec![], vec![], 30) {
            Ok(Answer { status: 204, .. }) | Err(Trouble::Gone) => Ok(()),
            Ok(answer) => Err(Trouble::Strange(answer.status)),
            Err(trouble) => Err(trouble),
        }
    }
}

impl Answer {
    /// The number in the ETag. (Web servers in front may mark it as "weak" when they compress.)
    fn version(&self) -> Result<u64, Trouble> {
        self.etag.trim_start_matches("W/").trim_matches('"').parse().map_err(|_| Trouble::Strange(self.status))
    }
}
