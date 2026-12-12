//! Checkout manager tests with real git in temp dirs. No network: the "forge" urls are rewritten to
//! local bare repos by `url.<path>.insteadOf` in the user clone.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use prr_core::model::Forge;
use tempfile::TempDir;

use super::git::Git;
use super::remote::{detect_checkout, find_matching_remote};
use super::worktree::{CheckoutRequest, WorktreeManager};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write(dir: &Path, rel: &str, body: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, body).unwrap();
}

fn commit_all(dir: &Path, msg: &str) -> String {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", msg]);
    git(dir, &["rev-parse", "HEAD"])
}

struct Fx {
    tmp: TempDir,
    origin: PathBuf,
    user: PathBuf,
    head7: String,
    head8: String,
    head9: String,
    feature: String,
    fork: String,
}

const PR_KEY_7: &str = "github:github.com/acme/api#7";

fn fixture() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let work = root.join("work");
    let origin = root.join("origin.git");
    let forkrepo = root.join("fork.git");
    let user = root.join("user");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    write(&work, "README.md", "readme\n");
    write(&work, "src/lib.rs", "base lib\n");
    write(&work, "src/deep/a.rs", "a\n");
    write(&work, "docs/guide.md", "guide\n");
    write(&work, "other/x.txt", "x\n");
    commit_all(&work, "base");

    git(&root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
    git(&root, &["init", "-q", "--bare", "-b", "main", "fork.git"]);
    git(&work, &["push", "-q", origin.to_str().unwrap(), "main"]);
    git(&root, &["clone", "-q", origin.to_str().unwrap(), "user"]);

    let branch = |name: &str, f: &dyn Fn(&Path)| -> String {
        git(&work, &["checkout", "-q", "-b", name, "main"]);
        f(&work);
        let sha = commit_all(&work, name);
        git(&work, &["checkout", "-q", "main"]);
        sha
    };
    let head7 = branch("pr7", &|w| {
        write(w, "src/lib.rs", "pr7 lib\n");
        write(w, "src/deep/b.rs", "b\n");
    });
    let head8 = branch("pr8", &|w| write(w, "other/x.txt", "x8\n"));
    let head9 = branch("pr9", &|w| write(w, ".prr-context/note", "mine\n"));
    let feature = branch("feature", &|w| write(w, "feature.txt", "feature\n"));
    let fork = branch("fork-branch", &|w| write(w, "fork.txt", "fork\n"));

    let o = origin.to_str().unwrap();
    for (n, sha) in [(7, &head7), (8, &head8), (9, &head9)] {
        git(
            &work,
            &["push", "-q", o, &format!("{sha}:refs/pull/{n}/head")],
        );
    }
    git(&work, &["push", "-q", o, "feature:refs/heads/feature"]);
    git(
        &work,
        &[
            "push",
            "-q",
            forkrepo.to_str().unwrap(),
            "fork-branch:refs/heads/fork-branch",
        ],
    );

    // The user clone: urls look like the forges, insteadOf sends them to the local bare repos.
    git(
        &user,
        &[
            "remote",
            "set-url",
            "origin",
            "https://github.com/acme/api.git",
        ],
    );
    git(
        &user,
        &["remote", "add", "bb", "https://bitbucket.org/acme/api.git"],
    );
    for from in [
        "https://github.com/acme/api.git",
        "https://bitbucket.org/acme/api.git",
    ] {
        git(
            &user,
            &["config", "--add", &format!("url.{o}.insteadOf"), from],
        );
    }
    git(
        &user,
        &[
            "config",
            "--add",
            &format!("url.{}.insteadOf", forkrepo.to_str().unwrap()),
            "https://bitbucket.org/bob/api.git",
        ],
    );
    Fx {
        tmp,
        origin,
        user,
        head7,
        head8,
        head9,
        feature,
        fork,
    }
}

/// The fixture remotes are local bare repos (through `insteadOf`).
fn local_git() -> Git {
    Git {
        allow_local_remotes: true,
        ..Git::default()
    }
}

fn manager(fx: &Fx) -> WorktreeManager {
    WorktreeManager::new(fx.tmp.path().join("cache/prr/worktrees"))
        .with_git(local_git())
        .with_free_space(Arc::new(|_| Ok(u64::MAX / 2)))
}

