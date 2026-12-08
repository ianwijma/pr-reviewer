//! Token storage: OS keychain, a `0600` file fallback, and a memory fake.
//!
//! Secret values are never logged; every `Debug` impl here redacts them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const KEYRING_SERVICE: &str = "prr";

#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    #[error("keychain: {0}")]
    Keyring(String),
    #[error("token file {path}: {message}")]
    File { path: PathBuf, message: String },
}

pub type SecretResult<T> = Result<T, SecretError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreKind {
    Keyring,
    File,
    Memory,
}

pub trait SecretStore: Send + Sync + std::fmt::Debug {
    fn get(&self, key: &str) -> SecretResult<Option<String>>;
    fn set(&self, key: &str, value: &str) -> SecretResult<()>;
    /// Deleting a missing key is not an error.
    fn delete(&self, key: &str) -> SecretResult<()>;
    fn kind(&self) -> StoreKind;
}

// keychain

#[derive(Debug, Default)]
pub struct KeyringStore;

impl KeyringStore {
    fn entry(key: &str) -> SecretResult<keyring::Entry> {
        keyring::Entry::new(KEYRING_SERVICE, key).map_err(|e| SecretError::Keyring(e.to_string()))
    }
}

impl SecretStore for KeyringStore {
    fn get(&self, key: &str) -> SecretResult<Option<String>> {
        match Self::entry(key)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(SecretError::Keyring(e.to_string())),
        }
    }

    fn set(&self, key: &str, value: &str) -> SecretResult<()> {
        Self::entry(key)?
            .set_password(value)
            .map_err(|e| SecretError::Keyring(e.to_string()))
    }

    fn delete(&self, key: &str) -> SecretResult<()> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(SecretError::Keyring(e.to_string())),
        }
    }

    fn kind(&self) -> StoreKind {
        StoreKind::Keyring
    }
}

// file fallback

/// JSON map in `<config>/tokens`, file mode 0600.
pub struct FileStore {
    path: PathBuf,
}

impl std::fmt::Debug for FileStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileStore")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl FileStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    fn err(&self, e: impl std::fmt::Display) -> SecretError {
        SecretError::File {
            path: self.path.clone(),
            message: e.to_string(),
        }
    }

    fn load(&self) -> SecretResult<BTreeMap<String, String>> {
        match std::fs::read_to_string(&self.path) {
            Ok(s) if s.trim().is_empty() => Ok(BTreeMap::new()),
            // serde errors can quote file content, so keep only the position
            Ok(s) => serde_json::from_str(&s).map_err(|e| {
                self.err(format!(
                    "invalid JSON at line {} column {}",
                    e.line(),
                    e.column()
                ))
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(self.err(e)),
        }
    }

    fn save(&self, map: &BTreeMap<String, String>) -> SecretResult<()> {
        use std::io::Write;
        if let Some(dir) = self.path.parent() {
            crate::paths::ensure_dir(dir).map_err(|e| self.err(e))?;
        }
        let tmp = self.path.with_extension("tmp");
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp).map_err(|e| self.err(e))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(std::fs::Permissions::from_mode(0o600))
                .map_err(|e| self.err(e))?;
        }
        let json = serde_json::to_vec_pretty(map).map_err(|e| self.err(e))?;
        f.write_all(&json).map_err(|e| self.err(e))?;
        f.sync_all().map_err(|e| self.err(e))?;
        std::fs::rename(&tmp, &self.path).map_err(|e| self.err(e))
    }
}

impl SecretStore for FileStore {
    fn get(&self, key: &str) -> SecretResult<Option<String>> {
        Ok(self.load()?.remove(key))
    }

    fn set(&self, key: &str, value: &str) -> SecretResult<()> {
        let mut m = self.load()?;
        m.insert(key.to_owned(), value.to_owned());
        self.save(&m)
    }

    fn delete(&self, key: &str) -> SecretResult<()> {
        let mut m = self.load()?;
        if m.remove(key).is_some() {
            self.save(&m)?;
        }
        Ok(())
    }

    fn kind(&self) -> StoreKind {
        StoreKind::File
    }
}

// memory fake

#[derive(Default)]
pub struct MemoryStore {
    map: Mutex<BTreeMap<String, String>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for MemoryStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = self.map.lock().map(|m| m.len()).unwrap_or(0);
        f.debug_struct("MemoryStore").field("entries", &n).finish()
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, key: &str) -> SecretResult<Option<String>> {
        Ok(self.map.lock().unwrap().get(key).cloned())
    }

    fn set(&self, key: &str, value: &str) -> SecretResult<()> {
        self.map
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    fn delete(&self, key: &str) -> SecretResult<()> {
        self.map.lock().unwrap().remove(key);
        Ok(())
    }

    fn kind(&self) -> StoreKind {
        StoreKind::Memory
    }
}

// selection

