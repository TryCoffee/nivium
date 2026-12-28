//! The history on all the user's computers. It is large and changes all the time, so it does not go over as a whole:
//!
//! - `recent.COMPUTER`: what this computer has seen or forgotten lately. Only it writes there, often, and little.
//! - `history.202612`: one for each month, of the pages last seen in it. When a computer has enough that is recent, it
//!   puts that there, and starts again with nothing. Old months stay as they are, and nobody fetches them twice.
//!
//! A page is what both sides know of it: the later time, the larger number of visits (so what two computers count
//! before they hear of each other is not added up). Taking the same in twice, late, or in another order changes nothing,
//! so there is no last common version, as `merge.rs` needs one: whatever a server forgets or brings back, the computers
//! put right.
//!
//! What was forgotten is told as a time, for all history or for one page: nothing seen until then comes back. The page is
//! named by a hash, or the list of what was forgotten would be what it is there to prevent.

use crate::places::Visit;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};

pub const RECENT: &str = "recent.";
pub const MONTH: &str = "history.";
/// The months there are on the server, this one too. What is older stays where it is.
const MONTHS: u32 = 24;
/// So much is recent.
pub const MANY: usize = if cfg!(test) { 5 } else { 200 };
/// The server takes 8 MB for a part; a page takes about 260 bytes. Those seen last go first.
const ROOM: usize = 7 << 20;
/// Some titles are whole texts.
const TITLE: usize = 300;

/// What goes over: one part, or a piece of one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Shared {
    /// By address: the title, how often, and when last.
    #[serde(default)]
    pub pages: BTreeMap<String, (String, u32, u64)>,
    /// By a page's `mark`: until when it is forgotten.
    #[serde(default)]
    pub gone: BTreeMap<String, u64>,
    /// Until when all is.
    #[serde(default)]
    pub cleared: u64,
}

/// What a computer in sync keeps with its history (`places.json`), in one file, so that both always fit together.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// The version of each part that is in our history, and its `id`.
    pub seen: BTreeMap<String, (u64, String)>,
    /// As in `Shared`, and whether a month has it.
    #[serde(default)]
    gone: BTreeMap<String, (u64, bool)>,
    #[serde(default)]
    pub cleared: u64,
    /// That is so on the server, too: the months until then are gone.
    #[serde(default)]
    pub swept: u64,
    /// Something here is not in the file yet; and something was taken out of the history.
    #[serde(skip)]
    pub changed: bool,
    #[serde(skip)]
    pub dropped: bool,
}

fn mark(url: &str) -> String {
    super::code::hex(&Sha256::digest(url)[..12])
}

/// 202612.
pub fn month(time: u64) -> u32 {
    // Days since 1970 to a date (Howard Hinnant's `civil_from_days`), in UTC: the same everywhere.
    let days = time / 86_400 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let m = (5 * day + 2) / 153;
    let (m, next) = if m < 10 { (m + 3, 0) } else { (m - 9, 1) };
    ((year + era * 400 + next) * 100 + m) as u32
}

/// The first of the months the server has.
pub fn oldest(now: u64) -> u32 {
    let (year, m) = (month(now) / 100, month(now) % 100);
    let months = year * 12 + m - 1 - (MONTHS - 1);
    months / 12 * 100 + months % 12 + 1
}

/// Whether other computers can do anything with it.
fn worth(url: &str) -> bool {
    url.starts_with("http")
}

fn short(title: &str) -> String {
    title.chars().take(TITLE).collect()
}

impl Shared {
    fn forgets(&self, url: &str, last: u64) -> bool {
        last <= self.cleared || !self.gone.is_empty() && self.gone.get(&mark(url)).is_some_and(|until| last <= *until)
    }