fn req(fx: &Fx, number: u64, sha: &str, changed: &[&str]) -> CheckoutRequest {
    CheckoutRequest {
        pr_key: format!("github:github.com/acme/api#{number}"),
        forge: Forge::Github,
        host: "github.com".into(),
        owner: "acme".into(),
        repo: "api".into(),
        number,
        head_sha: sha.into(),
        head_branch: format!("pr{number}"),
        source_repo: None,
        checkout_path: fx.user.clone(),
        changed_paths: changed.iter().map(|s| s.to_string()).collect(),
    }
}

fn bb_req(fx: &Fx, sha: &str, branch: &str, source: Option<(&str, &str)>) -> CheckoutRequest {
    CheckoutRequest {
        pr_key: "bitbucket:bitbucket.org/acme/api#3".into(),
        forge: Forge::Bitbucket,
        host: "bitbucket.org".into(),
        owner: "acme".into(),
        repo: "api".into(),
        number: 3,
        head_sha: sha.into(),
        head_branch: branch.into(),
        source_repo: source.map(|(o, r)| (o.into(), r.into())),
        checkout_path: fx.user.clone(),
        changed_paths: vec![],
    }
}

fn read(dir: &Path, rel: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(rel)).ok()
}

/// Everything about the user clone that must not change.
fn snapshot(user: &Path) -> String {
    let fetch_head = std::fs::metadata(user.join(".git/FETCH_HEAD")).and_then(|m| m.modified());
    format!(
        "{}\n--\n{}\n--\n{}\n--\n{}\n--\n{}\n--\n{:?}",
        git(user, &["config", "--local", "--list"]),
        git(user, &["status", "--porcelain"]),
        git(user, &["for-each-ref"]),
        git(user, &["branch", "-a"]),
        git(user, &["rev-parse", "HEAD"]),
        fetch_head.ok()
    )
}

fn admin_entries(user: &Path) -> usize {
    std::fs::read_dir(user.join(".git/worktrees"))
        .map(|d| d.count())
        .unwrap_or(0)
}

#[tokio::test]
async fn full_checkout_has_the_head_content() {
    let fx = fixture();
    let m = manager(&fx);
    let lease = m
        .acquire(req(&fx, 7, &fx.head7, &["src/lib.rs"]))
        .await
        .unwrap();
    assert!(!lease.sparse);
    assert!(lease.sparse_dirs.is_empty());
    assert!(lease.dir.starts_with(m.root()));
    assert_eq!(read(&lease.dir, "src/lib.rs").unwrap(), "pr7 lib\n");
    assert_eq!(read(&lease.dir, "src/deep/b.rs").unwrap(), "b\n");
    assert_eq!(read(&lease.dir, "other/x.txt").unwrap(), "x\n");
    assert_eq!(git(&lease.dir, &["rev-parse", "HEAD"]), fx.head7);
    assert!(m.exists(PR_KEY_7));
    assert_eq!(m.reason(PR_KEY_7), None);
}

#[tokio::test]
async fn sparse_checkout_has_changed_dirs_parents_and_root_files() {
    let fx = fixture();
    let m = manager(&fx).with_sparse_threshold(0);
    let lease = m
        .acquire(req(&fx, 7, &fx.head7, &["src/deep/b.rs", "README.md"]))
        .await
        .unwrap();
    assert!(lease.sparse);
    assert_eq!(lease.sparse_dirs, vec!["src/deep"]);
    let d = &lease.dir;
    assert_eq!(read(d, "README.md").unwrap(), "readme\n");
    assert_eq!(read(d, "src/lib.rs").unwrap(), "pr7 lib\n");
    assert_eq!(read(d, "src/deep/a.rs").unwrap(), "a\n");
    assert_eq!(read(d, "src/deep/b.rs").unwrap(), "b\n");
    assert!(read(d, "docs/guide.md").is_none());
    assert!(read(d, "other/x.txt").is_none());
}

#[tokio::test]
async fn an_unchanged_head_reuses_the_worktree() {
    let fx = fixture();
    let m = manager(&fx);
    let r = req(&fx, 7, &fx.head7, &["src/lib.rs"]);
    let dir = m.acquire(r.clone()).await.unwrap().dir;
    write(&dir, "marker.txt", "still here");
    let again = m.acquire(r).await.unwrap();
    assert_eq!(read(&again.dir, "marker.txt").unwrap(), "still here");
}

