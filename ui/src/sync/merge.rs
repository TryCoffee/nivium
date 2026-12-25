//! Bringing together what two computers changed since they last had the same. For everything there are three
//! versions: that last common one ("base"), ours and theirs. What only one side changed is taken from there; so a
//! bookmark missing on one side was deleted if the base has it, and is new on the other side if not. Without a base
//! nothing counts as deleted.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The bookmarks as they are shared. A folder's name for all computers is its `uid`; the bar's is "".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Marks {
    pub folders: BTreeMap<String, Folder>,
    /// By address.
    pub pages: BTreeMap<String, Page>,
    /// What each folder holds, in order.
    pub order: BTreeMap<String, Vec<Item>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub name: String,
    pub parent: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub title: String,
    pub added: u64,
    pub folder: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Item {
    #[serde(rename = "f")]
    Folder(String),
    #[serde(rename = "p")]
    Page(String),
}

pub const BAR: &str = "";

/// One thing of three versions. `both` makes one of two that were both changed.
fn three<T: PartialEq + Clone>(base: Option<&T>, ours: Option<&T>, theirs: Option<&T>, both: impl Fn(&T, &T) -> T) -> Option<T> {
    match (ours, theirs) {
        (o, t) if o == t || o == base => t.cloned(),
        (o, t) if t == base => o.cloned(),
        (Some(o), Some(t)) => Some(both(o, t)),
        // Changed here, deleted there: better kept than lost.
        (Some(kept), None) | (None, Some(kept)) => Some(kept.clone()),
        (None, None) => None,
    }
}

/// One of its fields: ours, unless only they changed it.
fn field<T: PartialEq + Clone>(base: Option<&T>, ours: &T, theirs: &T) -> T {
    if Some(ours) == base { theirs } else { ours }.clone()
}

impl Marks {
    fn parent(&self, item: &Item) -> Option<&String> {
        match item {
            Item::Folder(uid) => self.folders.get(uid).map(|f| &f.parent),
            Item::Page(url) => self.pages.get(url).map(|p| &p.folder),
        }
    }

    fn items(&self) -> impl Iterator<Item = (Item, &String)> {
        let folders = self.folders.iter().map(|(uid, f)| (Item::Folder(uid.clone()), &f.parent));
        folders.chain(self.pages.iter().map(|(url, p)| (Item::Page(url.clone()), &p.folder)))
    }

    /// How many folders a folder is in.
    fn depth(&self, uid: &str) -> usize {
        let mut depth = 0;
        let mut at = uid;
        while let Some(f) = self.folders.get(at).filter(|_| depth <= self.folders.len()) {
            (at, depth) = (&f.parent, depth + 1);
        }
        depth
    }

    /// Ours that mean the same as one of theirs, by the other's `uid`: two computers may each have made (or imported)
    /// a folder of the same name in the same place.
    pub fn same_folders(base: &Marks, ours: &Marks, theirs: &Marks) -> BTreeMap<String, String> {
        let mut renamed: BTreeMap<String, String> = BTreeMap::new();
        let mut mine: Vec<&String> = ours.folders.keys().filter(|uid| !base.folders.contains_key(*uid) && !theirs.folders.contains_key(*uid)).collect();
        // Those around the others first.
        mine.sort_by_key(|uid| ours.depth(uid));
        let mut free: BTreeSet<&String> = theirs.folders.keys().filter(|uid| !ours.folders.contains_key(*uid) && !base.folders.contains_key(*uid)).collect();
        for uid in mine {
            let f = &ours.folders[uid];
            let parent = renamed.get(&f.parent).unwrap_or(&f.parent);
            if let Some(twin) = free.iter().copied().find(|t| theirs.folders[*t].name == f.name && theirs.folders[*t].parent == *parent) {
                free.remove(twin);
                renamed.insert(uid.clone(), twin.clone());
            }
        }
        renamed
    }

    fn rename(&self, renamed: &BTreeMap<String, String>) -> Marks {
        let new = |uid: &String| renamed.get(uid).unwrap_or(uid).clone();
        Marks {
            folders: self.folders.iter().map(|(uid, f)| (new(uid), Folder { parent: new(&f.parent), name: f.name.clone() })).collect(),
            pages: self.pages.iter().map(|(url, p)| (url.clone(), Page { folder: new(&p.folder), ..p.clone() })).collect(),
            order: self.order.iter().map(|(uid, items)| (new(uid), items.iter().map(|i| if let Item::Folder(f) = i { Item::Folder(new(f)) } else { i.clone() }).collect())).collect(),
        }
    }

