//! Context builder (spec section 6, decisions 113, 126, 127).
//!
//! Per run: `<runs_root>/<run_id>/ctx` (what the AI may read) and
//! `<runs_root>/<run_id>/private` (settings, schema, `-o`: never inside `ctx`),
//! both 0700 and canonical. `runs_root` is `<cache>/prr/ai/runs`, see
//! [`runs_root`].
//!
//! Layout inside `ctx`: `pr/meta.json` (with `"untrusted": true`),
//! `pr/diff.patch`, `files/head/<path>` for every changed file, `files/base/<path>`
//! for every changed file that has a base version, `rules.md` when the repo
//! rules switch is on. Everything is sent, no size limits (decision 113);
//! every file goes through the secrets scanner first (decision 127).
//!
//! Files are fetched through the forge adapter the caller passes. The caller
//! owns the Bitbucket priority (P4) by handing in an adapter built on a P4
//! client handle; every adapter call made here is counted in
//! [`ContextReport::forge_calls`], so the raw-file budget use shows in the job.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use prr_core::ai::{AiFinding, ContextFile};
use prr_core::model::{FileDiff, FileStatus, PrDetail, PrRef};
use prr_core::review::DiffSide;
use prr_core::settings::AiRepoRules;
use prr_core::write::Draft;
use prr_forge::ForgeAdapter;
use serde_json::json;

use super::secrets::{self, Hit};

/// `<cache>/prr/ai/runs`.
pub fn runs_root(cache: &Path) -> PathBuf {
    cache.join("prr").join("ai").join("runs")
}

/// `<runs_root>/<run_id>`.
pub fn run_dir(runs_root: &Path, run_id: i64) -> PathBuf {
    runs_root.join(run_id.to_string())
}

/// What the context builder needs to know about the PR.
#[derive(Debug, Clone)]
pub struct ContextPr {
    pub pr: PrRef,
    pub title: String,
    pub author: String,
    pub body: String,
    pub url: String,
    pub head_ref: String,
    pub base_ref: String,
    pub head_sha: String,
    pub base_sha: String,
    pub labels: Vec<String>,
    /// `owner/repo` of the head branch's repository (Bitbucket), for checkout mode.
    pub source_repo: Option<String>,
}

impl From<&PrDetail> for ContextPr {
    fn from(d: &PrDetail) -> Self {
        Self {
            pr: d.summary.pr_ref.clone(),
            title: d.summary.title.clone(),
            author: d.summary.author.login.clone(),
            body: d.body.clone(),
            url: d.url.clone(),
            head_ref: d.head_ref.clone(),
            base_ref: d.base_ref.clone(),
            head_sha: d.head_sha.clone(),
            base_sha: d.base_sha.clone(),
            labels: d.summary.labels.iter().map(|l| l.name.clone()).collect(),
            source_repo: d.source_repo.clone(),
        }
    }
}

/// Inclusive `(start, end)` line ranges.
pub type LineRanges = Vec<(u32, u32)>;

/// One changed file as the finding validator needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextPrFile {
    pub status: FileStatus,
    /// Lines of the head version, when there is one and it was fetched.
    pub head_lines: Option<u32>,
    /// Lines of the base version, when there is one and it was fetched.
    pub base_lines: Option<u32>,
    /// Inclusive `(start, end)` line ranges of the hunks, new file side.
    pub right_hunks: Vec<(u32, u32)>,
    /// Inclusive `(start, end)` line ranges of the hunks, old file side.
    pub left_hunks: Vec<(u32, u32)>,
}

/// Changed files by path, for validating findings against the diff.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContextPrFiles(pub BTreeMap<String, ContextPrFile>);

#[derive(Debug, Clone)]
pub struct ContextReport {
    /// Canonical `<run>/ctx`.
    pub ctx_dir: PathBuf,
    /// Canonical `<run>/private`.
    pub private_dir: PathBuf,
    /// Every file written, for the run's `context_files`.
    pub files: Vec<ContextFile>,
    /// Lines for the job log: skips, AI config files, missing rules file, masks.
    pub notes: Vec<String>,
    pub masked_total: i64,
    /// Adapter calls made (file list, patches, file contents).
    pub forge_calls: u32,
    pub pr_files: ContextPrFiles,
    /// The PR itself changes the rules file (the rules switch is on and its path is a changed file).
    pub rules_changed: bool,
}

/// Adds `findings.json` to a built context (M6 spec section 6): the findings of the
/// review a verify run checks. Their text is derived from untrusted PR content, so
/// it goes through the secrets scanner like every other file. Returns the file entry.
pub fn write_findings(ctx_dir: &Path, findings: &[AiFinding]) -> Result<ContextFile> {
    let mut hits = 0_i64;
    let mut m = |s: &str| {
        let (out, h) = secrets::mask(s);
        hits += i64::try_from(h.len()).unwrap_or(0);
        out
    };
    let list: Vec<_> = findings
        .iter()
        .map(|f| {
            json!({
                "id": f.id,
                "path": f.path,
                "side": match f.side {
                    DiffSide::Left => "LEFT",
                    DiffSide::Right => "RIGHT",
                },
                "start_line": f.start_line,
                "end_line": f.end_line,
                "severity": f.severity,
                "category": f.category,
                "title": m(&f.title),
                "body": m(&f.body),
                "evidence": m(&f.evidence),
            })
        })
        .collect();
    let text = serde_json::to_string_pretty(&list)?;
    write_file(ctx_dir, "findings.json", text.as_bytes())?;
    Ok(ContextFile {
        path: "findings.json".to_owned(),
        bytes: i64::try_from(text.len()).unwrap_or(i64::MAX),
        side: "findings".to_owned(),
        masked: hits,
    })
}

/// One member as `cluster.json` lists it. All text is untrusted PR content.
#[derive(Debug, Clone)]
pub struct ClusterContextMember {
    pub repo: String,
    pub number: u32,
    pub title: String,
    pub author: String,
    /// `success`, `failure`, `pending`, `error` or `none`.
    pub ci: String,
    /// `same`, `deviates`, or `None` when not compared yet.
    pub equivalence: Option<String>,
    pub reason: Option<String>,
    pub representative: bool,
}

/// What `cluster.json` holds (M7 spec section 8).
#[derive(Debug, Clone)]
pub struct ClusterContext {
    pub kind: String,
    pub signature: String,
    pub title: String,
    pub bump: Option<serde_json::Value>,
    pub members: Vec<ClusterContextMember>,
}

