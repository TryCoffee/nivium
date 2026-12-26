//! Whether a newer version is out, from the project's releases on GitHub (Settings > General, "Check for
//! updates"). At most once a day, the first time a minute after the start; nothing is installed by itself: the
//! user is told, once with a message and from then on by a dot on the menu button, and how to get it: an
//! AppImage at the press of a button (`updating.rs`), a package with a command for a terminal. What was learnt is
//! kept in `updates.json` in the data folder, so that a known release shows at once after a restart, and one
//! put off stays put off.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The running version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const LATEST: &str = "https://api.github.com/repos/TryCoffee/nivium/releases/latest";
const DAY: u64 = 24 * 60 * 60;
/// Not while the first page loads.
const FIRST: Duration = Duration::from_secs(60);
/// How often it looks whether a day has passed.
const LOOK: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    /// The release's page: what is new, and all its files.
    pub page: String,
    /// The one for this system that needs no package manager (`OURS`), if there is one.
    #[serde(alias = "appimage")]
    pub file: Option<String>,
    /// How many bytes that is.
    #[serde(default)]
    pub size: Option<u64>,
}

/// How the name of that file ends.
const OURS: &str = if cfg!(target_os = "macos") {
    "-macos-arm64.dmg"
} else if cfg!(windows) {
    "-windows-x86_64-setup.exe"
} else {
    ".AppImage"
};

/// How this copy was installed, which decides how it is updated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installed {
    /// This file, which the browser can put a new one in the place of.
    AppImage(PathBuf),
    /// An AppImage in a folder the user may not write in.
    Elsewhere,
    /// From a package of the system's (Arch, Fedora, Debian), with our package source.
    Package(&'static str),
    /// From a package got by hand: nothing brings it new versions yet.
    Loose,
    /// The app that was downloaded, on macOS and Windows.
    #[cfg(not(target_os = "linux"))]
    App,
    /// Built from the source.
    Source,
}

/// Adds our package source, and installs the latest version from it (website/install.sh).
pub const INSTALL: &str = "curl -fsSL https://nivium.org/install.sh | sh";

pub fn installed() -> &'static Installed {
    static INSTALLED: LazyLock<Installed> = LazyLock::new(|| {
        if let Some(file) = appimage() {
            let folder = file.parent().and_then(|p| std::ffi::CString::new(p.as_os_str().as_encoded_bytes()).ok());
            #[cfg(windows)]
            let ours = folder.is_some();
            // SAFETY: a call with a string that ends in 0.
            #[cfg(unix)]
            let ours = folder.is_some_and(|f| unsafe { libc::access(f.as_ptr(), libc::W_OK) } == 0);
            return if ours { Installed::AppImage(file) } else { Installed::Elsewhere };
        }
        #[cfg(not(target_os = "linux"))]
        if std::env::current_exe().is_ok_and(|e| cfg!(windows) || e.components().any(|c| c.as_os_str() == "Contents")) {
            return Installed::App;
        }
        match system() {
            Some(root) => source(&root).map_or(Installed::Loose, Installed::Package),
            None => Installed::Source,
        }
    });
    &INSTALLED
}

/// The AppImage the browser runs from. `APPIMAGE` alone does not say that: a browser started by another program that
/// is one (a chat's link) has that program's.
pub fn appimage() -> Option<PathBuf> {
    let mount = std::env::var_os("APPDIR").and_then(|d| std::fs::canonicalize(d).ok())?;
    std::env::current_exe().ok().filter(|e| e.starts_with(mount))?;
    // Behind a link, the file itself: the link stays.
    std::env::var_os("APPIMAGE").and_then(|f| std::fs::canonicalize(f).ok()).filter(|f| f.is_file())
}

/// The system whose package this is.
fn system() -> Option<PathBuf> {
    #[cfg(feature = "fake-updates")]
    if let Some(root) = std::env::var_os("NIVIUM_SYSTEM") {
        return Some(root.into());
    }
    std::env::current_exe().is_ok_and(|e| e.starts_with("/usr/lib/nivium")).then(|| "/".into())
}