    /// The order in one folder, of what is in it now.
    fn sort(folder: &str, members: &BTreeSet<Item>, base: &Marks, ours: &Marks, theirs: &Marks) -> Vec<Item> {
        const NONE: &Vec<Item> = &vec![];
        let [base, ours, theirs] = [base, ours, theirs].map(|m| m.order.get(folder).unwrap_or(NONE));
        // Whether a side moved something, not only added or took away.
        let moved = |side: &Vec<Item>| {
            let common = |of: &Vec<Item>, with: &Vec<Item>| -> Vec<Item> { of.iter().filter(|i| with.contains(i)).cloned().collect() };
            common(side, base) != common(base, side)
        };
        let (first, second) = if moved(ours) { (ours, theirs) } else { (theirs, ours) };
        let mut left = members.clone();
        let mut order: Vec<Item> = first.iter().filter(|i| left.remove(*i)).cloned().collect();
        // The other side's: each behind what it stands behind there.
        for (at, item) in second.iter().enumerate() {
            if left.remove(item) {
                let before = second[..at].iter().rev().find_map(|b| order.iter().position(|o| o == b));
                order.insert(before.map_or(0, |b| b + 1), item.clone());
            }
        }
        // What came from another folder on one side, and has no place here on either.
        order.extend(left);
        order
    }

    /// All three brought together.
    pub fn merge(base: &Marks, ours: &Marks, theirs: &Marks) -> Marks {
        let ours = &ours.rename(&Self::same_folders(base, ours, theirs));
        let mut all = Marks::default();
        for uid in base.folders.keys().chain(ours.folders.keys()).chain(theirs.folders.keys()) {
            let [b, o, t] = [base, ours, theirs].map(|m| m.folders.get(uid));
            let both = |o: &Folder, t: &Folder| Folder { name: field(b.map(|b| &b.name), &o.name, &t.name), parent: field(b.map(|b| &b.parent), &o.parent, &t.parent) };
            all.folders.extend(three(b, o, t, both).map(|f| (uid.clone(), f)));
        }
        for url in base.pages.keys().chain(ours.pages.keys()).chain(theirs.pages.keys()) {
            let [b, o, t] = [base, ours, theirs].map(|m| m.pages.get(url));
            let both = |o: &Page, t: &Page| Page { title: field(b.map(|b| &b.title), &o.title, &t.title), folder: field(b.map(|b| &b.folder), &o.folder, &t.folder), added: o.added.min(t.added) };
            all.pages.extend(three(b, o, t, both).map(|p| (url.clone(), p)));
        }
        // One side deleted a folder, the other put something into it: the folder comes back for that.
        loop {
            let missing: BTreeSet<String> = all.items().map(|(_, parent)| parent).filter(|p| *p != BAR && !all.folders.contains_key(*p)).cloned().collect();
            if missing.is_empty() {
                break;
            }
            for uid in missing {
                let known = [ours, theirs, base].iter().find_map(|m| m.folders.get(&uid));
                all.folders.insert(uid, known.cloned().unwrap_or(Folder { name: "Folder".into(), parent: BAR.into() }));
            }
        }
        // Each side put one of two folders into the other: one of them goes to the bar.
        for uid in all.folders.keys().cloned().collect::<Vec<_>>() {
            if all.depth(&uid) > all.folders.len() && let Some(f) = all.folders.get_mut(&uid) {
                f.parent = BAR.into();
            }
        }
        let mut members: BTreeMap<String, BTreeSet<Item>> = BTreeMap::new();
        for (item, parent) in all.items() {
            members.entry(parent.clone()).or_default().insert(item);
        }
        all.order = members.into_iter().map(|(folder, items)| { let order = Self::sort(&folder, &items, base, ours, theirs); (folder, order) }).collect();
        all
    }

    /// `all` came of what we had (`was`). Since then we may have changed something: that stays.
    pub fn catch_up(was: &Marks, now: &Marks, all: &Marks) -> Marks {
        if was == now {
            return all.clone();
        }
        let renamed = Self::same_folders(&Marks::default(), was, all);
        Self::merge(&was.rename(&renamed), &now.rename(&renamed), all)
    }

    /// Whether everything in it fits together: what comes from outside is not used otherwise.
    pub fn is_sound(&self) -> bool {
        let listed: Vec<(&String, &Item)> = self.order.iter().flat_map(|(folder, items)| items.iter().map(move |i| (folder, i))).collect();
        listed.len() == self.folders.len() + self.pages.len()
            && listed.iter().all(|(folder, item)| self.parent(item) == Some(folder))
            && listed.iter().map(|(_, i)| i).collect::<BTreeSet<_>>().len() == listed.len()
            && self.folders.iter().all(|(uid, f)| uid != BAR && (f.parent == BAR || self.folders.contains_key(&f.parent)) && self.depth(uid) <= self.folders.len())
    }
}