/// Adds `cluster.json` to a built context (M7 spec section 8): the cluster facts. Titles,
/// authors and reasons come from untrusted PR content, so every text goes through the
/// secrets scanner. Returns the file entry.
pub fn write_cluster(ctx_dir: &Path, cluster: &ClusterContext) -> Result<ContextFile> {
    let mut hits = 0_i64;
    let mut m = |s: &str| {
        let (out, h) = secrets::mask(s);
        hits += i64::try_from(h.len()).unwrap_or(0);
        out
    };
    let members: Vec<_> = cluster
        .members
        .iter()
        .map(|x| {
            json!({
                "repo": m(&x.repo),
                "number": x.number,
                "title": m(&x.title),
                "author": m(&x.author),
                "ci": x.ci,
                "equivalence": x.equivalence,
                "reason": x.reason.as_deref().map(&mut m),
                "representative": x.representative,
            })
        })
        .collect();
    let text = serde_json::to_string_pretty(&json!({
        "untrusted": true,
        "kind": cluster.kind,
        "signature": m(&cluster.signature),
        "title": m(&cluster.title),
        "bump": cluster.bump,
        "members": members,
    }))?;
    write_file(ctx_dir, "cluster.json", text.as_bytes())?;
    Ok(ContextFile {
        path: "cluster.json".to_owned(),
        bytes: i64::try_from(text.len()).unwrap_or(i64::MAX),
        side: "cluster".to_owned(),
        masked: hits,
    })
}

/// Context of a draft-text run (M6 spec section 7): `pr/meta.json` and `drafts.json`
/// only, no PR files and no forge calls. `drafts.json` is
/// `{ comments: [{ path, line, body, origin }], findings: [{ title, path, line, severity }] }`.
/// Both lists come from untrusted PR content, so every text goes through the secrets scanner.
pub fn build_draft(
    runs_root: &Path,
    run_id: i64,
    pr: &ContextPr,
    drafts: &[Draft],
    accepted: &[AiFinding],
) -> Result<ContextReport> {
    let (ctx_dir, private_dir) = create_dirs(runs_root, run_id)?;
    let mut b = Builder {
        ctx: ctx_dir.clone(),
        files: Vec::new(),
        notes: Vec::new(),
        masked_total: 0,
        calls: 0,
    };
    let meta = b.meta(pr);
    b.write("pr/meta.json", "meta", &meta.0, &meta.1)?;

    let mut hits = Vec::new();
    let mut m = |s: &str| {
        let (out, h) = secrets::mask(s);
        hits.extend(h);
        out
    };
    let comments: Vec<_> = drafts
        .iter()
        .map(|d| {
            json!({
                "path": m(&d.path),
                "line": d.line,
                "body": m(&d.body),
                "origin": d.origin,
            })
        })
        .collect();
    let findings: Vec<_> = accepted
        .iter()
        .map(|f| {
            json!({
                "title": m(&f.title),
                "path": m(&f.path),
                "line": f.start_line,
                "severity": f.severity,
            })
        })
        .collect();
    let text = serde_json::to_string_pretty(&json!({
        "untrusted": true,
        "comments": comments,
        "findings": findings,
    }))?;
    b.write("drafts.json", "drafts", &text, &hits)?;

    Ok(ContextReport {
        rules_changed: false,
        ctx_dir,
        private_dir,
        files: b.files,
        notes: b.notes,
        masked_total: b.masked_total,
        forge_calls: 0,
        pr_files: ContextPrFiles::default(),
    })
}

/// Marker in `private` that the PR changed the rules file, so later chat turns can tell the engine.
const RULES_CHANGED_MARKER: &str = "rules-changed";

/// True when the context in `ctx_dir` was built for a PR that changes the rules file.
pub fn rules_changed_in(ctx_dir: &Path) -> bool {
    ctx_dir
        .parent()
        .is_some_and(|run| run.join("private").join(RULES_CHANGED_MARKER).is_file())
}

/// True when the `private` dir holds the rules-changed marker.
pub fn rules_changed_in_private(private_dir: &Path) -> bool {
    private_dir.join(RULES_CHANGED_MARKER).is_file()
}

/// Name of the dir inside a worktree that holds the PR context of checkout mode.
pub const WORKTREE_CONTEXT_DIR: &str = ".prr-context";

/// `<worktree>/.prr-context/<key>`.
pub fn worktree_context_dir(worktree: &Path, key: &str) -> PathBuf {
    worktree.join(WORKTREE_CONTEXT_DIR).join(key)
}

/// Moves a built `ctx` dir into the worktree (`<worktree>/.prr-context/<key>`) and returns
/// the canonical new path. The `private` dir stays where it is. On error the old `ctx`
/// dir is left as it was.
pub fn move_into_worktree(ctx_dir: &Path, worktree: &Path, key: &str) -> Result<PathBuf> {
    let parent = worktree.join(WORKTREE_CONTEXT_DIR);
    make_dir(&parent).context("creating the context dir in the worktree")?;
    let target = parent.join(key);
    match fs::remove_dir_all(&target) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(e).context("clearing the old context in the worktree");
        }
        _ => {}
    }
    fs::rename(ctx_dir, &target).context("moving the context into the worktree")?;
    target.canonicalize().context("resolving the moved context")
}

/// Removes a context dir inside a worktree. A missing directory is fine.
pub fn delete_worktree_context(worktree: &Path, key: &str) {
    let _ = delete(&worktree_context_dir(worktree, key));
}

