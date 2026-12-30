//! Tracker blocking: decides for every request of a page whether it may go out ([`check`]), and what
//! to hide of the space blocked ads leave ([`hide`]); for a page itself, whether it is one to warn of, and for one that
//! another opens, whether it is an ad ([`popup`]). Which sites are exempt comes from the settings.
//!
//! The rules are EasyList (ad networks, which track too), EasyPrivacy and uBlock Origin's own lists,
//! those the user chose (`lists.rs`; on by itself: that for the language of the system), matched by Brave's `adblock` crate. uBlock's
//! also name scripts for sites where blocking is not enough ([`script`]). The lists are not part of the
//! browser: it downloads them on first use into `$XDG_DATA_HOME/browser/filters` and renews them as
//! often as they ask (EasyList: every four days, uBlock's quick fixes: every eight hours).

use crate::pages::{Pages, Sorter, Source};
use crate::parts::Parts;
use adblock::Engine;
use adblock::lists::{ExpiresInterval, FilterSet, ParseOptions, read_list_metadata};
use adblock::request::Request;
use adblock::resources::{PermissionMask, Resource};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

const LISTS: [(&str, &str); 2] = [
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt"),
];
/// uBlock Origin's lists. More of them are named in the first one (`!#include`). Only these may use the
/// scripts that can do more than take something away.
const UBLOCK: [&str; 4] = ["filters.txt", "quick-fixes.txt", "unbreak.txt", "privacy.txt"];
const UBLOCK_SOURCE: &str = "https://ublockorigin.github.io/uAssets/filters/";
/// What the files are called here.
const UBLOCK_PREFIX: &str = "ublock-";
/// The scripts those lists name, next to the lists (`scriptlets.rs`).
pub const SCRIPTS: &str = "scripts.json";
/// How long the first requests may wait for the rules: pages must load even if the lists cannot.
const PATIENCE: Duration = Duration::from_secs(5);

/// A list the user chose, or added.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub url: String,
    pub from: Source,
}

impl File {
    #[allow(dead_code)] // not in engine helpers
    pub fn new(url: &str, from: Source) -> Self {
        Self { url: url.to_owned(), from }
    }

    /// What it is called here.
    fn name(&self) -> String {
        // FNV-1a: the same in each version of the browser.
        let hash = self.url.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        format!("{CHOSEN_PREFIX}{hash:016x}.txt")
    }
}

const CHOSEN_PREFIX: &str = "list-";
/// Which of the files here are in use, and the user's own rules: for engine helpers, too.
const INDEX: &str = "in-use.json";
/// All lists as one: Ladybird reads it.
const COMBINED: &str = "combined.txt";
/// What Gecko reads.
const GECKO: &str = "gecko.txt";
/// What the lists break and have not mended. Google's page that asks about cookies takes no answer it could not report
/// (EasyPrivacy: `||google.com/log^`), so nobody in the EU got past it. It has an address for each country that wants it.
fn ours() -> String {
    const ENDS: &str = "com at be bg ch co.uk com.cy com.mt cz de dk ee es fi fr gr hr hu ie is it li lt lu lv nl no pl pt ro se si sk";
    let pages: Vec<String> = ENDS.split(' ').map(|end| format!("consent.google.{end}")).collect();
    format!("@@||play.google.com/log?$xhr,domain=consent.youtube.com|{}", pages.join("|"))
}

/// The chosen lists, and the user's own rules.
static CHOSEN: Mutex<(Vec<File>, Vec<String>)> = Mutex::new((vec![], vec![]));
/// Rules in each file that was read.
static COUNTS: Mutex<Option<HashMap<String, usize>>> = Mutex::new(None);

static ON_LOAD: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);

/// Calls `f` whenever rules were read anew.
#[allow(dead_code)] // not in engine helpers
pub fn on_load(f: impl Fn() + Send + 'static) {
    *ON_LOAD.lock().unwrap() = Some(Box::new(f));
}

/// Takes over which lists to use; fetches them if need be.
#[allow(dead_code)] // not in engine helpers
pub fn choose(files: Vec<File>, rules: Vec<String>) {
    let new = (files, rules);
    if std::mem::replace(&mut *CHOSEN.lock().unwrap(), new.clone()) != new
        && let Some(wake) = WAKE.lock().unwrap().as_ref()
    {
        let _ = wake.send(());
    }
}

/// How many rules of these lists are in use; `None`: none yet, they are on their way.
#[allow(dead_code)] // not in engine helpers
pub fn count(urls: &[&str]) -> Option<usize> {
    let counts = COUNTS.lock().unwrap();
    let counts = counts.as_ref()?;
    let found: Vec<usize> = urls.iter().filter_map(|url| counts.get(&File::new(url, Source::default()).name()).copied()).collect();
    (!found.is_empty()).then(|| found.iter().sum())
}

/// Whether the rules that this page needs are still on their way, and worth waiting for.
#[allow(dead_code)] // not in engine helpers
pub fn pending(page: &str) -> bool {
    let s = STATE.read().unwrap();
    s.applies(page) && s.rules.is_none() && s.patience.is_some_and(|until| Instant::now() < until)
}

/// What to do with a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Block,
    /// Blocked, but the page is to get this in its place ("data:..."): it would not work without, or would complain.
    StandIn(String),
    /// It is for a page that the user is to be warned of.
    Barred,
    /// It may go out, but to this address: the same without tracking codes, or where it only leads on to.
    Instead(String),
    /// The rules are not there yet: ask again from [`when_ready`].
    Wait,
}

