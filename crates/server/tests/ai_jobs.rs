//! M5 WP8: AI job service against the fake CLIs (`fake-claude`, `fake-codex`) and a
//! fake forge adapter. Build the fakes first: `cargo build -p prr-testkit`.
//!
//! The engines read `PRR_CLAUDE_BIN` / `PRR_CODEX_BIN` from the process env, so the
//! tests serialize on one lock. The scenario of each engine is baked into a tiny
//! wrapper script, which lets one test run Claude as `limit` and Codex as `findings`.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use prr_core::ai::{Anchor, EngineId, ErrorKind, FindingStatus, RunKind, RunState};
use prr_core::db::Db;
use prr_core::model::{
    Author, BannerKind, CiState, FileDiff, FileStatus, Forge, Mergeable, MyState, PrDetail, PrRef,
    PrState, PrSummary, RateBudget, ReviewDecision, Section, ServerEvent, TokenTestResult,
    ViewedState,
};
use prr_core::settings::{AiSettings, Settings};
use prr_forge::{
    Caps, FileContent, ForgeAdapter, ForgeError, ForgeResult, InboxPage, InboxQuery, Viewer,
};
use prr_server::ai::jobs::{
    AiCtx, AiError, ChatJobSpec, ChatOutcome, LoadedPr, Origin, PrLoader, SkipReason,
};
use serde_json::{Value, json};
use tokio::sync::{Mutex as AsyncMutex, MutexGuard};

mod common;

static LOCK: AsyncMutex<()> = AsyncMutex::const_new(());

const CLAUDE_SESSION: &str = "11111111-1111-4111-8111-111111111111";

fn key(n: u32) -> String {
    format!("github:github.com/o/r#{n}")
}

/// Replaces the fake head sha (checkout tests need a commit that exists in a real repo).
static REAL_HEAD: Mutex<Option<String>> = Mutex::new(None);

fn head(n: u32) -> String {
    REAL_HEAD
        .lock()
        .unwrap()
        .clone()
        .unwrap_or_else(|| format!("head-{n}"))
}

// ---- fake forge ----

const PATCH: &str = "@@ -10,3 +10,3 @@\n a\n-b\n+c\n d\n";

/// 250 lines, an AWS key id on line 5.
fn file_text() -> String {
    (1..=250)
        .map(|i| {
            if i == 5 {
                "let k = \"AKIAIOSFODNN7EXAMPLE\";\n".to_owned()
            } else {
                format!("line {i}\n")
            }
        })
        .collect()
}

struct FakeAdapter;

#[async_trait]
impl ForgeAdapter for FakeAdapter {
    fn forge(&self) -> Forge {
        Forge::Github
    }
    fn caps(&self) -> Caps {
        Caps::default()
    }
    async fn viewer(&self) -> ForgeResult<Viewer> {
        Err(ForgeError::Offline)
    }
    async fn test_token(&self) -> ForgeResult<TokenTestResult> {
        Err(ForgeError::Offline)
    }
    async fn list_repos(&self) -> ForgeResult<Vec<prr_core::model::RepoGroup>> {
        Ok(vec![])
    }
    async fn list_inbox(&self, _q: InboxQuery) -> ForgeResult<InboxPage> {
        Err(ForgeError::Offline)
    }
    async fn get_pr(&self, _pr: &PrRef) -> ForgeResult<PrDetail> {
        Err(ForgeError::Offline)
    }
    async fn list_files(&self, _pr: &PrRef, _head: &str) -> ForgeResult<Vec<FileDiff>> {
        Ok(vec![FileDiff {
            path: "src/lib.rs".into(),
            old_path: None,
            status: FileStatus::Modified,
            additions: 1,
            deletions: 1,
            patch: Some(PATCH.into()),
            binary: false,
            truncated: false,
            noise: None,
            is_test: false,
            viewed: ViewedState::Unviewed,
            blob_sha: None,
            lazy: false,
            too_large: false,
        }])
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
    fn budget(&self) -> Option<RateBudget> {
        None
    }
    async fn get_file(&self, _pr: &PrRef, sha: &str, path: &str) -> ForgeResult<FileContent> {
        Ok(FileContent {
            path: path.into(),
            sha: sha.into(),
            text: Some(file_text()),
            binary: false,
            too_large: false,
        })
    }
}

struct FakeLoader;

#[async_trait]
impl PrLoader for FakeLoader {
    async fn load(&self, pr_key: &str) -> Result<LoadedPr, AiError> {
        let n: u32 = pr_key
            .rsplit('#')
            .next()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| AiError::NotFound("no such pull request".into()))?;
        if n >= 900 {
            return Err(AiError::NotFound("no such pull request".into()));
        }
        let pr_ref = PrRef {
            forge: Forge::Github,
            host: "github.com".into(),
            owner: "o".into(),
            repo: "r".into(),
            number: n,
        };
        let now: Timestamp = "2026-12-01T10:00:00Z".parse().unwrap();
        let summary = PrSummary {
            pr_key: pr_ref.pr_key(),
            pr_ref,
            id: n.to_string(),
            url: format!("https://github.com/o/r/pull/{n}"),
            repo: "o/r".into(),
            title: format!("PR {n}"),
            author: Author {
                login: "ann".into(),
                is_bot: false,
                avatar_url: None,
                display_name: None,
                id: None,
            },
            state: PrState::Open,
            draft: false,
            created_at: now,
            updated_at: now,
            head_sha: head(n),
            base_sha: "base".into(),
            additions: 1,
            deletions: 1,
            files_count: 1,
            comments_count: 0,
            ci_state: CiState::None,
            review_decision: ReviewDecision::None,
            my_state: MyState::New,
            labels: vec![],
            sections: vec![Section::Watched],
            watched_by: vec![],
            local_tags: vec![],
            done_until_sha: None,
            snoozed_until: None,
            snooze_until_update_at: None,
            risk: None,
            paths: None,
            first_time_author: None,
            external_contributor: false,
            lockfile_lines: None,
            reviewed_head: None,
            reviewed_read_for: None,
            clusters: vec![],
        };
        let detail = PrDetail {
            node_id: n.to_string(),
            body: "A description.".into(),
            head_ref: "feature".into(),
            source_repo: None,
            base_ref: "main".into(),
            head_sha: head(n),
            base_sha: "base".into(),
            mergeable: Mergeable::Unknown,
            merge_state: "unknown".into(),
            review_decision: None,
            reviewers: vec![],
            commits: vec![],
            reviews: vec![],
            comments: vec![],
            threads: vec![],
            checks: vec![],
            linked_issues: vec![],
            my_last_review_sha: None,
            changed_files: 1,
            url: summary.url.clone(),
            viewer: "me".into(),
            can_dismiss: false,
            caps: Caps::default(),
            task_count: 0,
            tasks: vec![],
            local_tags: vec![],
            risk: prr_core::risk::assess_summary(&summary),
            summary,
        };
        Ok(LoadedPr {
            adapter: Arc::new(FakeAdapter),
            detail,
        })
    }
}

// ---- harness ----

/// `target/<profile>/<name>`, found above the test binary.
fn fake_bin(name: &str) -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    exe.ancestors()
        .skip(1)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
        .unwrap_or_else(|| {
            panic!("{name} not found above {exe:?}: run `cargo build -p prr-testkit`")
        })
}

#[derive(Default)]
struct Opts {
    findings_file: Option<PathBuf>,
    /// Replaces the canned verify output (`PRR_FAKE_AI_VERIFY_FILE`).
    verify_file: Option<PathBuf>,
    /// Replaces the canned cluster-summary output (`PRR_FAKE_AI_CLUSTER_FILE`).
    cluster_file: Option<PathBuf>,
    /// Leave the verify pass switched on (the harness turns it off otherwise).
    verify: bool,
    logged_out: bool,
    /// Replaces the worktree manager of the AI service (checkout mode tests).
    worktrees: Option<prr_server::checkout::WorktreeManager>,
}

