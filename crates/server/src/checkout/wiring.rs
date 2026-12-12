//! Glue between the worktree manager and the rest of the server: settings, the watched
//! repo mapping, runs and the sweeper.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use prr_ai::schema::CheckoutPrompt;
use prr_core::db::{Db, WatchedRepo};
use prr_core::model::{PrRef, PrState, PrSummary};
use prr_core::settings::Settings;

use crate::ai::context::ContextPr;

use super::worktree::{CheckoutLease, CheckoutRequest, PendingLease, WorktreeManager};

/// Sweep period of the worktree sweeper.
pub const SWEEP_EVERY: Duration = Duration::from_secs(60 * 60);

/// A watched repo and the account that watches it.
#[derive(Debug, Clone)]
pub struct WatchedMatch {
    pub repo: WatchedRepo,
    pub forge: String,
    pub host: String,
}

/// The watched repo of a PR (owner and repo compared case-insensitively).
pub async fn watched_repo_for(db: &Db, pr: &PrRef) -> Option<WatchedRepo> {
    for a in db.list_accounts().await.ok()? {
        if a.forge != pr.forge.as_str() || a.host != pr.host {
            continue;
        }
        let found = db
            .list_watched_repos(a.id)
            .await
            .ok()?
            .into_iter()
            .find(|w| {
                w.owner.eq_ignore_ascii_case(&pr.owner) && w.repo.eq_ignore_ascii_case(&pr.repo)
            });
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Every watched repo with its account's forge and host.
pub async fn all_watched(db: &Db) -> Vec<WatchedMatch> {
    let mut out = Vec::new();
    for a in db.list_accounts().await.unwrap_or_default() {
        for w in db.list_watched_repos(a.id).await.unwrap_or_default() {
            out.push(WatchedMatch {
                repo: w,
                forge: a.forge.clone(),
                host: a.host.clone(),
            });
        }
    }
    out
}

/// `Some((owner, repo))` of a fork source, when it differs from the PR repo.
fn fork_source(source_repo: Option<&str>, pr: &PrRef) -> Option<(String, String)> {
    let full = source_repo?;
    let (owner, repo) = full.split_once('/')?;
    let same = owner.eq_ignore_ascii_case(&pr.owner) && repo.eq_ignore_ascii_case(&pr.repo);
    (!same && !owner.is_empty() && !repo.is_empty()).then(|| (owner.to_owned(), repo.to_owned()))
}

/// Builds the request of one run.
pub fn request_for(
    pr_key: &str,
    detail: &ContextPr,
    checkout_path: PathBuf,
    changed_paths: Vec<String>,
) -> CheckoutRequest {
    let pr = &detail.pr;
    CheckoutRequest {
        pr_key: pr_key.to_owned(),
        forge: pr.forge,
        host: pr.host.clone(),
        owner: pr.owner.clone(),
        repo: pr.repo.clone(),
        number: u64::from(pr.number),
        head_sha: detail.head_sha.clone(),
        head_branch: detail.head_ref.clone(),
        source_repo: fork_source(detail.source_repo.as_deref(), pr),
        checkout_path,
        changed_paths,
    }
}

/// The two reasons that never reach the manager.
pub fn reason_off() -> String {
    "Checkout mode is off".to_owned()
}

pub fn reason_no_path(owner: &str, repo: &str) -> String {
    format!("no local checkout set for {owner}/{repo}")
}

/// The setting and the repo mapping: the local clone to use, or the reason for API-only.
pub async fn precheck(db: &Db, pr: &PrRef) -> Result<PathBuf, String> {
    let settings = Settings::load(db).await.map_err(|e| e.to_string())?;
    if !settings.checkout.enabled {
        return Err(reason_off());
    }
    watched_repo_for(db, pr)
        .await
        .and_then(|w| w.checkout_path)
        .filter(|p| !p.trim().is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| reason_no_path(&pr.owner, &pr.repo))
}

/// A run that reads a worktree. Keep it alive for the whole run.
#[derive(Debug)]
pub struct CheckoutRun {
    pub lease: CheckoutLease,
    /// The moved context: `<worktree>/.prr-context/<key>`.
    pub ctx_dir: PathBuf,
    pub prompt: CheckoutPrompt,
}

/// A queued chat turn's claim on a worktree: it holds no lease until the turn starts.
#[derive(Debug, Clone)]
pub struct PendingRun {
    pub lease: PendingLease,
    pub ctx_dir: PathBuf,
}

impl CheckoutRun {
    /// Gives up the lease (see `CheckoutLease::into_pending`).
    pub fn into_pending(self) -> PendingRun {
        PendingRun {
            lease: self.lease.into_pending(),
            ctx_dir: self.ctx_dir,
        }
    }
}

/// What `place` decided.
#[derive(Debug)]
pub enum Placed {
    Checkout(Box<CheckoutRun>),
    Api,
}

/// Tries to give a run with a built `ctx_dir` a worktree: acquires it and moves the context
/// to `<worktree>/.prr-context/<key>/`. Every step goes to `log` (the job log lines of the
/// spec); any failure is `Placed::Api` with the reason logged and the context left as built.
pub async fn place(
    db: &Db,
    wt: &WorktreeManager,
    pr_key: &str,
    pr: &ContextPr,
    ctx_dir: &Path,
    key: &str,
    log: &mut Vec<String>,
) -> Placed {
    let path = match precheck(db, &pr.pr).await {
        Ok(p) => p,
        Err(reason) => {
            log.push(format!("API only: {reason}"));
            return Placed::Api;
        }
    };
    log.push("Checkout: preparing worktree".to_owned());
    let lease = match wt
        .acquire(request_for(pr_key, pr, path, changed_paths_of(ctx_dir)))
        .await
    {
        Ok(l) => l,
        Err(reason) => {
            log.push(format!("API only: {reason}"));
            return Placed::Api;
        }
    };
    mask_changed_files(&lease.dir, &changed_paths_of(ctx_dir), log);
    let moved = match crate::ai::context::move_into_worktree(ctx_dir, &lease.dir, key) {
        Ok(d) => d,
        Err(e) => {
            let reason = format!("could not place the context in the worktree: {e:#}");
            wt.note_failure(pr_key, &reason);
            log.push(format!("API only: {reason}"));
            return Placed::Api;
        }
    };
    Placed::Checkout(Box::new(run_of(lease, moved, key, log)))
}

fn run_of(lease: CheckoutLease, ctx_dir: PathBuf, key: &str, log: &mut Vec<String>) -> CheckoutRun {
    let shape = if lease.sparse {
        format!("sparse: {} dirs", lease.sparse_dirs.len())
    } else {
        "full".to_owned()
    };
    log.push(format!(
        "Checkout ready ({shape}) at {}",
        lease.dir.display()
    ));
    let prompt = CheckoutPrompt {
        prefix: format!("./{}/{key}/", crate::ai::context::WORKTREE_CONTEXT_DIR),
        sparse_dirs: lease.sparse.then(|| lease.sparse_dirs.clone()),
    };
    CheckoutRun {
        lease,
        ctx_dir,
        prompt,
    }
}

/// Paths under `<ctx>/files/{head,base}`: the changed files a context was built for.
fn changed_paths_of(ctx_dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut std::collections::BTreeSet<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(root, &p, out);
            } else if let Ok(rel) = p.strip_prefix(root) {
                out.insert(rel.to_string_lossy().into_owned());
            }
        }
    }
    let mut out = std::collections::BTreeSet::new();
    for side in ["head", "base"] {
        let root = ctx_dir.join("files").join(side);
        walk(&root, &root, &mut out);
    }
    out.into_iter().collect()
}

