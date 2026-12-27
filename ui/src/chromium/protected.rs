//! Protected video and music in Chromium's pages. It needs Widevine, a closed program by Google. Linux: once the user has
//! let the first site, Chromium gets the copy that Gecko has downloaded (`engines/gecko/app/content/protected.sys.mjs`),
//! and loads it when the browser starts the next time. Elsewhere Widevine wants the browser to be signed by Google, which
//! ours is not: there the browser offers a Gecko tab. Either way `protected.js` keeps each site waiting until it is known
//! whether the user has let it. Chromium has no such setting on Linux, so the answers are kept here.

use super::{Shared, data_dir};
use crate::address;
use crate::engine::{Event, ViewId};
use cef::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex};

/// From a page: the number of its question, and whether the user has clicked in it.
const ASKED: &str = "protected-asked";
/// To a page: that number, and whether it may.
const TOLD: &str = "protected-told";

// ---------------------------------------------------------------- in the page's process

thread_local! {
    /// What `protected.js` returned, for each frame with a page.
    static PAGES: RefCell<HashMap<String, (V8Context, V8Value)>> = RefCell::default();
}

fn page(frame: &Frame) -> Option<(V8Context, V8Value)> {
    PAGES.with_borrow(|p| p.get(&string(&frame.identifier())).cloned())
}

wrap_v8_handler! {
    struct Ask;

    impl V8Handler {
        fn execute(&self, _name: Option<&CefString>, _object: Option<&mut V8Value>, arguments: Option<&[Option<V8Value>]>, _retval: Option<&mut Option<V8Value>>, _exception: Option<&mut CefString>) -> ::std::os::raw::c_int {
            let (Some([Some(number), Some(clicked)]), Some(frame)) = (arguments, v8_context_get_current_context().and_then(|c| c.frame())) else { return 1 };
            let Some(mut message) = process_message_create(Some(&ASKED.into())) else { return 1 };
            if let Some(args) = message.argument_list() {
                args.set_int(0, number.int_value());
                args.set_bool(1, clicked.bool_value());
            }
            frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
            1
        }
    }
}

wrap_v8_handler! {
    // In the place of one of the engine's functions.
    struct Stand {
        does: &'static str,
    }

    impl V8Handler {
        fn execute(&self, _name: Option<&CefString>, object: Option<&mut V8Value>, arguments: Option<&[Option<V8Value>]>, retval: Option<&mut Option<V8Value>>, _exception: Option<&mut CefString>) -> ::std::os::raw::c_int {
            let page = v8_context_get_current_context().and_then(|c| c.frame()).and_then(|f| page(&f));
            let Some(does) = page.and_then(|(_, page)| page.value_bykey(Some(&self.does.into()))) else { return 1 };
            let given: Vec<_> = std::iter::once(object.map(|o| o.clone())).chain(arguments.unwrap_or_default().iter().cloned()).collect();
            if let Some(retval) = retval {
                *retval = does.execute_function(None, Some(&given));
            }
            1
        }
    }
}

/// Runs `protected.js` in a fresh page.
pub fn install(frame: &Frame, context: &V8Context) {
    if context.enter() != 1 {
        return;
    }
    let (mut script, mut error) = (None, None);
    context.eval(Some(&include_str!("protected.js").into()), None, 0, Some(&mut script), Some(&mut error));
    let ask = v8_value_create_function(Some(&"ask".into()), Some(&mut Ask::new()));
    let request = v8_value_create_function(Some(&"requestMediaKeySystemAccess".into()), Some(&mut Stand::new("request")));
    let info = v8_value_create_function(Some(&"decodingInfo".into()), Some(&mut Stand::new("info")));
    let page = script.filter(|s| s.is_function() == 1).and_then(|s| s.execute_function(None, Some(&[ask, request, info])));
    context.exit();
    if let Some(page) = page.filter(|p| p.is_object() == 1) {
        PAGES.with_borrow_mut(|p| p.insert(string(&frame.identifier()), (context.clone(), page)));
    }
}

pub fn released(frame: &Frame, context: &mut V8Context) {
    let id = string(&frame.identifier());
    let gone = PAGES.with_borrow_mut(|p| {
        let same = p.get(&id).is_some_and(|(c, _)| c.is_same(Some(context)) == 1);
        if same { p.remove(&id) } else { None }
    });
    drop(gone);
}

/// A message from the browser; `false` if it is not for this module.
pub fn told(frame: &Frame, message: &ProcessMessage) -> bool {
    if string(&message.name()) != TOLD {
        return false;
    }
    if let (Some((context, page)), Some(args)) = (page(frame), message.argument_list())
        && context.enter() == 1
    {
        if let Some(told) = page.value_bykey(Some(&"told".into())) {
            told.execute_function(None, Some(&[v8_value_create_int(args.int(0)), v8_value_create_bool(args.bool(1))]));
        }
        context.exit();
    }
    true
}

// ---------------------------------------------------------------- in the browser process

/// The user's switch.
static ON: AtomicBool = AtomicBool::new(false);
/// Chromium has had Widevine since the browser started.
static LOADED: AtomicBool = AtomicBool::new(false);
static SITES: LazyLock<Mutex<Sites>> = LazyLock::new(|| Mutex::new(Sites { kept: read(), private: BTreeMap::new() }));

/// The user's answers, by site. Those for private tabs go with the browser.
struct Sites {
    kept: BTreeMap<String, bool>,
    private: BTreeMap<String, bool>,
}

fn list() -> std::path::PathBuf {
    data_dir().join("protected.json")
}

