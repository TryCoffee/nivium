//! Settings the user changes, saved as TOML in the config directory.

use crate::engine::EngineKind;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub default_engine: EngineKind,
    /// Site (host without "www.") -> engine. Wins over the default.
    pub site_engines: BTreeMap<String, EngineKind>,
    pub search: SearchEngine,
    /// The search engine suggests searches while the user types (and so hears what is typed).
    pub search_suggestions: bool,
    pub block_trackers: bool,
    /// Filter lists (`lists.rs`) switched on or off by the user, by their `id`.
    pub filter_lists: BTreeMap<String, bool>,
    /// Addresses of lists the user added.
    pub own_lists: Vec<String>,
    /// Rules of the user's own, in the form lists have.
    pub own_rules: Vec<String>,
    /// Parts of pages that the user has hidden, by site.
    pub hidden: crate::parts::Parts,
    /// Sites where trackers and foreign cookies are let through.
    pub trackers_allowed: Vec<String>,
    /// Cookies of other sites embedded in a page.
    pub block_foreign_cookies: bool,
    pub https_only: bool,
    /// Pages get slightly changed values where the true ones would tell computers apart.
    pub resist_fingerprinting: bool,
    /// Sites that get the true ones.
    pub fingerprinting_allowed: Vec<String>,
    pub drm: Drm,
    pub clear_on_exit: bool,
    pub theme: ThemeChoice,
    /// What websites are asked to be, which may differ from the browser around them.
    pub website_theme: WebsiteTheme,
    pub compact: bool,
    /// Movement in the browser's own interface (`motion.rs`).
    pub animations: bool,
    /// Panes of glass over a soft background of the window's own (`glass.rs`), and which kind.
    pub glass: bool,
    pub glass_kind: GlassKind,
    /// The tabs of the last session come back at the start.
    pub restore_tabs: bool,
    /// Tabs not looked at for so many minutes are unloaded until they are shown again (`sleep.rs`); 0: never.
    pub sleep_after: f32,
    /// Once a day, GitHub is asked whether a newer version is out (`updates.rs`).
    pub check_updates: bool,
    /// Zoom per site, where it is not 100 %.
    pub site_zoom: BTreeMap<String, f32>,
    /// Tabs in a column on the left, not along the top.
    pub side_tabs: bool,
    /// Its width; narrow ones show only the tabs' marks.
    pub side_width: f32,
    /// Only the tabs' marks, until the pointer is on them.
    pub side_slim: bool,
    /// Not even those (with `side_slim`, which older versions know): nothing, until the pointer is at the window's edge.
    pub side_hidden: bool,
    /// The start page: its picture, the user's own one, and how often another one was asked for.
    pub start_picture: StartPicture,
    pub start_own: PathBuf,
    pub start_next: u64,
    pub start_sites: bool,
    pub start_clock: bool,
    pub start_count: bool,
    /// Extensions without a button of their own in the toolbar (they are in its menu).
    pub unpinned: Vec<String>,
    pub bookmarks_bar: BookmarksBar,
    /// The version on the sync server that these were last the same as.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub synced: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            default_engine: EngineKind::Chromium,
            site_engines: BTreeMap::new(),
            search: SearchEngine::DuckDuckGo,
            search_suggestions: false,
            block_trackers: true,
            filter_lists: BTreeMap::new(),
            own_lists: vec![],
            own_rules: vec![],
            hidden: Default::default(),
            trackers_allowed: vec![],
            block_foreign_cookies: true,
            https_only: true,
            resist_fingerprinting: true,
            fingerprinting_allowed: vec![],
            drm: Drm::Ask,
            clear_on_exit: false,
            theme: ThemeChoice::System,
            website_theme: WebsiteTheme::Browser,
            compact: false,
            animations: true,
            glass: false,
            glass_kind: GlassKind::True,
            restore_tabs: false,
            sleep_after: 30.0,
            check_updates: true,
            site_zoom: BTreeMap::new(),
            side_tabs: false,
            side_width: 240.0,
            side_slim: false,
            side_hidden: false,
            start_picture: StartPicture::Mountains,
            start_own: PathBuf::new(),
            start_next: 0,
            start_sites: true,
            start_clock: true,
            start_count: true,
            unpinned: vec![],
            bookmarks_bar: BookmarksBar::NewTabs,
            synced: String::new(),
        }
    }
}

/// The side tab bar's width for an edge dragged to `x`: snaps to icons only when narrow.
pub fn side_width(x: f32) -> f32 {
    if x < 120.0 { NARROW } else { x.min(480.0) }
}

/// The same where it opens under the pointer: never so narrow that opening shows nothing.
pub fn open_width(width: f32) -> f32 {
    width.clamp(180.0, 480.0)
}

/// What belongs to one computer, its screen and who sits there, and is not synced.
const OWN: [&str; 14] = ["clear_on_exit", "sleep_after", "compact", "animations", "glass", "glass_kind", "check_updates", "site_zoom", "side_width", "start_picture", "start_own", "start_next", "unpinned", "synced"];