#[derive(Debug)]
pub struct Selection {
    pub store: Box<dyn SecretStore>,
    /// Set when the file fallback was chosen without being asked for, or an
    /// env value was not understood. Show it to the user.
    pub warning: Option<String>,
}

/// Pick the store from `PRR_SECRETS` and the real keychain status.
pub fn select_store(tokens_path: &Path) -> Selection {
    let forced = std::env::var("PRR_SECRETS").ok();
    select_store_with(forced.as_deref(), tokens_path, || {
        keyring::Entry::store_status()
            .as_ref()
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
}

/// Test seam: `keyring_status` stands in for `Entry::store_status()`.
pub fn select_store_with(
    forced: Option<&str>,
    tokens_path: &Path,
    keyring_status: impl FnOnce() -> Result<(), String>,
) -> Selection {
    let mut warning = None;
    match forced.map(str::trim).filter(|s| !s.is_empty()) {
        Some("file") => {
            return Selection {
                store: Box::new(FileStore::new(tokens_path)),
                warning: None,
            };
        }
        Some("memory") => {
            return Selection {
                store: Box::new(MemoryStore::new()),
                warning: None,
            };
        }
        Some(other) => {
            warning = Some(format!(
                "PRR_SECRETS={other:?} not understood (use file or memory); using the system keychain"
            ));
        }
        None => {}
    }
    match keyring_status() {
        Ok(()) => Selection {
            store: Box::new(KeyringStore),
            warning,
        },
        Err(why) => {
            let msg = format!(
                "no system keychain available ({why}); tokens are stored in {} (mode 0600)",
                tokens_path.display()
            );
            tracing::warn!("{msg}");
            Selection {
                store: Box::new(FileStore::new(tokens_path)),
                warning: Some(msg),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE: &str = "ghp_FAKE0123456789";

    fn round_trip(s: &dyn SecretStore) {
        assert_eq!(s.get("k").unwrap(), None);
        s.set("k", FAKE).unwrap();
        s.set("other", "ghp_FAKEother").unwrap();
        assert_eq!(s.get("k").unwrap().as_deref(), Some(FAKE));
        s.set("k", "ghp_FAKEnew").unwrap();
        assert_eq!(s.get("k").unwrap().as_deref(), Some("ghp_FAKEnew"));
        s.delete("k").unwrap();
        s.delete("k").unwrap();
        assert_eq!(s.get("k").unwrap(), None);
        assert_eq!(s.get("other").unwrap().as_deref(), Some("ghp_FAKEother"));
    }

    #[test]
    fn memory_round_trip_and_redacts() {
        let s = MemoryStore::new();
        round_trip(&s);
        s.set("k", FAKE).unwrap();
        assert!(!format!("{s:?}").contains("FAKE"));
        assert_eq!(s.kind(), StoreKind::Memory);
    }

    #[test]
    fn file_round_trip_and_mode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cfg").join("tokens");
        let s = FileStore::new(&path);
        round_trip(&s);
        s.set("k", FAKE).unwrap();
        assert!(!format!("{s:?}").contains("FAKE"));
        assert_eq!(s.kind(), StoreKind::File);
        // a second instance reads what the first wrote
        assert_eq!(
            FileStore::new(&path).get("k").unwrap().as_deref(),
            Some(FAKE)
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
            let dmode = std::fs::metadata(path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(dmode, 0o700);
        }
    }

    #[test]
    fn file_bad_json_error_has_no_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tokens");
        std::fs::write(&path, format!("{{\"k\": \"{FAKE}\" oops")).unwrap();
        let e = FileStore::new(&path).get("k").unwrap_err().to_string();
        assert!(!e.contains("FAKE"), "{e}");
    }

    #[test]
    fn select_forced_and_fallback() {
        let p = Path::new("/nonexistent/tokens");
        let never = || -> Result<(), String> { panic!("keyring must not be probed") };

        let s = select_store_with(Some("memory"), p, never);
        assert_eq!(s.store.kind(), StoreKind::Memory);
        assert!(s.warning.is_none());

        let s = select_store_with(Some("file"), p, never);
        assert_eq!(s.store.kind(), StoreKind::File);
        assert!(s.warning.is_none());

        let s = select_store_with(None, p, || Ok(()));
        assert_eq!(s.store.kind(), StoreKind::Keyring);
        assert!(s.warning.is_none());

        let s = select_store_with(Some(""), p, || Ok(()));
        assert_eq!(s.store.kind(), StoreKind::Keyring);

        let s = select_store_with(None, p, || Err("NoDefaultStore".into()));
        assert_eq!(s.store.kind(), StoreKind::File);
        let w = s.warning.unwrap();
        assert!(w.contains("NoDefaultStore") && w.contains("/nonexistent/tokens"));

        let s = select_store_with(Some("bogus"), p, || Ok(()));
        assert_eq!(s.store.kind(), StoreKind::Keyring);
        assert!(s.warning.unwrap().contains("bogus"));
    }
}