/// Masks obvious secrets (decision 127) in the changed files of a prr-owned worktree, the same
/// way the context builder masks the API-mode copies. The engine reads these files directly in
/// checkout mode. Only regular UTF-8 files inside `dir` are touched; the user's own clone is
/// never passed here. Returns how many secrets were masked (also logged when above zero).
pub fn mask_changed_files(dir: &Path, changed: &[String], log: &mut Vec<String>) -> usize {
    let mut total = 0;
    for rel in changed {
        let rel = Path::new(rel);
        if rel.is_absolute()
            || rel
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            continue;
        }
        let path = dir.join(rel);
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let (masked, hits) = crate::ai::secrets::mask(&text);
        if hits.is_empty() {
            continue;
        }
        if std::fs::write(&path, masked).is_ok() {
            total += hits.len();
        } else {
            // Better no checkout than an unmasked one.
            let _ = std::fs::remove_file(&path);
        }
    }
    if total > 0 {
        log.push(format!("{total} secret(s) masked in the checkout"));
    }
    total
}

/// `path` lies under `dir`. The stored context dir is canonical, the lease dir may go through a
/// symlinked cache dir: compare canonical paths (raw ones when canonicalizing fails).
fn inside(path: &Path, dir: &Path) -> bool {
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    canon(path).starts_with(canon(dir))
}

