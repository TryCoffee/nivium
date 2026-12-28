//! Chrome's extensions. Chromium runs, installs, updates and lists them itself (its store's page and
//! chrome://extensions work as in Chrome); here is what our toolbar needs: which there are, and
//! pressing one's button. Extension windows and tabs become tabs of ours (see `PageNavigation`).

use super::{Shared, devtools, on_ui};
use crate::engine::{EngineKind, Event, Extension, ExtensionIcon, ViewId};
use cef::*;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Where Chromium keeps what it knows about each of them.
const SETTINGS: &str = "extensions.settings";

/// The buttons in Chromium's own toolbar, which is never seen. It puts one there for each extension installed, and then lays that
/// toolbar out anew for every frame, on screen or not: half a processor core for nothing.
const PINS: &str = "extensions.pinned_extensions";

/// Keeps the observers alive.
static WATCH: Mutex<Vec<Registration>> = Mutex::new(Vec::new());

wrap_preference_observer! {
    struct Changed {
        shared: Arc<Shared>,
    }

    impl PreferenceObserver {
        fn on_preference_changed(&self, _name: Option<&CefString>) {
            tell(&self.shared);
        }
    }
}

wrap_preference_observer! {
    struct Pinned {}

    impl PreferenceObserver {
        fn on_preference_changed(&self, _name: Option<&CefString>) {
            // Not from within the change itself.
            on_ui(|| {
                if let Some(context) = request_context_get_global_context() {
                    unpin(&context);
                }
            });
        }
    }
}

/// Takes the buttons out of Chromium's own toolbar. Which are in ours is our own setting.
pub fn unpin(context: &RequestContext) {
    let some = context.preference(Some(&PINS.into())).and_then(|v| v.list()).is_some_and(|l| l.size() > 0);
    if some {
        let mut none = parse_json(Some(&"[]".into()), JsonParserOptions::default());
        context.set_preference(Some(&PINS.into()), none.as_mut(), Some(&mut CefString::from("")));
    }
}

/// Tells the UI now and after every change.
pub fn watch(shared: Arc<Shared>) {
    on_ui(move || {
        if let Some(context) = request_context_get_global_context() {
            unpin(&context);
            let changed = context.add_preference_observer(Some(&SETTINGS.into()), Some(&mut Changed::new(shared.clone())));
            let pinned = context.add_preference_observer(Some(&PINS.into()), Some(&mut Pinned::new()));
            *WATCH.lock().unwrap() = [changed, pinned].into_iter().flatten().collect();
        }
        tell(&shared);
    });
}

pub fn stop() {
    on_ui(|| drop(std::mem::take(&mut *WATCH.lock().unwrap())));
}

/// On CEF's UI thread; the files are read on another.
fn tell(shared: &Arc<Shared>) {
    let Some(mut known) = request_context_get_global_context().and_then(|c| c.preference(Some(&SETTINGS.into()))) else { return };
    let json = CefString::from(&write_json(Some(&mut known), JsonWriterOptions::default())).to_string();
    let shared = shared.clone();
    // Changes come in bursts, each read on a thread of its own: an older one may be ready later.
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let number = COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    std::thread::spawn(move || {
        let Ok(Value::Object(known)) = serde_json::from_str(&json) else { return };
        let home = super::data_dir().join("Default/Extensions");
        let mut list: Vec<Extension> = known.iter().filter_map(|(id, about)| read(id, about, &home)).collect();
        list.sort_by_key(|e| e.name.to_lowercase());
        static LAST: Mutex<(u64, Vec<Extension>)> = Mutex::new((0, vec![]));
        let mut last = LAST.lock().unwrap();
        if number < last.0 {
            return;
        }
        last.0 = number;
        if last.1 != list {
            last.1.clone_from(&list);
            shared.send(ViewId(0), Event::Extensions(EngineKind::Chromium, list));
        }
    });
}

