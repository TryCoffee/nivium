//! Whether a newer version is out, from the project's releases on GitHub (Settings > General, "Check for
//! updates"). At most once a day, the first time a minute after the start; nothing is installed, the user
//! is only told, and where to get it. What was learnt is kept in `updates.json` in the data folder, so that
//! a known release shows at once after a restart, and one put off stays put off.

use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The running version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const LATEST: &str = "https://api.github.com/repos/TryCoffee/the-browser/releases/latest";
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
    /// The AppImage among them, if there is one.
    pub appimage: Option<String>,
}

/// How this copy was installed, which decides how it is updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installed {
    AppImage,
    /// From a package of the system's (Arch, Fedora, Debian).
    Package,
    /// Built from the source.
    Source,
}

pub fn installed() -> Installed {
    if std::env::var_os("APPIMAGE").is_some() {
        Installed::AppImage
    } else if std::env::current_exe().is_ok_and(|e| e.starts_with("/usr/lib/the-browser")) {
        Installed::Package
    } else {
        Installed::Source
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    /// When it last asked (seconds since 1970).
    checked: Option<u64>,
    latest: Option<Release>,
    /// The version the user put off ("Not now").
    put_off: Option<String>,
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
    std::thread::spawn(move || drop(done.send(crate::chromium::fetch_public_as(&latest_url(), &format!("The-Browser/{VERSION}")))));
    let body = answer.await.ok()??;
    release(&serde_json::from_slice(&body).ok()?)
}

fn release(answer: &serde_json::Value) -> Option<Release> {
    if answer["draft"].as_bool() != Some(false) || answer["prerelease"].as_bool() != Some(false) {
        return None;
    }
    let version = answer["tag_name"].as_str()?.trim_start_matches('v').to_owned();
    parse(&version)?;
    let appimage = answer["assets"].as_array().into_iter().flatten().filter_map(|a| a["browser_download_url"].as_str()).find(|u| u.ends_with(".AppImage")).map(str::to_owned);
    Some(Release { version, page: answer["html_url"].as_str()?.to_owned(), appimage })
}

#[cfg(not(feature = "fake-updates"))]
fn latest_url() -> String {
    LATEST.to_owned()
}

/// For testing without GitHub: a build with this feature asks where `THE_BROWSER_RELEASES` says.
#[cfg(feature = "fake-updates")]
fn latest_url() -> String {
    std::env::var("THE_BROWSER_RELEASES").unwrap_or_else(|_| LATEST.to_owned())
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
            "assets": [{ "browser_download_url": "https://example.com/the-browser.deb" }, { "browser_download_url": "https://example.com/The_Browser.AppImage" }] });
        assert_eq!(release(&answer), Some(Release { version: "0.2.0".into(), page: "https://example.com/r".into(), appimage: Some("https://example.com/The_Browser.AppImage".into()) }));
        let mut pre = answer.clone();
        pre["prerelease"] = true.into();
        assert_eq!(release(&pre), None);
        // GitHub's "Not Found", for a private project.
        assert_eq!(release(&serde_json::json!({ "message": "Not Found" })), None);
    }

    #[test]
    fn put_off_until_a_newer_one() {
        let release = |v: &str| Some(Release { version: v.into(), page: String::new(), appimage: None });
        let kept = Kept { checked: None, latest: release("9.0.0"), put_off: Some("9.0.0".into()) };
        assert_eq!(kept.news(), None);
        let kept = Kept { latest: release("9.0.1"), ..kept };
        assert_eq!(kept.news(), release("9.0.1"));
        let kept = Kept { latest: release(VERSION), put_off: None, ..kept };
        assert_eq!(kept.news(), None);
    }
}