/// Removes a run directory (`ctx` and `private`). A missing directory is fine.
pub fn delete(run_dir: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(run_dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Removes review run dirs left behind by a crash (decision 124). Only dirs named by a
/// positive run id go; chat contexts use negative ids and have their own lifetime
/// (decision 122). Call at startup, when no run is live. Returns how many were removed.
pub fn sweep_leftover(runs_root: &Path) -> usize {
    let Ok(entries) = fs::read_dir(runs_root) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let is_review_run = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<i64>().ok())
            .is_some_and(|n| n > 0);
        if is_review_run && delete(&entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Builds `ctx` and `private` for one run.
pub async fn build(
    adapter: &dyn ForgeAdapter,
    runs_root: &Path,
    run_id: i64,
    pr: &ContextPr,
    rules: &AiRepoRules,
) -> Result<ContextReport> {
    let (ctx_dir, private_dir) = create_dirs(runs_root, run_id)?;
    let mut b = Builder {
        ctx: ctx_dir.clone(),
        files: Vec::new(),
        notes: Vec::new(),
        masked_total: 0,
        calls: 0,
    };

    b.calls += 1;
    let listed = adapter
        .list_files(&pr.pr, &pr.head_sha)
        .await
        .context("listing changed files")?;

    let mut diff = String::new();
    let mut pr_files = ContextPrFiles::default();
    let rules_path = rules.path.trim();
    let mut rules_changed = false;

    for mut fd in listed {
        if rules.enabled
            && !rules_path.is_empty()
            && (fd.path == rules_path || fd.old_path.as_deref() == Some(rules_path))
        {
            rules_changed = true;
        }
        let skip = b.skip_reason(&fd);
        if skip.is_none() && fd.lazy && fd.patch.is_none() && !fd.too_large {
            b.calls += 1;
            match adapter
                .file_patch(&pr.pr, &pr.head_sha, &pr.base_sha, &fd.path)
                .await
            {
                Ok(p) => {
                    fd.patch = p.patch;
                    fd.too_large = p.too_large;
                    fd.binary |= p.binary;
                }
                Err(e) => b.notes.push(format!("no patch for {}: {e}", fd.path)),
            }
        }
        let skip = skip.or_else(|| b.skip_reason(&fd));
        let mut info = ContextPrFile {
            status: fd.status,
            head_lines: None,
            base_lines: None,
            right_hunks: Vec::new(),
            left_hunks: Vec::new(),
        };
        if let Some(p) = &fd.patch {
            (info.left_hunks, info.right_hunks) = hunk_ranges(p);
        }
        if let Some(why) = skip {
            b.notes.push(format!("skipped {}: {why}", fd.path));
            pr_files.0.insert(fd.path.clone(), info);
            continue;
        }
        if fd.too_large {
            b.notes
                .push(format!("diff of {} too large for the forge", fd.path));
        } else if fd.truncated {
            b.notes
                .push(format!("diff of {} was cut by the forge", fd.path));
        }
        if let Some(p) = &fd.patch {
            diff.push_str(&diff_header(&fd));
            diff.push_str(p);
            if !p.ends_with('\n') {
                diff.push('\n');
            }
        }

        if fd.status != FileStatus::Removed {
            info.head_lines = b
                .side(adapter, &pr.pr, &pr.head_sha, &fd.path, &fd.path, "head")
                .await;
        }
        if fd.status != FileStatus::Added {
            let old = fd.old_path.as_deref().unwrap_or(&fd.path);
            info.base_lines = b
                .side(adapter, &pr.pr, &pr.base_sha, old, &fd.path, "base")
                .await;
        }
        pr_files.0.insert(fd.path.clone(), info);
    }

    // The whole diff and the PR facts.
    let (diff_text, hits) = secrets::mask_diff(&diff);
    b.write("pr/diff.patch", "diff", &diff_text, &hits)?;
    let meta = b.meta(pr);
    b.write("pr/meta.json", "meta", &meta.0, &meta.1)?;

    b.rules(adapter, pr, rules).await?;
    if rules_changed {
        b.notes.push(format!(
            "this pull request changes the rules file {rules_path}; the engine is told"
        ));
        fs::write(private_dir.join(RULES_CHANGED_MARKER), b"")
            .context("writing the rules-changed marker")?;
    }

    Ok(ContextReport {
        rules_changed,
        ctx_dir,
        private_dir,
        files: b.files,
        notes: b.notes,
        masked_total: b.masked_total,
        forge_calls: b.calls,
        pr_files,
    })
}

struct Builder {
    ctx: PathBuf,
    files: Vec<ContextFile>,
    notes: Vec<String>,
    masked_total: i64,
    calls: u32,
}

impl Builder {
    /// Why a changed file is not sent, if it is not.
    fn skip_reason(&self, fd: &FileDiff) -> Option<&'static str> {
        if fd.binary {
            Some("binary")
        } else if fd.noise.is_some() {
            Some("noise (lockfile, vendored, generated or pure rename)")
        } else if fd.patch.as_deref().is_some_and(is_symlink_patch) {
            Some("symlink")
        } else {
            None
        }
    }

    /// Fetches one side of a file and writes it. Returns its line count.
    async fn side(
        &mut self,
        adapter: &dyn ForgeAdapter,
        pr: &PrRef,
        sha: &str,
        fetch_path: &str,
        path: &str,
        side: &str,
    ) -> Option<u32> {
        self.calls += 1;
        let got = match adapter.get_file(pr, sha, fetch_path).await {
            Ok(g) => g,
            Err(e) => {
                self.notes
                    .push(format!("could not read {side} of {path}: {e}"));
                return None;
            }
        };
        let Some(text) = got.text else {
            let why = if got.binary {
                "binary"
            } else if got.too_large {
                "too large for the forge"
            } else {
                "missing"
            };
            self.notes
                .push(format!("no {side} version of {path}: {why}"));
            return None;
        };
        let lines = text.lines().count() as u32;
        let (masked, hits) = secrets::mask(&text);
        let rel = format!("files/{side}/{path}");
        match self.write(&rel, side, &masked, &hits) {
            Ok(()) => Some(lines),
            Err(e) => {
                self.notes.push(format!("skipped {side} of {path}: {e}"));
                None
            }
        }
    }

    /// Writes one text under `ctx` and records it. The text is already masked.
    fn write(&mut self, rel: &str, side: &str, text: &str, hits: &[Hit]) -> Result<()> {
        write_file(&self.ctx, rel, text.as_bytes())?;
        if is_ai_config(rel) {
            self.notes.push(format!(
                "{rel} is an AI config file name: written under its path, not loaded by the engine"
            ));
        }
        if !hits.is_empty() {
            self.notes
                .push(format!("masked {} secret(s) in {rel}", hits.len()));
        }
        self.masked_total += hits.len() as i64;
        self.files.push(ContextFile {
            path: rel.to_owned(),
            bytes: text.len() as i64,
            side: side.to_owned(),
            masked: hits.len() as i64,
        });
        Ok(())
    }

    /// `pr/meta.json` text and its hits. Fields are masked one by one so a key
    /// block inside the description cannot break the JSON.
    fn meta(&self, pr: &ContextPr) -> (String, Vec<Hit>) {
        let mut hits = Vec::new();
        let mut m = |s: &str| {
            let (out, h) = secrets::mask(s);
            hits.extend(h);
            out
        };
        let v = json!({
            "untrusted": true,
            "forge": format!("{:?}", pr.pr.forge).to_lowercase(),
            "repo": format!("{}/{}", pr.pr.owner, pr.pr.repo),
            "number": pr.pr.number,
            "url": m(&pr.url),
            "title": m(&pr.title),
            "author": m(&pr.author),
            "description": m(&pr.body),
            "headRef": m(&pr.head_ref),
            "baseRef": m(&pr.base_ref),
            "headSha": pr.head_sha,
            "baseSha": pr.base_sha,
            "labels": pr.labels.iter().map(|l| m(l)).collect::<Vec<_>>(),
        });
        let text = serde_json::to_string_pretty(&v).unwrap_or_default();
        (text, hits)
    }

    /// `rules.md` from the PR head, so rules changes in a PR apply to its own review (decision 136).
    async fn rules(
        &mut self,
        adapter: &dyn ForgeAdapter,
        pr: &ContextPr,
        rules: &AiRepoRules,
    ) -> Result<()> {
        if !rules.enabled {
            return Ok(());
        }
        let path = rules.path.trim();
        if path.is_empty() {
            self.notes
                .push("rules file switched on but no path set".to_owned());
            return Ok(());
        }
        if !is_safe_rel(path) {
            self.notes.push(format!(
                "rules path {path:?} is not a relative path inside the repo"
            ));
            return Ok(());
        }
        self.calls += 1;
        let got = match adapter.get_file(&pr.pr, &pr.head_sha, path).await {
            Ok(g) => g,
            Err(e) => {
                self.notes
                    .push(format!("could not read rules file {path}: {e}"));
                return Ok(());
            }
        };
        match got.text {
            Some(t) => {
                let (masked, hits) = secrets::mask(&t);
                self.write("rules.md", "rules", &masked, &hits)?;
            }
            None => self.notes.push(format!(
                "rules file {path} not found at the PR head {}",
                pr.head_sha
            )),
        }
        Ok(())
    }
}

/// `diff --git` header lines of one file, before its patch.
fn diff_header(fd: &FileDiff) -> String {
    let old = fd.old_path.as_deref().unwrap_or(&fd.path);
    let mut h = format!("diff --git a/{old} b/{}\n", fd.path);
    if fd.old_path.is_some() && fd.old_path.as_deref() != Some(&fd.path) {
        h.push_str(&format!("rename from {old}\nrename to {}\n", fd.path));
    }
    match fd.status {
        FileStatus::Added => h.push_str("--- /dev/null\n"),
        _ => h.push_str(&format!("--- a/{old}\n")),
    }
    match fd.status {
        FileStatus::Removed => h.push_str("+++ /dev/null\n"),
        _ => h.push_str(&format!("+++ b/{}\n", fd.path)),
    }
    h
}

/// A patch that carries git mode lines naming a symlink (`120000`).
fn is_symlink_patch(patch: &str) -> bool {
    patch.lines().take_while(|l| !l.starts_with("@@")).any(|l| {
        (l.starts_with("new file mode ")
            || l.starts_with("deleted file mode ")
            || l.starts_with("old mode ")
            || l.starts_with("new mode ")
            || l.starts_with("index "))
            && l.split_whitespace().any(|w| w == "120000")
    })
}

/// `(old, new)` inclusive line ranges of every hunk of a file patch.
fn hunk_ranges(patch: &str) -> (LineRanges, LineRanges) {
    fn range(s: &str) -> Option<(u32, u32)> {
        let (start, len) = match s.split_once(',') {
            Some((a, b)) => (a.parse::<u32>().ok()?, b.parse::<u32>().ok()?),
            None => (s.parse::<u32>().ok()?, 1),
        };
        (len > 0).then(|| (start, start + len - 1))
    }
    let (mut old, mut new) = (Vec::new(), Vec::new());
    for line in patch.lines() {
        let Some(rest) = line.strip_prefix("@@ -") else {
            continue;
        };
        let header = rest.split(" @@").next().unwrap_or(rest);
        let Some((o, n)) = header.split_once(" +") else {
            continue;
        };
        old.extend(range(o));
        new.extend(range(n));
    }
    (old, new)
}

/// Relative, no `..`, no empty or `.` parts, no NUL or backslash.
fn is_safe_rel(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['\0', '\\'])
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
        && path.split('/').all(|p| !matches!(p, "" | "." | ".."))
}

/// `CLAUDE.md`, `AGENTS.md`, `.mcp.json`, `.claude/`, `.codex/` at any depth.
fn is_ai_config(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or("");
    matches!(name, "CLAUDE.md" | "AGENTS.md" | ".mcp.json")
        || path
            .split('/')
            .any(|part| matches!(part, ".claude" | ".codex"))
}

#[cfg(unix)]
fn make_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
}

