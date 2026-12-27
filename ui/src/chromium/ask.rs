//! Requests of the browser's own that say more than "get this": for the sync server. Over Chromium's network stack
//! (its proxy, its certificates), without cookies, and never on to another address.

use super::*;
use crate::sync::server::{Answer, Request as Wanted};
use std::sync::mpsc::{RecvTimeoutError, Sender};

/// Those under way: the browser cannot end while Chromium works on them.
static ASKED: Mutex<Vec<(u64, Urlrequest)>> = Mutex::new(vec![]);
static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// More than any part has.
const MOST: usize = 16 << 20;

const CLOSING: &str = "the browser is closing";

wrap_urlrequest_client! {
    struct Asked {
        number: u64,
        body: Arc<Mutex<Vec<u8>>>,
        done: Sender<Result<Answer, String>>,
    }

    impl UrlrequestClient {
        fn on_download_data(&self, _request: Option<&mut Urlrequest>, data: *const u8, data_length: usize) {
            let mut body = self.body.lock().unwrap();
            if !data.is_null() && body.len() + data_length <= MOST {
                // SAFETY: CEF passes a buffer of this length, valid during the call.
                body.extend_from_slice(unsafe { std::slice::from_raw_parts(data, data_length) });
            }
        }

        fn on_request_complete(&self, request: Option<&mut Urlrequest>) {
            let answer = request.map_or(Err("it did not answer".to_owned()), |r| match r.response() {
                Some(response) if r.request_status() == UrlrequestStatus::SUCCESS => Ok(Answer {
                    status: response.status() as u16,
                    etag: CefString::from(&response.header_by_name(Some(&"ETag".into()))).to_string(),
                    body: std::mem::take(&mut *self.body.lock().unwrap()),
                }),
                Some(response) if (300..400).contains(&response.status()) => Err("it sends the browser to another address".into()),
                _ => Err(words(cef::sys::cef_errorcode_t::from(r.request_error()) as i32)),
            });
            let _ = self.done.send(answer);
            ASKED.lock().unwrap().retain(|(n, _)| *n != self.number);
        }
    }
}

/// Chromium's error in words.
fn words(error: i32) -> String {
    match error {
        -3 => "it took too long".into(),
        -7 | -118 => "it does not answer".into(),
        -21 | -106 => "this computer is offline".into(),
        -102 => "nothing answers at this address".into(),
        -105 | -137 => "there is no such address".into(),
        -109 => "there is no way to it from here".into(),
        -299..=-200 => "its certificate is not valid".into(),
        n => format!("error {n}"),
    }
}

/// Asks, and waits for the answer: not on the UI thread.
pub fn ask(wanted: Wanted) -> Result<Answer, String> {
    get().ok_or("Chromium is not available")?;
    // Chromium may be gone already.
    if ENDING.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(CLOSING.into());
    }
    #[cfg(target_os = "linux")]
    if !is_up()
        && let Some(answer) = crate::net::ask(&wanted, 0)
    {
        return answer;
    }
    need();
    let (done, result) = std::sync::mpsc::channel();
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let patience = wanted.patience;
    on_ui(move || {
        if ENDING.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let Some(mut request) = request_create() else { return };
        request.set_url(Some(&wanted.url.as_str().into()));
        request.set_method(Some(&wanted.method.into()));
        use cef::sys::cef_urlrequest_flags_t as F;
        request.set_flags((F::UR_FLAG_SKIP_CACHE.0 | F::UR_FLAG_NO_RETRY_ON_5XX.0 | F::UR_FLAG_STOP_ON_REDIRECT.0) as _);
        for (name, value) in &wanted.headers {
            request.set_header_by_name(Some(&(*name).into()), Some(&value.as_str().into()), 1);
        }
        if !wanted.body.is_empty()
            && let (Some(mut data), Some(mut element)) = (post_data_create(), post_data_element_create())
        {
            element.set_to_bytes(wanted.body.len(), wanted.body.as_ptr());
            data.add_element(Some(&mut element));
            request.set_post_data(Some(&mut data));
        }
        // The answer comes on this thread, later.
        if let Some(asked) = urlrequest_create(Some(&mut request), Some(&mut Asked::new(number, Default::default(), done)), None) {
            ASKED.lock().unwrap().push((number, asked));
        }
    });
    match result.recv_timeout(patience) {
        Ok(answer) => answer,
        Err(RecvTimeoutError::Timeout) => {
            on_ui(move || {
                let late = ASKED.lock().unwrap().iter().find(|(n, _)| *n == number).map(|(_, r)| r.clone());
                late.iter().for_each(Urlrequest::cancel);
            });
            Err("it does not answer".into())
        }
        Err(RecvTimeoutError::Disconnected) => Err(CLOSING.into()),
    }
}

/// The browser ends. On Chromium's UI thread.
pub fn stop() {
    let asked: Vec<_> = ASKED.lock().unwrap().drain(..).collect();
    asked.iter().for_each(|(_, r)| r.cancel());
}