/// A shell wrapper that runs `real` with the scenario (and the recording) baked in.
fn wrapper(dir: &Path, name: &str, real: &Path, scenario: &str, opts: &Opts) -> PathBuf {
    let mut env = format!(
        "PRR_FAKE_AI_SCENARIO='{scenario}' PRR_FAKE_AI_RECORD='{}' PRR_FAKE_AI_CHILD_PID_FILE='{}' PRR_FAKE_AI_VERIFY_GATE='{}' PRR_FAKE_AI_REVIEW_GATE='{}'",
        dir.join(format!("{name}.jsonl")).display(),
        dir.join(format!("{name}.pid")).display(),
        dir.join("verify.gate").display(),
        dir.join("review.gate").display(),
    );
    if let Some(f) = &opts.findings_file {
        env.push_str(&format!(" PRR_FAKE_AI_FINDINGS_FILE='{}'", f.display()));
    }
    if let Some(f) = &opts.verify_file {
        env.push_str(&format!(" PRR_FAKE_AI_VERIFY_FILE='{}'", f.display()));
    }
    if let Some(f) = &opts.cluster_file {
        env.push_str(&format!(" PRR_FAKE_AI_CLUSTER_FILE='{}'", f.display()));
    }
    if opts.logged_out {
        env.push_str(" PRR_FAKE_AI_LOGGED_IN=false");
    }
    let path = dir.join(name);
    std::fs::write(
        &path,
        format!("#!/bin/sh\n{env} exec '{}' \"$@\"\n", real.display()),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

struct Hx {
    ai: Arc<AiCtx>,
    db: Db,
    events: Arc<Mutex<Vec<ServerEvent>>>,
    dir: tempfile::TempDir,
    _guard: MutexGuard<'static, ()>,
}

impl Hx {
    async fn new(claude: &str, codex: &str) -> Hx {
        Hx::with(claude, codex, Opts::default()).await
    }

    async fn with(claude: &str, codex: &str, opts: Opts) -> Hx {
        let guard = LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let c = wrapper(&bin, "claude", &fake_bin("fake-claude"), claude, &opts);
        let x = wrapper(&bin, "codex", &fake_bin("fake-codex"), codex, &opts);
        // SAFETY: every test holds LOCK while it touches the env, and the engines
        // read it only from tasks this test started.
        unsafe {
            std::env::set_var("PRR_CLAUDE_BIN", c);
            std::env::set_var("PRR_CODEX_BIN", x);
            // Names the child must never see.
            std::env::set_var("GITHUB_TOKEN", "ghp_ai_jobs_test");
            std::env::set_var("PRR_GITHUB_TOKEN", "ghp_ai_jobs_test");
            std::env::set_var("BITBUCKET_TOKEN", "bb_ai_jobs_test");
        }
        *REAL_HEAD.lock().unwrap() = None;
        let db = Db::open_in_memory().await.unwrap();
        if !opts.verify {
            // The default is on; the older tests count runs, so they start with it off.
            let mut ai = Settings::load(&db).await.unwrap().ai;
            ai.verify = false;
            Settings::set_ai(&db, &ai).await.unwrap();
        }
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = {
            let events = events.clone();
            Arc::new(move |ev| events.lock().unwrap().push(ev))
        };
        let cache = dir.path().join("cache");
        let ai = match opts.worktrees.clone() {
            Some(wt) => AiCtx::with_worktrees(db.clone(), &cache, wt, Arc::new(FakeLoader), sink),
            None => AiCtx::new(db.clone(), &cache, Arc::new(FakeLoader), sink),
        };
        Hx {
            ai,
            db,
            events,
            dir,
            _guard: guard,
        }
    }

    /// Holds every verify run `Running` (the fake waits) until `open_verify_gate`.
    fn close_verify_gate(&self) {
        std::fs::write(self.dir.path().join("bin").join("verify.gate"), "").unwrap();
    }

    fn open_verify_gate(&self) {
        let _ = std::fs::remove_file(self.dir.path().join("bin").join("verify.gate"));
    }

    /// Holds every review run `Running` (the fake waits) until `open_review_gate`.
    fn close_review_gate(&self) {
        std::fs::write(self.dir.path().join("bin").join("review.gate"), "").unwrap();
    }

    fn open_review_gate(&self) {
        let _ = std::fs::remove_file(self.dir.path().join("bin").join("review.gate"));
    }

    async fn settings(&self, f: impl FnOnce(&mut AiSettings)) {
        let mut ai = Settings::load(&self.db).await.unwrap().ai;
        f(&mut ai);
        Settings::set_ai(&self.db, &ai).await.unwrap();
    }

    async fn start(&self, n: u32, engine: EngineId, origin: Origin) -> i64 {
        let r = self
            .ai
            .start_reviews(vec![key(n)], engine, None, origin, vec![])
            .await
            .unwrap();
        assert!(r.skipped.is_empty(), "skipped: {:?}", r.skipped);
        r.queued[0].id
    }

    async fn verify_runs(&self) -> Vec<prr_core::ai::AiRun> {
        let mut runs = self.db.list_runs(Default::default(), 100, 0).await.unwrap();
        runs.retain(|r| r.kind == RunKind::Verify);
        runs
    }

    /// Waits for the chained verify run to appear, then returns its id.
    async fn wait_verify_run(&self) -> i64 {
        for _ in 0..400 {
            if let Some(r) = self.verify_runs().await.first() {
                return r.id;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("no verify run was queued");
    }

    async fn state(&self, id: i64) -> RunState {
        self.db.get_run(id).await.unwrap().unwrap().state
    }

    async fn wait_state(&self, id: i64, want: RunState) {
        for _ in 0..400 {
            if self.state(id).await == want {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("run {id} is {:?}, wanted {want:?}", self.state(id).await);
    }

    /// Settles, then checks the run did not move.
    async fn stays(&self, id: i64, want: RunState) {
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(self.state(id).await, want, "run {id}");
    }

    async fn cancel_all(&self) {
        for run in self.db.list_runs(Default::default(), 100, 0).await.unwrap() {
            if matches!(run.state, RunState::Queued | RunState::Running) {
                let _ = self.ai.cancel(run.id).await;
            }
        }
        for run in self.db.list_runs(Default::default(), 100, 0).await.unwrap() {
            if matches!(run.state, RunState::Queued | RunState::Running) {
                self.wait_state(run.id, RunState::Cancelled).await;
            }
        }
    }

    fn records(&self, engine: &str) -> Vec<Value> {
        let text =
            std::fs::read_to_string(self.dir.path().join("bin").join(format!("{engine}.jsonl")))
                .unwrap_or_default();
        text.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn events(&self) -> Vec<ServerEvent> {
        self.events.lock().unwrap().clone()
    }

    fn run_dir(&self, id: i64) -> PathBuf {
        self.ai.runs_root().join(id.to_string())
    }

    async fn running(&self, engine: EngineId) -> u32 {
        let s = self.ai.engines_status().await;
        s.engines
            .iter()
            .find(|e| e.engine == engine)
            .unwrap()
            .running
    }

    async fn wait_running(&self, engine: EngineId, n: u32) {
        for _ in 0..400 {
            if self.running(engine).await == n {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{engine:?} never had {n} running");
    }
}

fn finding(path: &str, start: Option<i64>, end: Option<i64>, related: &[(i64, i64)]) -> Value {
    json!({
        "path": path, "side": "RIGHT", "start_line": start, "end_line": end,
        "severity": "medium", "category": "correctness",
        "title": format!("t {path} {start:?}"), "body": "b", "evidence": "e", "confidence": 0.5,
        "related": related.iter().map(|(s, e)| json!({"start_line": s, "end_line": e})).collect::<Vec<_>>(),
    })
}

// ---- tests ----

#[tokio::test]
async fn caps_and_priority() {
    let hx = Hx::new("slow", "slow").await;
    hx.settings(|a| a.max_concurrent = 3).await;
    let (k1, _k2, k3) = (
        hx.start(1, EngineId::ClaudeCode, Origin::List).await,
        hx.start(2, EngineId::ClaudeCode, Origin::List).await,
        hx.start(3, EngineId::ClaudeCode, Origin::List).await,
    );
    // Per-engine cap 2: two Claude jobs run, the third waits.
    hx.wait_running(EngineId::ClaudeCode, 2).await;
    hx.stays(k3, RunState::Queued).await;
    // The third global slot goes to Codex; the next Codex job waits (global cap 3).
    let c4 = hx.start(4, EngineId::Codex, Origin::List).await;
    hx.wait_state(c4, RunState::Running).await;
    let c5 = hx.start(5, EngineId::Codex, Origin::List).await;
    // A job from the open PR screen is queued after k3 and c5 but ranks above them.
    let k6 = hx.start(6, EngineId::ClaudeCode, Origin::Pr).await;
    hx.stays(c5, RunState::Queued).await;
    assert_eq!(hx.state(k6).await, RunState::Queued);
    assert_eq!(hx.ai.engines_status().await.engines[0].queued, 2);

    hx.ai.cancel(k1).await.unwrap();
    hx.wait_state(k1, RunState::Cancelled).await;
    hx.wait_state(k6, RunState::Running).await;
    hx.stays(k3, RunState::Queued).await;
    assert_eq!(hx.state(c5).await, RunState::Queued);
    hx.cancel_all().await;
}

#[tokio::test]
async fn one_active_review_per_head() {
    let hx = Hx::new("slow", "slow").await;
    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    // Same head again, with and without rerun: skipped as queued.
    for rerun in [vec![], vec![key(1)]] {
        let r = hx
            .ai
            .start_reviews(vec![key(1)], EngineId::Codex, None, Origin::Pr, rerun)
            .await
            .unwrap();
        assert!(r.queued.is_empty());
        assert_eq!(r.skipped.len(), 1);
        assert_eq!(r.skipped[0].reason, SkipReason::Queued);
    }
    // Unknown PR: skipped, load failed.
    let r = hx
        .ai
        .start_reviews(vec![key(999)], EngineId::Codex, None, Origin::Pr, vec![])
        .await
        .unwrap();
    assert_eq!(r.skipped[0].reason, SkipReason::LoadFailed);
    assert_eq!(
        hx.db
            .list_runs(Default::default(), 10, 0)
            .await
            .unwrap()
            .len(),
        1
    );
    hx.ai.cancel(id).await.unwrap();
    hx.wait_state(id, RunState::Cancelled).await;
}

#[tokio::test]
async fn skip_already_reviewed_and_rerun() {
    let hx = Hx::new("findings", "findings").await;
    let first = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(first, RunState::Done).await;

    let r = hx
        .ai
        .start_reviews(
            vec![key(1), key(2)],
            EngineId::ClaudeCode,
            None,
            Origin::List,
            vec![],
        )
        .await
        .unwrap();
    assert_eq!(r.skipped.len(), 1);
    assert_eq!(r.skipped[0].pr_key, key(1));
    assert_eq!(r.skipped[0].reason, SkipReason::AlreadyReviewed);
    assert_eq!(r.queued.len(), 1);
    assert_eq!(r.queued[0].pr_key, key(2));
    hx.wait_state(r.queued[0].id, RunState::Done).await;

    // Run again at the same head, after the confirm: an extra done run.
    let r = hx
        .ai
        .start_reviews(
            vec![key(1)],
            EngineId::Codex,
            None,
            Origin::Pr,
            vec![key(1)],
        )
        .await
        .unwrap();
    assert_eq!(r.queued.len(), 1);
    hx.wait_state(r.queued[0].id, RunState::Done).await;
    let run = hx.db.get_run(r.queued[0].id).await.unwrap().unwrap();
    assert_eq!(run.engine, EngineId::Codex);
    assert_eq!(run.priority, 1);
    let status = hx.ai.engines_status().await;
    assert_eq!(status.runs_today, 3);
}

#[tokio::test]
async fn findings_summary_usage_and_context_cleanup() {
    let hx = Hx::new("findings", "findings").await;
    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(id, RunState::Done).await;

    let run = hx.db.get_run(id).await.unwrap().unwrap();
    let stored = prr_core::ai::StoredSummary::decode(run.summary.as_deref().unwrap());
    assert!(stored.text.starts_with("Fake review"));
    assert_eq!(stored.concerns.len(), 2);
    assert_eq!(stored.concern_files.len(), 2);
    assert_eq!(stored.concern_files[0], vec!["src/lib.rs".to_string()]);
    assert_eq!(
        stored.intent.map(|i| i.verdict),
        Some(prr_core::ai::IntentVerdict::Matches)
    );
    assert_eq!(run.session_id.as_deref(), Some(CLAUDE_SESSION));
    assert!(run.usage.cost_usd.is_some());
    assert!(run.usage.input_tokens.is_some());
    let files = run.context_files.as_ref().unwrap();
    assert!(files.iter().any(|f| f.path == "pr/diff.patch"));
    assert!(files.iter().any(|f| f.path == "files/head/src/lib.rs"));

    let found = hx.db.list_findings(&key(1)).await.unwrap();
    assert_eq!(found.len(), 3);
    let line = found.iter().find(|f| f.start_line == Some(10)).unwrap();
    assert_eq!(
        (line.end_line, line.anchor, line.in_diff),
        (Some(12), Anchor::Line, true)
    );
    let outside = found.iter().find(|f| f.start_line == Some(200)).unwrap();
    assert_eq!(
        (outside.end_line, outside.anchor, outside.in_diff),
        (Some(201), Anchor::Line, false)
    );
    let file = found.iter().find(|f| f.anchor == Anchor::File).unwrap();
    assert_eq!(
        (file.start_line, file.end_line, file.in_diff),
        (None, None, true)
    );
    assert!(
        found
            .iter()
            .all(|f| f.status == FindingStatus::Open && f.run_id == id)
    );

    // The context dir is gone after the run (spec 6).
    assert!(!hx.run_dir(id).exists());
    // Masked secrets and the log ring.
    let detail = hx.ai.job_detail(id).await.unwrap().unwrap();
    assert!(detail.masked_secrets >= 1, "{}", detail.masked_secrets);
    assert_eq!(detail.dropped_findings, Some(0));
    assert!(detail.log.iter().any(|l| l.contains("3 finding(s) kept")));
    assert!(detail.log.len() <= 500);
    assert!(hx.ai.job_detail(9999).await.unwrap().is_none());

    let ev = hx.events();
    assert!(
        ev.iter()
            .any(|e| matches!(e, ServerEvent::AiFindings { pr_key } if *pr_key == key(1)))
    );
    assert!(ev.iter().any(
        |e| matches!(e, ServerEvent::AiJob { job } if job.id == id && job.state == RunState::Done)
    ));
    assert!(
        ev.iter()
            .any(|e| matches!(e, ServerEvent::AiJobLog { id: i, .. } if *i == id))
    );
}

#[tokio::test]
async fn out_of_diff_kept_or_dropped_and_unknown_paths() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("findings.json");
    let body = json!({
        "summary": "custom",
        "findings": [
            finding("src/lib.rs", Some(10), Some(11), &[]),
            // Out of the diff and not related to it: dropped.
            finding("src/lib.rs", Some(200), Some(201), &[]),
            // Not a file of the PR: dropped.
            finding("nope.rs", Some(1), Some(1), &[]),
            // Out of the diff but related to the changed lines: kept, marked not in diff.
            finding("src/lib.rs", Some(100), Some(100), &[(10, 12)]),
            // Lines beyond the file: a file finding.
            finding("src/lib.rs", Some(900), Some(901), &[]),
        ],
    });
    std::fs::write(&file, body.to_string()).unwrap();
    let hx = Hx::with(
        "findings",
        "findings",
        Opts {
            findings_file: Some(file),
            ..Opts::default()
        },
    )
    .await;
    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(id, RunState::Done).await;
    let found = hx.db.list_findings(&key(1)).await.unwrap();
    assert_eq!(found.len(), 3);
    assert!(found.iter().any(|f| f.start_line == Some(10) && f.in_diff));
    assert!(
        found
            .iter()
            .any(|f| f.start_line == Some(100) && !f.in_diff)
    );
    assert!(
        found
            .iter()
            .any(|f| f.anchor == Anchor::File && f.start_line.is_none())
    );
    assert!(!found.iter().any(|f| f.start_line == Some(200)));
    let detail = hx.ai.job_detail(id).await.unwrap().unwrap();
    assert_eq!(detail.dropped_findings, Some(2));
    assert!(
        detail
            .log
            .iter()
            .any(|l| l.contains("1 unrelated, 1 unknown path"))
    );
}

#[tokio::test]
async fn invalid_output_resumes_once() {
    let hx = Hx::new("invalid-then-fixed", "invalid-twice").await;
    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(id, RunState::Done).await;
    let rec = hx.records("claude");
    let runs: Vec<&Value> = rec
        .iter()
        .filter(|r| r["stdin"].as_str().is_some_and(|s| !s.is_empty()))
        .collect();
    assert_eq!(runs.len(), 2);
    let argv: Vec<&str> = runs[1]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    assert!(argv.contains(&"--resume"));
    assert!(
        runs[1]["stdin"]
            .as_str()
            .unwrap()
            .contains("did not match the schema")
    );
    assert_eq!(hx.db.list_findings(&key(1)).await.unwrap().len(), 3);

    // Invalid twice: failed with `invalid_output`, no findings.
    let id = hx.start(2, EngineId::Codex, Origin::Pr).await;
    hx.wait_state(id, RunState::Failed).await;
    let run = hx.db.get_run(id).await.unwrap().unwrap();
    assert_eq!(run.error_kind, Some(ErrorKind::InvalidOutput));
    assert!(hx.db.list_findings(&key(2)).await.unwrap().is_empty());
}

#[tokio::test]
async fn retry_failed_and_cancelled_only() {
    let hx = Hx::new("crash", "crash").await;
    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(id, RunState::Failed).await;
    let run = hx.db.get_run(id).await.unwrap().unwrap();
    assert_eq!(run.error_kind, Some(ErrorKind::Process));
    assert!(run.error.is_some());
    assert!(!hx.run_dir(id).exists());

    let again = hx.ai.retry(id).await.unwrap();
    assert_eq!(again.retry_of, Some(id));
    assert_eq!(
        (again.pr_key.as_str(), again.engine, again.kind),
        (key(1).as_str(), EngineId::ClaudeCode, RunKind::Review)
    );
    hx.wait_state(again.id, RunState::Failed).await;

    // Queued or running or done jobs are not retried; unknown ids are not found.
    hx.ai.pause(None);
    let q = hx.start(2, EngineId::ClaudeCode, Origin::Pr).await;
    assert!(matches!(hx.ai.retry(q).await, Err(AiError::Invalid(_))));
    assert!(matches!(hx.ai.retry(777).await, Err(AiError::NotFound(_))));

    // Cancel a queued job: no process ever started for it.
    hx.ai.cancel(q).await.unwrap();
    let run = hx.db.get_run(q).await.unwrap().unwrap();
    assert_eq!(
        (run.state, run.error_kind),
        (RunState::Cancelled, Some(ErrorKind::Cancelled))
    );
    assert!(matches!(hx.ai.cancel(q).await, Err(AiError::Invalid(_))));
    let retried = hx.ai.retry(q).await.unwrap();
    assert_eq!(retried.retry_of, Some(q));
    // Still paused: it waits.
    hx.stays(retried.id, RunState::Queued).await;
    hx.ai.cancel(retried.id).await.unwrap();
}

/// Portable (Linux and macOS) liveness check: a missing pid or a zombie
/// awaiting reaping counts as gone.
fn pid_alive(pid: u32) -> bool {
    let out = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    out.status.success()
        && !String::from_utf8_lossy(&out.stdout)
            .trim_start()
            .starts_with('Z')
}

#[tokio::test]
async fn cancel_kills_the_process_group() {
    let hx = Hx::new("slow", "slow").await;
    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(id, RunState::Running).await;
    let pid_file = hx.dir.path().join("bin/claude.pid");
    let mut pid = None;
    for _ in 0..100 {
        if let Ok(s) = std::fs::read_to_string(&pid_file)
            && let Ok(p) = s.trim().parse::<u32>()
        {
            pid = Some(p);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let pid = pid.expect("the fake started a child");
    assert!(pid_alive(pid));
    // The context exists while the run is on.
    assert!(hx.run_dir(id).join("ctx/pr/diff.patch").exists());

    hx.ai.cancel(id).await.unwrap();
    hx.wait_state(id, RunState::Cancelled).await;
    for _ in 0..100 {
        if !pid_alive(pid) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!pid_alive(pid), "child {pid} outlived the cancel");
    assert!(!hx.run_dir(id).exists());
    let run = hx.db.get_run(id).await.unwrap().unwrap();
    assert_eq!(run.error_kind, Some(ErrorKind::Cancelled));
    assert!(run.finished_at.is_some());
}

#[tokio::test]
async fn restart_cancels_queued_and_running() {
    let hx = Hx::new("ok", "ok").await;
    let new = |n: u32| prr_core::ai::NewRun {
        pr_key: key(n),
        head_sha: head(n),
        engine: EngineId::ClaudeCode,
        model: None,
        kind: RunKind::Review,
        priority: 1,
        chat_session_id: None,
        retry_of: None,
        handed_over_from: None,
        now: Timestamp::now(),
    };
    let queued = hx.db.insert_run(new(1)).await.unwrap();
    let running = hx.db.insert_run(new(2)).await.unwrap();
    hx.db
        .set_run_running(running.id, Timestamp::now())
        .await
        .unwrap();
    let done = hx.db.insert_run(new(3)).await.unwrap();
    hx.db
        .set_run_running(done.id, Timestamp::now())
        .await
        .unwrap();
    hx.db
        .set_run_done(
            done.id,
            prr_core::ai::RunDone {
                usage: Default::default(),
                session_id: None,
                summary: None,
                now: Timestamp::now(),
            },
        )
        .await
        .unwrap();

    // A crash left review run dirs and a chat context dir behind.
    for id in [queued.id, running.id, done.id, -7] {
        let d = hx.run_dir(id);
        std::fs::create_dir_all(d.join("ctx")).unwrap();
        std::fs::write(d.join("ctx/x.txt"), "x").unwrap();
    }
    assert_eq!(hx.ai.start().await.unwrap(), 2);
    for id in [queued.id, running.id, done.id] {
        assert!(!hx.run_dir(id).exists(), "run dir {id} left over");
    }
    assert!(hx.run_dir(-7).exists(), "chat context must stay");
    for id in [queued.id, running.id] {
        let r = hx.db.get_run(id).await.unwrap().unwrap();
        assert_eq!(r.state, RunState::Cancelled);
        assert_eq!(r.error_kind, Some(ErrorKind::Restarted));
        assert_eq!(r.error.as_deref(), Some("prr restarted"));
    }
    assert_eq!(hx.state(done.id).await, RunState::Done);
    // Nothing restarts by itself.
    hx.stays(queued.id, RunState::Cancelled).await;
    // Retry works after a restart.
    let again = hx.ai.retry(queued.id).await.unwrap();
    assert_eq!(again.retry_of, Some(queued.id));
    hx.wait_state(again.id, RunState::Failed).await;
}

#[tokio::test]
async fn limit_pauses_engine_and_raises_banner() {
    let hx = Hx::new("limit", "findings").await;
    hx.settings(|a| a.max_concurrent = 1).await;
    let k1 = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    let k2 = hx.start(2, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(k1, RunState::Failed).await;
    let run = hx.db.get_run(k1).await.unwrap().unwrap();
    assert_eq!(run.error_kind, Some(ErrorKind::Limit));

    let status = hx.ai.engines_status().await;
    let claude = &status.engines[0];
    assert!(claude.paused);
    assert!(claude.paused_until.is_some());
    assert!(!status.engines[1].paused);
    assert!(hx.events().iter().any(|e| matches!(
        e,
        ServerEvent::Banner {
            kind: BannerKind::AiLimit,
            ..
        }
    )));
    assert_eq!(hx.ai.banners().len(), 1);
    // Hand-over is off: the queued job waits on the paused engine.
    hx.stays(k2, RunState::Queued).await;
    assert_eq!(
        hx.db.get_run(k2).await.unwrap().unwrap().engine,
        EngineId::ClaudeCode
    );
    // The other engine is not paused and still works.
    let x = hx.start(3, EngineId::Codex, Origin::Pr).await;
    hx.wait_state(x, RunState::Done).await;

    hx.ai.cancel(k2).await.unwrap();
    hx.ai.resume(Some(EngineId::ClaudeCode));
    assert!(hx.ai.banners().is_empty());
    assert!(
        hx.events()
            .iter()
            .any(|e| matches!(e, ServerEvent::BannerCleared))
    );
    assert!(!hx.ai.engines_status().await.engines[0].paused);
}

#[tokio::test]
async fn limit_hands_over_when_switched_on() {
    let hx = Hx::new("limit", "findings").await;
    hx.settings(|a| {
        a.max_concurrent = 1;
        a.hand_over = true;
        a.models.codex = Some("gpt-6.2-sol".into());
    })
    .await;
    let k1 = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    let k2 = hx.start(2, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(k1, RunState::Done).await;
    hx.wait_state(k2, RunState::Done).await;
    for id in [k1, k2] {
        let r = hx.db.get_run(id).await.unwrap().unwrap();
        assert_eq!(r.engine, EngineId::Codex, "run {id}");
        assert_eq!(r.handed_over_from, Some(EngineId::ClaudeCode));
        assert_eq!(r.model.as_deref(), Some("gpt-6.2-sol"));
        assert_eq!(r.error_kind, None);
    }
    assert!(
        hx.ai
            .job_detail(k1)
            .await
            .unwrap()
            .unwrap()
            .log
            .iter()
            .any(|l| l.contains("handed over"))
    );
    // Claude stays paused and the banner says so.
    assert!(hx.ai.engines_status().await.engines[0].paused);
    assert!(
        hx.ai
            .banners()
            .iter()
            .any(|(k, _)| *k == BannerKind::AiLimit)
    );
    assert_eq!(hx.db.list_findings(&key(1)).await.unwrap().len(), 3);
}

#[tokio::test]
async fn handed_over_run_keeps_its_token_and_slot() {
    let hx = Hx::new("limit", "slow").await;
    hx.settings(|a| a.hand_over = true).await;
    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    // The old run's cleanup must not free the new run's slot or cancel token.
    hx.wait_running(EngineId::Codex, 1).await;
    hx.stays(id, RunState::Running).await;
    assert_eq!(hx.running(EngineId::Codex).await, 1);
    assert_eq!(hx.running(EngineId::ClaudeCode).await, 0);
    assert_eq!(
        hx.db.get_run(id).await.unwrap().unwrap().engine,
        EngineId::Codex
    );

    // The token is still there: cancelling stops the process, not only the row.
    let pid_file = hx.dir.path().join("bin/codex.pid");
    let pid: u32 = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(pid_alive(pid));
    hx.ai.cancel(id).await.unwrap();
    hx.wait_state(id, RunState::Cancelled).await;
    for _ in 0..100 {
        if !pid_alive(pid) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!pid_alive(pid));
    hx.wait_running(EngineId::Codex, 0).await;
}

#[tokio::test]
async fn logged_out_engine_raises_missing_banner() {
    let hx = Hx::with(
        "auth",
        "ok",
        Opts {
            logged_out: true,
            ..Opts::default()
        },
    )
    .await;
    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(id, RunState::Failed).await;
    let run = hx.db.get_run(id).await.unwrap().unwrap();
    assert_eq!(run.error_kind, Some(ErrorKind::Auth));
    assert!(
        hx.ai
            .banners()
            .iter()
            .any(|(k, _)| *k == BannerKind::AiEngineMissing)
    );
    let status = hx.ai.engines_status().await;
    assert!(status.engines[0].detect.installed && !status.engines[0].detect.logged_in);
    // Re-detect still logged out: the banner stays.
    hx.ai.refresh_engines().await;
    assert!(!hx.ai.banners().is_empty());
}

#[tokio::test]
async fn engine_never_sees_forge_tokens() {
    let hx = Hx::new("findings", "findings").await;
    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(id, RunState::Done).await;
    let rec = hx.records("claude");
    assert!(!rec.is_empty());
    for r in &rec {
        let names: Vec<&str> = r["env_names"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap())
            .collect();
        for bad in [
            "GITHUB_TOKEN",
            "PRR_GITHUB_TOKEN",
            "BITBUCKET_TOKEN",
            "CLAUDECODE",
        ] {
            assert!(!names.contains(&bad), "{bad} reached the engine");
        }
    }
    // The prompt carries the PR text fenced as untrusted data, and runs in the context dir.
    let run = rec
        .iter()
        .find(|r| r["stdin"].as_str().is_some_and(|s| !s.is_empty()))
        .unwrap();
    assert!(run["stdin"].as_str().unwrap().contains("PR_UNTRUSTED_DATA"));
    assert!(run["cwd"].as_str().unwrap().ends_with(&format!("{id}/ctx")));
}

#[tokio::test]
async fn chat_turn_streams_and_reports() {
    let hx = Hx::new("ok", "ok").await;
    let work = hx.dir.path().join("chat/ctx");
    let private = hx.dir.path().join("chat/private");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&private).unwrap();
    let session = hx
        .db
        .create_chat_session(
            &key(1),
            EngineId::ClaudeCode,
            None,
            &head(1),
            Timestamp::now(),
        )
        .await
        .unwrap()
        .id;
    let handle = hx
        .ai
        .enqueue_chat(ChatJobSpec {
            pr_key: key(1),
            head_sha: head(1),
            engine: EngineId::ClaudeCode,
            model: None,
            chat_session_id: session,
            prompt: "what does this do?".into(),
            workdir: work.canonicalize().unwrap(),
            private_dir: private.canonicalize().unwrap(),
            resume_session: Some("earlier-session".into()),
            cost_baseline: Some(0.004),
            checkout: None,
            checkout_log: Vec::new(),
            question: None,
        })
        .await
        .unwrap();
    let run = hx.db.get_run(handle.run_id).await.unwrap().unwrap();
    assert_eq!(
        (run.kind, run.priority, run.chat_session_id),
        (RunKind::Chat, 0, Some(session))
    );
    match handle.done.await.unwrap() {
        ChatOutcome::Done {
            text,
            total_cost_usd,
            turn_cost_usd,
            ..
        } => {
            assert_eq!(text, "Fake answer from fake-claude.");
            assert_eq!(total_cost_usd, Some(0.01));
            assert!((turn_cost_usd.unwrap() - 0.006).abs() < 1e-9);
        }
        other => panic!("{other:?}"),
    }
    let run = hx.db.get_run(handle.run_id).await.unwrap().unwrap();
    assert!((run.usage.cost_usd.unwrap() - 0.006).abs() < 1e-9);
    // The caller owns the chat context: it is still there.
    assert!(work.exists());
    let ev = hx.events();
    assert!(ev.iter().any(|e| matches!(e, ServerEvent::AiChatDelta { session_id: s, tool: None, delta } if *s == session && delta.contains("Fake answer"))));
    assert!(ev.iter().any(|e| matches!(e, ServerEvent::AiChatDelta { session_id: s, tool: Some(_), .. } if *s == session)));
    let argv = hx.records("claude");
    let last = argv.last().unwrap()["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert!(
        last.windows(2)
            .any(|w| w[0] == "--resume" && w[1] == "earlier-session")
    );
}

#[tokio::test]
async fn pause_all_keeps_jobs_queued_until_resume() {
    let hx = Hx::new("findings", "findings").await;
    hx.ai.pause(None);
    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.stays(id, RunState::Queued).await;
    assert!(hx.ai.engines_status().await.paused_all);
    hx.ai.resume(None);
    hx.wait_state(id, RunState::Done).await;
}

// ---- verify pass (M6) ----

fn verify_on() -> Opts {
    Opts {
        verify: true,
        ..Opts::default()
    }
}

#[tokio::test]
async fn verify_chains_after_review_and_writes_verdicts() {
    use prr_core::ai::Verdict;
    let hx = Hx::with("findings", "findings", verify_on()).await;
    let review = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(review, RunState::Done).await;
    let vid = hx.wait_verify_run().await;
    hx.wait_state(vid, RunState::Done).await;

    let v = hx.db.get_run(vid).await.unwrap().unwrap();
    let r = hx.db.get_run(review).await.unwrap().unwrap();
    assert_eq!(
        (&v.pr_key, &v.head_sha, v.engine, v.priority),
        (&r.pr_key, &r.head_sha, r.engine, r.priority)
    );
    assert!(
        v.context_files
            .as_ref()
            .unwrap()
            .iter()
            .any(|f| f.path == "findings.json")
    );
    // No further chaining, and the context dir is gone.
    assert_eq!(hx.verify_runs().await.len(), 1);
    assert!(!hx.run_dir(vid).exists());

    let found = hx.db.list_findings(&key(1)).await.unwrap();
    assert!(found.iter().all(|f| {
        f.verify_note
            .as_deref()
            .is_some_and(|n| n.starts_with("fake evidence for finding"))
    }));
    let verdicts: Vec<Option<Verdict>> = found.iter().map(|f| f.verified).collect();
    assert_eq!(
        verdicts,
        vec![
            Some(Verdict::Valid),
            Some(Verdict::Invalid),
            Some(Verdict::Unsure)
        ]
    );
    // Evidence stays in the job log only.
    let detail = hx.ai.job_detail(vid).await.unwrap().unwrap();
    assert!(detail.log.iter().any(|l| l.contains("fake evidence")));
    assert!(
        hx.events()
            .iter()
            .any(|e| matches!(e, ServerEvent::AiFindings { pr_key } if *pr_key == key(1)))
    );
}

#[tokio::test]
async fn verify_off_or_no_findings_queues_nothing() {
    // Switched off: the harness default.
    let hx = Hx::new("findings", "findings").await;
    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(id, RunState::Done).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(hx.verify_runs().await.is_empty());
    drop(hx);

    // On, but the review stored no finding.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("none.json");
    std::fs::write(
        &file,
        json!({ "summary": "none", "concerns": [], "findings": [] }).to_string(),
    )
    .unwrap();
    let hx = Hx::with(
        "findings",
        "findings",
        Opts {
            findings_file: Some(file),
            verify: true,
            ..Opts::default()
        },
    )
    .await;
    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(id, RunState::Done).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(hx.verify_runs().await.is_empty());
}

#[tokio::test]
async fn verify_ignores_unknown_ids_and_keeps_missing_null() {
    use prr_core::ai::Verdict;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("verify.json");
    std::fs::write(
        &file,
        json!({ "results": [
            { "id": 1, "verdict": "invalid", "evidence": "a" },
            { "id": 9999, "verdict": "valid", "evidence": "b" },
        ] })
        .to_string(),
    )
    .unwrap();
    let hx = Hx::with(
        "findings",
        "findings",
        Opts {
            verify_file: Some(file),
            verify: true,
            ..Opts::default()
        },
    )
    .await;
    let review = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(review, RunState::Done).await;
    let vid = hx.wait_verify_run().await;
    hx.wait_state(vid, RunState::Done).await;
    let found = hx.db.list_findings(&key(1)).await.unwrap();
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].verified, Some(Verdict::Invalid));
    assert_eq!(found[1].verified, None);
    assert_eq!(found[2].verified, None);
    assert_eq!(hx.db.get_finding(9999).await.unwrap(), None);
    let detail = hx.ai.job_detail(vid).await.unwrap().unwrap();
    assert!(
        detail
            .log
            .iter()
            .any(|l| l.contains("unknown finding 9999"))
    );
}

#[tokio::test]
async fn verify_invalid_output_resumes_once() {
    use prr_core::ai::Verdict;
    let hx = Hx::with("invalid-then-fixed", "invalid-twice", verify_on()).await;
    let review = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(review, RunState::Done).await;
    let vid = hx.wait_verify_run().await;
    hx.wait_state(vid, RunState::Done).await;
    // Two review invocations, two verify invocations (the second resumes the session).
    let rec = hx.records("claude");
    let runs: Vec<&Value> = rec
        .iter()
        .filter(|r| r["stdin"].as_str().is_some_and(|s| !s.is_empty()))
        .collect();
    assert_eq!(runs.len(), 4);
    assert!(
        runs[3]["stdin"]
            .as_str()
            .unwrap()
            .contains("did not match the schema")
    );
    let found = hx.db.list_findings(&key(1)).await.unwrap();
    assert_eq!(found[0].verified, Some(Verdict::Valid));
}

#[tokio::test]
async fn verify_retry_keeps_its_kind() {
    let hx = Hx::with("findings", "findings", verify_on()).await;
    let review = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(review, RunState::Done).await;
    let vid = hx.wait_verify_run().await;
    hx.wait_state(vid, RunState::Done).await;
    // A finished verify run cannot be retried; a cancelled one can.
    assert!(hx.ai.retry(vid).await.is_err());
    hx.ai.pause(None);
    let again = {
        // A queued verify run (paused queue) is cancelled, then retried as a verify run.
        let id = hx
            .db
            .insert_run(prr_core::ai::NewRun {
                pr_key: key(1),
                head_sha: head(1),
                engine: EngineId::ClaudeCode,
                model: None,
                kind: RunKind::Verify,
                priority: 1,
                chat_session_id: None,
                retry_of: None,
                handed_over_from: None,
                now: Timestamp::now(),
            })
            .await
            .unwrap()
            .id;
        hx.db
            .set_run_cancelled(id, Some(ErrorKind::Cancelled), None, Timestamp::now())
            .await
            .unwrap();
        hx.ai.retry(id).await.unwrap()
    };
    assert_eq!(again.kind, RunKind::Verify);
    hx.ai.resume(None);
    hx.wait_state(again.id, RunState::Done).await;
}

#[tokio::test]
async fn verify_reads_the_review_that_queued_it() {
    let hx = Hx::with("findings", "findings", verify_on()).await;
    hx.settings(|a| a.max_concurrent = 1).await;
    // The gate holds the review `Running`, so the first engine probe cannot outlast it.
    hx.close_review_gate();
    let a = hx.start(1, EngineId::ClaudeCode, Origin::List).await;
    hx.wait_running(EngineId::ClaudeCode, 1).await;
    // The running review finishes, but its chained verify run stays queued.
    hx.ai.pause(None);
    hx.open_review_gate();
    hx.wait_state(a, RunState::Done).await;
    let va = hx.wait_verify_run().await;
    // A second review at the same head, ranked above the verify run.
    let r = hx
        .ai
        .start_reviews(
            vec![key(1)],
            EngineId::ClaudeCode,
            None,
            Origin::Pr,
            vec![key(1)],
        )
        .await
        .unwrap();
    let b = r.queued[0].id;
    hx.ai.resume(None);
    hx.wait_state(b, RunState::Done).await;
    hx.wait_state(va, RunState::Done).await;

    let all = hx.db.list_findings(&key(1)).await.unwrap();
    let ids = |run: i64| -> Vec<i64> {
        all.iter()
            .filter(|f| f.run_id == run)
            .map(|f| f.id)
            .collect()
    };
    let (of_a, of_b) = (ids(a), ids(b));
    assert!(!of_a.is_empty() && !of_b.is_empty());
    let log = hx.ai.job_detail(va).await.unwrap().unwrap().log;
    for id in of_a {
        assert!(log.iter().any(|l| l.starts_with(&format!("finding {id}:"))));
    }
    for id in of_b {
        assert!(!log.iter().any(|l| l.starts_with(&format!("finding {id}:"))));
    }
}

#[tokio::test]
async fn duplicate_verify_retry_and_draft_text_are_refused() {
    let hx = Hx::new("findings", "findings").await;
    hx.ai.pause(None);
    let new_verify = || prr_core::ai::NewRun {
        pr_key: key(1),
        head_sha: head(1),
        engine: EngineId::ClaudeCode,
        model: None,
        kind: RunKind::Verify,
        priority: 1,
        chat_session_id: None,
        retry_of: None,
        handed_over_from: None,
        now: Timestamp::now(),
    };
    let old = hx.db.insert_run(new_verify()).await.unwrap().id;
    hx.db
        .set_run_cancelled(old, Some(ErrorKind::Cancelled), None, Timestamp::now())
        .await
        .unwrap();
    let again = hx.ai.retry(old).await.unwrap();
    assert_eq!(again.kind, RunKind::Verify);
    // The retry is queued: a second retry of the same run is refused.
    assert!(matches!(hx.ai.retry(old).await, Err(AiError::Invalid(_))));

    hx.ai.start_draft_text(&key(1), "approve").await.unwrap();
    assert!(matches!(
        hx.ai.start_draft_text(&key(1), "approve").await,
        Err(AiError::Invalid(_))
    ));
    // Still paused: the queued runs are cancelled before they can start and fail.
    hx.cancel_all().await;
}

#[tokio::test]
async fn concurrent_duplicate_starts_create_one_run() {
    let hx = Hx::new("findings", "findings").await;
    hx.ai.pause(None);
    let k = key(1);
    let (a, b) = tokio::join!(
        hx.ai.start_draft_text(&k, "approve"),
        hx.ai.start_draft_text(&k, "approve")
    );
    assert_eq!(a.is_ok() as u8 + b.is_ok() as u8, 1);
    assert!(matches!(
        a.as_ref().err().or(b.as_ref().err()),
        Some(AiError::Invalid(_))
    ));
    let drafts = hx
        .db
        .list_runs(Default::default(), 50, 0)
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.kind == RunKind::DraftText)
        .count();
    assert_eq!(drafts, 1);

    // Two concurrent retries of the same verify run: one new run, one refusal.
    let old = hx
        .db
        .insert_run(prr_core::ai::NewRun {
            pr_key: key(2),
            head_sha: head(2),
            engine: EngineId::ClaudeCode,
            model: None,
            kind: RunKind::Verify,
            priority: 1,
            chat_session_id: None,
            retry_of: None,
            handed_over_from: None,
            now: Timestamp::now(),
        })
        .await
        .unwrap()
        .id;
    hx.db
        .set_run_cancelled(old, Some(ErrorKind::Cancelled), None, Timestamp::now())
        .await
        .unwrap();
    let (a, b) = tokio::join!(hx.ai.retry(old), hx.ai.retry(old));
    assert_eq!(a.is_ok() as u8 + b.is_ok() as u8, 1);
    assert!(matches!(
        a.as_ref().err().or(b.as_ref().err()),
        Some(AiError::Invalid(_))
    ));
    hx.cancel_all().await;
}

#[tokio::test]
async fn verify_sources_are_dropped_at_a_final_state() {
    // done
    let hx = Hx::with("findings", "findings", verify_on()).await;
    let review = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(review, RunState::Done).await;
    let vid = hx.wait_verify_run().await;
    hx.wait_state(vid, RunState::Done).await;
    assert_eq!(hx.ai.verify_source_count(), 0);
}

#[tokio::test]
async fn verify_source_is_kept_when_the_run_is_cancelled() {
    let hx = Hx::with("findings", "findings", verify_on()).await;
    // The review finishes, and its chained verify run is held in flight by the gate.
    hx.close_verify_gate();
    let review = hx.start(1, EngineId::ClaudeCode, Origin::List).await;
    hx.wait_state(review, RunState::Done).await;
    let vid = hx.wait_verify_run().await;
    // The row is visible a moment before its source is remembered.
    for _ in 0..100 {
        if hx.ai.verify_source_count() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(hx.ai.verify_source_count(), 1);
    // The gate keeps it queued or running, so the cancel always lands: the source is kept.
    hx.ai.cancel(vid).await.unwrap();
    hx.wait_state(vid, RunState::Cancelled).await;
    hx.open_verify_gate();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(hx.ai.verify_source_count(), 1);
    hx.cancel_all().await;
}

#[tokio::test]
async fn retry_of_a_cancelled_verify_checks_the_review_that_queued_it() {
    use prr_core::ai::Verdict;
    let hx = Hx::with("findings", "findings", verify_on()).await;
    // R1 finishes, its chained verify run is held in flight by the gate and is cancelled.
    hx.close_verify_gate();
    let r1 = hx.start(1, EngineId::ClaudeCode, Origin::List).await;
    hx.wait_state(r1, RunState::Done).await;
    let v1 = hx.wait_verify_run().await;
    hx.ai.cancel(v1).await.unwrap();
    hx.wait_state(v1, RunState::Cancelled).await;

    // R2 at the same head is newer. No more chained verify runs.
    hx.settings(|a| a.verify = false).await;
    hx.open_verify_gate();
    let r2 = hx
        .ai
        .start_reviews(
            vec![key(1)],
            EngineId::ClaudeCode,
            None,
            Origin::Pr,
            vec![key(1)],
        )
        .await
        .unwrap()
        .queued[0]
        .id;
    hx.wait_state(r2, RunState::Done).await;
    assert_eq!(hx.verify_runs().await.len(), 1);

    // The retry verifies R1's findings, not the newest review's.
    let retried = hx.ai.retry(v1).await.unwrap();
    hx.wait_state(retried.id, RunState::Done).await;
    let found = hx.db.list_findings(&key(1)).await.unwrap();
    let of = |run: i64| -> Vec<_> { found.iter().filter(|f| f.run_id == run).collect() };
    assert!(!of(r1).is_empty() && !of(r2).is_empty());
    assert!(of(r1).iter().any(|f| f.verified == Some(Verdict::Valid)));
    assert!(of(r2).iter().all(|f| f.verified.is_none()));
    // The retried run is done: nothing is remembered any more.
    assert_eq!(hx.ai.verify_source_count(), 0);
    hx.cancel_all().await;
}

#[tokio::test]
async fn verify_source_is_kept_when_the_run_fails() {
    // The verify output never matches the schema, so the verify run fails.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("verify.json");
    std::fs::write(&file, json!({ "nope": 1 }).to_string()).unwrap();
    let hx = Hx::with(
        "findings",
        "findings",
        Opts {
            verify_file: Some(file),
            verify: true,
            ..Opts::default()
        },
    )
    .await;
    let review = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(review, RunState::Done).await;
    let vid = hx.wait_verify_run().await;
    hx.wait_state(vid, RunState::Failed).await;
    // Kept for a retry.
    assert_eq!(hx.ai.verify_source_count(), 1);
}

// ---- draft text (M6) ----

#[tokio::test]
async fn draft_text_stores_the_summary_on_the_run() {
    use prr_core::write::{DraftOrigin, DraftSubject, NewDraft};
    let hx = Hx::new("findings", "findings").await;
    hx.db
        .insert_draft(NewDraft {
            pr_key: key(1),
            subject: DraftSubject::Line,
            path: "src/lib.rs".into(),
            side: None,
            line: Some(3),
            start_line: None,
            start_side: None,
            body: "please rename this".into(),
            origin: DraftOrigin::Human,
            finding_id: None,
            head_sha: head(1),
            now: Timestamp::now(),
        })
        .await
        .unwrap();
    let run = hx
        .ai
        .start_draft_text(&key(1), "requestChanges")
        .await
        .unwrap();
    assert_eq!(run.kind, RunKind::DraftText);
    assert_eq!(run.priority, Origin::Pr.priority());
    assert_eq!(run.engine, EngineId::ClaudeCode);
    hx.wait_state(run.id, RunState::Done).await;

    let done = hx.db.get_run(run.id).await.unwrap().unwrap();
    assert_eq!(
        done.summary.as_deref(),
        Some("Fake summary: 1 comment(s), 0 accepted finding(s).")
    );
    let files: Vec<String> = done
        .context_files
        .unwrap()
        .into_iter()
        .map(|f| f.path)
        .collect();
    assert_eq!(files, ["pr/meta.json", "drafts.json"]);
    // The context dir is gone, no verify run follows, and the prompt carries the verdict.
    assert!(!hx.run_dir(run.id).exists());
    assert!(hx.verify_runs().await.is_empty());
    let rec = hx.records("claude");
    let stdin = rec[rec.len() - 1]["stdin"].as_str().unwrap();
    assert!(stdin.contains("verdict is `requestChanges`"));
    // Not a review: it does not count as one, and it cannot be retried.
    assert!(
        hx.db
            .latest_done_review(&key(1), &head(1))
            .await
            .unwrap()
            .is_none()
    );
    assert!(hx.ai.retry(run.id).await.is_err());
}

// ---- cluster summary (M7) ----

/// A cluster of the given PR numbers with cached summaries (what sync leaves behind).
async fn seed_cluster(hx: &Hx, nums: &[u32]) -> i64 {
    use prr_core::cluster::{ClusterCandidate, ClusterKind};
    use prr_core::db::{NewAccount, PrCacheRow};
    let account = hx
        .db
        .insert_account(NewAccount {
            forge: "github".into(),
            host: "github.com".into(),
            login: "me".into(),
            user_id: "1".into(),
            token_kind: "classic".into(),
            keychain_ref: "github-token".into(),
            created_at: Timestamp::now(),
        })
        .await
        .unwrap();
    let mut rows = Vec::new();
    for n in nums {
        let s = FakeLoader.load(&key(*n)).await.unwrap().detail.summary;
        rows.push(PrCacheRow {
            pr_key: key(*n),
            account_id: account,
            head_sha: head(*n),
            summary_json: serde_json::to_string(&s).unwrap(),
            sections_json: "[]".into(),
            fetched_at: Timestamp::now(),
        });
    }
    hx.db.upsert_pr_cache(rows).await.unwrap();
    let mut members: Vec<String> = nums.iter().map(|n| key(*n)).collect();
    members.sort();
    hx.db
        .recompute_clusters(
            vec![ClusterCandidate {
                kind: ClusterKind::SameTitle,
                signature: "same_title:pr".into(),
                title: "PR *".into(),
                members,
            }],
            Timestamp::now(),
        )
        .await
        .unwrap()[0]
}

#[tokio::test]
async fn cluster_summary_stores_and_parses_the_output() {
    let hx = Hx::new("findings", "findings").await;
    let cid = seed_cluster(&hx, &[1, 2]).await;
    assert!(hx.ai.cluster_summary(cid).await.unwrap().is_none());
    let run = hx.ai.start_cluster_summary(cid).await.unwrap();
    // The run row is the automatic representative's: same size, same age, smaller key.
    assert_eq!(run.kind, RunKind::ClusterSummary);
    assert_eq!(
        (run.pr_key.as_str(), run.head_sha.as_str()),
        (key(1).as_str(), "head-1")
    );
    assert_eq!(run.priority, Origin::Pr.priority());
    assert_eq!(
        hx.db
            .get_cluster(cid)
            .await
            .unwrap()
            .unwrap()
            .summary_run_id,
        Some(run.id)
    );
    hx.wait_state(run.id, RunState::Done).await;

    let view = hx.ai.cluster_summary(cid).await.unwrap().unwrap();
    assert_eq!(view.run.id, run.id);
    let out = view.output.unwrap();
    assert_eq!(out.summary, "Fake cluster summary: 2 member(s).");
    assert_eq!(out.differences.len(), 1);
    assert_eq!(out.differences[0].pr, "o/r#2");
    let files: Vec<String> = view
        .run
        .context_files
        .unwrap()
        .into_iter()
        .map(|f| f.path)
        .collect();
    assert!(files.contains(&"cluster.json".to_owned()));
    assert!(files.contains(&"pr/meta.json".to_owned()));
    assert!(files.contains(&"pr/diff.patch".to_owned()));
    assert!(!hx.run_dir(run.id).exists());
    let rec = hx.records("claude");
    let stdin = rec[rec.len() - 1]["stdin"].as_str().unwrap();
    assert!(stdin.contains("<<<PR_UNTRUSTED_DATA pull request"));
    // Not a review, and not retried like one.
    assert!(
        hx.db
            .latest_done_review(&key(1), &head(1))
            .await
            .unwrap()
            .is_none()
    );
    assert!(hx.ai.retry(run.id).await.is_err());
    assert!(matches!(
        hx.ai.start_cluster_summary(cid + 99).await,
        Err(AiError::NotFound(_))
    ));
}

#[tokio::test]
async fn cluster_summary_duplicate_refused_and_run_again_after_done() {
    let hx = Hx::new("findings", "findings").await;
    let cid = seed_cluster(&hx, &[1, 2]).await;
    hx.ai.pause(None);
    let (a, b) = tokio::join!(
        hx.ai.start_cluster_summary(cid),
        hx.ai.start_cluster_summary(cid)
    );
    assert_eq!(a.is_ok() as u8 + b.is_ok() as u8, 1);
    assert!(matches!(
        a.as_ref().err().or(b.as_ref().err()),
        Some(AiError::Invalid(_))
    ));
    let first = a.or(b).unwrap();
    assert!(matches!(
        hx.ai.start_cluster_summary(cid).await,
        Err(AiError::Invalid(_))
    ));
    hx.ai.resume(None);
    hx.wait_state(first.id, RunState::Done).await;

    let second = hx.ai.start_cluster_summary(cid).await.unwrap();
    assert_ne!(second.id, first.id);
    hx.wait_state(second.id, RunState::Done).await;
    let view = hx.ai.cluster_summary(cid).await.unwrap().unwrap();
    assert_eq!(view.run.id, second.id);
    assert!(view.output.is_some());
}

#[tokio::test]
async fn cluster_summary_override_file_and_empty_output() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("cluster.json");
    std::fs::write(
        &file,
        json!({
            "summary": "Bumps lodash.",
            "differences": [{ "pr": "o/r#2", "note": "also touches CI" }],
        })
        .to_string(),
    )
    .unwrap();
    let hx = Hx::with(
        "findings",
        "findings",
        Opts {
            cluster_file: Some(file.clone()),
            ..Opts::default()
        },
    )
    .await;
    let cid = seed_cluster(&hx, &[1, 2]).await;
    let run = hx.ai.start_cluster_summary(cid).await.unwrap();
    hx.wait_state(run.id, RunState::Done).await;
    let out = hx
        .ai
        .cluster_summary(cid)
        .await
        .unwrap()
        .unwrap()
        .output
        .unwrap();
    assert_eq!(out.summary, "Bumps lodash.");
    assert_eq!(out.differences[0].note, "also touches CI");

    std::fs::write(
        &file,
        json!({ "summary": "  ", "differences": [] }).to_string(),
    )
    .unwrap();
    let bad = hx.ai.start_cluster_summary(cid).await.unwrap();
    hx.wait_state(bad.id, RunState::Failed).await;
    let r = hx.db.get_run(bad.id).await.unwrap().unwrap();
    assert_eq!(r.error_kind, Some(ErrorKind::InvalidOutput));
    assert!(
        hx.ai
            .cluster_summary(cid)
            .await
            .unwrap()
            .unwrap()
            .output
            .is_none()
    );
}

#[tokio::test]
async fn cluster_summary_restart_cancels_and_is_never_auto_started() {
    let hx = Hx::new("findings", "findings").await;
    let cid = seed_cluster(&hx, &[1, 2]).await;
    // Clustering after a sync starts nothing.
    assert!(
        hx.db
            .list_runs(Default::default(), 10, 0)
            .await
            .unwrap()
            .is_empty()
    );
    for f in ["sync.rs", "bulk.rs", "clusters.rs", "inbox.rs", "pacer.rs"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(f);
        if let Ok(text) = std::fs::read_to_string(&path) {
            assert!(
                !text.contains("start_cluster_summary"),
                "{f} starts a summary"
            );
        }
    }

    let queued = hx
        .db
        .insert_run(prr_core::ai::NewRun {
            pr_key: key(1),
            head_sha: head(1),
            engine: EngineId::ClaudeCode,
            model: None,
            kind: RunKind::ClusterSummary,
            priority: 1,
            chat_session_id: None,
            retry_of: None,
            handed_over_from: None,
            now: Timestamp::now(),
        })
        .await
        .unwrap();
    hx.db
        .set_cluster_summary_run(cid, Some(queued.id))
        .await
        .unwrap();
    assert_eq!(hx.ai.start().await.unwrap(), 1);
    let r = hx.db.get_run(queued.id).await.unwrap().unwrap();
    assert_eq!(r.state, RunState::Cancelled);
    assert_eq!(r.error_kind, Some(ErrorKind::Restarted));
    hx.stays(queued.id, RunState::Cancelled).await;
    // Run again is allowed after the cancelled run.
    let again = hx.ai.start_cluster_summary(cid).await.unwrap();
    hx.wait_state(again.id, RunState::Done).await;
}

// ---- checkout mode (M8) ----

/// A manager with a sparse threshold of 0 and plenty of free disk.
fn test_worktrees(dir: &Path) -> prr_server::checkout::WorktreeManager {
    prr_server::checkout::WorktreeManager::new(dir.join("cache/prr/worktrees"))
        .with_git(prr_server::checkout::Git {
            allow_local_remotes: true,
            ..Default::default()
        })
        .with_free_space(Arc::new(|_| Ok(u64::MAX / 2)))
        .with_sparse_threshold(0)
}

/// Watches `o/r` with the given clone path.
async fn map_clone(db: &Db, path: &Path) {
    let account = db
        .insert_account(prr_core::db::NewAccount {
            forge: "github".into(),
            host: "github.com".into(),
            login: "me".into(),
            user_id: "1".into(),
            token_kind: "classic".into(),
            keychain_ref: "k".into(),
            created_at: Timestamp::now(),
        })
        .await
        .unwrap();
    db.replace_watched_repos(
        account,
        vec![prr_core::db::NewWatchedRepo {
            owner: "o".into(),
            repo: "r".into(),
            enabled: true,
        }],
    )
    .await
    .unwrap();
    let repo = db.list_watched_repos(account).await.unwrap().remove(0);
    db.set_checkout_path(repo.id, path.to_str()).await.unwrap();
}

#[tokio::test]
async fn checkout_run_reads_the_worktree_in_sparse_mode() {
    let wt_dir = tempfile::tempdir().unwrap();
    let wt = test_worktrees(wt_dir.path());
    let hx = Hx::with(
        "findings",
        "findings",
        Opts {
            worktrees: Some(wt.clone()),
            ..Opts::default()
        },
    )
    .await;
    let fx = common::fixture("o", "r", 1);
    *REAL_HEAD.lock().unwrap() = Some(fx.head.clone());
    map_clone(&hx.db, &fx.user).await;

    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(id, RunState::Done).await;

    let run = hx.db.get_run(id).await.unwrap().unwrap();
    assert_eq!(run.mode, prr_core::ai::RunMode::Checkout);
    let dir = wt.dir_of(&key(1)).expect("worktree exists after the run");
    let rec = hx.records("claude");
    let cwd = rec[0]["cwd"].as_str().unwrap();
    assert_eq!(
        std::fs::canonicalize(cwd).unwrap(),
        std::fs::canonicalize(&dir).unwrap()
    );
    // The sparse checkout holds the changed dir and the root files, not the others.
    assert_eq!(
        std::fs::read_to_string(dir.join("src/lib.rs")).unwrap(),
        "pr lib\n"
    );
    assert!(dir.join("README.md").is_file());
    assert!(!dir.join("other").exists());
    // The context lived under `.prr-context/<key>/` and is gone after the review.
    let left = std::fs::read_dir(dir.join(".prr-context"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert_eq!(left, 0);

    let detail = hx.ai.job_detail(id).await.unwrap().unwrap();
    assert!(
        detail
            .log
            .iter()
            .any(|l| l == "Checkout: preparing worktree"),
        "{:?}",
        detail.log
    );
    assert!(
        detail
            .log
            .iter()
            .any(|l| l.starts_with("Checkout ready (sparse: 1 dirs) at ")),
        "{:?}",
        detail.log
    );
    assert!(!detail.log.iter().any(|l| l.starts_with("API only")));
    let summary = hx.db.list_runs(Default::default(), 10, 0).await.unwrap();
    assert_eq!(
        prr_core::ai::AiJobSummary::from(&summary[0]).mode,
        prr_core::ai::RunMode::Checkout
    );
}

/// Decision 127 in checkout mode: the engine reads the worktree directly, so the changed files
/// there are masked too (the worktree is prr's own copy, never the user's clone).
#[tokio::test]
async fn checkout_run_masks_secrets_in_the_changed_worktree_files() {
    let wt_dir = tempfile::tempdir().unwrap();
    let wt = test_worktrees(wt_dir.path());
    let hx = Hx::with(
        "findings",
        "findings",
        Opts {
            worktrees: Some(wt.clone()),
            ..Opts::default()
        },
    )
    .await;
    let key_id = ["AK", "IA", "ABCDEFGHIJKLMNOP"].concat();
    let fx = common::fixture_with_lib("o", "r", 1, &format!("let k = \"{key_id}\";\n"));
    *REAL_HEAD.lock().unwrap() = Some(fx.head.clone());
    map_clone(&hx.db, &fx.user).await;

    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(id, RunState::Done).await;

    let dir = wt.dir_of(&key(1)).expect("worktree exists after the run");
    let lib = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
    assert!(!lib.contains(&key_id), "{lib}");
    assert!(lib.contains("[masked by prr: aws-access-key-id]"), "{lib}");
    // The user's own clone is untouched.
    let own = std::fs::read_to_string(fx.user.join("src/lib.rs")).unwrap_or_default();
    assert!(!own.contains("masked by prr"));
    let detail = hx.ai.job_detail(id).await.unwrap().unwrap();
    assert!(
        detail
            .log
            .iter()
            .any(|l| l == "1 secret(s) masked in the checkout"),
        "{:?}",
        detail.log
    );
}

#[tokio::test]
async fn checkout_failure_falls_back_to_api_only_and_the_run_succeeds() {
    let wt_dir = tempfile::tempdir().unwrap();
    let wt = test_worktrees(wt_dir.path());
    let hx = Hx::with(
        "findings",
        "findings",
        Opts {
            worktrees: Some(wt.clone()),
            ..Opts::default()
        },
    )
    .await;
    // A clone of another repo: no remote matches github.com/o/r.
    let fx = common::fixture("someone", "else", 1);
    *REAL_HEAD.lock().unwrap() = Some(fx.head.clone());
    map_clone(&hx.db, &fx.user).await;

    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(id, RunState::Done).await;

    let run = hx.db.get_run(id).await.unwrap().unwrap();
    assert_eq!(run.mode, prr_core::ai::RunMode::Api);
    assert!(!wt.exists(&key(1)));
    let detail = hx.ai.job_detail(id).await.unwrap().unwrap();
    let line = detail
        .log
        .iter()
        .find(|l| l.starts_with("API only: "))
        .unwrap_or_else(|| panic!("no API only line: {:?}", detail.log));
    assert!(line.contains("matches github.com/o/r"), "{line}");
    assert_eq!(
        wt.reason(&key(1)).as_deref(),
        line.strip_prefix("API only: ")
    );
    // Findings still arrived: the run is a normal API-only run.
    assert_eq!(hx.db.list_findings(&key(1)).await.unwrap().len(), 3);
    // The cwd is the run's own context dir, not a worktree.
    let rec = hx.records("claude");
    assert!(!rec[0]["cwd"].as_str().unwrap().contains("worktrees"));
}

#[tokio::test]
async fn checkout_off_or_unmapped_says_why_in_the_log() {
    let wt_dir = tempfile::tempdir().unwrap();
    let hx = Hx::with(
        "findings",
        "findings",
        Opts {
            worktrees: Some(test_worktrees(wt_dir.path())),
            ..Opts::default()
        },
    )
    .await;
    let id = hx.start(1, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(id, RunState::Done).await;
    let detail = hx.ai.job_detail(id).await.unwrap().unwrap();
    assert!(
        detail
            .log
            .iter()
            .any(|l| l == "API only: no local checkout set for o/r"),
        "{:?}",
        detail.log
    );

    Settings::set_checkout(
        &hx.db,
        &prr_core::settings::CheckoutSettings {
            enabled: false,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let id = hx.start(2, EngineId::ClaudeCode, Origin::Pr).await;
    hx.wait_state(id, RunState::Done).await;
    let detail = hx.ai.job_detail(id).await.unwrap().unwrap();
    assert!(
        detail
            .log
            .iter()
            .any(|l| l == "API only: Checkout mode is off"),
        "{:?}",
        detail.log
    );
}
