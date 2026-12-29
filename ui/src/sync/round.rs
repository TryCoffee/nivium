//! One time of bringing this computer and the server together. What is this computer's is behind `Local`.

use super::code::random_name;
use super::history::{Kept as Trail, MANY, MONTH, RECENT, Shared, month, oldest};
use super::merge::{self, Marks};
use super::server::{Put, Server, Trouble};
use crate::places::Visit;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Raised when older versions would read a part wrongly: they then ask for an update instead.
const FORMAT: u32 = 1;
/// How many versions back a part knows its own past. Who was away for longer gets nothing deleted.
const PAST: usize = 1000;

pub const BOOKMARKS: &str = "bookmarks";
pub const SETTINGS: &str = "settings";
/// One for each computer.
pub const COMPUTER: &str = "computer.";

/// A part as it is on the server, inside the encryption.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Doc<T> {
    format: u32,
    /// Made anew for every version.
    pub id: String,
    /// Those of the versions it came from, the latest last. If the one we know is not among them, the server was set
    /// back to an old copy, and what is missing there was not deleted by anybody.
    was: Vec<String>,
    pub data: T,
}

/// The version of a part that this computer was last the same as.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kept<T> {
    version: u64,
    doc: Doc<T>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OpenTab {
    pub url: String,
    pub title: String,
}

/// What the others show of a computer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Computer {
    pub name: String,
    pub system: String,
    /// When it last wrote this, in seconds since 1970.
    pub seen: u64,
    pub windows: Vec<Vec<OpenTab>>,
}

/// This computer's side.
pub trait Local {
    /// The bookmarks, and the `id` of the version they came from.
    fn marks(&self) -> (Marks, String);
    /// Takes in `all`, which was made of `was`; what has changed here since then stays.
    fn take_marks(&self, was: &Marks, all: &Marks, id: &str);
    /// The same for settings. `base` has what this version of the browser does not know: that is passed on.
    fn settings(&self, base: Option<&Value>) -> (Value, String);
    fn take_settings(&self, was: &Value, all: &Value, id: &str);
    /// Files, by the part's name.
    fn read(&self, part: &str) -> Option<Vec<u8>>;
    fn write(&self, part: &str, data: &[u8]);
    fn computer(&self) -> Computer;
    /// Looks at the history, and at what is known of its other copies, and changes them.
    fn history<T>(&self, act: impl FnOnce(&mut Vec<Visit>, &mut Trail) -> T) -> T;
}

/// What all computers change.
trait Part {
    type Data: Clone + PartialEq + Serialize + DeserializeOwned;
    const NAME: &str;
    fn ours(local: &impl Local, base: Option<&Self::Data>) -> (Self::Data, String);
    fn take(local: &impl Local, was: &Self::Data, all: &Self::Data, id: &str);
    /// `known`: this computer has synced before. Without a base, one that has not takes what the others have.
    fn merge(base: Option<&Self::Data>, ours: &Self::Data, theirs: &Self::Data, known: bool) -> Self::Data;
    fn is_sound(data: &Self::Data) -> bool;
}

struct Bookmarks;

impl Part for Bookmarks {
    type Data = Marks;
    const NAME: &str = BOOKMARKS;

    fn ours(local: &impl Local, _base: Option<&Marks>) -> (Marks, String) {
        local.marks()
    }

    fn take(local: &impl Local, was: &Marks, all: &Marks, id: &str) {
        local.take_marks(was, all, id);
    }

    fn merge(base: Option<&Marks>, ours: &Marks, theirs: &Marks, _known: bool) -> Marks {
        Marks::merge(base.unwrap_or(&Marks::default()), ours, theirs)
    }

    fn is_sound(data: &Marks) -> bool {
        data.is_sound()
    }
}

struct Preferences;

impl Part for Preferences {
    type Data = Value;
    const NAME: &str = SETTINGS;

    fn ours(local: &impl Local, base: Option<&Value>) -> (Value, String) {
        local.settings(base)
    }

    fn take(local: &impl Local, was: &Value, all: &Value, id: &str) {
        local.take_settings(was, all, id);
    }

    fn merge(base: Option<&Value>, ours: &Value, theirs: &Value, known: bool) -> Value {
        merge::values(base, Some(ours), Some(theirs), known).unwrap_or_default()
    }

    fn is_sound(data: &Value) -> bool {
        data.is_object()
    }
}

/// What a computer syncs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct What {
    pub bookmarks: bool,
    pub settings: bool,
    pub history: bool,
    /// Whether it is time to tell our part of the history, not only to hear the others'.
    pub tell: bool,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn month_of(part: &str) -> Option<u32> {
    part.strip_prefix(MONTH)?.parse().ok()
}

fn read<T: DeserializeOwned>(data: &[u8]) -> Result<T, Trouble> {
    #[derive(Deserialize)]
    struct Head {
        format: u32,
    }
    let head: Head = serde_json::from_slice(data).map_err(|_| Trouble::Damaged)?;
    if head.format > FORMAT {
        return Err(Trouble::Newer);
    }
    serde_json::from_slice(data).map_err(|_| Trouble::Damaged)
}

