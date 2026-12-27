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
        && matches!(url.scheme(), "http" | "https" | "file" | "about" | "data" | "browser" | "chrome" | "chrome-extension" | "moz-extension" | "view-source")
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
    ["browser:", "chrome:", "chrome-extension:", "moz-extension:"].iter().any(|s| url.starts_with(s))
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

/// Whether the site is known to play little that is not protected. Elsewhere a page that only looks whether it could does
/// not get in the user's way; and Ladybird's pages cannot even look.
pub fn streams(url: &str) -> bool {
    const SITES: [&str; 20] = [
        "netflix.com", "open.spotify.com", "disneyplus.com", "primevideo.com", "hbomax.com", "max.com", "hulu.com", "peacocktv.com", "paramountplus.com",
        "crunchyroll.com", "tv.apple.com", "music.apple.com", "tidal.com", "dazn.com", "skyshowtime.com", "canalplus.com", "player.pl", "viaplay.com", "mubi.com", "nowtv.com",
    ];
    site(url).is_some_and(|host| SITES.iter().any(|s| host == *s || host.strip_suffix(s).is_some_and(|before| before.ends_with('.'))))
}

/// What a site is called for short: "github" for "gist.github.com", "bbc" for "www.bbc.co.uk".
pub fn site_name(host: &str) -> &str {
    let name = host.split(':').next().unwrap_or(host);
    let parts: Vec<&str> = name.split('.').collect();
    if parts.len() < 2 || parts.iter().all(|p| p.parse::<u8>().is_ok()) {
        return name;
    }
    let second = parts[parts.len() - 2];
    // "co.uk", "com.pl": the name is one further to the left.
    if parts.len() > 2 && parts[parts.len() - 1].len() == 2 && matches!(second, "co" | "com" | "net" | "org" | "gov" | "edu" | "ac" | "gob" | "or" | "ne") { parts[parts.len() - 3] } else { second }
}

#[cfg(test)]
mod name_tests {
    #[test]
    fn streaming_sites() {
        for (url, is) in [("https://www.netflix.com/browse", true), ("https://netflix.com/", true), ("https://notnetflix.com/", false), ("https://www.spotify.com/", false), ("https://open.spotify.com/x", true), ("https://netflix.com.example.org/", false), ("browser://settings", false)] {
            assert_eq!(super::streams(url), is, "{url}");
        }
    }

    #[test]
    fn short_names() {
        for (host, name) in [("gist.github.com", "github"), ("bbc.co.uk", "bbc"), ("gov.com.pl", "gov"), ("allegro.pl", "allegro"), ("localhost:80", "localhost"), ("192.168.1.2:80", "192.168.1.2"), ("x.co", "x")] {
            assert_eq!(super::site_name(host), name);
        }
    }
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
