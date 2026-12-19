//! The windows and tabs of the last session, for "restore tabs" (`Settings::restore_tabs`), and the
//! windows closed during it, for Ctrl+Shift+T. Private tabs are never kept, and nothing is with "clear data
//! on exit".

use crate::engine::EngineKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub url: String,
    pub engine: EngineKind,
    pub pinned: bool,
}

/// What the file holds: the tabs of each window. Before there were windows, the tabs alone.
#[derive(Deserialize)]
#[serde(untagged)]
enum File {
    Windows {
        windows: Vec<Vec<Saved>>,
        #[serde(default)]
        closed: Vec<Vec<Saved>>,
    },
    Tabs(Vec<Saved>),
}

fn file() -> std::path::PathBuf {
    crate::chromium::data_dir().with_file_name("session.json")
}

/// What comes back at the next start: the windows open at the end, and those closed before, which only
/// Ctrl+Shift+T opens again. A window closed by mistake must not be lost with the session.
#[derive(Debug, Default, PartialEq)]
pub struct Kept {
    pub windows: Vec<Vec<Saved>>,
    pub closed: Vec<Vec<Saved>>,
}

/// Most closed windows kept; the last closed ones.
const CLOSED: usize = 10;

/// The tabs of each window, in the order of the windows; closed ones, the last closed last.
pub fn save(windows: &[Vec<Saved>], closed: &[Vec<Saved>]) {
    let closed = &closed[closed.len().saturating_sub(CLOSED)..];
    let data = serde_json::to_vec(&serde_json::json!({ "windows": windows, "closed": closed })).unwrap_or_default();
    if let Err(e) = std::fs::write(file(), data) {
        eprintln!("the open tabs were not kept: {e}");
    }
}

/// What was kept last time, once: the file goes.
pub fn take() -> Kept {
    let windows = std::fs::read(file()).map(|d| read(&d)).unwrap_or_default();
    forget();
    windows
}

fn read(data: &[u8]) -> Kept {
    let full = |all: Vec<Vec<Saved>>| all.into_iter().filter(|w| !w.is_empty()).collect();
    match serde_json::from_slice(data) {
        Ok(File::Windows { windows, closed }) => Kept { windows: full(windows), closed: full(closed) },
        Ok(File::Tabs(tabs)) if !tabs.is_empty() => Kept { windows: vec![tabs], closed: vec![] },
        _ => Kept::default(),
    }
}

pub fn forget() {
    let _ = std::fs::remove_file(file());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(url: &str) -> Saved {
        Saved { url: url.into(), engine: EngineKind::Chromium, pinned: false }
    }

    #[test]
    fn windows_and_the_old_format() {
        let windows = vec![vec![tab("https://a.example/"), tab("https://b.example/")], vec![tab("https://c.example/")]];
        let data = serde_json::to_vec(&serde_json::json!({ "windows": windows })).unwrap();
        assert_eq!(read(&data).windows, windows);
        // With windows closed before; the last ones closed only.
        let many: Vec<_> = (0..12).map(|i| vec![tab(&format!("https://{i}.example/"))]).collect();
        let data = serde_json::to_vec(&serde_json::json!({ "windows": Vec::<Vec<Saved>>::new(), "closed": &many[2..] })).unwrap();
        assert_eq!(read(&data), Kept { windows: vec![], closed: many[2..].to_vec() });
        // Written by a version with one window.
        let old = br#"[{"url":"https://a.example/","engine":"Servo","pinned":true}]"#;
        assert_eq!(read(old).windows, vec![vec![Saved { url: "https://a.example/".into(), engine: EngineKind::Servo, pinned: true }]]);
        assert_eq!(read(b"[]"), Kept::default());
        assert_eq!(read(br#"{"windows":[[],[]]}"#), Kept::default());
        assert_eq!(read(b"nonsense"), Kept::default());
    }
}
