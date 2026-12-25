//! What is kept, as files. Each vault (what one person's browsers share) is a folder: `vault.json`, and one file for
//! each part, named after it and its version. A new version is written beside the old one, then `vault.json` names
//! it, then the old one goes: a crash at any moment leaves either all of the old or all of the new.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// One part, all parts of a vault together, and how many there may be.
pub const PART: usize = 8 << 20;
const VAULT: usize = 128 << 20;
const PARTS: usize = 400;

#[derive(Debug, PartialEq)]
pub enum No {
    /// No such vault, or not its token: the same answer, so that nobody can find out which there are.
    Unknown,
    /// Not the server's password.
    Password,
    /// As many people as `--most` allows.
    Crowded,
    /// It changed since the version named; here is what it is at (0: it is not there).
    Changed(u64),
    NotThere,
    Full,
    Disk,
}

impl From<std::io::Error> for No {
    fn from(e: std::io::Error) -> Self {
        eprintln!("disk: {e}");
        No::Disk
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Part {
    version: u64,
    size: usize,
}

#[derive(Debug, Serialize, Deserialize)]
struct Index {
    /// SHA-256 of the token, which is itself random and long.
    token: String,
    /// The number of the last change; each part's version is that of its own last one. They only grow, and follow the
    /// clock: after an old copy of the folder was put back, none comes twice either.
    count: u64,
    parts: BTreeMap<String, Part>,
}

pub struct Vault {
    folder: PathBuf,
    index: Mutex<Index>,
    /// The count, for those who wait for a change. Closed when the vault is deleted.
    news: tokio::sync::watch::Sender<u64>,
}

pub struct Store {
    folder: PathBuf,
    password: String,
    most: usize,
    /// Those used since the start.
    vaults: Mutex<HashMap<String, Arc<Vault>>>,
}

fn hash(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Milliseconds since 1970.
fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Writes a file so that it is there whole, or not at all, whatever happens.
fn put(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(data)?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)?;
    // The folder has to know as well.
    std::fs::File::open(path.parent().unwrap_or(Path::new(".")))?.sync_all()
}

/// Easy to read and to type: no letters that look alike. 80 bits.
fn new_password() -> String {
    const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut raw = [0; 16];
    getrandom::fill(&mut raw).expect("the system has random numbers");
    let letters: Vec<char> = raw.iter().map(|b| LETTERS[(b % 32) as usize] as char).collect();
    letters.chunks(4).map(String::from_iter).collect::<Vec<_>>().join("-")
}

impl Store {
    /// Opens the folder, or makes it. Whether it is new.
    pub fn open(folder: &Path, most: usize) -> std::io::Result<(Self, bool)> {
        std::fs::create_dir_all(folder.join("vaults"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(folder, PermissionsExt::from_mode(0o700))?;
        }
        let file = folder.join("password");
        let (password, new) = match std::fs::read_to_string(&file) {
            Ok(p) if !p.trim().is_empty() => (p.trim().to_owned(), false),
            Ok(_) => return Err(std::io::Error::other("its password file is empty; write one into it, or delete it")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let password = new_password();
                put(&file, format!("{password}\n").as_bytes())?;
                (password, true)
            }
            Err(e) => return Err(e),
        };
        Ok((Self { folder: folder.to_owned(), password, most, vaults: Default::default() }, new))
    }

    pub fn password(&self) -> &str {
        &self.password
    }

    fn place(&self, id: &str) -> PathBuf {
        self.folder.join("vaults").join(id)
    }

    /// Makes a vault. One that is there already is fine if the token is its own: the answer may have been lost.
    pub fn create(&self, id: &str, token: &str, password: &str) -> Result<(), No> {
        // Compared by their hashes, which tell nothing by how long that takes.
        if hash(password.trim()) != hash(&self.password) {
            return Err(No::Password);
        }
        let mut vaults = self.vaults.lock().unwrap();
        if self.place(id).join("vault.json").exists() {
            drop(vaults);
            return self.vault(id, token).map(drop);
        }
        if std::fs::read_dir(self.folder.join("vaults"))?.count() >= self.most {
            return Err(No::Crowded);
        }
        let folder = self.place(id);
        std::fs::create_dir_all(&folder)?;
        let index = Index { token: hash(token), count: 0, parts: BTreeMap::new() };
        put(&folder.join("vault.json"), &serde_json::to_vec(&index).expect("an index is JSON"))?;
        vaults.insert(id.to_owned(), Arc::new(Vault { folder, index: Mutex::new(index), news: tokio::sync::watch::Sender::new(0) }));
        Ok(())
    }

    pub fn vault(&self, id: &str, token: &str) -> Result<Arc<Vault>, No> {
        let mut vaults = self.vaults.lock().unwrap();
        let vault = match vaults.get(id) {
            Some(v) => v.clone(),
            None => {
                let folder = self.place(id);
                let data = match std::fs::read(folder.join("vault.json")) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(No::Unknown),
                    data => data?,
                };
                let index: Index = serde_json::from_slice(&data).map_err(std::io::Error::other)?;
                let news = tokio::sync::watch::Sender::new(index.count);
                let vault = Arc::new(Vault { folder, index: Mutex::new(index), news });
                vault.tidy();
                vaults.insert(id.to_owned(), vault.clone());
                vault
            }
        };
        drop(vaults);
        let right = vault.index.lock().unwrap().token == hash(token);
        if right { Ok(vault) } else { Err(No::Unknown) }
    }

    /// Everything of one person's.
    pub fn delete(&self, id: &str, token: &str) -> Result<(), No> {
        let vault = self.vault(id, token)?;
        let mut vaults = self.vaults.lock().unwrap();
        // Under its lock, so that nobody is writing into it.
        let mut index = vault.index.lock().unwrap();
        index.token.clear();
        vaults.remove(id);
        // The index first: without it there is no vault, whatever is left of it.
        std::fs::remove_file(vault.folder.join("vault.json"))?;
        std::fs::remove_dir_all(&vault.folder)?;
        Ok(())
    }
}

impl Vault {
    fn file(&self, name: &str, version: u64) -> PathBuf {
        self.folder.join(format!("{name}@{version}"))
    }

    /// Takes away what a crash left: versions nobody names.
    fn tidy(&self) {
        let index = self.index.lock().unwrap();
        let named: Vec<PathBuf> = index.parts.iter().map(|(name, p)| self.file(name, p.version)).chain([self.folder.join("vault.json")]).collect();
        for file in std::fs::read_dir(&self.folder).into_iter().flatten().flatten().filter(|f| !named.contains(&f.path())) {
            let _ = std::fs::remove_file(file.path());
        }
    }

    /// The count of all changes, and the version of each part.
    pub fn list(&self) -> (u64, BTreeMap<String, u64>) {
        let index = self.index.lock().unwrap();
        (index.count, index.parts.iter().map(|(name, p)| (name.clone(), p.version)).collect())
    }

    pub fn news(&self) -> tokio::sync::watch::Receiver<u64> {
        self.news.subscribe()
    }

    pub fn read(&self, name: &str) -> Result<(u64, Vec<u8>), No> {
        // Under the lock, or the file could be replaced meanwhile.
        let index = self.index.lock().unwrap();
        let part = index.parts.get(name).ok_or(No::NotThere)?;
        Ok((part.version, std::fs::read(self.file(name, part.version))?))
    }

    /// A part's next version, if the last one is still the one the writer has seen (0: none).
    pub fn write(&self, name: &str, seen: u64, data: Option<&[u8]>) -> Result<u64, No> {
        let mut index = self.index.lock().unwrap();
        if index.token.is_empty() {
            return Err(No::Unknown);
        }
        let old = index.parts.get(name).copied();
        let at = old.map_or(0, |p| p.version);
        if at != seen {
            return Err(No::Changed(at));
        }
        let version = now().max(index.count + 1);
        let mut parts = index.parts.clone();
        match data {
            Some(data) => {
                let others: usize = parts.iter().filter(|(n, _)| *n != name).map(|(_, p)| p.size).sum();
                if data.len() > PART || others + data.len() > VAULT || old.is_none() && parts.len() >= PARTS {
                    return Err(No::Full);
                }
                put(&self.file(name, version), data)?;
                parts.insert(name.to_owned(), Part { version, size: data.len() });
            }
            None if old.is_none() => return Err(No::NotThere),
            None => drop(parts.remove(name)),
        }
        let new = Index { token: index.token.clone(), count: version, parts };
        put(&self.folder.join("vault.json"), &serde_json::to_vec(&new).expect("an index is JSON"))?;
        *index = new;
        if let Some(old) = old {
            let _ = std::fs::remove_file(self.file(name, old.version));
        }
        self.news.send_replace(version);
        Ok(version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nivium-sync-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn versions() {
        let dir = folder("versions");
        let (store, new) = Store::open(&dir, 2).unwrap();
        assert!(new && store.password().len() == 19);
        let (id, password) = ("a".repeat(32), store.password().to_owned());
        assert_eq!(store.create(&id, "token", "wrong"), Err(No::Password));
        assert_eq!(store.vault(&id, "token").err(), Some(No::Unknown));
        store.create(&id, "token", &format!(" {password}\n")).unwrap();
        // Again, as its owner; not as anybody else.
        assert_eq!(store.create(&id, "token", &password), Ok(()));
        assert_eq!(store.create(&id, "other", &password), Err(No::Unknown));
        assert_eq!(store.vault(&id, "other").err(), Some(No::Unknown));
        let v = store.vault(&id, "token").unwrap();
        assert_eq!(v.read("bookmarks").err(), Some(No::NotThere));
        let one = v.write("bookmarks", 0, Some(b"one")).unwrap();
        let tabs = v.write("tabs.1", 0, Some(b"t")).unwrap();
        // Two write at once: the second has to look first.
        let two = v.write("bookmarks", one, Some(b"two")).unwrap();
        assert!(one < tabs && tabs < two);
        assert_eq!(v.write("bookmarks", one, Some(b"lost")), Err(No::Changed(two)));
        assert_eq!(v.write("bookmarks", 0, Some(b"lost")), Err(No::Changed(two)));
        assert_eq!(v.read("bookmarks").unwrap(), (two, b"two".to_vec()));
        let gone = v.write("tabs.1", tabs, None).unwrap();
        assert_eq!(v.write("tabs.1", 0, None), Err(No::NotThere));
        let tabs = v.write("tabs.1", 0, Some(b"t")).unwrap();
        assert!(two < gone && gone < tabs);
        // Only the versions in use are on the disk; all is there after a restart, with a crash's leftovers gone.
        std::fs::write(v.file("bookmarks", 9), b"half").unwrap();
        drop((v, store));
        let (store, new) = Store::open(&dir, 2).unwrap();
        assert!(!new && store.password() == password);
        let v = store.vault(&id, "token").unwrap();
        assert_eq!(v.read("bookmarks").unwrap(), (two, b"two".to_vec()));
        assert_eq!(v.list(), (tabs, BTreeMap::from([("bookmarks".into(), two), ("tabs.1".into(), tabs)])));
        let mut files: Vec<_> = std::fs::read_dir(&v.folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        files.sort();
        assert_eq!(files, [format!("bookmarks@{two}"), format!("tabs.1@{tabs}"), "vault.json".into()]);
        // The clock goes back: the numbers do not.
        v.index.lock().unwrap().count = u64::MAX / 2;
        assert_eq!(v.write("bookmarks", two, Some(b"three")), Ok(u64::MAX / 2 + 1));
        // Room for two people.
        store.create(&"b".repeat(32), "t", &password).unwrap();
        assert_eq!(store.create(&"c".repeat(32), "t", &password), Err(No::Crowded));
        // Gone for good, also for whoever still holds it.
        store.delete(&id, "token").unwrap();
        assert_eq!(v.write("bookmarks", u64::MAX / 2 + 1, Some(b"late")), Err(No::Unknown));
        assert_eq!(store.vault(&id, "token").err(), Some(No::Unknown));
        store.create(&"c".repeat(32), "t", &password).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn limits() {
        let dir = folder("limits");
        let (store, _) = Store::open(&dir, 1).unwrap();
        store.create("a", "t", store.password()).unwrap();
        let v = store.vault("a", "t").unwrap();
        assert_eq!(v.write("x", 0, Some(&vec![0; PART + 1])), Err(No::Full));
        for i in 0..VAULT / PART {
            v.write(&format!("x{i}"), 0, Some(&vec![0; PART])).unwrap();
        }
        assert_eq!(v.write("one-more", 0, Some(b"x")), Err(No::Full));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
