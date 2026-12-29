//! Requests of the browser's own (filter lists, whether there is an update, that update, the sync server), so that Chromium
//! need not run for them. Linux only. Not through Gecko, which could then tell the browser what it likes. Where the desktop
//! has a proxy, Chromium does it after all: it knows every kind of them.

use crate::http::{Answer, Part, Request};
use std::io::Read;
use std::sync::LazyLock;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig};

/// More than any list, or part of a sync, has.
const MOST: u64 = 64 << 20;

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    // The system's certificates: a sync server at home may have one of its owner's.
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
    // One that says nothing about the computer.
    let config = ureq::Agent::config_builder().tls_config(tls).proxy(None).http_status_as_error(false).user_agent("Mozilla/5.0");
    config.timeout_connect(Some(Duration::from_secs(20))).max_idle_connections(0).build().into()
});

/// `None`: not ours to do. `redirects`: how many times it may be sent on.
pub fn ask(wanted: &Request, redirects: u32) -> Option<Result<Answer, String>> {
    (!proxied(&wanted.url)).then(|| send(wanted, redirects))
}

fn send(wanted: &Request, redirects: u32) -> Result<Answer, String> {
    let mut request = ureq::http::Request::builder().method(wanted.method.as_str()).uri(&wanted.url);
    for (name, value) in &wanted.headers {
        request = request.header(name, value);
    }
    let patience = Some(wanted.patience).filter(|p| !p.is_zero());
    let answer = if wanted.body.is_empty() {
        let request = request.body(()).map_err(|e| e.to_string())?;
        AGENT.run(AGENT.configure_request(request).timeout_global(patience).max_redirects(redirects).max_redirects_will_error(false).build())
    } else {
        let request = request.body(&wanted.body[..]).map_err(|e| e.to_string())?;
        AGENT.run(AGENT.configure_request(request).timeout_global(patience).max_redirects(redirects).max_redirects_will_error(false).build())
    };
    let mut answer = answer.map_err(|e| words(&e))?;
    if answer.status().is_redirection() && answer.status() != 304 {
        return Err("it sends the browser to another address".into());
    }
    let etag = answer.headers().get("etag").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let body = answer.body_mut().with_config().limit(MOST).read_to_vec().map_err(|e| words(&e))?;
    Ok(Answer { status: answer.status().as_u16(), etag, body })
}

/// A download too big for memory, in parts as they come; whoever wants no more of it lets go of the receiver. `None`: not
/// ours to do.
pub fn parts(url: &str) -> Option<Receiver<Part>> {
    if proxied(url) {
        return None;
    }
    let (give, take) = channel();
    let url = url.to_owned();
    std::thread::spawn(move || {
        let _ = give.send(Part::End(pass_on(&url, &give).is_ok_and(|all| all)));
    });
    Some(take)
}

/// Whether all of it came.
fn pass_on(url: &str, give: &Sender<Part>) -> Result<bool, Box<dyn std::error::Error>> {
    let mut answer = AGENT.get(url).config().max_redirects(10).build().call()?;
    if answer.status() != 200 {
        return Ok(false);
    }
    let all = answer.body().content_length().unwrap_or(0);
    let mut from = answer.body_mut().with_config().limit(u64::MAX).reader();
    let (mut piece, mut there) = (vec![0; 1 << 18], 0);
    loop {
        let n = from.read(&mut piece)?;
        if n == 0 {
            return Ok(all == 0 || there == all);
        }
        there += n as u64;
        give.send(Part::Bytes(piece[..n].to_vec()))?;
        give.send(Part::Progress(there, all))?;
    }
}

/// What went wrong, as `chromium/ask.rs` says it.
fn words(error: &ureq::Error) -> String {
    use std::io::ErrorKind::*;
    match error {
        ureq::Error::Timeout(_) => "it took too long".into(),
        ureq::Error::HostNotFound => "there is no such address".into(),
        ureq::Error::ConnectionFailed => "nothing answers at this address".into(),
        ureq::Error::Rustls(_) | ureq::Error::Tls(_) => "its certificate is not valid".into(),
        ureq::Error::Io(e) => match e.kind() {
            ConnectionRefused => "nothing answers at this address".into(),
            NetworkUnreachable | NetworkDown => "this computer is offline".into(),
            HostUnreachable => "there is no way to it from here".into(),
            TimedOut => "it took too long".into(),
            // A certificate that is not valid comes as one of these.
            InvalidData => "its certificate is not valid".into(),
            _ => "it does not answer".into(),
        },
        e => format!("error: {e}"),
    }
}

/// Whether the desktop has something between us and that address.
fn proxied(url: &str) -> bool {
    let named = ["https_proxy", "HTTPS_PROXY", "http_proxy", "HTTP_PROXY", "all_proxy", "ALL_PROXY"];
    named.iter().any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty())) || kde() || portal(url)
}

/// KDE keeps it in a file of its own, which the portal does not always know.
fn kde() -> bool {
    let home = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from).or_else(|| Some(std::env::home_dir()?.join(".config")));
    let text = home.and_then(|h| std::fs::read_to_string(h.join("kioslaverc")).ok()).unwrap_or_default();
    kde_says(&text)
}

fn kde_says(text: &str) -> bool {
    let kind = text.lines().skip_while(|l| l.trim() != "[Proxy Settings]").skip(1).take_while(|l| !l.starts_with('['));
    kind.filter_map(|l| l.split_once('=')).any(|(name, value)| name.trim().starts_with("ProxyType") && value.trim() != "0")
}

