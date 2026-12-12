//! Shared by the checkout mode tests: a real git "origin" with a PR head, and a "user clone"
//! whose remote looks like GitHub but is rewritten to the local bare repo by `insteadOf`.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

pub fn git(dir: &Path, args: &[&str]) -> String {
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

pub struct GitFx {
    pub tmp: tempfile::TempDir,
    /// The user's clone (remote `origin` = `https://github.com/<owner>/<repo>.git`).
    pub user: PathBuf,
    /// Head commit of PR `number`, at `refs/pull/<number>/head` of the origin.
    pub head: String,
    pub owner: String,
    pub repo: String,
}

/// Origin with `main` and one PR head (touching `src/lib.rs`), and a user clone of it.
pub fn fixture(owner: &str, repo: &str, number: u32) -> GitFx {
    fixture_with_lib(owner, repo, number, "pr lib\n")
}

/// Like [`fixture`], with the content `src/lib.rs` has at the PR head.
pub fn fixture_with_lib(owner: &str, repo: &str, number: u32, lib: &str) -> GitFx {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let work = root.join("work");
    let origin = root.join("origin.git");
    let user = root.join("user");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    write(&work, "README.md", "readme\n");
    write(&work, "src/lib.rs", "base lib\n");
    write(&work, "docs/guide.md", "guide\n");
    write(&work, "other/x.txt", "x\n");
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-q", "-m", "base"]);
    git(&root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
    let o = origin.to_str().unwrap();
    git(&work, &["push", "-q", o, "main"]);
    git(&root, &["clone", "-q", o, "user"]);

    git(&work, &["checkout", "-q", "-b", "pr", "main"]);
    write(&work, "src/lib.rs", lib);
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-q", "-m", "pr"]);
    let head = git(&work, &["rev-parse", "HEAD"]);
    git(
        &work,
        &["push", "-q", o, &format!("{head}:refs/pull/{number}/head")],
    );

    let url = format!("https://github.com/{owner}/{repo}.git");
    git(&user, &["remote", "set-url", "origin", &url]);
    git(
        &user,
        &["config", "--add", &format!("url.{o}.insteadOf"), &url],
    );
    GitFx {
        tmp,
        user,
        head,
        owner: owner.to_owned(),
        repo: repo.to_owned(),
    }
}
