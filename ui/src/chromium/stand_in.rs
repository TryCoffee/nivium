//! What a page gets in place of something that was blocked (`Verdict::StandIn`): served here, as if its server had sent it.

use super::*;
use base64::Engine as _;

/// Of a "data:mime;base64,..." address: the kind and the contents.
fn read(address: &str) -> Option<(String, Vec<u8>)> {
    let (mime, contents) = address.strip_prefix("data:")?.split_once(";base64,")?;
    Some((mime.to_owned(), base64::engine::general_purpose::STANDARD.decode(contents).ok()?))
}

/// `origin`: who asks. `None`: there is nothing of the kind; the request then fails.
pub fn serve(address: &str, origin: &str) -> Option<ResourceHandler> {
    let (mime, contents) = read(address)?;
    Some(StandIn::new(mime, contents.into(), origin.to_owned(), Arc::default()))
}

wrap_resource_handler! {
    struct StandIn {
        mime: String,
        contents: Arc<[u8]>,
        origin: String,
        sent: Arc<Mutex<usize>>,
    }

    impl ResourceHandler {
        fn open(&self, _request: Option<&mut Request>, handle_request: Option<&mut ::std::os::raw::c_int>, _callback: Option<&mut Callback>) -> ::std::os::raw::c_int {
            if let Some(at_once) = handle_request {
                *at_once = 1;
            }
            1
        }

        fn response_headers(&self, response: Option<&mut Response>, response_length: Option<&mut i64>, _redirect_url: Option<&mut CefString>) {
            if let Some(response) = response {
                response.set_status(200);
                response.set_status_text(Some(&"OK".into()));
                response.set_mime_type(Some(&self.mime.as_str().into()));
                // The page may read it, wherever it seems to come from.
                let origin = if self.origin.is_empty() { "*" } else { &self.origin };
                for (name, value) in [("Access-Control-Allow-Origin", origin), ("Access-Control-Allow-Credentials", "true"), ("Cross-Origin-Resource-Policy", "cross-origin")] {
                    response.set_header_by_name(Some(&name.into()), Some(&value.into()), 1);
                }
            }
            if let Some(length) = response_length {
                *length = self.contents.len() as i64;
            }
        }

        fn read(&self, data_out: *mut u8, bytes_to_read: ::std::os::raw::c_int, bytes_read: Option<&mut ::std::os::raw::c_int>, _callback: Option<&mut ResourceReadCallback>) -> ::std::os::raw::c_int {
            let mut sent = self.sent.lock().unwrap();
            let left = &self.contents[*sent..];
            let now = left.len().min(bytes_to_read.max(0) as usize);
            // SAFETY: CEF has room for `bytes_to_read` there.
            unsafe { std::ptr::copy_nonoverlapping(left.as_ptr(), data_out, now) };
            *sent += now;
            if let Some(read) = bytes_read {
                *read = now as i32;
            }
            // 0: that was all.
            (now > 0).into()
        }

        fn skip(&self, bytes_to_skip: i64, bytes_skipped: Option<&mut i64>, _callback: Option<&mut ResourceSkipCallback>) -> ::std::os::raw::c_int {
            let mut sent = self.sent.lock().unwrap();
            let now = (self.contents.len() - *sent).min(bytes_to_skip.max(0) as usize);
            *sent += now;
            if let Some(skipped) = bytes_skipped {
                *skipped = now as i64;
            }
            (now > 0).into()
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_what_the_rules_give() {
        assert_eq!(super::read("data:application/javascript;base64,MQ=="), Some(("application/javascript".into(), b"1".to_vec())));
        assert_eq!(super::read("data:text/plain;base64,"), Some(("text/plain".into(), vec![])));
        assert_eq!(super::read("https://a.test/"), None);
    }
}
