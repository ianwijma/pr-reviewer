//! Worktrees of PR heads under `<cache>/prr/worktrees/<repo>/<pr>`, made from the user's own clone.
//!
//! The user's clone is touched as little as git allows: objects may be fetched into it and a
//! `.git/worktrees/<n>` admin dir exists while a worktree does. No refs, config, HEAD or index change.

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use prr_core::model::Forge;
use tokio::sync::Mutex as AsyncMutex;

use super::git::{Git, GitError, Kind};
use super::remote::{find_matching_remote, fork_url};

/// Above this repo size a checkout is sparse.
pub const SPARSE_THRESHOLD_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Start of the reason of a worktree another run holds (not recorded as the PR's reason).
const IN_USE_REASON: &str = "worktree in use by another run at";
/// Free space that must stay after a checkout.
pub const DISK_RESERVE_BYTES: u64 = 1024 * 1024 * 1024;

/// Free bytes on the filesystem of a path.
pub type FreeSpace = Arc<dyn Fn(&Path) -> io::Result<u64> + Send + Sync>;

/// `statvfs` free bytes for unprivileged users.
pub fn statvfs_free(path: &Path) -> io::Result<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    // SAFETY: `c` is a valid NUL-terminated path and `st` is a plain out struct that statvfs fills.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    // The field types differ per platform (u32 on macOS).
    #[allow(clippy::useless_conversion)]
    Ok(u64::from(st.f_bavail).saturating_mul(u64::from(st.f_frsize)))
}

#[derive(Debug, Clone)]
pub struct CheckoutRequest {
    /// `<prefix>#<number>`.
    pub pr_key: String,
    pub forge: Forge,
    pub host: String,
    pub owner: String,
    pub repo: String,
    pub number: u64,
    pub head_sha: String,
    pub head_branch: String,
    /// Bitbucket fork source `(owner, repo)`.
    pub source_repo: Option<(String, String)>,
    pub checkout_path: PathBuf,
    pub changed_paths: Vec<String>,
}

/// A worktree held for one run; dropping it releases the in-use count.
#[derive(Debug)]
pub struct CheckoutLease {
    pub dir: PathBuf,
    pub sparse: bool,
    pub sparse_dirs: Vec<String>,
    /// Head commit the worktree was made for.
    head: String,
    #[allow(dead_code)]
    guard: LeaseGuard,
}

impl CheckoutLease {
    /// Releases the in-use count but remembers the worktree, for a run that waits in a queue:
    /// a waiting run must not block other runs. `WorktreeManager::retake` takes it again.
    pub fn into_pending(self) -> PendingLease {
        PendingLease {
            dir: self.dir.clone(),
            sparse: self.sparse,
            sparse_dirs: self.sparse_dirs.clone(),
            head: self.head.clone(),
            pr_key: self.guard.pr_key.clone(),
        }
    }
}

/// A worktree a queued run wants to read; holds nothing.
#[derive(Debug, Clone)]
pub struct PendingLease {
    pub dir: PathBuf,
    pub sparse: bool,
    pub sparse_dirs: Vec<String>,
    head: String,
    pr_key: String,
}

#[derive(Debug)]
struct LeaseGuard {
    inner: Arc<Inner>,
    pr_key: String,
}