#[tokio::test]
async fn a_new_head_or_a_new_sparse_set_recreates_the_worktree() {
    let fx = fixture();
    let m = manager(&fx);
    let dir = m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap().dir;
    write(&dir, "marker.txt", "old");

    // Same PR number, new head: the worktree shows pr8 content.
    git(&fx.origin, &["update-ref", "refs/pull/7/head", &fx.head8]);
    let lease = m.acquire(req(&fx, 7, &fx.head8, &[])).await.unwrap();
    assert!(read(&lease.dir, "marker.txt").is_none());
    assert_eq!(read(&lease.dir, "other/x.txt").unwrap(), "x8\n");
    assert_eq!(read(&lease.dir, "src/lib.rs").unwrap(), "base lib\n");
    drop(lease);

    // Same head, sparse now: recreated with the smaller set.
    let sparse = m.clone_with_threshold(0);
    let lease = sparse
        .acquire(req(&fx, 7, &fx.head8, &["other/x.txt"]))
        .await
        .unwrap();
    assert!(lease.sparse);
    assert!(read(&lease.dir, "src/lib.rs").is_none());
    assert_eq!(read(&lease.dir, "other/x.txt").unwrap(), "x8\n");
    assert_eq!(admin_entries(&fx.user), 1);
}

#[tokio::test]
async fn a_worktree_in_use_is_not_replaced_by_another_head() {
    let fx = fixture();
    let m = manager(&fx);
    let first = m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap();
    write(&first.dir, "marker.txt", "mine");

    // A run at head 8 while the first lease lives: API-only reason, nothing touched.
    git(&fx.origin, &["update-ref", "refs/pull/7/head", &fx.head8]);
    let reason = m.acquire(req(&fx, 7, &fx.head8, &[])).await.unwrap_err();
    assert_eq!(
        reason,
        format!("worktree in use by another run at {}", &fx.head7[..7])
    );
    // A busy worktree is passing: not kept as the PR's lasting reason.
    assert_eq!(m.reason(PR_KEY_7), None);
    assert_eq!(read(&first.dir, "marker.txt").unwrap(), "mine");
    assert_eq!(git(&first.dir, &["rev-parse", "HEAD"]), fx.head7);

    // The same head still shares the worktree.
    let same = m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap();
    assert_eq!(same.dir, first.dir);
    drop(same);

    // Released: head 8 rebuilds it.
    drop(first);
    let second = m.acquire(req(&fx, 7, &fx.head8, &[])).await.unwrap();
    assert!(read(&second.dir, "marker.txt").is_none());
    assert_eq!(git(&second.dir, &["rev-parse", "HEAD"]), fx.head8);
    assert_eq!(m.reason(PR_KEY_7), None);
}

#[tokio::test]
async fn a_pending_lease_does_not_block_a_new_head_and_retakes_only_the_same_one() {
    let fx = fixture();
    let m = manager(&fx);
    let first = m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap();
    let pending = first.into_pending();

    // A queued run holds nothing: a new head rebuilds the worktree.
    git(&fx.origin, &["update-ref", "refs/pull/7/head", &fx.head8]);
    let second = m.acquire(req(&fx, 7, &fx.head8, &[])).await.unwrap();
    assert!(m.retake(&pending).await.is_none(), "head changed meanwhile");
    drop(second);

    // Unchanged: retaking holds the worktree again.
    let again = m.acquire(req(&fx, 7, &fx.head8, &[])).await.unwrap();
    let pending = again.into_pending();
    let held = m.retake(&pending).await.unwrap();
    assert!(!m.remove_pr(PR_KEY_7).await, "retaken lease is in use");
    drop(held);
    assert!(m.remove_pr(PR_KEY_7).await);
    assert!(m.retake(&pending).await.is_none(), "removed meanwhile");
}

