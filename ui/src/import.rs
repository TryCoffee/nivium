//! Bookmarks, history and passwords from the other browsers of Chromium's family on this computer. Their
//! files are only ever read, and the databases from a copy: the other browser may be running.

use crate::passwords::{self, Login};
use crate::places::{self, Bookmark, Foreign, Visit};
use crate::view::thousands;
use aes::Aes128;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
use rusqlite::{Connection, OpenFlags, Row};
use std::collections::HashSet;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const MAC: bool = cfg!(target_os = "macos");
const LINUX: bool = cfg!(target_os = "linux");

/// Their folders in the config folder, their names, and who they are to the desktop's keyring.
const BROWSERS: [(&str, &str, Owner); 7] = [
    ("BraveSoftware/Brave-Browser", "Brave", BRAVE),
    ("BraveSoftware/Brave-Origin", "Brave Origin", BRAVE),
    ("BraveSoftware/Brave-Origin-Nightly", "Brave Origin Nightly", BRAVE),
    (if !LINUX { "Google/Chrome" } else { "google-chrome" }, "Google Chrome", Owner { application: "chrome", wallet: &["Chrome"] }),
    (if !LINUX { "Chromium" } else { "chromium" }, "Chromium", Owner { application: "chromium", wallet: &["Chromium"] }),
    (if !LINUX { "Vivaldi" } else { "vivaldi" }, "Vivaldi", Owner { application: "vivaldi", wallet: &["Vivaldi", "Chrome"] }),
    (if MAC { "Microsoft Edge" } else if !LINUX { "Microsoft/Edge" } else { "microsoft-edge" }, "Microsoft Edge", Owner { application: "microsoft-edge", wallet: &["Microsoft Edge", "Chromium"] }),
];

const BRAVE: Owner = Owner { application: "brave", wallet: &["Brave"] };

/// Whose key it is: in the Secret Service, and in KWallet (some use the name of the browser they come from);
/// in macOS's Keychain it is under the first of those names.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(target_os = "macos", allow(dead_code))]
struct Owner {
    application: &'static str,
    wallet: &'static [&'static str],
}

const BOOKMARKS: &str = "Bookmarks";
const HISTORY: &str = "History";
/// The second one: passwords kept in the account the user is signed in to.
const LOGINS: [&str; 2] = ["Login Data", "Login Data For Account"];

/// One user's data in another browser.
#[derive(Debug, Clone)]
pub struct Profile {
    /// Its folder, from the config folder on.
    pub id: String,
    pub name: String,
    pub counts: Counts,
    folder: PathBuf,
    owner: Owner,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Counts {
    pub bookmarks: usize,
    pub pages: usize,
    pub passwords: usize,
}

/// "12 bookmarks, 13,668 pages of history, 1 password"; nothing if there is nothing.
impl fmt::Display for Counts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts = [counted(self.bookmarks, "bookmark", "bookmarks"), counted(self.pages, "page of history", "pages of history"), counted(self.passwords, "password", "passwords")];
        f.write_str(&parts.into_iter().flatten().collect::<Vec<_>>().join(", "))
    }
}

fn counted(n: usize, one: &str, many: &str) -> Option<String> {
    (n > 0).then(|| format!("{} {}", thousands(n), if n == 1 { one } else { many }))
}

fn config_dir() -> PathBuf {
    if MAC {
        return std::env::home_dir().unwrap_or_default().join("Library/Application Support");
    }
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default();
    }
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".config"))
}

/// The profiles there are, with what is in them. Reads all their files: not for the UI's thread.
pub fn found() -> Vec<Profile> {
    clean_up();
    found_in(&config_dir())
}

fn found_in(config: &Path) -> Vec<Profile> {
    let mut found = vec![];
    for (place, browser, owner) in BROWSERS {
        let place = &if cfg!(windows) { format!("{place}/User Data") } else { place.to_owned() };
        let entries = std::fs::read_dir(config.join(place)).into_iter().flatten().flatten();
        let mut names: Vec<String> = entries.filter_map(|e| e.file_name().into_string().ok()).filter(|n| n == "Default" || n.starts_with("Profile ")).collect();
        names.retain(|n| [BOOKMARKS, HISTORY].iter().chain(&LOGINS).any(|file| config.join(place).join(n).join(file).is_file()));
        names.sort();
        let several = names.len() > 1;
        for name in names {
            let folder = config.join(place).join(&name);
            let counts = Counts {
                bookmarks: told(BOOKMARKS, bookmarks(&folder)).map_or(0, |b| b.len()),
                pages: told(HISTORY, history(&folder, 0)).map_or(0, |(visits, _)| visits.len()),
                passwords: told(LOGINS[0], logins(&folder)).map_or(0, |l| l.iter().map(|l| (&l.origin, &l.username)).collect::<HashSet<_>>().len()),
            };
            let shown = if several { format!("{browser} ({})", own_name(&folder).unwrap_or_else(|| name.clone())) } else { browser.to_owned() };
            found.push(Profile { id: format!("{place}/{name}"), name: shown, counts, folder, owner });
        }
    }
    found
}

