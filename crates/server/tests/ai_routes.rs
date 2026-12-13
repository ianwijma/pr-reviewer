//! M5 WP9: the AI HTTP routes against the fake CLIs and a fake forge adapter, through
//! the real router (`serve`). Build the fakes first: `cargo build -p prr-testkit`.
//!
//! The engines read `PRR_CLAUDE_BIN` / `PRR_CODEX_BIN` from the process env, so the
//! tests serialize on one lock. Fake secrets are built by string concatenation.

mod common;

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use prr_core::ai::EngineId;
use prr_core::db::{Db, NewAccount};
use prr_core::model::{
    Author, CiState, FileDiff, FileStatus, Forge, Mergeable, MyState, PrDetail, PrRef, PrState,
    PrSummary, RateBudget, ReviewDecision, Section, TokenTestResult, ViewedState,
};
use prr_core::secrets::{MemoryStore, SecretStore};
use prr_forge::{
    Caps, FileContent, ForgeAdapter, ForgeError, ForgeResult, InboxPage, InboxQuery, Viewer,
};
use prr_server::{Asset, AssetSource, ServerConfig, serve};
use reqwest::Client;
use serde_json::{Value, json};
use tokio::sync::{Mutex as AsyncMutex, MutexGuard};

static LOCK: AsyncMutex<()> = AsyncMutex::const_new(());

const SESSION: &str = "session-token-FAKE";
const KEY: &str = "github:github.com/o/r#1";
const CLAUDE_SESSION: &str = "11111111-1111-4111-8111-111111111111";

/// Built by concatenation so no scanner sees a token in this source.
fn fake_aws_key() -> String {
    ["AKIA", "IOSFODNN7EXAMPLE"].concat()
}

fn patch() -> String {
    format!(
        "@@ -10,3 +10,4 @@\n a\n-b\n+c\n+let k = \"{}\";\n d\n",
        fake_aws_key()
    )
}

// ---- fake forge ----

