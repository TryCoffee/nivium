//! The AppImage's own update (`updates.rs` learns that there is one): downloads the new file next to the one in
//! use, checks that it is ours, and puts it in its place. The browser that runs keeps the file it was started
//! from; the next start is the new version. Packages are the system's to update, never touched from here.
//!
//! Ours: the release's `SHA256SUMS` is signed with the key in `website/nivium.asc`, and the new file has the
//! checksum it gives for that name. The version is in the name, so an older release, which is signed just as
//! well, cannot be passed off as a new one.

use crate::chromium::fetch::{Part, parts};
use crate::updates::{Installed, Release, installed};
use iced::futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use num_bigint_dig::BigUint;
use sha2::{Digest, Sha256, Sha512};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What the releases are signed with; the installer (website/install.sh) checks it by its fingerprint.
const KEY: &str = include_str!("../../website/nivium.asc");

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// How much is there (0 to 1).
    Getting(f32),
    /// In its place.
    Ready,
    /// Why not.
    Failed(&'static str),
}

const CUT: &str = "The download did not finish.";
const NOT_OURS: &str = "What came is not signed by Nivium, so it was thrown away.";
const NO_ROOM: &str = "There is not enough room on the disk.";
const NOT_PUT: &str = "The new version could not be put in the place of the old one.";

/// Downloads this release and puts it in place, off the UI thread, telling how it goes. Letting go of the
/// receiver stops it.
pub fn get(release: Release) -> UnboundedReceiver<State> {
    let (tell, told) = unbounded();
    std::thread::spawn(move || {
        let end = match update(&release, &tell) {
            Ok(()) => State::Ready,
            Err(why) => State::Failed(why),
        };
        let _ = tell.unbounded_send(end);
    });
    told
}

fn update(release: &Release, tell: &UnboundedSender<State>) -> Result<(), &'static str> {
    let Installed::AppImage(place) = installed() else { return Err(NOT_PUT) };
    let name = file_name(&release.version);
    let from = release.file.as_deref().and_then(|url| url.strip_suffix(&name)).ok_or(CUT)?;
    let small = |file: &str| crate::chromium::fetch_public(&format!("{from}{file}")).ok_or(CUT);
    let want = checksum(&key(), &small("SHA256SUMS")?, &small("SHA256SUMS.asc")?, &name).ok_or(NOT_OURS)?;
    let part = part(place);
    let result = download(&format!("{from}{name}"), &part, tell).and_then(|()| put(&part, place, &want));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// What the release calls its AppImage (packaging/linux/package.sh).
fn file_name(version: &str) -> String {
    format!("Nivium-{version}-x86_64.AppImage")
}

/// Next to its place, so that putting it there is one step. Each try has its own: one that was stopped may not have
/// noticed yet.
fn part(place: &Path) -> PathBuf {
    static TRY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = TRY.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = place.file_name().unwrap_or_default().to_string_lossy();
    place.with_file_name(format!(".{name}.{}-{n}.part", std::process::id()))
}

