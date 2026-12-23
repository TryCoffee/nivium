//! Ladybird's processes have a sandbox each, but the one that drives them can reach all of the user's
//! files. So the browser starts it through itself: it locks itself in first, as Servo does, and then
//! becomes the helper.

#[path = "../../engines/servo/src/confine.rs"]
mod confine;

use std::ffi::OsString;
use std::path::PathBuf;
use std::os::unix::process::CommandExt;

pub const FLAG: &str = "--confined";

/// `args`: what follows [`FLAG`]: the helper, then its own arguments (`remote.rs`). Returns only if
/// that could not be done.
pub fn run(args: Vec<OsString>) -> String {
    let [program, data, lists, temp, uploads] = &args[..] else { return "not for use by hand".into() };
    let program = match std::fs::canonicalize(program) {
        Ok(program) => program,
        Err(e) => return e.to_string(),
    };
    // Its libraries and resources are beside its folder of programs.
    let Some(prefix) = program.parent().and_then(|bin| bin.parent()) else { return "the helper is in no folder".into() };
    let downloads = crate::downloads::folder();
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("Ladybird"));
    for folder in [Some(&downloads), runtime.as_ref()].into_iter().flatten() {
        let _ = std::fs::create_dir_all(folder);
    }
    let mut own: Vec<PathBuf> = vec![temp.into(), downloads];
    own.extend((data != "--private").then(|| data.into()));
    own.extend(runtime);
    let user_dirs = std::env::home_dir().unwrap_or_default().join(".config/user-dirs.dirs");
    let read = [PathBuf::from(lists), uploads.into(), prefix.into(), user_dirs];
    let own: Vec<_> = own.iter().map(PathBuf::as_path).collect();
    let read: Vec<_> = read.iter().map(PathBuf::as_path).collect();
    if let Err(e) = confine::confine(&own, &read) {
        return format!("cannot be confined: {e}");
    }
    std::process::Command::new(&program).args(&args[1..]).exec().to_string()
}