/// The side tab bar with marks only.
pub const NARROW: f32 = 52.0;

impl Settings {
    fn path() -> Option<PathBuf> {
        #[cfg(windows)]
        let folder = crate::windows::folder();
        #[cfg(unix)]
        let folder = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?
            .join(crate::ID);
        Some(folder.join("settings.toml"))
    }

    fn all(&self) -> Map<String, Value> {
        serde_json::to_value(self).ok().and_then(|v| if let Value::Object(all) = v { Some(all) } else { None }).unwrap_or_default()
    }

    /// Whether this version of the browser can use a setting's value.
    fn can_be(name: &str, value: &Value) -> bool {
        Self::deserialize(Value::Object(Map::from_iter([(name.to_owned(), value.clone())]))).is_ok()
    }

    /// Those that all the user's computers share. What another one's newer version wrote into `base`, and this one does
    /// not understand, is passed on as it is.
    pub fn shared(&self, base: Option<&Value>) -> Value {
        let mut all = self.all();
        for (name, value) in base.and_then(Value::as_object).into_iter().flatten() {
            if !all.contains_key(name) || !Self::can_be(name, value) {
                all.insert(name.clone(), value.clone());
            }
        }
        all.retain(|name, _| !OWN.contains(&&**name));
        Value::Object(all)
    }

    /// These settings with the shared ones in place of its own.
    pub fn with_shared(&self, shared: &Value) -> Self {
        let mut all = self.all();
        for (name, value) in shared.as_object().into_iter().flatten() {
            if all.contains_key(name) && !OWN.contains(&&**name) && Self::can_be(name, value) {
                all.insert(name.clone(), value.clone());
            }
        }
        Self::deserialize(Value::Object(all)).unwrap_or_else(|_| self.clone())
    }

    pub fn side_rest(&self) -> SideRest {
        match (self.side_slim, self.side_hidden) {
            (false, _) => SideRest::Open,
            (true, false) => SideRest::Icons,
            (true, true) => SideRest::Hidden,
        }
    }

    pub fn glass_choice(&self) -> GlassChoice {
        GlassChoice(self.glass.then_some(self.glass_kind))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Writes to a temporary file first, so a crash never leaves half a file.
    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = Self::path() else { return Ok(()) };
        std::fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, toml::to_string_pretty(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(tmp, path)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SearchEngine {
    DuckDuckGo,
    Startpage,
    BraveSearch,
    Ecosia,
    Google,
}

impl SearchEngine {
    pub const ALL: [SearchEngine; 5] = [
        SearchEngine::DuckDuckGo,
        SearchEngine::Startpage,
        SearchEngine::BraveSearch,
        SearchEngine::Ecosia,
        SearchEngine::Google,
    ];

    /// Placeholder text for search fields.
    pub fn placeholder(self) -> &'static str {
        match self {
            SearchEngine::DuckDuckGo => "Search with DuckDuckGo or enter an address",
            SearchEngine::Startpage => "Search with Startpage or enter an address",
            SearchEngine::BraveSearch => "Search with Brave Search or enter an address",
            SearchEngine::Ecosia => "Search with Ecosia or enter an address",
            SearchEngine::Google => "Search with Google or enter an address",
        }
    }

    /// Where its suggestions for typed text are (OpenSearch's JSON: `[query, [suggestions]]`).
    pub fn suggestions(self, query: &str) -> Option<String> {
        let (base, extra): (&str, &[(&str, &str)]) = match self {
            SearchEngine::DuckDuckGo => ("https://duckduckgo.com/ac/", &[("type", "list")]),
            SearchEngine::BraveSearch => ("https://search.brave.com/api/suggest", &[]),
            SearchEngine::Ecosia => ("https://ac.ecosia.org/autocomplete", &[("type", "list")]),
            SearchEngine::Google => ("https://suggestqueries.google.com/complete/search", &[("client", "firefox")]),
            SearchEngine::Startpage => return None,
        };
        let query = query.trim();
        (!query.is_empty() && query.len() < 200).then(|| url::Url::parse_with_params(base, extra.iter().copied().chain([("q", query)])).map(String::from).ok()).flatten()
    }

    pub fn url(self, query: &str) -> String {
        let base = match self {
            SearchEngine::DuckDuckGo => "https://duckduckgo.com/",
            SearchEngine::Startpage => "https://www.startpage.com/do/search",
            SearchEngine::BraveSearch => "https://search.brave.com/search",
            SearchEngine::Ecosia => "https://www.ecosia.org/search",
            SearchEngine::Google => "https://www.google.com/search",
        };
        url::Url::parse_with_params(base, &[("q", query)]).map(String::from).unwrap_or_default()
    }
}

impl std::fmt::Display for SearchEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SearchEngine::DuckDuckGo => "DuckDuckGo",
            SearchEngine::Startpage => "Startpage",
            SearchEngine::BraveSearch => "Brave Search",
            SearchEngine::Ecosia => "Ecosia",
            SearchEngine::Google => "Google",
        })
    }
}

