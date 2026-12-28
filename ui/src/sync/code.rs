//! The secret that computers in sync share, the code it is passed on with, and what is made from it. The server
//! gets the vault's name and the token, never the secret or the key.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// No letters that look alike. The server makes its password of the same.
const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

/// 160 random bits.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret([u8; 20]);

/// Never in a log.
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret")
    }
}

fn letters(data: &[u8]) -> String {
    let bits: Vec<bool> = data.iter().flat_map(|b| (0..8).rev().map(move |i| b >> i & 1 == 1)).collect();
    bits.chunks(5).map(|five| LETTERS[(0..5).fold(0, |n, i| n << 1 | usize::from(*five.get(i).unwrap_or(&false)))] as char).collect()
}

fn unletters(text: &str) -> Option<Vec<u8>> {
    let mut bits = vec![];
    for c in text.bytes() {
        let n = LETTERS.iter().position(|l| *l == c)?;
        bits.extend((0..5).rev().map(|i| n >> i & 1 == 1));
    }
    Some(bits.chunks_exact(8).map(|eight| eight.iter().fold(0, |n, b| n << 1 | u8::from(*b))).collect())
}

pub fn hex(data: &[u8]) -> String {
    let digit = |n: u8| char::from_digit(n.into(), 16).unwrap();
    data.iter().flat_map(|b| [digit(b >> 4), digit(b & 15)]).collect()
}

/// So many random bytes, in hexadecimal: a name that nobody else has.
pub fn random_name(bytes: usize) -> String {
    let mut data = vec![0; bytes];
    getrandom::fill(&mut data).expect("the system has random numbers");
    hex(&data)
}

impl Secret {
    pub fn new() -> Self {
        let mut data = [0; 20];
        getrandom::fill(&mut data).expect("the system has random numbers");
        Self(data)
    }

    /// One use of the secret says nothing about the others. (No slow hashing: it is random, not chosen by anybody.)
    fn derive(&self, what: &str) -> [u8; 32] {
        Sha256::new().chain_update(b"nivium-sync 1 ").chain_update(what).chain_update([0]).chain_update(self.0).finalize().into()
    }

    pub fn vault(&self) -> String {
        hex(&self.derive("vault")[..16])
    }

    pub fn token(&self) -> String {
        hex(&self.derive("token"))
    }

    /// 32 letters, and 4 more that show a mistake.
    pub fn text(&self) -> String {
        let text = letters(&self.0) + &letters(&self.derive("check"))[..4];
        text.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).expect("letters")).collect::<Vec<_>>().join("-")
    }

    pub fn read(text: &str) -> Option<Self> {
        let text: String = text.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_lowercase()).collect();
        let (secret, check) = text.split_at_checked(32)?;
        let secret = Self(unletters(secret)?.try_into().ok()?);
        (letters(&secret.derive("check"))[..4] == *check).then_some(secret)
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(&self.derive("key").into())
    }

    /// What the server gets. Its length gives away the size in steps of a kilobyte only.
    pub fn seal(&self, part: &str, data: &[u8]) -> Vec<u8> {
        let mut plain = (data.len() as u32).to_le_bytes().to_vec();
        plain.extend(data);
        plain.resize(plain.len().next_multiple_of(1024), 0);
        let mut nonce = [0; 24];
        getrandom::fill(&mut nonce).expect("the system has random numbers");
        let sealed = self.cipher().encrypt(XNonce::from_slice(&nonce), Payload { msg: &plain, aad: self.about(part).as_bytes() }).expect("it fits into memory");
        [&nonce[..], &sealed].concat()
    }

    /// `None`: not what one of our computers put there under this name.
    pub fn open(&self, part: &str, sealed: &[u8]) -> Option<Vec<u8>> {
        let (nonce, sealed) = sealed.split_at_checked(24)?;
        let plain = self.cipher().decrypt(XNonce::from_slice(nonce), Payload { msg: sealed, aad: self.about(part).as_bytes() }).ok()?;
        let (length, rest) = plain.split_first_chunk::<4>()?;
        rest.get(..u32::from_le_bytes(*length) as usize).map(<[u8]>::to_vec)
    }

    /// Sealed with it, so that the server cannot give one part for another.
    fn about(&self, part: &str) -> String {
        format!("nivium-sync 1 {} {part}", self.vault())
    }
}

impl Serialize for Secret {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.text())
    }
}

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::read(&String::deserialize(d)?).ok_or_else(|| serde::de::Error::custom("not a secret"))
    }
}

