//! How a page's connection is protected, and by whose certificate, for the lock in the address bar.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use x509_parser::prelude::*;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    /// "TLS 1.3".
    pub protocol: String,
    /// What is wrong with the certificate: the page was opened all the same.
    pub problem: Option<String>,
    /// Parts of the page came without encryption.
    pub mixed: bool,
    /// The site's own first, then who vouches for whom.
    pub chain: Vec<Certificate>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Certificate {
    pub name: String,
    pub organization: Option<String>,
    pub issuer: String,
    /// The sites it is for.
    pub sites: Vec<String>,
    pub from: String,
    pub until: String,
    /// Until it expires; below 0: it has.
    pub days_left: i64,
    pub serial: String,
    pub key: String,
    /// SHA-256 of all of it: to compare with what the site's owner says.
    pub fingerprint: String,
}

impl Connection {
    /// `chain`: as the server sent it (DER). What cannot be read is left out.
    pub fn new(protocol: String, problem: Option<&'static str>, mixed: bool, chain: impl IntoIterator<Item = Vec<u8>>) -> Self {
        Self { protocol, problem: problem.map(str::to_owned), mixed, chain: chain.into_iter().filter_map(|c| read(&c)).collect() }
    }

    pub fn is_fine(&self) -> bool {
        self.problem.is_none() && !self.mixed
    }
}

fn read(der: &[u8]) -> Option<Certificate> {
    let (_, cert) = X509Certificate::from_der(der).ok()?;
    let name = |n: &X509Name| {
        let common = n.iter_common_name().next().and_then(|a| a.as_str().ok()).map(|n| clean(n, 120));
        let organization = n.iter_organization().next().and_then(|a| a.as_str().ok()).map(|n| clean(n, 120));
        (common, organization)
    };
    let (common, organization) = name(cert.subject());
    let (issuer, issuer_organization) = name(cert.issuer());
    let sites: Vec<String> = cert.subject_alternative_name().ok().flatten().map_or(vec![], |names| {
        names.value.general_names.iter().filter_map(|n| match n {
            GeneralName::DNSName(site) => Some(clean(site, 120)),
            GeneralName::IPAddress(ip) if ip.len() == 4 => Some(ip.iter().map(u8::to_string).collect::<Vec<_>>().join(".")),
            _ => None,
        }).collect()
    });
    let valid = cert.validity();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some(Certificate {
        name: common.or_else(|| sites.first().cloned()).or_else(|| organization.clone()).unwrap_or_else(|| "(no name)".into()),
        organization,
        issuer: match (issuer, issuer_organization) {
            (Some(name), Some(organization)) if !name.contains(&organization) => format!("{name} ({organization})"),
            (name, organization) => name.or(organization).unwrap_or_else(|| "(no name)".into()),
        },
        sites,
        from: date(valid.not_before.timestamp()),
        until: date(valid.not_after.timestamp()),
        days_left: (valid.not_after.timestamp() - now).div_euclid(86_400),
        serial: hex(cert.raw_serial()),
        key: key(&cert),
        fingerprint: hex(&Sha256::digest(der)),
    })
}

/// What certificates and links say may be anything: no line breaks or direction tricks, and not too long.
pub fn clean(text: &str, longest: usize) -> String {
    text.chars().filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).take(longest).collect()
}

fn key(cert: &X509Certificate) -> String {
    use x509_parser::public_key::PublicKey;
    match cert.public_key().parsed() {
        Ok(PublicKey::RSA(rsa)) => format!("RSA, {} bits", rsa.key_size()),
        Ok(PublicKey::EC(point)) => format!("Elliptic curve, {} bits", point.key_size()),
        _ => "Other".into(),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// "15 Dec 2026", from seconds since 1970.
fn date(seconds: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    // Howard Hinnant's civil_from_days.
    let z = seconds.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{} {} {year}", doy - (153 * mp + 2) / 5 + 1, MONTHS[month as usize - 1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date(0), "1 Jan 1970");
        assert_eq!(date(951_782_400), "29 Feb 2000");
        assert_eq!(date(1_797_292_800), "15 Dec 2026");
        assert_eq!(date(-86_400), "31 Dec 1969");
    }

    #[test]
    fn nothing_odd_in_names() {
        assert_eq!(clean("a\nb\u{202e}c", 9), "abc");
        assert!(Connection::new("TLS 1.3".into(), None, false, [vec![1, 2, 3]]).chain.is_empty());
    }
}