    /// Both together.
    pub fn join(&mut self, other: &Shared) {
        self.cleared = self.cleared.max(other.cleared);
        for (page, until) in &other.gone {
            let ours = self.gone.entry(page.clone()).or_default();
            *ours = (*ours).max(*until);
        }
        for (url, (title, visits, last)) in &other.pages {
            let ours = self.pages.entry(url.clone()).or_insert_with(|| (title.clone(), *visits, *last));
            if !title.is_empty() && (ours.0.is_empty() || (*last, title) > (ours.2, &ours.0)) {
                ours.0.clone_from(title);
            }
            (ours.1, ours.2) = (ours.1.max(*visits), ours.2.max(*last));
        }
        let cleared = self.cleared;
        self.gone.retain(|_, until| *until > cleared);
        let mut pages = std::mem::take(&mut self.pages);
        pages.retain(|url, page| !self.forgets(url, page.2));
        self.pages = pages;
    }

    /// Keeps what the server takes.
    pub fn fit(&mut self) {
        let size = |url: &String, title: &String| url.len() + title.len() + 60;
        if self.pages.iter().map(|(url, page)| size(url, &page.0)).sum::<usize>() <= ROOM {
            return;
        }
        let mut pages: Vec<_> = std::mem::take(&mut self.pages).into_iter().collect();
        pages.sort_by_key(|(_, page)| std::cmp::Reverse(page.2));
        let mut room = ROOM;
        self.pages = pages.into_iter().take_while(|(url, page)| room.checked_sub(size(url, &page.0)).map(|left| room = left).is_some()).collect();
    }

    /// What of it belongs into which month's part.
    pub fn by_month(&self) -> BTreeMap<u32, Shared> {
        let mut months: BTreeMap<u32, Shared> = BTreeMap::new();
        for (url, page) in &self.pages {
            months.entry(month(page.2)).or_default().pages.insert(url.clone(), page.clone());
        }
        for (page, until) in &self.gone {
            months.entry(month(*until)).or_default().gone.insert(page.clone(), *until);
        }
        months.values_mut().for_each(|m| m.cleared = self.cleared);
        months
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty() && self.gone.is_empty()
    }

    pub fn len(&self) -> usize {
        self.pages.len() + self.gone.len()
    }
}

impl Kept {
    /// In sync from now on: the others know nothing of what is here yet.
    pub fn begin(visits: &mut [Visit]) -> Self {
        visits.iter_mut().for_each(|v| v.new = worth(&v.url));
        Self::default()
    }

    /// What no month has yet, of the time for which there are months.
    pub fn recent(&self, visits: &[Visit], now: u64) -> Shared {
        let oldest = oldest(now);
        Shared {
            pages: visits.iter().filter(|v| v.new && worth(&v.url) && month(v.last) >= oldest).map(|v| (v.url.clone(), (short(&v.title), v.visits, v.last))).collect(),
            gone: self.gone.iter().filter(|(_, (until, there))| !there && month(*until) >= oldest).map(|(page, (until, _))| (page.clone(), *until)).collect(),
            cleared: self.cleared,
        }
    }

    /// The user forgets a page, or all of them.
    pub fn forget(&mut self, url: Option<&str>, now: u64) {
        self.changed = true;
        match url {
            Some(url) if worth(url) => drop(self.gone.insert(mark(url), (now, false))),
            Some(_) => {}
            None => (self.cleared, self.gone) = (now, BTreeMap::new()),
        }
    }

