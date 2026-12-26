//! Being the desktop's default browser: an application entry (freedesktop .desktop file) for this
//! program, and the desktop told to use it for web addresses.

use std::path::PathBuf;

/// What the desktop knows the browser by: its windows' app id and the name of its entry, which the packages
/// install.
pub const APP_ID: &str = "org.nivium.Nivium";

/// Written into an entry of our own, so that it can be told from one the user wrote.
const OURS: &str = "X-Nivium-Written=true";

fn entry_name() -> String {
    format!("{APP_ID}.desktop")
}

fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::home_dir().map(|h| h.join(".local/share")))
}

/// Where an entry of this name may be, apart from the user's own.
fn places(entry: &str) -> Vec<PathBuf> {
    let dirs = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.split(':').map(|d| PathBuf::from(d).join("applications").join(entry)).collect()
}

/// The entry a package installed, if one did.
fn installed() -> Option<PathBuf> {
    places(&entry_name()).into_iter().find(|p| p.is_file())
}

/// What the program of this entry ("thunderbird.desktop") calls itself.
pub fn name(entry: &str) -> Option<String> {
    let own = data_home().map(|d| d.join("applications").join(entry));
    let text = own.into_iter().chain(places(entry)).find_map(|p| std::fs::read_to_string(p).ok())?;
    let first = text.split("\n[").next()?;
    first.lines().find_map(|l| l.strip_prefix("Name=")).map(|n| n.trim().chars().take(60).collect())
}

pub fn make_default() -> Result<(), String> {
    let folder = data_home().ok_or("no home folder")?.join("applications");
    let own = folder.join(entry_name());
    let written = std::fs::read_to_string(&own).is_ok_and(|e| e.lines().any(|l| l == OURS));
    if installed().is_some() {
        // A package's entry: ours from before it was installed would hide it.
        if written {
            std::fs::remove_file(&own).map_err(|e| e.to_string())?;
        }
    } else {
        // An AppImage is started by its file, not by the program inside it, which is mounted anew each time.
        let program = crate::updates::appimage().map_or_else(std::env::current_exe, Ok).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        // The installer's (website/install.sh), for this very file: it has our icon.
        let start = format!("Exec=\"{}\" %u", program.display());
        let there = written && std::fs::read_to_string(&own).is_ok_and(|e| e.lines().any(|l| l == start) && e.lines().any(|l| l == format!("Icon={APP_ID}")));
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName={}\nGenericName=Web Browser\nComment=Browse the web\nExec=\"{}\" %u\nIcon=web-browser\nTerminal=false\nCategories=Network;WebBrowser;\nMimeType=text/html;application/xhtml+xml;x-scheme-handler/http;x-scheme-handler/https;\nStartupWMClass={APP_ID}\n{OURS}\n",
            crate::NAME,
            program.display(),
        );
        if !there {
            std::fs::write(&own, entry).map_err(|e| e.to_string())?;
        }
    }
    // Our own children must not keep Chromium's files.
    let run = |args: &[&str]| -> Result<(), String> {
        let status = crate::downloads::program(args[0]).args(&args[1..]).status().map_err(|e| format!("{}: {e}", args[0]))?;
        if status.success() { Ok(()) } else { Err(format!("{} failed", args[0])) }
    };
    let _ = run(&["update-desktop-database", &folder.to_string_lossy()]);
    run(&["xdg-settings", "set", "default-web-browser", &entry_name()])
}