impl Verdict {
    /// Whether something was blocked.
    #[allow(dead_code)] // only Chromium asks
    pub fn blocks(&self) -> bool {
        matches!(self, Verdict::Block | Verdict::StandIn(_))
    }
}

/// All rules in use.
struct Rules {
    engine: Engine,
    pages: Pages,
}

struct State {
    on: bool,
    /// Sites (as in `address::site`) where trackers are allowed.
    allowed: Vec<String>,
    /// What the user has hidden.
    parts: Parts,
    rules: Option<Arc<Rules>>,
    /// Until when requests may be held back for the rules.
    patience: Option<Instant>,
    /// The lists are being read from the disk, for the first time.
    reading: bool,
}

impl State {
    /// Whether anything is to be blocked on this page.
    fn applies(&self, page: &str) -> bool {
        self.on && !crate::site::site(page).is_some_and(|site| self.allowed.contains(&site))
    }
}

static STATE: RwLock<State> = RwLock::new(State { on: false, allowed: vec![], parts: Parts::new(), rules: None, patience: None, reading: false });
static WAITING: Mutex<Vec<Box<dyn FnOnce() + Send>>> = Mutex::new(vec![]);
/// Whole pages, until the lists are read.
static PAGES: Mutex<Vec<Box<dyn FnOnce() + Send>>> = Mutex::new(vec![]);
static WAKE: Mutex<Option<Sender<()>>> = Mutex::new(None);
/// Sites the user went to although warned: until the browser closes.
static OPENED: Mutex<Vec<String>> = Mutex::new(vec![]);

/// Takes over the settings; needed at start and after each change.
pub fn configure(on: bool, allowed: &[String], parts: &Parts) {
    {
        let mut s = STATE.write().unwrap();
        s.on = on;
        s.allowed = allowed.to_vec();
        s.parts.clone_from(parts);
    }
    // Switched on for the first time: the lists may have to be fetched.
    if let Some(wake) = WAKE.lock().unwrap().as_ref() {
        let _ = wake.send(());
    }
}

/// What it was told last.
#[allow(dead_code)] // not in engine helpers
pub fn settings() -> (bool, Vec<String>, Parts) {
    let s = STATE.read().unwrap();
    (s.on, s.allowed.clone(), s.parts.clone())
}

/// Whether the user can have parts of this page hidden.
#[allow(dead_code)] // only Chromium asks
pub fn hides(page: &str) -> bool {
    crate::site::site(page).is_some() && page.starts_with("http") && STATE.read().unwrap().applies(page)
}

/// Whether there are rules to block by.
pub fn ready() -> bool {
    STATE.read().unwrap().rules.is_some()
}

/// Whether a request for `url` may go out. `page`: the address of the tab's page; `source`: the
/// document that asks (the page, or a frame in it); `kind`: as filter lists name it ("script",
/// "image", "sub_frame", ...).
pub fn check(url: &str, page: &str, source: &str, kind: &str, method: &str) -> Verdict {
    let rules = {
        let s = STATE.read().unwrap();
        if !s.applies(page) {
            return Verdict::Allow;
        }
        match (&s.rules, s.patience) {
            (Some(rules), _) => rules.clone(),
            (None, Some(until)) if Instant::now() < until => return Verdict::Wait,
            _ => return Verdict::Allow,
        }
    };
    // Lists speak of a page as if it asked for itself, wherever the link to it was.
    let itself = kind == "document";
    let Ok(request) = Request::new(url, if itself { url } else { source }, kind, method) else { return Verdict::Allow };
    let result = rules.engine.check_network_request(&request);
    let mut blocked = result.should_block();
    if !itself {
        let (block, pass) = rules.pages.by_server(&request, url, source);
        // An exception holds for rules of both sorts.
        blocked = if blocked { result.important || !pass } else { block && rules.engine.check_network_request_subset(&request, false, true).exception.is_none() };
    }
    let get = method.eq_ignore_ascii_case("GET");
    if itself {
        if get && let Some(goal) = rules.pages.goal(url, blocked) {
            return Verdict::Instead(goal);
        }
        if blocked && !opened(url) {
            return Verdict::Barred;
        }
    } else if blocked {
        return result.redirect.filter(|_| !rules.pages.bare(&request)).map_or(Verdict::Block, Verdict::StandIn);
    }
    result.rewritten_url.filter(|new| get && new != url).map_or(Verdict::Allow, Verdict::Instead)
}

/// Whether to warn the user before this page opens.
#[allow(dead_code)] // not in engine helpers
pub fn barred(url: &str) -> bool {
    check(url, url, url, "document", "GET") == Verdict::Barred
}

/// Whether that page is only a tracker that links lead through.
#[allow(dead_code)] // not in engine helpers
pub fn follows(url: &str) -> bool {
    rules_for(url).is_some_and(|rules| rules.pages.follows(url))
}

/// Whether the page `url`, which one at `from` opens in a new tab or window, is an ad.
#[allow(dead_code)] // not in engine helpers
pub fn popup(url: &str, from: &str) -> bool {
    rules_for(from).is_some_and(|rules| rules.pages.popup(url, from)) && !opened(url)
}

/// From now on this site opens without a warning.
#[allow(dead_code)]
pub fn open_anyway(url: &str) {
    OPENED.lock().unwrap().extend(crate::site::site(url));
}

#[allow(dead_code)] // only Chromium's program, when it starts
pub fn opened_anyway() -> Vec<String> {
    OPENED.lock().unwrap().iter().map(|site| format!("https://{site}/")).collect()
}

