//! Where Chromium cannot show pages yet (macOS): what the rest of the browser asks of `chromium`,
//! with no engine behind it, so that the window and everything in it can be built and used.

use crate::engine::{Command, Event, ViewId};
use iced::futures::channel::mpsc;
use std::path::PathBuf;

pub mod label {
    use crate::engine::ViewId;
    pub static DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    pub fn hover(_: ViewId, _: String) {}
}

pub mod privacy {
    #[derive(Debug, Clone, PartialEq)]
    pub struct Privacy {
        pub block_cookies: bool,
        pub allowed: Vec<String>,
        pub https_only: bool,
        pub resist_fingerprinting: bool,
        pub fingerprinting_allowed: Vec<String>,
        pub dark: bool,
    }
    pub fn set_search_name(_: String) {}
    pub fn can_resist_fingerprinting() -> bool {
        false
    }
    pub fn allow_plain(_: &str) {}
}

/// Never made: `get` has none.
pub enum Chromium {}

impl Chromium {
    pub fn attach(&self, _: iced::window::Id, _: &dyn iced::window::Window) {
        match *self {}
    }
    pub fn place(&self, _: iced::window::Id, _: i32, _: i32) {
        match *self {}
    }
    pub fn activate(&self, _: iced::window::Id) {
        match *self {}
    }
    pub fn focused(&self, _: iced::window::Id) {
        match *self {}
    }
    pub fn closing(&self) {
        match *self {}
    }
    pub fn blur(&self, _: iced::window::Id, _: Vec<[i32; 4]>) {
        match *self {}
    }
    pub fn beneath(&self, _: iced::window::Id, _: bool) {
        match *self {}
    }
    pub fn detach(&self, _: iced::window::Id) {
        match *self {}
    }
    pub fn cancel_download(&self, _: u64) {
        match *self {}
    }
    pub fn set_events(&self, _: mpsc::UnboundedSender<(ViewId, Event)>) {
        match *self {}
    }
    pub fn socket(&self) -> &str {
        match *self {}
    }
    pub fn forget(&self, _: ViewId) {
        match *self {}
    }
    pub fn compose(&self, _: ViewId, _: &Command) -> bool {
        match *self {}
    }
    pub fn send(&self, _: ViewId, _: Command) {
        match *self {}
    }
    pub fn configure(&self, _: privacy::Privacy) {
        match *self {}
    }
    pub fn who_asks(&self) {
        match *self {}
    }
}

pub fn get() -> Option<&'static Chromium> {
    None
}

pub fn failure() -> Option<&'static str> {
    Some("web pages do not work on macOS yet")
}

pub fn failed(_: String) {}

pub fn subprocess() -> Option<i32> {
    None
}

pub enum Started {
    Here,
    Elsewhere,
}

pub fn start(_clear: bool) -> Result<Started, String> {
    Ok(Started::Here)
}

pub fn shutdown(_clear: bool) {}

pub fn data_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("Library/Application Support").join(crate::ID).join("chromium")
}

pub fn fetch_public(_url: &str) -> Option<Vec<u8>> {
    None
}

pub fn fetch_public_as(_url: &str, _agent: &str) -> Option<Vec<u8>> {
    None
}
