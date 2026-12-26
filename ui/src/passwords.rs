//! Saved passwords, on this computer only: one file, encrypted with a key that the desktop's keyring
//! (Secret Service: KWallet, GNOME Keyring; on macOS the Keychain) keeps. Without the keyring nothing is saved: a key next
//! to the file would protect nothing.

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
#[cfg(target_os = "linux")]
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Login {
    /// Where it is used: scheme and host ("https://example.com").
    pub origin: String,
    pub username: String,
    pub password: String,
    /// Seconds since 1970.
    pub saved: u64,
    pub used: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Book {
    logins: Vec<Login>,
    /// Sites (origins) where the user said never.
    never: Vec<String>,
}

pub enum Status {
    /// The keyring has not answered yet.
    Opening,
    Open,
    /// Why there is no saving.
    Closed(String),
}

struct Store {
    key: Option<[u8; 32]>,
    book: Book,
    status: Status,
}

static STORE: Mutex<Store> = Mutex::new(Store { key: None, book: Book { logins: vec![], never: vec![] }, status: Status::Opening });

fn file() -> PathBuf {
    crate::chromium::data_dir().with_file_name("passwords")
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default()
}

/// Asks the keyring for the key (made the first time), then reads the file. In the background: the
/// keyring may ask the user to unlock it. `done` runs once it is decided.
pub fn open(done: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .name("passwords".into())
        .spawn(move || {
            // No file, nothing to open: the keyring is asked once there is something to save.
            let result = if file().exists() {
                async_io::block_on(key(false)).and_then(|key| Ok((Some(key), read(&key)?)))
            } else {
                Ok((None, Book::default()))
            };
            let mut store = STORE.lock().unwrap();
            match result {
                Ok((key, book)) => (store.key, store.book, store.status) = (key, book, Status::Open),
                Err(why) => store.status = Status::Closed(why),
            }
            drop(store);
            done();
        })
        .expect("passwords thread");
}

/// The keyring, as the user knows it.
pub const KEYRING: &str = if cfg!(target_os = "macos") { "your Keychain" } else if cfg!(windows) { "Windows" } else { "your desktop's keyring" };

/// Next to the passwords, locked by Windows for this user on this computer.
#[cfg(windows)]
async fn key(create: bool) -> Result<[u8; 32], String> {
    let place = file().with_extension("key");
    match std::fs::read(&place) {
        Ok(locked) => return crate::windows::unlock(&locked)?.try_into().map_err(|_| "the key to the saved passwords is damaged".to_owned()),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
        Err(_) => {}
    }
    // A new key, only if there is no file it would have to open.
    if !create || file().exists() {
        return Err("the key to the saved passwords is gone".into());
    }
    let mut key = [0; 32];
    getrandom::fill(&mut key).map_err(|e| e.to_string())?;
    std::fs::write(place, crate::windows::lock(&key)?).map_err(|e| e.to_string())?;
    Ok(key)
}

#[cfg(target_os = "macos")]
async fn key(create: bool) -> Result<[u8; 32], String> {
    const NAME: &str = "saved passwords";
    let no = |e: security_framework::base::Error| format!("the Keychain cannot be used ({e})");
    if let Some(key) = crate::macos::secret(crate::ID, NAME).map_err(no)? {
        return key.as_slice().try_into().map_err(|_| "the key in the Keychain is damaged".to_owned());
    }
    // A new key, only if there is no file it would have to open.
    if !create || file().exists() {
        return Err("the key to the saved passwords is no longer in the Keychain".into());
    }
    let mut key = [0; 32];
    getrandom::fill(&mut key).map_err(|e| e.to_string())?;
    crate::macos::keep_secret(crate::ID, NAME, &key).map_err(no)?;
    Ok(key)
}

#[cfg(target_os = "linux")]
async fn key(create: bool) -> Result<[u8; 32], String> {
    let no = |e: oo7::dbus::Error| format!("the keyring cannot be used ({e})");
    let service = oo7::dbus::Service::new().await.map_err(no)?;
    let collection = service.default_collection().await.map_err(no)?;
    if collection.is_locked().await.map_err(no)? {
        collection.unlock(None).await.map_err(no)?;
    }
    let attributes = HashMap::from([("application", crate::ID.to_owned()), ("purpose", "passwords".to_owned())]);
    let found = collection.search_items(&attributes).await.map_err(no)?;
    if let Some(item) = found.first() {
        if item.is_locked().await.map_err(no)? {
            item.unlock(None).await.map_err(no)?;
        }
        let secret = item.secret().await.map_err(no)?;
        return secret.as_bytes().try_into().map_err(|_| "the key in the keyring is damaged".to_owned());
    }
    // A new key, only if there is no file it would have to open.
    if !create || file().exists() {
        return Err("the key to the saved passwords is no longer in the keyring".into());
    }
    let mut key = [0; 32];
    getrandom::fill(&mut key).map_err(|e| e.to_string())?;
    let label = format!("{} saved passwords", crate::NAME);
    collection.create_item(&label, &attributes, &key[..], true, None).await.map_err(no)?;
    Ok(key)
}

fn read(key: &[u8; 32]) -> Result<Book, String> {
    let data = match std::fs::read(file()) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Book::default()),
        Err(e) => return Err(format!("the passwords cannot be read: {e}")),
    };
    if data.len() < 24 {
        return Err("the passwords file is damaged".into());
    }
    let (nonce, sealed) = data.split_at(24);
    let plain = XChaCha20Poly1305::new(key.into()).decrypt(XNonce::from_slice(nonce), sealed).map_err(|_| "the passwords file does not open with the keyring's key".to_owned())?;
    serde_json::from_slice(&plain).map_err(|_| "the passwords file is damaged".into())
}