    /// Takes in a part, at this version. Whether that changed the history.
    pub fn take(&mut self, visits: &mut Vec<Visit>, part: &str, version: (u64, String), theirs: &Shared) -> bool {
        self.seen.insert(part.to_owned(), version);
        self.changed = true;
        let before = visits.len();
        if theirs.cleared > self.cleared {
            self.cleared = theirs.cleared;
            let cleared = self.cleared;
            self.gone.retain(|_, (until, _)| *until > cleared);
            visits.retain(|v| v.last > cleared || !worth(&v.url));
        }
        // In a month's part, or on the way there: the computer that wrote it sees to that.
        let news: HashMap<&String, u64> = theirs.gone.iter().filter(|(page, until)| **until > self.cleared && self.gone.get(*page).is_none_or(|(ours, _)| ours < until)).map(|(page, until)| (page, *until)).collect();
        if !news.is_empty() {
            visits.retain(|v| news.get(&mark(&v.url)).is_none_or(|until| v.last > *until));
            self.gone.extend(news.into_iter().map(|(page, until)| (page.clone(), (until, true))));
        }
        let mut changed = visits.len() != before;
        self.dropped |= changed;
        // (Mostly theirs are few, and ours are many.)
        let known: HashMap<String, usize> = visits.iter().enumerate().filter(|(_, v)| theirs.pages.contains_key(&v.url)).map(|(i, v)| (v.url.clone(), i)).collect();
        for (url, (title, count, last)) in &theirs.pages {
            if *last <= self.cleared || !worth(url) || !self.gone.is_empty() && self.gone.get(&mark(url)).is_some_and(|(until, _)| last <= until) {
                continue;
            }
            match known.get(url) {
                Some(i) => {
                    let v = &mut visits[*i];
                    let title = if !title.is_empty() && (v.title.is_empty() || *last > v.last) { title } else { &v.title };
                    if (title, *count.max(&v.visits), *last.max(&v.last)) != (&v.title, v.visits, v.last) {
                        *v = Visit { title: title.clone(), visits: v.visits.max(*count), last: v.last.max(*last), url: v.url.clone(), new: v.new };
                        changed = true;
                    }
                }
                None => {
                    visits.push(Visit { url: url.clone(), title: title.clone(), visits: *count, last: *last, new: false });
                    changed = true;
                }
            }
        }
        changed
    }

    /// The months have this now. What was seen again meanwhile is still new.
    pub fn told(&mut self, visits: &mut [Visit], what: &Shared) {
        self.changed = true;
        for v in visits.iter_mut().filter(|v| v.new) {
            if what.pages.get(&v.url).is_some_and(|(title, count, last)| (*count, *last) == (v.visits, v.last) && *title == short(&v.title)) {
                v.new = false;
            }
        }
        for (page, until) in &what.gone {
            if let Some((_, there)) = self.gone.get_mut(page).filter(|(ours, _)| ours == until) {
                *there = true;
            }
        }
    }

