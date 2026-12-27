//! Downloads too big for memory, over Chromium's network stack and without cookies: in parts, as they come.

use super::*;
use std::sync::mpsc::{Receiver, Sender, channel};

pub enum Part {
    /// How much of it there is, of how much in all (0 where the server does not say).
    Progress(u64, u64),
    Bytes(Vec<u8>),
    /// The end: whether all of it came.
    End(bool),
}

/// Whoever wants no more of it lets go of the receiver, and the download stops.
pub fn parts(url: &str) -> Receiver<Part> {
    let (give, take) = channel();
    let url = url.to_owned();
    need();
    on_ui(move || {
        if ENDING.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let Some(mut request) = request_create() else { return };
        request.set_url(Some(&url.as_str().into()));
        urlrequest_create(Some(&mut request), Some(&mut Parts::new(give)), None);
    });
    take
}

wrap_urlrequest_client! {
    struct Parts {
        give: Sender<Part>,
    }

    impl UrlrequestClient {
        fn on_download_progress(&self, _request: Option<&mut Urlrequest>, current: i64, total: i64) {
            let _ = self.give.send(Part::Progress(current.max(0) as u64, total.max(0) as u64));
        }

        fn on_download_data(&self, request: Option<&mut Urlrequest>, data: *const u8, data_length: usize) {
            if data.is_null() {
                return;
            }
            // SAFETY: CEF passes a buffer of this length, valid during the call.
            let bytes = unsafe { std::slice::from_raw_parts(data, data_length) }.to_vec();
            if self.give.send(Part::Bytes(bytes)).is_err()
                && let Some(request) = request
            {
                request.cancel();
            }
        }

        fn on_request_complete(&self, request: Option<&mut Urlrequest>) {
            let all = request.is_some_and(|r| r.request_status() == UrlrequestStatus::SUCCESS && r.response().is_some_and(|r| r.status() == 200));
            let _ = self.give.send(Part::End(all));
        }
    }
}
