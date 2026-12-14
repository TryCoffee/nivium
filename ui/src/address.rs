//! What the address bar does with typed text.

use crate::settings::SearchEngine;
pub use crate::site::{is_local, site};

/// Turns typed text into an address: a URL as is, something that looks like a host with https,
/// anything else as a search.
pub fn resolve(input: &str, search: SearchEngine) -> String {
    let text = input.trim();
    if text.is_empty() {
        return String::new();
    }
    if let Ok(url) = url::Url::parse(text)
        && matches!(url.scheme(), "http" | "https" | "file" | "about" | "data" | "browser" | "chrome" | "chrome-extension" | "view-source")
    {
        return url.into();
    }
    let looks_like_host = !text.contains(char::is_whitespace)
        && (text.contains('.') || text.starts_with("localhost"))
        && !text.starts_with('.')
        && !text.ends_with('.');
    if looks_like_host && let Ok(url) = url::Url::parse(&format!("https://{text}")) {
        return if is_local(url.as_str()) { format!("http://{text}") } else { url.into() };
    }
    search.url(text)
}

/// How the address bar shows an address when it is not being edited.
pub fn display(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url) else { return url.to_owned() };
    match parsed.scheme() {
        "https" => {
            let s = url.strip_prefix("https://").unwrap_or(url);
            s.strip_suffix('/').unwrap_or(s).to_owned()
        }
        _ => url.to_owned(),
    }
}

/// Whether a page comes from this very computer, over no network.
pub fn is_here(url: &str) -> bool {
    ["browser:", "chrome:", "chrome-extension:"].iter().any(|s| url.starts_with(s))
        || url.starts_with("file://")
        || match url::Url::parse(url).ok().as_ref().and_then(|u| u.host()) {
            Some(url::Host::Domain(d)) => d == "localhost" || d.ends_with(".localhost"),
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        }
}

pub fn is_secure(url: &str) -> bool {
    url.starts_with("https://") || is_here(url) || url.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves() {
        let ddg = SearchEngine::DuckDuckGo;
        assert_eq!(resolve("example.com", ddg), "https://example.com/");
        assert_eq!(resolve("http://example.com/a", ddg), "http://example.com/a");
        assert_eq!(resolve("localhost:8080", ddg), "http://localhost:8080");
        assert_eq!(resolve("192.168.1.1", ddg), "http://192.168.1.1");
        assert_eq!(resolve("nas.local/files", ddg), "http://nas.local/files");
        assert!(is_local("http://127.0.0.1:8000/") && is_local("http://[::1]/") && is_local("http://a.localhost/"));
        assert!(!is_local("http://8.8.8.8/") && !is_local("http://localhost.example.com/") && !is_local("http://notlocal/"));
        assert!(is_secure("http://localhost:8080/") && !is_secure("http://192.168.1.1/") && !is_secure("http://example.com/"));
        assert_eq!(resolve("rust borrow checker", ddg), "https://duckduckgo.com/?q=rust+borrow+checker");
        assert_eq!(resolve("c++", ddg), "https://duckduckgo.com/?q=c%2B%2B");
        assert_eq!(site("https://www.example.com/x").as_deref(), Some("example.com"));
        assert_eq!(display("https://example.com/"), "example.com");
        assert_eq!(display("http://example.com/"), "http://example.com/");
    }
}
