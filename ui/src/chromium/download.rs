//! Chromium's downloads. CEF stops reporting a download once its page is closed, so a closed tab's
//! page lives on, empty and unseen, until its downloads have ended (see `Chromium::send`, `Close`).

use super::{Shared, get};
use crate::downloads::{self, Download, State};
use crate::engine::{Command, Event, ViewId};
use cef::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A download under way.
pub struct Active {
    /// CEF's number for it, which is only unique within a profile.
    item: u32,
    view: ViewId,
    id: u64,
    path: PathBuf,
    control: Option<DownloadItemCallback>,
    told: Instant,
}

wrap_download_handler! {
    pub struct PageDownloads {
        view: ViewId,
        shared: Arc<Shared>,
    }

    impl DownloadHandler {
        fn can_download(&self, _browser: Option<&mut Browser>, _url: Option<&CefString>, _request_method: Option<&CefString>) -> ::std::os::raw::c_int {
            1
        }

        fn on_before_download(
            &self,
            browser: Option<&mut Browser>,
            item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> ::std::os::raw::c_int {
            let (Some(item), Some(callback)) = (item, callback) else { return 0 };
            // An extension being installed: Chromium's own installer takes it from here.
            let mime = CefString::from(&item.mime_type()).to_string();
            if mime == "application/x-chrome-extension" || CefString::from(&item.original_url()).to_string().contains("/service/update2/crx") {
                return 0;
            }
            // Chromium tries a lost connection again by itself: the same download goes on.
            let again = self.shared.downloads.lock().unwrap().iter().find(|a| a.item == item.id() && a.view == self.view).map(|a| a.path.clone());
            if let Some(path) = again {
                callback.cont(Some(&downloads::part(&path).to_string_lossy().as_ref().into()), 0);
                return 1;
            }
            let name = downloads::safe_name(&suggested_name.map(|n| n.to_string()).unwrap_or_default());
            let folder = downloads::folder();
            let (id, path) = {
                let mut active = self.shared.downloads.lock().unwrap();
                let path = downloads::free_path(&folder, &name, |p| active.iter().any(|a| a.path == p));
                let id = self.shared.next_download.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                active.push(Active { item: item.id(), view: self.view, id, path: path.clone(), control: None, told: Instant::now() });
                (id, path)
            };
            let total = u64::try_from(item.total_bytes()).ok().filter(|t| *t > 0);
            let state = match std::fs::create_dir_all(&folder) {
                Ok(()) => {
                    callback.cont(Some(&downloads::part(&path).to_string_lossy().as_ref().into()), 0);
                    State::Running
                }
                Err(_) => {
                    self.shared.downloads.lock().unwrap().retain(|a| a.id != id);
                    State::Failed("the download folder cannot be created".into())
                }
            };
            self.shared.send(self.view, Event::Download(Download { id, path, received: 0, total, state }));
            self.shared.still_here(self.view, browser.map(|b| b.clone()));
            1
        }

        fn on_download_updated(&self, _browser: Option<&mut Browser>, item: Option<&mut DownloadItem>, callback: Option<&mut DownloadItemCallback>) {
            let Some(item) = item else { return };
            let state = if item.is_complete() == 1 {
                State::Done
            } else if item.is_canceled() == 1 {
                State::Cancelled
            } else if item.is_interrupted() == 1 {
                State::Failed(reason(item.interrupt_reason()).into())
            } else {
                State::Running
            };
            let received = item.received_bytes().max(0) as u64;
            let total = u64::try_from(item.total_bytes()).ok().filter(|t| *t > 0);
            let mut active = self.shared.downloads.lock().unwrap();
            let Some(i) = active.iter().position(|a| a.item == item.id() && a.view == self.view) else { return };
            if state == State::Running {
                let a = &mut active[i];
                a.control = callback.map(|c| c.clone());
                // Each message costs the UI a redraw.
                if a.told.elapsed() > Duration::from_millis(200) {
                    a.told = Instant::now();
                    let event = Event::Download(Download { id: a.id, path: a.path.clone(), received, total, state });
                    drop(active);
                    self.shared.send(self.view, event);
                }
                return;
            }
            let a = active.remove(i);
            let last = !active.iter().any(|a| a.view == self.view);
            drop(active);
            let (path, state) = match state {
                State::Done => match downloads::finish(&a.path) {
                    Ok(path) => (path, State::Done),
                    Err(_) => (a.path, State::Failed("the file cannot be saved".into())),
                },
                state => {
                    let _ = std::fs::remove_file(downloads::part(&a.path));
                    (a.path, state)
                }
            };
            self.shared.send(self.view, Event::Download(Download { id: a.id, path, received, total, state }));
            let closing = self.shared.views.lock().unwrap().get(&self.view).is_some_and(|v| v.closing);
            if last && closing && let Some(c) = get() {
                c.send(self.view, Command::Close);
            }
        }
    }
}

impl Shared {
    /// What should have become a page did not (a download took its place, or it never came): the tab
    /// still shows what it did before, or nothing if it was opened just for this.
    pub fn still_here(&self, id: ViewId, browser: Option<Browser>) {
        let mut views = self.views.lock().unwrap();
        let Some(view) = views.get_mut(&id).filter(|v| !v.closing) else { return };
        if !view.shown {
            return self.send(id, Event::NothingToShow);
        }
        let Some(entry) = browser.and_then(|b| b.host()).and_then(|h| h.visible_navigation_entry()) else { return };
        view.page = CefString::from(&entry.url()).to_string();
        self.send(id, Event::Url(view.page.clone()));
        self.send(id, Event::Title(CefString::from(&entry.title()).to_string()));
    }

    pub fn downloading(&self, view: ViewId) -> bool {
        self.downloads.lock().unwrap().iter().any(|a| a.view == view)
    }

    pub fn cancel_download(&self, id: u64) {
        let control = self.downloads.lock().unwrap().iter().find(|a| a.id == id).and_then(|a| a.control.clone());
        if let Some(control) = control {
            control.cancel();
        }
    }

    /// After CEF has shut down: nothing half done stays behind.
    pub fn drop_downloads(&self) {
        for a in self.downloads.lock().unwrap().drain(..) {
            let _ = std::fs::remove_file(downloads::part(&a.path));
        }
    }
}

fn reason(r: DownloadInterruptReason) -> &'static str {
    use DownloadInterruptReason as R;
    match r {
        R::FILE_NO_SPACE => "the disk is full",
        R::FILE_ACCESS_DENIED => "no permission to write to the download folder",
        R::FILE_TOO_LARGE => "too large for this disk",
        R::NETWORK_FAILED | R::NETWORK_TIMEOUT | R::NETWORK_DISCONNECTED | R::NETWORK_SERVER_DOWN => "connection lost",
        R::SERVER_BAD_CONTENT => "not found on the server",
        R::SERVER_UNAUTHORIZED | R::SERVER_FORBIDDEN => "the server refused",
        _ => "the download was interrupted",
    }
}
