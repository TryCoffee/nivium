//! The folder with everything pages leave behind (cookies, logins, history, cache, permission
//! answers), who may use it, and emptying it when the user wants no traces.
//!
//! One browser at a time holds the folder's lock. Without it, clearing could take the folder away
//! under a browser that is running.

use std::fs::{File, TryLockError};
use std::io::{self, ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Chromium's data. Next to it: that of the other engines, and the browser's own.
#[cfg(target_os = "macos")]
pub fn data_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("Library/Application Support").join(crate::ID).join("chromium")
}

#[cfg(target_os = "linux")]
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join(crate::ID).join("chromium")
}

#[cfg(windows)]
pub fn data_dir() -> PathBuf {
    crate::windows::folder().join("chromium")
}

/// What survives clearing: says nothing about the user, and would be downloaded again each time.
const KEEP: [&str; 1] = ["Dictionaries"];

/// What Chromium and Gecko write down about visits, in their folders. The only history is the browser's own (`places.rs`),
/// which the user sees and can clear. They are told not to keep one; this is for what is there from before that, and
/// for Chromium's list of the open tabs, which cannot be turned off.
const VISITS: [&str; 20] = [
    "Default/History", "Default/History-journal", "Default/Visited Links", "Default/Sessions", "Default/Top Sites", "Default/Top Sites-journal",
    "Default/Favicons", "Default/Favicons-journal", "Default/Shortcuts", "Default/Shortcuts-journal",
    "Default/Network Action Predictor", "Default/Network Action Predictor-journal", "segmentation_platform",
    "profile/places.sqlite", "profile/places.sqlite-wal", "profile/places.sqlite-shm", "profile/places.sqlite-journal",
    "profile/favicons.sqlite", "profile/favicons.sqlite-wal", "profile/favicons.sqlite-shm",
];

const CLOSING: &str = "closing";
/// Whoever starts the browser again hands it the address (`again.rs`); versions before 0.7 left that to Chromium, and say nothing.
const RUNNING: &str = "running";

/// Held while this browser uses the folder; gone with the process, however that ends.
pub struct Lock {
    file: File,
    /// What its holder says to the others: in the same file; on Windows in one next to it, as there nobody else can
    /// even read a locked one.
    note: File,
}

impl Lock {
    /// `None`: another browser is running. One that is just closing is waited for.
    pub fn take(file: &Path) -> io::Result<Option<Self>> {
        std::fs::create_dir_all(file.parent().unwrap())?;
        let open = |file: &Path| File::options().read(true).write(true).create(true).truncate(false).open(file);
        let note = if cfg!(windows) { file.with_extension("note") } else { file.to_owned() };
        let mut lock = Self { file: open(file)?, note: open(&note)? };
        let patience = Instant::now() + Duration::from_secs(15);
        loop {
            match lock.file.try_lock() {
                Ok(()) => {
                    lock.note(RUNNING)?;
                    return Ok(Some(lock));
                }
                Err(TryLockError::WouldBlock) if lock.noted()? == CLOSING && Instant::now() < patience => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(TryLockError::WouldBlock) => return Ok(None),
                Err(TryLockError::Error(e)) => return Err(e),
            }
        }
    }

    /// From here on a new browser waits for this one to end, instead of handing it addresses.
    pub fn closing(&mut self) {
        let _ = self.note(CLOSING);
    }

    /// Whether the browser that holds it takes addresses itself.
    #[cfg(target_os = "linux")]
    pub fn takes(file: &Path) -> bool {
        // It may be writing just now.
        (0..10).any(|i| {
            std::thread::sleep(Duration::from_millis(if i == 0 { 0 } else { 20 }));
            std::fs::read_to_string(file).is_ok_and(|text| !text.is_empty())
        })
    }

    fn note(&mut self, text: &str) -> io::Result<()> {
        self.note.set_len(0)?;
        self.note.rewind()?;
        self.note.write_all(text.as_bytes())
    }

