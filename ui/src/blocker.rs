//! Tracker blocking: decides for every request of a page whether it may go out ([`check`]), and what
//! to hide of the space blocked ads leave ([`hide`]). Which sites are exempt comes from the settings.
//!
//! The rules are EasyList (ad networks, which track too), EasyPrivacy, and the companion lists for
//! the languages of the system, matched by Brave's `adblock` crate. The lists are not part of the
//! browser: it downloads them on first use into `$XDG_DATA_HOME/browser/filters` and renews them as
//! often as they ask (EasyList: every four days).

use adblock::Engine;
use adblock::lists::{ExpiresInterval, FilterSet, ParseOptions, read_list_metadata};
use adblock::request::Request;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

const LISTS: [(&str, &str); 2] = [
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt"),
];
/// Companion lists, for sites in these languages.
const REGIONAL: [(&str, &str); 10] = [
    ("cs", "easylistczechslovak.txt"),
    ("de", "easylistgermany.txt"),
    ("es", "easylistspanish.txt"),
    ("fr", "liste_fr.txt"),
    ("it", "easylistitaly.txt"),
    ("lt", "easylistlithuania.txt"),
    ("nl", "easylistdutch.txt"),
    ("pl", "easylistpolish.txt"),
    ("pt", "easylistportuguese.txt"),
    ("sk", "easylistczechslovak.txt"),
];
const REGIONAL_SOURCE: &str = "https://easylist-downloads.adblockplus.org/";
/// How long the first requests may wait for the rules: pages must load even if the lists cannot.
const PATIENCE: Duration = Duration::from_secs(5);

/// What to do with a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Block,
    /// The rules are not there yet: ask again from [`when_ready`].
    Wait,
}

struct State {
    on: bool,
    /// Sites (as in `address::site`) where trackers are allowed.
    allowed: Vec<String>,
    engine: Option<Arc<Engine>>,
    /// Until when requests may be held back for the rules.
    patience: Option<Instant>,
}

impl State {
    /// Whether anything is to be blocked on this page.
    fn applies(&self, page: &str) -> bool {
        self.on && !crate::site::site(page).is_some_and(|site| self.allowed.contains(&site))
    }
}

static STATE: RwLock<State> = RwLock::new(State { on: false, allowed: vec![], engine: None, patience: None });
static WAITING: Mutex<Vec<Box<dyn FnOnce() + Send>>> = Mutex::new(vec![]);
static WAKE: Mutex<Option<Sender<()>>> = Mutex::new(None);

/// Takes over the settings; needed at start and after each change.
pub fn configure(on: bool, allowed: &[String]) {
    {
        let mut s = STATE.write().unwrap();
        s.on = on;
        s.allowed = allowed.to_vec();
    }
    // Switched on for the first time: the lists may have to be fetched.
    if let Some(wake) = WAKE.lock().unwrap().as_ref() {
        let _ = wake.send(());
    }
}

/// Whether there are rules to block by.
pub fn ready() -> bool {
    STATE.read().unwrap().engine.is_some()
}

/// Whether a request for `url` may go out. `page`: the address of the tab's page; `source`: the
/// document that asks (the page, or a frame in it); `kind`: as filter lists name it ("script",
/// "image", "sub_frame", ...).
pub fn check(url: &str, page: &str, source: &str, kind: &str, method: &str) -> Verdict {
    let engine = {
        let s = STATE.read().unwrap();
        if !s.applies(page) {
            return Verdict::Allow;
        }
        match (&s.engine, s.patience) {
            (Some(engine), _) => engine.clone(),
            (None, Some(until)) if Instant::now() < until => return Verdict::Wait,
            _ => return Verdict::Allow,
        }
    };
    match Request::new(url, source, kind, method) {
        Ok(request) if engine.check_network_request(&request).should_block() => Verdict::Block,
        _ => Verdict::Allow,
    }
}

/// The CSS selectors to hide in the document at `url`, inside the tab's `page`: those for its site
/// if nothing was seen yet, else those for the class names (by spaces) and ids (by lines) seen. Also
/// whether it is worth reporting more of those. `None`: nothing is hidden there.
pub fn hide(page: &str, url: &str, classes: &str, ids: &str) -> Option<(Vec<String>, bool)> {
    let engine = {
        let s = STATE.read().unwrap();
        if !s.applies(page) {
            return None;
        }
        s.engine.clone()?
    };
    let site = engine.url_cosmetic_resources(url);
    let selectors = if classes.is_empty() && ids.is_empty() {
        site.hide_selectors.into_iter().collect()
    } else if site.generichide {
        vec![]
    } else {
        engine.hidden_class_id_selectors(classes.split(' '), ids.lines(), &site.exceptions)
    };
    Some((selectors, !site.generichide))
}

/// Runs `f` once the rules are there, or the wait for them is over.
pub fn when_ready(f: impl FnOnce() + Send + 'static) {
    let mut waiting = WAITING.lock().unwrap();
    let s = STATE.read().unwrap();
    if s.engine.is_some() || s.patience.is_none_or(|until| Instant::now() >= until) {
        drop((s, waiting));
        return f();
    }
    waiting.push(Box::new(f));
}

fn release() {
    let waiting = std::mem::take(&mut *WAITING.lock().unwrap());
    for f in waiting {
        f();
    }
}

/// Starts the thread that loads the rules and keeps them fresh. `fetch` downloads an address
/// (blocking).
pub fn start(dir: PathBuf, fetch: impl Fn(&str) -> Option<Vec<u8>> + Send + 'static) {
    let (tx, rx) = channel();
    *WAKE.lock().unwrap() = Some(tx);
    STATE.write().unwrap().patience = Some(Instant::now() + PATIENCE);
    std::thread::Builder::new()
        .name("blocklists".into())
        .spawn(move || {
            load(&dir);
            keep_fresh(&dir, fetch, rx);
        })
        .expect("blocklist thread");
    // Whatever becomes of the download, nobody waits longer than this.
    std::thread::spawn(|| {
        std::thread::sleep(PATIENCE);
        release();
    });
}

