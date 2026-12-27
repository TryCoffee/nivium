//! The browser is started again while it runs (Linux): the second one hands its address to the first and ends. Chromium
//! has a way for that, but it may not be running (`chromium/life.rs`), and starting it only to ask takes much longer.

use serde_json as json;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// In the folder of the browser's data, next to its lock.
const NAME: &str = "again";
/// More than any address has.
const MOST: u64 = 4 << 20;
const PATIENCE: Option<Duration> = Some(Duration::from_secs(3));
const TAKEN: u8 = b'+';

/// A socket's path may have 107 bytes, the folder's may have more: by its number the folder's is short.
fn short(folder: &std::fs::File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}/{NAME}", folder.as_raw_fd()))
}

/// Hands it over; an error: nobody has taken it.
pub fn tell(home: &Path, address: Option<&str>) -> io::Result<()> {
    let folder = std::fs::File::open(home)?;
    let mut to = UnixStream::connect(short(&folder))?;
    to.set_read_timeout(PATIENCE)?;
    to.set_write_timeout(PATIENCE)?;
    to.write_all(&json::to_vec(&address)?)?;
    to.shutdown(std::net::Shutdown::Write)?;
    let mut answer = [0];
    to.read_exact(&mut answer)?;
    if answer == [TAKEN] { Ok(()) } else { Err(io::ErrorKind::InvalidData.into()) }
}

/// Takes what others hand over, for as long as the process lives. Only for the one that holds the folder's lock.
pub fn listen(home: &Path, take: impl Fn(Option<String>) + Send + 'static) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let path = home.join(NAME);
    // Of a browser that ended without removing it, or any before.
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let folder = std::fs::File::open(home)?;
    let listener = UnixListener::bind(short(&folder))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    std::thread::Builder::new().name("again".into()).spawn(move || {
        for mut from in listener.incoming().flatten() {
            let read = || -> io::Result<Option<String>> {
                from.set_read_timeout(PATIENCE)?;
                let mut text = vec![];
                (&from).take(MOST).read_to_end(&mut text)?;
                Ok(json::from_slice(&text)?)
            };
            if let Ok(address) = read() {
                take(address);
                let _ = from.write_all(&[TAKEN]);
            }
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_handed_over() {
        // A path longer than a socket's may be.
        let home = std::env::temp_dir().join(format!("browser-again-{}", std::process::id())).join("x".repeat(120));
        std::fs::create_dir_all(&home).unwrap();
        assert!(tell(&home, None).is_err());
        let (tx, rx) = std::sync::mpsc::channel();
        // What an earlier one has left.
        std::fs::write(home.join(NAME), "").unwrap();
        listen(&home, move |address| tx.send(address).unwrap()).unwrap();
        tell(&home, Some("https://a.example/?q=\"1\"\n")).unwrap();
        tell(&home, None).unwrap();
        assert_eq!([rx.recv().unwrap(), rx.recv().unwrap()], [Some("https://a.example/?q=\"1\"\n".into()), None]);
        // Somebody who says nothing sensible does not stop it.
        let folder = std::fs::File::open(&home).unwrap();
        UnixStream::connect(short(&folder)).unwrap().write_all(b"{").unwrap();
        tell(&home, Some("b")).unwrap();
        assert_eq!(rx.recv().unwrap().as_deref(), Some("b"));
        std::fs::remove_dir_all(home.parent().unwrap()).unwrap();
    }
}