fn read(id: &str, about: &Value, home: &Path) -> Option<Extension> {
    // Parts of Chromium itself.
    const OWN: [u64; 2] = [5, 10];
    if about["location"].as_u64().is_none_or(|l| OWN.contains(&l)) {
        return None;
    }
    let folder = home.join(about["path"].as_str()?);
    let manifest: Value = serde_json::from_str(std::fs::read_to_string(folder.join("manifest.json")).ok()?.trim_start_matches('\u{feff}')).ok()?;
    if !manifest["theme"].is_null() || !manifest["app"].is_null() {
        return None;
    }
    let action = ["action", "browser_action", "page_action"].iter().map(|k| &manifest[*k]).find(|a| !a.is_null());
    let off = about["disable_reasons"].as_array().is_some_and(|r| !r.is_empty())
        || about["disable_reasons"].as_u64().is_some_and(|r| r != 0)
        || about["state"].as_u64() == Some(0);
    Some(Extension {
        id: id.to_owned(),
        name: text(&manifest, manifest["name"].as_str()?, &folder),
        icon: icon(&manifest["icons"], &folder).or_else(|| icon(action.map(|a| &a["default_icon"])?, &folder)).map(ExtensionIcon::File),
        button: action.is_some(),
        on: !off,
        more: None,
    })
}

/// The icon that looks best at about 18 logical pixels.
fn icon(icons: &Value, folder: &Path) -> Option<PathBuf> {
    let file = match icons {
        Value::String(only) => only.as_str(),
        Value::Object(sizes) => {
            let mut sizes: Vec<(u32, &str)> = sizes.iter().filter_map(|(size, file)| Some((size.parse().ok()?, file.as_str()?))).collect();
            sizes.sort();
            sizes.iter().find(|s| s.0 >= 32).or(sizes.last())?.1
        }
        _ => return None,
    };
    // Never a file from outside the extension.
    let path = folder.join(file.trim_start_matches('/')).canonicalize().ok()?;
    path.starts_with(folder.canonicalize().ok()?).then_some(path)
}

/// Resolves a text like `__MSG_appName__`, in the user's language if it has that.
fn text(manifest: &Value, raw: &str, folder: &Path) -> String {
    let Some(key) = raw.strip_prefix("__MSG_").and_then(|r| r.strip_suffix("__")) else { return raw.to_owned() };
    let mine = std::env::var("LC_ALL").or_else(|_| std::env::var("LC_MESSAGES")).or_else(|_| std::env::var("LANG")).unwrap_or_default();
    let mine = mine.split('.').next().unwrap_or_default();
    let languages = [mine, mine.split('_').next().unwrap_or_default(), manifest["default_locale"].as_str().unwrap_or("en"), "en"];
    let found = languages.iter().filter(|l| !l.is_empty() && !l.contains(['/', '.'])).find_map(|language| {
        let file = folder.join("_locales").join(language).join("messages.json");
        let all: serde_json::Map<String, Value> = serde_json::from_str(std::fs::read_to_string(file).ok()?.trim_start_matches('\u{feff}')).ok()?;
        all.into_iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).and_then(|(_, v)| Some(v["message"].as_str()?.to_owned()))
    });
    found.unwrap_or_else(|| key.to_owned())
}

wrap_dev_tools_message_observer! {
    struct Who {
        extension: String,
        asked: i32,
        watch: Arc<Mutex<Option<Registration>>>,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(&self, browser: Option<&mut Browser>, message_id: ::std::os::raw::c_int, _success: ::std::os::raw::c_int, result: Option<&[u8]>) {
            if message_id != self.asked {
                return;
            }
            let answer: Value = result.and_then(|r| serde_json::from_slice(r).ok()).unwrap_or_default();
            let (Some(page), Some(browser)) = (answer["targetInfo"]["targetId"].as_str().map(str::to_owned), browser) else { return };
            let url = browser.main_frame().map(|f| CefString::from(&f.url()).to_string()).unwrap_or_default();
            let extension = self.extension.clone();
            std::thread::spawn(move || {
                if let Err(e) = devtools::press(&extension, &page, &url) {
                    eprintln!("extension {extension}: {e}");
                }
            });
            // Not from within its own call.
            let watch = self.watch.clone();
            on_ui(move || drop(watch.lock().unwrap().take()));
        }
    }
}

/// Presses an extension's button next to this page: opens its popup, or does what it does.
pub fn press(browser: Browser, extension: String) {
    on_ui(move || {
        let Some(host) = browser.host() else { return };
        // Each question its own number: CEF takes only ever higher ones for a page, and drops a repeated
        // one without a word (a button that worked once never did again). Higher for every page, too.
        static ASKED: AtomicI32 = AtomicI32::new(1);
        let asked = ASKED.fetch_add(1, Ordering::Relaxed);
        let watch = Arc::new(Mutex::new(None));
        let mut who = Who::new(extension, asked, watch.clone());
        *watch.lock().unwrap() = host.add_dev_tools_message_observer(Some(&mut who));
        host.execute_dev_tools_method(asked, Some(&"Target.getTargetInfo".into()), None);
    });
}