/// A chat turn on a context that already sits in a worktree: takes the worktree again.
/// `None` when it cannot (the reason is logged) or the worktree was recreated and the
/// context is gone; the caller then builds a new context.
pub async fn reacquire(
    db: &Db,
    wt: &WorktreeManager,
    pr_key: &str,
    pr: &ContextPr,
    ctx_dir: &Path,
    key: &str,
    log: &mut Vec<String>,
) -> Option<CheckoutRun> {
    let path = match precheck(db, &pr.pr).await {
        Ok(p) => p,
        Err(reason) => {
            log.push(format!("API only: {reason}"));
            return None;
        }
    };
    log.push("Checkout: preparing worktree".to_owned());
    let req = request_for(pr_key, pr, path, changed_paths_of(ctx_dir));
    match wt.acquire(req).await {
        Ok(lease) if ctx_dir.is_dir() && inside(ctx_dir, &lease.dir) => {
            mask_changed_files(&lease.dir, &changed_paths_of(ctx_dir), log);
            Some(run_of(lease, ctx_dir.to_path_buf(), key, log))
        }
        Ok(_) => None,
        Err(reason) => {
            log.push(format!("API only: {reason}"));
            None
        }
    }
}

/// Keys of the open PRs in the inbox cache. Others count as closed (closed, merged or unknown).
async fn open_pr_keys(db: &Db) -> HashSet<String> {
    let mut open = HashSet::new();
    for a in db.list_accounts().await.unwrap_or_default() {
        for row in db.list_pr_cache(a.id).await.unwrap_or_default() {
            if let Ok(s) = serde_json::from_str::<PrSummary>(&row.summary_json)
                && s.state == PrState::Open
            {
                open.insert(row.pr_key);
            }
        }
    }
    open
}

/// One sweep: closed and unknown PRs, and worktrees idle for `cleanup_days`.
pub async fn sweep_once(db: &Db, wt: &WorktreeManager) {
    let Ok(settings) = Settings::load(db).await else {
        return;
    };
    let open = open_pr_keys(db).await;
    let days = u64::from(settings.checkout.cleanup_days.max(1));
    // An empty cache (nothing synced yet) says nothing about closed PRs: only age counts then.
    let stats = wt
        .sweep(
            |key| !open.is_empty() && !open.contains(key),
            Duration::from_secs(days * 24 * 60 * 60),
        )
        .await;
    if stats.removed > 0 {
        tracing::info!(removed = stats.removed, "removed old worktrees");
    }
}

/// Sweeper: at start, hourly, and after each sync cycle.
pub fn spawn_sweeper(
    db: Db,
    wt: WorktreeManager,
    sync: std::sync::Arc<crate::sync::SyncCtx>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            sweep_once(&db, &wt).await;
            tokio::select! {
                () = tokio::time::sleep(SWEEP_EVERY) => {}
                () = sync.cycle_done() => {}
            }
        }
    })
}

#[cfg(test)]
mod mask_tests {
    use super::*;

    #[test]
    fn changed_files_are_masked_in_place_and_others_are_left() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let key = ["AK", "IA", "ABCDEFGHIJKLMNOP"].concat();
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/a.env"), format!("a\nK={key}\nb\n")).unwrap();
        std::fs::write(d.join("untouched.env"), format!("K={key}\n")).unwrap();
        std::fs::write(d.join("bin.dat"), [0xff, 0xfe, 0x00]).unwrap();
        std::fs::write(d.join("clean.txt"), "nothing here\n").unwrap();
        let outside = tmp.path().join("outside.env");
        std::fs::create_dir_all(d.join("wt")).unwrap();
        std::fs::write(&outside, format!("K={key}\n")).unwrap();
        std::os::unix::fs::symlink(&outside, d.join("wt/link.env")).unwrap();
        std::fs::write(d.join("wt/own.env"), format!("K={key}\n")).unwrap();

        let wt = d.join("wt");
        let mut log = Vec::new();
        let n = mask_changed_files(
            &wt,
            &[
                "own.env".to_owned(),
                "link.env".to_owned(),
                "missing.env".to_owned(),
                "../outside.env".to_owned(),
                "/etc/passwd".to_owned(),
            ],
            &mut log,
        );
        assert_eq!(n, 1);
        assert_eq!(log, vec!["1 secret(s) masked in the checkout"]);
        let own = std::fs::read_to_string(wt.join("own.env")).unwrap();
        assert!(!own.contains(&key) && own.contains("[masked by prr: aws-access-key-id]"));
        // A symlink and a path outside the worktree are never followed.
        assert!(std::fs::read_to_string(&outside).unwrap().contains(&key));

        let n = mask_changed_files(
            d,
            &["src/a.env".into(), "bin.dat".into(), "clean.txt".into()],
            &mut log,
        );
        assert_eq!(n, 1);
        let a = std::fs::read_to_string(d.join("src/a.env")).unwrap();
        assert_eq!(a, "a\nK=[masked by prr: aws-access-key-id]\nb\n");
        assert!(
            std::fs::read_to_string(d.join("untouched.env"))
                .unwrap()
                .contains(&key)
        );
        assert_eq!(
            std::fs::read(d.join("bin.dat")).unwrap(),
            [0xff, 0xfe, 0x00]
        );
        assert_eq!(
            std::fs::read_to_string(d.join("clean.txt")).unwrap(),
            "nothing here\n"
        );
    }
}