fn json(data: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(data).expect("it has no odd keys")
}

/// A part of the history as it is on the server, inside the encryption.
#[derive(Serialize, Deserialize)]
struct Told {
    format: u32,
    /// As in `Doc`. A computer's own part has neither.
    #[serde(default)]
    id: String,
    #[serde(default)]
    was: Vec<String>,
    history: Shared,
}

/// What is known of the server while the browser runs.
#[derive(Default)]
pub struct Known {
    /// The versions of the parts there.
    pub parts: BTreeMap<String, u64>,
    /// The other computers, by their names on the server.
    pub others: BTreeMap<String, (u64, Computer)>,
    /// What was last told of this one.
    told: Option<Computer>,
    /// And of its part of the history, with that part's version.
    trail: Option<(u64, Shared)>,
    /// The server had lost some of the history: it is to be told again, soon.
    pub lost: bool,
}

impl Known {
    /// Does everything there is to do; what goes wrong with one part does not keep the others from it.
    pub fn round(&mut self, server: &Server, local: &impl Local, device: &str, what: What) -> Result<(), Trouble> {
        let mut worst = Ok(());
        let mut and = |result: Result<(), Trouble>| match result {
            // The others would fail as well.
            Err(trouble @ (Trouble::Offline(_) | Trouble::Gone)) => Err(trouble),
            Err(trouble) => {
                worst = Err(trouble);
                Ok(())
            }
            Ok(()) => Ok(()),
        };
        if what.bookmarks {
            and(self.share::<Bookmarks>(server, local))?;
        }
        if what.settings {
            and(self.share::<Preferences>(server, local))?;
        }
        and(self.tell(server, local, device))?;
        and(self.hear(server, device))?;
        if what.history {
            and(self.hear_history(server, local, device))?;
            if what.tell || self.lost {
                and(self.tell_history(server, local, device))?;
            }
        }
        worst
    }

    /// Takes in what is new of the history there (`history.rs`).
    fn hear_history(&mut self, server: &Server, local: &impl Local, device: &str) -> Result<(), Trouble> {
        let (mine, oldest) = (format!("{RECENT}{device}"), oldest(now()));
        let mut worst = Ok(());
        // First what the computers say themselves: there it is that all was forgotten, and the months are gone for that.
        for months in [false, true] {
            let seen = local.history(|_, trail| trail.seen.clone());
            for (part, lost) in seen.keys().filter(|part| months && !self.parts.contains_key(*part)).filter_map(|part| Some((part, month_of(part)?))) {
                self.lost |= lost >= oldest;
                local.history(|visits, trail| {
                    trail.again(visits, lost);
                    trail.seen.remove(part);
                });
            }
            let wanted = |part: &str| if months { month_of(part).is_some_and(|m| m >= oldest) } else { part.starts_with(RECENT) && part != mine };
            let news: Vec<String> = self.parts.iter().filter(|(part, version)| wanted(part) && seen.get(*part).is_none_or(|s| s.0 != **version)).map(|(part, _)| part.clone()).collect();
            for part in news {
                match self.take_history(server, local, &part) {
                    Ok(_) => {}
                    Err(trouble @ (Trouble::Offline(_) | Trouble::Gone)) => return Err(trouble),
                    Err(trouble) => worst = Err(trouble),
                }
            }
        }
        worst
    }

    /// Reads a part, and takes it in.
    fn take_history(&mut self, server: &Server, local: &impl Local, part: &str) -> Result<Option<(u64, Told)>, Trouble> {
        let Some((version, data)) = server.get(part)? else {
            self.parts.remove(part);
            return Ok(None);
        };
        self.parts.insert(part.to_owned(), version);
        let told: Told = read(&data)?;
        self.lost |= local.history(|visits, trail| {
            // It does not come from the one we knew: the server was set back to an old copy, and what we had told it is not
            // there, whoever has written to it since.
            let lost = month_of(part).filter(|_| trail.seen.get(part).is_some_and(|(_, id)| *id != told.id && !told.was.contains(id)));
            trail.take(visits, part, (version, told.id.clone()), &told.history);
            if let Some(month) = lost {
                trail.again(visits, month);
            }
            lost.is_some()
        });
        Ok(Some((version, told)))
    }