fn opened(url: &str) -> bool {
    crate::site::site(url).is_some_and(|site| OPENED.lock().unwrap().contains(&site))
}

/// The rules, if there are any yet and they are for this page.
fn rules_for(page: &str) -> Option<Arc<Rules>> {
    let s = STATE.read().unwrap();
    s.rules.clone().filter(|_| s.applies(page))
}

/// What the page or frame at `url`, inside the tab's `page`, may not load, as a Content-Security-Policy.
pub fn limits(page: &str, url: &str, frame: bool) -> Option<String> {
    let rules = rules_for(page)?;
    let request = if frame { Request::new(url, page, "subdocument", "GET") } else { Request::new(url, url, "document", "GET") };
    rules.engine.get_csp_directives(&request.ok()?).filter(|limits| !limits.is_empty())
}

/// Whether there may be another name behind that of a request's server, to be looked up. Not behind that of the page's own.
pub fn wants_names(url: &str, page: &str, source: &str, kind: &str) -> bool {
    let host = |url: &str| url::Url::parse(url).ok().and_then(|u| u.domain().map(str::to_owned));
    let Some(server) = host(url) else { return false };
    !crate::site::is_local(url)
        && host(page).as_ref() != Some(&server)
        && rules_for(page).is_some_and(|rules| !Request::new(url, source, kind, "GET").is_ok_and(|r| rules.pages.as_named(&r)))
}

/// Whether a request that [`check`] allows goes to a tracker all the same: `names` are the other names
/// its server has.
pub fn check_names(url: &str, names: &[String], page: &str, source: &str, kind: &str, method: &str) -> bool {
    if names.is_empty() {
        return false;
    }
    rules_for(page).is_some_and(|rules| behind(&rules.engine, url, names, source, kind, method))
}

fn behind(engine: &Engine, url: &str, names: &[String], source: &str, kind: &str, method: &str) -> bool {
    let Ok(address) = url::Url::parse(url) else { return false };
    let blocked = names.iter().any(|name| {
        let mut address = address.clone();
        if address.set_host(Some(name)).is_err() {
            return false;
        }
        // Another name of the same site says nothing new.
        Request::new(address.as_str(), url, kind, method).is_ok_and(|r| r.is_third_party)
            && Request::new(address.as_str(), source, kind, method).is_ok_and(|r| engine.check_network_request(&r).should_block())
    });
    // What the lists let through by its own name on purpose stays.
    blocked && Request::new(url, source, kind, method).is_ok_and(|r| engine.check_network_request_subset(&r, false, true).exception.is_none())
}

/// The CSS selectors to hide in the document at `url`, inside the tab's `page`: those for its site
/// if nothing was seen yet, else those for the class names (by spaces) and ids (by lines) seen. Also
/// whether it is worth reporting more of those. `None`: nothing is hidden there.
pub fn hide(page: &str, url: &str, classes: &str, ids: &str) -> Option<Hidden> {
    let first = classes.is_empty() && ids.is_empty();
    // In the page itself, not in frames.
    let parts = if first && page == url { parts(page) } else { vec![] };
    let Some(rules) = rules_for(page) else {
        return (!parts.is_empty()).then(|| Hidden { selectors: vec![], special: dialogs(&parts), parts, watch: false });
    };
    let engine = &rules.engine;
    let site = engine.url_cosmetic_resources(url);
    let special = if first { site.procedural_actions.into_iter().chain(dialogs(&parts)).collect() } else { vec![] };
    let selectors = if first {
        site.hide_selectors.into_iter().collect()
    } else if site.generichide {
        vec![]
    } else {
        engine.hidden_class_id_selectors(classes.split(' '), ids.lines(), &site.exceptions)
    };
    Some(Hidden { selectors, parts, special, watch: !site.generichide })
}

fn dialogs(parts: &[String]) -> Vec<String> {
    parts.iter().filter_map(|p| crate::parts::removal(p)).collect()
}

/// What the user has hidden on the site of this page.
fn parts(page: &str) -> Vec<String> {
    let s = STATE.read().unwrap();
    let parts = crate::site::site(page).filter(|_| s.applies(page)).and_then(|site| s.parts.get(&site));
    parts.into_iter().flatten().filter(|p| crate::parts::is_one(p)).cloned().collect()
}

pub struct Hidden {
    pub selectors: Vec<String>,
    /// What the user has hidden there. Only with the first answer.
    pub parts: Vec<String>,
    /// Rules that CSS cannot express ("a box with this text"), as JSON: see `hide.js`. Only with the first
    /// answer.
    #[allow(dead_code)] // not in engine helpers
    pub special: Vec<String>,
    #[allow(dead_code)]
    pub watch: bool,
}

impl Hidden {
    /// One rule each, by lines: a selector the engine does not know spoils only its own.
    #[allow(dead_code)]
    pub fn css(&self) -> String {
        let rules = self.selectors.iter().map(|s| format!("{s}{{display:none!important}}"));
        rules.chain(self.parts.iter().map(|p| crate::parts::css(p))).collect::<Vec<_>>().join("\n")
    }
}

/// The script to run in the document at `url`, inside the tab's `page`, before any of its own.
#[allow(dead_code)] // not in engine helpers
pub fn script(page: &str, url: &str) -> Option<String> {
    let script = rules_for(page)?.engine.url_cosmetic_resources(url).injected_script;
    // A scope of its own: pages find no trace of it. The scripts share `scriptletGlobals`.
    (!script.is_empty()).then(|| format!("(()=>{{const scriptletGlobals={{}};\n{script}\n}})();"))
}