/// Protected media (Widevine, closed software). Off until the user lets a site; with `Never`, no site may ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Drm {
    Ask,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartPicture {
    Mountains,
    Own,
    None,
}

impl StartPicture {
    pub const ALL: [StartPicture; 3] = [StartPicture::Mountains, StartPicture::Own, StartPicture::None];
}

impl std::fmt::Display for StartPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            StartPicture::Mountains => "Mountains, new every day",
            StartPicture::Own => "My own picture...",
            StartPicture::None => "None",
        })
    }
}

/// The two kinds of glass. The switch for having any is a setting of its own, as it was when there was one kind: older
/// versions can still read the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GlassKind {
    /// Clear, bends what is behind it, moves like a liquid.
    True,
    /// Smoked and still. It was called "True glass" up to 0.7.
    Frosted,
}

/// What is seen of the side tabs while the pointer is elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideRest {
    Open,
    Icons,
    Hidden,
}

impl SideRest {
    pub const ALL: [SideRest; 3] = [SideRest::Open, SideRest::Icons, SideRest::Hidden];
}

impl std::fmt::Display for SideRest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SideRest::Open => "Always open",
            SideRest::Icons => "Only icons",
            SideRest::Hidden => "Hidden",
        })
    }
}

/// What the user chooses from: none, or one of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlassChoice(pub Option<GlassKind>);

impl GlassChoice {
    pub const ALL: [GlassChoice; 3] = [GlassChoice(None), GlassChoice(Some(GlassKind::True)), GlassChoice(Some(GlassKind::Frosted))];
}

impl std::fmt::Display for GlassChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            None => "Off",
            Some(GlassKind::True) => "True glass",
            Some(GlassKind::Frosted) => "Frosted glass",
        })
    }
}

/// When the bookmarks bar is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BookmarksBar {
    Always,
    NewTabs,
    Never,
}

impl BookmarksBar {
    pub const ALL: [BookmarksBar; 3] = [BookmarksBar::Always, BookmarksBar::NewTabs, BookmarksBar::Never];
}

impl std::fmt::Display for BookmarksBar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            BookmarksBar::Always => "Always",
            BookmarksBar::NewTabs => "On new tabs",
            BookmarksBar::Never => "Never",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WebsiteTheme {
    Browser,
    Light,
    Dark,
}

impl WebsiteTheme {
    pub const ALL: [WebsiteTheme; 3] = [WebsiteTheme::Browser, WebsiteTheme::Light, WebsiteTheme::Dark];
}

impl std::fmt::Display for WebsiteTheme {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            WebsiteTheme::Browser => "Same as the browser",
            WebsiteTheme::Light => "Light",
            WebsiteTheme::Dark => "Dark",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeChoice {
    System,
    Light,
    Dark,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 3] = [ThemeChoice::System, ThemeChoice::Light, ThemeChoice::Dark];
}

impl std::fmt::Display for ThemeChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ThemeChoice::System => "Follow the system",
            ThemeChoice::Light => "Light",
            ThemeChoice::Dark => "Dark",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Settings that cannot be read are lost, all of them.
    #[test]
    fn an_engine_that_is_gone() {
        let old: Settings = toml::from_str("default_engine = \"Servo\"\nglass = true\n[site_engines]\n\"a.example\" = \"Servo\"\n\"b.example\" = \"Gecko\"\n").unwrap();
        assert_eq!((old.default_engine, old.glass_choice()), (EngineKind::Chromium, GlassChoice(Some(GlassKind::True))));
        assert_eq!(old.site_engines.values().copied().collect::<Vec<_>>(), [EngineKind::Chromium, EngineKind::Gecko]);
    }

    #[test]
    fn shared_with_other_computers() {
        let mut here = Settings { theme: ThemeChoice::Dark, glass: true, side_width: 300.0, ..Default::default() };
        here.site_engines.insert("a.example".into(), EngineKind::Gecko);
        let shared = here.shared(None);
        assert!(OWN.iter().all(|own| shared.get(own).is_none()));
        // Each name in the list is a setting's.
        assert!(OWN.iter().all(|own| *own == "synced" || here.all().contains_key(*own)));
        let there = Settings { compact: true, side_width: 200.0, ..Default::default() }.with_shared(&shared);
        assert_eq!((there.theme, there.glass, there.compact, there.side_width), (ThemeChoice::Dark, false, true, 200.0));
        assert_eq!(there.site_engines, here.site_engines);
        // From a newer version: a setting and a value that are not known here. They stay as they are for the others.
        let newer = json!({ "theme": "Sepia", "telepathy": true, "side_tabs": true, "glass": true });
        let used = there.with_shared(&newer);
        assert_eq!((used.theme, used.side_tabs, used.glass), (ThemeChoice::Dark, true, false));
        let back = used.shared(Some(&newer));
        assert_eq!((&back["theme"], &back["telepathy"], back.get("glass")), (&json!("Sepia"), &json!(true), None));
        // The file does not mention sync before it is used.
        assert!(!toml::to_string(&here).unwrap().contains("synced"));
    }
}
