//! The windows and tabs of the last session, for "restore tabs" (`Settings::restore_tabs`). Private tabs are
//! never kept, and nothing is with "clear data on exit".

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
    Windows { windows: Vec<Vec<Saved>> },
    Tabs(Vec<Saved>),
}

fn file() -> std::path::PathBuf {
    crate::chromium::data_dir().with_file_name("session.json")
}

/// The tabs of each window, in the order of the windows.
pub fn save(windows: &[Vec<Saved>]) {
    let data = serde_json::to_vec(&serde_json::json!({ "windows": windows })).unwrap_or_default();
    if let Err(e) = std::fs::write(file(), data) {
        eprintln!("the open tabs were not kept: {e}");
    }
}

/// The windows kept last time, once: the file goes.
pub fn take() -> Vec<Vec<Saved>> {
    let windows = std::fs::read(file()).map(|d| read(&d)).unwrap_or_default();
    forget();
    windows
}

fn read(data: &[u8]) -> Vec<Vec<Saved>> {
    match serde_json::from_slice(data) {
        Ok(File::Windows { windows }) => windows.into_iter().filter(|w| !w.is_empty()).collect(),
        Ok(File::Tabs(tabs)) if !tabs.is_empty() => vec![tabs],
        _ => vec![],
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
        assert_eq!(read(&data), windows);
        // Written by a version with one window.
        let old = br#"[{"url":"https://a.example/","engine":"Servo","pinned":true}]"#;
        assert_eq!(read(old), vec![vec![Saved { url: "https://a.example/".into(), engine: EngineKind::Servo, pinned: true }]]);
        assert!(read(b"[]").is_empty());
        assert!(read(br#"{"windows":[[],[]]}"#).is_empty());
        assert!(read(b"nonsense").is_empty());
    }
}