/// What the user calls the profile.
fn own_name(folder: &Path) -> Option<String> {
    let preferences: serde_json::Value = serde_json::from_slice(&std::fs::read(folder.join("Preferences")).ok()?).ok()?;
    preferences["profile"]["name"].as_str().filter(|n| !n.is_empty()).map(str::to_owned)
}

/// Says on the console why something could not be read. These errors name no addresses or users.
fn told<T>(what: &str, read: Result<T, Box<dyn Error>>) -> Option<T> {
    read.inspect_err(|e| eprintln!("import: {what} not read: {e}")).ok()
}

/// Imports all there is, and says what came of it. The keyring may ask the user to unlock it: this can
/// take as long as they like.
pub fn run(profile: &Profile) -> String {
    let mut problems = String::new();
    let bookmarks = told(BOOKMARKS, bookmarks(&profile.folder)).unwrap_or_else(|| {
        problems += " Bookmarks could not be read.";
        vec![]
    });
    let since = places::imported_until(&profile.id);
    let (visits, until) = told(HISTORY, history(&profile.folder, since)).unwrap_or_else(|| {
        problems += " History could not be read.";
        (vec![], since)
    });
    let mut added = Counts { pages: visits.len(), ..Counts::default() };
    let moved;
    (added.bookmarks, moved) = places::import(&profile.id, bookmarks, visits, until);

    let mut known = 0;
    match told(LOGINS[0], logins(&profile.folder)) {
        Some(sealed) => {
            let (secrets, refusal) = secrets(&sealed, |keyring| async_io::block_on(keyring.secrets(profile.owner)));
            let (open, failed) = unseal_all(sealed, &secrets);
            match refusal {
                _ if failed == 0 => {}
                Some(why) => problems += &format!(" Passwords could not be read: {why}."),
                None if open.is_empty() => problems += &format!(" Passwords could not be read: {}.", Refusal::Unfit),
                None => problems += &format!(" {} could not be read.", counted(failed, "password", "passwords").unwrap_or_default()),
            }
            match passwords::import(open) {
                Ok((new, old)) => (added.passwords, known) = (new, old),
                Err(why) => {
                    eprintln!("import: passwords not saved: {why}");
                    problems += " Passwords could not be saved.";
                }
            }
        }
        None => problems += " Passwords could not be read: their file is damaged.",
    }
    summary(added, moved, known) + &problems
}

fn summary(added: Counts, moved: usize, known: usize) -> String {
    let mut parts = vec![];
    if added != Counts::default() {
        parts.push(format!("Imported {added}."));
    } else if moved == 0 {
        parts.push("Nothing new to import.".to_owned());
    }
    match moved {
        0 => {}
        1 => parts.push("1 bookmark was moved into its folder.".to_owned()),
        n => parts.push(format!("{} bookmarks were moved into their folders.", thousands(n))),
    }
    if let Some(known) = counted(known, "password was", "passwords were") {
        parts.push(format!("{known} already here."));
    }
    parts.join(" ")
}

/// Seconds since 1970 from Chromium's microseconds since 1601.
fn seconds(time: i64) -> u64 {
    (time / 1_000_000 - 11_644_473_600).max(0) as u64
}

fn web(url: &str) -> bool {
    url.starts_with("http") && places::worth(url)
}

/// Where the other browser keeps bookmarks, and the folder here for each; its bar becomes ours.
const ROOTS: [(&str, Option<&str>); 3] = [("bookmark_bar", None), ("other", Some("Other bookmarks")), ("synced", Some("Mobile bookmarks"))];

/// Every address once, as everywhere here, with the names of the folders it is in.
fn bookmarks(folder: &Path) -> Result<Vec<Foreign>, Box<dyn Error>> {
    let file = folder.join(BOOKMARKS);
    if !file.exists() {
        return Ok(vec![]);
    }
    let all: serde_json::Value = serde_json::from_slice(&std::fs::read(file)?)?;
    let mut found = vec![];
    for (root, name) in ROOTS {
        let path: Vec<String> = name.into_iter().map(str::to_owned).collect();
        collect(&all["roots"][root], &path, &mut found);
    }
    let mut seen = HashSet::new();
    found.retain(|(_, b)| seen.insert(b.url.clone()));
    Ok(found)
}

/// What is in a folder; `path`: its name and those of the folders it is in.
fn collect(folder: &serde_json::Value, path: &[String], found: &mut Vec<Foreign>) {
    for node in folder["children"].as_array().into_iter().flatten() {
        let name = node["name"].as_str().unwrap_or_default();
        if let Some(url) = node["url"].as_str().filter(|url| node["type"] == "url" && web(url)) {
            let added = node["date_added"].as_str().and_then(|t| t.parse().ok()).map_or(0, seconds);
            found.push((path.to_vec(), Bookmark::new(url.to_owned(), name.to_owned(), added)));
        }
        let name = if name.is_empty() { "Folder" } else { name };
        collect(node, &[path, &[name.to_owned()]].concat(), found);
    }
}