/// The same in Chromium, with what Gecko does by itself or through other means: the wish not to be tracked
/// (`navigator.globalPrivacyControl`, which goes with the header that [`asks_for_privacy`] is about), and [`limits`].
#[allow(dead_code)] // not in engine helpers
pub fn script_in_chromium(page: &str, url: &str) -> Option<String> {
    let mut parts = vec![];
    if asks_for_privacy() {
        // A getter that looks like one of the browser's.
        parts.push(r#"try{Object.defineProperty(Navigator.prototype,"globalPrivacyControl",{get:Boolean.prototype.valueOf.bind(true),enumerable:true,configurable:true})}catch{}"#.to_owned());
    }
    if let Some(limits) = limits(page, url, page != url) {
        // As soon as the page has a head: before its first script. The page finds nothing there, but the limits stay.
        parts.push(format!(
            r#"(()=>{{const set=()=>{{const head=document.head;if(!head)return false;for(const limits of {}){{const meta=document.createElement("meta");meta.httpEquiv="Content-Security-Policy";meta.content=limits;head.prepend(meta);meta.remove()}}return true}};if(!set()){{const seen=new MutationObserver(()=>set()&&seen.disconnect());seen.observe(document,{{childList:true,subtree:true}})}}}})();"#,
            serde_json::Value::from(limits.split(',').collect::<Vec<_>>())
        ));
    }
    parts.extend(script(page, url));
    (!parts.is_empty()).then(|| parts.join("\n"))
}

/// Whether sites are told that the user does not want to be tracked, or their data sold (`Sec-GPC: 1`; in some places the law
/// makes them heed it). For all of them or none: it is no use to a site that may track.
#[allow(dead_code)] // not in engine helpers
pub fn asks_for_privacy() -> bool {
    STATE.read().unwrap().on
}

/// Runs `f` once the rules are there, or the wait for them is over.
pub fn when_ready(f: impl FnOnce() + Send + 'static) {
    let mut waiting = WAITING.lock().unwrap();
    let s = STATE.read().unwrap();
    if s.rules.is_some() || s.patience.is_none_or(|until| Instant::now() >= until) {
        drop((s, waiting));
        return f();
    }
    waiting.push(Box::new(f));
}

/// Runs `f` once the lists have been read from the disk. A whole page waits for that: a harmful one is not to open because it was
/// quicker. It does not wait for lists that have yet to be fetched.
pub fn when_read(f: impl FnOnce() + Send + 'static) {
    let mut pages = PAGES.lock().unwrap();
    if STATE.read().unwrap().reading {
        return pages.push(Box::new(f));
    }
    drop(pages);
    f();
}

fn expect_rules() {
    let mut s = STATE.write().unwrap();
    (s.patience, s.reading) = (Some(Instant::now() + PATIENCE), true);
}

fn read_first(dir: &Path) {
    // Whatever is in the lists: without this no page would ever open.
    let _ = std::panic::catch_unwind(|| load(dir));
    let pages = {
        let mut pages = PAGES.lock().unwrap();
        STATE.write().unwrap().reading = false;
        std::mem::take(&mut *pages)
    };
    pages.into_iter().for_each(|f| f());
}

/// The rules are there, or nobody waits for them any longer.
fn release() {
    if let Some(f) = ON_LOAD.lock().unwrap().as_ref() {
        f();
    }
    let waiting = std::mem::take(&mut *WAITING.lock().unwrap());
    for f in waiting {
        f();
    }
}

/// `scriptlets::renew`; engine helpers do not fetch.
pub type RenewScripts = fn(&Path, Fetch) -> Result<bool, String>;
pub type Fetch<'a> = &'a (dyn Fn(&str) -> Option<Vec<u8>> + Sync);

/// Downloads these side by side, but not all at once: on the first start pages wait for them.
pub fn fetch_all(fetch: Fetch, urls: &[&str]) -> Vec<Option<Vec<u8>>> {
    const AT_ONCE: usize = 8;
    let next = std::sync::atomic::AtomicUsize::new(0);
    let texts = Mutex::new(vec![None; urls.len()]);
    std::thread::scope(|threads| {
        for _ in 0..AT_ONCE.min(urls.len()) {
            threads.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(url) = urls.get(i) else { return };
                    let text = fetch(url);
                    texts.lock().unwrap()[i] = text;
                }
            });
        }
    });
    texts.into_inner().unwrap()
}

/// Starts the thread that loads the rules and keeps them fresh. `fetch` downloads an address
/// (blocking).
pub fn start(dir: PathBuf, fetch: impl Fn(&str) -> Option<Vec<u8>> + Send + Sync + 'static, scripts: RenewScripts) {
    let (tx, rx) = channel();
    *WAKE.lock().unwrap() = Some(tx);
    expect_rules();
    std::thread::Builder::new()
        .name("blocklists".into())
        .spawn(move || {
            read_first(&dir);
            keep_fresh(&dir, &fetch, scripts, rx);
        })
        .expect("blocklist thread");
    // Whatever becomes of the download, nobody waits longer than this.
    std::thread::spawn(|| {
        std::thread::sleep(PATIENCE);
        release();
    });
}

