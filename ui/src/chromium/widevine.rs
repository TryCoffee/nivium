//! Chromium's copy of Widevine (Linux; what for: `protected.rs`). It looks for it when it starts, in a folder that its own
//! downloads would use (those are off): a file there says where the newest version lies.

use crate::profile::data_dir;
use std::path::{Path, PathBuf};
use std::time::Duration;

const WHERE: &str = "latest-component-updated-widevine-cdm";

fn root() -> PathBuf {
    data_dir().join("WidevineCdm")
}

pub fn remove() {
    let _ = std::fs::remove_dir_all(root());
}

/// Before Chromium starts: what it has is what Gecko has, or nothing. Whether it has it.
pub fn prepare() -> bool {
    let root = root();
    if !root.exists() {
        return false;
    }
    let on = crate::settings::Settings::load().drm == crate::settings::Drm::Ask;
    match linked(false).filter(|_| on) {
        Some(newest) => {
            for old in std::fs::read_dir(&root).into_iter().flatten().flatten().map(|e| e.path()) {
                if old.is_dir() && old != newest {
                    let _ = std::fs::remove_dir_all(old);
                }
            }
            true
        }
        None => {
            remove();
            false
        }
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