/// The pages visited after `since`, with their visits after it, and the time of the last one (both in
/// Chromium's time). So importing again adds only what is new: the other browser's count of a page goes
/// on growing, and adding all of it again would count the old visits twice.
fn history(folder: &Path, since: i64) -> Result<(Vec<Visit>, i64), Box<dyn Error>> {
    let mut until = since;
    let sql = "SELECT id, url, title, visit_count, last_visit_time FROM urls WHERE hidden = 0 AND last_visit_time > ?1";
    let visits = rows(&folder.join(HISTORY), sql, &[since], |db, row| {
        let url: String = row.get("url")?;
        let last: i64 = row.get("last_visit_time")?;
        until = until.max(last);
        let mut visits: i64 = row.get("visit_count")?;
        if since > 0 {
            // At least one: the last visit is new.
            let new = db.query_row("SELECT COUNT(*) FROM visits WHERE url = ?1 AND visit_time > ?2", [row.get("id")?, since], |r| r.get(0)).unwrap_or(1);
            visits = visits.min(new).max(1);
        }
        Ok(Visit { url, title: row.get::<_, Option<String>>("title")?.unwrap_or_default(), visits: visits.clamp(0, u32::MAX as i64) as u32, last: seconds(last), new: false })
    })?;
    Ok((visits.into_iter().filter(|v| web(&v.url)).collect(), until))
}

/// A login as the other browser keeps it: the password encrypted.
struct Sealed {
    origin: String,
    username: String,
    password: Vec<u8>,
    saved: u64,
    used: u64,
}

/// The logins of both files, the last used first.
fn logins(folder: &Path) -> Result<Vec<Sealed>, Box<dyn Error>> {
    let mut found = vec![];
    // Windows locks their key in a way of its own, which is not read yet: none are promised.
    for file in LOGINS.into_iter().filter(|_| !cfg!(windows)) {
        let sql = "SELECT * FROM logins WHERE blacklisted_by_user = 0 AND scheme = 0 AND length(password_value) > 0";
        found.extend(rows(&folder.join(file), sql, &[], |_, row| {
            // Not every version has these.
            let time = |column| row.get(column).map_or(0, seconds);
            // Android apps have logins, too.
            let Some(origin) = passwords::origin(&row.get::<_, String>("origin_url")?) else { return Ok(None) };
            let username = row.get::<_, Option<String>>("username_value")?.unwrap_or_default();
            Ok(Some(Sealed { origin, username, password: row.get("password_value")?, saved: time("date_created"), used: time("date_last_used") }))
        })?);
    }
    let mut found: Vec<Sealed> = found.into_iter().flatten().collect();
    found.sort_by_key(|l| std::cmp::Reverse(l.used.max(l.saved)));
    Ok(found)
}

/// Reads a database of the other browser; nothing if there is no such file. Rows that make no sense are
/// left out.
fn rows<T>(file: &Path, sql: &str, parameters: &[i64], mut read: impl FnMut(&Connection, &Row) -> rusqlite::Result<T>) -> Result<Vec<T>, Box<dyn Error>> {
    if !file.exists() {
        return Ok(vec![]);
    }
    let copy = Copied::of(file)?;
    // To write as well: what the other browser was just changing is completed or undone, in the copy.
    let db = Connection::open_with_flags(copy.0.join("data"), OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    let mut statement = db.prepare(sql)?;
    let mut rows = statement.query(rusqlite::params_from_iter(parameters))?;
    let mut found = vec![];
    while let Some(row) = rows.next()? {
        found.extend(read(&db, row));
    }
    Ok(found)
}

/// A folder only we may enter, in memory (on macOS there is no such place: among the user's temporary
/// files), with a copy of a database. Gone with this value.
struct Copied(PathBuf);

/// The folders' names begin with this, then comes our process number.
fn copies() -> String {
    format!("{}-import-", crate::ID)
}

fn temporary() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") { Some(std::env::temp_dir()) } else { std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) }
}

impl Copied {
    fn of(file: &Path) -> Result<Self, Box<dyn Error>> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let folder = temporary().ok_or("no folder for temporary files")?.join(format!("{}{}-{}", copies(), std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        private_folder(&folder)?;
        let copy = Self(folder);
        // The changes not yet in the file itself lie next to it.
        let parts = ["", "-journal", "-wal"].map(|end| {
            let mut from = file.as_os_str().to_owned();
            from.push(end);
            (PathBuf::from(from), copy.0.join(format!("data{end}")))
        });
        let state = || parts.each_ref().map(|(from, _)| std::fs::metadata(from).ok().map(|m| (m.len(), m.modified().ok())));
        // Once more if the other browser wrote meanwhile: the parts would not fit together.
        for _ in 0..5 {
            let before = state();
            for (from, to) in &parts {
                let _ = std::fs::remove_file(to);
                match std::fs::copy(from, to) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                    _ => {}
                }
            }
            if state() == before {
                return Ok(copy);
            }
        }
        Err("it keeps changing".into())
    }
}