/// The companion lists for the languages the system is set to.
fn regional() -> Vec<&'static str> {
    let vars = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"].map(|v| std::env::var(v).unwrap_or_default());
    let languages: Vec<&str> = vars.iter().flat_map(|v| v.split(':')).filter_map(|l| l.get(..2)).collect();
    let mut lists: Vec<_> = REGIONAL.iter().filter(|(l, _)| languages.contains(l)).map(|(_, name)| *name).collect();
    lists.dedup();
    lists
}

fn keep_fresh(dir: &Path, fetch: impl Fn(&str) -> Option<Vec<u8>>, wake: Receiver<()>) {
    loop {
        let mut failed = false;
        if STATE.read().unwrap().on {
            let mut changed = false;
            let companions = regional().into_iter().map(|name| (name, format!("{REGIONAL_SOURCE}{name}")));
            for (name, url) in LISTS.map(|(name, url)| (name, url.to_owned())).into_iter().chain(companions) {
                let path = dir.join(name);
                if fresh(&path) {
                    continue;
                }
                match fetch(&url).filter(|text| plausible(text)).map(|text| save(&path, &text)) {
                    Some(Ok(())) => changed = true,
                    Some(Err(e)) => {
                        eprintln!("could not save {}: {e}", path.display());
                        failed = true;
                    }
                    None => failed = true,
                }
            }
            if changed {
                load(dir);
            }
        }
        // A settings change wakes it early; after a failure, so does the clock.
        let pause = Duration::from_secs(if failed { 60 } else { 3600 });
        if let Err(std::sync::mpsc::RecvTimeoutError::Disconnected) = wake.recv_timeout(pause) {
            return;
        }
    }
}

fn fresh(path: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else { return false };
    let max_age = match read_list_metadata(&text).expires {
        Some(ExpiresInterval::Hours(h)) => h as u64 * 3600,
        Some(ExpiresInterval::Days(d)) => d as u64 * 24 * 3600,
        None => 24 * 3600,
    };
    std::fs::metadata(path).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|age| age.as_secs() < max_age))
}

/// Not an error page or half a list: blocking would silently stop.
fn plausible(text: &[u8]) -> bool {
    text.starts_with(b"[Adblock") && text.len() > 10_000 && std::str::from_utf8(text).is_ok()
}

/// Writes to a temporary file first, so a crash never leaves half a list.
fn save(path: &Path, text: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

/// Takes over the lists in `dir`, for a process that does not fetch them itself.
#[allow(dead_code)] // only engine helpers do
pub fn reload(dir: &Path) {
    load(dir);
}

/// Builds the rules from the saved lists. With a main list missing there are no rules: the UI then says
/// that nothing is blocked.
fn load(dir: &Path) {
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
    let mut lists: Vec<String> = LISTS.iter().filter_map(|(name, _)| read(name)).collect();
    if lists.len() < LISTS.len() {
        return;
    }
    lists.extend(regional().into_iter().filter_map(read));
    let engine = Arc::new(build(lists));
    STATE.write().unwrap().engine = Some(engine);
    release();
}

fn build(lists: Vec<String>) -> Engine {
    let mut set = FilterSet::new(false);
    for text in lists {
        set.add_filter_list(text, ParseOptions::default());
    }
    Engine::new_with_filter_set(set)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_by_rule_site_and_setting() {
        STATE.write().unwrap().engine =
            Some(Arc::new(build(vec!["||tracker.test^$third-party\n||frames.test^$subdocument\n@@||tracker.test/ok.js".into()])));
        let page = "https://www.news.test/a";
        let check = |url, source, kind| check(url, page, source, kind, "GET");

        configure(true, &[]);
        assert_eq!(check("https://tracker.test/t.js", page, "script"), Verdict::Block);
        assert_eq!(check("https://tracker.test/ok.js", page, "script"), Verdict::Allow);
        assert_eq!(check("https://news.test/app.js", page, "script"), Verdict::Allow);
        // First party to the frame that asks.
        assert_eq!(check("https://tracker.test/t.js", "https://tracker.test", "script"), Verdict::Allow);
        assert_eq!(check("https://frames.test/", page, "sub_frame"), Verdict::Block);
        assert_eq!(check("https://frames.test/", page, "image"), Verdict::Allow);

        configure(true, &["news.test".into()]);
        assert_eq!(check("https://tracker.test/t.js", page, "script"), Verdict::Allow);
        configure(false, &[]);
        assert_eq!(check("https://tracker.test/t.js", page, "script"), Verdict::Allow);
    }

    #[test]
    fn hides_by_site_and_class() {
        let engine = build(vec!["##.ad-box\n##.ad-box > .inner\nnews.test###side-ad\nfine.test#@#.ad-box".into()]);
        // Not through STATE: the other test uses it.
        let seen = |url: &str| {
            let site = engine.url_cosmetic_resources(url);
            (site.hide_selectors.len(), engine.hidden_class_id_selectors(["x", "ad-box"], [""; 0], &site.exceptions).len())
        };
        assert_eq!(seen("https://news.test/"), (1, 2));
        assert_eq!(seen("https://fine.test/"), (0, 1));
    }

    #[test]
    fn refuses_broken_lists() {
        assert!(!plausible(b"<html>Not found</html>"));
        assert!(!plausible(b"[Adblock Plus 2.0]\n! cut short"));
    }
}