#[tokio::test]
async fn repo_folders_do_not_collide_and_old_ones_are_still_swept() {
    use super::worktree::repo_dir_name as name;
    assert_ne!(
        name("github", "github.com", "acme", "x-y"),
        name("github", "github.com", "acme-x", "y")
    );
    assert_eq!(
        name("github", "github.com", "acme", "api"),
        name("github", "github.com", "acme", "api")
    );

    let fx = fixture();
    let m = manager(&fx);
    // A folder in the old naming, with its sidecar.
    let old = m.root().join("github-github.com-acme-api");
    std::fs::create_dir_all(old.join("7")).unwrap();
    std::fs::write(old.join("7/old.txt"), "old").unwrap();
    std::fs::write(old.join(".repo-key"), "github:github.com/acme/api").unwrap();

    let lease = m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap();
    assert!(!lease.dir.starts_with(&old), "old folder is not reused");
    assert!(read(&lease.dir, "old.txt").is_none());
    assert_eq!(m.usage().count, 2);
    assert_eq!(m.dir_of(PR_KEY_7).unwrap(), lease.dir, "new folder wins");
    drop(lease);

    let stats = m.clear_all().await;
    assert_eq!((stats.removed, stats.skipped_in_use), (2, 0));
    assert!(!old.join("7").exists());
    assert_eq!(m.usage().count, 0);
}

#[tokio::test]
async fn symlinks_of_the_pr_are_checked_out_as_plain_files() {
    let fx = fixture();
    // A new commit at the head of PR 10 with a link to a file outside the worktree.
    let work = fx.tmp.path().join("work");
    let secret = fx.tmp.path().join("secret.txt");
    std::fs::write(&secret, "top secret").unwrap();
    git(&work, &["checkout", "-q", "-b", "pr10", "main"]);
    std::os::unix::fs::symlink(&secret, work.join("link")).unwrap();
    let head10 = commit_all(&work, "pr10");
    git(
        &work,
        &[
            "push",
            "-q",
            fx.origin.to_str().unwrap(),
            &format!("{head10}:refs/pull/10/head"),
        ],
    );
    let before = snapshot(&fx.user);

    let m = manager(&fx);
    let lease = m.acquire(req(&fx, 10, &head10, &[])).await.unwrap();
    let link = lease.dir.join("link");
    let md = std::fs::symlink_metadata(&link).unwrap();
    assert!(md.is_file() && !md.file_type().is_symlink());
    assert_eq!(
        std::fs::read_to_string(&link).unwrap(),
        secret.to_str().unwrap()
    );
    drop(lease);

    let sparse = m.clone_with_threshold(0);
    let lease = sparse.acquire(req(&fx, 10, &head10, &["a/b.rs"])).await;
    let lease = lease.unwrap();
    let md = std::fs::symlink_metadata(lease.dir.join("link")).unwrap();
    assert!(md.is_file() && !md.file_type().is_symlink());
    assert_eq!(snapshot(&fx.user), before, "user clone config unchanged");
    assert!(
        !git(&fx.user, &["config", "--local", "--list"]).contains("symlinks"),
        "no core.symlinks written"
    );
}

impl WorktreeManager {
    /// Same root, a different sparse threshold (tests).
    fn clone_with_threshold(&self, bytes: u64) -> Self {
        WorktreeManager::new(self.root().to_path_buf())
            .with_git(local_git())
            .with_free_space(Arc::new(|_| Ok(u64::MAX / 2)))
            .with_sparse_threshold(bytes)
    }
}

#[tokio::test]
async fn hooks_never_run() {
    let fx = fixture();
    let marker = fx.tmp.path().join("hook-ran");
    let hook = fx.user.join(".git/hooks/post-checkout");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, format!("#!/bin/sh\ntouch {}\n", marker.display())).unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let m = manager(&fx);
    let lease = m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap();
    let sparse = m.clone_with_threshold(0);
    drop(lease);
    sparse
        .acquire(req(&fx, 8, &fx.head8, &["other/x.txt"]))
        .await
        .unwrap();
    m.remove_pr(PR_KEY_7).await;
    assert!(!marker.exists());
}