    /// Writes what is new here: into this computer's own part, or, once that is a lot, into the months'.
    fn tell_history(&mut self, server: &Server, local: &impl Local, device: &str) -> Result<(), Trouble> {
        self.lost = false;
        let now = now();
        let recent = || local.history(|visits, trail| (trail.recent(visits, now), trail.swept));
        let (mut ours, swept) = recent();
        if ours.len() > MANY {
            for (month, what) in ours.by_month() {
                self.put_month(server, local, month, &what)?;
            }
            (ours, _) = recent();
        }
        let part = format!("{RECENT}{device}");
        let mut tries = 0;
        while self.trail.as_ref().is_none_or(|(version, told)| *told != ours || self.parts.get(&part) != Some(version)) {
            tries += 1;
            if tries > 3 {
                return Err(Trouble::Busy);
            }
            match server.put(&part, self.parts.get(&part).copied().unwrap_or(0), &json(&Told { format: FORMAT, id: String::new(), was: vec![], history: ours.clone() }))? {
                Put::Done(version) => {
                    self.parts.insert(part.clone(), version);
                    self.trail = Some((version, ours.clone()));
                }
                // Nobody else writes it, but an answer may have got lost.
                Put::Changed(version) => drop(self.parts.insert(part.clone(), version)),
            }
        }
        // All was forgotten: the others have been told, so nobody puts it back.
        if ours.cleared > swept {
            self.put_month(server, local, month(ours.cleared), &Shared { cleared: ours.cleared, ..Default::default() })?;
            local.history(|_, trail| (trail.swept, trail.changed) = (ours.cleared, true));
        }
        let first = oldest(now).max(month(ours.cleared));
        // What a computer said last that syncs no more: it would lie there for good, whatever is forgotten.
        let left: Vec<String> = self.parts.keys().filter(|part| part.strip_prefix(RECENT).is_some_and(|d| d != device && !self.parts.contains_key(&format!("{COMPUTER}{d}")))).cloned().collect();
        for part in left {
            let Some((version, told)) = self.take_history(server, local, &part)? else { continue };
            for (month, what) in told.history.by_month().into_iter().filter(|(m, _)| *m >= first) {
                self.put_month(server, local, month, &what)?;
            }
            self.drop_history(server, local, &part, version)?;
        }
        // What was forgotten with all the rest, and what is too old.
        let old: Vec<(String, u64)> = self.parts.iter().filter(|(part, _)| month_of(part).is_some_and(|m| m < first)).map(|(p, v)| (p.clone(), *v)).collect();
        for (part, version) in old {
            self.drop_history(server, local, &part, version)?;
        }
        Ok(())
    }

    fn drop_history(&mut self, server: &Server, local: &impl Local, part: &str, version: u64) -> Result<(), Trouble> {
        server.delete(part, version)?;
        self.parts.remove(part);
        local.history(|_, trail| trail.changed |= trail.seen.remove(part).is_some());
        Ok(())
    }

    /// Adds this to a month's part.
    fn put_month(&mut self, server: &Server, local: &impl Local, month: u32, what: &Shared) -> Result<(), Trouble> {
        let part = format!("{MONTH}{month}");
        for _ in 0..8 {
            let there = if self.parts.contains_key(&part) { self.take_history(server, local, &part)? } else { None };
            let (seen, id, mut was, theirs) = there.map_or_else(Default::default, |(version, t)| (version, t.id, t.was, t.history));
            let mut all = theirs.clone();
            all.join(what);
            all.fit();
            let (put, id) = if seen > 0 && all == theirs {
                (Put::Done(seen), id)
            } else {
                if seen > 0 {
                    was.push(id);
                    was.drain(..was.len().saturating_sub(PAST));
                }
                let id = random_name(4);
                (server.put(&part, seen, &json(&Told { format: FORMAT, id: id.clone(), was, history: all }))?, id)
            };
            match put {
                Put::Done(version) => {
                    self.parts.insert(part.clone(), version);
                    local.history(|visits, trail| {
                        trail.told(visits, what);
                        trail.seen.insert(part.clone(), (version, id));
                    });
                    return Ok(());
                }
                Put::Changed(0) => drop(self.parts.remove(&part)),
                Put::Changed(version) => drop(self.parts.insert(part.clone(), version)),
            }
        }
        Err(Trouble::Busy)
    }

