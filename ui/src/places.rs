//! History and bookmarks: where the user has been, and what they keep. Files of our own, in the
//! browser's data folder, for every engine alike. Private tabs leave nothing here.

use serde::{Deserialize, Serialize};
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
struct Places {
    history: Vec<Visit>,
    bookmarks: Vec<Bookmark>,
}

struct State {
    places: Places,
    loaded: bool,
    /// Changes not on disk yet.
    dirty: bool,
}

static STATE: Mutex<State> = Mutex::new(State { places: Places { history: vec![], bookmarks: vec![] }, loaded: false, dirty: false });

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

fn worth(url: &str) -> bool {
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
    if s.places.history.len() > MOST {
        s.places.history.sort_by_key(|v| std::cmp::Reverse(score(v, t)));
        s.places.history.truncate(MOST * 9 / 10);
    }
    s.dirty = true;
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
}

pub fn forget_history() {
    let mut s = STATE.lock().unwrap();
    s.places.history.clear();
    s.dirty = true;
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