#[tokio::test]
async fn the_user_clone_is_unchanged_by_create_and_remove() {
    let fx = fixture();
    let before = snapshot(&fx.user);
    let m = manager(&fx);
    let lease = m
        .acquire(req(&fx, 7, &fx.head7, &["src/lib.rs"]))
        .await
        .unwrap();
    assert_eq!(snapshot(&fx.user), before, "after create");
    assert_eq!(admin_entries(&fx.user), 1);
    drop(lease);
    assert!(m.remove_pr(PR_KEY_7).await);
    assert_eq!(snapshot(&fx.user), before, "after remove");
    assert_eq!(admin_entries(&fx.user), 0);
    // The sparse flavour leaves the shared config alone too.
    let s = m.clone_with_threshold(0);
    s.acquire(req(&fx, 7, &fx.head7, &["src/deep/b.rs"]))
        .await
        .unwrap();
    assert_eq!(snapshot(&fx.user), before, "after sparse create");
}

#[tokio::test]
async fn a_user_own_worktree_survives_the_removal_of_ours() {
    let fx = fixture();
    let own = fx.tmp.path().join("own-wt");
    git(
        &fx.user,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            own.to_str().unwrap(),
            "HEAD",
        ],
    );
    let m = manager(&fx);
    drop(m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap());
    assert!(m.remove_pr(PR_KEY_7).await);
    assert_eq!(admin_entries(&fx.user), 1);
    assert!(own.join("README.md").exists());
}

#[tokio::test]
async fn matching_picks_the_right_remote_and_nothing_for_others() {
    let fx = fixture();
    let g = Git::default();
    let m = find_matching_remote(&g, &fx.user, "github.com", "ACME", "Api").await;
    assert_eq!(m.unwrap().0, "origin");
    let m = find_matching_remote(&g, &fx.user, "bitbucket.org", "acme", "api").await;
    assert_eq!(m.unwrap().0, "bb");
    assert!(
        find_matching_remote(&g, &fx.user, "github.com", "acme", "other")
            .await
            .is_none()
    );
    assert!(
        find_matching_remote(&g, &fx.user, "ghe.example.com", "acme", "api")
            .await
            .is_none()
    );
}

#[tokio::test]
async fn detect_finds_the_toplevel_and_remotes() {
    let fx = fixture();
    let sub = fx.user.join("src");
    let d = detect_checkout(&sub).await.unwrap();
    assert_eq!(
        d.toplevel.canonicalize().unwrap(),
        fx.user.canonicalize().unwrap()
    );
    assert!(d.remotes.iter().any(|(n, _)| n == "origin"));
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    assert!(detect_checkout(&plain).await.is_none());
    assert!(
        detect_checkout(&fx.tmp.path().join("missing"))
            .await
            .is_none()
    );
}

#[tokio::test]
async fn no_matching_remote_is_a_reason() {
    let fx = fixture();
    let m = manager(&fx);
    let mut r = req(&fx, 7, &fx.head7, &[]);
    r.repo = "other".into();
    let reason = m.acquire(r).await.unwrap_err();
    assert!(reason.starts_with("no remote in "), "{reason}");
    assert!(
        reason.ends_with("matches github.com/acme/other"),
        "{reason}"
    );
    assert_eq!(m.reason(PR_KEY_7), Some(reason));
    // Success clears it.
    m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap();
    assert_eq!(m.reason(PR_KEY_7), None);
}

#[tokio::test]
async fn not_a_repo_or_missing_path_is_a_reason() {
    let fx = fixture();
    let m = manager(&fx);
    let plain = fx.tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    for p in [plain, fx.tmp.path().join("missing")] {
        let mut r = req(&fx, 7, &fx.head7, &[]);
        r.checkout_path = p.clone();
        let reason = m.acquire(r).await.unwrap_err();
        assert_eq!(
            reason,
            format!("checkout path {} is not a git repository", p.display())
        );
    }
}

#[tokio::test]
async fn fetch_failure_is_a_reason() {
    let fx = fixture();
    let m = manager(&fx);
    let reason = m
        .acquire(req(&fx, 99, &"b".repeat(40), &[]))
        .await
        .unwrap_err();
    assert!(reason.starts_with("fetch failed: "), "{reason}");
}

#[tokio::test]
async fn a_head_the_fetch_did_not_bring_is_a_reason() {
    let fx = fixture();
    let m = manager(&fx);
    let reason = m
        .acquire(req(&fx, 7, &"a".repeat(40), &[]))
        .await
        .unwrap_err();
    assert_eq!(reason, "PR head aaaaaaa not found after fetch");
}

