//! What CEF does not show, and only our own build of it tells (`engines/cef/fingerprint.patch`): the
//! WebSockets of pages, and the real names of servers. A tracker may stand behind a name of the site
//! itself (metrics.shop.com): DNS gives it away, with an alias (CNAME) such as shop.tracker.net.

use super::{Event, count_blocked, own, page_of, with_tab};
use crate::blocker::{self, Verdict};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// A request that has to be decided on.
#[derive(Clone)]
pub struct Asked {
    /// CEF's number of the tab's page; `None`: from a worker that belongs to no page.
    pub tab: Option<i32>,
    pub url: String,
    pub page: String,
    pub source: String,
    pub kind: &'static str,
    pub method: String,
}

impl Asked {
    /// What the rules say; `Wait` also while the names of the server are looked up.
    pub fn now(&self) -> Verdict {
        let mut verdict = blocker::check(&self.url, &self.page, &self.source, self.kind, &self.method);
        // The tab's own page always loads.
        if verdict == Verdict::Allow && self.kind != "document" && let Some(host) = self.host_to_look_up() {
            verdict = match known(&host) {
                Some(names) => self.by_names(&names),
                None => Verdict::Wait,
            };
        }
        if verdict.blocks() {
            count_blocked(self.tab, &self.page, &self.url);
        }
        verdict
    }

    /// The tab is to show a warning in place of this page.
    pub fn warn(&self) {
        if let Some(tab) = self.tab {
            with_tab(tab, |shared, id, view| {
                view.hoping = None;
                shared.send(id, Event::Barred(self.url.clone()));
            });
        }
    }

    /// After `Wait`: calls `answer` once it is known what becomes of the request.
    pub fn later(self, answer: impl FnOnce(Verdict) + Send + 'static) {
        blocker::when_ready(move || match self.host_to_look_up() {
            Some(host) if known(&host).is_none() => {
                let asked = self.clone();
                look_up(host, &self, Box::new(move |names| {
                    let mut verdict = blocker::check(&asked.url, &asked.page, &asked.source, asked.kind, &asked.method);
                    if !verdict.blocks() && asked.by_names(names).blocks() {
                        verdict = Verdict::Block;
                    }
                    if verdict.blocks() {
                        count_blocked(asked.tab, &asked.page, &asked.url);
                    }
                    answer(verdict);
                }));
            }
            // By now all is there, or will not come.
            _ => answer(self.now()),
        });
    }

    fn by_names(&self, names: &[String]) -> Verdict {
        let blocked = blocker::check_names(&self.url, names, &self.page, &self.source, self.kind, &self.method);
        if blocked { Verdict::Block } else { Verdict::Allow }
    }

    /// The server's name, if there may be another one behind it. Not that of the page itself.
    fn host_to_look_up(&self) -> Option<String> {
        if FIND.is_none() || crate::site::is_local(&self.url) {
            return None;
        }
        let url = url::Url::parse(&self.url).ok()?;
        let host = url.domain()?;
        let page = url::Url::parse(&self.page).ok();
        let other = page.as_ref().and_then(|p| p.host_str()) != Some(host);
        (other && blocker::wants_names(&self.url, &self.page, &self.source, self.kind)).then(|| host.to_owned())
    }
}

// ---------------------------------------------------------------- names

type Found = extern "C" fn(*mut c_void, *const c_char);
type Find = extern "C" fn(c_int, *const c_char, *const c_char, *const c_char, Found, *mut c_void);
type Waiting = Box<dyn FnOnce(&[String]) + Send>;

// SAFETY: the function has this signature.
static FIND: LazyLock<Option<Find>> = LazyLock::new(|| own(c"cef_find_host_names").map(|f| unsafe { std::mem::transmute::<*mut c_void, Find>(f) }));

/// How long names are remembered, in memory only; and that there was no answer (with a proxy there
/// never is one: this computer does not look names up then).
const KEEP: Duration = Duration::from_secs(3600);
const KEEP_NOTHING: Duration = Duration::from_secs(60);
/// More servers than this are not remembered.
const MOST: usize = 4000;

