//! History and bookmarks: where the user has been, and what they keep. Files of our own, in the
//! browser's data folder, for every engine alike. Private tabs leave nothing here.

use iced::widget::image::Handle;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Visit {
    pub url: String,
    pub title: String,
    pub visits: u32,
    /// Seconds since 1970.
    pub last: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    pub added: u64,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Places {
    history: Vec<Visit>,
    bookmarks: Vec<Bookmark>,
    /// Trackers and ads blocked so far.
    #[serde(default)]
    blocked: u64,
    /// Sites the user took off the start page.
    #[serde(default)]
    hidden: Vec<String>,
    /// Profiles of other browsers whose history is here, and up to when (in their time).
    #[serde(default)]
    imported: BTreeMap<String, i64>,
}

/// A site on the start page.
#[derive(Debug, Clone, PartialEq)]
pub struct Top {
    pub url: String,
    pub host: String,
}

impl Places {
    /// Up to when the history of another browser's profile is here.
    pub fn imported_until(&self, profile: &str) -> i64 {
        self.imported.get(profile).copied().unwrap_or_default()
    }

    /// Adds another browser's visits to ours, up to this time of its own.
    pub fn add_history(&mut self, profile: &str, visits: Vec<Visit>, until: i64) {
        let mut known: HashMap<String, usize> = self.history.iter().enumerate().map(|(i, v)| (v.url.clone(), i)).collect();
        for new in visits {
            if let Some(i) = known.get(&new.url) {
                let v = &mut self.history[*i];
                (v.visits, v.last) = (v.visits.saturating_add(new.visits), v.last.max(new.last));
                if v.title.is_empty() {
                    v.title = new.title;
                }
            } else {
                known.insert(new.url.clone(), self.history.len());
                self.history.push(new);
            }
        }
        self.imported.insert(profile.to_owned(), until);
        self.trim();
    }

    /// Adds the bookmarks we do not have; how many.
    pub fn add_bookmarks(&mut self, bookmarks: Vec<Bookmark>) -> usize {
        let mut known: HashSet<String> = self.bookmarks.iter().map(|b| b.url.clone()).collect();
        let before = self.bookmarks.len();
        self.bookmarks.extend(bookmarks.into_iter().filter(|b| known.insert(b.url.clone())));
        self.bookmarks.len() - before
    }

    fn trim(&mut self) {
        if self.history.len() > MOST {
            let t = now();
            self.history.sort_by_key(|v| std::cmp::Reverse(score(v, t)));
            self.history.truncate(MOST * 9 / 10);
        }
    }
}

/// A site's mark.
struct Mark {
    handle: Handle,
    /// 0 (black) to 1 (white), all in all: some need a background of the other kind to be seen.
    bright: f32,
    png: Vec<u8>,
    saved: bool,
}

impl Mark {
    fn new(png: Vec<u8>, saved: bool) -> Self {
        Self { handle: Handle::from_bytes(png.clone()), bright: brightness(&png).unwrap_or(0.5), png, saved }
    }
}

/// How bright the opaque parts of a picture are.
fn brightness(png: &[u8]) -> Option<f32> {
    let picture = ::image::load_from_memory_with_format(png, ::image::ImageFormat::Png).ok()?.into_rgba8();
    let (mut sum, mut all) = (0.0, 0.0);
    for p in picture.pixels() {
        let [r, g, b, a] = p.0.map(|c| c as f32 / 255.0);
        sum += (0.299 * r + 0.587 * g + 0.114 * b) * a;
        all += a;
    }
    (all > 0.0).then(|| sum / all)
}

struct State {
    places: Places,
    /// The most visited sites, best first; worked out anew now and then, not for every frame.
    top: Vec<Top>,
    /// Marks by host; `None`: there is none.
    marks: Option<HashMap<String, Option<Mark>>>,
    loaded: bool,
    /// Changes not on disk yet.
    dirty: bool,
}

static STATE: Mutex<State> = Mutex::new(State { places: Places { history: vec![], bookmarks: vec![], blocked: 0, hidden: vec![], imported: BTreeMap::new() }, top: vec![], marks: None, loaded: false, dirty: false });

/// The most kept; the least visited, longest ago go first.
const MOST: usize = 50_000;

fn file() -> PathBuf {
    crate::chromium::data_dir().with_file_name("places.json")
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default()
}

/// Reads the file, and from then on writes changes every few seconds, off the UI thread.
pub fn load() {
    let places = std::fs::read(file()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    {
        let mut s = STATE.lock().unwrap();
        s.places = places;
        s.loaded = true;
        s.rank();
    }
    std::thread::Builder::new()
        .name("places".into())
        .spawn(|| loop {
            std::thread::sleep(Duration::from_secs(3));
            flush();
        })
        .expect("places thread");
}

/// Writes now if anything changed.
pub fn flush() {
    let data = {
        let mut s = STATE.lock().unwrap();
        if !s.dirty || !s.loaded {
            return;
        }
        s.dirty = false;
        s.rank();
        s.save_marks();
        serde_json::to_vec(&s.places)
    };
    let Ok(data) = data else { return };
    let path = file();
    let tmp = path.with_extension("tmp");
    let written = std::fs::create_dir_all(path.parent().unwrap()).and_then(|_| std::fs::write(&tmp, data)).and_then(|_| std::fs::rename(&tmp, &path));
    if let Err(e) = written {
        eprintln!("history not saved: {e}");
    }
}

/// Most sites ever offered for the start page.
const TOP: usize = 24;

impl State {
    /// Works out the most visited sites.
    fn rank(&mut self) {
        let t = now();
        // Per host: its score, and the best page to open: the front page, else the most visited one.
        let mut hosts: HashMap<&str, (u64, u64, &str)> = HashMap::new();
        for v in &self.places.history {
            let Some(host) = host(&v.url) else { continue };
            let score = score(v, t);
            let page = match bare(&v.url).split_once('/') {
                None | Some((_, "")) => u64::MAX,
                // Searches and the like are not what one comes back for.
                _ if v.url.contains('?') => 0,
                _ => score,
            };
            let (sum, best, url) = hosts.entry(host).or_default();
            *sum += score;
            if page > *best {
                (*best, *url) = (page, &v.url);
            }
        }
        let mut found: Vec<_> = hosts.into_iter().filter(|(host, _)| !self.places.hidden.iter().any(|h| h == host)).collect();
        found.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(b.0)));
        self.top = found
            .into_iter()
            .take(TOP)
            .map(|(host, (_, _, url))| Top { url: if url.is_empty() { format!("https://{host}/") } else { url.to_owned() }, host: host.to_owned() })
            .collect();
    }

    fn save_marks(&mut self) {
        for (host, mark) in self.marks.iter_mut().flatten() {
            if let Some(mark) = mark.as_mut().filter(|m| !m.saved) {
                let path = mark_file(host);
                let written = std::fs::create_dir_all(path.parent().unwrap()).and_then(|_| std::fs::write(&path, &mark.png));
                if let Err(e) = written {
                    eprintln!("icon not saved: {e}");
                }
                mark.saved = true;
            }
        }
    }

    /// Takes away the marks of sites that are in neither the history nor the bookmarks any more:
    /// they would tell where the user has been.
    fn forget_marks(&mut self) {
        let kept: HashSet<String> = self.places.history.iter().map(|v| &v.url).chain(self.places.bookmarks.iter().map(|b| &b.url)).filter_map(|u| host(u)).map(mark_name).collect();
        self.marks = None;
        for file in std::fs::read_dir(mark_file("x").parent().unwrap()).into_iter().flatten().flatten() {
            if !kept.contains(&*file.file_name().to_string_lossy()) {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }
}

/// "example.com" or "localhost:8080"; only of web addresses.
fn host(url: &str) -> Option<&str> {
    if !url.starts_with("http") {
        return None;
    }
    let host = bare(url).split(['/', '?', '#']).next()?;
    Some(host.rsplit_once('@').map_or(host, |(_, h)| h)).filter(|h| !h.is_empty())
}

fn mark_name(host: &str) -> String {
    host.chars().map(|c| if c.is_alphanumeric() || matches!(c, '.' | '-') { c } else { '_' }).collect::<String>() + ".png"
}

fn mark_file(host: &str) -> PathBuf {
    file().with_file_name("icons").join(mark_name(host))
}

/// The most visited sites.
pub fn top(most: usize) -> Vec<Top> {
    STATE.lock().unwrap().top.iter().take(most).cloned().collect()
}

/// Takes a site off the start page for good.
pub fn hide_top(host: &str) {
    let mut s = STATE.lock().unwrap();
    s.places.hidden.push(host.to_owned());
    s.dirty = true;
    s.rank();
}

/// Keeps the mark of a visited page's site.
pub fn marked(url: &str, png: &[u8]) {
    let mut s = STATE.lock().unwrap();
    let Some(host) = host(url).filter(|_| s.places.history.iter().any(|v| v.url == url)) else { return };
    let marks = s.marks.get_or_insert_default();
    if !marks.get(host).is_some_and(|m| m.as_ref().is_some_and(|m| m.png == png)) {
        marks.insert(host.to_owned(), Some(Mark::new(png.to_vec(), false)));
        s.dirty = true;
    }
}

/// A site's mark, if it is known, and how bright it is (0 to 1).
pub fn mark(url: &str) -> Option<(Handle, f32)> {
    let host = host(url)?;
    let mut s = STATE.lock().unwrap();
    let read = || std::fs::read(mark_file(host)).ok().map(|png| Mark::new(png, true));
    s.marks.get_or_insert_default().entry(host.to_owned()).or_insert_with(read).as_ref().map(|m| (m.handle.clone(), m.bright))
}

pub fn blocked_more(n: u32) {
    let mut s = STATE.lock().unwrap();
    s.places.blocked += n as u64;
    s.dirty = true;
}

/// Trackers and ads blocked so far.
pub fn blocked() -> u64 {
    STATE.lock().unwrap().places.blocked
}

pub fn worth(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://") || url.starts_with("file://")) && url.len() < 4096
}

/// A page was opened.
pub fn visited(url: &str) {
    if !worth(url) {
        return;
    }
    let mut s = STATE.lock().unwrap();
    let t = now();
    match s.places.history.iter_mut().find(|v| v.url == url) {
        Some(v) => (v.visits, v.last) = (v.visits + 1, t),
        None => s.places.history.push(Visit { url: url.to_owned(), title: String::new(), visits: 1, last: t }),
    }
    s.places.trim();
    s.dirty = true;
}

pub fn imported_until(profile: &str) -> i64 {
    STATE.lock().unwrap().places.imported_until(profile)
}

/// Takes in what another browser's profile has; how many bookmarks were new.
pub fn import(profile: &str, bookmarks: Vec<Bookmark>, visits: Vec<Visit>, until: i64) -> usize {
    let mut s = STATE.lock().unwrap();
    s.places.add_history(profile, visits, until);
    s.dirty = true;
    s.places.add_bookmarks(bookmarks)
}

pub fn titled(url: &str, title: &str) {
    let mut s = STATE.lock().unwrap();
    if let Some(v) = s.places.history.iter_mut().find(|v| v.url == url && v.title != title) {
        v.title = title.to_owned();
        s.dirty = true;
    }
}

/// How much a visit counts for completion: often, and lately.
fn score(v: &Visit, now: u64) -> u64 {
    let days = now.saturating_sub(v.last) / 86_400;
    let recency = match days {
        0 => 100,
        1..=3 => 70,
        4..=14 => 50,
        15..=31 => 30,
        32..=90 => 15,
        _ => 5,
    };
    v.visits.min(200) as u64 * recency
}

pub fn history(query: &str) -> Vec<Visit> {
    let s = STATE.lock().unwrap();
    let mut found: Vec<Visit> = s.places.history.iter().filter(|v| matches(query, &v.url, &v.title)).cloned().collect();
    found.sort_by_key(|v| std::cmp::Reverse(v.last));
    found
}

pub fn forget(url: &str) {
    let mut s = STATE.lock().unwrap();
    s.places.history.retain(|v| v.url != url);
    s.dirty = true;
    s.rank();
    s.forget_marks();
}

pub fn forget_history() {
    let mut s = STATE.lock().unwrap();
    s.places.history.clear();
    s.places.hidden.clear();
    // Whoever imports again wants it back.
    s.places.imported.clear();
    s.places.blocked = 0;
    s.dirty = true;
    s.rank();
    s.forget_marks();
}

pub fn bookmarks(query: &str) -> Vec<Bookmark> {
    let s = STATE.lock().unwrap();
    let mut found: Vec<Bookmark> = s.places.bookmarks.iter().filter(|b| matches(query, &b.url, &b.title)).cloned().collect();
    found.sort_by_key(|b| std::cmp::Reverse(b.added));
    found
}

pub fn is_bookmarked(url: &str) -> bool {
    STATE.lock().unwrap().places.bookmarks.iter().any(|b| b.url == url)
}

/// Adds or removes a bookmark; whether it is one now.
pub fn toggle_bookmark(url: &str, title: &str) -> bool {
    if !worth(url) {
        return false;
    }
    let mut s = STATE.lock().unwrap();
    s.dirty = true;
    if let Some(i) = s.places.bookmarks.iter().position(|b| b.url == url) {
        s.places.bookmarks.remove(i);
        return false;
    }
    s.places.bookmarks.push(Bookmark { url: url.to_owned(), title: title.to_owned(), added: now() });
    true
}

/// Every word of the query, anywhere in the address or the title.
fn matches(query: &str, url: &str, title: &str) -> bool {
    let (url, title) = (url.to_lowercase(), title.to_lowercase());
    query.to_lowercase().split_whitespace().all(|w| url.contains(w) || title.contains(w))
}

/// The address without its scheme and "www.", as typed.
fn bare(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.strip_prefix("www.").unwrap_or(rest)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub url: String,
    pub title: String,
    pub bookmark: bool,
    /// What was typed is the beginning of its address: Enter may go there at once.
    pub begins: bool,
}

/// What the address bar offers for typed text, best first.
pub fn suggest(typed: &str, most: usize) -> Vec<Suggestion> {
    let typed = typed.trim();
    if typed.is_empty() {
        return vec![];
    }
    let s = STATE.lock().unwrap();
    let t = now();
    let lower = typed.to_lowercase();
    let begins = |url: &str| !lower.contains(' ') && bare(url).to_lowercase().starts_with(&lower);
    let mut found: Vec<(u64, Suggestion)> = vec![];
    for b in s.places.bookmarks.iter().filter(|b| matches(typed, &b.url, &b.title)) {
        let visit = s.places.history.iter().find(|v| v.url == b.url).map_or(0, |v| score(v, t));
        let rank = 2_000 + visit + if begins(&b.url) { 50_000 } else { 0 };
        found.push((rank, Suggestion { url: b.url.clone(), title: b.title.clone(), bookmark: true, begins: begins(&b.url) }));
    }
    for v in s.places.history.iter().filter(|v| matches(typed, &v.url, &v.title)) {
        if found.iter().any(|(_, f)| f.url == v.url) {
            continue;
        }
        // A site's front page before its deep pages, above all when its name is being typed.
        let front = !bare(&v.url).trim_end_matches('/').contains('/');
        let short = match (front, begins(&v.url)) {
            (true, true) => 20_000,
            (true, false) => 500,
            _ => 0,
        };
        let rank = score(v, t) + short + if begins(&v.url) { 50_000 } else { 0 };
        found.push((rank, Suggestion { url: v.url.clone(), title: v.title.clone(), bookmark: false, begins: begins(&v.url) }));
    }
    found.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    found.into_iter().take(most).map(|(_, s)| s).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_sites() {
        let t = now();
        let visit = |url: &str, visits| Visit { url: url.into(), title: String::new(), visits, last: t };
        let mut s = State { places: Places::default(), top: vec![], marks: None, loaded: false, dirty: false };
        s.places.history = vec![
            visit("https://www.a.com/deep", 9),
            visit("https://a.com/", 1),
            visit("https://b.org/x", 4),
            visit("https://b.org/search?q=1", 40),
            visit("https://c.net/?q=1", 3),
            visit("http://me:word@localhost:8080/app", 2),
            visit("file:///home/x", 90),
            visit("https://gone.com/", 99),
        ];
        s.places.hidden = vec!["gone.com".into()];
        s.rank();
        let found: Vec<_> = s.top.iter().map(|t| (t.host.as_str(), t.url.as_str())).collect();
        assert_eq!(found, [("b.org", "https://b.org/x"), ("a.com", "https://a.com/"), ("c.net", "https://c.net/"), ("localhost:8080", "http://me:word@localhost:8080/app")]);
    }

    #[test]
    fn suggests_what_was_typed() {
        {
            let mut s = STATE.lock().unwrap();
            let t = now();
            s.places.history = vec![
                Visit { url: "https://www.example.com/".into(), title: "Example".into(), visits: 3, last: t },
                Visit { url: "https://example.com/deep/page".into(), title: "Deep".into(), visits: 9, last: t },
                Visit { url: "https://other.org/".into(), title: "An example too".into(), visits: 1, last: t - 400 * 86_400 },
            ];
            s.places.bookmarks = vec![];
        }
        let found = suggest("exa", 5);
        assert_eq!(found[0].url, "https://www.example.com/");
        assert!(found[0].begins);
        assert_eq!(found.len(), 3);
        assert!(!found[2].begins);
        assert!(suggest("nothing like it", 5).is_empty());
        assert_eq!(suggest("deep example", 5).len(), 1);
    }
}