fn read() -> BTreeMap<String, bool> {
    std::fs::read(list()).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

/// What the user has answered for the site of this page.
pub fn answered(url: &str, private: bool) -> Option<bool> {
    let sites = SITES.lock().unwrap();
    let sites = if private { &sites.private } else { &sites.kept };
    sites.get(&address::site(url)?).copied()
}

/// `None`: back to asking.
pub fn decide(url: &str, private: bool, answer: Option<bool>) {
    let Some(site) = address::site(url) else { return };
    let mut sites = SITES.lock().unwrap();
    let list_of = if private { &mut sites.private } else { &mut sites.kept };
    match answer {
        Some(yes) => list_of.insert(site, yes),
        None => list_of.remove(&site),
    };
    if !private && let Err(e) = std::fs::write(list(), serde_json::json!(sites.kept).to_string()) {
        eprintln!("the answer for protected media is not kept: {e}");
    }
}

/// Whether a page of a site that may can play now.
pub fn loaded() -> bool {
    LOADED.load(Relaxed)
}

/// The user's switch. Off: what Chromium has of Widevine goes.
pub fn allow(on: bool) {
    if ON.swap(on, Relaxed) && !on {
        LOADED.store(false, Relaxed);
        #[cfg(target_os = "linux")]
        module::remove();
    }
}

/// A message from a page; `false` if it is not for this module.
pub fn answer(shared: &Shared, view: ViewId, browser: &Browser, frame: &Frame, message: &ProcessMessage) -> bool {
    if string(&message.name()) != ASKED {
        return false;
    }
    let Some(args) = message.argument_list() else { return true };
    let url = browser.main_frame().map(|f| string(&f.url())).unwrap_or_default();
    let on = ON.load(Relaxed) && address::site(&url).is_some();
    let private = shared.views.lock().unwrap().get(&view).is_some_and(|v| v.private);
    let let_in = answered(&url, private).filter(|_| on);
    let may = let_in == Some(true) && loaded();
    if let Some(mut answer) = process_message_create(Some(&TOLD.into())) {
        if let Some(to) = answer.argument_list() {
            to.set_int(0, args.int(0));
            to.set_bool(1, may as _);
        }
        frame.send_process_message(ProcessId::RENDERER, Some(&mut answer));
    }
    if on && let_in != Some(false) {
        if !may && let Some(v) = shared.views.lock().unwrap().get_mut(&view) {
            v.protected = true;
        }
        shared.send(view, Event::Protected { clicked: args.bool(1) == 1, allowed: let_in.is_some(), plays: may });
    }
    true
}

/// Chromium's copy of Widevine. It looks for it when it starts, in a folder that its own downloads would use (those are
/// off): a file there says where the newest version lies.
#[cfg(target_os = "linux")]
pub mod module {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    const WHERE: &str = "latest-component-updated-widevine-cdm";

    fn root() -> PathBuf {
        data_dir().join("WidevineCdm")
    }

    pub fn remove() {
        let _ = std::fs::remove_dir_all(root());
    }

    /// Before Chromium starts: what it has is what Gecko has, or nothing.
    pub fn prepare() {
        let root = root();
        if !root.exists() {
            return;
        }
        let on = crate::settings::Settings::load().drm == crate::settings::Drm::Ask;
        match linked(false).filter(|_| on) {
            Some(newest) => {
                for old in std::fs::read_dir(&root).into_iter().flatten().flatten().map(|e| e.path()) {
                    if old.is_dir() && old != newest {
                        let _ = std::fs::remove_dir_all(old);
                    }
                }
                LOADED.store(true, Relaxed);
            }
            None => remove(),
        }
    }

    /// Gives Chromium what Gecko has just looked up, for the next start; where it is now.
    pub fn place() -> Option<PathBuf> {
        linked(true)
    }

    fn linked(looked_up: bool) -> Option<PathBuf> {
        let from = crate::remote::widevine(crate::engine::EngineKind::Gecko)?;
        let to = root().join(from.file_name()?);
        put(&from, &to, looked_up).inspect_err(|e| eprintln!("Widevine for Chromium: {e}")).ok()?;
        Some(to)
    }

    fn put(from: &Path, to: &Path, looked_up: bool) -> std::io::Result<()> {
        let inside = "_platform_specific/linux_x64";
        std::fs::create_dir_all(to.join(inside))?;
        // The manifest last: with it, the version is whole.
        for (name, folder) in [("LICENSE", ""), ("libwidevinecdm.so", inside), ("manifest.json", "")] {
            let (from, to) = (from.join(name), to.join(folder).join(name));
            // The same file twice takes no more room.
            if !to.exists() && std::fs::hard_link(&from, &to).is_err() {
                std::fs::copy(&from, &to)?;
            }
        }
        // Its age is that of the last look for a newer one (`is_old`): a start alone does not change it.
        let (place, text) = (root().join(WHERE), serde_json::json!({ "Path": to }).to_string());
        if looked_up || std::fs::read_to_string(&place).ok().as_ref() != Some(&text) { std::fs::write(place, text) } else { Ok(()) }
    }

    /// Whether to look for a newer one: Gecko does so by itself, but only while it has a tab.
    pub fn is_old() -> bool {
        let checked = root().join(WHERE).metadata().and_then(|m| m.modified()).ok();
        checked.and_then(|t| t.elapsed().ok()).is_some_and(|age| age > Duration::from_secs(86_400))
    }
}

fn string(s: &CefStringUserfree) -> String {
    CefString::from(s).to_string()
}