/// The command that gets the new version from our package source, if the system has it (as website/install.sh
/// writes it). Until 0.1.2 the source had another name, and may still have it.
fn source(root: &Path) -> Option<&'static str> {
    let there = |folder: &str, end: &str| ["nivium", "the-browser"].iter().any(|n| root.join(folder).join(format!("{n}.{end}")).exists());
    if std::fs::read_to_string(root.join("etc/pacman.conf")).is_ok_and(|c| c.lines().any(|l| matches!(l.trim(), "[nivium]" | "[the-browser]"))) {
        // Arch updates as a whole or not at all.
        Some("sudo pacman -Syu")
    } else if there("etc/yum.repos.d", "repo") {
        Some("sudo dnf upgrade --refresh nivium")
    } else if there("etc/apt/sources.list.d", "sources") {
        Some("sudo apt update && sudo apt install nivium")
    } else {
        None
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    /// When it last asked (seconds since 1970).
    checked: Option<u64>,
    latest: Option<Release>,
    /// The version the user put off ("Not now").
    put_off: Option<String>,
    /// The last version there was a message about.
    #[serde(default)]
    told: Option<String>,
}

impl Kept {
    fn file() -> std::path::PathBuf {
        crate::chromium::data_dir().with_file_name("updates.json")
    }

    fn load() -> Self {
        std::fs::read(Self::file()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
    }

    fn save(&self) {
        if let Ok(data) = serde_json::to_vec(self) {
            let _ = std::fs::write(Self::file(), data);
        }
    }

    /// The release to tell about: newer than this one, and not put off.
    fn news(&self) -> Option<Release> {
        self.latest.clone().filter(|r| newer(&r.version, VERSION) && self.put_off.as_ref().is_none_or(|v| newer(&r.version, v)))
    }
}

/// A newer release known from before, at the start.
pub fn known() -> Option<Release> {
    Kept::load().news()
}

/// "Not now": this version is not shown again; a newer one is.
pub fn put_off(version: &str) {
    let mut kept = Kept::load();
    kept.put_off = Some(version.to_owned());
    kept.save();
}

/// Whether to show the message about this version: only the first time this is asked.
pub fn tell(version: &str) -> bool {
    let mut kept = Kept::load();
    let first = kept.told.as_deref() != Some(version);
    if first {
        kept.told = Some(version.to_owned());
        kept.save();
    }
    first
}

/// Asks once a day, while it runs; tells about a newer release whenever there is news.
pub fn watch() -> impl iced::futures::Stream<Item = Release> {
    use iced::futures::SinkExt;
    iced::stream::channel(1, async |mut output| {
        async_io::Timer::after(FIRST).await;
        let mut told = None;
        loop {
            let mut kept = Kept::load();
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default();
            if due(kept.checked, now) {
                kept.checked = Some(now);
                // Not found (the project is private, or has no release yet), or no network: said nothing.
                if let Some(latest) = ask().await {
                    kept.latest = Some(latest);
                }
                kept.save();
            }
            if let Some(news) = kept.news().filter(|n| told.as_ref() != Some(n)) {
                told = Some(news.clone());
                if output.send(news).await.is_err() {
                    return;
                }
            }
            async_io::Timer::after(LOOK).await;
        }
    })
}

/// A day since the last time, or never asked (or the clock went back).
fn due(checked: Option<u64>, now: u64) -> bool {
    checked.is_none_or(|last| now < last || now - last >= DAY)
}

/// The latest release, off the UI thread: drafts and prereleases do not count.
async fn ask() -> Option<Release> {
    let (done, answer) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || drop(done.send(crate::chromium::fetch_public_as(&latest_url(), &format!("Nivium/{VERSION}")))));
    let body = answer.await.ok()??;
    // Where the file is all there is to get, a release without it is none.
    release(&serde_json::from_slice(&body).ok()?, OURS).filter(|r| cfg!(target_os = "linux") || r.file.is_some())
}

fn release(answer: &serde_json::Value, ours: &str) -> Option<Release> {
    if answer["draft"].as_bool() != Some(false) || answer["prerelease"].as_bool() != Some(false) {
        return None;
    }
    let version = answer["tag_name"].as_str()?.trim_start_matches('v').to_owned();
    parse(&version)?;
    let assets = answer["assets"].as_array().into_iter().flatten();
    let (file, size) = assets.filter_map(|a| Some((a["browser_download_url"].as_str()?, a["size"].as_u64()))).find(|(u, _)| u.ends_with(ours)).unzip();
    Some(Release { version, page: answer["html_url"].as_str()?.to_owned(), file: file.map(str::to_owned), size: size.flatten() })
}

#[cfg(not(feature = "fake-updates"))]
fn latest_url() -> String {
    LATEST.to_owned()
}

/// For testing without GitHub: a build with this feature asks where `NIVIUM_RELEASES` says.
#[cfg(feature = "fake-updates")]
fn latest_url() -> String {
    std::env::var("NIVIUM_RELEASES").unwrap_or_else(|_| LATEST.to_owned())
}