/// Deletes what an update left that did not get to its end (the browser was closed, or the computer went off).
pub fn tidy() {
    let Installed::AppImage(place) = installed() else { return };
    let begin = format!(".{}.", place.file_name().unwrap_or_default().to_string_lossy());
    for entry in place.parent().and_then(|p| std::fs::read_dir(p).ok()).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.strip_prefix(&begin).and_then(|n| n.strip_suffix(".part")).and_then(|n| n.split_once('-')).is_some_and(|(pid, n)| pid.parse::<u32>().is_ok() && n.parse::<u32>().is_ok()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn download(url: &str, part: &Path, tell: &UnboundedSender<State>) -> Result<(), &'static str> {
    let failed = |e: std::io::Error| if e.kind() == std::io::ErrorKind::StorageFull { NO_ROOM } else { NOT_PUT };
    let mut file = std::fs::File::create(part).map_err(failed)?;
    let come = parts(url);
    let mut shown = 0;
    let _ = tell.unbounded_send(State::Getting(0.0));
    loop {
        match come.recv_timeout(Duration::from_secs(60)) {
            Ok(Part::Bytes(bytes)) => file.write_all(&bytes).map_err(failed)?,
            Ok(Part::Progress(there, all)) => {
                let percent = (there * 100).checked_div(all).unwrap_or(0);
                if percent > shown {
                    shown = percent;
                    let _ = tell.unbounded_send(State::Getting(percent as f32 / 100.0));
                }
            }
            Ok(Part::End(true)) => return file.sync_all().map_err(failed),
            Ok(Part::End(false)) | Err(_) => return Err(CUT),
        }
        // Not wanted any more.
        if tell.is_closed() {
            return Err(CUT);
        }
    }
}

/// Checks what is on the disk, not what came over the network, and puts it in place.
fn put(part: &Path, place: &Path, want: &str) -> Result<(), &'static str> {
    let mut hash = Sha256::new();
    std::fs::File::open(part).and_then(|mut f| std::io::copy(&mut f, &mut hash)).map_err(|_| NOT_PUT)?;
    if hex(&hash.finalize()) != want {
        return Err(NOT_OURS);
    }
    // The old one, if it is still where it was.
    #[cfg_attr(windows, allow(unused_mut))]
    let mut rights = std::fs::metadata(place).map_err(|_| NOT_PUT)?.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        rights.set_mode(rights.mode() | 0o500);
    }
    std::fs::set_permissions(part, rights).and_then(|()| std::fs::rename(part, place)).map_err(|_| NOT_PUT)
}

