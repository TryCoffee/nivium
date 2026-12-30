//! Chromium as a program of its own, beside the browser (Linux only: elsewhere it is part of the browser's process). It is made
//! of the browser's own files: `ui/src/chromium/far.rs` tells how the two work together.

#[cfg(target_os = "linux")]
#[path = "../../ui/src/blocker.rs"]
#[allow(dead_code)]
mod blocker;
#[cfg(target_os = "linux")]
#[path = "../../ui/src/certificate.rs"]
#[allow(dead_code)]
mod certificate;
#[cfg(target_os = "linux")]
#[path = "../../ui/src/chromium/mod.rs"]
mod chromium;
#[cfg(target_os = "linux")]
#[path = "../../ui/src/downloads.rs"]
#[allow(dead_code)]
mod downloads;
#[cfg(target_os = "linux")]
#[path = "../../ui/src/engine.rs"]
#[allow(dead_code)]
mod engine;
#[cfg(target_os = "linux")]
#[path = "../../ui/src/http.rs"]
mod http;
#[cfg(target_os = "linux")]
#[path = "../../ui/src/pages.rs"]
mod pages;
#[cfg(target_os = "linux")]
#[path = "../../ui/src/parts.rs"]
#[allow(dead_code)]
mod parts;
#[cfg(target_os = "linux")]
#[path = "../../ui/src/pick.rs"]
mod pick;
#[cfg(target_os = "linux")]
#[path = "../../ui/src/profile.rs"]
#[allow(dead_code)]
mod profile;
#[cfg(target_os = "linux")]
#[path = "../../ui/src/site.rs"]
mod site;

#[cfg(target_os = "linux")]
use site as address;

#[cfg(target_os = "linux")]
#[path = "../protocol.rs"]
#[allow(dead_code)]
pub mod protocol;
#[cfg(target_os = "linux")]
mod remote {
    pub use super::protocol;
}

/// As in the browser: its folders have this name.
#[cfg(target_os = "linux")]
const ID: &str = "browser";

#[cfg(target_os = "linux")]
fn main() {
    // CEF runs its helper processes (renderer, GPU, ...) from this same binary.
    if let Some(code) = chromium::subprocess() {
        std::process::exit(code);
    }
    if let Err(e) = chromium::far::run() {
        eprintln!("Chromium: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}
