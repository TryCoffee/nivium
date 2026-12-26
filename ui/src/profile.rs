//! The folder with everything pages leave behind (cookies, logins, history, cache, permission
//! answers), who may use it, and emptying it when the user wants no traces.
//!
//! One browser at a time holds the folder's lock. Without it, clearing could take the folder away
//! under a browser that is running.

use std::fs::{File, TryLockError};
use std::io::{self, ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What survives clearing: says nothing about the user, and would be downloaded again each time.
const KEEP: [&str; 1] = ["Dictionaries"];

const CLOSING: &str = "closing";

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
                    lock.note("")?;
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
