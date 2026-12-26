//! Chromium's DevTools protocol, for the few things CEF has no call for: pressing an extension's
//! button. It runs over a pair of sockets whose ends are all in this process: no port, nothing that
//! another program could connect to.

use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::{fd::AsRawFd, unix::net::UnixStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::Duration;

#[cfg(windows)]
type UnixStream = std::fs::File;

struct Line {
    to: Mutex<UnixStream>,
    /// Calls that wait for their answer.
    waiting: Mutex<HashMap<u64, mpsc::Sender<Value>>>,
    /// Tabs (their session) and the page target in each, as Chromium reports them.
    pages: Mutex<HashMap<String, String>>,
}

static LINE: OnceLock<Line> = OnceLock::new();

#[cfg(windows)]
static ENDS: OnceLock<String> = OnceLock::new();

/// The numbers of Chromium's two ends, as its switch wants them.
#[cfg(windows)]
pub fn ends() -> String {
    ENDS.get().cloned().unwrap_or_default()
}

/// First thing in the browser process.
#[cfg(windows)]
pub fn prepare() -> std::io::Result<()> {
    use std::os::windows::io::{FromRawHandle, IntoRawHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Pipes::CreatePipe;
    // A pipe: where one reads, and where one writes. Not for our child processes.
    let pipe = || -> std::io::Result<(std::fs::File, std::fs::File)> {
        let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
        // SAFETY: two places for the answer, which are ours from then on.
        unsafe {
            CreatePipe(&mut read, &mut write, None, 0)?;
            Ok((std::fs::File::from_raw_handle(read.0), std::fs::File::from_raw_handle(write.0)))
        }
    };
    let ((reads, to), (from, writes)) = (pipe()?, pipe()?);
    let _ = ENDS.set(format!("{},{}", reads.into_raw_handle() as usize, writes.into_raw_handle() as usize));
    let _ = LINE.set(Line { to: Mutex::new(to), waiting: Default::default(), pages: Default::default() });
    std::thread::Builder::new().name("devtools".into()).spawn(move || listen(from))?;
    Ok(())
}

/// First thing in the browser process: Chromium expects its ends at these two numbers, which
/// anything else opened could take. The other ends stay with us.
#[cfg(unix)]
pub fn prepare() -> std::io::Result<()> {
    let (to, reads) = UnixStream::pair()?;
    let (from, writes) = UnixStream::pair()?;
    // Out of the way first: one of ours may sit on 3 or 4 itself, and would close that later.
    let keep = |s: UnixStream| -> std::io::Result<UnixStream> {
        // SAFETY: a fresh descriptor of our own, above the two numbers.
        let fd = unsafe { libc::fcntl(s.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 10) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(unsafe { std::os::fd::FromRawFd::from_raw_fd(fd) })
    };
    let (to, from, reads, writes) = (keep(to)?, keep(from)?, keep(reads)?, keep(writes)?);
    for (end, number) in [(reads, 3), (writes, 4)] {
        // What the program that started us left there moves elsewhere, open as it was: an AppImage's
        // runtime watches one of its own, and unmounts the AppImage (all our files) once it is closed.
        // SAFETY: only descriptors numbers 3 and 4, and only to a free number above them.
        let flags = unsafe { libc::fcntl(number, libc::F_GETFD) };
        if flags >= 0 {
            let cmd = if flags & libc::FD_CLOEXEC != 0 { libc::F_DUPFD_CLOEXEC } else { libc::F_DUPFD };
            if unsafe { libc::fcntl(number, cmd, 10) } < 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        // SAFETY: the number is free to take now. Not for our child processes.
        #[cfg(target_os = "linux")]
        let failed = unsafe { libc::dup3(end.as_raw_fd(), number, libc::O_CLOEXEC) } < 0;
        #[cfg(target_os = "macos")]
        let failed = unsafe { libc::dup2(end.as_raw_fd(), number) < 0 || libc::fcntl(number, libc::F_SETFD, libc::FD_CLOEXEC) < 0 };
        if failed {
            return Err(std::io::Error::last_os_error());
        }
    }
    let _ = LINE.set(Line { to: Mutex::new(to), waiting: Default::default(), pages: Default::default() });
    std::thread::Builder::new().name("devtools".into()).spawn(move || listen(from))?;
    Ok(())
}

/// Whether Chromium is to use the sockets.
pub fn ready() -> bool {
    LINE.get().is_some()
}

fn listen(mut from: UnixStream) {
    let line = LINE.wait();
    let (mut buffer, mut chunk) = (vec![], [0; 16384]);
    while let Ok(n @ 1..) = from.read(&mut chunk) {
        buffer.extend_from_slice(&chunk[..n]);
        while let Some(end) = buffer.iter().position(|b| *b == 0) {
            let message: Vec<u8> = buffer.drain(..=end).collect();
            let Ok(message) = serde_json::from_slice::<Value>(&message[..end]) else { continue };
            if let Some(id) = message["id"].as_u64() {
                if let Some(answer) = line.waiting.lock().unwrap().remove(&id) {
                    let _ = answer.send(message);
                }
            } else if message["method"] == "Target.attachedToTarget"
                && let (Some(tab), Some(page)) = (message["sessionId"].as_str(), message["params"]["targetInfo"]["targetId"].as_str())
            {
                line.pages.lock().unwrap().insert(tab.to_owned(), page.to_owned());
            }
        }
    }
}

/// Waits for the answer: not on a thread that Chromium or the UI needs.
fn call(session: Option<&str>, method: &str, params: Value) -> Result<Value, String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let line = LINE.get().ok_or("not connected")?;
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = mpsc::channel();
    line.waiting.lock().unwrap().insert(id, tx);
    let mut message = json!({ "id": id, "method": method, "params": params });
    if let Some(session) = session {
        message["sessionId"] = session.into();
    }
    let mut bytes = message.to_string().into_bytes();
    bytes.push(0);
    line.to.lock().unwrap().write_all(&bytes).map_err(|e| e.to_string())?;
    let mut answer = rx.recv_timeout(Duration::from_secs(5)).map_err(|_| {
        line.waiting.lock().unwrap().remove(&id);
        format!("{method}: no answer")
    })?;
    match answer["error"]["message"].as_str() {
        Some(e) => Err(format!("{method}: {e}")),
        None => Ok(answer["result"].take()),
    }
}

/// Presses an extension's button, as if it stood next to this page. `page`: its DevTools id.
pub fn press(extension: &str, page: &str, url: &str) -> Result<(), String> {
    let tab = tab_of(page, url)?;
    call(None, "Extensions.triggerAction", json!({ "id": extension, "targetId": tab })).map(|_| ())
}

/// The tab a page is in, which is something of its own to DevTools.
fn tab_of(page: &str, url: &str) -> Result<String, String> {
    let tabs = call(None, "Target.getTargets", json!({ "filter": [{ "type": "tab" }] }))?;
    let mut tabs: Vec<&Value> = tabs["targetInfos"].as_array().map(|t| t.iter().collect()).unwrap_or_default();
    // Nearly always this leaves one.
    if tabs.iter().any(|t| t["url"] == url) {
        tabs.retain(|t| t["url"] == url);
    }
    let ids: Vec<String> = tabs.iter().filter_map(|t| t["targetId"].as_str().map(str::to_owned)).collect();
    if let [only] = &ids[..] {
        return Ok(only.clone());
    }
    for id in ids {
        let attached = call(None, "Target.attachToTarget", json!({ "targetId": id, "flatten": true }))?;
        let Some(session) = attached["sessionId"].as_str() else { continue };
        call(Some(session), "Target.setAutoAttach", json!({ "autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true }))?;
        let found = LINE.get().and_then(|l| l.pages.lock().unwrap().remove(session)).is_some_and(|p| p == page);
        let _ = call(None, "Target.detachFromTarget", json!({ "sessionId": session }));
        if found {
            return Ok(id);
        }
    }
    Err("the page's tab was not found".into())
}