impl Drop for Copied {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            eprintln!("import: a copy could not be deleted: {e}");
        }
    }
}

/// One that only the user may enter. (On Windows the user's own folders are that already.)
pub fn private_folder(path: &Path) -> std::io::Result<()> {
    #[cfg_attr(windows, allow(unused_mut))]
    let mut make = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    make.create(path)
}

#[cfg(unix)]
fn alive(process: i32) -> bool {
    // SAFETY: no signal is sent, only asked whether one could be.
    unsafe { libc::kill(process, 0) == 0 }
}
#[cfg(windows)]
use crate::windows::alive;

/// Deletes copies left by a browser that ended in the middle of reading them.
fn clean_up() {
    if let Some(folder) = temporary() {
        remove_left(&folder, &copies());
    }
}

/// Deletes the folders of browsers that did not get to it, named after `prefix` with their process's number.
pub fn remove_left(folder: &Path, prefix: &str) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(process) = name.to_str().and_then(|n| n.strip_prefix(prefix)?.split('-').next()?.parse().ok()) else { continue };
        if !alive(process) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Where other browsers keep the key to their passwords. Which one they use is a setting of theirs, and an
/// older key may lie in another one.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Keyring {
    /// KDE's own, by its version.
    #[cfg(target_os = "linux")]
    KWallet(u8),
    /// The one common to all desktops.
    #[cfg(target_os = "linux")]
    SecretService,
    #[cfg(target_os = "macos")]
    Keychain,
    /// Windows locks them; not read yet.
    #[cfg(windows)]
    Locked,
}

/// How passwords begin whose key is there, and how many rounds make that key of the secret.
const KEPT: &[u8] = if MAC { b"v10" } else { b"v11" };
const ROUNDS: u32 = if MAC { 1003 } else { 1 };

#[cfg(windows)]
const KEYRINGS: [Keyring; 1] = [Keyring::Locked];
#[cfg(target_os = "macos")]
const KEYRINGS: [Keyring; 1] = [Keyring::Keychain];
#[cfg(target_os = "linux")]
const KEYRINGS: [Keyring; 3] = [Keyring::KWallet(6), Keyring::KWallet(5), Keyring::SecretService];

/// Why passwords stay closed; the last one says the most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Refusal {
    Missing,
    Unfit,
    Unusable,
    Locked,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let keyring = passwords::KEYRING;
        match self {
            Refusal::Missing => write!(f, "{keyring} does not have their key"),
            Refusal::Unfit => f.write_str("their key does not fit"),
            Refusal::Unusable => write!(f, "{keyring} cannot be used"),
            Refusal::Locked => write!(f, "{keyring} was not unlocked"),
        }
    }
}

impl Refusal {
    fn unusable(e: impl fmt::Display) -> Self {
        eprintln!("import: keyring: {e}");
        Refusal::Unusable
    }
}

/// Asks one keyring after the other, only as long as there are passwords that need another key: each may
/// have a question for the user. What they gave, and why none of it opens anything, if so.
fn secrets(sealed: &[Sealed], mut ask: impl FnMut(Keyring) -> Result<Vec<Vec<u8>>, Refusal>) -> (Vec<Vec<u8>>, Option<Refusal>) {
    let kept: Vec<&[u8]> = sealed.iter().filter_map(|l| l.password.strip_prefix(KEPT)).collect();
    let closed = |secrets: &[Vec<u8>]| {
        let keys = kept_keys(secrets);
        kept.iter().filter(|p| unseal(p, &keys).is_none()).count()
    };
    let (mut secrets, mut refusal) = (vec![], None);
    for keyring in KEYRINGS {
        if closed(&secrets) == 0 {
            break;
        }
        let why = match ask(keyring) {
            Ok(found) => {
                secrets.extend(found);
                Refusal::Unfit
            }
            Err(why) => why,
        };
        refusal = refusal.max(Some(why));
    }
    let refusal = refusal.filter(|_| closed(&secrets) == kept.len());
    (secrets, refusal)
}