/// Starts the browser again (a new version, if there is one) once this process is gone: two cannot use the profile at once.
pub fn start_after_this() {
    let place = match installed() {
        Installed::AppImage(place) => place.clone(),
        _ => match std::env::current_exe() {
            Ok(program) => replaced(program),
            Err(e) => return eprintln!("the browser could not be started again: {e}"),
        },
    };
    let mut wait = crate::downloads::program("/bin/sh");
    wait.args(["-c", r#"n=0; while kill -0 "$1" 2> /dev/null && [ $n -lt 300 ]; do sleep 0.1; n=$((n + 1)); done; exec "$2""#, "sh", &std::process::id().to_string()]);
    // What the old one's start has set.
    for old in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
        wait.env_remove(old);
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut wait, 0);
    if let Err(e) = wait.arg(place).stdin(std::process::Stdio::null()).spawn() {
        eprintln!("the browser could not be started again: {e}");
    }
}

/// Linux: where the program is that has been replaced by a new version since it was started.
fn replaced(program: std::path::PathBuf) -> std::path::PathBuf {
    program.to_str().and_then(|p| p.strip_suffix(" (deleted)")).map_or_else(|| program.clone(), Into::into)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The checksum of the file of this name, if the list is signed with our key.
fn checksum(key: &str, sums: &[u8], signature: &[u8], name: &str) -> Option<String> {
    if !signed(&Key::read(key)?, sums, std::str::from_utf8(signature).ok()?) {
        return None;
    }
    std::str::from_utf8(sums).ok()?.lines().find_map(|l| l.split_once("  ").filter(|(_, n)| *n == name)).map(|(sum, _)| sum.to_owned())
}

#[cfg(not(feature = "fake-updates"))]
fn key() -> String {
    KEY.to_owned()
}

/// For testing: a build with this feature takes the key in the file `NIVIUM_KEY`.
#[cfg(feature = "fake-updates")]
fn key() -> String {
    std::env::var_os("NIVIUM_KEY").and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_else(|| KEY.to_owned())
}

// ---------------------------------------------------------------- the signature
// OpenPGP (RFC 9580), as far as `gpg --detach-sign --digest-algo SHA512` with our RSA key goes: a signature that
// is anything else counts for nothing. gpg itself may not be there on a computer that uses the AppImage.

struct Key {
    n: BigUint,
    e: BigUint,
}

impl Key {
    /// The first key in an armored file.
    fn read(armor: &str) -> Option<Self> {
        let data = unarmored(armor)?;
        let (6, body) = packet(&data)? else { return None };
        // Version 4, when it was made (4 bytes), RSA.
        let ([4, _, _, _, _, 1], numbers) = body.split_first_chunk::<6>()? else { return None };
        let (n, rest) = number(numbers)?;
        let (e, _) = number(rest)?;
        Some(Self { n, e })
    }
}

fn signed(key: &Key, data: &[u8], signature: &str) -> bool {
    let check = || {
        let raw = unarmored(signature)?;
        let (2, body) = packet(&raw)? else { return None };
        // Version 4, of a file as it is, RSA, SHA-512; then how long the part is that is signed, too.
        let ([4, 0, 1, 10, a, b], rest) = body.split_first_chunk::<6>()? else { return None };
        let length = u16::from_be_bytes([*a, *b]) as usize;
        let head = body.get(..6 + length)?;
        let (loose, rest) = rest.get(length..)?.split_first_chunk::<2>()?;
        // Not signed; then the first two bytes of the hash.
        let rest = rest.get(u16::from_be_bytes(*loose) as usize + 2..)?;
        let (s, _) = number(rest)?;
        let hash = Sha512::new().chain_update(data).chain_update(head).chain_update([4, 0xff]).chain_update((head.len() as u32).to_be_bytes()).finalize();
        // PKCS #1 v1.5: the one block that says "SHA-512, this hash", compared whole.
        const SHA512: [u8; 19] = [0x30, 0x51, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03, 0x05, 0x00, 0x04, 0x40];
        let size = key.n.bits().div_ceil(8);
        let filler = size.checked_sub(3 + SHA512.len() + hash.len()).filter(|f| *f >= 8)?;
        let block = [&[0, 1][..], &vec![0xff; filler], &[0], &SHA512, &hash].concat();
        (s < key.n && s.modpow(&key.e, &key.n) == BigUint::from_bytes_be(&block)).then_some(())
    };
    check().is_some()
}

/// What is between the empty line after the armor's head and its checksum or end.
fn unarmored(text: &str) -> Option<Vec<u8>> {
    use base64::prelude::*;
    let body = text.lines().map(str::trim_end).skip_while(|l| !l.starts_with("-----BEGIN PGP ")).skip_while(|l| !l.is_empty()).skip(1);
    BASE64_STANDARD.decode(body.take_while(|l| !l.starts_with('=') && !l.starts_with('-')).collect::<String>()).ok()
}

/// The first packet: its kind and what is in it.
fn packet(data: &[u8]) -> Option<(u8, &[u8])> {
    let (&head, rest) = data.split_first()?;
    let (kind, size, rest) = match (head & 0xc0, head & 3) {
        (0x80, 0) => (head >> 2 & 15, *rest.first()? as usize, &rest[1..]),
        (0x80, 1) => (head >> 2 & 15, u16::from_be_bytes(*rest.first_chunk()?) as usize, &rest[2..]),
        (0x80, 2) => (head >> 2 & 15, u32::from_be_bytes(*rest.first_chunk()?) as usize, &rest[4..]),
        (0xc0, _) => match *rest.first()? as usize {
            one @ 0..192 => (head & 63, one, &rest[1..]),
            two @ 192..224 => (head & 63, ((two - 192) << 8) + *rest.get(1)? as usize + 192, &rest[2..]),
            255 => (head & 63, u32::from_be_bytes(*rest.get(1..)?.first_chunk()?) as usize, &rest[5..]),
            _ => return None,
        },
        _ => return None,
    };
    Some((kind, rest.get(..size)?))
}

/// A number: how many bits it has, then the number.
fn number(data: &[u8]) -> Option<(BigUint, &[u8])> {
    let (bits, rest) = data.split_first_chunk::<2>()?;
    let size = (u16::from_be_bytes(*bits) as usize).div_ceil(8);
    Some((BigUint::from_bytes_be(rest.get(..size)?), &rest[size..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Release 0.1.1's own.
    const SUMS: &str = include_str!("../tests/SHA256SUMS-0.1.1");
    const SIGNATURE: &str = include_str!("../tests/SHA256SUMS-0.1.1.asc");

    #[test]
    fn the_key_is_the_installers() {
        let data = unarmored(KEY).unwrap();
        let (_, body) = packet(&data).unwrap();
        let print = hex(&<sha1::Sha1 as sha1::Digest>::digest([&[0x99], &(body.len() as u16).to_be_bytes()[..], body].concat())).to_uppercase();
        assert!(include_str!("../../website/install.sh").contains(&format!("\nKEY={print}\n")), "{print}");
    }

    #[test]
    fn takes_what_we_signed_and_nothing_else() {
        let get = |sums: &str, signature: &str, name: &str| checksum(KEY, sums.as_bytes(), signature.as_bytes(), name);
        // Its name until 0.1.2.
        let name = "The_Browser-0.1.1-x86_64.AppImage";
        assert_eq!(get(SUMS, SIGNATURE, name).as_deref(), Some("cc4b467adb2b7facb3d32e8e7b6c064f4c10fa2170d3bacc0c3bce89faf416f4"));
        // An old release that says it is a new one: its list, signed as it is, does not have that name.
        assert_eq!(get(SUMS, SIGNATURE, &name.replace("0.1.1", "0.1.2")), None);
        // One digit of a checksum, one more line, no list, no signature.
        assert_eq!(get(&SUMS.replacen("cc4b", "cc4c", 1), SIGNATURE, name), None);
        assert_eq!(get(&format!("{SUMS}\n"), SIGNATURE, name), None);
        assert_eq!(get("", SIGNATURE, name), None);
        assert_eq!(get(SUMS, "", name), None);
        // Every byte of the signature counts, but for the part that says of itself that it is not signed.
        use base64::prelude::*;
        let raw = unarmored(SIGNATURE).unwrap();
        let mut taken = vec![];
        for at in 0..raw.len() {
            let mut bad = raw.clone();
            bad[at] ^= 1;
            let armor = format!("-----BEGIN PGP SIGNATURE-----\n\n{}\n-----END PGP SIGNATURE-----\n", BASE64_STANDARD.encode(&bad));
            if get(SUMS, &armor, name).is_some() {
                taken.push(at);
            }
        }
        // Behind the packet's head (3), the signature's (6), 29 signed bytes and a length (2): 10 loose bytes, the
        // hash's first two. The number's length in bits says the same with one bit more or less.
        assert!(taken.iter().all(|at| (40..52).contains(at) || (52..54).contains(at)), "{taken:?}");
        // Cut short anywhere: no, and no crash.
        for end in 0..raw.len() {
            let armor = format!("-----BEGIN PGP SIGNATURE-----\n\n{}\n", BASE64_STANDARD.encode(&raw[..end]));
            assert_eq!(get(SUMS, &armor, name), None);
        }
    }

    #[test]
    fn puts_it_in_place() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nivium-updating-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (place, part) = (dir.join("Nivium.AppImage"), dir.join("part"));
        let sum = hex(&Sha256::digest(b"new"));
        std::fs::write(&place, "old").unwrap();
        std::fs::set_permissions(&place, PermissionsExt::from_mode(0o755)).unwrap();
        // Not what was signed: the old one stays.
        std::fs::write(&part, "bad").unwrap();
        assert_eq!(put(&part, &place, &sum), Err(NOT_OURS));
        assert_eq!(std::fs::read(&place).unwrap(), b"old");
        // The browser that runs has its file open: it keeps it.
        let running = std::fs::File::open(&place).unwrap();
        std::fs::write(&part, "new").unwrap();
        assert_eq!(put(&part, &place, &sum), Ok(()));
        assert_eq!(std::fs::read(&place).unwrap(), b"new");
        assert_eq!(std::fs::metadata(&place).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(std::io::read_to_string(running).unwrap(), "old");
        // Moved away meanwhile: nothing appears where it was.
        std::fs::remove_file(&place).unwrap();
        std::fs::write(&part, "new").unwrap();
        assert_eq!(put(&part, &place, &sum), Err(NOT_PUT));
        assert!(!place.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