    fn share<P: Part>(&mut self, server: &Server, local: &impl Local) -> Result<(), Trouble> {
        for _ in 0..8 {
            let there = self.parts.get(P::NAME).copied().unwrap_or(0);
            let base: Option<Kept<P::Data>> = local.read(P::NAME).and_then(|d| serde_json::from_slice(&d).ok());
            let theirs = match &base {
                _ if there == 0 => None,
                Some(b) if b.version == there => Some((there, b.doc.clone())),
                _ => match server.get(P::NAME)? {
                    Some((version, data)) => Some((version, read::<Doc<P::Data>>(&data)?)),
                    None => None,
                },
            };
            if theirs.as_ref().is_some_and(|(_, t)| !P::is_sound(&t.data)) {
                return Err(Trouble::Damaged);
            }
            let (ours, synced) = P::ours(local, base.as_ref().map(|b| &b.doc.data));
            let (seen, doc, new) = match theirs {
                // Nothing there yet, or no more: what we have is all there is.
                None => (0, Doc { format: FORMAT, id: random_name(4), was: vec![], data: ours.clone() }, true),
                Some((version, theirs)) => {
                    let known = base.as_ref().map(|b| &b.doc).filter(|b| b.id == synced);
                    let common = known.and_then(|b| match () {
                        // Both sides came from it.
                        _ if b.id == theirs.id || theirs.was.contains(&b.id) => Some(&b.data),
                        // The server was set back to what we have long had: all that is different here is newer.
                        _ if b.was.contains(&theirs.id) => Some(&theirs.data),
                        _ => None,
                    });
                    let all = P::merge(common, &ours, &theirs.data, known.is_some());
                    if all == theirs.data {
                        (version, theirs, false)
                    } else {
                        let mut was = theirs.was;
                        was.push(theirs.id);
                        was.drain(..was.len().saturating_sub(PAST));
                        (version, Doc { format: FORMAT, id: random_name(4), was, data: all }, true)
                    }
                }
            };
            let version = if new { server.put(P::NAME, seen, &json(&doc))? } else { Put::Done(seen) };
            let version = match version {
                Put::Done(version) => version,
                Put::Changed(version) => {
                    self.parts.insert(P::NAME.into(), version);
                    continue;
                }
            };
            self.parts.insert(P::NAME.into(), version);
            // First the version, then what we have: after a crash in between they do not fit, and nothing gets deleted.
            if base.is_none_or(|b| b.version != version || b.doc != doc) {
                local.write(P::NAME, &json(&Kept { version, doc: doc.clone() }));
            }
            if ours != doc.data || synced != doc.id {
                P::take(local, &ours, &doc.data, &doc.id);
            }
            return Ok(());
        }
        Err(Trouble::Busy)
    }

    /// Writes this computer's own part, if there is something new to say.
    fn tell(&mut self, server: &Server, local: &impl Local, device: &str) -> Result<(), Trouble> {
        let part = format!("{COMPUTER}{device}");
        let now = local.computer();
        let same = self.told.as_ref().is_some_and(|t| (&t.name, &t.windows) == (&now.name, &now.windows));
        if same && self.parts.contains_key(&part) {
            return Ok(());
        }
        let data = json(&serde_json::json!({ "format": FORMAT, "computer": now }));
        for _ in 0..3 {
            match server.put(&part, self.parts.get(&part).copied().unwrap_or(0), &data)? {
                Put::Done(version) => {
                    self.parts.insert(part, version);
                    self.told = Some(now);
                    return Ok(());
                }
                // Nobody else writes it, but an answer may have got lost.
                Put::Changed(version) => drop(self.parts.insert(part.clone(), version)),
            }
        }
        Err(Trouble::Busy)
    }

    /// Reads what the other computers have written since.
    fn hear(&mut self, server: &Server, device: &str) -> Result<(), Trouble> {
        #[derive(Deserialize)]
        struct Told {
            computer: Computer,
        }
        let there: BTreeMap<String, u64> = self.parts.iter().filter_map(|(part, v)| Some((part.strip_prefix(COMPUTER)?.to_owned(), *v))).filter(|(d, _)| d != device).collect();
        self.others.retain(|d, _| there.contains_key(d));
        let mut worst = Ok(());
        for (other, version) in there {
            if self.others.get(&other).is_some_and(|(v, _)| *v == version) {
                continue;
            }
            match server.get(&format!("{COMPUTER}{other}")) {
                Ok(Some((version, data))) => match read::<Told>(&data) {
                    Ok(told) => drop(self.others.insert(other, (version, told.computer))),
                    Err(trouble) => worst = Err(trouble),
                },
                Ok(None) => drop(self.others.remove(&other)),
                Err(trouble @ (Trouble::Offline(_) | Trouble::Gone)) => return Err(trouble),
                Err(trouble) => worst = Err(trouble),
            }
        }
        worst
    }
}

#[cfg(test)]
mod tests {
    use super::super::code::Secret;
    use super::super::merge::{BAR, Item, Page};
    use super::super::server::{Answer, Request};
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;
    use std::collections::{BTreeSet, HashMap};
    use std::sync::{Arc, Mutex};

    /// A server as the real one is, which can also be made to fail.
    #[derive(Default, Clone)]
    struct Fake {
        parts: BTreeMap<String, (u64, Vec<u8>)>,
        count: u64,
        /// How many of the next answers get lost on the way back.
        lost: u32,
        requests: Vec<String>,
    }

    fn answer(fake: &Mutex<Fake>, r: Request) -> Result<Answer, String> {
        let mut f = fake.lock().unwrap();
        let part = r.url.split_once("/v1/").unwrap().1.split_once('/').unwrap().1.to_owned();
        f.requests.push(format!("{} {part}", r.method));
        let at = f.parts.get(&part).map_or(0, |p| p.0);
        let seen = r.headers.iter().find(|h| h.0 == "If-Match").map(|h| h.1.trim_matches('"').parse::<u64>().unwrap());
        let (status, etag, body) = match (r.method.as_str(), seen) {
            ("GET", _) if at == 0 => (404, 0, vec![]),
            ("GET", _) => (200, at, f.parts[&part].1.clone()),
            ("PUT", Some(seen)) if seen == at => {
                f.count += 1;
                let count = f.count;
                f.parts.insert(part, (count, r.body));
                (204, count, vec![])
            }
            ("DELETE", Some(seen)) if seen == at => {
                f.count += 1;
                f.parts.remove(&part);
                (204, f.count, vec![])
            }
            ("PUT" | "DELETE", Some(_)) => (412, at, vec![]),
            other => panic!("{other:?}"),
        };
        if f.lost > 0 {
            f.lost -= 1;
            return Err("lost".into());
        }
        Ok(Answer { status, etag: format!("\"{etag}\""), body })
    }