fn keep_fresh(dir: &Path, fetch: Fetch, scripts: RenewScripts, wake: Receiver<()>) {
    loop {
        let mut failed = false;
        if STATE.read().unwrap().on {
            let (files, rules) = CHOSEN.lock().unwrap().clone();
            let mut changed = match index(dir, &files, &rules) {
                Ok(changed) => changed,
                Err(e) => {
                    eprintln!("could not save which lists are in use: {e}");
                    false
                }
            };
            // At once, not only after the new lists are there: some may have been switched off.
            if changed {
                load(dir);
                changed = false;
            }
            let ublock = |name: &str| (format!("{UBLOCK_PREFIX}{name}"), format!("{UBLOCK_SOURCE}{name}"));
            let chosen = files.iter().map(|f| (f.name(), f.url.clone()));
            let main = LISTS.map(|(name, url)| (name.to_owned(), url.to_owned())).into_iter().chain(chosen);
            let mut wanted: Vec<(String, String)> = main.chain(UBLOCK.map(ublock)).collect();
            while !wanted.is_empty() {
                let round = std::mem::take(&mut wanted);
                let old: Vec<_> = round.iter().filter(|(name, _)| !fresh(&dir.join(name))).collect();
                let texts = fetch_all(fetch, &old.iter().map(|(_, url)| url.as_str()).collect::<Vec<_>>());
                for ((name, _), text) in old.into_iter().zip(texts) {
                    let path = dir.join(name);
                    match text.filter(|text| plausible(text, LISTS.iter().any(|(n, _)| n == name))).map(|text| save(&path, &text)) {
                        Some(Ok(())) => changed = true,
                        Some(Err(e)) => {
                            eprintln!("could not save {}: {e}", path.display());
                            failed = true;
                        }
                        // Better an old one than none.
                        None => failed = true,
                    }
                }
                // The lists those name.
                for (name, _) in round.iter().filter(|(name, _)| name.starts_with(UBLOCK_PREFIX)) {
                    wanted.extend(std::fs::read_to_string(dir.join(name)).iter().flat_map(|text| included(text)).map(|n| ublock(&n)));
                }
                // The first time, the first pages wait: most is there now.
                if changed && !ready() {
                    load(dir);
                    changed = !ready();
                }
            }
            // Offline, say: no use in waiting on.
            if !ready() {
                STATE.write().unwrap().patience = None;
                release();
            }
            match scripts(dir, fetch) {
                Ok(new) => changed |= new,
                Err(e) => {
                    eprintln!("no scripts against ads: {e}");
                    failed = true;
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
fn plausible(text: &[u8], main: bool) -> bool {
    let Ok(text) = std::str::from_utf8(text) else { return false };
    let text = text.trim_start_matches('\u{feff}');
    if main { text.starts_with("[Adblock") && text.len() > 10_000 } else { text.starts_with(['!', '[', '@', '|', '#']) }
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

/// The same when such a process starts, on a thread of its own: pages wait for the rules, as in [`start`].
#[allow(dead_code)] // only Chromium's program does
pub fn follow(dir: PathBuf) {
    expect_rules();
    std::thread::spawn(move || {
        read_first(&dir);
        if !ready() {
            // The browser is fetching them, and will say when they are there.
            std::thread::sleep(PATIENCE);
            release();
        }
    });
}

/// There are new rules, or there will be none: nobody waits any longer.
#[allow(dead_code)] // only Chromium's program does
pub fn renewed(dir: &Path) {
    load(dir);
    if !ready() {
        STATE.write().unwrap().patience = None;
        release();
    }
}

/// Builds the rules from the saved lists. With a main list missing there are no rules: the UI then says
/// that nothing is blocked.
fn load(dir: &Path) {
    let mut counts = HashMap::new();
    let mut read = |name: &str| {
        let text = std::fs::read_to_string(dir.join(name)).ok()?;
        counts.insert(name.to_owned(), text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('!')).count());
        Some(text)
    };
    let mut sorter = Sorter::default();
    let mut lists: Vec<String> = LISTS.iter().filter_map(|(name, _)| Some(sorter.sort(&read(name)?, Source::default()))).collect();
    if lists.len() < LISTS.len() {
        return;
    }
    let mut trusted = vec![];
    let (files, rules) = read_index(dir);
    for (name, from) in files {
        if let Some(text) = read(&name) {
            if from.trusted { &mut trusted } else { &mut lists }.push(sorter.sort(&for_us(&text), from));
        }
    }
    let own = sorter.sort(&rules.join("\n"), Source::default());
    let mut names: Vec<String> = UBLOCK.map(str::to_owned).into();
    while let Some(name) = names.pop() {
        if let Some(text) = read(&format!("{UBLOCK_PREFIX}{name}")) {
            names.extend(included(&text));
            trusted.push(sorter.sort(&for_us(&text), Source { trusted: true, harmful: false }));
        }
    }
    let [mut lists, trusted] = [lists, trusted].map(|all| all.into_iter().map(|list| sorter.without_shown(list)).collect::<Vec<_>>());
    lists.extend([own, ours()]);
    // Only the browser itself writes them: two at once could leave half a list.
    if WAKE.lock().unwrap().is_some() {
        let _ = save(&dir.join(GECKO), for_gecko(lists.iter().chain(&trusted)).as_bytes());
        let _ = save(&dir.join(COMBINED), [lists.join("\n"), trusted.join("\n")].join("\n").as_bytes());
    }
    let mut engine = build(lists, trusted);
    if let Some(scripts) = read(SCRIPTS).and_then(|s| serde_json::from_str::<Vec<Resource>>(&s).ok()) {
        engine.use_resources(scripts);
    }
    STATE.write().unwrap().rules = Some(Arc::new(Rules { engine, pages: sorter.done() }));
    *COUNTS.lock().unwrap() = Some(counts);
    release();
}

/// Writes down which lists are in use, and removes those that no longer are. Whether that is new.
fn index(dir: &Path, files: &[File], rules: &[String]) -> std::io::Result<bool> {
    let names: Vec<(String, bool)> = files.iter().map(|f| (f.name(), f.from.trusted)).collect();
    let harmful: Vec<String> = files.iter().filter(|f| f.from.harmful).map(File::name).collect();
    let text = serde_json::json!({ "files": names, "harmful": harmful, "rules": rules }).to_string();
    let path = dir.join(INDEX);
    if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
        return Ok(false);
    }
    save(&path, text.as_bytes())?;
    for entry in std::fs::read_dir(dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(CHOSEN_PREFIX) && !names.iter().any(|(n, _)| *n == name) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(true)
}

fn read_index(dir: &Path) -> (Vec<(String, Source)>, Vec<String>) {
    #[derive(serde::Deserialize, Default)]
    struct Index {
        /// Their names, and whether they are trusted.
        files: Vec<(String, bool)>,
        #[serde(default)]
        harmful: Vec<String>,
        rules: Vec<String>,
    }
    let index: Index = std::fs::read_to_string(dir.join(INDEX)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let files = index.files.into_iter().map(|(name, trusted)| {
        let harmful = index.harmful.contains(&name);
        (name, Source { trusted, harmful })
    });
    (files.collect(), index.rules)
}

/// The lists a list names.
fn included(text: &str) -> Vec<String> {
    let names = text.lines().filter_map(|l| l.strip_prefix("!#include ")).map(str::trim);
    // Nothing but a plain name: it becomes a file here.
    names.filter(|n| n.strip_suffix(".txt").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))).map(str::to_owned).collect()
}

/// uBlock's lists have parts for certain browsers (`!#if`, `!#else`, `!#endif`): leaves those that fit.
fn for_us(text: &str) -> String {
    // Whether the parts we are in apply, the innermost last.
    let mut open: Vec<bool> = vec![];
    let mut kept = String::with_capacity(text.len());
    for line in text.lines() {
        if let Some(condition) = line.strip_prefix("!#if ") {
            open.push(applies_to_us(condition));
        } else if line.starts_with("!#else") {
            if let Some(last) = open.last_mut() {
                *last = !*last;
            }
        } else if line.starts_with("!#endif") {
            open.pop();
        } else if open.iter().all(|o| *o) {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    kept
}

/// What Gecko's own blocker takes of the lists, for a head start: it asks us about every request, but what it refuses itself it
/// does not even look up. It hides nothing, and knows servers only by their sites (a.test for www.a.test), so that rules for
/// "||www.a.test" would never fit. Without the anchor they do, now and then more than they should: then we say so.
fn for_gecko<'a>(lists: impl Iterator<Item = &'a String>) -> String {
    let mut kept = String::new();
    for line in lists.flat_map(|list| list.lines()) {
        if line.starts_with(['!', '[']) || ["##", "#@", "#?", "#$"].iter().any(|s| line.contains(s)) || line.ends_with("$document") {
            continue;
        }
        let (exception, rule) = line.strip_prefix("@@").map_or(("", line), |rule| ("@@", rule));
        let long = rule.strip_prefix("||").filter(|rule| rule[..rule.find(['/', '^', '$', '*']).unwrap_or(rule.len())].matches('.').count() > 1);
        [exception, long.unwrap_or(rule), "\n"].iter().for_each(|part| kept.push_str(part));
    }
    kept
}

/// `a && !b || c`, without brackets: the lists have none.
fn applies_to_us(condition: &str) -> bool {
    let one = |word: &str| match word.trim() {
        "env_chromium" | "cap_user_stylesheet" | "true" => true,
        word => word.strip_prefix('!').is_some_and(|word| !matches!(word.trim(), "env_chromium" | "cap_user_stylesheet" | "true")),
    };
    condition.split("||").any(|all| all.split("&&").all(one))
}

/// `trusted`: lists that may use all scripts.
fn build(lists: Vec<String>, trusted: Vec<String>) -> Engine {
    let mut set = FilterSet::new(false);
    for text in lists {
        set.add_filter_list(text, ParseOptions::default());
    }
    for text in trusted {
        set.add_filter_list(text, ParseOptions { permissions: PermissionMask::from_bits(1), ..Default::default() });
    }
    Engine::new_with_filter_set(set)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_by_rule_site_and_setting() {
        let mut sorter = Sorter::default();
        let list = "||tracker.test^$third-party\n||frames.test^$subdocument\n@@||tracker.test/ok.js\n||ads.test/player.js$script,redirect=noopjs\n||shop.test^$popup\n||scam.test^$all\n\
            ||own.test^$csp=script-src 'self',document\n||bait.test^$script,redirect=noopjs\n@@||bait.test^$redirect-rule,domain=news.test\n\
            /self.js$script,strict1p\n@@/self.js?fine$script\n@@||tracker.test/t.js$image,strict3p\n||hop.test^$doc,reason=tracker";
        let mut engine = build(vec![sorter.sort(list, Source::default())], vec![]);
        engine.use_resources(serde_json::from_str::<Vec<Resource>>(r#"[{"name":"noop.js","aliases":["noopjs"],"kind":{"mime":"application/javascript"},"content":"MQ=="}]"#).unwrap());
        STATE.write().unwrap().rules = Some(Arc::new(Rules { engine, pages: sorter.done() }));
        let page = "https://www.news.test/a";
        let check = |url, source, kind| check(url, page, source, kind, "GET");

        configure(true, &[], &Parts::new());
        assert_eq!(check("https://tracker.test/t.js", page, "script"), Verdict::Block);
        assert_eq!(check("https://tracker.test/ok.js", page, "script"), Verdict::Allow);
        assert_eq!(check("https://news.test/app.js", page, "script"), Verdict::Allow);
        // First party to the frame that asks.
        assert_eq!(check("https://tracker.test/t.js", "https://tracker.test", "script"), Verdict::Allow);
        assert_eq!(check("https://frames.test/", page, "sub_frame"), Verdict::Block);
        assert_eq!(check("https://frames.test/", page, "image"), Verdict::Allow);
        assert_eq!(check("https://ads.test/player.js", page, "script"), Verdict::StandIn("data:application/javascript;base64,MQ==".into()));
        assert_eq!(check("https://bait.test/a.js", page, "script"), Verdict::Block);
        assert_eq!(check("https://www.news.test/self.js", page, "script"), Verdict::Block);
        assert_eq!(check("https://www.news.test/self.js?fine", page, "script"), Verdict::Allow);
        assert_eq!(check("https://news.test/self.js", page, "script"), Verdict::Allow);
        assert_eq!(check("https://tracker.test/t.js", page, "image"), Verdict::Allow);

        // Pages: of some the user is warned, until they say otherwise; of trackers' own only if a rule says so.
        let open = |url: &str| super::check(url, url, page, "document", "GET");
        assert_eq!(open("https://scam.test/win"), Verdict::Barred);
        assert_eq!(open("https://tracker.test/"), Verdict::Allow);
        assert_eq!(open("https://hop.test/x"), Verdict::Barred);
        assert!(follows("https://hop.test/x") && !follows("https://scam.test/win"));
        assert!(popup("https://scam.test/win", page) && popup("https://shop.test/", page) && !popup("https://news.test/b", page));
        open_anyway("https://scam.test/win");
        assert_eq!(open("https://scam.test/lose"), Verdict::Allow);
        assert_eq!(opened_anyway(), ["https://scam.test/"]);
        assert_eq!(limits("https://own.test/a", "https://own.test/a", false).as_deref(), Some("script-src 'self'"));
        assert_eq!(limits(page, page, false), None);
        assert!(script_in_chromium(page, page).unwrap().contains("globalPrivacyControl"));
        assert!(script_in_chromium("https://own.test/", "https://own.test/").unwrap().contains(r#"of ["script-src 'self'"]"#));

        // What the user has hidden: in the page itself, at first; nothing that is no part.
        let parts = Parts::from([("news.test".into(), ["div.a", "x{}", "body > dialog"].map(String::from).to_vec())]);
        configure(true, &[], &parts);
        let hidden = |page, url, classes| hide(page, url, classes, "").map(|h| (h.parts.len(), h.special.len(), h.css().contains("div.a:not(")));
        assert_eq!([hidden(page, page, ""), hidden(page, page, "x"), hidden(page, "https://news.test/frame", ""), hidden("https://own.test/", "https://own.test/", "")], [Some((2, 1, true)), Some((0, 0, false)), Some((0, 0, false)), Some((0, 0, false))]);
        assert!(hides(page) && !hides("chrome://settings/"));

        configure(true, &["news.test".into()], &parts);
        assert!(hide(page, page, "", "").is_none() && !hides(page));
        assert_eq!(check("https://tracker.test/t.js", page, "script"), Verdict::Allow);
        assert!(!popup("https://shop.test/", page));
        configure(false, &[], &Parts::new());
        assert_eq!(check("https://tracker.test/t.js", page, "script"), Verdict::Allow);
        assert_eq!(script_in_chromium(page, page), None);
    }

    #[test]
    fn remembers_what_kind_of_list_it_is() {
        let dir = std::env::temp_dir().join(format!("nivium-index-{}", std::process::id()));
        let files = [(true, true), (false, true), (true, false)].map(|(trusted, harmful)| Source { trusted, harmful });
        let files: Vec<File> = files.iter().enumerate().map(|(i, from)| File::new(&format!("https://lists.test/{i}"), *from)).collect();
        assert!(index(&dir, &files, &["a.test##.x".into()]).unwrap());
        assert!(!index(&dir, &files, &["a.test##.x".into()]).unwrap());
        let (found, rules) = read_index(&dir);
        assert!(found.iter().map(|(name, from)| (name.clone(), *from)).eq(files.iter().map(|f| (f.name(), f.from))));
        assert_eq!(rules, ["a.test##.x"]);
        // As earlier versions wrote it.
        std::fs::write(dir.join(INDEX), r#"{"files":[["list-1.txt",true]],"rules":[]}"#).unwrap();
        assert!(read_index(&dir).0[0].1 == Source { trusted: true, harmful: false });
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn gives_gecko_what_it_understands() {
        let lists = ["! x\n||ads.test^\n||a.ads.test^$script\n@@||b.ads.test/x.js\n##.ad\nnews.test#@#.ad\n||bad.test^$document".to_owned(), "/ad.js$1p\n||two.co.uk^\n".to_owned()];
        assert_eq!(for_gecko(lists.iter()), "||ads.test^\na.ads.test^$script\n@@b.ads.test/x.js\n/ad.js$1p\ntwo.co.uk^\n");
    }

    #[test]
    fn lets_google_hear_the_answer_about_cookies() {
        let engine = build(vec!["||google.com/log^$domain=~accounts.google.com".into(), ours()], vec![]);
        let blocks = |source: &str| engine.check_network_request(&Request::new("https://play.google.com/log?format=json&hasfast=true", source, "xmlhttprequest", "POST").unwrap()).should_block();
        assert!(!blocks("https://consent.google.com/c/o?continue=x"));
        assert!(!blocks("https://consent.google.pl/ml?continue=x"));
        assert!(!blocks("https://consent.youtube.com/m?continue=x"));
        assert!(blocks("https://www.google.com/search?q=x"));
        assert!(blocks("https://news.test/"));
    }

    #[test]
    fn finds_trackers_behind_other_names() {
        let engine = build(vec!["||tracker.test^$third-party\n||sockets.test^$websocket\n@@||wanted.news.test^$script".into()], vec![]);
        let page = "https://www.news.test/a";
        let check = |url, names: &[&str], kind| behind(&engine, url, &names.iter().map(|n| n.to_string()).collect::<Vec<_>>(), page, kind, "GET");
        assert!(check("https://metrics.news.test/t.js?x=1", &["news.tracker.test"], "script"));
        assert!(check("https://metrics.news.test/t.js", &["cdn.test", "news.tracker.test"], "script"));
        assert!(!check("https://metrics.news.test/t.js", &["cdn.test"], "script"));
        assert!(!check("https://metrics.news.test/t.js", &["not a name"], "script"));
        // An exception for the name the page uses.
        assert!(!check("https://wanted.news.test/t.js", &["news.tracker.test"], "script"));
        // The same site under another name.
        assert!(!check("https://a.tracker.test/t.js", &["b.tracker.test"], "script"));
        assert!(check("wss://live.news.test/", &["sockets.test"], "websocket"));
        assert!(!check("https://live.news.test/", &["sockets.test"], "script"));
    }

    #[test]
    fn hides_by_site_and_class() {
        let engine = build(vec!["##.ad-box\n##.ad-box > .inner\nnews.test###side-ad\nfine.test#@#.ad-box".into()], vec![]);
        // Not through STATE: the other test uses it.
        let seen = |url: &str| {
            let site = engine.url_cosmetic_resources(url);
            (site.hide_selectors.len(), engine.hidden_class_id_selectors(["x", "ad-box"], [""; 0], &site.exceptions).len())
        };
        assert_eq!(seen("https://news.test/"), (1, 2));
        assert_eq!(seen("https://fine.test/"), (0, 1));
    }

    #[test]
    fn fetches_side_by_side() {
        let urls: Vec<String> = (0..20).map(|i| i.to_string()).collect();
        let (now, most) = (Mutex::new(0), Mutex::new(0));
        let fetch = |url: &str| {
            let many = { let mut now = now.lock().unwrap(); *now += 1; *now };
            let mut most = most.lock().unwrap();
            *most = many.max(*most);
            drop(most);
            std::thread::sleep(Duration::from_millis(20));
            *now.lock().unwrap() -= 1;
            (url != "7").then(|| url.as_bytes().to_vec())
        };
        let texts = fetch_all(&fetch, &urls.iter().map(String::as_str).collect::<Vec<_>>());
        assert!(texts.iter().enumerate().all(|(i, text)| *text == (i != 7).then(|| i.to_string().into_bytes())));
        assert!((2..=8).contains(&*most.lock().unwrap()));
        assert!(fetch_all(&fetch, &[]).is_empty());
    }

    #[test]
    fn refuses_broken_lists() {
        assert!(!plausible(b"<html>Not found</html>", false));
        assert!(!plausible(b"[Adblock Plus 2.0]\n! cut short", true));
        assert!(plausible("\u{feff}! Title: small\na.test##.x".as_bytes(), false));
    }

    #[test]
    fn takes_codes_out_of_addresses() {
        let engine = build(vec!["$removeparam=utm_source\n||shop.test^$removeparam=ref".into()], vec![]);
        let clean = |url: &str| engine.check_network_request(&Request::new(url, url, "document", "GET").unwrap()).rewritten_url;
        assert_eq!(clean("https://news.test/a?utm_source=x&id=1").as_deref(), Some("https://news.test/a?id=1"));
        assert_eq!(clean("https://news.test/a?ref=x"), None);
    }

    #[test]
    fn takes_the_parts_for_us() {
        let text = "a\n!#if env_firefox\nb\n!#else\nc\n!#if !cap_html_filtering && env_chromium\nd\n!#endif\n!#endif\n!#if env_mobile || ext_ubol\ne\n!#endif\nf\n!#include more-1.txt\n!#include ../evil.txt";
        assert_eq!(for_us(text).lines().take(4).collect::<Vec<_>>(), ["a", "c", "d", "f"]);
        assert_eq!(included(text), ["more-1.txt"]);
    }

    #[test]
    fn scripts_by_site_and_trust() {
        let scripts = r#"[{"name":"trusted-x.js","aliases":["tx.js"],"kind":{"mime":"application/javascript"},"content":"ZnVuY3Rpb24geChhKXt9","permission":1}]"#;
        let engine = |trusted: bool| {
            let list = vec!["video.test##+js(trusted-x, 1)".to_owned()];
            let mut engine = if trusted { build(vec![], list) } else { build(list, vec![]) };
            engine.use_resources(serde_json::from_str::<Vec<Resource>>(scripts).unwrap());
            move |url: &str| engine.url_cosmetic_resources(url).injected_script
        };
        assert!(engine(true)("https://www.video.test/watch").contains("x(\"1\")"));
        assert!(engine(true)("https://other.test/").is_empty());
        assert!(engine(false)("https://video.test/").is_empty());
    }
}
