//! Locks this process into the files it needs. Servo runs pages in it without a sandbox of its own:
//! whoever breaks out of a page must not get at the user's files, nor reach other programs through
//! the desktop's message bus. (The kernel's Landlock; older kernels enforce what they know.)

use landlock::{
    ABI, Access, AccessFs, BitFlags, CompatLevel, Compatible, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreatedAttr,
    RulesetStatus, Scope,
};
use std::path::{Path, PathBuf};

const KNOWN: ABI = ABI::V9;

/// `own`: folders it may write to; `read`: others it may only read. Must come before any thread:
/// it binds the calling one and those that come from it.
pub fn confine(own: &[&Path], read: &[&Path]) -> Result<(), String> {
    let reading = AccessFs::from_read(KNOWN) & !BitFlags::from(AccessFs::ResolveUnix);
    let writing = AccessFs::from_all(KNOWN) & !(AccessFs::Execute | AccessFs::ResolveUnix);
    let home = std::env::home_dir().unwrap_or_default();
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_default();

    let mut rules: Vec<(PathBuf, BitFlags<AccessFs>)> = vec![];
    for system in ["/usr", "/etc", "/opt", "/bin", "/lib", "/lib64", "/proc", "/sys", "/var/lib", "/var/cache/fontconfig", "/run/opengl-driver"] {
        rules.push((system.into(), reading));
    }
    // Fonts of the user's own.
    for fonts in [".local/share/fonts", ".fonts", ".config/fontconfig", ".cache/fontconfig"] {
        rules.push((home.join(fonts), reading));
    }
    // The GPU, random numbers, shared memory.
    rules.push(("/dev".into(), writing));
    rules.extend(own.iter().map(|p| (p.to_path_buf(), writing)));
    rules.extend(read.iter().map(|p| (p.to_path_buf(), reading)));
    // The programs it may talk to: the browser's compositor, sound, name lookups. Not D-Bus.
    let compositor = std::env::var_os("WAYLAND_DISPLAY").map(|d| runtime.join(d));
    for socket in compositor.into_iter().chain([runtime.join("pipewire-0"), runtime.join("pulse"), "/run/systemd/resolve".into(), "/run/nscd".into()]) {
        rules.push((socket, AccessFs::ResolveUnix | AccessFs::ReadFile | AccessFs::WriteFile | AccessFs::ReadDir));
    }

    let locked = (|| {
        let mut ruleset = Ruleset::default()
            .set_compatibility(CompatLevel::BestEffort)
            .handle_access(AccessFs::from_all(KNOWN))?
            .scope(Scope::AbstractUnixSocket | Scope::Signal)?
            .create()?;
        for (path, access) in rules {
            // What is not there cannot be opened either.
            let Ok(fd) = PathFd::new(&path) else { continue };
            let access = if path.is_dir() { access } else { access & AccessFs::from_file(KNOWN) };
            ruleset = ruleset.add_rule(PathBeneath::new(fd, access))?;
        }
        ruleset.restrict_self()
    })()
    .map_err(|e| e.to_string())?;
    match locked.ruleset {
        RulesetStatus::NotEnforced => Err("this kernel has no Landlock".into()),
        _ => Ok(()),
    }
}