fn portal(url: &str) -> bool {
    use iced::futures::{FutureExt, future::select, pin_mut};
    let look = async {
        let bus = zbus::Connection::session().await.ok()?;
        const PORTAL: &str = "org.freedesktop.portal.Desktop";
        let answer = bus.call_method(Some(PORTAL), "/org/freedesktop/portal/desktop", Some("org.freedesktop.portal.ProxyResolver"), "Lookup", &(url,)).await.ok()?;
        answer.body().deserialize::<Vec<String>>().ok()
    };
    let late = async_io::Timer::after(Duration::from_secs(3)).map(|_| None);
    async_io::block_on(async {
        pin_mut!(look, late);
        select(look, late).await.factor_first().0
    })
    .is_some_and(|ways| ways.first().is_some_and(|way| !way.starts_with("direct:")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn kde_proxies() {
        assert!(!kde_says("") && !kde_says("[Proxy Settings]\nProxyType=0\n") && !kde_says("[Other]\nProxyType=1\n"));
        assert!(kde_says("[Other]\na=b\n[Proxy Settings][$i]\n[Proxy Settings]\nNoProxyFor=\nProxyType=2\n"));
    }

    /// Asks a server that gives this answer; what it was asked, too.
    fn asked(answer: &'static str, method: &str, body: &[u8], redirects: u32) -> (String, Result<Answer, String>) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/a?b=1", server.local_addr().unwrap());
        let length = body.len();
        let heard = std::thread::spawn(move || {
            let (mut from, _) = server.accept().unwrap();
            let (mut text, mut part) = (vec![], [0; 4096]);
            while !text.windows(4).position(|w| w == b"\r\n\r\n").is_some_and(|head| text.len() >= head + 4 + length) {
                let n = from.read(&mut part).unwrap();
                text.extend_from_slice(&part[..n]);
            }
            from.write_all(answer.as_bytes()).unwrap();
            String::from_utf8(text).unwrap()
        });
        let headers = vec![("If-Match".to_owned(), "\"7\"".to_owned())];
        let answer = send(&Request { method: method.into(), url, headers, body: body.to_vec(), patience: Duration::from_secs(5) }, redirects);
        (heard.join().unwrap(), answer)
    }

    #[test]
    fn comes_in_parts() {
        let get = |answer: &'static str| {
            let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/", server.local_addr().unwrap());
            std::thread::spawn(move || {
                let (mut from, _) = server.accept().unwrap();
                let _ = from.read(&mut [0; 4096]);
                from.write_all(answer.as_bytes()).unwrap();
            });
            let (give, take) = channel();
            let whole = pass_on(&url, &give);
            drop(give);
            let bytes = take.iter().filter_map(|p| if let Part::Bytes(b) = p { Some(b) } else { None }).flatten().collect::<Vec<_>>();
            (whole.unwrap_or(false), bytes)
        };
        assert_eq!(get("HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nwhole"), (true, b"whole".to_vec()));
        assert!(!get("HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhalf").0);
        assert_eq!(get("HTTP/1.1 404 No\r\nContent-Length: 2\r\n\r\nno"), (false, vec![]));
    }

    /// Real ones: with BROWSER_TEST_URLS="good bad", a server with a valid certificate and one without.
    #[test]
    #[ignore = "needs two servers"]
    fn certificates() {
        let urls = std::env::var("BROWSER_TEST_URLS").unwrap();
        let (good, bad) = urls.split_once(' ').unwrap();
        let get = |url: &str| send(&Request { method: "GET".into(), url: url.into(), patience: Duration::from_secs(20), ..Default::default() }, 3);
        let good = get(good).unwrap();
        assert!(good.status == 200 && !good.body.is_empty());
        assert_eq!(get(bad).unwrap_err(), "its certificate is not valid");
    }

    #[test]
    fn asks_and_says_what_it_heard() {
        let (heard, answer) = asked("HTTP/1.1 200 OK\r\nETag: \"8\"\r\nContent-Length: 2\r\n\r\nhi", "PUT", b"part", 0);
        assert!(heard.starts_with("PUT /a?b=1 HTTP/1.1\r\n") && heard.ends_with("\r\n\r\npart") && heard.to_lowercase().contains("if-match: \"7\""), "{heard}");
        let answer = answer.unwrap();
        assert_eq!((answer.status, answer.etag.as_str(), &answer.body[..]), (200, "\"8\"", &b"hi"[..]));
        // What is not found is an answer, too.
        assert_eq!(asked("HTTP/1.1 404 No\r\nContent-Length: 0\r\n\r\n", "GET", b"", 0).1.unwrap().status, 404);
        assert_eq!(asked("HTTP/1.1 412 No\r\nContent-Length: 0\r\n\r\n", "DELETE", b"", 0).1.unwrap().status, 412);
        let away = asked("HTTP/1.1 302 Away\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\n\r\n", "GET", b"", 0).1;
        assert_eq!(away.unwrap_err(), "it sends the browser to another address");
        let nobody = Request { method: "GET".into(), url: "http://127.0.0.1:1/".into(), patience: Duration::from_secs(5), ..Default::default() };
        assert_eq!(send(&nobody, 0).unwrap_err(), "nothing answers at this address");
    }
}