/// Settings: tables entry by entry, lists as sets, all else as a whole. `ours_first`: whose value it is where both
/// changed one.
pub fn values(base: Option<&Value>, ours: Option<&Value>, theirs: Option<&Value>, ours_first: bool) -> Option<Value> {
    match (ours, theirs) {
        // Only one side changed it: as it is, with its order.
        _ if base.is_some() && ours == base => theirs.cloned(),
        _ if base.is_some() && theirs == base => ours.cloned(),
        (Some(Value::Object(o)), Some(Value::Object(t))) => {
            let b = base.and_then(Value::as_object);
            let keys: BTreeSet<&String> = o.keys().chain(t.keys()).collect();
            Some(Value::Object(keys.into_iter().filter_map(|k| Some((k.clone(), values(b.and_then(|b| b.get(k)), o.get(k), t.get(k), ours_first)?))).collect()))
        }
        (Some(Value::Array(o)), Some(Value::Array(t))) => {
            let none = vec![];
            let b = base.and_then(Value::as_array).unwrap_or(&none);
            // Theirs without what we took out, and what we put in.
            let kept = t.iter().filter(|v| o.contains(v) || !b.contains(v));
            let new = o.iter().filter(|v| !t.contains(v) && !b.contains(v));
            Some(Value::Array(kept.chain(new).cloned().collect()))
        }
        _ => three(base, ours, theirs, |o, t| if ours_first { o } else { t }.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page(folder: &str) -> Page {
        Page { title: "t".into(), added: 1, folder: folder.into() }
    }

    /// "a b [f c d]" by hand: pages by a letter, folders by theirs.
    fn marks(bar: &[&str], folders: &[(&str, &str, &str, &[&str])]) -> Marks {
        let mut m = Marks::default();
        let mut fill = |folder: &str, items: &[&str]| {
            for i in items {
                let item = if let Some(uid) = i.strip_prefix('/') { Item::Folder(uid.into()) } else { m.pages.insert((*i).into(), page(folder)); Item::Page((*i).into()) };
                m.order.entry(folder.into()).or_default().push(item);
            }
        };
        fill(BAR, bar);
        for (uid, _, _, items) in folders {
            fill(uid, items);
        }
        m.folders = folders.iter().map(|(uid, name, parent, _)| ((*uid).into(), Folder { name: (*name).into(), parent: (*parent).into() })).collect();
        assert!(m.is_sound(), "{m:?}");
        m
    }

    fn merged(base: &Marks, ours: &Marks, theirs: &Marks) -> Marks {
        let all = Marks::merge(base, ours, theirs);
        assert!(all.is_sound(), "{all:?}");
        all
    }

    #[test]
    fn changes_of_both_sides() {
        let base = marks(&["a", "b", "/f", "c"], &[("f", "Work", "", &["x", "y"])]);
        assert_eq!(merged(&base, &base, &base), base);
        // Added on each, deleted on each.
        let ours = marks(&["a", "new", "b", "/f"], &[("f", "Work", "", &["x", "y"])]);
        let theirs = marks(&["a", "/f", "c", "end"], &[("f", "Work", "", &["y"])]);
        assert_eq!(merged(&base, &ours, &theirs), marks(&["a", "new", "/f", "end"], &[("f", "Work", "", &["y"])]));
        // Moved here, added there: both.
        let ours = marks(&["c", "a", "b", "/f"], &[("f", "Work", "", &["x", "y"])]);
        let theirs = marks(&["a", "b", "/f", "c", "end"], &[("f", "Work", "", &["x", "y"])]);
        for (one, other) in [(&ours, &theirs), (&theirs, &ours)] {
            assert_eq!(merged(&base, one, other), marks(&["c", "end", "a", "b", "/f"], &[("f", "Work", "", &["x", "y"])]));
        }
        // A folder deleted there, a page put into it here: it comes back with that alone.
        let ours = marks(&["a", "b", "/f", "c"], &[("f", "Work", "", &["x", "y", "z"])]);
        let theirs = marks(&["a", "b", "c"], &[]);
        for (one, other) in [(&ours, &theirs), (&theirs, &ours)] {
            assert_eq!(merged(&base, one, other), marks(&["a", "b", "/f", "c"], &[("f", "Work", "", &["z"])]));
        }
        // Given another title here, deleted there: it stays.
        let mut ours = base.clone();
        ours.pages.get_mut("a").unwrap().title = "Mine".into();
        let theirs = marks(&["b", "/f", "c"], &[("f", "Work", "", &["x", "y"])]);
        for (one, other) in [(&ours, &theirs), (&theirs, &ours)] {
            assert_eq!(merged(&base, one, other).pages, ours.pages);
        }
        // Renamed here, moved there.
        let base = marks(&["/f", "/g"], &[("f", "F", "", &["x"]), ("g", "G", "", &["y"])]);
        let ours = marks(&["/f", "/g"], &[("f", "New", "", &["x"]), ("g", "G", "", &["y"])]);
        let theirs = marks(&["/g"], &[("f", "F", "g", &["x"]), ("g", "G", "", &["y", "/f"])]);
        assert_eq!(merged(&base, &ours, &theirs), marks(&["/g"], &[("f", "New", "g", &["x"]), ("g", "G", "", &["y", "/f"])]));
        // Each into the other.
        let ours = marks(&["/f"], &[("f", "F", "", &["x", "/g"]), ("g", "G", "f", &["y"])]);
        let all = merged(&base, &ours, &theirs);
        assert_eq!((all.folders.len(), all.pages.len()), (2, 2));
    }

    #[test]
    fn the_first_time() {
        // Both came from the same browser before: the folders are the same, whatever their names for us.
        let none = Marks::default();
        let ours = marks(&["a", "/1", "c"], &[("1", "Work", "", &["x", "/2"]), ("2", "Deep", "1", &["q"])]);
        let theirs = marks(&["a", "/7", "d"], &[("7", "Work", "", &["y", "/8"]), ("8", "Deep", "7", &["q", "r", "/9"]), ("9", "Work", "8", &[])]);
        let (all, renamed) = (merged(&none, &ours, &theirs), Marks::same_folders(&none, &ours, &theirs));
        assert_eq!(renamed, BTreeMap::from([("1".into(), "7".into()), ("2".into(), "8".into())]));
        assert_eq!(all.folders.len(), 3);
        assert_eq!(all.pages.keys().collect::<Vec<_>>(), ["a", "c", "d", "q", "r", "x", "y"]);
        assert_eq!(all.pages["x"].folder, "7");
        // A page added here while the server was asked: into the folder that has the other's name by now.
        let mut now = ours.clone();
        now.pages.insert("late".into(), page("1"));
        now.order.get_mut("1").unwrap().insert(1, Item::Page("late".into()));
        let mut late = all.clone();
        late.pages.insert("late".into(), page("7"));
        let caught_up = Marks::catch_up(&ours, &now, &all);
        assert!(caught_up.is_sound());
        assert_eq!((&caught_up.pages, &caught_up.folders), (&late.pages, &late.folders));
        // Nothing here, all there; and the other way round.
        assert_eq!(merged(&none, &none, &theirs), theirs);
        assert_eq!(merged(&none, &ours, &none), ours);
    }

    #[test]
    fn unsound() {
        let good = marks(&["a", "/f"], &[("f", "F", "", &["b"])]);
        let bad = |change: &dyn Fn(&mut Marks)| { let mut m = good.clone(); change(&mut m); !m.is_sound() };
        assert!(bad(&|m| drop(m.order.remove("f"))));
        assert!(bad(&|m| m.order.get_mut("f").unwrap().push(Item::Page("b".into()))));
        assert!(bad(&|m| m.pages.get_mut("b").unwrap().folder = "gone".into()));
        assert!(bad(&|m| m.folders.get_mut("f").unwrap().parent = "f".into()));
        assert!(bad(&|m| m.order.get_mut("").unwrap().push(Item::Page("nowhere".into()))));
    }

    /// Numbers that look random and are the same every time.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize % sides
        }
    }

    fn sort_out(m: &mut Marks) {
        let mut order: BTreeMap<String, Vec<Item>> = BTreeMap::new();
        for (folder, items) in &m.order {
            order.entry(folder.clone()).or_default().extend(items.iter().filter(|i| m.parent(i) == Some(folder)).cloned());
        }
        for (item, parent) in m.items() {
            let there = order.entry(parent.clone()).or_default();
            if !there.contains(&item) {
                there.push(item);
            }
        }
        order.retain(|_, items| !items.is_empty());
        m.order = order;
    }

    /// Something a user does.
    fn edit(m: &mut Marks, dice: &mut Dice, new: &mut usize) {
        *new += 1;
        let folders: Vec<String> = m.folders.keys().cloned().chain([BAR.to_owned()]).collect();
        let some = folders[dice.roll(folders.len())].clone();
        let pages: Vec<String> = m.pages.keys().cloned().collect();
        match dice.roll(9) {
            0..=2 => drop(m.pages.insert(format!("p{new}"), page(&some))),
            3 => drop(m.folders.insert(format!("f{new}"), Folder { name: format!("F{}", dice.roll(4)), parent: some })),
            4 if !pages.is_empty() => drop(m.pages.remove(&pages[dice.roll(pages.len())])),
            5 if !pages.is_empty() => m.pages.get_mut(&pages[dice.roll(pages.len())]).unwrap().folder = some,
            6 if !pages.is_empty() => m.pages.get_mut(&pages[dice.roll(pages.len())]).unwrap().title = format!("t{new}"),
            7 if some != BAR && dice.roll(3) == 0 => {
                let mut gone = vec![some];
                while let Some(uid) = gone.pop() {
                    m.folders.remove(&uid);
                    m.pages.retain(|_, p| p.folder != uid);
                    gone.extend(m.folders.iter().filter(|(_, f)| f.parent == uid).map(|(u, _)| u.clone()));
                }
            }
            7 if some != BAR => {
                let to = folders[dice.roll(folders.len())].clone();
                let before = m.folders[&some].parent.clone();
                m.folders.get_mut(&some).unwrap().parent = to;
                if m.depth(&some) > m.folders.len() {
                    m.folders.get_mut(&some).unwrap().parent = before;
                }
            }
            _ => {
                if let Some(items) = m.order.get_mut(&some) {
                    let n = items.len();
                    items.swap(dice.roll(n), 0);
                }
            }
        }
        sort_out(m);
        assert!(m.is_sound(), "{m:?}");
    }

    /// Three computers, at random online and off, each with a base of its own: in the end all have the same, what
    /// nobody deleted is there, and what was deleted (and not touched elsewhere) is not.
    #[test]
    fn many_computers() {
        for seed in 0..1500 {
            let (mut dice, mut new) = (Dice(seed), 0);
            let mut server = Marks::default();
            let mut computers = vec![(Marks::default(), Marks::default()); 3];
            let sync = |(ours, base): &mut (Marks, Marks), server: &mut Marks| {
                let all = merged(base, ours, server);
                (*ours, *base, *server) = (all.clone(), all.clone(), all);
            };
            let mut everything = BTreeSet::new();
            let mut deleted = BTreeSet::new();
            for _ in 0..40 {
                let c = dice.roll(3);
                if dice.roll(3) == 0 {
                    sync(&mut computers[c], &mut server);
                } else {
                    let before: BTreeSet<String> = computers[c].0.pages.keys().cloned().collect();
                    edit(&mut computers[c].0, &mut dice, &mut new);
                    let after: BTreeSet<String> = computers[c].0.pages.keys().cloned().collect();
                    everything.extend(after.difference(&before).cloned());
                    deleted.extend(before.difference(&after).cloned());
                }
            }
            for _ in 0..2 {
                computers.iter_mut().for_each(|c| sync(c, &mut server));
            }
            assert!(computers.iter().all(|c| c.0 == server), "seed {seed}: not the same everywhere");
            for url in everything.difference(&deleted) {
                assert!(server.pages.contains_key(url), "seed {seed}: {url} was lost");
            }
            // Once more changes nothing.
            let last = server.clone();
            computers.iter_mut().for_each(|c| sync(c, &mut server));
            assert_eq!(server, last);
        }
    }

    #[test]
    fn settings() {
        let base = json!({ "theme": "System", "sites": { "a": 1, "b": 2 }, "rules": ["x", "y"], "tabs": false });
        let ours = json!({ "theme": "Dark", "sites": { "a": 1, "c": 3 }, "rules": ["y", "ours"], "tabs": false });
        let theirs = json!({ "theme": "Light", "sites": { "a": 5, "b": 2 }, "rules": ["x", "y", "theirs"], "tabs": true, "newer": 7 });
        let all = json!({ "theme": "Dark", "sites": { "a": 5, "c": 3 }, "rules": ["y", "theirs", "ours"], "tabs": true, "newer": 7 });
        assert_eq!(values(Some(&base), Some(&ours), Some(&theirs), true), Some(all.clone()));
        assert_eq!(values(Some(&base), Some(&ours), Some(&theirs), false).unwrap()["theme"], "Light");
        assert_eq!(values(Some(&all), Some(&all), Some(&all), true), Some(all.clone()));
        assert_eq!(values(Some(&base), Some(&base), Some(&theirs), true), Some(theirs));
        assert_eq!(values(None, Some(&all), None, true), Some(all));
        let sorted = json!({ "rules": ["y", "x"] });
        assert_eq!(values(Some(&base), Some(&sorted), Some(&base), true), Some(sorted));
    }
}
