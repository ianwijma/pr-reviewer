//! M7 bulk runs through the real server and a scripted forge adapter: the preview, the typed
//! confirm, the own write path (no drafts, no `submit_step`), pacing, rate limits, retry, restart
//! and the check of `unknown` steps, the one-run-at-a-time rule and the local bulk actions.
//!
//! The adapter is a stub (`World`): the inbox, the files and the PR detail are set by the test,
//! every write call is recorded, and a call can be made to fail or to hang.

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::Timestamp;
use prr_core::db::Db;
use prr_core::model::{
    Author, CiState, Comment, CommentKind, FileDiff, FileStatus, Forge, Mergeable, MyState,
    PrDetail, PrRef, PrState, PrSummary, RepoGroup, RepoOption, ReviewDecision, ReviewInfo,
    Reviewer, ReviewerState, Section, TokenKind, TokenTestResult, ViewedState,
};
use prr_core::risk::{Risk, RiskTier};
use prr_core::secrets::{MemoryStore, SecretResult, SecretStore, StoreKind};
use prr_core::write::{DraftOrigin, DraftSubject, NewDraft};
use prr_forge::{
    Caps, ForgeAdapter, ForgeError, ForgeResult, InboxPage, InboxQuery, NewComment, PostedComment,
    ReviewVerdict, SubmitOutcome, SubmitReviewInput, Viewer,
};
use prr_server::factory::AdapterFactory;
use prr_server::pacer::{GITHUB_GAP, Pacer, rate_wait};
use prr_server::{AppState, Asset, AssetSource, ServerConfig, serve};
use reqwest::Client;
use serde_json::{Value, json};

const SESSION: &str = "session-token-FAKE";
const REPO: &str = "ianwijma/prr-sandbox";
const BB_REPO: &str = "acme/widgets";
const BUMP: &str = "Bump lodash from 4.17.20 to 4.17.21";
const BB_BUMP: &str = "Bump axios from 1.6.0 to 1.7.0";
const BUMP_PATCH: &str = "@@ -1,1 +1,1 @@\n-\"lodash\": \"4.17.20\"\n+\"lodash\": \"4.17.21\"";
const FOOTER: &str = "Posted with prr";

struct NoAssets;
impl AssetSource for NoAssets {
    fn get(&self, _path: &str) -> Option<Asset> {
        None
    }
}

#[derive(Debug, Clone)]
struct SharedStore(Arc<MemoryStore>);

impl SecretStore for SharedStore {
    fn get(&self, key: &str) -> SecretResult<Option<String>> {
        self.0.get(key)
    }
    fn set(&self, key: &str, value: &str) -> SecretResult<()> {
        self.0.set(key, value)
    }
    fn delete(&self, key: &str) -> SecretResult<()> {
        self.0.delete(key)
    }
    fn kind(&self) -> StoreKind {
        StoreKind::Memory
    }
}

fn ts(s: &str) -> Timestamp {
    s.parse().unwrap()
}

fn gh_key(n: u32) -> String {
    format!("github:github.com/{REPO}#{n}")
}

fn bb_key(n: u32) -> String {
    format!("bitbucket:bitbucket.org/{BB_REPO}#{n}")
}

/// A dependabot bump PR with a green CI, created at a fixed time.
fn pr_on(forge: Forge, n: u32, title: &str) -> PrSummary {
    let (host, repo) = match forge {
        Forge::Github => ("github.com", REPO),
        Forge::Bitbucket => ("bitbucket.org", BB_REPO),
    };
    let (owner, name) = repo.split_once('/').unwrap();
    let r = PrRef {
        forge,
        host: host.into(),
        owner: owner.into(),
        repo: name.into(),
        number: n,
    };
    PrSummary {
        pr_key: r.pr_key(),
        pr_ref: r,
        id: format!("PR_{n}"),
        url: format!("https://{host}/{repo}/pull/{n}"),
        repo: repo.into(),
        title: title.into(),
        author: Author {
            login: "dependabot[bot]".into(),
            is_bot: true,
            avatar_url: None,
            display_name: None,
            id: None,
        },
        state: PrState::Open,
        draft: false,
        created_at: ts("2026-12-10T10:00:00Z"),
        updated_at: ts("2026-12-10T11:00:00Z"),
        head_sha: format!("head{n}"),
        base_sha: "base".into(),
        additions: 3,
        deletions: 1,
        files_count: 1,
        comments_count: 0,
        ci_state: CiState::Success,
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
        paths: Some(vec!["package.json".into()]),
        first_time_author: None,
        external_contributor: false,
        lockfile_lines: None,
        reviewed_head: None,
        reviewed_read_for: None,
        clusters: vec![],
    }
}

fn gh(n: u32) -> PrSummary {
    pr_on(Forge::Github, n, BUMP)
}

fn bb(n: u32) -> PrSummary {
    pr_on(Forge::Bitbucket, n, BB_BUMP)
}

fn viewed_bump() -> Vec<FileDiff> {
    vec![FileDiff {
        path: "package.json".into(),
        old_path: None,
        status: FileStatus::Modified,
        additions: 1,
        deletions: 1,
        patch: Some(BUMP_PATCH.into()),
        binary: false,
        truncated: false,
        noise: None,
        is_test: false,
        viewed: ViewedState::Viewed,
        blob_sha: None,
        lazy: false,
        too_large: false,
    }]
}

fn detail_of(pr: &PrSummary) -> PrDetail {
    PrDetail {
        summary: pr.clone(),
        node_id: pr.id.clone(),
        body: String::new(),
        head_ref: "feature".into(),
        source_repo: None,
        base_ref: "main".into(),
        head_sha: pr.head_sha.clone(),
        base_sha: pr.base_sha.clone(),
        mergeable: Mergeable::Unknown,
        merge_state: "clean".into(),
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
        url: pr.url.clone(),
        viewer: "octo".into(),
        can_dismiss: false,
        caps: Caps::default(),
        tasks: vec![],
        task_count: 0,
        local_tags: vec![],
        risk: Risk {
            score: 1,
            tier: RiskTier::Low,
            reasons: vec![],
            paths_known: true,
        },
    }
}

fn my_comment(id: &str, body: &str, created_at: Timestamp) -> Comment {
    Comment {
        id: id.into(),
        kind: CommentKind::Issue,
        author: Author {
            login: "octo".into(),
            is_bot: false,
            avatar_url: None,
            display_name: None,
            id: None,
        },
        body: body.into(),
        created_at,
        edited_at: None,
        is_mine: true,
        has_disclosure: true,
        url: format!("https://example.test/c/{id}"),
        parent_id: None,
    }
}

fn my_review(id: &str, state: ReviewerState, commit: &str, at: Timestamp) -> ReviewInfo {
    ReviewInfo {
        id: id.into(),
        author: "octo".into(),
        state,
        body: String::new(),
        submitted_at: Some(at),
        commit_oid: Some(commit.into()),
    }
}

/// One write call the stub forge received.
#[derive(Debug, Clone)]
struct Call {
    at: std::time::Instant,
    name: &'static str,
    key: String,
    body: String,
    commit: String,
    threads: usize,
}

/// What the stub forge answers and records.
#[derive(Default)]
struct World {
    prs: Mutex<Vec<PrSummary>>,
    files: Mutex<HashMap<String, Vec<FileDiff>>>,
    /// Live head per PR when it differs from the inbox row.
    heads: Mutex<HashMap<String, String>>,
    calls: Mutex<Vec<Call>>,
    /// Errors the next calls of a write return, by call name.
    fail: Mutex<HashMap<&'static str, VecDeque<ForgeError>>>,
    /// The write call with this name never answers.
    hang: Mutex<Option<&'static str>>,
    /// PR detail by key; without one `get_pr` answers offline.
    details: Mutex<HashMap<String, PrDetail>>,
}

