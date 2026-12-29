//! Downloads: where files go, under which names, and opening them. Files land in the user's download
//! folder without asking; until one is complete it is called "name.part".

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Download {
    pub id: u64,
    pub path: PathBuf,
    pub received: u64,
    /// `None`: the server does not say.
    pub total: Option<u64>,
    pub state: State,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Running,
    Done,
    Cancelled,
    Failed(String),
}

impl Download {
    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// One line on how it stands.
    pub fn status(&self) -> String {
        match (&self.state, self.total) {
            (State::Running, Some(total)) => format!("{} of {}", size(self.received), size(total)),
            (State::Running, None) | (State::Done, _) => size(self.received),
            (State::Cancelled, _) => "Cancelled".into(),
            (State::Failed(why), _) => format!("Failed: {why}"),
        }
    }
}

pub fn size(bytes: u64) -> String {
    let (mut value, mut unit) = (bytes as f64, 0);
    while value >= 1000.0 && unit < 4 {
        value /= 1000.0;
        unit += 1;
    }
    let unit = ["B", "kB", "MB", "GB", "TB"][unit];
    if value < 10.0 && unit != "B" { format!("{value:.1} {unit}") } else { format!("{value:.0} {unit}") }
}

/// The user's download folder (xdg-user-dirs), by default ~/Downloads.
pub fn folder() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_else(std::env::temp_dir);
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
    std::fs::read_to_string(config.join("user-dirs.dirs"))
        .ok()
        .and_then(|text| folder_in(&text, &home))
        .unwrap_or_else(|| home.join("Downloads"))
}

/// The folder named by a line like `XDG_DOWNLOAD_DIR="$HOME/Downloads"`.
fn folder_in(user_dirs: &str, home: &Path) -> Option<PathBuf> {
    let value = user_dirs.lines().find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR="))?.trim_matches('"');
    match value.strip_prefix("$HOME") {
        Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
        None => Some(PathBuf::from(value)).filter(|p| p.is_absolute()),
    }
}

/// A plain file name out of what a server suggests: no folders, nothing hidden, no control or
/// direction characters (which can disguise an extension), not too long.
#[cfg_attr(target_os = "linux", allow(dead_code))] // there Chromium's program does
pub fn safe_name(suggested: &str) -> String {
    let odd = |c: char| c.is_control() || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let last = suggested.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last.chars().filter(|c| !odd(*c)).collect();
    let name = clean.trim().trim_start_matches('.');
    if name.is_empty() {
        return "download".into();
    }
    // File systems allow 255 bytes; leave room for " (12)" and ".part".
    let (stem, end) = split(name);
    let mut stem = stem.to_owned();
    while stem.len() + end.len() > 230 && stem.pop().is_some() {}
    if stem.is_empty() { "download".into() } else { stem + end }
}

/// "a.tar.gz" -> ("a", ".tar.gz"); "b.txt" -> ("b", ".txt").
#[cfg_attr(target_os = "linux", allow(dead_code))] // there Chromium's program does
fn split(name: &str) -> (&str, &str) {
    let dot = match name.rfind('.') {
        Some(i) if i > 0 && name.len() - i <= 12 => i,
        _ => return (name, ""),
    };
    let at = name[..dot].strip_suffix(".tar").filter(|s| !s.is_empty()).map_or(dot, str::len);
    name.split_at(at)
}

pub fn part(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".part");
    name.into()
}

/// `name` in `dir`, or "name (1)" and so on where that is taken, on disk or by another download.
#[cfg_attr(target_os = "linux", allow(dead_code))] // there Chromium's program does
pub fn free_path(dir: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let (stem, end) = split(name);
    (0..)
        .map(|n| dir.join(if n == 0 { name.to_owned() } else { format!("{stem} ({n}){end}") }))
        .find(|p| !taken(p) && p.symlink_metadata().is_err() && part(p).symlink_metadata().is_err())
        .unwrap()
}

/// Gives a finished file its name. Never replaces a file that appeared there meanwhile.
#[cfg_attr(target_os = "linux", allow(dead_code))] // there Chromium's program does
pub fn finish(path: &Path) -> std::io::Result<PathBuf> {
    let part = part(path);
    let (dir, name) = (path.parent().unwrap(), path.file_name().unwrap().to_string_lossy());
    let mut path = path.to_owned();
    loop {
        match std::fs::hard_link(&part, &path) {
            Ok(()) => {
                std::fs::remove_file(&part)?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                path = (1..)
                    .map(|n| {
                        let (stem, end) = split(&name);
                        dir.join(format!("{stem} ({n}){end}"))
                    })
                    .find(|p| p.symlink_metadata().is_err())
                    .unwrap();
            }
            // No hard links here (FAT, some network drives).
            Err(_) => {
                std::fs::rename(&part, &path)?;
                return Ok(path);
            }
        }
    }
}

/// A program to start that gets none of our open files. Chromium does not mark its own as private, where it is in this
/// process: without this, every program we start could read the browser's profile through them.
pub fn program(path: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
    let mut command = std::process::Command::new(path);
    // SAFETY: one system call, which is allowed between fork and exec.
    #[cfg(target_os = "linux")]
    unsafe {
        use std::os::unix::process::CommandExt;
        command.pre_exec(|| match libc::syscall(libc::SYS_close_range, 3, u32::MAX, libc::CLOSE_RANGE_CLOEXEC) {
            0 => Ok(()),
            _ => Err(std::io::Error::last_os_error()),
        });
    }
    command
}

/// Opens a file or folder with the program the desktop has for it.
pub fn open(path: &Path) {
    #[cfg(windows)]
    if !crate::windows::open(path) {
        eprintln!("could not open {}", path.display());
    }
    #[cfg(unix)]
    match program(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(path).stdin(std::process::Stdio::null()).spawn() {
        Ok(mut child) => {
            // Collects it when it ends.
            std::thread::spawn(move || child.wait());
        }
        Err(e) => eprintln!("could not open {}: {e}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(safe_name("../../.bashrc"), "bashrc");
        assert_eq!(safe_name("C:\\x\\report.pdf"), "report.pdf");
        assert_eq!(safe_name("photo\u{202e}gpj.exe"), "photogpj.exe");
        assert_eq!(safe_name("  "), "download");
        assert_eq!(safe_name(".."), "download");
        let long = safe_name(&("ż".repeat(300) + ".tar.gz"));
        assert!(long.len() <= 230 && long.ends_with("ż.tar.gz"));
        assert_eq!(split("a.tar.gz"), ("a", ".tar.gz"));
        assert_eq!(split("no extension"), ("no extension", ""));
        assert_eq!(size(999), "999 B");
        assert_eq!(size(1_234_567), "1.2 MB");
        let home = Path::new("/home/u");
        assert_eq!(folder_in("# x\nXDG_DOWNLOAD_DIR=\"$HOME/Pobrane\"\n", home), Some("/home/u/Pobrane".into()));
    }

    #[test]
    fn never_overwrites() {
        let dir = std::env::temp_dir().join(format!("browser-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "old").unwrap();
        let path = free_path(&dir, "a.txt", |_| false);
        assert_eq!(path, dir.join("a (1).txt"));
        std::fs::write(part(&path), "new").unwrap();
        // Someone else takes the name during the download.
        std::fs::write(&path, "other").unwrap();
        let path = finish(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "old");
        assert_eq!(std::fs::read_to_string(dir.join("a (1).txt")).unwrap(), "other");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
