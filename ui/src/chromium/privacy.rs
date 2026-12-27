//! Cookies of other sites, https only, and protection from fingerprinting.
//!
//! Cookies are Chromium's own business, its settings are kept in step with ours. They belong to a
//! profile, so private tabs, which have one each, get them separately. Chromium's own https-only mode
//! is of no use: where a site has no https it asks on a page that CEF cannot show. So we turn the
//! requests over ourselves, and the UI asks (`Event::NoHttps`).
//!
//! The protection itself is in our own build of CEF (`engines/cef/fingerprint.patch`), here are its switch and its
//! exceptions. Arch's CEF does not know them.
//!
//! Left alone: `webrtc.ip_handling_policy`. By default a site learns the local addresses only once it may
//! use the camera or microphone. `default_public_and_private_interfaces` shows one to every site, and
//! with `default_public_interface_only` a call did not connect.

use super::{Chromium, Shared, on_ui, with_tab};
use crate::engine::{Event, ViewId};
use crate::site::{is_local, site};
use cef::*;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, PartialEq)]
pub struct Privacy {
    /// Cookies and storage of other sites embedded in a page are blocked,
    pub block_cookies: bool,
    /// except on pages of these sites (as in `site::site`).
    pub allowed: Vec<String>,
    pub https_only: bool,
    pub resist_fingerprinting: bool,
    /// Sites (as above) that get the true values.
    pub fingerprinting_allowed: Vec<String>,
    /// Not privacy, but a profile's setting like the others: pages, menus and dialogs are dark.
    pub dark: bool,
}

/// The user's search engine, for the page's menu.
static SEARCH: Mutex<String> = Mutex::new(String::new());

pub fn set_search_name(name: String) {
    *SEARCH.lock().unwrap() = name;
}

pub fn search_name() -> String {
    SEARCH.lock().unwrap().clone()
}

const RESIST: &str = "cef.fingerprint_protection";
static CAN_RESIST: AtomicBool = AtomicBool::new(false);

/// Whether this CEF has the protection. Known once Chromium runs.
pub fn can_resist_fingerprinting() -> bool {
    CAN_RESIST.load(Ordering::Relaxed)
}

/// Sites the user opens without encryption, with all below them, until the browser closes.
static PLAIN: Mutex<Vec<String>> = Mutex::new(vec![]);

static WANTED: Mutex<Privacy> = Mutex::new(Privacy { block_cookies: true, allowed: vec![], https_only: true, resist_fingerprinting: true, fingerprinting_allowed: vec![], dark: false });

/// On CEF's UI thread, before the first page of a profile loads.
pub fn apply(context: &RequestContext) {
    let wanted = WANTED.lock().unwrap().clone();
    let exceptions: serde_json::Map<_, _> =
        wanted.allowed.iter().map(|site| (format!("*,[*.]{site}"), serde_json::json!({ "setting": 1 }))).collect();
    context.set_chrome_color_scheme(if wanted.dark { ColorVariant::DARK } else { ColorVariant::LIGHT }, 0);
    let resists = context.has_preference(Some(&RESIST.into())) == 1;
    CAN_RESIST.store(resists, Ordering::Relaxed);
    let resist = [(RESIST, serde_json::json!(wanted.resist_fingerprinting)), ("cef.fingerprint_exceptions", serde_json::json!(wanted.fingerprinting_allowed))];
    for (name, value) in [
        ("profile.cookie_controls_mode", serde_json::json!(if wanted.block_cookies { 1 } else { 0 })),
        ("profile.content_settings.exceptions.cookies", serde_json::Value::Object(exceptions)),
        // Our own password manager does this (`crate::passwords`).
        ("credentials_enable_service", serde_json::json!(false)),
        // 5: a new tab page, not the last session (see `prepare`).
        ("session.restore_on_startup", serde_json::json!(5)),
        ("credentials_enable_autosignin", serde_json::json!(false)),
        // Even so, Google would be asked after every sign-in whether it knows the name and password from a leak.
        ("profile.password_manager_leak_detection", serde_json::json!(false)),
        // Our toolbar shows downloads; Chromium's own card about them would lie over the page.
        ("download_bubble.partial_view_enabled", serde_json::json!(false)),
        // Before a downloaded program or archive is there, Google would be told its address, its name and its checksum.
        ("safebrowsing.enabled", serde_json::json!(false)),
        // Chrome would keep what is typed into forms, addresses and cards, to offer them again.
        ("autofill.enabled", serde_json::json!(false)),
        ("autofill.profile_enabled", serde_json::json!(false)),
        ("autofill.credit_card_enabled", serde_json::json!(false)),
        // The browser has its own history, which the user can clear (see `profile::forget_visits`).
        ("history.saving_disabled", serde_json::json!(true)),
    ]
    .into_iter()
    .chain(resist.into_iter().filter(|_| resists))
    {
        let mut value = parse_json(Some(&value.to_string().as_str().into()), JsonParserOptions::default());
        // Not the default, which is no string at all: CEF then refuses without a word.
        let mut error = CefString::from("");
        if context.set_preference(Some(&name.into()), value.as_mut(), Some(&mut error)) != 1 {
            eprintln!("Chromium refused {name}: {error}");
        }
    }
}