impl World {
    fn calls_named(&self, name: &str) -> Vec<Call> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.name == name)
            .cloned()
            .collect()
    }

    fn fail_next(&self, name: &'static str, errors: Vec<ForgeError>) {
        self.fail.lock().unwrap().insert(name, errors.into());
    }
}

struct Fake {
    world: Arc<World>,
    forge: Forge,
}

impl Fake {
    /// Record the call, then hang, fail or succeed as scripted.
    async fn gate(
        &self,
        name: &'static str,
        pr: &PrRef,
        body: String,
        commit: String,
        threads: usize,
    ) -> ForgeResult<()> {
        self.world.calls.lock().unwrap().push(Call {
            at: std::time::Instant::now(),
            name,
            key: pr.pr_key(),
            body,
            commit,
            threads,
        });
        let hang = *self.world.hang.lock().unwrap() == Some(name);
        if hang {
            std::future::pending::<()>().await;
        }
        let scripted = self
            .world
            .fail
            .lock()
            .unwrap()
            .get_mut(name)
            .and_then(VecDeque::pop_front);
        scripted.map_or(Ok(()), Err)
    }
}

#[async_trait::async_trait]
impl ForgeAdapter for Fake {
    fn forge(&self) -> Forge {
        self.forge
    }
    fn caps(&self) -> Caps {
        Caps {
            viewed_files: true,
            ..Caps::default()
        }
    }
    async fn viewer(&self) -> ForgeResult<Viewer> {
        Ok(Viewer {
            login: "octo".into(),
            id: format!("viewer-{}", self.forge.as_str()),
            avatar_url: None,
        })
    }
    async fn test_token(&self) -> ForgeResult<TokenTestResult> {
        Ok(TokenTestResult {
            login: "octo".into(),
            token_kind: TokenKind::FineGrained,
            scopes_found: vec![],
            missing_scopes: vec![],
            optional_scopes: vec![],
            warnings: vec![],
            display_name: None,
            workspaces: vec![],
        })
    }
    async fn list_repos(&self) -> ForgeResult<Vec<RepoGroup>> {
        Ok(vec![RepoGroup {
            forge: self.forge,
            owner: "ianwijma".into(),
            repos: vec![RepoOption {
                owner: "ianwijma".into(),
                name: "prr-sandbox".into(),
                private: false,
                suggested: false,
            }],
        }])
    }
    async fn list_inbox(&self, _q: InboxQuery) -> ForgeResult<InboxPage> {
        let prs = self
            .world
            .prs
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.pr_ref.forge == self.forge)
            .cloned()
            .collect();
        Ok(InboxPage {
            prs,
            truncated: vec![],
            budget: None,
            warnings: vec![],
            failed_sections: vec![],
            failed_watched: vec![],
            kept_people: vec![],
        })
    }
    async fn get_pr(&self, pr: &PrRef) -> ForgeResult<PrDetail> {
        self.world
            .details
            .lock()
            .unwrap()
            .get(&pr.pr_key())
            .cloned()
            .ok_or(ForgeError::Offline)
    }
    async fn list_files(&self, pr: &PrRef, _head_sha: &str) -> ForgeResult<Vec<FileDiff>> {
        self.world
            .files
            .lock()
            .unwrap()
            .get(&pr.pr_key())
            .cloned()
            .ok_or(ForgeError::NotFound)
    }
    async fn compare(
        &self,
        _pr: &PrRef,
        _from_sha: &str,
        _to_sha: &str,
    ) -> ForgeResult<(Vec<FileDiff>, String)> {
        Err(ForgeError::Unsupported)
    }
    async fn set_viewed(
        &self,
        _pr: &PrRef,
        _pr_node_id: &str,
        _path: &str,
        _viewed: bool,
    ) -> ForgeResult<ViewedState> {
        Err(ForgeError::Unsupported)
    }
    fn budget(&self) -> Option<prr_core::model::RateBudget> {
        None
    }
    async fn head_sha(&self, pr: &PrRef) -> ForgeResult<String> {
        let key = pr.pr_key();
        if let Some(h) = self.world.heads.lock().unwrap().get(&key) {
            return Ok(h.clone());
        }
        self.world
            .prs
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.pr_key == key)
            .map(|p| p.head_sha.clone())
            .ok_or(ForgeError::NotFound)
    }
    async fn submit_review(
        &self,
        pr: &PrRef,
        _pr_node_id: &str,
        input: SubmitReviewInput,
    ) -> ForgeResult<SubmitOutcome> {
        self.gate(
            "submit_review",
            pr,
            input.body,
            input.commit_sha,
            input.threads.len(),
        )
        .await?;
        Ok(SubmitOutcome {
            review_url: Some(format!("https://example.test/{}/review", pr.number)),
        })
    }
    async fn set_verdict(&self, pr: &PrRef, _verdict: ReviewVerdict, _on: bool) -> ForgeResult<()> {
        self.gate("set_verdict", pr, String::new(), String::new(), 0)
            .await
    }
    async fn post_comment(
        &self,
        pr: &PrRef,
        _pr_node_id: &str,
        head_sha: &str,
        comment: NewComment,
    ) -> ForgeResult<PostedComment> {
        self.gate("post_comment", pr, comment.body, head_sha.to_owned(), 0)
            .await?;
        let n = self.world.calls_named("post_comment").len();
        Ok(PostedComment {
            id: format!("c{n}"),
            url: format!("https://example.test/{}/c{n}", pr.number),
        })
    }
}

struct Env {
    addr: SocketAddr,
    c: Client,
    world: Arc<World>,
    state: AppState,
    store: Arc<MemoryStore>,
    _dir: tempfile::TempDir,
}

/// Start a server on `db` with the stub forge. Starting a second one on the same database is a
/// restart: the start-up pass marks the runs of the first one `interrupted`.
async fn boot(db: Db, store: Arc<MemoryStore>, world: Arc<World>) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let paths = prr_core::paths::Paths::new(dir.path());
    let factory: AdapterFactory = {
        let world = world.clone();
        Arc::new(move |forge, _| {
            Ok(Arc::new(Fake {
                world: world.clone(),
                forge,
            }) as Arc<dyn ForgeAdapter>)
        })
    };
    let slot: Arc<Mutex<Option<AppState>>> = Arc::default();
    let mut cfg = ServerConfig::new(0, SESSION.into(), Arc::new(NoAssets), paths, db);
    cfg.secrets = Some(Box::new(SharedStore(store.clone())));
    cfg.adapters = Some(factory);
    cfg.poll_interval = Duration::from_secs(3600);
    cfg.init = Some({
        let slot = slot.clone();
        Box::new(move |st| *slot.lock().unwrap() = Some(st.clone()))
    });
    let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();
    let state = slot.lock().unwrap().clone().expect("init ran");
    Env {
        addr,
        c: Client::new(),
        world,
        state,
        store,
        _dir: dir,
    }
}

/// Start with these PRs in the inbox (and their files, all viewed) and connect the accounts.
async fn start(prs: Vec<PrSummary>) -> Env {
    let world = Arc::new(World::default());
    {
        let mut files = world.files.lock().unwrap();
        for p in &prs {
            files.insert(p.pr_key.clone(), viewed_bump());
        }
    }
    *world.prs.lock().unwrap() = prs.clone();
    let db = Db::open_in_memory().await.unwrap();
    let env = boot(db, Arc::new(MemoryStore::new()), world).await;
    let has = |f: Forge| prs.iter().any(|p| p.pr_ref.forge == f);
    if has(Forge::Github) {
        let (s, v) = env
            .post("/api/accounts/github", &json!({ "token": "ghp_FAKEbulk" }))
            .await;
        assert_eq!(s, 200, "{v}");
    }
    if has(Forge::Bitbucket) {
        let (s, v) = env
            .post(
                "/api/accounts/bitbucket",
                &json!({ "email": "me@example.com", "token": "ATBB-FAKEbulk" }),
            )
            .await;
        assert_eq!(s, 200, "{v}");
    }
    env.wait_inbox(prs.len(), None).await;
    env
}