fn write(store: &Store) -> Result<(), String> {
    let Some(key) = &store.key else { return Err("no key".into()) };
    let plain = serde_json::to_vec(&store.book).map_err(|e| e.to_string())?;
    let mut nonce = [0; 24];
    getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
    let sealed = XChaCha20Poly1305::new(key.into()).encrypt(XNonce::from_slice(&nonce), &plain[..]).map_err(|e| e.to_string())?;
    let path = file();
    let tmp = path.with_extension("tmp");
    let mut data = nonce.to_vec();
    data.extend(sealed);
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    {
        use std::io::Write;
        let mut how = std::fs::OpenOptions::new();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
        let mut f = how.write(true).create(true).truncate(true).open(&tmp).map_err(|e| e.to_string())?;
        f.write_all(&data).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
    }
    std::fs::rename(tmp, path).map_err(|e| e.to_string())
}

/// Has the keyring make the key, if there is none yet. One at a time: a second key would replace the first.
fn first_key() -> Result<(), String> {
    static MAKING: Mutex<()> = Mutex::new(());
    let _one = MAKING.lock().unwrap();
    if STORE.lock().unwrap().key.is_none() {
        let key = async_io::block_on(key(true))?;
        STORE.lock().unwrap().key = Some(key);
    }
    Ok(())
}

fn save(store: &Store) {
    if store.key.is_none() {
        // The first one: the keyring makes a key (and may ask to be unlocked), in the background.
        std::thread::spawn(|| {
            let made = first_key();
            let mut store = STORE.lock().unwrap();
            match made {
                Ok(()) => {
                    if let Err(e) = write(&store) {
                        eprintln!("passwords not saved: {e}");
                    }
                }
                Err(why) => {
                    eprintln!("passwords cannot be saved: {why}");
                    store.status = Status::Closed(why);
                }
            }
        });
        return;
    }
    if let Err(e) = write(store) {
        eprintln!("passwords not saved: {e}");
    }
}

pub fn status() -> Result<(), String> {
    match &STORE.lock().unwrap().status {
        Status::Open => Ok(()),
        Status::Opening => Err("the keyring has not answered yet".into()),
        Status::Closed(why) => Err(why.clone()),
    }
}

/// The logins for a page's origin, most recently used first.
pub fn for_origin(origin: &str) -> Vec<Login> {
    let store = STORE.lock().unwrap();
    let mut found: Vec<Login> = store.book.logins.iter().filter(|l| l.origin == origin).cloned().collect();
    found.sort_by_key(|l| std::cmp::Reverse(l.used.max(l.saved)));
    found
}

/// The names of a page's logins that begin with what has been typed.
pub fn names(origin: &str, typed: &str) -> Vec<String> {
    let typed = typed.to_lowercase();
    for_origin(origin).into_iter().map(|l| l.username).filter(|n| n.to_lowercase().starts_with(&typed)).collect()
}

pub fn all() -> Vec<Login> {
    let mut all = STORE.lock().unwrap().book.logins.clone();
    all.sort_by(|a, b| (&a.origin, &a.username).cmp(&(&b.origin, &b.username)));
    all
}

