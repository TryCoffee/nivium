//! History and bookmarks: where the user has been, and what they keep. Files of our own, in the
//! browser's data folder, for every engine alike. Private tabs leave nothing here.

use crate::sync::history::Kept;
use crate::sync::merge::{self, Marks};
use crate::sync::{self, code};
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
    /// Not in the months on the sync server yet (`sync/history.rs`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub new: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    pub added: u64,
    #[serde(default)]
    pub folder: u64,
    /// Where it stands in its folder: the order of these numbers, else that of the list.
    #[serde(default)]
    place: usize,
}

impl Bookmark {
    pub fn new(url: String, title: String, added: u64) -> Self {
        Self { url, title, added, folder: BAR, place: 0 }
    }
}

/// A bookmark from another browser, with the names of the folders it is in there.
pub type Foreign = (Vec<String>, Bookmark);

/// The folder all others are in: what the bookmarks bar shows.
pub const BAR: u64 = 0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub id: u64,
    pub name: String,
    pub parent: u64,
    #[serde(default)]
    place: usize,
    /// Its name for all the user's computers; `id` is only ours.
    #[serde(default)]
    uid: String,
}

/// What a folder holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Page(Bookmark),
    Folder(Folder),
}

/// A bookmark (each address is kept once), or a folder by its id.
#[derive(Debug, Clone, PartialEq)]
pub enum Which {
    Page(String),
    Folder(u64),
}

impl Item {
    pub fn which(&self) -> Which {
        match self {
            Item::Page(b) => Which::Page(b.url.clone()),
            Item::Folder(f) => Which::Folder(f.id),
        }
    }