    #[derive(Default)]
    struct Pc {
        marks: RefCell<(Marks, String)>,
        settings: RefCell<(Value, String)>,
        files: RefCell<HashMap<String, Vec<u8>>>,
        tabs: RefCell<Vec<OpenTab>>,
        trail: RefCell<(Vec<Visit>, Trail)>,
        /// The user adds this while the server is being asked.
        meanwhile: RefCell<Option<String>>,
        known: RefCell<Known>,
        name: String,
    }

    impl Local for Pc {
        fn marks(&self) -> (Marks, String) {
            let now = self.marks.borrow().clone();
            if let Some(url) = self.meanwhile.borrow_mut().take() {
                add(&mut self.marks.borrow_mut().0, &url);
            }
            now
        }
        fn take_marks(&self, was: &Marks, all: &Marks, id: &str) {
            let new = Marks::catch_up(was, &self.marks.borrow().0, all);
            *self.marks.borrow_mut() = (new, id.into());
        }
        fn settings(&self, _: Option<&Value>) -> (Value, String) {
            self.settings.borrow().clone()
        }
        fn take_settings(&self, _: &Value, all: &Value, id: &str) {
            *self.settings.borrow_mut() = (all.clone(), id.into());
        }
        fn history<T>(&self, act: impl FnOnce(&mut Vec<Visit>, &mut Trail) -> T) -> T {
            let (visits, trail) = &mut *self.trail.borrow_mut();
            act(visits, trail)
        }
        fn read(&self, part: &str) -> Option<Vec<u8>> {
            self.files.borrow().get(part).cloned()
        }
        fn write(&self, part: &str, data: &[u8]) {
            self.files.borrow_mut().insert(part.into(), data.into());
        }
        fn computer(&self) -> Computer {
            Computer { name: self.name.clone(), system: "Linux".into(), seen: 1, windows: vec![self.tabs.borrow().clone()] }
        }
    }

    fn add(m: &mut Marks, url: &str) {
        m.pages.insert(url.into(), Page { title: url.into(), added: 1, folder: BAR.into() });
        m.order.entry(BAR.into()).or_default().push(Item::Page(url.into()));
    }

    fn remove(m: &mut Marks, url: &str) {
        m.pages.remove(url);
        m.order.values_mut().for_each(|o| o.retain(|i| *i != Item::Page(url.into())));
        m.order.retain(|_, o| !o.is_empty());
    }

    impl Pc {
        fn new(name: &str, pages: &[&str]) -> Self {
            let pc = Pc { name: name.into(), settings: RefCell::new((json!({}), String::new())), ..Default::default() };
            pages.iter().for_each(|p| add(&mut pc.marks.borrow_mut().0, p));
            pc
        }
        fn has(&self) -> Vec<String> {
            self.marks.borrow().0.pages.keys().cloned().collect()
        }
        fn sync(&self, server: &(Arc<Mutex<Fake>>, Server)) -> Result<(), Trouble> {
            let mut known = self.known.borrow_mut();
            known.parts = server.0.lock().unwrap().parts.iter().map(|(n, p)| (n.clone(), p.0)).collect();
            known.round(&server.1, self, &self.name, What { bookmarks: true, settings: true, history: true, tell: true })
        }
    }

    fn server() -> (Arc<Mutex<Fake>>, Server) {
        let fake = Arc::new(Mutex::new(Fake::default()));
        let there = fake.clone();
        (fake, Server { address: "https://x.example/".into(), secret: Secret::new(), wire: Arc::new(move |r| answer(&there, r)) })
    }

