//! Choosing files, in the desktop's own dialog (through the desktop portal). What a page may read or
//! write is exactly what the user picks there.

#[cfg(target_os = "linux")]
use ashpd::desktop::ResponseError;
#[cfg(target_os = "linux")]
use ashpd::desktop::file_chooser::{FileFilter, SelectedFiles};
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Files,
    Folder,
    Save,
}

pub struct Wanted {
    pub kind: Kind,
    /// The dialog's title, if the page names one.
    pub title: String,
    /// A file name to start from (saving).
    pub name: String,
    /// What the page accepts: MIME types ("image/*") and extensions (".pdf"). Only a suggestion: the
    /// user can always switch to all files.
    pub accept: Vec<String>,
    /// How to call those, if known ("Image Files").
    pub label: String,
}

/// The window in use, as other programs may refer to it ("wayland:..."), so that the dialog belongs to it.
static WINDOW: Mutex<Option<String>> = Mutex::new(None);
/// Where the user last picked something.
static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The window in use, for a dialog that belongs to it. Empty: none.
#[cfg(target_os = "linux")]
pub fn window() -> String {
    WINDOW.lock().unwrap().clone().unwrap_or_default()
}

pub fn set_window(handle: Option<String>) {
    *WINDOW.lock().unwrap() = handle;
}

#[cfg(target_os = "macos")]
pub use crate::macos::pick;
#[cfg(windows)]
pub use crate::windows::pick;

/// Shows the dialog; `done` gets what was picked, nothing if it was cancelled, on another thread.
#[cfg(target_os = "linux")]
pub fn pick(wanted: Wanted, done: impl FnOnce(Vec<PathBuf>) + Send + 'static) {
    std::thread::spawn(move || {
        let picked = match iced::futures::executor::block_on(ask(wanted)) {
            Ok(picked) => picked,
            Err(ashpd::Error::Response(ResponseError::Cancelled)) => vec![],
            Err(e) => {
                eprintln!("no file dialog (is xdg-desktop-portal running?): {e}");
                vec![]
            }
        };
        if let Some(folder) = picked.first().and_then(|p| p.parent()) {
            *FOLDER.lock().unwrap() = Some(folder.to_owned());
        }
        done(picked);
    });
}

#[cfg(target_os = "linux")]
async fn ask(wanted: Wanted) -> Result<Vec<PathBuf>, ashpd::Error> {
    let parent = window().parse().ok().map(ashpd::WindowIdentifier::Raw);
    let folder = FOLDER.lock().unwrap().clone().or_else(std::env::home_dir);
    let title = match (wanted.title.as_str(), wanted.kind) {
        ("", Kind::File) => "Choose a file",
        ("", Kind::Files) => "Choose files",
        ("", Kind::Folder) => "Choose a folder",
        ("", Kind::Save) => "Save as",
        (title, _) => title,
    };
    let filters = filters(&wanted);
    let request = if wanted.kind == Kind::Save {
        SelectedFiles::save_file()
            .identifier(parent)
            .title(title)
            .modal(true)
            .current_name(Some(wanted.name.as_str()).filter(|n| !n.is_empty()))
            .current_filter(filters.first().cloned())
            .filters(filters)
            .current_folder::<PathBuf>(folder)?
            .send()
            .await?
    } else {
        SelectedFiles::open_file()
            .identifier(parent)
            .title(title)
            .modal(true)
            .multiple(wanted.kind == Kind::Files)
            .directory(wanted.kind == Kind::Folder)
            .current_filter(filters.first().cloned())
            .filters(filters)
            .current_folder::<PathBuf>(folder)?
            .send()
            .await?
    };
    let files = request.response()?;
    Ok(files.uris().iter().filter_map(|u| url::Url::parse(u.as_str()).ok()?.to_file_path().ok()).collect())
}

#[cfg(target_os = "linux")]
fn filters(wanted: &Wanted) -> Vec<FileFilter> {
    if wanted.accept.is_empty() || wanted.kind == Kind::Folder {
        return vec![];
    }
    let label = if wanted.label.is_empty() { "Supported files" } else { &wanted.label };
    let accepted = wanted.accept.iter().fold(FileFilter::new(label), |f, a| match a.strip_prefix('.') {
        Some(extension) => f.glob(&any_case(extension)),
        None => f.mimetype(a),
    });
    vec![accepted, FileFilter::new("All files").glob("*")]
}

#[cfg(target_os = "linux")]
/// "pdf" -> "*.[pP][dD][fF]": the dialogs' patterns tell upper from lower case.
fn any_case(extension: &str) -> String {
    extension.chars().fold("*.".to_owned(), |mut s, c| {
        if c.is_ascii_alphabetic() {
            s.extend(['[', c.to_ascii_lowercase(), c.to_ascii_uppercase(), ']']);
        } else {
            s.push(c);
        }
        s
    })
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn patterns() {
        assert_eq!(super::any_case("tar.7z"), "*.[tT][aA][rR].7[zZ]");
    }
}
