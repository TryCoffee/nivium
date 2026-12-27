//! The windows and tabs of the last session, for "restore tabs" (`Settings::restore_tabs`), and the
//! windows closed during it, for Ctrl+Shift+T. Private tabs are never kept, and nothing is with "clear data
//! on exit".
//!
//! They are written while the browser runs, every few seconds if they changed (`flush`), and once more at
//! the end (`end`). A file without that end is of a browser that crashed, or lost its power: its windows
//! come back, or with Ctrl+Shift+T if the settings do not want them by themselves.

use crate::engine::EngineKind;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub url: String,
    pub engine: EngineKind,
    pub pinned: bool,
    /// The one on screen in its window.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub active: bool,
}

/// What the file holds: the tabs of each window. Before there were windows, the tabs alone.
#[derive(Deserialize)]
#[serde(untagged)]
enum File {
    Windows {
        windows: Vec<Vec<Saved>>,
        #[serde(default)]
        closed: Vec<Vec<Saved>>,
        /// The browser restarts for an update: they come back whatever the settings say.
        #[serde(default)]
        again: bool,
        /// The browser had not ended: how often in a row it had not run for long (`LONG`), that time included.
        #[serde(default)]
        running: Option<u32>,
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

/// A browser that ran this long did not crash because of the tabs it brought back.
const LONG: Duration = Duration::from_secs(30);

/// Crashed so often in a row, each time soon after the start: the tabs may be why, and stay closed.
const OFTEN: u32 = 2;

/// While the browser runs.
struct State {
    /// The tabs of each window, in the order of the windows; closed windows, the last closed last.
    windows: Vec<Vec<Saved>>,
    closed: Vec<Vec<Saved>>,
    /// They are not in the file yet.
    new: bool,
    /// As in the file (`running`); 0 once it has run for long.
    starts: u32,
    since: Option<Instant>,
    ended: bool,
}

static STATE: Mutex<State> = Mutex::new(State { windows: vec![], closed: vec![], new: false, starts: 1, since: None, ended: false });
/// Held by whoever writes the file; taken before `STATE`, which the UI must never wait long for.
static WRITING: Mutex<()> = Mutex::new(());

fn data(windows: &[Vec<Saved>], closed: &[Vec<Saved>], again: bool, running: Option<u32>) -> Vec<u8> {
    let closed = &closed[closed.len().saturating_sub(CLOSED)..];
    serde_json::to_vec(&serde_json::json!({ "windows": windows, "closed": closed, "again": again, "running": running })).unwrap_or_default()
}

/// The old file stays until the new one is whole. `safe`: also if the power goes now.
fn write(data: &[u8], safe: bool) {
    let (path, tmp) = (file(), file().with_extension("tmp"));
    let written = std::fs::File::create(&tmp)
        .and_then(|mut f| std::io::Write::write_all(&mut f, data).and_then(|()| if safe { f.sync_all() } else { Ok(()) }))
        .and_then(|()| std::fs::rename(&tmp, &path));
    if let Err(e) = written {
        eprintln!("the open tabs were not kept: {e}");
    }
}

/// The open and the closed windows are these now.
pub fn now(windows: Vec<Vec<Saved>>, closed: Vec<Vec<Saved>>) {
    let mut s = STATE.lock().unwrap();
    (s.windows, s.closed, s.new) = (windows, closed, true);
}

/// Writes them if they changed; not from the UI thread.
pub fn flush() {
    let _writing = WRITING.lock().unwrap();
    let data = {
        let mut s = STATE.lock().unwrap();
        // Nothing known yet: the start is still under way.
        let Some(since) = s.since.filter(|_| !s.ended) else { return };
        if s.starts > 0 && since.elapsed() > LONG {
            (s.starts, s.new) = (0, true);
        }
        if !std::mem::take(&mut s.new) {
            return;
        }
        data(&s.windows, &s.closed, false, Some(s.starts))
    };
    write(&data, true);
}

/// The browser ends: these windows and closed ones are for the next start (`again`: whatever the settings
/// say), or nothing is.
pub fn end(kept: Option<(&[Vec<Saved>], &[Vec<Saved>], bool)>) {
    STATE.lock().unwrap().ended = true;
    match kept {
        Some((windows, closed, again)) => {
            let _writing = WRITING.lock().unwrap();
            write(&data(windows, closed, again, None), false);
        }
        None => forget(),
    }
}

/// What was kept last time, if anything may be (`allowed`). Not `wanted` (by the settings): only after a
/// restart for an update, or closed after a crash.
pub fn take(wanted: bool, allowed: bool) -> Kept {
    let (mut kept, mut before) = Default::default();
    if allowed {
        (kept, before) = std::fs::read(file()).map(|d| read(&d, wanted)).unwrap_or_default();
        // It stays kept, should this start end in a crash.
        write(&data(&kept.windows, &kept.closed, false, Some(before + 1)), false);
    } else {
        forget();
    }
    let mut s = STATE.lock().unwrap();
    (s.starts, s.since) = (before + 1, Some(Instant::now()));
    kept
}

/// What comes back, and how often in a row the browser has crashed soon after a start.
fn read(data: &[u8], wanted: bool) -> (Kept, u32) {
    let full = |all: Vec<Vec<Saved>>| all.into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>();
    match serde_json::from_slice(data) {
        Ok(File::Windows { windows, closed, again, running }) => {
            let (windows, closed) = (full(windows), full(closed));
            let often = running.is_some_and(|n| n >= OFTEN);
            match running {
                _ if (wanted || again) && !often => (Kept { windows, closed }, running.unwrap_or(0)),
                Some(_) => (Kept { windows: vec![], closed: [closed, windows].concat() }, 0),
                None => Default::default(),
            }
        }
        Ok(File::Tabs(tabs)) if wanted && !tabs.is_empty() => (Kept { windows: vec![tabs], closed: vec![] }, 0),
        _ => Default::default(),
    }
}

/// Nothing is kept, for now.
pub fn forget() {
    let _writing = WRITING.lock().unwrap();
    STATE.lock().unwrap().new = false;
    let _ = std::fs::remove_file(file());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(url: &str) -> Saved {
        Saved { url: url.into(), engine: EngineKind::Chromium, pinned: false, active: false }
    }

    #[test]
    fn windows_and_the_old_format() {
        let windows = vec![vec![tab("https://a.example/"), tab("https://b.example/")], vec![tab("https://c.example/")]];
        let was = |data: &[u8], wanted| super::read(data, wanted).0;
        let data = serde_json::to_vec(&serde_json::json!({ "windows": windows })).unwrap();
        assert_eq!(was(&data, true).windows, windows);
        // With windows closed before; the last ones closed only.
        let many: Vec<_> = (0..12).map(|i| vec![tab(&format!("https://{i}.example/"))]).collect();
        let data = serde_json::to_vec(&serde_json::json!({ "windows": Vec::<Vec<Saved>>::new(), "closed": &many[2..] })).unwrap();
        assert_eq!(was(&data, true), Kept { windows: vec![], closed: many[2..].to_vec() });
        // Written by a version with one window, and with an engine that is gone.
        let old = br#"[{"url":"https://a.example/","engine":"Servo","pinned":true}]"#;
        assert_eq!(was(old, true).windows, vec![vec![Saved { url: "https://a.example/".into(), engine: EngineKind::Chromium, pinned: true, active: false }]]);
        assert_eq!(was(b"[]", true), Kept::default());
        assert_eq!(was(br#"{"windows":[[],[]]}"#, true), Kept::default());
        assert_eq!(was(b"nonsense", true), Kept::default());
        // Not wanted by the settings: only after a restart for an update.
        let kept = |again: bool| was(&super::data(&windows, &[], again, None), false).windows;
        assert_eq!((kept(false), kept(true)), (vec![], windows.clone()));
    }

    #[test]
    fn after_a_crash() {
        let (open, shut) = (vec![vec![tab("https://a.example/")]], vec![vec![tab("https://b.example/")]]);
        let after = |running: u32, wanted| super::read(&super::data(&open, &shut, false, Some(running)), wanted);
        let back = || Kept { windows: open.clone(), closed: shut.clone() };
        // The last window comes back first with Ctrl+Shift+T.
        let later = || Kept { windows: vec![], closed: [shut.clone(), open.clone()].concat() };
        // After it had run for long; soon after a start; the second time in a row.
        assert_eq!([after(0, true), after(1, true), after(2, true)], [(back(), 0), (back(), 1), (later(), 0)]);
        // The settings want none by themselves.
        assert_eq!([after(0, false), after(1, false), after(2, false)], [(later(), 0), (later(), 0), (later(), 0)]);
    }
}