    fn noted(&mut self) -> io::Result<String> {
        let mut text = String::new();
        self.note.rewind()?;
        self.note.read_to_string(&mut text)?;
        Ok(text)
    }
}

/// Where a folder on its way out waits.
fn aside(root: &Path) -> PathBuf {
    let mut name = root.file_name().unwrap().to_owned();
    name.push(".old");
    root.with_file_name(name)
}

/// Deletes what a clearing left that was cut short.
pub fn finish_clearing(root: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(aside(root)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Deletes what an engine wrote down about visits. Not while it runs.
pub fn forget_visits(root: &Path) {
    for name in VISITS {
        let path = root.join(name);
        let gone = match std::fs::symlink_metadata(&path) {
            Ok(m) if m.is_dir() => std::fs::remove_dir_all(&path),
            Ok(_) => std::fs::remove_file(&path),
            Err(_) => continue,
        };
        if let Err(e) = gone {
            eprintln!("{} cannot be deleted: {e}", path.display());
        }
    }
}

/// Empties the folder. It is moved out of the way first, in one step: whatever happens after that,
/// the browser never starts with half of the old data.
pub fn clear(root: &Path) -> io::Result<()> {
    let root = match root.canonicalize() {
        Err(e) if e.kind() == ErrorKind::NotFound => return finish_clearing(root),
        root => root?,
    };
    finish_clearing(&root)?;
    let old = aside(&root);
    std::fs::rename(&root, &old)?;
    for name in KEEP {
        if old.join(name).is_dir() {
            std::fs::create_dir_all(&root)?;
            std::fs::rename(old.join(name), root.join(name))?;
        }
    }
    finish_clearing(&root)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("browser-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn clears_everything_but_dictionaries() {
        let dir = dir("clear");
        let root = dir.join("chromium");
        std::fs::create_dir_all(root.join("Default/Cache")).unwrap();
        std::fs::create_dir_all(root.join("Dictionaries")).unwrap();
        std::fs::write(root.join("Default/Cookies"), "c").unwrap();
        std::fs::write(root.join("Dictionaries/pl.bdic"), "d").unwrap();
        // From a clearing that was cut short.
        std::fs::create_dir_all(dir.join("chromium.old/Default")).unwrap();
        // Things next to the folder, and behind links in it, are not ours to delete.
        std::fs::write(dir.join("neighbour"), "n").unwrap();
        std::os::unix::fs::symlink(dir.join("neighbour"), root.join("link")).unwrap();
        clear(&root).unwrap();
        let left: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["Dictionaries"]);
        assert!(root.join("Dictionaries/pl.bdic").exists() && dir.join("neighbour").exists());
        assert!(!dir.join("chromium.old").exists());
        clear(&root).unwrap();
        clear(&dir.join("never-there")).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn forgets_visits_only() {
        let root = dir("visits");
        std::fs::create_dir_all(root.join("Default/Sessions")).unwrap();
        std::fs::create_dir_all(root.join("profile")).unwrap();
        for name in ["Default/History", "Default/Sessions/Session_1", "Default/Cookies", "profile/places.sqlite", "profile/cookies.sqlite"] {
            std::fs::write(root.join(name), "x").unwrap();
        }
        forget_visits(&root);
        let there = |name: &str| root.join(name).exists();
        assert!(!there("Default/History") && !there("Default/Sessions") && !there("profile/places.sqlite"));
        assert!(there("Default/Cookies") && there("profile/cookies.sqlite"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn one_browser_at_a_time() {
        let dir = dir("lock");
        let file = dir.join("lock");
        let mut first = Lock::take(&file).unwrap().unwrap();
        assert!(Lock::take(&file).unwrap().is_none());
        first.closing();
        let next = std::thread::spawn({
            let file = file.clone();
            move || Lock::take(&file).unwrap().is_some()
        });
        std::thread::sleep(Duration::from_millis(200));
        assert!(!next.is_finished());
        drop(first);
        assert!(next.join().unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
