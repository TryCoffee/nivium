//! Links that are for other programs (`mailto:`, `tel:`, a meeting's). The engines only say what a page wants
//! (`Event::Outside`); the user is asked each time, and the browser starts the program.

/// Never for other programs: the browser's and the engines' own, and those that would open a file of the user's.
const OURS: [&str; 23] = [
    "http", "https", "ws", "wss", "ftp", "file", "data", "blob", "javascript", "about", "view-source", "chrome", "resource", "moz-extension",
    "chrome-extension", "chrome-untrusted", "chrome-search", "chrome-error", "devtools", "filesystem", "jar", "moz-icon", "browser",
];

static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A number for a question of the browser's own, which no engine gives to one of its.
pub fn number() -> u64 {
    u64::MAX - NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The kind of link this is ("mailto"), if it may go to another program.
pub fn scheme(url: &str) -> Option<String> {
    let scheme = url::Url::parse(url).ok()?.scheme().to_owned();
    (!OURS.contains(&scheme.as_str())).then_some(scheme)
}

/// What to ask before the link is opened: the title, and the button for it; without that, nothing here opens it.
/// Takes a moment: the desktop is asked for the program.
pub fn question(site: &str, scheme: &str) -> (String, Option<&'static str>) {
    let site = if site.is_empty() { "This page" } else { site };
    match program(scheme) {
        Some(name) => (format!("{site} wants to open {name}"), Some("Open")),
        None => (format!("No program on this computer opens \"{scheme}:\" links"), None),
    }
}

#[cfg(target_os = "linux")]
fn program(scheme: &str) -> Option<String> {
    let said = crate::downloads::program("xdg-mime").args(["query", "default", &format!("x-scheme-handler/{scheme}")]).output().ok()?;
    let entry = String::from_utf8(said.stdout).ok()?;
    let entry = entry.trim();
    if entry.is_empty() {
        return None;
    }
    Some(crate::desktop_file::name(entry).unwrap_or_else(|| "another program".into()))
}

/// The system says so itself if there is none.
#[cfg(not(target_os = "linux"))]
fn program(_: &str) -> Option<String> {
    Some("another program".into())
}

#[cfg(test)]
mod tests {
    use super::scheme;

    #[test]
    fn only_links_for_other_programs() {
        assert_eq!(scheme("mailto:ada@example.org").as_deref(), Some("mailto"));
        assert_eq!(scheme("ZoomMtg://zoom.example/join").as_deref(), Some("zoommtg"));
        for not in ["file:///etc/passwd", "javascript:alert(1)", "https://example.org", "--help", "browser://settings", ""] {
            assert_eq!(scheme(not), None, "{not}");
        }
    }
}