/// What saving these would do: `None` if it is known already, or the user said never.
pub fn news(origin: &str, username: &str, password: &str) -> Option<bool> {
    let store = STORE.lock().unwrap();
    if !matches!(store.status, Status::Open) || store.book.never.iter().any(|n| n == origin) || password.is_empty() {
        return None;
    }
    match store.book.logins.iter().find(|l| l.origin == origin && l.username == username) {
        Some(l) if l.password == password => None,
        // `true`: a new password for a known login.
        Some(_) => Some(true),
        None => Some(false),
    }
}

pub fn keep(origin: String, username: String, password: String) {
    let mut store = STORE.lock().unwrap();
    let t = now();
    match store.book.logins.iter_mut().find(|l| l.origin == origin && l.username == username) {
        Some(l) => (l.password, l.saved) = (password, t),
        None => store.book.logins.push(Login { origin, username, password, saved: t, used: 0 }),
    }
    save(&store);
}

impl Book {
    /// Adds the logins whose site and name are not here yet; how many.
    fn add(&mut self, logins: Vec<Login>) -> usize {
        let before = self.logins.len();
        for l in logins {
            if !self.logins.iter().any(|k| k.origin == l.origin && k.username == l.username) {
                self.logins.push(l);
            }
        }
        self.logins.len() - before
    }
}

/// Keeps logins from another browser; what is here already stays. How many are new, and how many were here.
/// The keyring may ask the user to unlock it: not for the UI's thread.
pub fn import(logins: Vec<Login>) -> Result<(usize, usize), String> {
    if logins.is_empty() {
        return Ok((0, 0));
    }
    status()?;
    first_key()?;
    let mut store = STORE.lock().unwrap();
    let (all, before) = (logins.len(), store.book.logins.len());
    let new = store.book.add(logins);
    if new > 0 {
        // Not on disk: then not here either, so that importing again can work.
        write(&store).inspect_err(|_| store.book.logins.truncate(before))?;
    }
    Ok((new, all - new))
}

pub fn never(origin: String) {
    let mut store = STORE.lock().unwrap();
    if !store.book.never.contains(&origin) {
        store.book.never.push(origin);
        save(&store);
    }
}

pub fn used(origin: &str, username: &str) {
    let mut store = STORE.lock().unwrap();
    if let Some(l) = store.book.logins.iter_mut().find(|l| l.origin == origin && l.username == username) {
        l.used = now();
        save(&store);
    }
}

pub fn forget(origin: &str, username: &str) {
    let mut store = STORE.lock().unwrap();
    store.book.logins.retain(|l| !(l.origin == origin && l.username == username));
    save(&store);
}

/// The scheme and host of an address, the unit passwords belong to.
pub fn origin(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.origin().ascii_serialization())
}

/// A new password nobody could guess: 20 letters, digits and signs.
pub fn generate() -> String {
    const CHARS: &[u8] = b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789-_!@#%";
    let mut bytes = [0u8; 64];
    let _ = getrandom::fill(&mut bytes);
    // Only bytes below the largest multiple of the alphabet's size: every sign equally likely.
    let limit = 256 - 256 % CHARS.len();
    bytes.iter().filter(|b| (**b as usize) < limit).take(20).map(|b| CHARS[*b as usize % CHARS.len()] as char).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_is_here_stays() {
        let login = |username: &str, password: &str| super::Login { origin: "https://a.com".into(), username: username.into(), password: password.into(), saved: 0, used: 0 };
        let mut book = super::Book { logins: vec![login("me", "ours")], never: vec![] };
        let theirs = || vec![login("me", "theirs"), login("other", "theirs")];
        assert_eq!((book.add(theirs()), book.add(theirs())), (1, 0));
        assert_eq!(book.logins, [login("me", "ours"), login("other", "theirs")]);
    }

    #[test]
    fn origins_and_new_passwords() {
        assert_eq!(super::origin("https://www.example.com/login?x=1").as_deref(), Some("https://www.example.com"));
        assert_eq!(super::origin("http://localhost:8080/a").as_deref(), Some("http://localhost:8080"));
        assert_eq!(super::origin("file:///etc/passwd"), None);
        let a = super::generate();
        assert_eq!(a.chars().count(), 20);
        assert_ne!(a, super::generate());
    }
}
