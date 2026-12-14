//! Being the desktop's default browser: an application entry (freedesktop .desktop file) for this
//! program, and the desktop told to use it for web addresses.

const NAME: &str = "browser.desktop";

pub fn make_default() -> Result<(), String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let data = std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).or_else(|| std::env::home_dir().map(|h| h.join(".local/share"))).ok_or("no home folder")?;
    let folder = data.join("applications");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName={}\nGenericName=Web Browser\nComment=Browse the web\nExec=\"{}\" %u\nIcon=web-browser\nTerminal=false\nCategories=Network;WebBrowser;\nMimeType=text/html;application/xhtml+xml;x-scheme-handler/http;x-scheme-handler/https;\nStartupWMClass={}\n",
        crate::NAME,
        program.display(),
        crate::NAME.to_lowercase(),
    );
    std::fs::write(folder.join(NAME), entry).map_err(|e| e.to_string())?;
    // Our own children must not keep Chromium's files.
    let run = |args: &[&str]| -> Result<(), String> {
        let status = crate::downloads::program(args[0]).args(&args[1..]).status().map_err(|e| format!("{}: {e}", args[0]))?;
        if status.success() { Ok(()) } else { Err(format!("{} failed", args[0])) }
    };
    let _ = run(&["update-desktop-database", &folder.to_string_lossy()]);
    run(&["xdg-settings", "set", "default-web-browser", NAME])
}