/// "1.2.3"; anything after a "-" or "+" makes it a prerelease or a build, which is not compared.
fn parse(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.').map(|p| p.parse::<u64>().ok());
    let v = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(v)
}

/// Whether `a` is a newer version than `b`.
fn newer(a: &str, b: &str) -> bool {
    matches!((parse(a), parse(b)), (Some(a), Some(b)) if a > b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("0.2.0", "0.1.0") && newer("1.0.0", "0.9.9") && newer("0.1.10", "0.1.9"));
        assert!(!newer("0.1.0", "0.1.0") && !newer("0.0.9", "0.1.0"));
        // Not versions of ours.
        assert!(!newer("2.0.0-beta.1", "0.1.0") && !newer("2.0", "0.1.0") && !newer("latest", "0.1.0"));
    }

    #[test]
    fn once_a_day() {
        assert!(due(None, 1000));
        assert!(!due(Some(1000), 1000 + DAY - 1));
        assert!(due(Some(1000), 1000 + DAY));
        // The clock went back.
        assert!(due(Some(1000 + DAY), 1000));
    }

    #[test]
    fn releases() {
        let answer = serde_json::json!({ "tag_name": "v0.2.0", "html_url": "https://example.com/r", "draft": false, "prerelease": false,
            "assets": [{ "browser_download_url": "https://example.com/nivium.deb" }, { "browser_download_url": "https://example.com/Nivium.AppImage", "size": 308_000_000 }] });
        let wanted = Release { version: "0.2.0".into(), page: "https://example.com/r".into(), file: Some("https://example.com/Nivium.AppImage".into()), size: Some(308_000_000) };
        assert_eq!(release(&answer, ".AppImage"), Some(wanted.clone()));
        assert_eq!(release(&answer, ".dmg"), Some(Release { file: None, size: None, ..wanted }));
        let mut pre = answer.clone();
        pre["prerelease"] = true.into();
        assert_eq!(release(&pre, OURS), None);
        // GitHub's "Not Found", for a private project.
        assert_eq!(release(&serde_json::json!({ "message": "Not Found" }), OURS), None);
    }

    #[test]
    fn put_off_until_a_newer_one() {
        let release = |v: &str| Some(Release { version: v.into(), page: String::new(), file: None, size: None });
        let kept = Kept { latest: release("9.0.0"), put_off: Some("9.0.0".into()), ..Default::default() };
        assert_eq!(kept.news(), None);
        let kept = Kept { latest: release("9.0.1"), ..kept };
        assert_eq!(kept.news(), release("9.0.1"));
        let kept = Kept { latest: release(VERSION), put_off: None, ..kept };
        assert_eq!(kept.news(), None);
    }

    #[test]
    fn what_0_1_1_kept() {
        let kept: Kept = serde_json::from_str(r#"{"checked":5,"latest":{"version":"9.0.0","page":"p","appimage":"a"},"put_off":null}"#).unwrap();
        assert_eq!((kept.told.as_deref(), kept.news().map(|r| (r.version, r.file))), (None, Some(("9.0.0".into(), Some("a".into())))));
    }

    #[test]
    fn the_command_of_each_system() {
        let root = std::env::temp_dir().join(format!("nivium-updates-{}", std::process::id()));
        let made = |file: &str, text: &str| {
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            std::fs::write(root.join(file), text).unwrap();
            source(&root)
        };
        assert_eq!(made("etc/pacman.conf", "[options]\n[core]\n#[nivium]\n"), None);
        assert_eq!(made("etc/pacman.conf", "[options]\n\n[nivium]\nSigLevel = Required\n"), Some("sudo pacman -Syu"));
        assert!(made("etc/yum.repos.d/nivium.repo", "").unwrap().contains("dnf upgrade"));
        assert!(made("etc/yum.repos.d/the-browser.repo", "").unwrap().ends_with(" nivium"));
        assert!(made("etc/apt/sources.list.d/nivium.sources", "").unwrap().contains("apt install"));
        // The installer writes just these.
        let installer = include_str!("../../website/install.sh");
        for l in ["PACMAN_CONF=/etc/pacman.conf", "DNF_REPO=/etc/yum.repos.d/nivium.repo", "APT_SOURCE=/etc/apt/sources.list.d/nivium.sources", "'[nivium]\\nSigLevel"] {
            assert!(installer.contains(l), "{l}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