impl Keyring {
    /// The secrets it has for this browser, or why we cannot have them.
    async fn secrets(self, owner: Owner) -> Result<Vec<Vec<u8>>, Refusal> {
        match self {
            #[cfg(windows)]
            Keyring::Locked => {
                let _ = owner;
                Err(Refusal::Unusable)
            }
            #[cfg(target_os = "macos")]
            Keyring::Keychain => {
                /// `errSecUserCanceled`, `errSecAuthFailed`: the user said no.
                const NO: [i32; 2] = [-128, -25293];
                let name = owner.wallet[0];
                match crate::macos::secret(&format!("{name} Safe Storage"), name) {
                    Ok(secret) => Ok(vec![secret.ok_or(Refusal::Missing)?]),
                    Err(e) if NO.contains(&e.code()) => Err(Refusal::Locked),
                    Err(e) => Err(Refusal::unusable(e)),
                }
            }
            #[cfg(target_os = "linux")]
            Keyring::KWallet(version) => kwallet(version, owner.wallet).await.unwrap_or_else(|e| Err(Refusal::unusable(e))),
            #[cfg(target_os = "linux")]
            Keyring::SecretService => secret_service(owner.application).await.map_err(|e| match e {
                oo7::dbus::Error::Dismissed => Refusal::Locked,
                e => Refusal::unusable(e),
            })?.ok_or(Refusal::Missing),
        }
    }
}

#[cfg(target_os = "linux")]
async fn secret_service(application: &str) -> Result<Option<Vec<Vec<u8>>>, oo7::dbus::Error> {
    let service = oo7::dbus::Service::new().await?;
    let collection = service.default_collection().await?;
    if collection.is_locked().await? {
        collection.unlock(None).await?;
    }
    let mut secrets = vec![];
    for item in collection.search_items(&[("xdg:schema", "chrome_libsecret_os_crypt_password_v2"), ("application", application)]).await? {
        if item.is_locked().await? {
            item.unlock(None).await?;
        }
        secrets.push(item.secret().await?.as_bytes().to_vec());
    }
    Ok(Some(secrets).filter(|s| !s.is_empty()))
}

#[cfg(target_os = "linux")]
#[zbus::proxy(interface = "org.kde.KWallet")]
trait KWallet {
    #[zbus(name = "isEnabled")]
    fn is_enabled(&self) -> zbus::Result<bool>;
    /// The name of the wallet for such things.
    #[zbus(name = "networkWallet")]
    fn network_wallet(&self) -> zbus::Result<String>;
    #[zbus(name = "folderDoesNotExist")]
    fn folder_does_not_exist(&self, wallet: &str, folder: &str) -> zbus::Result<bool>;
    #[zbus(name = "keyDoesNotExist")]
    fn key_does_not_exist(&self, wallet: &str, folder: &str, key: &str) -> zbus::Result<bool>;
    /// Answers once the user has; below zero: they refused.
    #[zbus(name = "open")]
    fn open(&self, wallet: &str, window: i64, program: &str) -> zbus::Result<i32>;
    #[zbus(name = "readPassword")]
    fn read_password(&self, handle: i32, folder: &str, key: &str, program: &str) -> zbus::Result<String>;
    #[zbus(name = "close")]
    fn close(&self, handle: i32, force: bool, program: &str) -> zbus::Result<i32>;
}

/// Opens the wallet only if the key is in it: whether it is can be asked without.
#[cfg(target_os = "linux")]
async fn kwallet(version: u8, owners: &[&str]) -> zbus::Result<Result<Vec<Vec<u8>>, Refusal>> {
    let bus = zbus::Connection::session().await?;
    let service = format!("org.kde.kwalletd{version}");
    // Calling it would start it where it is installed; elsewhere there is nothing to ask.
    let names = zbus::fdo::DBusProxy::new(&bus).await?;
    if !names.name_has_owner(service.as_str().try_into()?).await? && !names.list_activatable_names().await?.iter().any(|n| n.as_str() == service) {
        return Ok(Err(Refusal::Missing));
    }
    let wallet = KWalletProxy::builder(&bus).destination(service).path(format!("/modules/kwalletd{version}")).build().await?;
    if !wallet.is_enabled().await? {
        return Ok(Err(Refusal::Missing));
    }
    let name = wallet.network_wallet().await?;
    let mut places = vec![];
    for owner in owners {
        let place = (format!("{owner} Keys"), format!("{owner} Safe Storage"));
        if !wallet.folder_does_not_exist(&name, &place.0).await? && !wallet.key_does_not_exist(&name, &place.0, &place.1).await? {
            places.push(place);
        }
    }
    if places.is_empty() {
        return Ok(Err(Refusal::Missing));
    }
    let handle = wallet.open(&name, 0, crate::NAME).await?;
    if handle < 0 {
        return Ok(Err(Refusal::Locked));
    }
    let mut secrets = vec![];
    for (folder, key) in &places {
        secrets.push(wallet.read_password(handle, folder, key, crate::NAME).await);
    }
    let _ = wallet.close(handle, false, crate::NAME).await;
    let secrets: Vec<_> = secrets.into_iter().collect::<zbus::Result<Vec<_>>>()?.into_iter().filter(|s| !s.is_empty()).map(String::into_bytes).collect();
    Ok(if secrets.is_empty() { Err(Refusal::Missing) } else { Ok(secrets) })
}