struct FakeAdapter {
    head: Arc<Mutex<String>>,
}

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
    async fn get_pr(&self, pr: &PrRef) -> ForgeResult<PrDetail> {
        let head = self.head.lock().unwrap().clone();
        Ok(detail(pr, &head))
    }
    async fn list_files(&self, _pr: &PrRef, _head: &str) -> ForgeResult<Vec<FileDiff>> {
        Ok(vec![FileDiff {
            path: "src/lib.rs".into(),
            old_path: None,
            status: FileStatus::Modified,
            additions: 2,
            deletions: 1,
            patch: Some(patch()),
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
        let text: String = (1..=250).map(|i| format!("line {i}\n")).collect();
        Ok(FileContent {
            path: path.into(),
            sha: sha.into(),
            text: Some(text),
            binary: false,
            too_large: false,
        })
    }
}

fn detail(pr_ref: &PrRef, head: &str) -> PrDetail {
    let now: Timestamp = "2026-12-01T10:00:00Z".parse().unwrap();
    let summary = PrSummary {
        pr_key: pr_ref.pr_key(),
        pr_ref: pr_ref.clone(),
        id: "1".into(),
        url: "https://github.com/o/r/pull/1".into(),
        repo: "o/r".into(),
        title: "PR 1".into(),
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
        head_sha: head.into(),
        base_sha: "base".into(),
        additions: 2,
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
    PrDetail {
        node_id: "1".into(),
        body: "A description.".into(),
        head_ref: "feature".into(),
        source_repo: None,
        base_ref: "main".into(),
        head_sha: head.into(),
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
    }
}

// ---- harness ----

struct NoAssets;
impl AssetSource for NoAssets {
    fn get(&self, _path: &str) -> Option<Asset> {
        None
    }
}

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

/// A shell wrapper that runs `real` with the scenario (and the recording) baked in.
fn wrapper(dir: &Path, name: &str, real: &Path, scenario: &str) {
    let env = format!(
        "PRR_FAKE_AI_SCENARIO='{scenario}' PRR_FAKE_AI_RECORD='{}'",
        dir.join(format!("{name}.jsonl")).display(),
    );
    let path = dir.join(name);
    std::fs::write(
        &path,
        format!("#!/bin/sh\n{env} exec '{}' \"$@\"\n", real.display()),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

struct Hx {
    addr: SocketAddr,
    c: Client,
    db: Db,
    head: Arc<Mutex<String>>,
    dir: tempfile::TempDir,
    _git: Option<common::GitFx>,
    /// The worktree manager of `new_checkout`.
    wt: Option<prr_server::checkout::WorktreeManager>,
    _guard: MutexGuard<'static, ()>,
}

fn enc(key: &str) -> String {
    key.replace(':', "%3A")
        .replace('/', "%2F")
        .replace('#', "%23")
}

fn pr(path: &str) -> String {
    format!("/api/prs/{}{path}", enc(KEY))
}

impl Hx {
    async fn new(claude: &str, codex: &str) -> Hx {
        Self::build(claude, codex, false).await
    }

    /// With checkout mode: `o/r` is mapped to a real clone, and the worktree root is reached through
    /// a symlink (the stored chat context dirs are canonical, the lease dirs are not).
    async fn new_checkout(claude: &str, codex: &str) -> Hx {
        Self::build(claude, codex, true).await
    }

    async fn build(claude: &str, codex: &str, checkout: bool) -> Hx {
        let guard = LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        wrapper(&bin, "claude", &fake_bin("fake-claude"), claude);
        wrapper(&bin, "codex", &fake_bin("fake-codex"), codex);
        // SAFETY: every test holds LOCK while it touches the env, and the engines
        // read it only from tasks this test started.
        unsafe {
            std::env::set_var("PRR_CLAUDE_BIN", bin.join("claude"));
            std::env::set_var("PRR_CODEX_BIN", bin.join("codex"));
        }
        let db = Db::open_in_memory().await.unwrap();
        {
            // The verify pass defaults on; these tests count runs, so they start with it off.
            let mut ai = prr_core::settings::Settings::load(&db).await.unwrap().ai;
            ai.verify = false;
            prr_core::settings::Settings::set_ai(&db, &ai)
                .await
                .unwrap();
        }
        let store = MemoryStore::new();
        store.set("github-token", "tok").unwrap();
        let account = db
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
        let git = checkout.then(|| common::fixture("o", "r", 1));
        let head = Arc::new(Mutex::new(
            git.as_ref()
                .map_or_else(|| "head-1".to_owned(), |g| g.head.clone()),
        ));
        let adapter: Arc<dyn ForgeAdapter> = Arc::new(FakeAdapter { head: head.clone() });
        let mut cfg = ServerConfig::new(
            0,
            SESSION.into(),
            Arc::new(NoAssets),
            prr_core::paths::Paths::new(dir.path()),
            db.clone(),
        );
        let mut wt = None;
        if let Some(g) = &git {
            std::fs::create_dir_all(dir.path().join("real")).unwrap();
            std::os::unix::fs::symlink(dir.path().join("real"), dir.path().join("link")).unwrap();
            let m = prr_server::checkout::WorktreeManager::new(dir.path().join("link/worktrees"))
                .with_git(prr_server::checkout::Git {
                    allow_local_remotes: true,
                    ..Default::default()
                })
                .with_free_space(Arc::new(|_| Ok(u64::MAX / 2)))
                .with_sparse_threshold(0);
            wt = Some(m.clone());
            cfg.worktrees = Some(m);
            let repo = db.list_watched_repos(account).await.unwrap().remove(0);
            db.set_checkout_path(repo.id, g.user.to_str())
                .await
                .unwrap();
        }
        cfg.secrets = Some(Box::new(store));
        cfg.adapters = Some(Arc::new(move |_forge, _secret| Ok(adapter.clone())));
        cfg.cache_dir = Some(dir.path().join("cache"));
        cfg.poll_interval = Duration::from_secs(3600);
        let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();
        Hx {
            addr,
            c: Client::new(),
            db,
            head,
            dir,
            _git: git,
            wt,
            _guard: guard,
        }
    }

    fn set_head(&self, sha: &str) {
        *self.head.lock().unwrap() = sha.to_owned();
    }

    fn req(&self, m: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.c
            .request(m, format!("http://{}{path}", self.addr))
            .header("cookie", format!("prr_session={SESSION}"))
    }

    async fn send(&self, rb: reqwest::RequestBuilder) -> (u16, Value) {
        let r = rb.send().await.unwrap();
        let status = r.status().as_u16();
        let text = r.text().await.unwrap();
        let v = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        (status, v)
    }

    async fn get(&self, path: &str) -> (u16, Value) {
        self.send(self.req(reqwest::Method::GET, path)).await
    }

    async fn post(&self, path: &str, body: &Value) -> (u16, Value) {
        self.send(self.req(reqwest::Method::POST, path).json(body))
            .await
    }

    async fn put(&self, path: &str, body: &Value) -> (u16, Value) {
        self.send(self.req(reqwest::Method::PUT, path).json(body))
            .await
    }

    async fn delete(&self, path: &str) -> (u16, Value) {
        self.send(self.req(reqwest::Method::DELETE, path)).await
    }

    /// Starts a review and waits until the job is done.
    async fn review(&self, engine: &str, rerun: bool) -> i64 {
        let (s, v) = self
            .post(
                "/api/ai/reviews",
                &json!({
                    "prKeys": [KEY], "engine": engine, "origin": "pr",
                    "rerun": if rerun { json!([KEY]) } else { json!([]) },
                }),
            )
            .await;
        assert_eq!(s, 200, "{v}");
        let id = v["queued"][0]["id"]
            .as_i64()
            .unwrap_or_else(|| panic!("{v}"));
        self.wait_done(id).await;
        id
    }

    async fn wait_done(&self, id: i64) {
        for _ in 0..400 {
            let (_, v) = self.get(&format!("/api/ai/jobs/{id}")).await;
            match v["run"]["state"].as_str() {
                Some("done") => return,
                Some("failed" | "cancelled") => panic!("job {id} ended: {v}"),
                _ => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
        panic!("job {id} never finished");
    }

    async fn findings(&self) -> Vec<Value> {
        let (s, v) = self.get(&pr("/findings")).await;
        assert_eq!(s, 200, "{v}");
        v.as_array().unwrap().clone()
    }

    async fn finding(&self, title: &str) -> Value {
        self.findings()
            .await
            .into_iter()
            .find(|f| f["title"] == title)
            .unwrap_or_else(|| panic!("no finding {title}"))
    }

    fn records(&self, engine: &str) -> Vec<Value> {
        let text =
            std::fs::read_to_string(self.dir.path().join("bin").join(format!("{engine}.jsonl")))
                .unwrap_or_default();
        text.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    /// Chat sessions of the PR.
    async fn chat(&self) -> Vec<Value> {
        let (s, v) = self.get(&pr("/chat")).await;
        assert_eq!(s, 200, "{v}");
        v["sessions"].as_array().unwrap().clone()
    }

    async fn session(&self, id: i64) -> Value {
        self.chat()
            .await
            .into_iter()
            .find(|s| s["session"]["id"] == id)
            .unwrap_or_else(|| panic!("no session {id}"))
    }

    /// Sends a turn and waits until the answer is stored (`n` messages in the session).
    async fn ask(&self, body: Value, n: usize) -> Value {
        let (s, sent) = self.post(&pr("/chat"), &body).await;
        assert_eq!(s, 200, "{sent}");
        let id = sent["session"]["id"].as_i64().unwrap();
        for _ in 0..400 {
            let session = self.session(id).await;
            if session["messages"].as_array().unwrap().len() >= n {
                return session;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("session {id} never had {n} messages");
    }

    fn runs_root(&self) -> PathBuf {
        self.dir.path().join("cache/prr/ai/runs")
    }
}

// ---- tests ----

#[tokio::test]
async fn write_routes_keep_the_guard() {
    let hx = Hx::new("ok", "ok").await;
    let url = format!("http://{}/api/ai/queue/pause", hx.addr);
    // No session cookie.
    let r = hx.c.post(&url).json(&json!({})).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 403);
    // A foreign Origin.
    let r =
        hx.c.post(&url)
            .header("cookie", format!("prr_session={SESSION}"))
            .header("origin", "http://evil.example")
            .json(&json!({}))
            .send()
            .await
            .unwrap();
    assert_eq!(r.status().as_u16(), 403);
    // A foreign Host.
    let r =
        hx.c.post(&url)
            .header("cookie", format!("prr_session={SESSION}"))
            .header("host", "evil.example")
            .json(&json!({}))
            .send()
            .await
            .unwrap();
    assert_eq!(r.status().as_u16(), 403);
    let (s, _) = hx.post("/api/ai/queue/pause", &json!({})).await;
    assert_eq!(s, 200);
    let (s, v) = hx.post("/api/ai/queue/resume", &json!({})).await;
    assert_eq!((s, &v["pausedAll"]), (200, &json!(false)));
}

#[tokio::test]
async fn engines_queue_and_settings() {
    let hx = Hx::new("ok", "ok").await;
    let (s, v) = hx.get("/api/ai/engines").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["engines"].as_array().unwrap().len(), 2);
    assert_eq!(v["engines"][0]["engine"], "claude-code");
    assert_eq!(v["engines"][0]["detect"]["installed"], true);
    assert_eq!(v["runsToday"], 0);
    let (s, v) = hx.post("/api/ai/engines/refresh", &json!({})).await;
    assert_eq!(s, 200, "{v}");

    // Pause one engine, then resume it.
    let (_, v) = hx
        .post("/api/ai/queue/pause", &json!({ "engine": "codex" }))
        .await;
    let paused: Vec<(&str, bool)> = v["engines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["engine"].as_str().unwrap(),
                e["paused"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(paused, [("claude-code", false), ("codex", true)]);
    let (_, v) = hx
        .post("/api/ai/queue/resume", &json!({ "engine": "codex" }))
        .await;
    assert_eq!(v["engines"][1]["paused"], false);

    // Settings: defaults, a round trip, and a PUT without `ai` leaves it alone.
    let (s, mut settings) = hx.get("/api/settings").await;
    assert_eq!(s, 200, "{settings}");
    assert_eq!(settings["ai"]["engine"], "claude-code");
    assert_eq!(settings["ai"]["maxConcurrent"], 2);
    assert_eq!(settings["ai"]["limits"]["reviewTurns"], 60);
    settings["ai"] = json!({
        "engine": "codex", "models": { "claudeCode": null, "codex": "gpt-6.2-mini" }, "maxConcurrent": 3,
        "handOver": true, "claudeStrictMcp": false, "verify": true,
        "limits": { "reviewTurns": 40, "reviewMinutes": 15, "chatTurns": 20, "chatMinutes": 5 },
        "rules": { "github:o/r": { "enabled": true, "path": ".prr/rules.md" } },
        "claude": { "binaryPath": null, "configDir": null },
        "codex": { "binaryPath": null, "configDir": null },
    });
    let (s, saved) = hx.put("/api/settings", &settings).await;
    assert_eq!(s, 200, "{saved}");
    assert_eq!(saved["ai"], settings["ai"]);
    let (_, again) = hx.get("/api/settings").await;
    assert_eq!(again["ai"], settings["ai"]);
    let mut without = again.clone();
    without.as_object_mut().unwrap().remove("ai");
    let (s, kept) = hx.put("/api/settings", &without).await;
    assert_eq!(s, 200);
    assert_eq!(kept["ai"], settings["ai"]);

    // A config folder that does not exist shows as an engine error right after saving
    // (the save rebuilds the engines); the status lists the binary in use.
    let (_, v) = hx.get("/api/ai/engines").await;
    assert!(v["engines"][0]["detect"]["binary"].is_string(), "{v}");
    assert_eq!(v["engines"][0]["detect"]["error"], Value::Null);
    assert!(v["engines"][0]["pathCandidates"].is_array());
    settings["ai"]["claude"]["configDir"] = json!("/nonexistent/prr-claude-cfg");
    let (s, _) = hx.put("/api/settings", &settings).await;
    assert_eq!(s, 200);
    let (_, v) = hx.get("/api/ai/engines").await;
    assert_eq!(
        v["engines"][0]["detect"]["error"], "Config folder not found",
        "{v}"
    );
    settings["ai"]["claude"]["configDir"] = Value::Null;
    let (s, _) = hx.put("/api/settings", &settings).await;
    assert_eq!(s, 200);
    let (_, v) = hx.get("/api/ai/engines").await;
    assert_eq!(v["engines"][0]["detect"]["error"], Value::Null, "{v}");

    settings["ai"]["maxConcurrent"] = json!(0);
    let (s, _) = hx.put("/api/settings", &settings).await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn findings_accept_dismiss_reopen_summary() {
    let hx = Hx::new("findings", "findings").await;
    let (s, v) = hx.get(&pr("/summary")).await;
    assert_eq!(
        (s, &v["summary"], &v["outdated"]),
        (200, &Value::Null, &json!(false))
    );
    let run = hx.review("claude-code", false).await;

    // Jobs list and detail.
    let (_, jobs) = hx.get("/api/ai/jobs?state=done").await;
    assert_eq!(jobs.as_array().unwrap().len(), 1);
    assert_eq!(jobs[0]["id"], run);
    let (_, detail) = hx.get(&format!("/api/ai/jobs/{run}")).await;
    assert_eq!(detail["run"]["engine"], "claude-code");
    assert!(detail["maskedSecrets"].as_i64().unwrap() >= 1);
    let (s, _) = hx.get("/api/ai/jobs/9999").await;
    assert_eq!(s, 404);

    // The list: three findings, none outdated, with the run's engine.
    let list = hx.findings().await;
    assert_eq!(list.len(), 3);
    assert!(
        list.iter()
            .all(|f| f["status"] == "open" && f["outdated"] == false)
    );
    assert!(list.iter().all(|f| f["runEngine"] == "claude-code"));
    let by_title = |t: &str| list.iter().find(|f| f["title"] == t).unwrap().clone();
    assert_eq!(by_title("Unchecked index")["inDiff"], true);
    assert_eq!(by_title("Caller ignores the new error")["inDiff"], false);
    assert_eq!(by_title("Module lacks documentation")["anchor"], "file");

    // Summary of the review.
    let (_, v) = hx.get(&pr("/summary")).await;
    assert!(v["summary"].as_str().unwrap().starts_with("Fake review"));
    assert_eq!(v["concerns"].as_array().unwrap().len(), 2);
    assert_eq!(v["concernFiles"][0][0], "src/lib.rs");
    assert_eq!(v["intent"]["verdict"], "matches");
    assert_eq!(v["outdated"], false);
    assert_eq!(v["run"]["id"], run);

    // Accept: a line draft with origin ai and the decision 134 body.
    let id = by_title("Unchecked index")["id"].as_i64().unwrap();
    let (s, v) = hx
        .post(&format!("/api/findings/{id}/accept"), &json!({}))
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["outdated"], false);
    assert_eq!(v["finding"]["status"], "accepted");
    let draft = &v["draft"];
    assert_eq!(draft["origin"], "ai");
    assert_eq!(draft["subject"], "line");
    assert_eq!(
        (
            draft["side"].as_str(),
            draft["line"].as_i64(),
            draft["startLine"].as_i64()
        ),
        (Some("right"), Some(12), Some(10))
    );
    assert_eq!(draft["headSha"], "head-1");
    assert_eq!(draft["findingId"], id.to_string());
    assert_eq!(
        draft["body"],
        "**Unchecked index**\n\nThe index is used before the length is checked.\n\n_correctness · high severity_"
    );
    assert_eq!(v["finding"]["draftId"], draft["id"]);
    let draft_id = draft["id"].as_i64().unwrap();
    // Accepting twice is a conflict.
    let (s, _) = hx
        .post(&format!("/api/findings/{id}/accept"), &json!({}))
        .await;
    assert_eq!(s, 409);

    // Deleting the draft sets the finding back to open.
    let (s, _) = hx.delete(&pr(&format!("/drafts/{draft_id}"))).await;
    assert_eq!(s, 204);
    let f = hx.finding("Unchecked index").await;
    assert_eq!(f["status"], "open");
    assert!(f.get("draftId").is_none_or(Value::is_null));

    // A file finding becomes a file draft, with an edited body.
    let file_id = by_title("Module lacks documentation")["id"]
        .as_i64()
        .unwrap();
    let (s, v) = hx
        .post(
            &format!("/api/findings/{file_id}/accept"),
            &json!({ "body": "my own words" }),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["draft"]["subject"], "file");
    assert_eq!(v["draft"]["body"], "my own words");
    assert!(v["draft"]["line"].is_null());

    // Dismiss: `other` needs a note.
    let (s, _) = hx
        .post(
            &format!("/api/findings/{id}/dismiss"),
            &json!({ "reason": "other" }),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = hx
        .post(
            &format!("/api/findings/{id}/dismiss"),
            &json!({ "reason": "other", "note": "  " }),
        )
        .await;
    assert_eq!(s, 400);
    let (s, v) = hx
        .post(
            &format!("/api/findings/{id}/dismiss"),
            &json!({ "reason": "other", "note": "fine here" }),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        (&v["status"], &v["dismissReason"], &v["dismissNote"]),
        (&json!("dismissed"), &json!("other"), &json!("fine here"))
    );
    let (s, _) = hx
        .post(
            &format!("/api/findings/{id}/dismiss"),
            &json!({ "reason": "duplicate" }),
        )
        .await;
    assert_eq!(s, 409);
    let (s, v) = hx
        .post(&format!("/api/findings/{id}/reopen"), &json!({}))
        .await;
    assert_eq!((s, &v["status"]), (200, &json!("open")));
    let (s, _) = hx
        .post(&format!("/api/findings/{id}/reopen"), &json!({}))
        .await;
    assert_eq!(s, 409);
    let (s, _) = hx
        .post(
            &format!("/api/findings/{id}/dismiss"),
            &json!({ "reason": "not-real" }),
        )
        .await;
    assert_eq!(s, 200);
    let (s, _) = hx.post("/api/findings/9999/reopen", &json!({})).await;
    assert_eq!(s, 404);

    // A new head makes everything outdated; accepting still works and says so.
    hx.set_head("head-2");
    assert!(hx.findings().await.iter().all(|f| f["outdated"] == true));
    let (_, v) = hx.get(&pr("/summary")).await;
    assert_eq!(v["outdated"], true);
    let other = by_title("Caller ignores the new error")["id"]
        .as_i64()
        .unwrap();
    let (s, v) = hx
        .post(&format!("/api/findings/{other}/accept"), &json!({}))
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["outdated"], true);
    assert_eq!(v["draft"]["headSha"], "head-2");
    assert_eq!(v["draft"]["origin"], "ai");
    // Not in the diff: a file draft (GitHub rejects line comments there) that keeps the lines in the body.
    assert_eq!(v["draft"]["subject"], "file");
    assert!(v["draft"]["line"].is_null());
    assert!(
        v["draft"]["body"]
            .as_str()
            .unwrap()
            .starts_with("Lines 200-201:\n\n**Caller ignores the new error**"),
        "{v}"
    );
}

#[tokio::test]
async fn secrets_route_never_returns_values() {
    let hx = Hx::new("ok", "ok").await;
    let (s, v) = hx.get(&pr("/secrets")).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        v,
        json!([{ "path": "src/lib.rs", "line": 12, "kind": "aws-access-key-id" }])
    );
    assert!(!v.to_string().contains(&fake_aws_key()));
    // A repository that is not connected is not found.
    let (s, _) = hx
        .get("/api/prs/github%3Agithub.com%2Fo%2Fother%231/secrets")
        .await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn chat_turns_resume_cost_switch_and_context_dir() {
    let hx = Hx::new("ok", "ok").await;
    // Turn 1: a new session, context built once.
    let s1 = hx
        .ask(
            json!({ "text": "what does this do?", "engine": "claude-code" }),
            2,
        )
        .await;
    let sid = s1["session"]["id"].as_i64().unwrap();
    let ctx = PathBuf::from(s1["session"]["contextDir"].as_str().unwrap());
    assert!(ctx.join("pr/diff.patch").is_file());
    assert!(
        std::fs::read_to_string(ctx.join("pr/meta.json"))
            .unwrap()
            .contains("head-1")
    );
    assert_eq!(s1["session"]["engineSessionId"], CLAUDE_SESSION);
    assert_eq!(s1["session"]["lastTotalCostUsd"], 0.01);
    assert_eq!(s1["session"]["headSha"], "head-1");
    let msgs = s1["messages"].as_array().unwrap();
    assert_eq!(
        (msgs[0]["role"].as_str(), msgs[1]["role"].as_str()),
        (Some("user"), Some("assistant"))
    );
    assert_eq!(msgs[1]["content"], "Fake answer from fake-claude.");
    assert!(!msgs[1]["tools"].as_array().unwrap().is_empty());

    // Turn 2: resumes the engine session, reuses the context, cost is the delta.
    let s2 = hx
        .ask(
            json!({ "sessionId": sid, "text": "and the tests?", "engine": "claude-code" }),
            4,
        )
        .await;
    assert_eq!(s2["session"]["contextDir"], s1["session"]["contextDir"]);
    let rec = hx.records("claude");
    let turns: Vec<&Value> = rec
        .iter()
        .filter(|r| r["stdin"].as_str().is_some_and(|s| !s.is_empty()))
        .collect();
    assert_eq!(turns.len(), 2);
    let argv: Vec<&str> = turns[1]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    assert!(argv.windows(2).any(|w| w == ["--resume", CLAUDE_SESSION]));
    assert_eq!(turns[1]["stdin"], "and the tests?");
    let (_, jobs) = hx.get(&format!("/api/ai/jobs?pr={}", enc(KEY))).await;
    let mut costs: Vec<f64> = jobs
        .as_array()
        .unwrap()
        .iter()
        .map(|j| j["usage"]["costUsd"].as_f64().unwrap())
        .collect();
    costs.sort_by(f64::total_cmp);
    // The fake reports a running total of 0.01 every turn: 0.01 first, no change after.
    assert!(
        (costs[0] - 0.0).abs() < 1e-9 && (costs[1] - 0.01).abs() < 1e-9,
        "{costs:?}"
    );

    // Switching the engine starts a new session; the old one stays readable.
    let s3 = hx
        .ask(
            json!({ "sessionId": sid, "text": "ask codex", "engine": "codex" }),
            2,
        )
        .await;
    let sid3 = s3["session"]["id"].as_i64().unwrap();
    assert_ne!(sid3, sid);
    assert_eq!(s3["session"]["engine"], "codex");
    assert_ne!(s3["session"]["contextDir"], s1["session"]["contextDir"]);
    assert_eq!(
        hx.session(sid).await["messages"].as_array().unwrap().len(),
        4
    );
    assert_eq!(hx.chat().await.len(), 2);

    // A new PR head rebuilds the context of the session on its next turn.
    hx.set_head("head-2");
    let s4 = hx
        .ask(
            json!({ "sessionId": sid, "text": "and now?", "engine": "claude-code" }),
            6,
        )
        .await;
    assert_eq!(s4["session"]["headSha"], "head-2");
    let ctx4 = PathBuf::from(s4["session"]["contextDir"].as_str().unwrap());
    assert!(
        std::fs::read_to_string(ctx4.join("pr/meta.json"))
            .unwrap()
            .contains("head-2")
    );

    // To draft: with a selection a line draft, without it the review summary.
    let answer = s4["messages"][5]["id"].as_i64().unwrap();
    let text = s4["messages"][5]["content"].as_str().unwrap().to_owned();
    let (s, v) = hx
        .post(
            &format!("/api/chat/messages/{answer}/draft"),
            &json!({ "selection": { "path": "src/lib.rs", "side": "right", "startLine": 10, "endLine": 12 } }),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let d = &v["draft"];
    assert_eq!(
        (
            d["origin"].as_str(),
            d["subject"].as_str(),
            d["line"].as_i64(),
            d["startLine"].as_i64()
        ),
        (Some("ai"), Some("line"), Some(12), Some(10))
    );
    assert_eq!(d["body"], text.as_str());
    assert!(d["findingId"].is_null());
    let (s, v) = hx
        .post(&format!("/api/chat/messages/{answer}/draft"), &json!({}))
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["reviewDraft"]["summary"], text.as_str());
    let (_, v) = hx
        .post(&format!("/api/chat/messages/{answer}/draft"), &json!({}))
        .await;
    assert_eq!(v["reviewDraft"]["summary"], format!("{text}\n\n{text}"));
    let (s, _) = hx.post("/api/chat/messages/99999/draft", &json!({})).await;
    assert_eq!(s, 404);

    // Clear: the session and its dir go, the runs stay.
    let runs_before = hx
        .db
        .list_runs(Default::default(), 100, 0)
        .await
        .unwrap()
        .len();
    let (s, _) = hx.delete(&format!("/api/chat/{sid}")).await;
    assert_eq!(s, 204);
    assert!(!ctx4.exists());
    assert_eq!(hx.chat().await.len(), 1);
    assert_eq!(
        hx.db
            .list_runs(Default::default(), 100, 0)
            .await
            .unwrap()
            .len(),
        runs_before
    );
    let (s, _) = hx.delete(&format!("/api/chat/{sid}")).await;
    assert_eq!(s, 404);
}

/// The recorded turns (calls with a prompt on stdin) of the fake `claude`.
fn claude_turns(hx: &Hx) -> Vec<Value> {
    hx.records("claude")
        .into_iter()
        .filter(|r| r["stdin"].as_str().is_some_and(|s| !s.is_empty()))
        .collect()
}

fn has_resume(turn: &Value) -> bool {
    let argv: Vec<&str> = turn["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    argv.windows(2).any(|w| w == ["--resume", CLAUDE_SESSION])
}

fn canon(p: &Value) -> PathBuf {
    std::fs::canonicalize(p.as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn chat_in_checkout_mode_reuses_its_context_through_a_symlinked_cache() {
    let hx = Hx::new_checkout("ok", "ok").await;
    let s1 = hx
        .ask(json!({ "text": "q1", "engine": "claude-code" }), 2)
        .await;
    let sid = s1["session"]["id"].as_i64().unwrap();
    let ctx = PathBuf::from(s1["session"]["contextDir"].as_str().unwrap());
    assert!(
        ctx.parent().unwrap().ends_with(".prr-context"),
        "context sits in the worktree: {ctx:?}"
    );
    std::fs::write(ctx.join("keep.txt"), "x").unwrap();

    hx.ask(
        json!({ "sessionId": sid, "text": "q2", "engine": "claude-code" }),
        4,
    )
    .await;
    // Not rebuilt: the file of the first turn is still there, and the engine session resumed.
    assert!(ctx.join("keep.txt").is_file(), "the context was rebuilt");
    let turns = claude_turns(&hx);
    assert_eq!(turns.len(), 2);
    assert!(has_resume(&turns[1]));
    assert_eq!(turns[1]["stdin"], "q2");
    assert_eq!(canon(&turns[0]["cwd"]), canon(&turns[1]["cwd"]));
}

#[tokio::test]
async fn chat_that_changes_mode_starts_a_new_engine_session_with_the_full_prompt() {
    let hx = Hx::new_checkout("ok", "ok").await;
    let s1 = hx
        .ask(json!({ "text": "q1", "engine": "claude-code" }), 2)
        .await;
    let sid = s1["session"]["id"].as_i64().unwrap();
    let turns = claude_turns(&hx);
    assert!(
        turns[0]["stdin"]
            .as_str()
            .unwrap()
            .contains(".prr-context/c"),
        "checkout prompt: {}",
        turns[0]["stdin"]
    );

    // Checkout is switched off: this turn runs API-only in another working dir.
    prr_core::settings::Settings::set_checkout(
        &hx.db,
        &prr_core::settings::CheckoutSettings {
            enabled: false,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let s2 = hx
        .ask(
            json!({ "sessionId": sid, "text": "q2", "engine": "claude-code" }),
            4,
        )
        .await;
    let turns = claude_turns(&hx);
    assert_eq!(turns.len(), 2);
    assert!(!has_resume(&turns[1]), "resume would use the wrong cwd");
    assert_ne!(canon(&turns[0]["cwd"]), canon(&turns[1]["cwd"]));
    let stdin = turns[1]["stdin"].as_str().unwrap();
    assert!(stdin.contains("continues in a new session"), "{stdin}");
    assert!(stdin.contains("q2"));
    assert!(
        !stdin.contains(".prr-context"),
        "API-only prompt has no checkout line: {stdin}"
    );
    assert!(
        !s2["session"]["contextDir"]
            .as_str()
            .unwrap()
            .contains(".prr-context")
    );
    // The job log says why.
    let (_, jobs) = hx.get(&format!("/api/ai/jobs?pr={}", enc(KEY))).await;
    let mut logged = false;
    for j in jobs.as_array().unwrap() {
        let (_, d) = hx
            .get(&format!("/api/ai/jobs/{}", j["id"].as_i64().unwrap()))
            .await;
        logged |= d["log"].as_array().is_some_and(|l| {
            l.iter().any(|x| {
                x.as_str()
                    .is_some_and(|s| s.starts_with("Chat: working directory changed"))
            })
        });
    }
    assert!(logged, "{jobs}");

    // Same mode again: the new engine session is resumed.
    hx.ask(
        json!({ "sessionId": sid, "text": "q3", "engine": "claude-code" }),
        6,
    )
    .await;
    let turns = claude_turns(&hx);
    assert!(has_resume(&turns[2]));
    assert_eq!(turns[2]["stdin"], "q3");
}

/// Sends a turn while the queue is paused, removes every worktree, then resumes the queue.
/// Returns once the turn's answer is stored (`n` messages).
async fn queued_turn_loses_its_worktree(hx: &Hx, sid: i64, text: &str, n: usize) {
    let (s, _) = hx.post("/api/ai/queue/pause", &json!({})).await;
    assert_eq!(s, 200);
    let (s, v) = hx
        .post(
            &pr("/chat"),
            &json!({ "sessionId": sid, "text": text, "engine": "claude-code" }),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let stats = hx.wt.as_ref().unwrap().clear_all().await;
    assert_eq!((stats.removed, stats.skipped_in_use), (1, 0));
    let (s, _) = hx.post("/api/ai/queue/resume", &json!({})).await;
    assert_eq!(s, 200);
    for _ in 0..400 {
        if hx.session(sid).await["messages"].as_array().unwrap().len() >= n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the turn never completed");
}

#[tokio::test]
async fn a_queued_turn_whose_worktree_vanished_prepares_its_context_again() {
    let hx = Hx::new_checkout("ok", "ok").await;
    let s1 = hx
        .ask(json!({ "text": "q1", "engine": "claude-code" }), 2)
        .await;
    let sid = s1["session"]["id"].as_i64().unwrap();

    // Removed while queued, checkout still on: a new worktree, same dir, the session resumes.
    queued_turn_loses_its_worktree(&hx, sid, "q2", 4).await;
    let turns = claude_turns(&hx);
    assert_eq!(turns.len(), 2);
    assert!(has_resume(&turns[1]));
    assert_eq!(turns[1]["stdin"], "q2");
    assert_eq!(canon(&turns[0]["cwd"]), canon(&turns[1]["cwd"]));
    assert!(hx.wt.as_ref().unwrap().exists(KEY));

    // Removed while queued and checkout now off: API-only, a fresh session with the full prompt.
    prr_core::settings::Settings::set_checkout(
        &hx.db,
        &prr_core::settings::CheckoutSettings {
            enabled: false,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    queued_turn_loses_its_worktree(&hx, sid, "q3", 6).await;
    let turns = claude_turns(&hx);
    assert_eq!(turns.len(), 3);
    assert!(!has_resume(&turns[2]));
    // (The worktree of turn 2 is gone again, so compare the recorded strings.)
    assert_ne!(turns[1]["cwd"], turns[2]["cwd"]);
    let stdin = turns[2]["stdin"].as_str().unwrap();
    assert!(stdin.contains("continues in a new session"), "{stdin}");
    assert!(stdin.contains("q3"));
    assert!(!stdin.contains(".prr-context"), "{stdin}");
}

#[tokio::test]
async fn a_failed_fresh_turn_does_not_bring_the_old_engine_session_back() {
    let hx = Hx::new_checkout("ok", "ok").await;
    let s1 = hx
        .ask(json!({ "text": "q1", "engine": "claude-code" }), 2)
        .await;
    let sid = s1["session"]["id"].as_i64().unwrap();

    // Checkout is switched off and the fresh turn crashes.
    prr_core::settings::Settings::set_checkout(
        &hx.db,
        &prr_core::settings::CheckoutSettings {
            enabled: false,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let scenario = hx.dir.path().join("scenario");
    std::fs::write(&scenario, "crash").unwrap();
    // SAFETY: the test holds LOCK; the fake reads it only in processes this test starts.
    unsafe { std::env::set_var("PRR_FAKE_AI_SCENARIO_FILE", &scenario) };
    let (s, v) = hx
        .post(
            &pr("/chat"),
            &json!({ "sessionId": sid, "text": "q2", "engine": "claude-code" }),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let mut failed = false;
    for _ in 0..400 {
        let (_, jobs) = hx.get(&format!("/api/ai/jobs?pr={}", enc(KEY))).await;
        failed = jobs
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["state"] == "failed");
        if failed {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    unsafe { std::env::remove_var("PRR_FAKE_AI_SCENARIO_FILE") };
    assert!(failed, "the crashing turn should fail");

    // The next turn starts a fresh engine session again: no resume, full prompt.
    hx.ask(
        json!({ "sessionId": sid, "text": "q3", "engine": "claude-code" }),
        // q1, a1, q2 (no answer), q3, a3.
        5,
    )
    .await;
    let turns = claude_turns(&hx);
    let last = turns.last().unwrap();
    assert!(!has_resume(last), "the old engine session was resumed");
    let stdin = last["stdin"].as_str().unwrap();
    assert!(stdin.contains("q3") && stdin.len() > "q3".len(), "{stdin}");
}

#[tokio::test]
async fn idle_chat_context_dirs_are_swept_after_seven_days() {
    let hx = Hx::new("ok", "ok").await;
    let root = hx.runs_root();
    let make = |n: i64| {
        let ctx = root.join(n.to_string()).join("ctx");
        std::fs::create_dir_all(&ctx).unwrap();
        ctx.canonicalize().unwrap()
    };
    let old = Timestamp::now() - jiff::SignedDuration::from_hours(8 * 24);
    let (stale, fresh) = (make(-901), make(-902));
    for (ctx, at) in [(&stale, old), (&fresh, Timestamp::now())] {
        let s = hx
            .db
            .create_chat_session(KEY, EngineId::ClaudeCode, None, "head-1", at)
            .await
            .unwrap();
        hx.db
            .set_chat_context_dir(s.id, Some(ctx.display().to_string()), "head-1", at)
            .await
            .unwrap();
    }
    let cutoff = Timestamp::now() - jiff::SignedDuration::from_hours(7 * 24);
    let n = prr_server::ai::chat::sweep_before(&hx.db, &root, cutoff).await;
    assert_eq!(n, 1);
    assert!(!stale.exists() && !stale.parent().unwrap().exists());
    assert!(fresh.exists());
    let sessions = hx.chat().await;
    assert_eq!(
        sessions
            .iter()
            .filter(|s| s["session"]["contextDir"].is_null())
            .count(),
        1
    );
}

#[tokio::test]
async fn chat_context_dir_of_a_running_turn_survives_a_new_head() {
    let hx = Hx::new("ok", "ok").await;
    let s1 = hx
        .ask(
            json!({ "text": "what does this do?", "engine": "claude-code" }),
            2,
        )
        .await;
    let sid = s1["session"]["id"].as_i64().unwrap();
    let ctx = PathBuf::from(s1["session"]["contextDir"].as_str().unwrap());
    // A turn of this session is still queued.
    let live = hx
        .db
        .insert_run(prr_core::ai::NewRun {
            pr_key: KEY.into(),
            head_sha: "head-1".into(),
            engine: EngineId::ClaudeCode,
            model: None,
            kind: prr_core::ai::RunKind::Chat,
            priority: 0,
            chat_session_id: Some(sid),
            retry_of: None,
            handed_over_from: None,
            now: Timestamp::now(),
        })
        .await
        .unwrap();
    hx.set_head("head-2");
    let (s, _) = hx.get(&format!("/api/prs/{}", enc(KEY))).await;
    assert_eq!(s, 200);
    assert!(ctx.is_dir(), "dir of a live turn must stay");
    assert!(!hx.session(sid).await["session"]["contextDir"].is_null());
    // Once the turn ended, the next refresh deletes it.
    hx.db
        .set_run_cancelled(live.id, None, None, Timestamp::now())
        .await
        .unwrap();
    let (s, _) = hx.get(&format!("/api/prs/{}", enc(KEY))).await;
    assert_eq!(s, 200);
    assert!(!ctx.exists());
    assert!(hx.session(sid).await["session"]["contextDir"].is_null());
}

#[tokio::test]
async fn chat_context_dir_is_deleted_when_the_pr_gets_a_new_head() {
    let hx = Hx::new("ok", "ok").await;
    let s1 = hx
        .ask(
            json!({ "text": "what does this do?", "engine": "claude-code" }),
            2,
        )
        .await;
    let sid = s1["session"]["id"].as_i64().unwrap();
    let ctx = PathBuf::from(s1["session"]["contextDir"].as_str().unwrap());
    assert!(ctx.is_dir());
    // The next PR refresh at another head removes the dir and the row's path, not the chat.
    hx.set_head("head-2");
    let (s, _) = hx.get(&format!("/api/prs/{}", enc(KEY))).await;
    assert_eq!(s, 200);
    assert!(!ctx.exists() && !ctx.parent().unwrap().exists());
    let s2 = hx.session(sid).await;
    assert!(s2["session"]["contextDir"].is_null());
    assert_eq!(s2["messages"].as_array().unwrap().len(), 2);
    // The next turn builds a context for the new head.
    let s3 = hx
        .ask(
            json!({ "sessionId": sid, "text": "and now?", "engine": "claude-code" }),
            4,
        )
        .await;
    let ctx3 = PathBuf::from(s3["session"]["contextDir"].as_str().unwrap());
    assert!(ctx3.join("pr/diff.patch").is_file());
    assert_eq!(s3["session"]["headSha"], "head-2");
}

#[tokio::test]
async fn rerun_at_the_same_head_hides_earlier_open_findings() {
    let hx = Hx::new("findings", "findings").await;
    hx.review("claude-code", false).await;
    let first = hx.findings().await;
    assert_eq!(first.len(), 3);
    let id_of = |t: &str| {
        first.iter().find(|f| f["title"] == t).unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let (s, _) = hx
        .post(
            &format!("/api/findings/{}/accept", id_of("Unchecked index")),
            &json!({}),
        )
        .await;
    assert_eq!(s, 200);
    let (s, _) = hx
        .post(
            &format!(
                "/api/findings/{}/dismiss",
                id_of("Module lacks documentation")
            ),
            &json!({ "reason": "duplicate" }),
        )
        .await;
    assert_eq!(s, 200);
    let run2 = hx.review("claude-code", true).await;
    let list = hx.findings().await;
    let old: Vec<_> = list.iter().filter(|f| f["runId"] != run2).collect();
    let new: Vec<_> = list.iter().filter(|f| f["runId"] == run2).collect();
    assert_eq!(new.len(), 3);
    // Of the first run only the accepted and the dismissed finding stay.
    let mut statuses: Vec<_> = old.iter().map(|f| f["status"].as_str().unwrap()).collect();
    statuses.sort_unstable();
    assert_eq!(statuses, ["accepted", "dismissed"]);
}

#[tokio::test]
async fn accepting_an_outdated_in_diff_finding_makes_a_file_draft() {
    let hx = Hx::new("findings", "findings").await;
    hx.review("claude-code", false).await;
    hx.set_head("head-2");
    let f = hx.finding("Unchecked index").await;
    assert_eq!(
        (f["outdated"].as_bool(), f["inDiff"].as_bool()),
        (Some(true), Some(true))
    );
    let (s, v) = hx
        .post(
            &format!("/api/findings/{}/accept", f["id"].as_i64().unwrap()),
            &json!({}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["outdated"], true);
    assert_eq!(v["draft"]["subject"], "file");
    assert!(v["draft"]["line"].is_null());
    assert!(
        v["draft"]["body"]
            .as_str()
            .unwrap()
            .starts_with("Lines 10-12:\n\n**Unchecked index**"),
        "{v}"
    );
}

#[tokio::test]
async fn schema_retry_end_to_end_for_both_engines() {
    let hx = Hx::new("invalid-then-fixed", "invalid-then-fixed").await;
    hx.review("claude-code", false).await;
    assert_eq!(hx.findings().await.len(), 3);
    hx.review("codex", true).await;
    // The rerun at the same head hides the first run's open findings (decision 135).
    assert_eq!(hx.findings().await.len(), 3);
    for engine in ["claude", "codex"] {
        let rec = hx.records(engine);
        let runs: Vec<&Value> = rec
            .iter()
            .filter(|r| r["stdin"].as_str().is_some_and(|s| !s.is_empty()))
            .collect();
        assert_eq!(runs.len(), 2, "{engine}");
        let second = runs[1]["stdin"].as_str().unwrap();
        assert!(
            second.contains("did not match the schema"),
            "{engine}: {second}"
        );
        let argv: Vec<&str> = runs[1]["argv"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        if engine == "claude" {
            assert!(argv.contains(&"--resume"));
        } else {
            assert_eq!(argv[..2], ["exec", "resume"]);
        }
    }
}

#[tokio::test]
async fn start_validates_and_skips() {
    let hx = Hx::new("findings", "findings").await;
    let (s, _) = hx
        .post(
            "/api/ai/reviews",
            &json!({ "prKeys": [], "engine": "claude-code", "origin": "pr" }),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = hx
        .post(
            "/api/ai/reviews",
            &json!({ "prKeys": ["nope"], "engine": "claude-code", "origin": "pr" }),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = hx
        .post(
            "/api/ai/reviews",
            &json!({ "prKeys": [KEY], "engine": "claude-code", "origin": "pr", "model": "--bad" }),
        )
        .await;
    assert_eq!(s, 400);
    hx.review("claude-code", false).await;
    let (s, v) = hx
        .post(
            "/api/ai/reviews",
            &json!({ "prKeys": [KEY], "engine": "claude-code", "origin": "list" }),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["skipped"][0]["reason"], "already-reviewed");
    // Cancel and retry of finished jobs: conflicts.
    let (s, _) = hx.post("/api/ai/jobs/1/cancel", &json!({})).await;
    assert_eq!(s, 409);
    let (s, _) = hx.post("/api/ai/jobs/1/retry", &json!({})).await;
    assert_eq!(s, 409);
}

#[tokio::test]
async fn draft_review_text_route_starts_a_run_with_the_summary() {
    let hx = Hx::new("findings", "findings").await;
    let path = pr("/review-draft/ai");
    // Bad verdict and bad key.
    let (s, _) = hx.post(&path, &json!({ "verdict": "ship-it" })).await;
    assert_eq!(s, 400);
    let (s, _) = hx
        .post(
            "/api/prs/nope/review-draft/ai",
            &json!({ "verdict": "comment" }),
        )
        .await;
    assert_eq!(s, 400);
    // No session cookie: refused like every write route.
    let r =
        hx.c.post(format!("http://{}{path}", hx.addr))
            .json(&json!({ "verdict": "comment" }))
            .send()
            .await
            .unwrap();
    assert_eq!(r.status().as_u16(), 403);

    let (s, v) = hx.post(&path, &json!({ "verdict": "approve" })).await;
    assert_eq!(s, 200, "{v}");
    let id = v["runId"].as_i64().unwrap();
    hx.wait_done(id).await;
    let (_, d) = hx.get(&format!("/api/ai/jobs/{id}")).await;
    assert_eq!(d["run"]["kind"], "draft-text");
    assert_eq!(
        d["run"]["summary"],
        "Fake summary: 0 comment(s), 0 accepted finding(s)."
    );
    // The review draft itself is untouched: the UI decides what to do with the text.
    let (_, rd) = hx.get(&pr("/review-draft")).await;
    assert_eq!(rd["summary"], "");
}

#[tokio::test]
async fn cluster_summary_route_starts_one_run_per_cluster() {
    use prr_core::cluster::{ClusterCandidate, ClusterKind};
    use prr_core::db::PrCacheRow;
    let hx = Hx::new("findings", "findings").await;
    let account = hx.db.list_accounts().await.unwrap()[0].id;
    let mut rows = Vec::new();
    for n in [1_u32, 2] {
        let pr_ref = PrRef {
            forge: Forge::Github,
            host: "github.com".into(),
            owner: "o".into(),
            repo: "r".into(),
            number: n,
        };
        let s = detail(&pr_ref, "head-1").summary;
        rows.push(PrCacheRow {
            pr_key: pr_ref.pr_key(),
            account_id: account,
            head_sha: "head-1".into(),
            summary_json: serde_json::to_string(&s).unwrap(),
            sections_json: "[]".into(),
            fetched_at: Timestamp::now(),
        });
    }
    hx.db.upsert_pr_cache(rows).await.unwrap();
    let cid = hx
        .db
        .recompute_clusters(
            vec![ClusterCandidate {
                kind: ClusterKind::SameTitle,
                signature: "same_title:pr".into(),
                title: "PR *".into(),
                members: vec![KEY.into(), "github:github.com/o/r#2".into()],
            }],
            Timestamp::now(),
        )
        .await
        .unwrap()[0];
    let path = format!("/api/clusters/{cid}/summary");

    // Unknown cluster; no session cookie.
    let (s, _) = hx.post("/api/clusters/9999/summary", &json!({})).await;
    assert_eq!(s, 404);
    let r =
        hx.c.post(format!("http://{}{path}", hx.addr))
            .json(&json!({}))
            .send()
            .await
            .unwrap();
    assert_eq!(r.status().as_u16(), 403);

    // A second start while the first is queued is refused.
    hx.post("/api/ai/queue/pause", &json!({})).await;
    let (s, v) = hx.post(&path, &json!({})).await;
    assert_eq!(s, 200, "{v}");
    let id = v["runId"].as_i64().unwrap();
    let (s, _) = hx.post(&path, &json!({})).await;
    assert_eq!(s, 409);
    hx.post("/api/ai/queue/resume", &json!({})).await;
    hx.wait_done(id).await;
    let (_, d) = hx.get(&format!("/api/ai/jobs/{id}")).await;
    assert_eq!(d["run"]["kind"], "cluster-summary");
    assert_eq!(d["run"]["prKey"], KEY);
    let out: Value = serde_json::from_str(d["run"]["summary"].as_str().unwrap()).unwrap();
    assert_eq!(out["summary"], "Fake cluster summary: 2 member(s).");

    // Run again after done.
    let (s, v) = hx.post(&path, &json!({})).await;
    assert_eq!(s, 200, "{v}");
    assert_ne!(v["runId"].as_i64().unwrap(), id);
    hx.wait_done(v["runId"].as_i64().unwrap()).await;
}
