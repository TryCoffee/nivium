//! Sites, as rules and settings name them. (Engine helpers include this file, too.)

/// The host a site rule applies to: "www." is ignored, so example.com covers www.example.com.
pub fn site(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_owned())
}

/// The scheme and host of an address, the unit passwords belong to.
pub fn origin(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.origin().ascii_serialization())
}

/// Whether an address is on this computer or the local network, where https is rarely there (a router,
/// a development server) and nobody on the way can listen.
pub fn is_local(url: &str) -> bool {
    use std::net::IpAddr;
    match url::Url::parse(url).ok().as_ref().and_then(|u| u.host()) {
        Some(url::Host::Domain(d)) => d == "localhost" || [".localhost", ".local", ".lan", ".home.arpa"].iter().any(|end| d.ends_with(end)),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Some(url::Host::Ipv6(ip)) => IpAddr::V6(ip).is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
        None => false,
    }
}

/// Never for other programs: the browser's and the engines' own, and those that would open a file of the user's.
const OURS: [&str; 23] = [
    "http", "https", "ws", "wss", "ftp", "file", "data", "blob", "javascript", "about", "view-source", "chrome", "resource", "moz-extension",
    "chrome-extension", "chrome-untrusted", "chrome-search", "chrome-error", "devtools", "filesystem", "jar", "moz-icon", "browser",
];

/// The kind of link this is ("mailto"), if it may go to another program.
pub fn scheme(url: &str) -> Option<String> {
    let scheme = url::Url::parse(url).ok()?.scheme().to_owned();
    (!OURS.contains(&scheme.as_str())).then_some(scheme)
}
