//! As `confine.rs`, with the system's own sandbox: pages run in this process, and whoever breaks out of one must not
//! get at the user's files.

use std::ffi::{CStr, CString, c_char, c_int};
use std::path::Path;

unsafe extern "C" {
    fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
}

/// `own`: folders it may write to; `read`: others it may only read.
pub fn confine(own: &[&Path], read: &[&Path]) -> Result<(), String> {
    // Paths as the system has them: /var is a link to /private/var.
    let quoted = |path: &Path| {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        format!("(subpath \"{}\")", path.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\""))
    };
    let all = |paths: &[&Path]| paths.iter().map(|p| quoted(p)).collect::<Vec<_>>().join(" ");
    let home = std::env::home_dir().unwrap_or_default();
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    // The whole app it lies in.
    let app = program.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).unwrap_or(program.parent().unwrap_or(&program));
    let fonts = home.join("Library/Fonts");
    // Compiled shaders and the like: the system's folders for this user.
    let scratch = "(subpath \"/private/var/folders\") (subpath \"/dev\")";
    let profile = format!(
        "(version 1)(allow default)\
         (deny file-write*)(allow file-write* {scratch} {own})\
         (deny file-read-data {home} (subpath \"/Volumes\"))(allow file-read-data {app} {own} {read})\
         (deny process-exec*)(deny appleevent-send)(deny mach-lookup (global-name \"com.apple.pasteboard.1\"))",
        own = all(own),
        home = quoted(&home),
        app = all(&[app, &fonts]),
        read = all(read),
    );
    let profile = CString::new(profile).map_err(|e| e.to_string())?;
    let mut error = std::ptr::null_mut();
    // SAFETY: a string that lives through the call, and a place for the error's.
    if unsafe { sandbox_init(profile.as_ptr(), 0, &mut error) } == 0 {
        return Ok(());
    }
    // SAFETY: set by the call that failed.
    Err(if error.is_null() { "the system's sandbox refused".into() } else { unsafe { CStr::from_ptr(error) }.to_string_lossy().into_owned() })
}
