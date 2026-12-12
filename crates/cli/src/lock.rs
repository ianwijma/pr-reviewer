//! `<config>/prr.lock`: port, pid and session token of the running server (mode 0600).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Lock {
    pub port: u16,
    pub pid: u32,
    pub token: String,
}

// Hand-written so a stray `{:?}` can never print the token.
impl std::fmt::Debug for Lock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lock")
            .field("port", &self.port)
            .field("pid", &self.pid)
            .finish_non_exhaustive()
    }
}

impl Lock {
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/?t={}", self.port, self.token)
    }

    /// Like [`Lock::url`], landing on the review screen of `pr_key` after sign-in (`prr open`).
    pub fn url_for_pr(&self, pr_key: &str) -> String {
        format!("{}&next={}", self.url(), crate::open_pr::encode_key(pr_key))
    }
}

pub fn lock_path(dir: &Path) -> PathBuf {
    dir.join("prr.lock")
}

/// Read the lock; `None` when missing or unreadable.
pub fn read(dir: &Path) -> Option<Lock> {
    let text = fs::read_to_string(lock_path(dir)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Write the lock with mode 0600, replacing any old one.
pub fn write(dir: &Path, lock: &Lock) -> Result<()> {
    fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    let path = lock_path(dir);
    // Remove first so the 0600 mode applies to a fresh file.
    let _ = fs::remove_file(&path);
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .with_context(|| format!("write {}", path.display()))?;
    f.write_all(serde_json::to_string(lock)?.as_bytes())?;
    Ok(())
}

pub fn remove(dir: &Path) {
    let _ = fs::remove_file(lock_path(dir));
}

/// Remove the lock only if it is still ours (same pid).
pub fn remove_if_pid(dir: &Path, pid: u32) {
    if read(dir).is_some_and(|l| l.pid == pid) {
        remove(dir);
    }
}

pub fn pid_alive(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    // Signal 0 only checks existence. EPERM means it exists but is not ours.
    // SAFETY: signal 0 sends nothing.
    let r = unsafe { libc::kill(pid, 0) };
    let exists = r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
    exists && !is_zombie(pid)
}

/// An exited child that nobody has waited for yet still answers signal 0.
#[cfg(target_os = "linux")]
fn is_zombie(pid: i32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|s| {
            s.rsplit_once(')')
                .and_then(|(_, rest)| rest.trim_start().chars().next())
        })
        .is_some_and(|state| state == 'Z')
}

#[cfg(not(target_os = "linux"))]
fn is_zombie(_pid: i32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn sample() -> Lock {
        Lock {
            port: 4321,
            pid: 99,
            token: "tok-FAKE".into(),
        }
    }

    #[test]
    fn write_then_read_roundtrip_with_mode_0600() {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), &sample()).unwrap();
        assert_eq!(read(d.path()), Some(sample()));
        let mode = fs::metadata(lock_path(d.path()))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn write_replaces_existing() {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), &sample()).unwrap();
        let mut l = sample();
        l.port = 1;
        write(d.path(), &l).unwrap();
        assert_eq!(read(d.path()).unwrap().port, 1);
    }

    #[test]
    fn missing_or_garbage_lock_reads_none() {
        let d = tempfile::tempdir().unwrap();
        assert!(read(d.path()).is_none());
        fs::write(lock_path(d.path()), "not json").unwrap();
        assert!(read(d.path()).is_none());
    }

    #[test]
    fn detects_live_and_stale_pid() {
        assert!(pid_alive(std::process::id()));
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        assert!(!pid_alive(pid));
        assert!(!pid_alive(0));
    }

    #[test]
    fn remove_if_pid_only_removes_own() {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), &sample()).unwrap();
        remove_if_pid(d.path(), 1);
        assert!(read(d.path()).is_some());
        remove_if_pid(d.path(), 99);
        assert!(read(d.path()).is_none());
    }

    #[test]
    fn debug_hides_token() {
        assert!(!format!("{:?}", sample()).contains("tok-FAKE"));
    }
}