#[tokio::test]
async fn a_slow_fetch_times_out() {
    let fx = fixture();
    let m = manager(&fx).with_git(Git {
        timeout: Duration::from_secs(60),
        fetch_timeout: Duration::from_millis(1),
        allow_local_remotes: true,
    });
    let reason = m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap_err();
    assert!(reason.starts_with("timed out after "), "{reason}");
}

#[tokio::test]
async fn too_little_disk_is_a_reason() {
    let fx = fixture();
    let m = manager(&fx).with_free_space(Arc::new(|_| Ok(0)));
    let reason = m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap_err();
    assert!(
        reason.starts_with("not enough disk space (need "),
        "{reason}"
    );
    assert!(reason.contains("free 0 B"), "{reason}");
    assert!(!m.exists(PR_KEY_7));
}

#[tokio::test]
async fn a_tracked_prr_context_is_refused() {
    let fx = fixture();
    let m = manager(&fx);
    let reason = m.acquire(req(&fx, 9, &fx.head9, &[])).await.unwrap_err();
    assert_eq!(reason, "repo contains .prr-context; cannot add context");
    assert!(!m.exists("github:github.com/acme/api#9"));
    assert_eq!(admin_entries(&fx.user), 0);
}

#[tokio::test]
async fn bitbucket_fetches_the_branch_from_the_matched_remote_or_the_fork() {
    let fx = fixture();
    let m = manager(&fx);
    let before = snapshot(&fx.user);
    let lease = m
        .acquire(bb_req(&fx, &fx.feature, "feature", None))
        .await
        .unwrap();
    assert_eq!(read(&lease.dir, "feature.txt").unwrap(), "feature\n");
    drop(lease);
    // Same repo named as source is not a fork.
    let lease = m
        .acquire(bb_req(&fx, &fx.feature, "feature", Some(("ACME", "api"))))
        .await
        .unwrap();
    drop(lease);

    let lease = m
        .acquire(bb_req(&fx, &fx.fork, "fork-branch", Some(("bob", "api"))))
        .await
        .unwrap();
    assert_eq!(read(&lease.dir, "fork.txt").unwrap(), "fork\n");
    assert_eq!(git(&lease.dir, &["rev-parse", "HEAD"]), fx.fork);
    drop(lease);
    m.remove_pr("bitbucket:bitbucket.org/acme/api#3").await;
    assert_eq!(snapshot(&fx.user), before);
}

#[tokio::test]
async fn remove_pr_deletes_the_worktree_and_waits_for_a_lease() {
    let fx = fixture();
    let m = manager(&fx);
    let lease = m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap();
    let dir = lease.dir.clone();
    assert!(!m.remove_pr(PR_KEY_7).await, "in use");
    assert!(dir.is_dir());
    drop(lease);
    assert!(m.remove_pr(PR_KEY_7).await);
    assert!(!dir.exists());
    assert!(!m.exists(PR_KEY_7));
    assert!(!m.remove_pr(PR_KEY_7).await, "nothing left");
}

#[tokio::test]
async fn sweep_removes_closed_prs_and_old_ones() {
    let fx = fixture();
    let m = manager(&fx);
    drop(m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap());
    drop(m.acquire(req(&fx, 8, &fx.head8, &[])).await.unwrap());
    let week = Duration::from_secs(7 * 24 * 3600);

    let stats = m.sweep(|k| k.ends_with("#7"), week).await;
    assert_eq!((stats.removed, stats.skipped_in_use), (1, 0));
    assert!(stats.bytes_freed > 0);
    assert!(!m.exists(PR_KEY_7));
    assert!(m.exists("github:github.com/acme/api#8"));

    // Fresh and open: kept.
    assert_eq!(m.sweep(|_| false, week).await.removed, 0);

    // Not used for 8 days: removed.
    let used = m
        .dir_of("github:github.com/acme/api#8")
        .unwrap()
        .parent()
        .unwrap()
        .join("8.used");
    let old = SystemTime::now() - Duration::from_secs(8 * 24 * 3600);
    std::fs::File::options()
        .write(true)
        .open(&used)
        .unwrap()
        .set_modified(old)
        .unwrap();
    assert_eq!(m.sweep(|_| false, week).await.removed, 1);
    assert_eq!(m.usage().count, 0);
    assert_eq!(admin_entries(&fx.user), 0);
}