#[cfg(not(unix))]
fn make_dir(path: &Path) -> std::io::Result<()> {
    fs::create_dir_all(path)
}

fn create_dirs(runs_root: &Path, run_id: i64) -> Result<(PathBuf, PathBuf)> {
    let run = run_dir(runs_root, run_id);
    delete(&run).context("clearing the old run directory")?;
    make_dir(&run).context("creating the run directory")?;
    let run = run.canonicalize().context("resolving the run directory")?;
    let ctx = run.join("ctx");
    let private = run.join("private");
    make_dir(&ctx)?;
    make_dir(&private)?;
    Ok((ctx.canonicalize()?, private.canonicalize()?))
}

/// Writes a regular file at `ctx/rel`: relative path only, parent resolved
/// inside `ctx`, never through or onto a symlink.
fn write_file(ctx: &Path, rel: &str, data: &[u8]) -> Result<()> {
    if !is_safe_rel(rel) {
        bail!("unsafe path {rel:?}");
    }
    let target = ctx.join(rel);
    let parent = target.parent().context("path has no parent")?;
    make_dir(parent)?;
    let canon = parent.canonicalize()?;
    if !canon.starts_with(ctx) {
        bail!("path {rel:?} leaves the context directory");
    }
    let name = target.file_name().context("path has no file name")?;
    let final_path = canon.join(name);
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts
        .open(&final_path)
        .with_context(|| format!("creating {rel}"))?;
    f.write_all(data)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use prr_core::model::{Forge, NoiseKind, ViewedState};
    use prr_forge::{FileContent, ForgeError, ForgeResult};

    use super::*;

    fn pr_ref() -> PrRef {
        PrRef {
            forge: Forge::Github,
            host: "github.com".into(),
            owner: "o".into(),
            repo: "r".into(),
            number: 7,
        }
    }

    fn ctx_pr() -> ContextPr {
        ContextPr {
            pr: pr_ref(),
            title: "Add thing".into(),
            author: "ann".into(),
            body: "desc".into(),
            url: "https://example.test/o/r/pull/7".into(),
            head_ref: "feat".into(),
            base_ref: "main".into(),
            head_sha: "aaaa".into(),
            base_sha: "bbbb".into(),
            labels: vec!["bug".into()],
            source_repo: None,
        }
    }

    fn fd(path: &str, status: FileStatus, patch: Option<&str>) -> FileDiff {
        FileDiff {
            path: path.into(),
            old_path: None,
            status,
            additions: 1,
            deletions: 0,
            patch: patch.map(str::to_owned),
            binary: false,
            truncated: false,
            noise: None,
            is_test: false,
            viewed: ViewedState::Unviewed,
            blob_sha: None,
            lazy: false,
            too_large: false,
        }
    }

    #[derive(Default)]
    struct Fake {
        files: Vec<FileDiff>,
        /// `(sha, path)` -> text.
        contents: Vec<((String, String), String)>,
        lazy_patches: Vec<(String, String)>,
        calls: Mutex<Vec<String>>,
    }

    impl Fake {
        fn put(mut self, sha: &str, path: &str, text: &str) -> Self {
            self.contents.push(((sha.into(), path.into()), text.into()));
            self
        }
    }

    #[async_trait::async_trait]
    impl ForgeAdapter for Fake {
        fn forge(&self) -> Forge {
            Forge::Github
        }
        fn caps(&self) -> prr_core::model::Caps {
            unimplemented!()
        }
        async fn viewer(&self) -> ForgeResult<prr_forge::Viewer> {
            Err(ForgeError::Offline)
        }
        async fn test_token(&self) -> ForgeResult<prr_core::model::TokenTestResult> {
            Err(ForgeError::Offline)
        }
        async fn list_repos(&self) -> ForgeResult<Vec<prr_core::model::RepoGroup>> {
            Ok(vec![])
        }
        async fn list_inbox(&self, _q: prr_forge::InboxQuery) -> ForgeResult<prr_forge::InboxPage> {
            Err(ForgeError::Offline)
        }
        async fn get_pr(&self, _pr: &PrRef) -> ForgeResult<PrDetail> {
            Err(ForgeError::Offline)
        }
        async fn list_files(&self, _pr: &PrRef, _head: &str) -> ForgeResult<Vec<FileDiff>> {
            self.calls.lock().unwrap().push("list_files".into());
            Ok(self.files.clone())
        }
        async fn compare(
            &self,
            _pr: &PrRef,
            _from: &str,
            _to: &str,
        ) -> ForgeResult<(Vec<FileDiff>, String)> {
            Err(ForgeError::Offline)
        }
        async fn set_viewed(
            &self,
            _pr: &PrRef,
            _node: &str,
            _path: &str,
            _viewed: bool,
        ) -> ForgeResult<ViewedState> {
            Err(ForgeError::Offline)
        }
        fn budget(&self) -> Option<prr_core::model::RateBudget> {
            None
        }
        async fn get_file(&self, _pr: &PrRef, sha: &str, path: &str) -> ForgeResult<FileContent> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("get_file {sha} {path}"));
            let text = self
                .contents
                .iter()
                .find(|((s, p), _)| s == sha && p == path)
                .map(|(_, t)| t.clone());
            Ok(FileContent {
                path: path.into(),
                sha: sha.into(),
                text,
                binary: false,
                too_large: false,
            })
        }
        async fn file_patch(
            &self,
            _pr: &PrRef,
            _head: &str,
            _base: &str,
            path: &str,
        ) -> ForgeResult<FileDiff> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("file_patch {path}"));
            let patch = self
                .lazy_patches
                .iter()
                .find(|(p, _)| p == path)
                .map(|(_, t)| t.clone());
            Ok(fd(path, FileStatus::Modified, patch.as_deref()))
        }
    }

    const PATCH: &str = "@@ -1,2 +1,3 @@\n a\n+b\n c\n";

    async fn run(fake: &Fake, rules: &AiRepoRules) -> (tempfile::TempDir, ContextReport) {
        let tmp = tempfile::tempdir().unwrap();
        let root = runs_root(tmp.path());
        let report = build(fake, &root, 5, &ctx_pr(), rules).await.unwrap();
        (tmp, report)
    }

    fn read(report: &ContextReport, rel: &str) -> String {
        fs::read_to_string(report.ctx_dir.join(rel)).unwrap()
    }

    /// Resident set size of this process in KiB (Linux), 0 elsewhere.
    fn rss_kib() -> u64 {
        std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find_map(|l| l.strip_prefix("VmRSS:"))
                    .and_then(|v| v.split_whitespace().next()?.parse().ok())
            })
            .unwrap_or(0)
    }

    /// WP3, decision 113: no limit on what the AI gets. A 3,000 file PR builds the whole context, in time,
    /// without memory growing with the number of files (one file at a time, 4 KiB each side).
    #[tokio::test]
    async fn a_3000_file_pr_builds_the_whole_context() {
        const N: usize = 3000;
        let body = "let value = compute(1, 2, 3);\n".repeat(140);
        let mut fake = Fake::default();
        for i in 0..N {
            let path = format!("gen/part_{i:04}.rs");
            fake.files
                .push(fd(&path, FileStatus::Modified, Some(PATCH)));
            fake.contents
                .push((("aaaa".into(), path.clone()), body.clone()));
            fake.contents.push((("bbbb".into(), path), body.clone()));
        }
        let before = rss_kib();
        let started = std::time::Instant::now();
        let (_tmp, r) = run(&fake, &AiRepoRules::default()).await;
        let took = started.elapsed();
        let grew = rss_kib().saturating_sub(before);
        // 3,000 x (head + base) + diff + meta, nothing cut, nothing skipped.
        assert_eq!(r.files.len(), N * 2 + 2);
        assert_eq!(r.forge_calls as usize, 1 + N * 2);
        assert!(
            !r.notes.iter().any(|n| n.starts_with("skipped")),
            "{:?}",
            r.notes.first()
        );
        assert_eq!(read(&r, "pr/diff.patch").matches("diff --git").count(), N);
        assert_eq!(r.pr_files.0.len(), N);
        eprintln!(
            "LARGE ai context {N} files: {took:?}, {} forge calls, rss grew {} MiB (test data {} MiB)",
            r.forge_calls,
            grew / 1024,
            N * 2 * body.len() / (1024 * 1024)
        );
        assert!(took < std::time::Duration::from_secs(20), "{took:?}");
        // The fake holds the file texts itself; the build must not add a multiple of them.
        assert!(grew < 200 * 1024, "rss grew {grew} KiB");
    }

    #[tokio::test]
    async fn layout_and_report() {
        let fake = Fake {
            files: vec![
                fd("src/a.rs", FileStatus::Modified, Some(PATCH)),
                fd("new.txt", FileStatus::Added, Some("@@ -0,0 +1,1 @@\n+x\n")),
                fd(
                    "gone.txt",
                    FileStatus::Removed,
                    Some("@@ -1,1 +0,0 @@\n-y\n"),
                ),
            ],
            ..Default::default()
        }
        .put("aaaa", "src/a.rs", "a\nb\nc\n")
        .put("bbbb", "src/a.rs", "a\nc\n")
        .put("aaaa", "new.txt", "x\n")
        .put("bbbb", "gone.txt", "y\n");
        let (_tmp, r) = run(&fake, &AiRepoRules::default()).await;

        assert!(r.ctx_dir.ends_with("ctx") && r.private_dir.ends_with("private"));
        assert_eq!(r.ctx_dir, r.ctx_dir.canonicalize().unwrap());
        assert!(r.private_dir.is_dir());
        assert_eq!(read(&r, "files/head/src/a.rs"), "a\nb\nc\n");
        assert_eq!(read(&r, "files/base/src/a.rs"), "a\nc\n");
        assert!(r.ctx_dir.join("files/head/new.txt").is_file());
        assert!(!r.ctx_dir.join("files/base/new.txt").exists());
        assert!(r.ctx_dir.join("files/base/gone.txt").is_file());
        assert!(!r.ctx_dir.join("files/head/gone.txt").exists());
        assert!(!r.ctx_dir.join("rules.md").exists());

        let diff = read(&r, "pr/diff.patch");
        assert!(diff.contains(
            "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,3 @@"
        ));
        assert!(diff.contains("--- /dev/null\n+++ b/new.txt"));
        assert!(diff.contains("--- a/gone.txt\n+++ /dev/null"));

        let meta: serde_json::Value = serde_json::from_str(&read(&r, "pr/meta.json")).unwrap();
        assert_eq!(meta["untrusted"], true);
        assert_eq!(meta["title"], "Add thing");
        assert_eq!(meta["baseRef"], "main");
        assert_eq!(meta["labels"][0], "bug");

        let paths: Vec<&str> = r.files.iter().map(|f| f.path.as_str()).collect();
        assert!(paths.contains(&"files/head/src/a.rs"));
        assert!(paths.contains(&"pr/meta.json") && paths.contains(&"pr/diff.patch"));
        let head = r
            .files
            .iter()
            .find(|f| f.path == "files/head/src/a.rs")
            .unwrap();
        assert_eq!(
            (head.bytes, head.side.as_str(), head.masked),
            (6, "head", 0)
        );
        assert_eq!(r.masked_total, 0);

        let a = &r.pr_files.0["src/a.rs"];
        assert_eq!(a.head_lines, Some(3));
        assert_eq!(a.base_lines, Some(2));
        assert_eq!(a.right_hunks, vec![(1, 3)]);
        assert_eq!(a.left_hunks, vec![(1, 2)]);
        assert_eq!(r.pr_files.0["new.txt"].base_lines, None);
        assert_eq!(r.pr_files.0["gone.txt"].head_lines, None);
        assert_eq!(r.pr_files.0["gone.txt"].right_hunks, vec![]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn directories_are_0700() {
        use std::os::unix::fs::PermissionsExt;
        let (_tmp, r) = run(&Fake::default(), &AiRepoRules::default()).await;
        for d in [&r.ctx_dir, &r.private_dir] {
            assert_eq!(fs::metadata(d).unwrap().permissions().mode() & 0o777, 0o700);
        }
    }

    #[tokio::test]
    async fn bad_paths_are_not_written() {
        let evil = ["../evil.txt", "/abs.txt", "a/../../b.txt", "a//b", "a\\b"];
        let mut fake = Fake::default();
        for p in evil {
            fake.files.push(fd(p, FileStatus::Added, Some(PATCH)));
            fake = fake.put("aaaa", p, "boom\n");
        }
        let (tmp, r) = run(&fake, &AiRepoRules::default()).await;
        let run = run_dir(&runs_root(tmp.path()), 5);
        assert!(!run.join("evil.txt").exists());
        assert!(!run.join("ctx/files/evil.txt").exists());
        assert!(!run.join("ctx/evil.txt").exists());
        assert!(!Path::new("/abs.txt").exists());
        assert!(r.files.iter().all(|f| !f.path.starts_with("files/")));
        assert!(
            r.notes
                .iter()
                .filter(|n| n.starts_with("skipped head of"))
                .count()
                >= evil.len()
        );
    }

    #[test]
    fn write_file_rejects_unsafe_and_symlinked() {
        let tmp = tempfile::tempdir().unwrap();
        let ctx = tmp.path().canonicalize().unwrap();
        for bad in ["../x", "/x", "a/../x", "", "a/", "a/./b"] {
            assert!(write_file(&ctx, bad, b"x").is_err(), "{bad}");
        }
        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink(outside.path(), ctx.join("link")).unwrap();
            // A directory symlink inside ctx must not be followed out.
            assert!(write_file(&ctx, "link/x.txt", b"x").is_err());
            assert!(!outside.path().join("x.txt").exists());
            // A file symlink is never overwritten.
            let target = outside.path().join("t.txt");
            std::os::unix::fs::symlink(&target, ctx.join("f.txt")).unwrap();
            assert!(write_file(&ctx, "f.txt", b"x").is_err());
            assert!(!target.exists());
        }
        write_file(&ctx, "ok/deep/f.txt", b"x").unwrap();
        assert_eq!(fs::read_to_string(ctx.join("ok/deep/f.txt")).unwrap(), "x");
    }

    #[tokio::test]
    async fn symlink_binary_and_noise_are_skipped() {
        let link_patch =
            "new file mode 120000\n--- /dev/null\n+++ b/link\n@@ -0,0 +1 @@\n+target\n";
        let mut bin = fd("img.png", FileStatus::Added, None);
        bin.binary = true;
        let mut lock = fd("Cargo.lock", FileStatus::Modified, Some(PATCH));
        lock.noise = Some(NoiseKind::Lockfile);
        let fake = Fake {
            files: vec![
                fd("link", FileStatus::Added, Some(link_patch)),
                bin,
                lock,
                fd("ok.txt", FileStatus::Added, Some("@@ -0,0 +1 @@\n+z\n")),
            ],
            ..Default::default()
        }
        .put("aaaa", "link", "target")
        .put("aaaa", "ok.txt", "z\n");
        let (_tmp, r) = run(&fake, &AiRepoRules::default()).await;
        for p in ["link", "img.png", "Cargo.lock"] {
            assert!(!r.ctx_dir.join("files/head").join(p).exists(), "{p}");
            assert!(
                r.notes
                    .iter()
                    .any(|n| n.starts_with(&format!("skipped {p}:"))),
                "{p}"
            );
        }
        assert!(r.ctx_dir.join("files/head/ok.txt").is_file());
        assert!(!read(&r, "pr/diff.patch").contains("Cargo.lock"));
        assert!(!read(&r, "pr/diff.patch").contains("120000"));
        let calls = fake.calls.lock().unwrap();
        assert!(
            !calls
                .iter()
                .any(|c| c.contains("link") || c.contains("Cargo.lock"))
        );
    }

    #[tokio::test]
    async fn ai_config_files_are_written_and_listed() {
        let paths = [
            "CLAUDE.md",
            "deep/AGENTS.md",
            ".mcp.json",
            ".claude/x.md",
            "a/.codex/c.toml",
        ];
        let mut fake = Fake::default();
        for p in paths {
            fake.files
                .push(fd(p, FileStatus::Added, Some("@@ -0,0 +1 @@\n+z\n")));
            fake = fake.put("aaaa", p, "z\n");
        }
        fake.files.push(fd(
            "docs/CLAUDE.md.bak",
            FileStatus::Added,
            Some("@@ -0,0 +1 @@\n+z\n"),
        ));
        let fake = fake.put("aaaa", "docs/CLAUDE.md.bak", "z\n");
        let (_tmp, r) = run(&fake, &AiRepoRules::default()).await;
        for p in paths {
            assert!(r.ctx_dir.join("files/head").join(p).is_file(), "{p}");
            assert!(
                r.notes
                    .iter()
                    .any(|n| n.starts_with(&format!("files/head/{p} is an AI config"))),
                "{p}"
            );
        }
        assert!(
            !r.notes
                .iter()
                .any(|n| n.contains("CLAUDE.md.bak is an AI config"))
        );
    }

    #[tokio::test]
    async fn lazy_patches_are_fetched_and_counted() {
        let mut lazy = fd("b.rs", FileStatus::Modified, None);
        lazy.lazy = true;
        let fake = Fake {
            files: vec![lazy],
            lazy_patches: vec![("b.rs".into(), PATCH.into())],
            ..Default::default()
        }
        .put("aaaa", "b.rs", "a\nb\nc\n")
        .put("bbbb", "b.rs", "a\nc\n");
        let (_tmp, r) = run(&fake, &AiRepoRules::default()).await;
        // list_files + file_patch + head + base.
        assert_eq!(r.forge_calls, 4);
        assert!(read(&r, "pr/diff.patch").contains("+b\n"));
        assert_eq!(r.pr_files.0["b.rs"].right_hunks, vec![(1, 3)]);
    }

    #[tokio::test]
    async fn rules_from_head_when_on_and_absent_when_off() {
        let fake = Fake {
            files: vec![],
            ..Default::default()
        }
        .put("aaaa", ".prr/rules.md", "Be strict.\n")
        .put("bbbb", ".prr/rules.md", "Base version, must not be used.\n");

        let on = AiRepoRules {
            enabled: true,
            path: ".prr/rules.md".into(),
        };
        let (_t, r) = run(&fake, &on).await;
        assert_eq!(read(&r, "rules.md"), "Be strict.\n");
        assert!(
            r.files
                .iter()
                .any(|f| f.path == "rules.md" && f.side == "rules")
        );
        assert!(
            fake.calls
                .lock()
                .unwrap()
                .iter()
                .any(|c| c == "get_file aaaa .prr/rules.md")
        );

        let off = AiRepoRules {
            enabled: false,
            path: ".prr/rules.md".into(),
        };
        let fake2 = Fake::default().put("aaaa", ".prr/rules.md", "x");
        let (_t, r) = run(&fake2, &off).await;
        assert!(!r.ctx_dir.join("rules.md").exists());
        assert!(
            !fake2
                .calls
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("get_file"))
        );
    }

    #[tokio::test]
    async fn rules_changed_by_the_pr_is_flagged() {
        let on = AiRepoRules {
            enabled: true,
            path: ".prr/rules.md".into(),
        };
        let touched = Fake {
            files: vec![fd(
                ".prr/rules.md",
                FileStatus::Modified,
                Some("@@ -1,1 +1,1 @@\n-a\n+b\n"),
            )],
            ..Default::default()
        }
        .put("aaaa", ".prr/rules.md", "b\n")
        .put("bbbb", ".prr/rules.md", "a\n");
        let (_t, r) = run(&touched, &on).await;
        assert!(r.rules_changed);
        assert!(rules_changed_in(&r.ctx_dir));
        assert!(r.notes.iter().any(|n| n.contains("changes the rules file")));

        let untouched = Fake::default().put("aaaa", ".prr/rules.md", "b\n");
        let (_t, r) = run(&untouched, &on).await;
        assert!(!r.rules_changed && !rules_changed_in(&r.ctx_dir));
        // Switched off: never flagged.
        let (_t, r) = run(&touched, &AiRepoRules::default()).await;
        assert!(!r.rules_changed);
    }

    #[tokio::test]
    async fn missing_rules_file_is_a_note() {
        let on = AiRepoRules {
            enabled: true,
            path: "RULES.md".into(),
        };
        let (_t, r) = run(&Fake::default(), &on).await;
        assert!(!r.ctx_dir.join("rules.md").exists());
        assert!(
            r.notes
                .iter()
                .any(|n| n.contains("RULES.md not found at the PR head aaaa"))
        );

        let empty = AiRepoRules {
            enabled: true,
            path: " ".into(),
        };
        let (_t, r) = run(&Fake::default(), &empty).await;
        assert!(r.notes.iter().any(|n| n.contains("no path set")));

        let bad = AiRepoRules {
            enabled: true,
            path: "../up.md".into(),
        };
        let fake = Fake::default().put("bbbb", "../up.md", "x");
        let (_t, r) = run(&fake, &bad).await;
        assert!(!r.ctx_dir.join("rules.md").exists());
        assert!(
            !fake
                .calls
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("get_file"))
        );
    }

    #[tokio::test]
    async fn secrets_are_masked_everywhere_and_counted() {
        let token = ["gh", "p_", &"a1B2".repeat(9)].concat();
        let pem_begin = ["-----BEGIN ", "PRIVATE", " KEY-----"].concat();
        let pem_end = ["-----END ", "PRIVATE", " KEY-----"].concat();
        let patch = format!("@@ -0,0 +1,2 @@\n+t = {token}\n+ok\n");
        let head = format!("t = {token}\nok\n{pem_begin}\nMIIEfake\n{pem_end}\n");
        let mut pr = ctx_pr();
        pr.body = format!("leaked {token}");
        let fake = Fake {
            files: vec![fd("s.env", FileStatus::Added, Some(&patch))],
            ..Default::default()
        }
        .put("aaaa", "s.env", &head)
        .put("aaaa", "RULES.md", &format!("rule {token}\n"));
        let tmp = tempfile::tempdir().unwrap();
        let rules = AiRepoRules {
            enabled: true,
            path: "RULES.md".into(),
        };
        let r = build(&fake, &runs_root(tmp.path()), 1, &pr, &rules)
            .await
            .unwrap();

        for rel in [
            "pr/diff.patch",
            "pr/meta.json",
            "files/head/s.env",
            "rules.md",
        ] {
            let text = read(&r, rel);
            assert!(!text.contains(&token), "{rel}");
            assert!(!text.contains("MIIEfake"), "{rel}");
            assert!(text.contains("[masked by prr: github-token]"), "{rel}");
        }
        let head_out = read(&r, "files/head/s.env");
        assert_eq!(head_out.lines().count(), head.lines().count());
        assert!(serde_json::from_str::<serde_json::Value>(&read(&r, "pr/meta.json")).is_ok());
        let f = r
            .files
            .iter()
            .find(|f| f.path == "files/head/s.env")
            .unwrap();
        assert_eq!(f.masked, 2);
        // diff 1, meta 1, head 2, rules 1.
        assert_eq!(r.masked_total, 5);
        assert!(
            r.notes
                .iter()
                .any(|n| n == "masked 2 secret(s) in files/head/s.env")
        );
        // Notes never carry the value.
        assert!(r.notes.iter().all(|n| !n.contains(&token)));
    }

    #[tokio::test]
    async fn rebuild_replaces_and_delete_removes() {
        let fake = Fake {
            files: vec![fd("a.txt", FileStatus::Added, Some("@@ -0,0 +1 @@\n+z\n"))],
            ..Default::default()
        }
        .put("aaaa", "a.txt", "z\n");
        let tmp = tempfile::tempdir().unwrap();
        let root = runs_root(tmp.path());
        let rules = AiRepoRules::default();
        let first = build(&fake, &root, 9, &ctx_pr(), &rules).await.unwrap();
        // A second build for the same run id starts clean.
        let second = build(&fake, &root, 9, &ctx_pr(), &rules).await.unwrap();
        assert_eq!(first.ctx_dir, second.ctx_dir);

        let dir = run_dir(&root, 9);
        assert!(dir.join("ctx/files/head/a.txt").is_file());
        delete(&dir).unwrap();
        assert!(!dir.exists());
        // Deleting twice is fine.
        delete(&dir).unwrap();
    }

    #[tokio::test]
    async fn list_files_error_is_an_error() {
        struct Failing;
        #[async_trait::async_trait]
        impl ForgeAdapter for Failing {
            fn forge(&self) -> Forge {
                Forge::Github
            }
            fn caps(&self) -> prr_core::model::Caps {
                unimplemented!()
            }
            async fn viewer(&self) -> ForgeResult<prr_forge::Viewer> {
                Err(ForgeError::Offline)
            }
            async fn test_token(&self) -> ForgeResult<prr_core::model::TokenTestResult> {
                Err(ForgeError::Offline)
            }
            async fn list_repos(&self) -> ForgeResult<Vec<prr_core::model::RepoGroup>> {
                Ok(vec![])
            }
            async fn list_inbox(
                &self,
                _q: prr_forge::InboxQuery,
            ) -> ForgeResult<prr_forge::InboxPage> {
                Err(ForgeError::Offline)
            }
            async fn get_pr(&self, _pr: &PrRef) -> ForgeResult<PrDetail> {
                Err(ForgeError::Offline)
            }
            async fn list_files(&self, _pr: &PrRef, _h: &str) -> ForgeResult<Vec<FileDiff>> {
                Err(ForgeError::Offline)
            }
            async fn compare(
                &self,
                _pr: &PrRef,
                _f: &str,
                _t: &str,
            ) -> ForgeResult<(Vec<FileDiff>, String)> {
                Err(ForgeError::Offline)
            }
            async fn set_viewed(
                &self,
                _pr: &PrRef,
                _n: &str,
                _p: &str,
                _v: bool,
            ) -> ForgeResult<ViewedState> {
                Err(ForgeError::Offline)
            }
            fn budget(&self) -> Option<prr_core::model::RateBudget> {
                None
            }
        }
        let tmp = tempfile::tempdir().unwrap();
        let err = build(
            &Failing,
            &runs_root(tmp.path()),
            1,
            &ctx_pr(),
            &AiRepoRules::default(),
        )
        .await;
        assert!(err.is_err());
    }
}