    fn place(&self) -> usize {
        match self {
            Item::Page(b) => b.place,
            Item::Folder(f) => f.place,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Places {
    history: Vec<Visit>,
    bookmarks: Vec<Bookmark>,
    #[serde(default)]
    folders: Vec<Folder>,
    /// The folder a bookmark was last put in by hand: new ones go there.
    #[serde(default)]
    last_folder: u64,
    /// Trackers and ads blocked so far.
    #[serde(default)]
    blocked: u64,
    /// Sites the user took off the start page.
    #[serde(default)]
    hidden: Vec<String>,
    /// Profiles of other browsers whose history is here, and up to when (in their time).
    #[serde(default)]
    imported: BTreeMap<String, i64>,
    /// The version on the sync server that the bookmarks were last the same as.
    #[serde(default)]
    synced: String,
    /// While the history is synced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shared: Option<Kept>,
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
        let shared = self.shared.is_some();
        let mut known: HashMap<String, usize> = self.history.iter().enumerate().map(|(i, v)| (v.url.clone(), i)).collect();
        for new in visits {
            if let Some(i) = known.get(&new.url) {
                let v = &mut self.history[*i];
                (v.visits, v.last, v.new) = (v.visits.saturating_add(new.visits), v.last.max(new.last), shared);
                if v.title.is_empty() {
                    v.title = new.title;
                }
            } else {
                known.insert(new.url.clone(), self.history.len());
                self.history.push(Visit { new: shared, ..new });
            }
        }
        self.imported.insert(profile.to_owned(), until);
        self.trim();
    }

    /// Adds another browser's bookmarks, each with the names of the folders it is in. Ours stay where they
    /// are, except those on the bar that are in a folder there: they move into it. How many are new, and
    /// how many moved.
    pub fn add_bookmarks(&mut self, bookmarks: Vec<Foreign>) -> (usize, usize) {
        let mut known: HashMap<String, usize> = self.bookmarks.iter().enumerate().map(|(i, b)| (b.url.clone(), i)).collect();
        let (mut added, mut moved) = (0, 0);
        for (path, b) in bookmarks {
            match known.get(&b.url).copied() {
                None => {
                    let folder = self.folder_at(&path, None);
                    known.insert(b.url.clone(), self.bookmarks.len());
                    let place = self.end(folder);
                    self.bookmarks.push(Bookmark { folder, place, ..b });
                    added += 1;
                }
                Some(i) if self.bookmarks[i].folder == BAR && !path.is_empty() => {
                    let folder = self.folder_at(&path, Some(&b.url));
                    (self.bookmarks[i].folder, self.bookmarks[i].place) = (folder, self.end(folder));
                    moved += 1;
                }
                Some(_) => {}
            }
        }
        (added, moved)
    }

    /// The folder with this path from the bar, made where it is missing. One on the bar takes the place of
    /// the bookmark that is about to move into it: so folders come to stand where the other browser has them.
    fn folder_at(&mut self, path: &[String], instead_of: Option<&str>) -> u64 {
        path.iter().fold(BAR, |parent, name| {
            if let Some(f) = self.folders.iter().find(|f| f.parent == parent && f.name == *name) {
                return f.id;
            }
            let id = self.add_folder(name, parent);
            if parent == BAR && let Some(at) = instead_of.and_then(|url| self.items(BAR).iter().position(|i| matches!(i, Item::Page(b) if b.url == url))) {
                self.put(&Which::Folder(id), BAR, at);
            }
            id
        })
    }

    /// The place after the last one in a folder.
    fn end(&self, folder: u64) -> usize {
        let pages = self.bookmarks.iter().filter(|b| b.folder == folder).map(|b| b.place);
        self.folders.iter().filter(|f| f.parent == folder).map(|f| f.place).chain(pages).max().map_or(0, |p| p + 1)
    }

    /// What is in a folder, in order.
    pub fn items(&self, folder: u64) -> Vec<Item> {
        let folders = self.folders.iter().filter(|f| f.parent == folder).cloned().map(Item::Folder);
        let mut found: Vec<Item> = folders.chain(self.bookmarks.iter().filter(|b| b.folder == folder).cloned().map(Item::Page)).collect();
        found.sort_by_key(Item::place);
        found
    }

    pub fn folder(&self, id: u64) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn bookmark(&self, url: &str) -> Option<&Bookmark> {
        self.bookmarks.iter().find(|b| b.url == url)
    }

    /// All folders but `without` and those in it, each after the one it is in, with how deep it is.
    pub fn folder_tree(&self, without: Option<u64>) -> Vec<(usize, Folder)> {
        fn add(places: &Places, parent: u64, depth: usize, without: Option<u64>, found: &mut Vec<(usize, Folder)>) {
            for item in places.items(parent) {
                if let Item::Folder(f) = item && Some(f.id) != without {
                    let id = f.id;
                    found.push((depth, f));
                    add(places, id, depth + 1, without, found);
                }
            }
        }
        let mut found = vec![];
        add(self, BAR, 0, without, &mut found);
        found
    }

    /// A folder and all folders in it.
    fn below(&self, id: u64) -> Vec<u64> {
        let mut ids = vec![id];
        let mut i = 0;
        while i < ids.len() {
            let parent = ids[i];
            ids.extend(self.folders.iter().filter(|f| f.parent == parent).map(|f| f.id));
            i += 1;
        }
        ids
    }

    /// How many bookmarks and folders are in a folder, also in those in it.
    pub fn count(&self, folder: u64) -> (usize, usize) {
        let all = self.below(folder);
        (self.bookmarks.iter().filter(|b| all.contains(&b.folder)).count(), all.len() - 1)
    }

    /// Makes a folder, the last one in its parent.
    pub fn add_folder(&mut self, name: &str, parent: u64) -> u64 {
        let id = self.folders.iter().map(|f| f.id).max().unwrap_or(BAR) + 1;
        let place = self.end(parent);
        self.folders.push(Folder { id, name: name.to_owned(), parent, place, uid: code::random_name(8) });
        id
    }

    /// Keeps a page, in the folder last chosen.
    pub fn add_bookmark(&mut self, url: &str, title: &str) {
        let folder = self.folder(self.last_folder).map_or(BAR, |f| f.id);
        let place = self.end(folder);
        self.bookmarks.push(Bookmark { folder, place, ..Bookmark::new(url.to_owned(), title.to_owned(), now()) });
    }

    /// Where new bookmarks go from now on.
    pub fn choose_folder(&mut self, folder: u64) {
        self.last_folder = folder;
    }

    /// Puts something into a folder, before what is the `at`-th there now. Not a folder into itself or one
    /// within it: then nothing happens.
    pub fn put(&mut self, which: &Which, folder: u64, at: usize) -> bool {
        let there = match which {
            Which::Page(url) => self.bookmark(url).is_some(),
            Which::Folder(id) => self.folder(*id).is_some() && !self.below(*id).contains(&folder),
        };
        if !there || folder != BAR && self.folder(folder).is_none() {
            return false;
        }
        let mut order: Vec<Which> = self.items(folder).iter().map(Item::which).collect();
        let mut at = at.min(order.len());
        if let Some(was) = order.iter().position(|w| w == which) {
            order.remove(was);
            at -= usize::from(was < at);
        }
        order.insert(at, which.clone());
        for (place, w) in order.iter().enumerate() {
            match w {
                Which::Page(url) => self.bookmarks.iter_mut().filter(|b| b.url == *url).for_each(|b| (b.folder, b.place) = (folder, place)),
                Which::Folder(id) => self.folders.iter_mut().filter(|f| f.id == *id).for_each(|f| (f.parent, f.place) = (folder, place)),
            }
        }
        true
    }

    pub fn rename(&mut self, which: &Which, name: &str) {
        match which {
            Which::Page(url) => self.bookmarks.iter_mut().filter(|b| b.url == *url).for_each(|b| b.title = name.to_owned()),
            Which::Folder(id) => self.folders.iter_mut().filter(|f| f.id == *id).for_each(|f| f.name = name.to_owned()),
        }
    }

    /// Takes out a bookmark, or a folder with all that is in it.
    pub fn remove(&mut self, which: &Which) {
        match which {
            Which::Page(url) => self.bookmarks.retain(|b| b.url != *url),
            Which::Folder(id) => {
                let gone = self.below(*id);
                self.bookmarks.retain(|b| !gone.contains(&b.folder));
                self.folders.retain(|f| !gone.contains(&f.id));
            }
        }
    }

    /// Brings to the bar what a damaged file has in no folder, or in folders that are in each other: it
    /// could not be reached.
    fn mend(&mut self) {
        let reached = self.below(BAR);
        self.folders.iter_mut().filter(|f| !reached.contains(&f.id)).for_each(|f| f.parent = BAR);
        let folders: HashSet<u64> = self.folders.iter().map(|f| f.id).collect();
        self.bookmarks.iter_mut().filter(|b| !folders.contains(&b.folder)).for_each(|b| b.folder = BAR);
        // Until 0.1.3 they had none.
        self.folders.iter_mut().filter(|f| f.uid.is_empty()).for_each(|f| f.uid = code::random_name(8));
    }

    /// The bookmarks as all the user's computers know them.
    fn marks(&self) -> Marks {
        let uids: HashMap<u64, &str> = self.folders.iter().map(|f| (f.id, &*f.uid)).chain([(BAR, merge::BAR)]).collect();
        // Each address once, whatever a file has.
        let mut seen = HashSet::new();
        let pages: Vec<&Bookmark> = self.bookmarks.iter().filter(|b| seen.insert(&b.url)).collect();
        // As `items` has them, for all folders at once.
        let folders = self.folders.iter().map(|f| (f.parent, f.place, merge::Item::Folder(f.uid.clone())));
        let mut items: Vec<_> = folders.chain(pages.iter().map(|b| (b.folder, b.place, merge::Item::Page(b.url.clone())))).collect();
        items.sort_by_key(|(folder, place, _)| (*folder, *place));
        let mut marks = Marks::default();
        for f in &self.folders {
            marks.folders.insert(f.uid.clone(), merge::Folder { name: f.name.clone(), parent: uids[&f.parent].to_owned() });
        }
        for b in pages {
            marks.pages.insert(b.url.clone(), merge::Page { title: b.title.clone(), added: b.added, folder: uids[&b.folder].to_owned() });
        }
        let mut last = None;
        for (folder, _, item) in items {
            if last != Some(folder) {
                marks.order.insert(uids[&folder].to_owned(), vec![]);
                last = Some(folder);
            }
            marks.order.get_mut(uids[&folder]).expect("just made").push(item);
        }
        marks
    }

    /// Makes the bookmarks these. Folders that were here keep their `id`: the one on screen stays open.
    fn set_marks(&mut self, all: &Marks) {
        let twins = Marks::same_folders(&Marks::default(), &self.marks(), all);
        let mut ids: HashMap<&str, u64> = HashMap::from([(merge::BAR, BAR)]);
        for f in &self.folders {
            if let Some((uid, _)) = all.folders.get_key_value(twins.get(&f.uid).unwrap_or(&f.uid)) {
                ids.insert(uid, f.id);
            }
        }
        let mut next = self.folders.iter().map(|f| f.id).max().unwrap_or(BAR);
        for uid in all.folders.keys() {
            ids.entry(uid).or_insert_with(|| {
                next += 1;
                next
            });
        }
        (self.folders, self.bookmarks) = (vec![], vec![]);
        for (parent, items) in &all.order {
            let parent = ids[&**parent];
            for (place, item) in items.iter().enumerate() {
                match item {
                    merge::Item::Folder(uid) => self.folders.push(Folder { id: ids[&**uid], name: all.folders[uid].name.clone(), parent, place, uid: uid.clone() }),
                    merge::Item::Page(url) => {
                        let page = &all.pages[url];
                        self.bookmarks.push(Bookmark { url: url.clone(), title: page.title.clone(), added: page.added, folder: parent, place });
                    }
                }
            }
        }
    }

    fn trim(&mut self) {
        if self.history.len() > MOST {
            let t = now();
            self.history.sort_by_key(|v| std::cmp::Reverse(score(v, t)));
            self.history.truncate(MOST * 9 / 10);
        }
    }
}

/// A site's picture. Sites send large ones, and the renderer, which only looks at the four pixels
/// nearest to each it draws, would make them ragged: it gets one of exactly as many pixels as the
/// screen shows, made when first drawn and again when the screen's scaling changes.
#[derive(Debug, Clone)]
pub struct Picture {
    png: Vec<u8>,
    made: std::cell::RefCell<Vec<(u32, Handle)>>,
}

impl Picture {
    pub fn new(png: Vec<u8>) -> Self {
        Self { png, made: Default::default() }
    }

    pub fn at(&self, pixels: f32) -> Handle {
        let pixels = pixels.round().max(1.0) as u32;
        let mut made = self.made.borrow_mut();
        if let Some((_, handle)) = made.iter().find(|m| m.0 == pixels) {
            return handle.clone();
        }
        let handle = shrunk(&self.png, pixels)
            .map_or_else(|| Handle::from_bytes(self.png.clone()), |p| Handle::from_rgba(p.width(), p.height(), p.into_raw()));
        made.push((pixels, handle.clone()));
        handle
    }
}

/// The picture made small with all its pixels counted, or `None` if it is small enough.
fn shrunk(png: &[u8], pixels: u32) -> Option<::image::RgbaImage> {
    let mut picture = ::image::load_from_memory_with_format(png, ::image::ImageFormat::Png).ok()?.into_rgba8();
    let longest = picture.width().max(picture.height());
    if longest <= pixels {
        return None;
    }
    let [width, height] = [picture.width(), picture.height()].map(|v| (v * pixels / longest).max(1));
    // Weighted by how opaque they are, or the colour of clear pixels would rim the edges.
    for p in picture.pixels_mut() {
        let a = p.0[3] as u32;
        p.0[..3].iter_mut().for_each(|c| *c = ((*c as u32 * a + 127) / 255) as u8);
    }
    let mut small = ::image::imageops::resize(&picture, width, height, ::image::imageops::FilterType::CatmullRom);
    for p in small.pixels_mut() {
        let a = p.0[3] as u32;
        if a > 0 {
            p.0[..3].iter_mut().for_each(|c| *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8);
        }
    }
    Some(small)
}

/// A site's mark.
struct Mark {
    picture: Picture,
    /// 0 (black) to 1 (white), all in all: some need a background of the other kind to be seen.
    bright: f32,
    saved: bool,
}

impl Mark {
    fn new(png: Vec<u8>, saved: bool) -> Self {
        Self { bright: brightness(&png).unwrap_or(0.5), picture: Picture::new(png), saved }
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

static STATE: Mutex<State> = Mutex::new(State { places: Places { history: vec![], bookmarks: vec![], folders: vec![], last_folder: BAR, blocked: 0, hidden: vec![], imported: BTreeMap::new(), synced: String::new(), shared: None }, top: vec![], marks: None, loaded: false, dirty: false });

/// The most kept; the least visited, longest ago go first.
const MOST: usize = 50_000;

fn file() -> PathBuf {
    crate::chromium::data_dir().with_file_name("places.json")
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default()
}

/// Reads the file, and from then on writes changes every few seconds, off the UI thread; those of the open
/// tabs too.
pub fn load() {
    let mut places: Places = std::fs::read(file()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    places.mend();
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
            crate::session::flush();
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
                let written = std::fs::create_dir_all(path.parent().unwrap()).and_then(|_| std::fs::write(&path, &mark.picture.png));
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
    if !marks.get(host).is_some_and(|m| m.as_ref().is_some_and(|m| m.picture.png == png)) {
        marks.insert(host.to_owned(), Some(Mark::new(png.to_vec(), false)));
        s.dirty = true;
    }
}

/// A site's mark, if it is known, and how bright it is (0 to 1).
/// The mark drawn `pixels` of the screen wide, and how bright it is.
pub fn mark(url: &str, pixels: f32) -> Option<(Handle, f32)> {
    let host = host(url)?;
    let mut s = STATE.lock().unwrap();
    let read = || std::fs::read(mark_file(host)).ok().map(|png| Mark::new(png, true));
    s.marks.get_or_insert_default().entry(host.to_owned()).or_insert_with(read).as_ref().map(|m| (m.picture.at(pixels), m.bright))
}

/// The title of a page, and its site's picture, as last seen.
pub fn known(url: &str) -> (String, Option<Picture>) {
    let title = STATE.lock().unwrap().places.history.iter().find(|v| v.url == url).map(|v| v.title.clone()).unwrap_or_default();
    // Reads the mark if that has not been done yet.
    mark(url, 16.0);
    let s = STATE.lock().unwrap();
    let mark = host(url).and_then(|host| s.marks.as_ref()?.get(host)?.as_ref());
    (title, mark.map(|m| m.picture.clone()))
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
    let (t, new) = (now(), s.places.shared.is_some());
    match s.places.history.iter_mut().find(|v| v.url == url) {
        Some(v) => (v.visits, v.last, v.new) = (v.visits + 1, t, new),
        None => s.places.history.push(Visit { url: url.to_owned(), title: String::new(), visits: 1, last: t, new }),
    }
    s.places.trim();
    s.dirty = true;
    drop(s);
    if new {
        sync::visited(false);
    }
}

/// The history is synced from now on. (Whoever holds the lock here never waits for the one in `sync`: that takes this one.)
pub fn share() {
    let mut s = STATE.lock().unwrap();
    let Places { history, shared, .. } = &mut s.places;
    if shared.is_none() {
        *shared = Some(Kept::begin(history));
        s.dirty = true;
    }
}

/// For `sync/round.rs`: the history, and what is known there of its other copies.
pub fn shared<T>(act: impl FnOnce(&mut Vec<Visit>, &mut Kept) -> T) -> T {
    let mut s = STATE.lock().unwrap();
    let Places { history, shared, .. } = &mut s.places;
    // Sync was switched off while the server was being asked.
    let Some(kept) = shared else { return act(&mut vec![], &mut Kept::default()) };
    let result = act(history, kept);
    let (changed, dropped) = (std::mem::take(&mut kept.changed), std::mem::take(&mut kept.dropped));
    if changed {
        s.places.trim();
        s.dirty = true;
    }
    if dropped {
        s.rank();
        s.forget_marks();
    }
    result
}

/// The history is not synced, or no more.
pub fn unshare() {
    let mut s = STATE.lock().unwrap();
    if s.places.shared.take().is_some() {
        s.places.history.iter_mut().for_each(|v| v.new = false);
        s.dirty = true;
    }
}

pub fn imported_until(profile: &str) -> i64 {
    STATE.lock().unwrap().places.imported_until(profile)
}

/// Takes in what another browser's profile has; how many bookmarks are new, and how many moved.
pub fn import(profile: &str, bookmarks: Vec<Foreign>, visits: Vec<Visit>, until: i64) -> (usize, usize) {
    let mut s = STATE.lock().unwrap();
    s.places.add_history(profile, visits, until);
    s.dirty = true;
    let came = s.places.add_bookmarks(bookmarks);
    drop(s);
    sync::changed();
    sync::visited(false);
    came
}

pub fn titled(url: &str, title: &str) {
    let mut s = STATE.lock().unwrap();
    let shared = s.places.shared.is_some();
    if let Some(v) = s.places.history.iter_mut().find(|v| v.url == url && v.title != title) {
        // Some pages change theirs all the time: no news for the other computers.
        v.new |= shared && v.title.is_empty();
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
    // (Another computer's clock may be ahead.)
    let until = s.places.history.iter().filter(|v| v.url == url).map(|v| v.last).max().unwrap_or_default().max(now());
    s.places.history.retain(|v| v.url != url);
    if let Some(kept) = &mut s.places.shared {
        kept.forget(Some(url), until);
    }
    s.dirty = true;
    s.rank();
    s.forget_marks();
    drop(s);
    sync::visited(true);
}

/// `everywhere`: the user's wish, on all computers in sync. Not if this one keeps nothing when the browser closes.
pub fn forget_history(everywhere: bool) {
    let mut s = STATE.lock().unwrap();
    let until = s.places.history.iter().map(|v| v.last).max().unwrap_or_default().max(now());
    s.places.history.clear();
    if !everywhere {
        s.places.shared = None;
    } else if let Some(kept) = &mut s.places.shared {
        kept.forget(None, until);
    }
    s.places.hidden.clear();
    // Whoever imports again wants it back.
    s.places.imported.clear();
    s.places.blocked = 0;
    s.dirty = true;
    s.rank();
    s.forget_marks();
    drop(s);
    sync::visited(true);
}

/// The bookmarks with all the query's words, the latest first.
pub fn bookmarks(query: &str) -> Vec<Bookmark> {
    let s = STATE.lock().unwrap();
    let mut found: Vec<Bookmark> = s.places.bookmarks.iter().filter(|b| matches(query, &b.url, &b.title)).cloned().collect();
    found.sort_by_key(|b| std::cmp::Reverse(b.added));
    found
}

pub fn is_bookmarked(url: &str) -> bool {
    look(|p| p.bookmark(url).is_some())
}

/// Reads the bookmarks and their folders.
pub fn look<T>(at: impl FnOnce(&Places) -> T) -> T {
    at(&STATE.lock().unwrap().places)
}

/// Changes them.
pub fn change<T>(how: impl FnOnce(&mut Places) -> T) -> T {
    let mut s = STATE.lock().unwrap();
    s.dirty = true;
    let result = how(&mut s.places);
    drop(s);
    sync::changed();
    result
}

/// Only the bookmarks: what sync does with many of them takes longer than anybody should wait for the lock.
fn only_bookmarks() -> Places {
    let s = STATE.lock().unwrap();
    Places { bookmarks: s.places.bookmarks.clone(), folders: s.places.folders.clone(), synced: s.places.synced.clone(), ..Default::default() }
}

/// The bookmarks for the sync server, and the version there they were last the same as.
pub fn marks() -> (Marks, String) {
    let p = only_bookmarks();
    (p.marks(), p.synced)
}

/// Takes in what was made of `was` with the other computers' bookmarks: that version there, by its name.
pub fn take_marks(was: &Marks, all: &Marks, version: &str) {
    loop {
        let before = only_bookmarks();
        let mut new = Places { folders: before.folders.clone(), ..Default::default() };
        let marks = Marks::catch_up(was, &before.marks(), all);
        if !marks.is_sound() {
            return;
        }
        new.set_marks(&marks);
        let mut s = STATE.lock().unwrap();
        // Unless the user was faster: once more, with that.
        if (&s.places.bookmarks, &s.places.folders) == (&before.bookmarks, &before.folders) {
            (s.places.bookmarks, s.places.folders) = (new.bookmarks, new.folders);
            s.places.synced = version.to_owned();
            s.dirty = true;
            return;
        }
    }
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
    fn marks_are_shrunk() {
        let png = |p: ::image::RgbaImage| {
            let mut out = std::io::Cursor::new(vec![]);
            p.write_to(&mut out, ::image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        // Red dots on clear green: the green must not show in what comes out.
        let big = ::image::RgbaImage::from_fn(128, 128, |x, y| ::image::Rgba(if (x + y) % 2 == 0 { [255, 0, 0, 255] } else { [0, 255, 0, 0] }));
        let small = shrunk(&png(big), 32).unwrap();
        assert_eq!(small.dimensions(), (32, 32));
        let [r, g, _, a] = small.get_pixel(16, 16).0;
        assert!(r > 250 && g < 5 && (120..136).contains(&a), "{r} {g} {a}");
        assert!(shrunk(&png(::image::RgbaImage::new(16, 16)), 32).is_none());
    }

    #[test]
    fn ranks_sites() {
        let t = now();
        let visit = |url: &str, visits| Visit { url: url.into(), title: String::new(), visits, last: t, new: false };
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

    /// "a.com" or "News(b.org Deep(c.net))", in order.
    fn shown(p: &Places, folder: u64) -> String {
        let one = |i: &Item| match i {
            Item::Page(b) => b.url.trim_start_matches("https://").to_owned(),
            Item::Folder(f) => format!("{}({})", f.name, shown(p, f.id)),
        };
        p.items(folder).iter().map(one).collect::<Vec<_>>().join(" ")
    }

    fn page(host: &str) -> Which {
        Which::Page(format!("https://{host}"))
    }

    fn with(hosts: &[&str]) -> Places {
        let mut p = Places::default();
        hosts.iter().for_each(|h| p.add_bookmark(&format!("https://{h}"), ""));
        p
    }

    #[test]
    fn reads_files_without_folders() {
        let old = r#"{"history":[],"bookmarks":[{"url":"https://b.org","title":"B","added":7},{"url":"https://a.com","title":"A","added":9}],"blocked":3}"#;
        let mut p: Places = serde_json::from_str(old).unwrap();
        p.mend();
        assert_eq!(shown(&p, BAR), "b.org a.com");
        // A new one goes to the end, and all of it survives being written.
        p.add_bookmark("https://c.net", "C");
        let p: Places = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!((shown(&p, BAR).as_str(), p.bookmark("https://a.com").unwrap().added), ("b.org a.com c.net", 9));
    }

    #[test]
    fn folders_in_folders() {
        let mut p = with(&["a.com", "b.org", "c.net"]);
        let news = p.add_folder("News", BAR);
        let deep = p.add_folder("Deep", news);
        assert!(p.put(&page("b.org"), news, 0) && p.put(&page("c.net"), deep, 0));
        assert_eq!(shown(&p, BAR), "a.com News(b.org Deep(c.net))");
        assert_eq!(p.count(news), (2, 1));
        assert_eq!(p.folder_tree(None).iter().map(|(depth, f)| (*depth, f.name.as_str())).collect::<Vec<_>>(), [(0, "News"), (1, "Deep")]);
        assert!(p.folder_tree(Some(news)).is_empty());
        // Not into itself, nor into one within it, nor to where nothing is.
        assert!(!p.put(&Which::Folder(news), news, 0) && !p.put(&Which::Folder(news), deep, 0) && !p.put(&page("a.com"), 99, 0));
        assert_eq!(shown(&p, BAR), "a.com News(b.org Deep(c.net))");
        // New bookmarks go into the folder last chosen, until it is gone.
        p.choose_folder(deep);
        p.add_bookmark("https://d.io", "");
        assert_eq!(shown(&p, deep), "c.net d.io");
        p.remove(&Which::Folder(news));
        assert_eq!((shown(&p, BAR).as_str(), p.bookmarks.len(), p.folders.len()), ("a.com", 1, 0));
        p.add_bookmark("https://e.eu", "");
        assert_eq!(shown(&p, BAR), "a.com e.eu");
    }

    #[test]
    fn keeps_the_order() {
        let mut p = with(&["a.com", "b.org", "c.net"]);
        let news = Which::Folder(p.add_folder("News", BAR));
        assert!(p.put(&page("a.com"), BAR, 2));
        assert_eq!(shown(&p, BAR), "b.org a.com c.net News()");
        assert!(p.put(&news, BAR, 0) && p.put(&page("b.org"), BAR, 99));
        assert_eq!(shown(&p, BAR), "News() a.com c.net b.org");
        // To where it is already.
        assert!(p.put(&page("a.com"), BAR, 1) && p.put(&page("a.com"), BAR, 2));
        assert_eq!(shown(&p, BAR), "News() a.com c.net b.org");
    }

    #[test]
    fn brings_back_what_is_lost() {
        let folder = |id, parent| Folder { id, name: id.to_string(), parent, place: 0, uid: String::new() };
        let mut p = with(&["a.com"]);
        p.folders = vec![folder(1, 2), folder(2, 1), folder(3, 77)];
        p.bookmarks[0].folder = 55;
        p.mend();
        assert_eq!(shown(&p, BAR), "1() 2() 3() a.com");
    }

    #[test]
    fn suggests_what_was_typed() {
        {
            let mut s = STATE.lock().unwrap();
            let t = now();
            s.places.history = vec![
                Visit { url: "https://www.example.com/".into(), title: "Example".into(), visits: 3, last: t, new: false },
                Visit { url: "https://example.com/deep/page".into(), title: "Deep".into(), visits: 9, last: t, new: false },
                Visit { url: "https://other.org/".into(), title: "An example too".into(), visits: 1, last: t - 400 * 86_400, new: false },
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

    #[test]
    fn as_other_computers_know_them() {
        let mut p = Places::default();
        let news = p.add_folder("News", BAR);
        let deep = p.add_folder("Deep", news);
        for url in ["https://a.com/", "https://b.org/", "https://c.net/"] {
            p.add_bookmark(url, "t");
        }
        p.put(&Which::Page("https://b.org/".into()), news, 0);
        p.put(&Which::Page("https://c.net/".into()), deep, 0);
        p.put(&Which::Page("https://a.com/".into()), BAR, 0);
        let marks = p.marks();
        assert!(marks.is_sound());
        assert_eq!((marks.folders.len(), marks.pages.len(), marks.order.len()), (2, 3, 3));
        // There and back: the same, with the same folders open on screen.
        let before = [BAR, news, deep].map(|f| p.items(f).iter().map(Item::which).collect::<Vec<_>>());
        p.set_marks(&marks);
        assert_eq!([BAR, news, deep].map(|f| p.items(f).iter().map(Item::which).collect::<Vec<_>>()), before);
        assert_eq!(p.marks(), marks);
        // Another computer has made the same folder: it is one now, and keeps our number for it.
        let mut other = Places::default();
        other.add_folder("Older", BAR);
        let theirs = other.add_folder("News", BAR);
        other.add_bookmark("https://d.dev/", "t");
        other.put(&Which::Page("https://d.dev/".into()), theirs, 0);
        let all = Marks::merge(&Marks::default(), &marks, &other.marks());
        p.set_marks(&all);
        assert_eq!(p.items(news).len(), 3);
        assert_eq!((p.folders.len(), p.folder(deep).map(|f| f.parent)), (3, Some(news)));
        assert_eq!(p.marks(), all);
        // A file from before there was sync.
        let old = br#"{"history":[],"bookmarks":[{"url":"https://x.org/","title":"X","added":5,"folder":3},{"url":"https://x.org/","title":"Twice","added":6}],"folders":[{"id":3,"name":"Old","parent":0}]}"#;
        let mut old: Places = serde_json::from_slice(old).unwrap();
        old.mend();
        let marks = old.marks();
        assert!(marks.is_sound() && marks.folders.len() == 1 && marks.pages["https://x.org/"].folder.len() == 16);
    }

    /// How long syncing holds up whoever wants the bookmarks. cargo test --release -- --ignored --nocapture many_bookmarks
    #[test]
    #[ignore]
    fn many_bookmarks() {
        let mut p = Places::default();
        let folders: Vec<u64> = (0..300).map(|i| p.add_folder(&format!("Folder {i}"), if i < 20 { BAR } else { 1 + i % 20 })).collect();
        for i in 0..5000 {
            let folder = if i < 1500 { BAR } else { folders[i % 300] };
            p.bookmarks.push(Bookmark { folder, place: i, ..Bookmark::new(format!("https://site-{i}.example/some/page?with=words"), format!("The page number {i}"), 1) });
        }
        let time = |what: &str, act: &mut dyn FnMut()| {
            let since = std::time::Instant::now();
            act();
            println!("{what}: {:.1} ms", since.elapsed().as_secs_f64() * 1000.0);
        };
        let mut marks = Marks::default();
        time("read (while others wait)", &mut || drop((p.bookmarks.clone(), p.folders.clone())));
        time("work out", &mut || marks = p.marks());
        let mut all = Marks::default();
        time("join", &mut || all = Marks::merge(&Marks::default(), &marks, &Marks::default()));
        let mut other = marks.clone();
        other.pages.values_mut().take(100).for_each(|p| p.title.push('!'));
        time("bring together", &mut || all = Marks::merge(&marks, &marks, &other));
        time("catch up", &mut || all = Marks::catch_up(&marks, &other, &all));
        let same = (p.bookmarks.clone(), p.folders.clone());
        time("compare (while others wait)", &mut || assert!((&p.bookmarks, &p.folders) == (&same.0, &same.1)));
        time("take in", &mut || p.set_marks(&all));
        time("as text", &mut || println!("{} KB", serde_json::to_vec(&all).unwrap().len() / 1024));
    }
}