#[tokio::test]
async fn a_worktree_in_use_is_never_removed() {
    let fx = fixture();
    let m = manager(&fx);
    let lease = m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap();
    let stats = m.sweep(|_| true, Duration::ZERO).await;
    assert_eq!((stats.removed, stats.skipped_in_use), (0, 1));
    let stats = m.clear_all().await;
    assert_eq!((stats.removed, stats.skipped_in_use), (0, 1));
    assert!(lease.dir.is_dir());
}

#[tokio::test]
async fn usage_and_clear_all() {
    let fx = fixture();
    let m = manager(&fx);
    assert_eq!(m.usage().count, 0);
    drop(m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap());
    drop(m.acquire(req(&fx, 8, &fx.head8, &[])).await.unwrap());
    let u = m.usage();
    assert_eq!(u.count, 2);
    assert!(u.bytes > 0);
    assert_eq!(u.root, m.root());
    let stats = m.clear_all().await;
    assert_eq!((stats.removed, stats.skipped_in_use), (2, 0));
    assert!(stats.bytes_freed >= u.bytes);
    assert_eq!(m.usage().count, 0);
    assert_eq!(admin_entries(&fx.user), 0);
}

/// Plan 4.9 "local data": the worktree cache dirs are private even under umask 022.
#[tokio::test]
async fn cache_dirs_are_0700_under_a_permissive_umask() {
    use std::os::unix::fs::PermissionsExt;
    // SAFETY: umask only changes this process's creation mask; 022 is the common default.
    unsafe { libc::umask(0o022) };
    let fx = fixture();
    let m = manager(&fx);
    let lease = m.acquire(req(&fx, 7, &fx.head7, &[])).await.unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(m.root()), 0o700);
    let repo_dir = lease.dir.parent().unwrap();
    assert_eq!(mode(repo_dir), 0o700, "{}", repo_dir.display());
}