enum Names {
    Known(Vec<String>, Instant),
    /// They are being looked up, and these wait for them.
    Asked(Vec<Waiting>),
}

static NAMES: LazyLock<Mutex<HashMap<String, Names>>> = LazyLock::new(Default::default);

fn known(host: &str) -> Option<Vec<String>> {
    match NAMES.lock().unwrap().get(host)? {
        Names::Known(names, until) if Instant::now() < *until => Some(names.clone()),
        _ => None,
    }
}

/// One lookup for each server, however many requests wait for it.
fn look_up(host: String, asked: &Asked, waiting: Waiting) {
    let Some(find) = *FIND else { return waiting(&[]) };
    let texts = [&asked.url, &asked.page, &asked.source].map(|s| CString::new(s.as_str()).unwrap_or_default());
    {
        let mut all = NAMES.lock().unwrap();
        if let Some(Names::Asked(others)) = all.get_mut(&host) {
            return others.push(waiting);
        }
        if all.len() >= MOST {
            all.retain(|_, names| matches!(names, Names::Asked(_)));
        }
        all.insert(host.clone(), Names::Asked(vec![waiting]));
    }
    let [url, page, source] = texts;
    // `found` is called once, and takes the name back.
    find(asked.tab.unwrap_or(0), url.as_ptr(), page.as_ptr(), source.as_ptr(), found, Box::into_raw(Box::new(host)).cast());
}

extern "C" fn found(host: *mut c_void, names: *const c_char) {
    // SAFETY: it comes from `look_up`.
    let host = *unsafe { Box::from_raw(host.cast::<String>()) };
    // SAFETY: CEF passes a string that lives as long as this call, or null.
    let answer = (!names.is_null()).then(|| unsafe { CStr::from_ptr(names) }.to_string_lossy());
    let keep = if answer.is_some() { KEEP } else { KEEP_NOTHING };
    let names: Vec<String> = answer.iter().flat_map(|a| a.split_ascii_whitespace()).filter(|n| **n != host).map(str::to_owned).collect();
    let before = NAMES.lock().unwrap().insert(host, Names::Known(names.clone(), Instant::now() + keep));
    if let Some(Names::Asked(waiting)) = before {
        waiting.into_iter().for_each(|f| f(&names));
    }
}

// ---------------------------------------------------------------- WebSockets

/// Has CEF ask before a page or worker opens a WebSocket.
pub fn watch_sockets() {
    type Check = extern "C" fn(c_int, *const c_char, *const c_char, *const c_char, *mut c_void);
    type Answer = extern "C" fn(*mut c_void, c_int);
    // SAFETY: the function has this signature.
    static ANSWER: LazyLock<Option<Answer>> = LazyLock::new(|| own(c"cef_answer_socket").map(|f| unsafe { std::mem::transmute::<*mut c_void, Answer>(f) }));

    extern "C" fn check(tab: c_int, url: *const c_char, top: *const c_char, origin: *const c_char, socket: *mut c_void) {
        let Some(answer) = *ANSWER else { return };
        // SAFETY: CEF passes strings that live as long as this call.
        let [url, top, origin] = [url, top, origin].map(|s| unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned());
        let tab = (tab != 0).then_some(tab);
        let mut browser = None;
        if let Some(tab) = tab {
            with_tab(tab, |_, _, view| browser = view.browser.clone());
        }
        let page = browser.map_or_else(|| top.clone(), |b| page_of(&b, &top));
        let source = if origin.starts_with("http") { origin } else { page.clone() };
        let asked = Asked { tab, url, page, source, kind: "websocket", method: "GET".into() };
        // A number, as pointers do not go to other threads. CEF takes the answer on any, once.
        let socket = socket as usize;
        match asked.now() {
            Verdict::Wait => asked.later(move |verdict| answer(socket as *mut c_void, (!verdict.blocks()).into())),
            verdict => answer(socket as *mut c_void, (!verdict.blocks()).into()),
        }
    }

    if ANSWER.is_some() && let Some(set) = own(c"cef_set_socket_check") {
        // SAFETY: the function has this signature.
        unsafe { std::mem::transmute::<*mut c_void, extern "C" fn(Check)>(set)(check) }
    }
}