    /// The server has lost this month, or gone back to an old copy of it.
    pub fn again(&mut self, visits: &mut [Visit], lost: u32) {
        self.changed = true;
        visits.iter_mut().filter(|v| worth(&v.url) && month(v.last) == lost).for_each(|v| v.new = true);
        self.gone.values_mut().filter(|(until, _)| month(*until) == lost).for_each(|(_, there)| *there = false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visit(url: &str, visits: u32, last: u64) -> Visit {
        Visit { url: url.into(), title: format!("{url} at {last}"), visits, last, new: false }
    }

    fn v(n: u64) -> (u64, String) {
        (n, String::new())
    }

    const A: &str = "https://a.example/";
    const B: &str = "https://b.example/";

    #[test]
    fn months() {
        assert_eq!([0, 951_782_400, 951_868_800, 1_798_761_599, 1_798_761_600].map(month), [197_001, 200_002, 200_003, 202_612, 202_701]);
        // From a December, and from another month.
        assert_eq!([1_798_761_599, 1_798_761_600].map(oldest), [202_501, 202_502]);
    }

    #[test]
    fn takes_in_what_others_saw() {
        let mut ours = vec![visit(A, 3, 100), visit("file:///home/me", 1, 90)];
        let mut kept = Kept::begin(&mut ours);
        // Files of this computer are for nobody else.
        assert_eq!(kept.recent(&ours, 500).pages.keys().collect::<Vec<_>>(), [A]);
        let theirs = Shared { pages: [(A.to_owned(), ("New".to_owned(), 2, 200)), (B.to_owned(), (String::new(), 7, 50))].into(), ..Default::default() };
        assert!(kept.take(&mut ours, "recent.x", v(5), &theirs));
        assert_eq!((ours.len(), ours[0].visits, ours[0].last, &*ours[0].title), (3, 3, 200, "New"));
        assert_eq!((ours[2].visits, ours[2].new, kept.seen["recent.x"].0), (7, false, 5));
        // Twice is once.
        assert!(!kept.take(&mut ours, "recent.x", v(6), &theirs));
        // Told; seen again before that arrived.
        let told = kept.recent(&ours, 500);
        ours[0].last = 300;
        kept.told(&mut ours, &told);
        assert!(ours[0].new);
        let told = kept.recent(&ours, 500);
        kept.told(&mut ours, &told);
        assert!(kept.recent(&ours, 500).is_empty());
        kept.again(&mut ours, 197_001);
        assert_eq!(kept.recent(&ours, 500).len(), 2);
    }

    #[test]
    fn forgotten_stays_forgotten() {
        let (mut one, mut other) = (vec![visit(A, 1, 100), visit(B, 1, 100)], vec![visit(A, 1, 100), visit(B, 1, 100)]);
        let (mut kept, mut others) = (Kept::begin(&mut one), Kept::begin(&mut other));
        let old = others.recent(&other, 500);
        one.remove(0);
        kept.forget(Some(A), 150);
        // Nobody can read what it was.
        assert!(!serde_json::to_string(&kept).unwrap().contains("a.example"));
        assert!(others.take(&mut other, "recent.one", v(1), &kept.recent(&one, 500)));
        assert_eq!(other, one);
        // An old copy does not bring it back; a new visit does.
        assert!(!kept.take(&mut one, "recent.other", v(1), &old));
        other.push(Visit { new: true, ..visit(A, 1, 200) });
        assert!(kept.take(&mut one, "recent.other", v(2), &others.recent(&other, 500)));
        assert_eq!(one.len(), 2);
        // All of it, but not what is only here.
        other.push(visit("file:///x", 1, 1));
        one.clear();
        kept.forget(None, 400);
        assert!(others.take(&mut other, "recent.one", v(2), &kept.recent(&one, 500)));
        assert_eq!(other.iter().map(|v| &*v.url).collect::<Vec<_>>(), ["file:///x"]);
        let mut month = old.clone();
        month.join(&others.recent(&other, 500));
        assert!(month.is_empty() && month.cleared == 400);
    }

    #[test]
    fn in_any_order_the_same() {
        let pages = |list: &[(&str, &str, u32, u64)]| list.iter().map(|(u, t, n, l)| ((*u).to_owned(), ((*t).to_owned(), *n, *l))).collect();
        let parts = [
            Shared { pages: pages(&[(A, "one", 1, 100), (B, "", 4, 80)]), ..Default::default() },
            Shared { pages: pages(&[(A, "two", 1, 100), (B, "b", 1, 90)]), gone: [(mark(B), 85)].into(), ..Default::default() },
            Shared { pages: pages(&[(A, "", 9, 120)]), cleared: 70, ..Default::default() },
        ];
        let all = |order: [usize; 3]| order.iter().fold(Shared::default(), |mut all, i| { all.join(&parts[*i]); all });
        let first = all([0, 1, 2]);
        assert_eq!((&first.pages[A], &first.pages[B].0), (&("two".to_owned(), 9, 120), &"b".to_owned()));
        let mut twice = first.clone();
        twice.join(&first);
        assert_eq!(twice, first);
    }

    #[test]
    fn what_the_server_takes() {
        let title = "t".repeat(2000);
        let mut visits: Vec<Visit> = (0..30_000).map(|i| Visit { title: title.clone(), ..visit(&format!("https://x.example/{i}"), 1, 1000 + i) }).collect();
        let kept = Kept::begin(&mut visits);
        let mut all = kept.recent(&visits, 40_000);
        assert_eq!(all.pages.len(), 30_000);
        all.fit();
        assert!(serde_json::to_vec(&all).unwrap().len() < 8 << 20 && all.pages.len() > 15_000);
        // The latest are there.
        assert!(all.pages.contains_key("https://x.example/29999") && !all.pages.contains_key("https://x.example/0"));
        // Two years.
        let now = 1_798_761_599;
        let mut visits = vec![visit(A, 1, now), visit(B, 1, now - 40 * 86_400), visit("https://old.example/", 1, now - 3 * 366 * 86_400)];
        let mut kept = Kept::begin(&mut visits);
        kept.forget(Some("https://gone.example/"), now - 40 * 86_400);
        let months = kept.recent(&visits, now).by_month();
        assert_eq!(months.keys().collect::<Vec<_>>(), [&202_611, &202_612]);
        assert_eq!((months[&202_611].len(), months[&202_612].len()), (2, 1));
    }
}