/// The logins that open, each once (the last used one), and how many do not.
fn unseal_all(sealed: Vec<Sealed>, secrets: &[Vec<u8>]) -> (Vec<Login>, usize) {
    let (fixed, kept) = ([key(b"peanuts"), key(b"")], kept_keys(secrets));
    let (mut open, mut seen, mut failed) = (vec![], HashSet::new(), HashSet::new());
    for l in sealed {
        let id = (l.origin.clone(), l.username.clone());
        let password = match l.password.split_at_checked(3) {
            Some((KEPT, rest)) => unseal(rest, &kept),
            Some((b"v10", rest)) => unseal(rest, &fixed),
            _ => None,
        };
        match password {
            Some(password) => {
                if seen.insert(id) {
                    open.push(Login { origin: l.origin, username: l.username, password, saved: l.saved, used: l.used });
                }
            }
            None => drop(failed.insert(id)),
        }
    }
    let failed = failed.difference(&seen).count();
    (open, failed)
}

/// The keys to try where the key is in a keyring. Chromium has written some passwords with an empty
/// secret by mistake, and tries that, too.
fn kept_keys(secrets: &[Vec<u8>]) -> Vec<[u8; 16]> {
    secrets.iter().map(|s| key(s)).chain([key(b"")]).collect()
}

fn key(secret: &[u8]) -> [u8; 16] {
    let mut key = [0; 16];
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(secret, b"saltysalt", ROUNDS, &mut key);
    key
}