/// The https address to fetch instead of an http one, unless that is fine as it is.
pub fn secured(url: &str) -> Option<String> {
    let rest = url.strip_prefix("http://")?;
    let plain = !WANTED.lock().unwrap().https_only || is_local(url) || site(url).is_some_and(|s| PLAIN.lock().unwrap().iter().any(|p| s == *p || s.ends_with(&format!(".{p}"))));
    (!plain).then(|| format!("https://{rest}"))
}

/// Whether a failure can mean that the site has no https. A bad certificate does not: somebody may
/// be listening in.
fn looks_unencrypted(error: Errorcode) -> bool {
    use Errorcode as E;
    [
        E::SSL_PROTOCOL_ERROR, E::SSL_VERSION_OR_CIPHER_MISMATCH, E::CONNECTION_REFUSED, E::CONNECTION_CLOSED, E::CONNECTION_RESET,
        E::CONNECTION_FAILED, E::CONNECTION_TIMED_OUT, E::TIMED_OUT, E::EMPTY_RESPONSE, E::TOO_MANY_REDIRECTS,
        // The server has https, but not for this name.
        E::SSL_UNRECOGNIZED_NAME_ALERT,
    ]
    .contains(&error)
}

/// Before Chromium starts: a new profile without a spelling dictionary gets no spelling check, or
/// Chromium would fetch one from Google before anything could tell it not to.
pub fn prepare(root: &std::path::Path) {
    // Chromium's own record of the last session's tabs: it would bring them back by itself. Ours
    // decides that (and "clear data on exit" means nothing may come back).
    let _ = std::fs::remove_dir_all(root.join("Default/Sessions"));
    let settings = root.join("Default/Preferences");
    let dictionaries = std::fs::read_dir(root.join("Dictionaries")).into_iter().flatten().flatten();
    let spelling = dictionaries.into_iter().any(|f| f.path().extension().is_some_and(|e| e == "bdic"));
    if spelling || settings.exists() {
        return;
    }
    // `dictionary` is the setting of old: unset, it means the language of the system, and is moved over.
    let first = serde_json::json!({ "browser": { "enable_spellchecking": false }, "spellcheck": { "dictionaries": [], "dictionary": "" } });
    if let Err(e) = std::fs::create_dir_all(root.join("Default")).and_then(|_| std::fs::write(&settings, first.to_string())) {
        eprintln!("could not prepare the profile: {e}");
    }
}

impl Shared {
    /// A page could not be loaded: is that because we wanted it over https?
    pub fn load_failed(&self, view: ViewId, url: &str, error: Errorcode, left: bool) {
        // It has answered, in a way.
        if let Some(v) = self.views.lock().unwrap().get_mut(&view) {
            v.hoping = None;
        }
        if let Some(rest) = url.strip_prefix("https://")
            && looks_unencrypted(error)
            && WANTED.lock().unwrap().https_only
        {
            self.send(view, Event::NoHttps { url: format!("http://{rest}"), left });
        }
    }
}

/// A server without https may just not answer. Chromium would wait for minutes.
pub fn expect_https(browser: Browser, url: String) {
    const PATIENCE: std::time::Duration = std::time::Duration::from_secs(6);
    with_tab(browser.identifier(), |_, _, view| view.hoping = Some(url.clone()));
    std::thread::spawn(move || {
        std::thread::sleep(PATIENCE);
        let mut silent = None;
        with_tab(browser.identifier(), |_, id, view| {
            if view.hoping.as_ref() == Some(&url) {
                view.hoping = None;
                silent = Some(id);
            }
        });
        if let (Some(id), Some(c)) = (silent, super::get()) {
            browser.stop_load();
            c.shared.load_failed(id, &url, Errorcode::TIMED_OUT, false);
        }
    });
}

/// From now on this site may come without encryption.
pub fn allow_plain(url: &str) {
    PLAIN.lock().unwrap().extend(site(url));
}

impl Chromium {
    pub fn configure(&self, wanted: Privacy) {
        {
            let mut now = WANTED.lock().unwrap();
            if *now == wanted {
                return;
            }
            *now = wanted;
        }
        let browsers: Vec<Browser> = self.shared.views.lock().unwrap().values().filter_map(|v| v.browser.clone()).collect();
        on_ui(move || {
            let own = browsers.iter().filter_map(|b| b.host()?.request_context());
            request_context_get_global_context().into_iter().chain(own).for_each(|c| apply(&c));
        });
    }
}