impl Drop for LeaseGuard {
    fn drop(&mut self) {
        let mut m = lock(&self.inner.in_use);
        if let Some(n) = m.get_mut(&self.pr_key) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                m.remove(&self.pr_key);
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SweepStats {
    pub removed: usize,
    pub skipped_in_use: usize,
    pub bytes_freed: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    pub count: usize,
    pub bytes: u64,
    pub root: PathBuf,
}

struct Inner {
    root: PathBuf,
    git: Git,
    sparse_threshold: u64,
    free_space: FreeSpace,
    locks: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
    in_use: Mutex<HashMap<String, usize>>,
    last_reason: Mutex<HashMap<String, String>>,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorktreeManager")
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
pub struct WorktreeManager {
    inner: Arc<Inner>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One worktree found on disk.
struct Entry {
    pr_key: String,
    dir: PathBuf,
    used: PathBuf,
    /// Folder with the old, collision-prone name: swept and counted, never reused.
    legacy: bool,
}

impl WorktreeManager {
    /// Worktrees live under `root`.
    pub fn new(root: PathBuf) -> Self {
        Self {
            inner: Arc::new(Inner {
                root,
                git: Git::default(),
                sparse_threshold: SPARSE_THRESHOLD_BYTES,
                free_space: Arc::new(statvfs_free),
                locks: Mutex::default(),
                in_use: Mutex::default(),
                last_reason: Mutex::default(),
            }),
        }
    }

    /// The manager for the user cache dir the AI runs use: `<cache>/prr/worktrees`.
    pub fn in_cache_dir(cache_dir: &Path) -> Self {
        Self::new(cache_dir.join("prr").join("worktrees"))
    }

    fn rebuild(self, f: impl FnOnce(&mut Inner)) -> Self {
        let old = self.inner;
        let mut inner = Inner {
            root: old.root.clone(),
            git: old.git.clone(),
            sparse_threshold: old.sparse_threshold,
            free_space: old.free_space.clone(),
            locks: Mutex::default(),
            in_use: Mutex::default(),
            last_reason: Mutex::default(),
        };
        f(&mut inner);
        Self {
            inner: Arc::new(inner),
        }
    }

    /// Builder for tests: different timeouts.
    pub fn with_git(self, git: Git) -> Self {
        self.rebuild(|i| i.git = git)
    }

    /// Builder for tests: different sparse threshold in bytes.
    pub fn with_sparse_threshold(self, bytes: u64) -> Self {
        self.rebuild(|i| i.sparse_threshold = bytes)
    }

    /// Builder for tests: a fake free-space probe.
    pub fn with_free_space(self, f: FreeSpace) -> Self {
        self.rebuild(|i| i.free_space = f)
    }

    pub fn root(&self) -> &Path {
        &self.inner.root
    }

    /// Why the last attempt for this PR fell back to API-only (memory only).
    pub fn reason(&self, pr_key: &str) -> Option<String> {
        lock(&self.inner.last_reason).get(pr_key).cloned()
    }

    /// Forgets the recorded reasons of every PR of a repo (`<forge>:<host>/<owner>/<repo>`,
    /// compared case-insensitively), e.g. when its checkout path changed.
    pub fn forget_reasons(&self, repo_key: &str) {
        let prefix = format!("{}#", repo_key.to_ascii_lowercase());
        lock(&self.inner.last_reason).retain(|k, _| !k.to_ascii_lowercase().starts_with(&prefix));
    }

    /// Records a failure that happened after `acquire` (the caller could not use the worktree).
    pub fn note_failure(&self, pr_key: &str, reason: &str) {
        lock(&self.inner.last_reason).insert(pr_key.to_string(), reason.to_string());
    }

    /// A worktree for this PR is on disk.
    pub fn exists(&self, pr_key: &str) -> bool {
        self.find(pr_key).is_some_and(|e| e.dir.is_dir())
    }

    /// The existing worktree of this PR is a sparse one (read from its `.used` marker).
    pub fn is_sparse(&self, pr_key: &str) -> bool {
        self.find(pr_key)
            .filter(|e| e.dir.is_dir())
            .and_then(|e| std::fs::read_to_string(e.used).ok())
            .is_some_and(|s| s.starts_with("sparse"))
    }

    /// Some existing worktree of the repo (`<forge>:<host>/<owner>/<repo>`) is sparse.
    pub fn any_sparse(&self, repo_key: &str) -> bool {
        let prefix = format!("{repo_key}#");
        self.entries()
            .into_iter()
            .filter(|e| e.pr_key.starts_with(&prefix))
            .any(|e| std::fs::read_to_string(e.used).is_ok_and(|s| s.starts_with("sparse")))
    }

    /// The git runner (the routes use the same timeouts as the runs).
    pub fn git(&self) -> &Git {
        &self.inner.git
    }

    /// Path of the worktree of this PR, when one exists.
    pub fn dir_of(&self, pr_key: &str) -> Option<PathBuf> {
        self.find(pr_key).map(|e| e.dir).filter(|d| d.is_dir())
    }

    pub fn usage(&self) -> Usage {
        let entries = self.entries();
        Usage {
            count: entries.len(),
            bytes: entries.iter().map(|e| dir_size(&e.dir)).sum(),
            root: self.inner.root.clone(),
        }
    }

    fn pr_lock(&self, pr_key: &str) -> Arc<AsyncMutex<()>> {
        lock(&self.inner.locks)
            .entry(pr_key.to_string())
            .or_default()
            .clone()
    }

    fn in_use(&self, pr_key: &str) -> bool {
        lock(&self.inner.in_use).get(pr_key).is_some_and(|n| *n > 0)
    }

    /// Every worktree dir under the root, by the `.repo-key` sidecars.
    fn entries(&self) -> Vec<Entry> {
        let mut out = Vec::new();
        let Ok(repos) = std::fs::read_dir(&self.inner.root) else {
            return out;
        };
        for repo in repos.flatten() {
            let repo_path = repo.path();
            let Ok(key) = std::fs::read_to_string(repo_path.join(".repo-key")) else {
                continue;
            };
            let prefix = key.trim();
            let legacy = repo_dir_for_prefix(prefix).is_none_or(|n| {
                repo_path
                    .file_name()
                    .is_none_or(|f| f.to_string_lossy() != n)
            });
            let Ok(prs) = std::fs::read_dir(&repo_path) else {
                continue;
            };
            for pr in prs.flatten() {
                let name = pr.file_name().to_string_lossy().into_owned();
                if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                if !pr.path().is_dir() {
                    continue;
                }
                out.push(Entry {
                    pr_key: format!("{prefix}#{name}"),
                    dir: pr.path(),
                    used: repo_path.join(format!("{name}.used")),
                    legacy,
                });
            }
        }
        out
    }

    /// The worktree of a PR; one in the current naming wins over a legacy one.
    fn find(&self, pr_key: &str) -> Option<Entry> {
        let mut all: Vec<Entry> = self
            .entries()
            .into_iter()
            .filter(|e| e.pr_key == pr_key)
            .collect();
        all.sort_by_key(|e| e.legacy);
        all.into_iter().next()
    }

    // ---- acquire -------------------------------------------------------------------------------

    /// Prepares (or reuses) the worktree of the PR head. `Err` holds the reason to fall back to API-only.
    pub async fn acquire(&self, req: CheckoutRequest) -> Result<CheckoutLease, String> {
        let pr_lock = self.pr_lock(&req.pr_key);
        let _held = pr_lock.lock().await;
        match self.acquire_locked(&req).await {
            Ok(lease) => {
                lock(&self.inner.last_reason).remove(&req.pr_key);
                Ok(lease)
            }
            Err(reason) => {
                // A busy worktree is a passing state, not a lasting reason for the chip and banner.
                if !reason.starts_with(IN_USE_REASON) {
                    lock(&self.inner.last_reason).insert(req.pr_key.clone(), reason.clone());
                }
                Err(reason)
            }
        }
    }

    async fn acquire_locked(&self, req: &CheckoutRequest) -> Result<CheckoutLease, String> {
        let git = &self.inner.git;
        let not_repo = || {
            format!(
                "checkout path {} is not a git repository",
                req.checkout_path.display()
            )
        };

        // 1. A git work tree.
        if !req.checkout_path.is_dir() {
            return Err(not_repo());
        }
        let top = match git
            .run(
                &req.checkout_path,
                &["rev-parse", "--show-toplevel"],
                Kind::Normal,
            )
            .await
        {
            Ok(out) if !out.trim().is_empty() => PathBuf::from(out.trim()),
            Err(e @ (GitError::NotFound | GitError::Timeout(_))) => return Err(e.to_string()),
            _ => return Err(not_repo()),
        };

        // 2. A remote of the PR repo.
        let Some((_name, url)) =
            find_matching_remote(git, &top, &req.host, &req.owner, &req.repo).await
        else {
            return Err(format!(
                "no remote in {} matches {}/{}/{}",
                req.checkout_path.display(),
                req.host,
                req.owner,
                req.repo
            ));
        };

        // 3. The head commit.
        let sha = req.head_sha.to_ascii_lowercase();
        let short = &sha[..sha.len().min(7)];
        let commit = format!("{sha}^{{commit}}");
        if git
            .run(&top, &["cat-file", "-e", &commit], Kind::Normal)
            .await
            .is_err()
        {
            let (fetch_url, refspec) = match req.forge {
                Forge::Github => (url.clone(), format!("refs/pull/{}/head", req.number)),
                Forge::Bitbucket => {
                    let fork = req.source_repo.as_ref().filter(|(o, r)| {
                        !o.eq_ignore_ascii_case(&req.owner) || !r.eq_ignore_ascii_case(&req.repo)
                    });
                    let u = match fork {
                        Some((o, r)) => fork_url(&url, o, r),
                        None => url.clone(),
                    };
                    (u, format!("refs/heads/{}", req.head_branch))
                }
            };
            // The url, not the remote name: a named remote would also update its tracking refs.
            let args = [
                "fetch",
                "--no-tags",
                "--no-write-fetch-head",
                "--no-recurse-submodules",
                fetch_url.as_str(),
                refspec.as_str(),
            ];
            match git.run(&top, &args, Kind::Fetch).await {
                Ok(_) => {}
                Err(e @ (GitError::NotFound | GitError::Timeout(_))) => return Err(e.to_string()),
                Err(e) => return Err(format!("fetch failed: {e}")),
            }
            if git
                .run(&top, &["cat-file", "-e", &commit], Kind::Normal)
                .await
                .is_err()
            {
                return Err(format!("PR head {short} not found after fetch"));
            }
        }

        // 4. Full or sparse.
        let repo_bytes = self.repo_size(&top).await?;
        let sparse = repo_bytes > self.inner.sparse_threshold;
        let sparse_dirs = if sparse {
            cone_dirs(&req.changed_paths)
        } else {
            Vec::new()
        };

        // 5. Disk.
        let estimate = self.estimate(&top, &sha, sparse, &sparse_dirs).await?;
        // Private (0700): worktrees hold PR code and masked-but-sensitive context.
        prr_core::paths::ensure_dir(&self.inner.root).map_err(|e| format!("cache dir: {e}"))?;
        let free =
            (self.inner.free_space)(&self.inner.root).map_err(|e| format!("free space: {e}"))?;
        if estimate.saturating_add(DISK_RESERVE_BYTES) > free {
            return Err(format!(
                "not enough disk space (need {}, free {})",
                human(estimate.saturating_add(DISK_RESERVE_BYTES)),
                human(free)
            ));
        }

        // 6. Reuse or create.
        let repo_dir = self.inner.root.join(repo_dir_name(
            req.forge.as_str(),
            &req.host,
            &req.owner,
            &req.repo,
        ));
        prr_core::paths::ensure_dir(&repo_dir).map_err(|e| format!("cache dir: {e}"))?;
        let key_file = repo_dir.join(".repo-key");
        if !key_file.exists() {
            let prefix = req.pr_key.rsplit_once('#').map_or(&*req.pr_key, |(p, _)| p);
            std::fs::write(&key_file, prefix).map_err(|e| format!("cache dir: {e}"))?;
        }
        let dir = repo_dir.join(req.number.to_string());
        let used = repo_dir.join(format!("{}.used", req.number));
        let marker = used_marker(sparse, &sparse_dirs);

        let existing_head = if dir.is_dir() {
            git.run(&dir, &["rev-parse", "HEAD"], Kind::Normal)
                .await
                .ok()
                .map(|h| h.trim().to_ascii_lowercase())
        } else {
            None
        };
        let reusable = existing_head.as_deref() == Some(sha.as_str())
            && std::fs::read_to_string(&used).is_ok_and(|s| s == marker);
        if !reusable {
            // Never replace a worktree another run reads: this run goes API-only instead.
            if dir.is_dir() && self.in_use(&req.pr_key) {
                let at = existing_head.as_deref().unwrap_or("another head");
                return Err(format!("{IN_USE_REASON} {}", &at[..at.len().min(7)]));
            }
            self.remove_worktree(&dir, &used).await;
            if let Err(reason) = self.create(&top, &dir, &sha, sparse, &sparse_dirs).await {
                self.remove_worktree(&dir, &used).await;
                return Err(reason);
            }
        }
        std::fs::write(&used, &marker).map_err(|e| format!("cache dir: {e}"))?;

        // 7. Lease.
        *lock(&self.inner.in_use)
            .entry(req.pr_key.clone())
            .or_insert(0) += 1;
        Ok(CheckoutLease {
            dir,
            sparse,
            sparse_dirs,
            head: sha,
            guard: LeaseGuard {
                inner: self.inner.clone(),
                pr_key: req.pr_key.clone(),
            },
        })
    }

    /// Takes a pending worktree again when it is still there at the same head. `None` when it
    /// was removed or rebuilt meanwhile.
    pub async fn retake(&self, p: &PendingLease) -> Option<CheckoutLease> {
        let pr_lock = self.pr_lock(&p.pr_key);
        let _held = pr_lock.lock().await;
        if !p.dir.is_dir() {
            return None;
        }
        let head = self
            .inner
            .git
            .run(&p.dir, &["rev-parse", "HEAD"], Kind::Normal)
            .await
            .ok()?;
        if !head.trim().eq_ignore_ascii_case(&p.head) {
            return None;
        }
        *lock(&self.inner.in_use)
            .entry(p.pr_key.clone())
            .or_insert(0) += 1;
        Some(CheckoutLease {
            dir: p.dir.clone(),
            sparse: p.sparse,
            sparse_dirs: p.sparse_dirs.clone(),
            head: p.head.clone(),
            guard: LeaseGuard {
                inner: self.inner.clone(),
                pr_key: p.pr_key.clone(),
            },
        })
    }

    /// `size-pack` + `size` of `git count-objects -v`, in bytes.
    async fn repo_size(&self, top: &Path) -> Result<u64, String> {
        let out = self
            .inner
            .git
            .run(top, &["count-objects", "-v"], Kind::Normal)
            .await
            .map_err(|e| e.to_string())?;
        let mut kib = 0u64;
        for line in out.lines() {
            if let Some((k, v)) = line.split_once(':')
                && matches!(k.trim(), "size" | "size-pack")
            {
                kib += v.trim().parse::<u64>().unwrap_or(0);
            }
        }
        Ok(kib.saturating_mul(1024))
    }

    /// Bytes of the files a checkout would write.
    async fn estimate(
        &self,
        top: &Path,
        sha: &str,
        sparse: bool,
        dirs: &[String],
    ) -> Result<u64, String> {
        let mut args: Vec<&str> = vec!["ls-tree", "-l"];
        if !sparse || !dirs.is_empty() {
            args.push("-r");
        }
        args.push(sha);
        if sparse && !dirs.is_empty() {
            args.push("--");
            args.extend(dirs.iter().map(String::as_str));
        }
        let out = self
            .inner
            .git
            .run(top, &args, Kind::Normal)
            .await
            .map_err(|e| e.to_string())?;
        let mut total = 0u64;
        for line in out.lines() {
            let Some((meta, _path)) = line.split_once('\t') else {
                continue;
            };
            if let Some(size) = meta.split_whitespace().nth(3) {
                total += size.parse::<u64>().unwrap_or(0);
            }
        }
        Ok(total)
    }

    async fn create(
        &self,
        top: &Path,
        dir: &Path,
        sha: &str,
        sparse: bool,
        sparse_dirs: &[String],
    ) -> Result<(), String> {
        let git = &self.inner.git;
        let dir_s = dir.to_string_lossy().into_owned();
        // A tracked `.prr-context` would collide with the context dir.
        let tracked = git
            .run(top, &["ls-tree", sha, "--", ".prr-context"], Kind::Normal)
            .await
            .map_err(|e| e.to_string())?;
        if !tracked.trim().is_empty() {
            return Err("repo contains .prr-context; cannot add context".to_string());
        }
        git.run(
            top,
            &[
                "worktree",
                "add",
                "--force",
                "--detach",
                "--no-checkout",
                &dir_s,
                sha,
            ],
            Kind::Normal,
        )
        .await
        .map_err(|e| format!("worktree add failed: {e}"))?;
        if sparse {
            let gd = git
                .run(dir, &["rev-parse", "--git-dir"], Kind::Normal)
                .await
                .map_err(|e| e.to_string())?;
            let mut gd = PathBuf::from(gd.trim());
            if gd.is_relative() {
                gd = dir.join(gd);
            }
            std::fs::create_dir_all(gd.join("info")).map_err(|e| e.to_string())?;
            std::fs::write(
                gd.join("info").join("sparse-checkout"),
                cone_file(sparse_dirs),
            )
            .map_err(|e| e.to_string())?;
            git.run(
                dir,
                &[
                    "-c",
                    "core.sparseCheckout=true",
                    "-c",
                    "core.sparseCheckoutCone=true",
                    "-c",
                    "core.symlinks=false",
                    "read-tree",
                    "-mu",
                    "HEAD",
                ],
                Kind::Normal,
            )
            .await
            .map_err(|e| format!("checkout failed: {e}"))?;
        } else {
            // Symlinks of the PR become plain files holding the link text: a link to `~/.ssh` must
            // not let the AI read outside the worktree. Per call, so the user's config stays alone.
            git.run(
                dir,
                &["-c", "core.symlinks=false", "read-tree", "-mu", "HEAD"],
                Kind::Normal,
            )
            .await
            .map_err(|e| format!("checkout failed: {e}"))?;
        }
        Ok(())
    }

    // ---- removal -------------------------------------------------------------------------------

    /// Removes one worktree: git first, then by hand, only ever touching its own admin dir.
    async fn remove_worktree(&self, dir: &Path, used: &Path) {
        let git = &self.inner.git;
        if dir.exists() || dir.symlink_metadata().is_ok() {
            let admin = std::fs::read_to_string(dir.join(".git"))
                .ok()
                .and_then(|s| {
                    s.trim()
                        .strip_prefix("gitdir:")
                        .map(|p| PathBuf::from(p.trim()))
                });
            let common = match git
                .run(dir, &["rev-parse", "--git-common-dir"], Kind::Normal)
                .await
            {
                Ok(out) if !out.trim().is_empty() => {
                    let p = PathBuf::from(out.trim());
                    Some(if p.is_relative() { dir.join(p) } else { p })
                }
                _ => None,
            };
            let canon_dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
            let dir_s = dir.to_string_lossy().into_owned();
            let ran = git
                .run(
                    common.as_deref().unwrap_or(dir),
                    &["worktree", "remove", "--force", "--force", &dir_s],
                    Kind::Normal,
                )
                .await;
            if ran.is_err() || dir.exists() {
                let _ = std::fs::remove_dir_all(dir);
                if let (Some(admin), Some(common)) = (admin, common) {
                    remove_admin(&admin, &common, &canon_dir);
                }
            }
        }
        let _ = std::fs::remove_file(used);
    }

    /// Removes the worktree of one PR unless a run uses it. True when it was removed.
    pub async fn remove_pr(&self, pr_key: &str) -> bool {
        let pr_lock = self.pr_lock(pr_key);
        let _held = pr_lock.lock().await;
        if self.in_use(pr_key) {
            return false;
        }
        let found: Vec<Entry> = self
            .entries()
            .into_iter()
            .filter(|e| e.pr_key == pr_key)
            .collect();
        for entry in &found {
            self.remove_worktree(&entry.dir, &entry.used).await;
        }
        !found.is_empty()
    }

    /// Removes worktrees of closed PRs and those not used for `max_age`.
    pub async fn sweep(&self, is_closed: impl Fn(&str) -> bool, max_age: Duration) -> SweepStats {
        let now = SystemTime::now();
        self.remove_where(|e| {
            if is_closed(&e.pr_key) {
                return true;
            }
            let last = std::fs::metadata(&e.used)
                .or_else(|_| std::fs::metadata(&e.dir))
                .and_then(|m| m.modified())
                .unwrap_or(now);
            now.duration_since(last).is_ok_and(|age| age > max_age)
        })
        .await
    }

    /// Removes every worktree that no run uses.
    pub async fn clear_all(&self) -> SweepStats {
        self.remove_where(|_| true).await
    }

    async fn remove_where(&self, pick: impl Fn(&Entry) -> bool) -> SweepStats {
        let mut stats = SweepStats::default();
        for entry in self.entries() {
            if !pick(&entry) {
                continue;
            }
            let pr_lock = self.pr_lock(&entry.pr_key);
            let _held = pr_lock.lock().await;
            if self.in_use(&entry.pr_key) {
                stats.skipped_in_use += 1;
                continue;
            }
            let bytes = dir_size(&entry.dir);
            self.remove_worktree(&entry.dir, &entry.used).await;
            stats.removed += 1;
            stats.bytes_freed += bytes;
        }
        stats
    }
}

/// Deletes `admin` when it lies in `<common>/worktrees/` and points back at `dir/.git`.
fn remove_admin(admin: &Path, common: &Path, canon_dir: &Path) {
    let (Ok(admin_c), Ok(common_c)) = (admin.canonicalize(), common.canonicalize()) else {
        return;
    };
    if admin_c.parent() != Some(&common_c.join("worktrees")) {
        return;
    }
    let Ok(back) = std::fs::read_to_string(admin_c.join("gitdir")) else {
        return;
    };
    let back = PathBuf::from(back.trim());
    let points_here = back.file_name().is_some_and(|n| n == ".git")
        && back.parent().is_some_and(|p| p == canon_dir);
    if points_here {
        let _ = std::fs::remove_dir_all(admin_c);
    }
}

/// Folder of a repo: a readable sanitized name plus a hash of the exact parts, so that
/// `acme/x-y` and `acme-x/y` never share a folder.
pub(super) fn repo_dir_name(forge: &str, host: &str, owner: &str, repo: &str) -> String {
    let readable: String = format!("{forge}-{host}-{owner}-{repo}")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    // FNV-1a 64: stable across Rust versions, unlike `DefaultHasher`.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for part in [forge, host, owner, repo] {
        for b in part.bytes().chain(std::iter::once(0)) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{readable}-{h:016x}")
}

/// The folder a repo key prefix (`<forge>:<host>/<owner>/<repo>`) gets now.
fn repo_dir_for_prefix(prefix: &str) -> Option<String> {
    let (forge, rest) = prefix.split_once(':')?;
    let mut it = rest.splitn(3, '/');
    let (host, owner, repo) = (it.next()?, it.next()?, it.next()?);
    Some(repo_dir_name(forge, host, owner, repo))
}

/// Content of `<pr>.used`: the checkout shape, compared on reuse.
fn used_marker(sparse: bool, dirs: &[String]) -> String {
    if sparse {
        format!("sparse\n{}\n", dirs.join("\n"))
    } else {
        "full\n".to_string()
    }
}

/// Parent dirs of the changed paths, without dirs inside another listed dir.
fn cone_dirs(changed: &[String]) -> Vec<String> {
    let all: BTreeSet<String> = changed
        .iter()
        .filter_map(|p| {
            p.trim_matches('/')
                .rsplit_once('/')
                .map(|(d, _)| d.to_string())
        })
        .filter(|d| !d.is_empty())
        .collect();
    all.iter()
        .filter(|d| {
            !all.iter()
                .any(|o| o != *d && d.starts_with(&format!("{o}/")))
        })
        .cloned()
        .collect()
}

/// Cone-mode `info/sparse-checkout`: root files, files of each parent, everything below the dirs.
fn cone_file(dirs: &[String]) -> String {
    let mut parents = BTreeSet::new();
    for d in dirs {
        let mut acc = String::new();
        let parts: Vec<&str> = d.split('/').collect();
        for part in &parts[..parts.len() - 1] {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(part);
            parents.insert(acc.clone());
        }
    }
    let mut out = String::from("/*\n!/*/\n");
    let mut lines: BTreeSet<(String, u8)> = BTreeSet::new();
    for p in &parents {
        lines.insert((p.clone(), 0));
    }
    for d in dirs {
        lines.insert((d.clone(), 1));
    }
    for (d, recursive) in lines {
        if recursive == 1 {
            out.push_str(&format!("/{d}/\n"));
        } else if !dirs.contains(&d) {
            out.push_str(&format!("/{d}/\n!/{d}/*/\n"));
        }
    }
    out
}

fn dir_size(dir: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let Ok(md) = e.path().symlink_metadata() else {
                continue;
            };
            if md.is_dir() {
                stack.push(e.path());
            } else {
                total += md.len();
            }
        }
    }
    total
}

fn human(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn cone_dirs_drop_nested_and_root_files() {
        let paths = ["a/b/c.rs", "a/d.rs", "README.md", "x/y.rs", "a/b/e/f.rs"]
            .map(String::from)
            .to_vec();
        assert_eq!(cone_dirs(&paths), vec!["a", "x"]);
    }

    #[test]
    fn cone_file_lists_parents_and_dirs() {
        let f = cone_file(&["a/b".to_string(), "x".to_string()]);
        assert_eq!(f, "/*\n!/*/\n/a/\n!/a/*/\n/a/b/\n/x/\n");
    }

    #[test]
    fn human_sizes() {
        assert_eq!(human(10), "10 B");
        assert_eq!(human(1536), "1.5 KiB");
        assert_eq!(human(3 * 1024 * 1024 * 1024), "3.0 GiB");
    }
}