/// The server's address as the user writes it ("sync.example.org"), made whole, with a "/" at its end. Without HTTPS
/// only in the user's own network: the token would go over the internet for everybody to read.
pub fn address(text: &str) -> Result<String, &'static str> {
    const BAD: &str = "This is not a server's address.";
    let text = text.trim();
    let bare = text.split("://").last().unwrap_or(text);
    let mut url = if text.contains("://") {
        url::Url::parse(text).map_err(|_| BAD)?
    } else {
        // At home there is rarely a certificate.
        let plain = url::Url::parse(&format!("http://{bare}")).map_err(|_| BAD)?;
        if crate::site::is_local(plain.as_str()) { plain } else { url::Url::parse(&format!("https://{bare}")).map_err(|_| BAD)? }
    };
    if url.host_str().is_none_or(str::is_empty) {
        return Err(BAD);
    }
    match url.scheme() {
        "https" => {}
        "http" if crate::site::is_local(url.as_str()) => {}
        "http" => return Err("Outside your own network, the server needs HTTPS."),
        _ => return Err(BAD),
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(BAD);
    }
    (url.set_query(None), url.set_fragment(None));
    if !url.path().ends_with('/') {
        url.set_path(&format!("{}/", url.path()));
    }
    Ok(url.into())
}

/// All another computer needs: the address, and the secret behind a "#", which browsers never send anywhere.
pub fn code(address: &str, secret: &Secret) -> String {
    format!("{address}#{}", secret.text())
}

pub fn read_code(code: &str) -> Result<(String, Secret), &'static str> {
    let (server, secret) = code.trim().split_once('#').ok_or("This is not a whole code. Copy it on the other computer: Settings > Sync.")?;
    let secret = Secret::read(secret).ok_or("A part of the code is missing or wrong. Copy it once more.")?;
    Ok((address(server)?, secret))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        let secret = Secret::new();
        assert_ne!(secret, Secret::new());
        let text = secret.text();
        assert_eq!((text.len(), text.matches('-').count()), (44, 8));
        assert_eq!(Secret::read(&text), Some(secret.clone()));
        assert_eq!(Secret::read(&format!(" {} ", text.to_uppercase().replace('-', " "))), Some(secret.clone()));
        // One letter wrong, one missing, one too many.
        for at in (0..44).filter(|i| i % 5 != 4) {
            let mut wrong = text.clone().into_bytes();
            wrong[at] = if wrong[at] == b'a' { b'b' } else { b'a' };
            assert_eq!(Secret::read(std::str::from_utf8(&wrong).unwrap()), None, "{at}");
        }
        assert_eq!((Secret::read(&text[..43]), Secret::read(&format!("{text}a")), Secret::read("")), (None, None, None));
        let code = code("https://sync.example.org/", &secret);
        assert_eq!(read_code(&format!("  {code}\n")), Ok(("https://sync.example.org/".into(), secret.clone())));
        assert!(read_code(&text).is_err() && read_code("https://sync.example.org/").is_err());
        // Known values: an old code has to work with every later version.
        let old = Secret([7; 20]);
        assert_eq!(old.text(), "a6ds-qb2h-a6ds-qb2h-a6ds-qb2h-a6ds-qb2h-v33k");
        assert_eq!(old.vault(), "7afe18cb6b7aa982ad9b542ed21e34b0");
        assert_eq!(old.token(), "4439e6f31120937f8d27d31321c425494e554a13fb5851c1f71e8b3f474fff77");
        assert_eq!(format!("{old:?}"), "Secret");
    }

    #[test]
    fn sealed() {
        let secret = Secret::new();
        for data in [&b""[..], b"x", &[1; 1020], &[2; 1021], &[3; 5000]] {
            let sealed = secret.seal("bookmarks", data);
            assert_eq!((sealed.len() - 24 - 16) % 1024, 0);
            assert_eq!(secret.open("bookmarks", &sealed).as_deref(), Some(data));
            // Under another name, by another secret, changed, cut short.
            assert_eq!(secret.open("settings", &sealed), None);
            assert_eq!(Secret::new().open("bookmarks", &sealed), None);
            for at in [0, 24, sealed.len() - 1] {
                let mut bad = sealed.clone();
                bad[at] ^= 1;
                assert_eq!(secret.open("bookmarks", &bad), None);
            }
            assert_eq!(secret.open("bookmarks", &sealed[..sealed.len() - 1]), None);
        }
        assert_eq!(secret.open("bookmarks", b"short"), None);
        assert_ne!(secret.seal("a", b"same"), secret.seal("a", b"same"));
    }

    #[test]
    fn addresses() {
        for (typed, whole) in [
            ("sync.example.org", "https://sync.example.org/"),
            (" https://example.org/nivium ", "https://example.org/nivium/"),
            ("https://example.org:8443/?a=b#c", "https://example.org:8443/"),
            ("192.168.1.20:8377", "http://192.168.1.20:8377/"),
            ("http://localhost:8377", "http://localhost:8377/"),
            ("nas.local:8377", "http://nas.local:8377/"),
        ] {
            assert_eq!(address(typed), Ok(whole.to_owned()), "{typed}");
        }
        for bad in ["", "http://example.org", "ftp://example.org", "https://me:pw@example.org", "https://"] {
            assert!(address(bad).is_err(), "{bad}");
        }
    }
}
