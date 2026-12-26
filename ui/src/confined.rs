//! Ladybird's and Gecko's processes have a sandbox each, but the one that drives them can reach all of the
//! user's files. So the browser starts it through itself: it locks itself in first (`confine.rs`), and then
//! becomes the helper.

use crate::confine;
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
    // Its libraries and resources are beside it, or beside its folder of programs.
    let folder = program.parent().and_then(|dir| if dir.ends_with("bin") { dir.parent() } else { Some(dir) });
    let Some(prefix) = folder else { return "the helper is in no folder".into() };
    let downloads = crate::downloads::folder();
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("Ladybird"));
    for folder in [Some(&downloads), runtime.as_ref()].into_iter().flatten() {
        let _ = std::fs::create_dir_all(folder);
    }
    let mut own: Vec<PathBuf> = vec![temp.into(), downloads];
    own.extend((data != "--private").then(|| data.into()));
    own.extend(runtime);
    // Gecko's sandbox sets up users and groups of its own for its pages, by writing to its entries there. Those of
    // programs outside stay closed: Landlock keeps them apart.
    if program.ends_with("browser-gecko") {
        own.push("/proc".into());
    }
    let home = std::env::home_dir().unwrap_or_default();
    let mut read = vec![PathBuf::from(lists), uploads.into(), prefix.into(), home.join(".config/user-dirs.dirs")];
    // The graphics process stops if it cannot read the user's Vulkan add-on lists (Steam puts some there).
    read.extend([("XDG_DATA_HOME", ".local/share"), ("XDG_CONFIG_HOME", ".config")].map(|(variable, usual)| {
        std::env::var_os(variable).map(PathBuf::from).unwrap_or_else(|| home.join(usual)).join("vulkan")
    }));
    read.extend(std::env::var_os(crate::remote::WIDEVINE).map(PathBuf::from));
    let own: Vec<_> = own.iter().map(PathBuf::as_path).collect();
    let read: Vec<_> = read.iter().map(PathBuf::as_path).collect();
    if let Err(e) = confine::confine(&own, &read) {
        return format!("cannot be confined: {e}");
    }
    std::process::Command::new(&program).args(&args[1..]).exec().to_string()
}