    #[test]
    fn two_computers() {
        let server = server();
        let (a, b) = (Pc::new("a", &["1", "2"]), Pc::new("b", &["2", "3"]));
        *a.settings.borrow_mut() = (json!({ "theme": "Dark" }), String::new());
        *b.settings.borrow_mut() = (json!({ "theme": "Light" }), String::new());
        a.sync(&server).unwrap();
        b.sync(&server).unwrap();
        a.sync(&server).unwrap();
        assert_eq!((a.has(), b.has()), (vec!["1".into(), "2".into(), "3".into()], a.has()));
        // Who joins gets the others' settings; from then on, the last change wins.
        assert_eq!(b.settings.borrow().0["theme"], "Dark");
        b.settings.borrow_mut().0 = json!({ "theme": "System" });
        b.sync(&server).unwrap();
        a.sync(&server).unwrap();
        assert_eq!(a.settings.borrow().0["theme"], "System");
        // Each sees the other's tabs, and not its own among them.
        *b.tabs.borrow_mut() = vec![OpenTab { url: "https://t.example/".into(), title: "T".into() }];
        b.sync(&server).unwrap();
        a.sync(&server).unwrap();
        let known = a.known.borrow();
        assert_eq!(known.others.keys().collect::<Vec<_>>(), ["b"]);
        assert_eq!(known.others["b"].1.windows[0][0].title, "T");
        drop(known);
        // Deleted on one, gone on the other. Nothing new: nothing is asked.
        remove(&mut a.marks.borrow_mut().0, "2");
        a.sync(&server).unwrap();
        b.sync(&server).unwrap();
        assert_eq!(b.has(), ["1", "3"]);
        a.sync(&server).unwrap();
        server.0.lock().unwrap().requests.clear();
        a.sync(&server).unwrap();
        b.sync(&server).unwrap();
        assert_eq!(server.0.lock().unwrap().requests, Vec::<String>::new());
        // The server never saw any of it.
        for (_, sealed) in server.0.lock().unwrap().parts.values() {
            assert!(!sealed.windows(7).any(|w| w == b"example"));
        }
    }