impl Env {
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

    async fn wait_inbox(&self, n: usize, after: Option<&Value>) -> Value {
        for _ in 0..400 {
            let (s, v) = self.get("/api/inbox").await;
            assert_eq!(s, 200);
            let fresh = after.is_none_or(|a| &v["syncedAt"] != a) && !v["syncedAt"].is_null();
            if fresh && v["prs"].as_array().unwrap().len() == n {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("timed out waiting for an inbox of {n} PRs");
    }

    async fn resync(&self, n: usize) -> Value {
        let (_, before) = self.get("/api/inbox").await;
        let (s, _) = self.post("/api/sync", &json!({})).await;
        assert_eq!(s, 202);
        self.wait_inbox(n, Some(&before["syncedAt"])).await
    }

    /// Check the cluster `key` is in and set a sample size of 2, so its members are eligible.
    async fn ready(&self, key: &str) -> i64 {
        let (_, list) = self.get("/api/clusters").await;
        for c in list.as_array().unwrap() {
            let id = c["id"].as_i64().unwrap();
            let (_, d) = self.get(&format!("/api/clusters/{id}")).await;
            if d["members"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["prKey"] == key)
            {
                let (s, v) = self
                    .post(&format!("/api/clusters/{id}/check"), &json!({}))
                    .await;
                assert_eq!(s, 200, "{v}");
                let (s, v) = self
                    .put(&format!("/api/clusters/{id}"), &json!({ "sampleSize": 2 }))
                    .await;
                assert_eq!(s, 200, "{v}");
                return id;
            }
        }
        panic!("{key} is in no cluster");
    }

    async fn preview(&self, action: &str, keys: &[String], cluster: Option<i64>) -> Value {
        let (s, v) = self
            .post(
                "/api/bulk/preview",
                &json!({ "action": action, "prKeys": keys, "clusterId": cluster }),
            )
            .await;
        assert_eq!(s, 200, "{v}");
        v
    }

    /// Preview, then run the targets of the preview as the dialog does.
    async fn run(
        &self,
        action: &str,
        keys: &[String],
        cluster: Option<i64>,
        body: Option<&str>,
    ) -> (u16, Value) {
        let p = self.preview(action, keys, cluster).await;
        let targets: Vec<Value> = p["targets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| json!({ "prKey": t["prKey"], "headSha": t["headSha"] }))
            .collect();
        self.post(
            "/api/bulk/runs",
            &json!({ "action": action, "clusterId": cluster, "targets": targets, "body": body }),
        )
        .await
    }

    async fn run_ok(
        &self,
        action: &str,
        keys: &[String],
        cluster: Option<i64>,
        body: Option<&str>,
    ) -> i64 {
        let (s, v) = self.run(action, keys, cluster, body).await;
        assert_eq!(s, 202, "{v}");
        v["runId"].as_i64().unwrap()
    }

    async fn run_view(&self, id: i64) -> Value {
        let (s, v) = self.get(&format!("/api/bulk/runs/{id}")).await;
        assert_eq!(s, 200, "{v}");
        v
    }

    async fn wait_run(&self, id: i64) -> Value {
        for _ in 0..1200 {
            let v = self.run_view(id).await;
            if v["state"] != "running" {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("run {id} did not finish");
    }

    async fn wait_calls(&self, name: &str, n: usize) {
        for _ in 0..800 {
            if self.world.calls_named(name).len() >= n {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("timed out waiting for {n} {name} calls");
    }

    async fn retry(&self, id: i64) -> (u16, Value) {
        self.post(&format!("/api/bulk/runs/{id}/retry"), &json!({}))
            .await
    }

    async fn audit(&self, bulk_id: &str) -> Vec<Value> {
        let (s, v) = self
            .get(&format!("/api/audit?bulkId={bulk_id}&limit=200"))
            .await;
        assert_eq!(s, 200, "{v}");
        v["entries"].as_array().unwrap().clone()
    }
}

fn item<'a>(run: &'a Value, key: &str) -> &'a Value {
    run["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["prKey"] == key)
        .unwrap_or_else(|| panic!("{key} is not in the run"))
}

fn step<'a>(run: &'a Value, key: &str, kind: &str) -> &'a Value {
    item(run, key)["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == kind)
        .unwrap_or_else(|| panic!("{key} has no {kind} step"))
}

fn keys(ns: &[u32]) -> Vec<String> {
    ns.iter().map(|n| gh_key(*n)).collect()
}

/// Four bump PRs; #1 is the representative (smallest diff).
fn four() -> Vec<PrSummary> {
    let mut prs: Vec<PrSummary> = (1..=4).map(gh).collect();
    prs[0].additions = 1;
    prs
}

fn bb_three() -> Vec<PrSummary> {
    let mut prs: Vec<PrSummary> = (1..=3).map(bb).collect();
    prs[0].additions = 1;
    prs
}

// ---- pacing ----

#[tokio::test(start_paused = true)]
async fn pacer_keeps_the_github_gap_per_account_and_honours_back_off() {
    let p = Pacer::default();
    let t0 = tokio::time::Instant::now();
    p.wait(1, Forge::Github).await;
    assert_eq!(
        t0.elapsed(),
        Duration::ZERO,
        "the first write does not wait"
    );
    p.wait(1, Forge::Github).await;
    assert_eq!(t0.elapsed(), GITHUB_GAP);
    p.wait(1, Forge::Github).await;
    assert_eq!(t0.elapsed(), GITHUB_GAP * 2);
    // Another account has its own slots.
    p.wait(2, Forge::Github).await;
    assert_eq!(t0.elapsed(), GITHUB_GAP * 2);
    // A rate limit pushes the next write out further than the gap.
    p.back_off(1, Duration::from_secs(5));
    p.wait(1, Forge::Github).await;
    assert_eq!(t0.elapsed(), GITHUB_GAP * 2 + Duration::from_secs(5));
    // Bitbucket is sequential: no gap.
    let t1 = tokio::time::Instant::now();
    p.wait(3, Forge::Bitbucket).await;
    p.wait(3, Forge::Bitbucket).await;
    assert_eq!(t1.elapsed(), Duration::ZERO);
}

#[test]
fn rate_limit_answers_name_the_wait() {
    let secondary = |retry_after| ForgeError::SecondaryLimit {
        forge: Forge::Github,
        retry_after,
    };
    assert_eq!(
        rate_wait(&secondary(Some(Duration::from_secs(2)))),
        Some(Duration::from_secs(2))
    );
    assert_eq!(rate_wait(&secondary(None)), Some(Duration::from_secs(60)));
    let reset = Timestamp::now()
        .checked_add(jiff::SignedDuration::from_secs(30))
        .unwrap();
    let wait = rate_wait(&ForgeError::RateLimited {
        forge: Forge::Github,
        reset_at: Some(reset),
    })
    .unwrap();
    assert!((28..=31).contains(&wait.as_secs()), "{wait:?}");
    assert_eq!(
        rate_wait(&ForgeError::Http {
            status: 500,
            message: "boom".into()
        }),
        None
    );
}

// ---- local bulk ----

#[tokio::test]
async fn local_bulk_writes_local_audit_rows_and_a_finished_run() {
    let env = start(four()).await;
    let ks = keys(&[1, 2, 3]);

    let (s, run) = env
        .post("/api/bulk/local", &json!({ "prKeys": ks, "done": true }))
        .await;
    assert_eq!(s, 200, "{run}");
    assert_eq!(run["action"], "done");
    assert_eq!(run["state"], "finished");
    assert_eq!(run["items"].as_array().unwrap().len(), 3);
    let id = run["bulkId"].as_str().unwrap().to_owned();
    let rows = env.audit(&id).await;
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .all(|r| r["action"] == "local.done" && r["result"] == "ok")
    );
    let local = env.state.db.get_pr_local(&ks[0]).await.unwrap().unwrap();
    assert_eq!(local.done_until_sha.as_deref(), Some("head1"));

    let (s, run) = env
        .post(
            "/api/bulk/local",
            &json!({ "prKeys": ks, "snoozeUntil": "2030-01-01T00:00:00Z" }),
        )
        .await;
    assert_eq!(s, 200, "{run}");
    let rows = env.audit(run["bulkId"].as_str().unwrap()).await;
    assert!(rows.iter().all(|r| r["action"] == "local.snooze"));
    assert!(
        env.state
            .db
            .get_pr_local(&ks[1])
            .await
            .unwrap()
            .unwrap()
            .snoozed_until
            .is_some()
    );

    let (s, run) = env
        .post(
            "/api/bulk/local",
            &json!({ "prKeys": ks, "tags": { "add": ["bump", "ci"], "remove": [] } }),
        )
        .await;
    assert_eq!(s, 200, "{run}");
    let rows = env.audit(run["bulkId"].as_str().unwrap()).await;
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| r["action"] == "local.tag"));
    let (s, _) = env
        .post(
            "/api/bulk/local",
            &json!({ "prKeys": [ks[0]], "tags": { "add": [], "remove": ["CI"] } }),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(env.state.db.list_pr_tags(&ks[0]).await.unwrap(), ["bump"]);
    assert_eq!(
        env.state.db.list_pr_tags(&ks[1]).await.unwrap(),
        ["bump", "ci"]
    );

    // One kind of change at a time; unknown PRs and empty lists are refused before any write.
    let (s, _) = env
        .post(
            "/api/bulk/local",
            &json!({ "prKeys": ks, "done": true, "tags": { "add": ["x"] } }),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = env
        .post("/api/bulk/local", &json!({ "prKeys": [], "done": true }))
        .await;
    assert_eq!(s, 400);
    let (s, _) = env
        .post(
            "/api/bulk/local",
            &json!({ "prKeys": [gh_key(99)], "done": true }),
        )
        .await;
    assert_eq!(s, 404);
    // No forge call was made for any of it.
    assert!(env.world.calls.lock().unwrap().is_empty());
    let (_, runs) = env.get("/api/bulk/runs").await;
    assert_eq!(runs.as_array().unwrap().len(), 4);
}

// ---- preview and confirm ----

#[tokio::test]
async fn preview_lists_targets_and_left_outs_and_writes_nothing() {
    let mut prs = four();
    prs.push(gh(5)); // draft
    prs.push(gh(6)); // mine
    prs.push(gh(7)); // CI failing
    let mut lone = gh(8);
    lone.title = "Fix the flaky retry test".into();
    lone.author.login = "carol".into();
    lone.author.is_bot = false;
    lone.paths = Some(vec!["src/retry.rs".into()]);
    prs.push(lone);
    prs[4].draft = true;
    prs[5].sections = vec![Section::Mine];
    prs[6].ci_state = CiState::Failure;
    let env = start(prs).await;
    env.ready(&gh_key(1)).await;

    let all = keys(&[1, 2, 3, 4, 5, 6, 7, 8, 99]);
    let p = env.preview("approve", &all, None).await;
    let targets: Vec<&str> = p["targets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["prKey"].as_str().unwrap())
        .collect();
    assert_eq!(targets, [gh_key(1), gh_key(2), gh_key(3), gh_key(4)]);
    let t = &p["targets"][1];
    assert_eq!(t["headSha"], "head2");
    assert_eq!(t["forge"], "github");
    assert_eq!(t["repo"], REPO);
    assert_eq!(t["ci"], "success");
    let reason = |n: u32| {
        p["excluded"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["prKey"] == gh_key(n).as_str())
            .map(|e| e["reason"].clone())
    };
    assert_eq!(reason(5), Some(json!("draft")));
    assert_eq!(reason(6), Some(json!("your_own_pr")));
    assert_eq!(reason(7), Some(json!("ci_failing")));
    assert_eq!(reason(8), Some(json!("not_in_cluster")));
    assert_eq!(reason(99), Some(json!("not_open")));
    assert_eq!(p["posting"], json!({ "github": 4, "bitbucket": 0 }));
    assert!(p["confirmPhrase"].is_null(), "4 targets need no phrase");

    // Comment is looser: mine and drafts are allowed, a PR outside a cluster too.
    let c = env.preview("comment", &all, None).await;
    assert_eq!(c["targets"].as_array().unwrap().len(), 8);
    assert_eq!(c["targets"][5]["note"], "your PR");
    assert_eq!(c["targets"][4]["note"], "draft");
    // Request changes: not mine, not draft.
    let r = env.preview("request_changes", &all, None).await;
    let rejected: Vec<&Value> = r["excluded"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["reason"])
        .collect();
    assert!(rejected.contains(&&json!("draft")) && rejected.contains(&&json!("your_own_pr")));
    assert_eq!(r["targets"].as_array().unwrap().len(), 6);

    // A preview writes no run.
    let (_, runs) = env.get("/api/bulk/runs").await;
    assert!(runs.as_array().unwrap().is_empty());
    // Local actions are not previewed here.
    let (s, _) = env
        .post(
            "/api/bulk/preview",
            &json!({ "action": "done", "prKeys": all }),
        )
        .await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn the_previews_left_outs_are_stored_and_returned_with_the_run() {
    let mut prs = four();
    prs.push(gh(5));
    prs[4].draft = true;
    let env = start(prs).await;
    env.ready(&gh_key(1)).await;
    let p = env.preview("approve", &keys(&[1, 2, 5]), None).await;
    let targets: Vec<Value> = p["targets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| json!({ "prKey": t["prKey"], "headSha": t["headSha"] }))
        .collect();
    let left_out: Vec<Value> = p["excluded"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| json!({ "prKey": e["prKey"], "reason": e["reason"] }))
        .collect();
    assert_eq!(left_out.len(), 1, "{p}");
    let (s, v) = env
        .post(
            "/api/bulk/runs",
            &json!({ "action": "approve", "targets": targets, "leftOut": left_out }),
        )
        .await;
    assert_eq!(s, 202, "{v}");
    let run = env.wait_run(v["runId"].as_i64().unwrap()).await;
    assert_eq!(item(&run, &gh_key(5))["leftOut"], "draft", "{run}");
    assert_eq!(item(&run, &gh_key(5))["state"], "left_out");
    assert!(item(&run, &gh_key(1))["leftOut"].is_null());
}

#[tokio::test]
async fn text_is_required_for_request_changes_and_comment() {
    let env = start(four()).await;
    env.ready(&gh_key(1)).await;
    let p = env.preview("request_changes", &keys(&[2]), None).await;
    let targets = json!([{ "prKey": gh_key(2), "headSha": p["targets"][0]["headSha"] }]);
    for action in ["request_changes", "comment"] {
        for body in [Value::Null, json!("   ")] {
            let (s, v) = env
                .post(
                    "/api/bulk/runs",
                    &json!({ "action": action, "targets": targets, "body": body }),
                )
                .await;
            assert_eq!(s, 400, "{action}: {v}");
        }
    }
    assert!(env.world.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn typed_confirm_is_checked_above_ten_targets() {
    let env = start(four()).await;
    // Eleven PRs the inbox does not hold: nothing to post, but the phrase is still demanded.
    let targets: Vec<Value> = (100..111)
        .map(|n| json!({ "prKey": gh_key(n), "headSha": "x" }))
        .collect();
    for confirm in [
        Value::Null,
        json!("approve"),
        json!("approve 10"),
        json!("yes"),
    ] {
        let (s, v) = env
            .post(
                "/api/bulk/runs",
                &json!({ "action": "approve", "targets": targets, "confirm": confirm }),
            )
            .await;
        assert_eq!(s, 400, "{confirm}: {v}");
        assert!(v["error"].as_str().unwrap().contains("approve 11"), "{v}");
    }
    let (_, runs) = env.get("/api/bulk/runs").await;
    assert!(
        runs.as_array().unwrap().is_empty(),
        "a refused run writes nothing"
    );
    let (s, v) = env
        .post(
            "/api/bulk/runs",
            &json!({ "action": "approve", "targets": targets, "confirm": "approve 11" }),
        )
        .await;
    assert_eq!(s, 202, "{v}");
    let run = env.wait_run(v["runId"].as_i64().unwrap()).await;
    assert_eq!(run["state"], "finished");
    assert!(
        run["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["leftOut"] == "not_open" && i["state"] == "left_out")
    );
    assert!(env.world.calls.lock().unwrap().is_empty());
    // 10 targets need no phrase.
    let few: Vec<Value> = targets[..10].to_vec();
    let (s, _) = env
        .post(
            "/api/bulk/runs",
            &json!({ "action": "approve", "targets": few }),
        )
        .await;
    assert_eq!(s, 202);
    // The preview names the phrase for a big enough target list; here: none are eligible.
    let big = env
        .preview("approve", &(100..111).map(gh_key).collect::<Vec<_>>(), None)
        .await;
    assert!(big["confirmPhrase"].is_null());
}

#[tokio::test]
async fn typed_confirm_covers_request_changes_and_comment_too() {
    let env = start(four()).await;
    let targets: Vec<Value> = (100..111)
        .map(|n| json!({ "prKey": gh_key(n), "headSha": "x" }))
        .collect();
    for (action, phrase) in [
        ("request_changes", "request changes 11"),
        ("comment", "comment 11"),
    ] {
        for confirm in [Value::Null, json!("approve 11"), json!("comment 10")] {
            let (s, v) = env
                .post(
                    "/api/bulk/runs",
                    &json!({ "action": action, "targets": targets, "body": "Please look", "confirm": confirm }),
                )
                .await;
            assert_eq!(s, 400, "{action} {confirm}: {v}");
            assert!(v["error"].as_str().unwrap().contains(phrase), "{v}");
        }
        let (s, v) = env
            .post(
                "/api/bulk/runs",
                &json!({ "action": action, "targets": targets, "body": "Please look", "confirm": phrase }),
            )
            .await;
        assert_eq!(s, 202, "{action}: {v}");
        env.wait_run(v["runId"].as_i64().unwrap()).await;
    }
    // Ten targets need no phrase.
    let (s, _) = env
        .post(
            "/api/bulk/runs",
            &json!({ "action": "comment", "targets": targets[..10], "body": "Please look" }),
        )
        .await;
    assert_eq!(s, 202);
}

// ---- the write path ----

#[tokio::test]
async fn approve_posts_one_review_per_pr_at_the_stored_head_paced_and_audited() {
    let env = start(four()).await;
    let cluster = env.ready(&gh_key(1)).await;
    // My own review draft and a pending line draft on #2 must stay as they are.
    let key2 = gh_key(2);
    let now = Timestamp::now();
    env.state
        .db
        .insert_draft(NewDraft {
            pr_key: key2.clone(),
            subject: DraftSubject::Line,
            path: "package.json".into(),
            side: Some(prr_core::model::DiffSide::Right),
            line: Some(1),
            start_line: None,
            start_side: None,
            body: "my own pending note".into(),
            origin: DraftOrigin::Human,
            finding_id: None,
            head_sha: "head2".into(),
            now,
        })
        .await
        .unwrap();
    env.state
        .db
        .put_review_draft(&key2, Some("requestChanges".into()), "my own summary", now)
        .await
        .unwrap();

    let id = env
        .run_ok(
            "approve",
            &keys(&[2, 3, 4]),
            Some(cluster),
            Some("Same bump, looked at the sample."),
        )
        .await;
    let run = env.wait_run(id).await;
    assert_eq!(run["state"], "finished");
    assert_eq!(run["clusterId"], cluster);
    assert_eq!(run["bulkId"], format!("bulk-{id:04}"));
    for n in [2, 3, 4] {
        let k = gh_key(n);
        assert_eq!(item(&run, &k)["state"], "posted", "{run}");
        assert_eq!(step(&run, &k, "review")["state"], "posted");
    }

    // One submit_review per PR, at the stored head, with the footer, no threads.
    let calls = env.world.calls_named("submit_review");
    assert_eq!(calls.len(), 3);
    for (c, n) in calls.iter().zip([2, 3, 4]) {
        assert_eq!(c.key, gh_key(n));
        assert_eq!(c.commit, format!("head{n}"));
        assert!(
            c.body.starts_with("Same bump, looked at the sample."),
            "{}",
            c.body
        );
        assert!(c.body.contains(FOOTER), "{}", c.body);
        assert_eq!(c.threads, 0, "my line drafts are not posted");
    }
    // Paced: at least the GitHub gap between two writes of the account.
    for w in calls.windows(2) {
        let gap = w[1].at.duration_since(w[0].at);
        assert!(gap >= GITHUB_GAP - Duration::from_millis(30), "{gap:?}");
    }
    assert!(env.world.calls_named("post_comment").is_empty());

    // The audit rows share the run id.
    let rows = env.audit(&format!("bulk-{id:04}")).await;
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .all(|r| r["action"] == "review.approve" && r["result"] == "ok")
    );

    // Reviewed head recorded (decision 87).
    let local = env.state.db.get_pr_local(&key2).await.unwrap().unwrap();
    assert_eq!(local.last_reviewed_head_sha.as_deref(), Some("head2"));

    // My drafts and the single-PR submit state are untouched.
    let drafts = env.state.db.list_drafts(&key2).await.unwrap();
    assert_eq!(drafts.len(), 1);
    assert_eq!(drafts[0].body, "my own pending note");
    assert_eq!(drafts[0].state, prr_core::write::DraftState::Draft);
    let rd = env.state.db.get_review_draft(&key2).await.unwrap().unwrap();
    assert_eq!(rd.summary, "my own summary");
    assert_eq!(rd.verdict.as_deref(), Some("requestChanges"));
    for n in [2, 3, 4] {
        assert!(
            env.state
                .db
                .list_submit_steps(&gh_key(n))
                .await
                .unwrap()
                .is_empty()
        );
    }
}

#[tokio::test]
async fn approve_without_text_posts_an_empty_review_body() {
    let env = start(four()).await;
    let cluster = env.ready(&gh_key(1)).await;
    let id = env
        .run_ok("approve", &keys(&[2]), Some(cluster), None)
        .await;
    env.wait_run(id).await;
    let calls = env.world.calls_named("submit_review");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].body, "");
}

#[tokio::test]
async fn github_comment_action_posts_a_pr_comment_with_the_footer() {
    let env = start(four()).await;
    let id = env
        .run_ok("comment", &keys(&[2, 3]), None, Some("Please rebase."))
        .await;
    let run = env.wait_run(id).await;
    assert_eq!(item(&run, &gh_key(2))["state"], "posted");
    let calls = env.world.calls_named("post_comment");
    assert_eq!(calls.len(), 2);
    assert!(calls[0].body.starts_with("Please rebase."));
    assert!(calls[0].body.contains(FOOTER));
    assert!(env.world.calls_named("submit_review").is_empty());
    let rows = env.audit(&format!("bulk-{id:04}")).await;
    assert!(rows.iter().all(|r| r["action"] == "comment.pr"));
    // A comment sets no reviewed head.
    assert!(
        env.state
            .db
            .get_pr_local(&gh_key(2))
            .await
            .unwrap()
            .is_none_or(|l| l.last_reviewed_head_sha.is_none())
    );
}

#[tokio::test]
async fn github_rate_limit_is_waited_out_and_the_review_posts() {
    let env = start(four()).await;
    let cluster = env.ready(&gh_key(1)).await;
    env.world.fail_next(
        "submit_review",
        vec![ForgeError::SecondaryLimit {
            forge: Forge::Github,
            retry_after: Some(Duration::from_millis(300)),
        }],
    );
    let id = env
        .run_ok("approve", &keys(&[2]), Some(cluster), None)
        .await;
    let run = env.wait_run(id).await;
    assert_eq!(step(&run, &gh_key(2), "review")["state"], "posted", "{run}");
    let calls = env.world.calls_named("submit_review");
    assert_eq!(calls.len(), 2, "429 then success");
    let gap = calls[1].at.duration_since(calls[0].at);
    assert!(
        gap >= Duration::from_millis(290),
        "retry-after honoured: {gap:?}"
    );
    // One audit row: the call that went through.
    assert_eq!(env.audit(&format!("bulk-{id:04}")).await.len(), 1);
}

#[tokio::test]
async fn bitbucket_note_429_then_retry_posts_only_the_note() {
    let env = start(bb_three()).await;
    let cluster = env.ready(&bb_key(1)).await;
    env.world.fail_next(
        "post_comment",
        vec![ForgeError::SecondaryLimit {
            forge: Forge::Bitbucket,
            retry_after: Some(Duration::from_millis(50)),
        }],
    );
    let id = env
        .run_ok("approve", &[bb_key(2)], Some(cluster), None)
        .await;
    let run = env.wait_run(id).await;
    let k = bb_key(2);
    assert_eq!(step(&run, &k, "verdict")["state"], "posted", "{run}");
    assert_eq!(step(&run, &k, "note")["state"], "failed");
    assert!(
        step(&run, &k, "note")["error"]
            .as_str()
            .unwrap()
            .contains("rate limit")
    );
    assert_eq!(item(&run, &k)["state"], "failed");
    assert_eq!(env.world.calls_named("set_verdict").len(), 1);
    assert_eq!(
        env.world.calls_named("post_comment").len(),
        1,
        "Bitbucket does not resend by itself"
    );
    // Approve on Bitbucket has no review step and no shared comment without text.
    assert!(
        item(&run, &k)["steps"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["kind"] != "review" && s["kind"] != "comment")
    );

    let (s, v) = env.retry(id).await;
    assert_eq!(s, 202, "{v}");
    let run = env.wait_run(id).await;
    assert_eq!(item(&run, &k)["state"], "posted", "{run}");
    assert_eq!(
        env.world.calls_named("set_verdict").len(),
        1,
        "the verdict is not posted twice"
    );
    let notes = env.world.calls_named("post_comment");
    assert_eq!(notes.len(), 2);
    assert!(notes[1].body.contains(FOOTER));
    assert!(!notes[1].body.contains("---\n---"));
    // Reviewed head recorded after the posted verdict.
    let local = env.state.db.get_pr_local(&k).await.unwrap().unwrap();
    assert_eq!(local.last_reviewed_head_sha.as_deref(), Some("head2"));
    // Audit: ok verdict, failed note, ok note, same run id.
    let rows = env.audit(&format!("bulk-{id:04}")).await;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows.iter().filter(|r| r["result"] == "failed").count(), 1);
}

#[tokio::test]
async fn bitbucket_request_changes_comments_then_sets_the_verdict() {
    let env = start(bb_three()).await;
    let id = env
        .run_ok(
            "request_changes",
            &[bb_key(2)],
            None,
            Some("Not this version."),
        )
        .await;
    let run = env.wait_run(id).await;
    assert_eq!(item(&run, &bb_key(2))["state"], "posted", "{run}");
    let order: Vec<&str> = env
        .world
        .calls
        .lock()
        .unwrap()
        .iter()
        .map(|c| c.name)
        .collect();
    assert_eq!(order, ["post_comment", "set_verdict"]);
    // A failed comment stops the item: the verdict is not set.
    let id2 = {
        env.world.fail_next(
            "post_comment",
            vec![ForgeError::Http {
                status: 500,
                message: "boom".into(),
            }],
        );
        env.run_ok("request_changes", &[bb_key(3)], None, Some("Nope."))
            .await
    };
    let run = env.wait_run(id2).await;
    assert_eq!(step(&run, &bb_key(3), "comment")["state"], "failed");
    assert_eq!(step(&run, &bb_key(3), "verdict")["state"], "pending");
    assert_eq!(env.world.calls_named("set_verdict").len(), 1);
    // Retry sends the failed comment and the pending verdict.
    let (s, _) = env.retry(id2).await;
    assert_eq!(s, 202);
    let run = env.wait_run(id2).await;
    assert_eq!(item(&run, &bb_key(3))["state"], "posted", "{run}");
    assert_eq!(env.world.calls_named("set_verdict").len(), 2);
}

#[tokio::test]
async fn retry_twice_never_posts_a_step_twice() {
    let env = start(four()).await;
    let cluster = env.ready(&gh_key(1)).await;
    env.world.fail_next(
        "submit_review",
        vec![ForgeError::Http {
            status: 500,
            message: "boom".into(),
        }],
    );
    let id = env
        .run_ok("approve", &keys(&[2, 3]), Some(cluster), None)
        .await;
    let run = env.wait_run(id).await;
    assert_eq!(item(&run, &gh_key(2))["state"], "failed", "{run}");
    assert_eq!(item(&run, &gh_key(3))["state"], "posted");
    assert_eq!(env.world.calls_named("submit_review").len(), 2);

    let (s, _) = env.retry(id).await;
    assert_eq!(s, 202);
    let run = env.wait_run(id).await;
    assert_eq!(item(&run, &gh_key(2))["state"], "posted", "{run}");
    assert_eq!(
        env.world.calls_named("submit_review").len(),
        3,
        "only the failed one is sent"
    );

    let (s, _) = env.retry(id).await;
    assert_eq!(s, 202);
    let run = env.wait_run(id).await;
    assert_eq!(run["state"], "finished");
    assert_eq!(
        env.world.calls_named("submit_review").len(),
        3,
        "a second retry posts nothing"
    );
    // Failed, posted, posted: three rows, all under the run id.
    assert_eq!(env.audit(&format!("bulk-{id:04}")).await.len(), 3);
}

#[tokio::test]
async fn a_head_that_moved_is_left_out_at_the_request_and_at_the_send() {
    let env = start(four()).await;
    let cluster = env.ready(&gh_key(1)).await;
    let ks = keys(&[2, 3, 4]);
    let p = env.preview("approve", &ks, Some(cluster)).await;
    let targets: Vec<Value> = p["targets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| json!({ "prKey": t["prKey"], "headSha": t["headSha"] }))
        .collect();
    assert_eq!(targets.len(), 3);

    // #2 got a new commit and the inbox saw it: the stored head no longer matches.
    env.world.prs.lock().unwrap()[1].head_sha = "moved2".into();
    env.resync(4).await;
    // #3 moved on the forge only: caught by the look before the first write.
    env.world
        .heads
        .lock()
        .unwrap()
        .insert(gh_key(3), "moved3".into());

    let (s, v) = env
        .post(
            "/api/bulk/runs",
            &json!({ "action": "approve", "clusterId": cluster, "targets": targets }),
        )
        .await;
    assert_eq!(s, 202, "{v}");
    let id = v["runId"].as_i64().unwrap();
    let run = env.wait_run(id).await;
    assert_eq!(item(&run, &gh_key(2))["leftOut"], "changed_since_check");
    assert_eq!(
        item(&run, &gh_key(3))["leftOut"],
        "changed_since_check",
        "{run}"
    );
    assert_eq!(item(&run, &gh_key(4))["state"], "posted");
    let calls = env.world.calls_named("submit_review");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].key, gh_key(4));
    assert!(
        item(&run, &gh_key(3))["steps"]
            .as_array()
            .unwrap()
            .is_empty(),
        "unsent steps are dropped"
    );
}

#[tokio::test]
async fn retry_checks_eligibility_again_and_leaves_out_a_moved_head() {
    let env = start(four()).await;
    let cluster = env.ready(&gh_key(1)).await;
    env.world.fail_next(
        "submit_review",
        vec![ForgeError::Http {
            status: 500,
            message: "boom".into(),
        }],
    );
    let id = env
        .run_ok("approve", &keys(&[2]), Some(cluster), None)
        .await;
    let run = env.wait_run(id).await;
    assert_eq!(item(&run, &gh_key(2))["state"], "failed");
    env.world.prs.lock().unwrap()[1].head_sha = "moved2".into();
    env.resync(4).await;
    let (s, _) = env.retry(id).await;
    assert_eq!(s, 202);
    let run = env.wait_run(id).await;
    assert_eq!(
        item(&run, &gh_key(2))["leftOut"],
        "changed_since_check",
        "{run}"
    );
    assert_eq!(
        env.world.calls_named("submit_review").len(),
        1,
        "nothing was sent again"
    );
}

#[tokio::test]
async fn only_one_forge_run_at_a_time() {
    let env = start(four()).await;
    let cluster = env.ready(&gh_key(1)).await;
    *env.world.hang.lock().unwrap() = Some("submit_review");
    let id = env
        .run_ok("approve", &keys(&[2]), Some(cluster), None)
        .await;
    env.wait_calls("submit_review", 1).await;

    let (s, v) = env.run("approve", &keys(&[3]), Some(cluster), None).await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["code"], "bulk_busy");
    let (s, v) = env.retry(id).await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["code"], "bulk_busy");
    let (s, v) = env
        .post(&format!("/api/bulk/runs/{id}/check"), &json!({}))
        .await;
    assert_eq!(s, 409, "{v}");
    // Local actions are not forge runs.
    let (s, _) = env
        .post(
            "/api/bulk/local",
            &json!({ "prKeys": keys(&[3]), "done": true }),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(env.run_view(id).await["state"], "running");
}

#[tokio::test]
async fn a_gateway_error_is_unknown_and_stops_the_item_and_the_retry_confirms_first() {
    let env = start(bb_three()).await;
    let cluster = env.ready(&bb_key(1)).await;
    env.world.fail_next(
        "set_verdict",
        vec![ForgeError::Http {
            status: 504,
            message: "gateway timeout".into(),
        }],
    );
    let k = bb_key(2);
    let id = env
        .run_ok("approve", std::slice::from_ref(&k), Some(cluster), None)
        .await;
    let run = env.wait_run(id).await;
    // The forge may have applied it: unknown, not failed, and the note does not follow.
    assert_eq!(step(&run, &k, "verdict")["state"], "unknown", "{run}");
    assert_eq!(step(&run, &k, "note")["state"], "pending", "{run}");
    assert_eq!(env.world.calls_named("post_comment").len(), 0);

    // The PR cannot be read: the retry sends nothing, not even the note.
    let (s, _) = env.retry(id).await;
    assert_eq!(s, 202);
    let run = env.wait_run(id).await;
    assert_eq!(step(&run, &k, "verdict")["state"], "unknown", "{run}");
    assert_eq!(env.world.calls_named("set_verdict").len(), 1);
    assert_eq!(env.world.calls_named("post_comment").len(), 0);

    // The PR shows the verdict: confirmed, then the note goes out; the verdict is not resent.
    let mut d = detail_of(&bb(2));
    d.reviewers = vec![Reviewer {
        login: "octo".into(),
        is_bot: false,
        state: ReviewerState::Approved,
        is_me: true,
    }];
    env.world.details.lock().unwrap().insert(k.clone(), d);
    let (s, _) = env.retry(id).await;
    assert_eq!(s, 202);
    let run = env.wait_run(id).await;
    assert_eq!(item(&run, &k)["state"], "posted", "{run}");
    assert_eq!(env.world.calls_named("set_verdict").len(), 1);
    assert_eq!(env.world.calls_named("post_comment").len(), 1);
}

// ---- restart and the check of unknown steps ----

/// Start a forge run whose call hangs, then restart the server on the same database. Returns the
/// new server; the run is `interrupted` and the hanging step `unknown`.
async fn restart_mid_call(
    env: &Env,
    action: &str,
    ks: &[String],
    cluster: Option<i64>,
    body: Option<&str>,
    hang: &'static str,
) -> (Env, i64) {
    *env.world.hang.lock().unwrap() = Some(hang);
    let id = env.run_ok(action, ks, cluster, body).await;
    env.wait_calls(hang, 1).await;
    // The call is on its way: the step is `posting`.
    let run = env.run_view(id).await;
    assert_eq!(run["state"], "running");
    *env.world.hang.lock().unwrap() = None;
    let second = boot(env.state.db.clone(), env.store.clone(), env.world.clone()).await;
    (second, id)
}

#[tokio::test]
async fn restart_interrupts_the_run_and_a_posting_step_becomes_unknown() {
    let env = start(four()).await;
    let cluster = env.ready(&gh_key(1)).await;
    let (b, id) = restart_mid_call(
        &env,
        "approve",
        &keys(&[2, 3]),
        Some(cluster),
        None,
        "submit_review",
    )
    .await;
    let run = b.run_view(id).await;
    assert_eq!(run["state"], "interrupted", "{run}");
    assert!(!run["finishedAt"].is_null());
    assert_eq!(step(&run, &gh_key(2), "review")["state"], "unknown");
    assert_eq!(item(&run, &gh_key(2))["state"], "unknown");
    assert_eq!(step(&run, &gh_key(3), "review")["state"], "pending");
    // Nothing runs by itself after a restart.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(b.world.calls_named("submit_review").len(), 1);
}

#[tokio::test]
async fn check_finds_the_github_review_by_commit_and_time() {
    let env = start(four()).await;
    let cluster = env.ready(&gh_key(1)).await;
    let (b, id) = restart_mid_call(
        &env,
        "approve",
        &keys(&[2]),
        Some(cluster),
        None,
        "submit_review",
    )
    .await;
    let k = gh_key(2);
    let pr = four().remove(1);

    // The read fails: the step stays unknown.
    let (s, run) = b
        .post(&format!("/api/bulk/runs/{id}/check"), &json!({}))
        .await;
    assert_eq!(s, 200, "{run}");
    assert_eq!(step(&run, &k, "review")["state"], "unknown");

    // A review of mine at another commit, and an old one at the right commit: not ours.
    let mut d = detail_of(&pr);
    d.reviews = vec![
        my_review("R1", ReviewerState::Approved, "other", Timestamp::now()),
        my_review(
            "R2",
            ReviewerState::Approved,
            "head2",
            ts("2020-01-01T00:00:00Z"),
        ),
    ];
    b.world.details.lock().unwrap().insert(k.clone(), d.clone());
    let (_, run) = b
        .post(&format!("/api/bulk/runs/{id}/check"), &json!({}))
        .await;
    assert_eq!(step(&run, &k, "review")["state"], "failed", "{run}");
    assert_eq!(
        b.world.calls_named("submit_review").len(),
        1,
        "a check sends nothing"
    );
}

#[tokio::test]
async fn check_marks_the_github_review_posted_when_it_is_there() {
    let env = start(four()).await;
    let cluster = env.ready(&gh_key(1)).await;
    let (b, id) = restart_mid_call(
        &env,
        "approve",
        &keys(&[2]),
        Some(cluster),
        None,
        "submit_review",
    )
    .await;
    let k = gh_key(2);
    let mut d = detail_of(&four().remove(1));
    d.reviews = vec![my_review(
        "R9",
        ReviewerState::Approved,
        "head2",
        Timestamp::now(),
    )];
    b.world.details.lock().unwrap().insert(k.clone(), d);
    let (s, run) = b
        .post(&format!("/api/bulk/runs/{id}/check"), &json!({}))
        .await;
    assert_eq!(s, 200, "{run}");
    assert_eq!(step(&run, &k, "review")["state"], "posted");
    assert_eq!(step(&run, &k, "review")["remoteId"], "R9");
    let local = b.state.db.get_pr_local(&k).await.unwrap().unwrap();
    assert_eq!(local.last_reviewed_head_sha.as_deref(), Some("head2"));
    // The retry that follows has nothing to send.
    let (s, _) = b.retry(id).await;
    assert_eq!(s, 202);
    let run = b.wait_run(id).await;
    assert_eq!(item(&run, &k)["state"], "posted");
    assert_eq!(b.world.calls_named("submit_review").len(), 1);
}

#[tokio::test]
async fn check_finds_a_comment_by_its_body() {
    let env = start(four()).await;
    let (b, id) = restart_mid_call(
        &env,
        "comment",
        &keys(&[2]),
        None,
        Some("Please rebase."),
        "post_comment",
    )
    .await;
    let k = gh_key(2);
    let mut d = detail_of(&four().remove(1));
    d.comments = vec![my_comment(
        "C1",
        "Something else\n\n---\n_Posted with prr · AI-assisted review_",
        Timestamp::now(),
    )];
    b.world.details.lock().unwrap().insert(k.clone(), d.clone());
    let (_, run) = b
        .post(&format!("/api/bulk/runs/{id}/check"), &json!({}))
        .await;
    assert_eq!(step(&run, &k, "comment")["state"], "failed", "{run}");

    // Same text, posted by me after the step started: found (the footer is part of the match).
    d.comments = vec![my_comment(
        "C2",
        "Please rebase.\n\n---\n_Posted with prr · AI-assisted review_",
        Timestamp::now(),
    )];
    // Back to `unknown` is not possible; use a fresh interrupted run for the positive case.
    let (c, id2) = {
        let env2 = start(four()).await;
        restart_mid_call(
            &env2,
            "comment",
            &keys(&[2]),
            None,
            Some("Please rebase."),
            "post_comment",
        )
        .await
    };
    c.world.details.lock().unwrap().insert(k.clone(), d);
    let (_, run) = c
        .post(&format!("/api/bulk/runs/{id2}/check"), &json!({}))
        .await;
    assert_eq!(step(&run, &k, "comment")["state"], "posted", "{run}");
    assert_eq!(step(&run, &k, "comment")["remoteId"], "C2");
}

#[tokio::test]
async fn check_reads_the_bitbucket_participant_state_and_retry_sends_the_rest() {
    let env = start(bb_three()).await;
    let cluster = env.ready(&bb_key(1)).await;
    let (b, id) = restart_mid_call(
        &env,
        "approve",
        &[bb_key(2)],
        Some(cluster),
        None,
        "set_verdict",
    )
    .await;
    let k = bb_key(2);
    let run = b.run_view(id).await;
    assert_eq!(step(&run, &k, "verdict")["state"], "unknown");
    assert_eq!(step(&run, &k, "note")["state"], "pending");

    let mut d = detail_of(&bb(2));
    d.reviewers = vec![Reviewer {
        login: "octo".into(),
        is_bot: false,
        state: ReviewerState::Approved,
        is_me: true,
    }];
    b.world.details.lock().unwrap().insert(k.clone(), d);
    let (_, run) = b
        .post(&format!("/api/bulk/runs/{id}/check"), &json!({}))
        .await;
    assert_eq!(step(&run, &k, "verdict")["state"], "posted", "{run}");

    // The retry sends the note only: the verdict is not set again.
    let (s, _) = b.retry(id).await;
    assert_eq!(s, 202);
    let run = b.wait_run(id).await;
    assert_eq!(item(&run, &k)["state"], "posted", "{run}");
    assert_eq!(b.world.calls_named("set_verdict").len(), 1);
    assert_eq!(b.world.calls_named("post_comment").len(), 1);
}

#[tokio::test]
async fn retry_confirms_unknown_steps_before_it_sends() {
    let env = start(four()).await;
    let cluster = env.ready(&gh_key(1)).await;
    let (b, id) = restart_mid_call(
        &env,
        "approve",
        &keys(&[2]),
        Some(cluster),
        None,
        "submit_review",
    )
    .await;
    let k = gh_key(2);

    // The PR cannot be read: the step stays unknown and the retry sends nothing.
    let (s, _) = b.retry(id).await;
    assert_eq!(s, 202);
    let run = b.wait_run(id).await;
    assert_eq!(step(&run, &k, "review")["state"], "unknown", "{run}");
    assert_eq!(b.world.calls_named("submit_review").len(), 1);

    // Readable, review not on the PR: the step is failed by the check, then sent once.
    b.world
        .details
        .lock()
        .unwrap()
        .insert(k.clone(), detail_of(&four().remove(1)));
    let (s, _) = b.retry(id).await;
    assert_eq!(s, 202);
    let run = b.wait_run(id).await;
    assert_eq!(step(&run, &k, "review")["state"], "posted", "{run}");
    assert_eq!(b.world.calls_named("submit_review").len(), 2);
}

// ---- reads and the absence of merge ----

#[tokio::test]
async fn runs_are_listed_newest_first_and_unknown_ones_are_404() {
    let env = start(four()).await;
    let ks = keys(&[1, 2]);
    for _ in 0..2 {
        let (s, _) = env
            .post("/api/bulk/local", &json!({ "prKeys": ks, "done": true }))
            .await;
        assert_eq!(s, 200);
    }
    let (s, v) = env.get("/api/bulk/runs?limit=1").await;
    assert_eq!(s, 200);
    assert_eq!(v.as_array().unwrap().len(), 1);
    assert_eq!(v[0]["bulkId"], "bulk-0002");
    let (s, _) = env.get("/api/bulk/runs/999").await;
    assert_eq!(s, 404);
    let (s, _) = env.post("/api/bulk/runs/999/retry", &json!({})).await;
    assert_eq!(s, 404);
    let (s, _) = env.post("/api/bulk/runs/999/check", &json!({})).await;
    assert_eq!(s, 404);
    // A local run has nothing to retry.
    let (s, _) = env.post("/api/bulk/runs/1/retry", &json!({})).await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn there_is_no_bulk_merge() {
    let env = start(four()).await;
    let ks = keys(&[2]);
    let (s, _) = env
        .post(
            "/api/bulk/preview",
            &json!({ "action": "merge", "prKeys": ks }),
        )
        .await;
    assert!(s == 400 || s == 422, "preview with merge: {s}");
    let (s, _) = env
        .post(
            "/api/bulk/runs",
            &json!({ "action": "merge", "targets": [{ "prKey": ks[0], "headSha": "head2" }] }),
        )
        .await;
    assert!(s == 400 || s == 422, "run with merge: {s}");
    for path in ["/api/bulk/merge", "/api/bulk/runs/1/merge"] {
        let (s, _) = env.post(path, &json!({})).await;
        assert!(s == 404 || s == 405, "{path}: {s}");
    }
    // No route registered under /api/bulk names a merge.
    let src = include_str!("../src/bulk.rs");
    let routes: Vec<&str> = src
        .lines()
        .filter(|l| l.contains(".route(\"/api/bulk"))
        .collect();
    assert!(routes.len() >= 6, "{routes:?}");
    assert!(
        routes.iter().all(|l| !l.to_lowercase().contains("merge")),
        "{routes:?}"
    );
    assert!(env.world.calls.lock().unwrap().is_empty());
}
