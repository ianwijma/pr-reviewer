//! Config directory and the files inside it (spec section 4).
//!
//! Order: `$PRR_CONFIG_DIR`, then `$XDG_CONFIG_HOME/prr`, then
//! `$HOME/.config/prr` (also on macOS, decision 81). Empty values count as unset.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum PathsError {
    #[error("cannot find a config directory: set PRR_CONFIG_DIR, XDG_CONFIG_HOME or HOME")]
    NoConfigDir,
    #[error("cannot create directory {path}: {source}")]
    Create {
        path: PathBuf,
        source: std::io::Error,
    },
}

/// Config dir from the process environment.
pub fn config_dir() -> Result<PathBuf, PathsError> {
    config_dir_from(|k| std::env::var_os(k))
}

/// Config dir from an injectable environment lookup (test seam).
pub fn config_dir_from(env: impl Fn(&str) -> Option<OsString>) -> Result<PathBuf, PathsError> {
    let get = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(d) = get("PRR_CONFIG_DIR") {
        return Ok(d);
    }
    if let Some(d) = get("XDG_CONFIG_HOME") {
        return Ok(d.join("prr"));
    }
    if let Some(h) = get("HOME") {
        return Ok(h.join(".config").join("prr"));
    }
    Err(PathsError::NoConfigDir)
}

/// All well-known locations below one config dir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    dir: PathBuf,
}

impl Paths {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn from_env() -> Result<Self, PathsError> {
        config_dir().map(Self::new)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn db(&self) -> PathBuf {
        self.dir.join("prr.db")
    }

    pub fn lock(&self) -> PathBuf {
        self.dir.join("prr.lock")
    }

    pub fn tokens(&self) -> PathBuf {
        self.dir.join("tokens")
    }

    pub fn themes(&self) -> PathBuf {
        self.dir.join("themes")
    }

    /// Create the config dir (mode 0700 on unix) if missing.
    pub fn ensure(&self) -> Result<(), PathsError> {
        ensure_dir(&self.dir)
    }
}

/// Create `path` and parents; the directories are 0700 on unix.
pub fn ensure_dir(path: &Path) -> Result<(), PathsError> {
    let err = |source| PathsError::Create {
        path: path.to_path_buf(),
        source,
    };
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(path).map_err(err)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).map_err(err)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let m: HashMap<String, OsString> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), OsString::from(v)))
            .collect();
        move |k| m.get(k).cloned()
    }

    #[test]
    fn precedence() {
        let all = env(&[
            ("PRR_CONFIG_DIR", "/a"),
            ("XDG_CONFIG_HOME", "/x"),
            ("HOME", "/h"),
        ]);
        assert_eq!(config_dir_from(all).unwrap(), PathBuf::from("/a"));
        let xdg = env(&[("XDG_CONFIG_HOME", "/x"), ("HOME", "/h")]);
        assert_eq!(config_dir_from(xdg).unwrap(), PathBuf::from("/x/prr"));
        let home = env(&[("HOME", "/h")]);
        assert_eq!(
            config_dir_from(home).unwrap(),
            PathBuf::from("/h/.config/prr")
        );
        let empty = env(&[("PRR_CONFIG_DIR", ""), ("HOME", "/h")]);
        assert_eq!(
            config_dir_from(empty).unwrap(),
            PathBuf::from("/h/.config/prr")
        );
        assert!(matches!(
            config_dir_from(env(&[])),
            Err(PathsError::NoConfigDir)
        ));
    }

    #[test]
    fn helpers() {
        let p = Paths::new("/c/prr");
        assert_eq!(p.db(), PathBuf::from("/c/prr/prr.db"));
        assert_eq!(p.lock(), PathBuf::from("/c/prr/prr.lock"));
        assert_eq!(p.tokens(), PathBuf::from("/c/prr/tokens"));
        assert_eq!(p.themes(), PathBuf::from("/c/prr/themes"));
    }

    #[cfg(unix)]
    #[test]
    fn ensure_creates_0700() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("a").join("prr");
        ensure_dir(&d).unwrap();
        let mode = std::fs::metadata(&d).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        ensure_dir(&d).unwrap();
    }
}