/// With the first key that gives a text.
fn unseal(sealed: &[u8], keys: &[[u8; 16]]) -> Option<String> {
    keys.iter().find_map(|key| {
        let mut data = sealed.to_vec();
        let plain = cbc::Decryptor::<Aes128>::new(key.into(), &[b' '; 16].into()).decrypt_padded::<Pkcs7>(&mut data).ok()?;
        std::str::from_utf8(plain).ok().filter(|p| !p.is_empty()).map(str::to_owned)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::prelude::*;

    /// 2026-01-01 00:00:00 in Chromium's time.
    const T: i64 = 13_411_699_200_000_000;

    /// A folder for a test, deleted at its end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("browser-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn sealed(origin: &str, username: &str, prefix: &str, base64: &str) -> Sealed {
        let password = [prefix.as_bytes(), &BASE64_STANDARD.decode(base64).unwrap()].concat();
        Sealed { origin: origin.into(), username: username.into(), password, saved: 0, used: 0 }
    }

    // Made with openssl, K being the key of the secret ("peanuts", and the one in `decrypts`):
    //   K=$(openssl kdf -binary -keylen 16 -kdfopt digest:SHA1 -kdfopt pass:SECRET -kdfopt salt:saltysalt -kdfopt iter:1 PBKDF2 | xxd -p)
    //   printf %s TEXT | openssl enc -aes-128-cbc -K $K -iv 20202020202020202020202020202020 | base64
    #[cfg(target_os = "linux")]
    const V10: &str = "5zbdQqMeUxHUUa3wlnFVwg==";
    #[cfg(target_os = "linux")]
    const V11: &str = "AT/9oeyvak1fOioyxpwCu0vX2hZtZTnj1FTFG7gaLB8=";
    #[cfg(target_os = "linux")]
    const SECRET: &[u8] = b"c2VjcmV0IG9mIGEgdGVzdA==";

    #[cfg(target_os = "macos")]
    #[test]
    fn decrypts_macos() {
        // As below, with iter:1003, of the secret "SECRET".
        let (open, failed) = unseal_all(vec![sealed("https://a.com", "me", "v10", "w5UIS8jW6feI9pTyoG1aFA==")], &[b"SECRET".to_vec()]);
        assert_eq!((open[0].password.as_str(), failed), ("pass word", 0));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn decrypts() {
        let all = || vec![sealed("https://a.com", "me", "v10", V10), sealed("https://b.org", "me", "v11", V11), sealed("https://c.net", "me", "v99", V10)];
        let (open, failed) = unseal_all(all(), &[SECRET.to_vec()]);
        assert_eq!(open.iter().map(|l| l.password.as_str()).collect::<Vec<_>>(), ["correct horse", "zażółć gęślą jaźń"]);
        assert_eq!(failed, 1);
        // Without the keyring's key, the others still open.
        let (open, failed) = unseal_all(all(), &[]);
        assert_eq!((open.len(), failed), (1, 2));
        // The key of an empty secret, as Chromium's sources have it.
        assert_eq!(key(b""), [0xd0, 0xd0, 0xec, 0x9c, 0x7d, 0x77, 0xd4, 0x3a, 0xc5, 0x41, 0x87, 0xfa, 0x48, 0x18, 0xd1, 0x7f]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn asks_until_a_key_fits() {
        let all = || vec![sealed("https://a.com", "me", "v10", V10), sealed("https://b.org", "me", "v11", V11)];
        // Who was asked, what came of it, and how many passwords open.
        let import = |sealed: Vec<Sealed>, answers: [Result<&[u8], Refusal>; 3]| {
            let mut asked = 0;
            let (secrets, refusal) = secrets(&sealed, |keyring| {
                assert_eq!(keyring, KEYRINGS[asked]);
                asked += 1;
                answers[asked - 1].map(|s| vec![s.to_vec()])
            });
            (asked, refusal, unseal_all(sealed, &secrets).0.len())
        };
        use Refusal::*;
        // An older key first, the right one after it.
        assert_eq!(import(all(), [Ok(b"older"), Err(Missing), Ok(SECRET)]), (3, None, 2));
        // The first one fits: nobody else is asked.
        assert_eq!(import(all(), [Ok(SECRET), Err(Locked), Err(Locked)]), (1, None, 2));
        assert_eq!(import(all(), [Err(Missing), Err(Missing), Err(Missing)]), (3, Some(Missing), 1));
        assert_eq!(import(all(), [Ok(b"older"), Err(Missing), Err(Missing)]), (3, Some(Unfit), 1));
        assert_eq!(import(all(), [Err(Locked), Err(Missing), Ok(b"older")]), (3, Some(Locked), 1));
        // Nothing needs a key from there.
        assert_eq!(import(vec![sealed("https://a.com", "me", "v10", V10)], [Err(Locked); 3]), (0, None, 1));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn one_login_per_site_and_name() {
        // A copy that does not open is no loss if another one does.
        let (open, failed) = unseal_all(vec![sealed("https://a.com", "me", "v99", V10), sealed("https://a.com", "me", "v10", V10), sealed("https://a.com", "me", "v10", V10)], &[]);
        assert_eq!((open.len(), failed), (1, 0));
    }

    #[test]
    fn times() {
        assert_eq!(seconds(T), 1_767_225_600);
        assert_eq!(seconds(0), 0);
    }

    #[test]
    fn reads_bookmarks_in_folders() {
        let folder = Folder::new("import-bookmarks");
        let url = |url: &str| serde_json::json!({ "type": "url", "name": "A page", "url": url, "date_added": T.to_string() });
        let inner = serde_json::json!({ "type": "folder", "name": "Inner", "children": [url("https://b.org/"), url("https://a.com/"), url("javascript:alert(1)")] });
        let all = serde_json::json!({ "version": 1, "roots": {
            "bookmark_bar": { "type": "folder", "children": [url("https://a.com/"), inner] },
            "other": { "type": "folder", "children": [url("http://c.net/")] },
            "trash": { "type": "folder", "children": [url("https://gone.com/")] },
        } });
        std::fs::write(folder.0.join(BOOKMARKS), all.to_string()).unwrap();
        let found = bookmarks(&folder.0).unwrap();
        let found_in: Vec<_> = found.iter().map(|(path, b)| (path.join("/"), b.url.as_str())).collect();
        assert_eq!(found_in, [(String::new(), "https://a.com/"), ("Inner".into(), "https://b.org/"), ("Other bookmarks".into(), "http://c.net/")]);
        assert_eq!((found[0].1.title.as_str(), found[0].1.added), ("A page", 1_767_225_600));
        std::fs::write(folder.0.join(BOOKMARKS), "{").unwrap();
        assert!(bookmarks(&folder.0).is_err());
    }

    #[test]
    fn importing_twice_changes_nothing() {
        let folder = Folder::new("import-history");
        let db = Connection::open(folder.0.join(HISTORY)).unwrap();
        db.execute_batch(&format!(
            "CREATE TABLE urls (id INTEGER PRIMARY KEY, url LONGVARCHAR, title LONGVARCHAR, visit_count INTEGER, last_visit_time INTEGER, hidden INTEGER);
             CREATE TABLE visits (id INTEGER PRIMARY KEY, url INTEGER, visit_time INTEGER);
             INSERT INTO urls VALUES (1, 'https://a.com/', 'Theirs', 5, {T}, 0), (2, 'https://b.org/', 'B', 2, {T} - 9, 0), (3, 'https://frame.com/', '', 1, {T}, 1), (4, 'chrome://settings/', '', 1, {T}, 0);
             INSERT INTO visits VALUES (1, 1, {T}), (2, 2, {T} - 9);"
        ))
        .unwrap();
        let mut here = places::Places::default();
        let ours = Visit { url: "https://a.com/".into(), title: "Ours".into(), visits: 3, last: 100, new: false };
        here.add_history("ours", vec![ours], 0);
        let import = |here: &mut places::Places| {
            let (visits, until) = history(&folder.0, here.imported_until("theirs")).unwrap();
            here.add_history("theirs", visits, until);
            serde_json::to_value(&*here).unwrap()
        };
        let once = import(&mut here);
        let page = |url: &str, title: &str, visits: u32, last: u64| serde_json::json!({ "url": url, "title": title, "visits": visits, "last": last });
        assert_eq!(once["history"], serde_json::json!([page("https://a.com/", "Ours", 8, seconds(T)), page("https://b.org/", "B", 2, seconds(T - 9))]));
        assert_eq!(import(&mut here), once);
        // Two more visits there: those two are added, not all seven.
        db.execute_batch(&format!("UPDATE urls SET visit_count = 7, last_visit_time = {T} + 2000000 WHERE id = 1; INSERT INTO visits VALUES (3, 1, {T} + 1000000), (4, 1, {T} + 2000000);")).unwrap();
        assert_eq!(import(&mut here)["history"][0], page("https://a.com/", "Ours", 10, seconds(T) + 2));

    }

    #[test]
    fn bookmarks_get_their_folders() {
        use places::{BAR, Item};
        fn shown(p: &places::Places, folder: u64) -> String {
            let one = |i: &Item| match i {
                Item::Page(b) => b.url.clone(),
                Item::Folder(f) => format!("{}({})", f.name, shown(p, f.id)),
            };
            p.items(folder).iter().map(one).collect::<Vec<_>>().join(" ")
        }
        let theirs = || ["News a", "News b", " c", "Work/Deep d", "News e"].map(|l| l.split_once(' ').unwrap()).map(|(path, url)| (path.split('/').filter(|n| !n.is_empty()).map(str::to_owned).collect(), Bookmark::new(url.into(), String::new(), 1))).to_vec();
        let mut new = places::Places::default();
        assert_eq!(new.add_bookmarks(theirs()), (5, 0));
        assert_eq!(shown(&new, BAR), "News(a b e) c Work(Deep(d))");
        assert_eq!(new.add_bookmarks(theirs()), (0, 0));
        // Imported once before there were folders; b is in a folder of the user's own, f only here.
        let mut here = places::Places::default();
        here.add_bookmarks(["a", "b", "c", "d", "f"].map(|url| (vec![], Bookmark::new(url.into(), String::new(), 1))).to_vec());
        let mine = here.add_folder("Mine", BAR);
        here.put(&places::Which::Page("b".into()), mine, 0);
        assert_eq!(here.add_bookmarks(theirs()), (1, 2));
        assert_eq!(shown(&here, BAR), "News(a e) c Work(Deep(d)) f Mine(b)");
        assert_eq!(here.add_bookmarks(theirs()), (0, 0));
    }

    /// What the other browser has written only to its log (-wal) so far counts, and its files stay as they are.
    #[test]
    fn reads_while_the_other_browser_runs() {
        let folder = Folder::new("import-running");
        let profile = folder.0.join("chromium/Default");
        std::fs::create_dir_all(&profile).unwrap();
        let db = Connection::open(profile.join(LOGINS[0])).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0; PRAGMA locking_mode = EXCLUSIVE;
             CREATE TABLE logins (origin_url VARCHAR, signon_realm VARCHAR, username_value VARCHAR, password_value BLOB, blacklisted_by_user INTEGER, scheme INTEGER);
             INSERT INTO logins VALUES ('https://a.com/login', 'https://a.com/', 'me', x'763130', 0, 0), ('https://a.com/', 'https://a.com/', 'me', x'763130', 0, 0),
                ('https://never.com/', 'https://never.com/', '', x'', 1, 0), ('https://b.org/', 'https://b.org/', 'me', x'763130', 0, 1), ('android://x@app/', '', 'me', x'763130', 0, 0);",
        )
        .unwrap();
        let files = || {
            let mut all: Vec<_> = std::fs::read_dir(&profile).unwrap().flatten().map(|e| (e.file_name(), std::fs::read(e.path()).unwrap())).collect();
            all.sort();
            all
        };
        let before = files();
        let found = found_in(&folder.0);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].counts), ("Chromium", Counts { passwords: 1, ..Counts::default() }));
        assert!(files() == before);
    }

    #[test]
    fn several_profiles_have_their_names() {
        let folder = Folder::new("import-profiles");
        for (name, preferences) in [("Default", r#"{"profile":{"name":"Work"}}"#), ("Profile 2", "{}"), ("Guest Profile", "{}")] {
            let profile = folder.0.join("BraveSoftware/Brave-Origin-Nightly").join(name);
            std::fs::create_dir_all(&profile).unwrap();
            std::fs::write(profile.join("Preferences"), preferences).unwrap();
            std::fs::write(profile.join(BOOKMARKS), "{}").unwrap();
        }
        let names: Vec<_> = found_in(&folder.0).into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Brave Origin Nightly (Work)", "Brave Origin Nightly (Profile 2)"]);
    }

    #[test]
    fn says_what_came() {
        let counts = Counts { bookmarks: 12, pages: 13_668, passwords: 1 };
        assert_eq!(summary(counts, 0, 3), "Imported 12 bookmarks, 13,668 pages of history, 1 password. 3 passwords were already here.");
        assert_eq!(summary(Counts { pages: 1, ..Counts::default() }, 1, 0), "Imported 1 page of history. 1 bookmark was moved into its folder.");
        assert_eq!(summary(Counts::default(), 0, 1), "Nothing new to import. 1 password was already here.");
        assert_eq!(summary(Counts::default(), 3, 0), "3 bookmarks were moved into their folders.");
    }
}
