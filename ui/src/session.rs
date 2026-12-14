//! The tabs of the last session, for "restore tabs" (`Settings::restore_tabs`). Private tabs are never
//! kept, and nothing is with "clear data on exit".

use crate::engine::EngineKind;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Saved {
    pub url: String,
    pub engine: EngineKind,
    pub pinned: bool,
}

fn file() -> std::path::PathBuf {
    crate::chromium::data_dir().with_file_name("session.json")
}

pub fn save(tabs: &[Saved]) {
    let data = serde_json::to_vec(tabs).unwrap_or_default();
    if let Err(e) = std::fs::write(file(), data) {
        eprintln!("the open tabs were not kept: {e}");
    }
}

/// The tabs kept last time, once: the file goes.
pub fn take() -> Vec<Saved> {
    let tabs = std::fs::read(file()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    forget();
    tabs
}

pub fn forget() {
    let _ = std::fs::remove_file(file());
}