    #[test]
    fn what_can_go_wrong() {
        let server = server();
        let (a, b) = (Pc::new("a", &["1", "2", "3"]), Pc::new("b", &[]));
        // Both write at the same time: the second knows of nothing there yet.
        a.sync(&server).unwrap();
        b.known.borrow_mut().round(&server.1, &b, "b", What { bookmarks: true, settings: true, history: true, tell: true }).unwrap();
        assert_eq!(b.has(), ["1", "2", "3"]);
        // The answer to a deletion gets lost; the server has it.
        remove(&mut b.marks.borrow_mut().0, "1");
        server.0.lock().unwrap().lost = 1;
        assert!(matches!(b.sync(&server), Err(Trouble::Offline(_))));
        b.sync(&server).unwrap();
        a.sync(&server).unwrap();
        assert_eq!((a.has(), b.has()), (vec!["2".into(), "3".into()], a.has()));
        // Something is added while the server is asked.
        add(&mut b.marks.borrow_mut().0, "b");
        b.sync(&server).unwrap();
        *a.meanwhile.borrow_mut() = Some("late".into());
        a.sync(&server).unwrap();
        assert_eq!(a.has(), ["2", "3", "b", "late"]);
        a.sync(&server).unwrap();
        b.sync(&server).unwrap();
        assert_eq!(b.has(), ["2", "3", "b", "late"]);

        // The server is set back to an old copy of its data: here everything is newer, also what was deleted.
        a.settings.borrow_mut().0 = json!({ "theme": "Light" });
        add(&mut a.marks.borrow_mut().0, "short");
        a.sync(&server).unwrap();
        b.sync(&server).unwrap();
        let old = server.0.lock().unwrap().clone();
        a.settings.borrow_mut().0 = json!({ "theme": "Dark" });
        remove(&mut a.marks.borrow_mut().0, "short");
        add(&mut a.marks.borrow_mut().0, "new");
        a.sync(&server).unwrap();
        b.sync(&server).unwrap();
        server.0.lock().unwrap().parts = old.parts.clone();
        b.sync(&server).unwrap();
        a.sync(&server).unwrap();
        assert_eq!((b.has(), b.settings.borrow().0["theme"].clone()), (["2", "3", "b", "late", "new"].map(String::from).to_vec(), json!("Dark")));
        // Again, and before we look somebody else goes on from there: then nothing is deleted.
        server.0.lock().unwrap().parts = old.parts;
        let c = Pc::new("c", &["c"]);
        c.sync(&server).unwrap();
        for pc in [&a, &b, &c] {
            pc.sync(&server).unwrap();
        }
        assert_eq!((a.has(), b.has(), c.has()), (["2", "3", "b", "c", "late", "new", "short"].map(String::from).to_vec(), a.has(), a.has()));
        assert_eq!((&a.settings.borrow().0["theme"], &c.settings.borrow().0["theme"]), (&json!("Dark"), &json!("Dark")));
        remove(&mut a.marks.borrow_mut().0, "short");
        a.sync(&server).unwrap();
        b.sync(&server).unwrap();
        // It loses everything.
        server.0.lock().unwrap().parts.clear();
        a.sync(&server).unwrap();
        b.sync(&server).unwrap();
        assert_eq!((a.has().len(), b.has().len()), (6, 6));

        // A computer loses its bookmarks (a new profile, a damaged file): they come back, and are deleted nowhere.
        *b.marks.borrow_mut() = Default::default();
        b.sync(&server).unwrap();
        assert_eq!(b.has().len(), 6);
        // Or an old file of its own comes back.
        let old = a.marks.borrow().clone();
        remove(&mut a.marks.borrow_mut().0, "c");
        a.sync(&server).unwrap();
        *a.marks.borrow_mut() = old;
        add(&mut a.marks.borrow_mut().0, "again");
        a.sync(&server).unwrap();
        b.sync(&server).unwrap();
        assert!(a.has().len() == 7 && b.has() == a.has());

        // What nobody of ours wrote is not used, and not written over.
        let good = server.0.lock().unwrap().parts.clone();
        server.0.lock().unwrap().parts.insert(BOOKMARKS.into(), (900, b"garbage garbage garbage garbage garbage".to_vec()));
        assert_eq!(a.sync(&server), Err(Trouble::Damaged));
        assert_eq!((a.has().len(), server.0.lock().unwrap().parts[BOOKMARKS].0), (7, 900));
        // Nor a newer browser's.
        let newer = server.1.secret.seal(BOOKMARKS, br#"{"format":2,"pages":"all new"}"#);
        server.0.lock().unwrap().parts.insert(BOOKMARKS.into(), (901, newer));
        a.settings.borrow_mut().0 = json!({ "theme": "Dark" });
        assert_eq!(a.sync(&server), Err(Trouble::Newer));
        // The rest goes on.
        server.0.lock().unwrap().parts.insert(BOOKMARKS.into(), good[BOOKMARKS].clone());
        b.sync(&server).unwrap();
        assert_eq!(b.settings.borrow().0["theme"], "Dark");
    }

    /// Many computers, answers that get lost, the server set back now and then: nothing is lost that nobody deleted.
    #[test]
    fn bad_weather() {
        for seed in 0..150u64 {
            let mut n = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut roll = |sides: u64| {
                n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (n >> 33) % sides
            };
            let server = server();
            let pcs = [Pc::new("a", &["a"]), Pc::new("b", &["b"]), Pc::new("c", &[])];
            let (mut all, mut deleted) = (BTreeSet::from(["a".to_owned(), "b".to_owned()]), BTreeSet::new());
            let mut copy = None;
            for i in 0..50 {
                let pc = &pcs[roll(3) as usize];
                match roll(12) {
                    0..=3 => {
                        add(&mut pc.marks.borrow_mut().0, &format!("p{i}"));
                        all.insert(format!("p{i}"));
                    }
                    4 => {
                        let has = pc.has();
                        if !has.is_empty() {
                            let url = has[roll(has.len() as u64) as usize].clone();
                            remove(&mut pc.marks.borrow_mut().0, &url);
                            deleted.insert(url);
                        }
                    }
                    5 => copy = Some(server.0.lock().unwrap().parts.clone()),
                    6 if roll(3) == 0 => {
                        if let Some(old) = &copy {
                            server.0.lock().unwrap().parts = old.clone();
                        }
                    }
                    7 => {
                        server.0.lock().unwrap().lost = 1 + roll(3) as u32;
                        let _ = pc.sync(&server);
                        server.0.lock().unwrap().lost = 0;
                    }
                    8 => {
                        *pc.meanwhile.borrow_mut() = Some(format!("m{i}"));
                        all.insert(format!("m{i}"));
                        pc.sync(&server).unwrap();
                    }
                    _ => pc.sync(&server).unwrap(),
                }
            }
            for _ in 0..3 {
                pcs.iter().for_each(|pc| pc.sync(&server).unwrap());
            }
            assert!(pcs.iter().all(|pc| pc.has() == pcs[0].has() && pc.marks.borrow().0 == pcs[0].marks.borrow().0), "seed {seed}");
            for url in all.difference(&deleted) {
                assert!(pcs[0].has().contains(url), "seed {seed}: {url} was lost");
            }
        }
    }

    impl Pc {
        fn visit(&self, url: &str, last: u64) {
            self.history(|visits, _| match visits.iter_mut().find(|v| v.url == url) {
                Some(v) => (v.visits, v.last, v.new) = (v.visits + 1, last, true),
                None => visits.push(Visit { url: url.into(), title: format!("About {url}"), visits: 1, last, new: true }),
            });
        }
        fn forget(&self, url: Option<&str>, until: u64) {
            self.history(|visits, trail| {
                visits.retain(|v| url.is_some_and(|url| v.url != url));
                trail.forget(url, until);
            });
        }
        fn went(&self) -> BTreeMap<String, u64> {
            self.trail.borrow().0.iter().map(|v| (v.url.clone(), v.last)).collect()
        }
    }

    fn page(i: u64) -> String {
        format!("https://{i}.example/")
    }

    fn parts(server: &(Arc<Mutex<Fake>>, Server), prefix: &str) -> usize {
        server.0.lock().unwrap().parts.keys().filter(|p| p.starts_with(prefix)).count()
    }

    #[test]
    fn history_of_two() {
        let server = server();
        let (a, b, day) = (Pc::new("a", &[]), Pc::new("b", &[]), 86_400);
        let start = now() - 100 * day;
        // Much at first: it goes to the months at once. A few pages stay with the computer that saw them.
        (0..12).for_each(|i| a.visit(&page(i), start + i * 7 * day));
        b.visit(&page(3), start + 99 * day);
        for pc in [&a, &b, &a] {
            pc.sync(&server).unwrap();
        }
        assert_eq!((a.went().len(), a.went()), (12, b.went()));
        assert!(parts(&server, MONTH) >= 3 && parts(&server, RECENT) == 2);
        assert_eq!(a.went()[&page(3)], start + 99 * day);
        // Nothing new: nothing is asked, also after a new start but for what is recent here.
        server.0.lock().unwrap().requests.clear();
        a.sync(&server).unwrap();
        assert!(server.0.lock().unwrap().requests.is_empty());
        *a.known.borrow_mut() = Known::default();
        a.sync(&server).unwrap();
        assert!(!server.0.lock().unwrap().requests.iter().any(|r| r.contains(MONTH)));
        b.sync(&server).unwrap();
        // One page more: no month is touched.
        a.visit(&page(50), start + 99 * day);
        server.0.lock().unwrap().requests.clear();
        a.sync(&server).unwrap();
        b.sync(&server).unwrap();
        assert_eq!(server.0.lock().unwrap().requests, ["PUT recent.a", "GET recent.a"]);
        // A third one gets it all; none of it can be read on the server.
        let c = Pc::new("c", &[]);
        c.sync(&server).unwrap();
        assert_eq!((c.went().len(), c.went()), (13, a.went()));
        assert!(!server.0.lock().unwrap().parts.values().any(|(_, sealed)| sealed.windows(8).any(|w| w == b".example")));
        // Forgotten on one, gone on all, and for those who come later.
        b.forget(Some(&page(0)), now());
        for pc in [&b, &a, &c] {
            pc.sync(&server).unwrap();
        }
        let d = Pc::new("d", &[]);
        d.sync(&server).unwrap();
        assert!([&a, &b, &c, &d].iter().all(|pc| pc.went().len() == 12 && !pc.went().contains_key(&page(0))));
        // All of it; one computer was away, and had seen something before and after.
        b.visit(&page(60), now() - 5);
        c.forget(None, now());
        b.visit(&page(61), now() + 5);
        for pc in [&c, &a, &d, &b, &a, &c, &d] {
            pc.sync(&server).unwrap();
        }
        assert!([&a, &b, &c, &d].iter().all(|pc| pc.went().keys().eq([&page(61)])));
        assert_eq!(parts(&server, MONTH), 1);
        let e = Pc::new("e", &[]);
        e.sync(&server).unwrap();
        assert_eq!(e.went(), a.went());
        // A computer that syncs no more: its last pages are kept, but not what it had said.
        d.visit(&page(65), now() + 6);
        d.sync(&server).unwrap();
        server.0.lock().unwrap().parts.remove("computer.d");
        a.sync(&server).unwrap();
        assert!(!server.0.lock().unwrap().parts.contains_key("recent.d"));
        e.sync(&server).unwrap();
        assert!(e.went().contains_key(&page(65)) && e.went() == a.went());
        // Two years, no more.
        a.visit(&page(70), now() - 800 * day);
        a.sync(&server).unwrap();
        e.sync(&server).unwrap();
        assert_eq!((a.went().len(), e.went().len()), (3, 2));
    }

    /// As `bad_weather`, for the history.
    #[test]
    fn history_in_bad_weather() {
        for seed in 0..300u64 {
            let mut n = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut roll = |sides: u64| {
                n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (n >> 33) % sides
            };
            let server = server();
            let pcs = [Pc::new("a", &[]), Pc::new("b", &[]), Pc::new("c", &[])];
            let start = now() - 90 * 86_400;
            let (mut there, mut copy) = (BTreeMap::new(), None);
            for i in 0..90u64 {
                let (pc, at) = (&pcs[roll(3) as usize], start + i * 86_400);
                match roll(14) {
                    0..=6 => {
                        let url = page(roll(30));
                        pc.visit(&url, at);
                        there.insert(url, at);
                    }
                    7 if roll(2) == 0 => {
                        let url = page(roll(30));
                        pc.forget(Some(&url), at);
                        there.remove(&url);
                    }
                    8 if roll(6) == 0 => {
                        pc.forget(None, at);
                        there.clear();
                    }
                    9 => copy = Some(server.0.lock().unwrap().parts.clone()),
                    10 if roll(3) == 0 => {
                        if let Some(old) = &copy {
                            server.0.lock().unwrap().parts = old.clone();
                        }
                    }
                    11 => {
                        server.0.lock().unwrap().lost = 1 + roll(3) as u32;
                        let _ = pc.sync(&server);
                        server.0.lock().unwrap().lost = 0;
                    }
                    _ => pc.sync(&server).unwrap(),
                }
            }
            for _ in 0..4 {
                pcs.iter().for_each(|pc| pc.sync(&server).unwrap());
            }
            // A new one finds the same there.
            let new = Pc::new("d", &[]);
            new.sync(&server).unwrap();
            for pc in pcs.iter().chain([&new]) {
                assert_eq!(pc.went(), there, "seed {seed}, {}", pc.name);
            }
        }
    }
}