/// Plan 4.9 "git runs hooks": a hook in the user's clone does not run during checkout.
#[tokio::test]
async fn hooks_of_the_user_clone_never_run() {
    use std::os::unix::fs::PermissionsExt;
    let fx = fixture();
    let marker = fx.tmp.path().join("hook-ran");
    let hooks = fx.user.join(".git/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    for name in [
        "post-checkout",
        "post-merge",
        "reference-transaction",
        "post-index-change",
    ] {
        let h = hooks.join(name);
        std::fs::write(&h, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
        std::fs::set_permissions(&h, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    // A repo config that tries every other way to run something.
    git(
        &fx.user,
        &[
            "config",
            "core.fsmonitor",
            &format!("touch {}", marker.display()),
        ],
    );
    git(
        &fx.user,
        &[
            "config",
            "core.sshCommand",
            &format!("touch {}", marker.display()),
        ],
    );
    let m = manager(&fx);
    drop(
        m.acquire(req(&fx, 7, &fx.head7, &["src/lib.rs"]))
            .await
            .unwrap(),
    );
    assert!(
        !marker.exists(),
        "something from the user's clone config ran"
    );
}

/// Plan 4.9: a PR's `.gitattributes` names a `filter.<name>` driver from the user's git config;
/// writing the PR's files must not run it (smudge, clean, process).
#[tokio::test]
async fn filter_drivers_of_the_user_config_never_run() {
    let fx = fixture();
    let work = fx.tmp.path().join("work");
    git(&work, &["checkout", "-q", "-b", "pr10", "main"]);
    write(&work, ".gitattributes", "src/lib.rs filter=evil\n");
    write(&work, "src/lib.rs", "pr10 lib\n");
    let head10 = commit_all(&work, "pr10");
    git(
        &work,
        &[
            "push",
            "-q",
            fx.origin.to_str().unwrap(),
            &format!("{head10}:refs/pull/10/head"),
        ],
    );
    let marker = fx.tmp.path().join("filter-ran");
    let cmd = format!("touch '{}'; cat", marker.display());
    git(&fx.user, &["config", "filter.evil.smudge", &cmd]);
    git(&fx.user, &["config", "filter.evil.clean", &cmd]);
    git(&fx.user, &["config", "filter.evil.process", &cmd]);
    git(&fx.user, &["config", "filter.evil.required", "true"]);
    let m = manager(&fx);
    let lease = m
        .acquire(req(&fx, 10, &head10, &["src/lib.rs"]))
        .await
        .unwrap();
    assert_eq!(read(&lease.dir, "src/lib.rs").unwrap(), "pr10 lib\n");
    drop(lease);
    assert!(!marker.exists(), "a filter driver of the user config ran");
}

/// WP3: a repo of `dirs * per_dir` generated files (`pkg0000/f0000.rs` ...) with a PR that changes one file of
/// `pkg0007`. Same `insteadOf` wiring as [`fixture`]. Returns the fixture and the head of PR 1.
fn big_fixture(dirs: usize, per_dir: usize) -> (Fx, String) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let work = root.join("work");
    let origin = root.join("origin.git");
    let user = root.join("user");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    for d in 0..dirs {
        let dir = work.join(format!("pkg{d:04}"));
        std::fs::create_dir_all(&dir).unwrap();
        for f in 0..per_dir {
            std::fs::write(dir.join(format!("f{f:04}.rs")), format!("// {d} {f}\n")).unwrap();
        }
    }
    write(&work, "README.md", "readme\n");
    commit_all(&work, "base");
    git(&root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
    let o = origin.to_str().unwrap();
    git(&work, &["push", "-q", o, "main"]);
    git(&root, &["clone", "-q", "--no-checkout", o, "user"]);
    git(&work, &["checkout", "-q", "-b", "pr1", "main"]);
    write(&work, "pkg0007/f0001.rs", "// changed\n");
    let head = commit_all(&work, "pr1");
    git(
        &work,
        &["push", "-q", o, &format!("{head}:refs/pull/1/head")],
    );
    git(
        &user,
        &[
            "remote",
            "set-url",
            "origin",
            "https://github.com/acme/api.git",
        ],
    );
    git(
        &user,
        &[
            "config",
            "--add",
            &format!("url.{o}.insteadOf"),
            "https://github.com/acme/api.git",
        ],
    );
    let fx = Fx {
        tmp,
        origin,
        user,
        head7: String::new(),
        head8: String::new(),
        head9: String::new(),
        feature: String::new(),
        fork: String::new(),
    };
    (fx, head)
}

fn count_files(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |rd| {
        rd.flatten()
            .filter(|e| e.file_name() != ".git")
            .map(|e| match e.file_type() {
                Ok(t) if t.is_dir() => count_files(&e.path()),
                _ => 1,
            })
            .sum()
    })
}

/// Sparse checkout only writes the changed directories (plus root files), however many files the repo holds.
async fn sparse_checkout_of_big_repo(dirs: usize, per_dir: usize) {
    let t = std::time::Instant::now();
    let (fx, head) = big_fixture(dirs, per_dir);
    let built = t.elapsed();
    let m = manager(&fx).with_sparse_threshold(0);
    let t = std::time::Instant::now();
    let lease = m
        .acquire(req(&fx, 1, &head, &["pkg0007/f0001.rs"]))
        .await
        .unwrap();
    let took = t.elapsed();
    assert!(lease.sparse);
    assert_eq!(lease.sparse_dirs, vec!["pkg0007"]);
    assert_eq!(
        read(&lease.dir, "pkg0007/f0001.rs").unwrap(),
        "// changed\n"
    );
    assert_eq!(read(&lease.dir, "README.md").unwrap(), "readme\n");
    assert!(read(&lease.dir, "pkg0008/f0000.rs").is_none());
    let written = count_files(&lease.dir);
    assert!(written <= per_dir + 2, "{written} files written");
    eprintln!(
        "LARGE checkout {} files: fixture {built:?}, sparse acquire {took:?}, {written} files in the worktree",
        dirs * per_dir
    );
}

#[tokio::test]
async fn sparse_checkout_of_a_5000_file_repo_touches_only_the_changed_dir() {
    sparse_checkout_of_big_repo(50, 100).await;
}

/// 100,000 files: about 7 s to generate and check out on a laptop, so it runs with the rest.
#[tokio::test]
async fn sparse_checkout_of_a_100000_file_repo_touches_only_the_changed_dir() {
    sparse_checkout_of_big_repo(400, 250).await;
}
