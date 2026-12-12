//! M7 clusters through the real server and a scripted GitHub adapter: clusters after sync, the
//! equivalence check, sampling, removal, badges on inbox rows and the eligibility reasons.
//!
//! The adapter is a stub (`World`): the PRs of the inbox and the files of each PR are set by the
//! test, so the forge answers are exact and no HTTP is involved.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::Timestamp;
use prr_core::cluster::ExcludeReason;
use prr_core::model::{
    Author, CiState, FileDiff, FileStatus, Forge, MyState, PrRef, PrState, PrSummary, RepoGroup,
    RepoOption, ReviewDecision, Section, TokenKind, TokenTestResult, ViewedState,
};
use prr_core::secrets::{MemoryStore, SecretResult, SecretStore, StoreKind};
use prr_forge::{Caps, ForgeAdapter, ForgeError, ForgeResult, InboxPage, InboxQuery, Viewer};
use prr_server::factory::AdapterFactory;
use prr_server::{AppState, Asset, AssetSource, ServerConfig, serve};
use reqwest::Client;
use serde_json::{Value, json};

const SESSION: &str = "session-token-FAKE";
const REPO: &str = "ianwijma/prr-sandbox";
const BUMP: &str = "Bump lodash from 4.17.20 to 4.17.21";
const BUMP_PATCH: &str = "@@ -1,1 +1,1 @@\n-\"lodash\": \"4.17.20\"\n+\"lodash\": \"4.17.21\"";
/// Same change from another old version: the versions normalize to the same line.
const BUMP_PATCH_OLDER: &str =
    "@@ -1,1 +1,1 @@\n-\"lodash\": \"4.17.19\"\n+\"lodash\": \"4.17.21\"";
const BUMP_PATCH_EXTRA: &str =
    "@@ -1,1 +1,2 @@\n-\"lodash\": \"4.17.20\"\n+\"lodash\": \"4.17.21\"\n+\"evil\": \"1.0.0\"";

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

fn key_in(repo: &str, n: u32) -> String {
    format!("github:github.com/{repo}#{n}")
}

fn key(n: u32) -> String {
    key_in(REPO, n)
}

fn enc(key: &str) -> String {
    key.replace(':', "%3A")
        .replace('/', "%2F")
        .replace('#', "%23")
}

/// A dependabot bump PR with a green CI, 2 changed lines, created at a fixed time.
fn pr_in(repo: &str, n: u32, title: &str) -> PrSummary {
    let (owner, name) = repo.split_once('/').unwrap();
    let r = PrRef {
        forge: Forge::Github,
        host: "github.com".into(),
        owner: owner.into(),
        repo: name.into(),
        number: n,
    };
    PrSummary {
        pr_key: r.pr_key(),
        pr_ref: r,
        id: format!("PR_{n}"),
        url: format!("https://github.com/{repo}/pull/{n}"),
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
        additions: 1,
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

fn pr(n: u32, title: &str) -> PrSummary {
    pr_in(REPO, n, title)
}

fn human(mut p: PrSummary, login: &str) -> PrSummary {
    p.author = Author {
        login: login.into(),
        is_bot: false,
        avatar_url: None,
        display_name: None,
        id: None,
    };
    p
}

fn file(path: &str, patch: &str, viewed: ViewedState) -> FileDiff {
    FileDiff {
        path: path.into(),
        old_path: None,
        status: FileStatus::Modified,
        additions: 1,
        deletions: 1,
        patch: Some(patch.into()),
        binary: false,
        truncated: false,
        noise: None,
        is_test: false,
        viewed,
        blob_sha: None,
        lazy: false,
        too_large: false,
    }
}

/// What the stub forge answers: the inbox and the files of each PR.
#[derive(Default)]
struct World {
    prs: Mutex<Vec<PrSummary>>,
    files: Mutex<HashMap<String, Vec<FileDiff>>>,
}

struct Fake(Arc<World>);

#[async_trait::async_trait]
impl ForgeAdapter for Fake {
    fn forge(&self) -> Forge {
        Forge::Github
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
            id: "1".into(),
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
            forge: Forge::Github,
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
        Ok(InboxPage {
            prs: self.0.prs.lock().unwrap().clone(),
            truncated: vec![],
            budget: None,
            warnings: vec![],
            failed_sections: vec![],
            failed_watched: vec![],
            kept_people: vec![],
        })
    }
    async fn get_pr(&self, _pr: &PrRef) -> ForgeResult<prr_core::model::PrDetail> {
        Err(ForgeError::NotFound)
    }
    async fn list_files(&self, pr: &PrRef, _head_sha: &str) -> ForgeResult<Vec<FileDiff>> {
        self.0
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
}

struct Env {
    addr: SocketAddr,
    c: Client,
    world: Arc<World>,
    state: AppState,
    _dir: tempfile::TempDir,
}

/// Start the server with these PRs in the inbox and wait until the sync has clustered them.
async fn start(prs: Vec<PrSummary>, files: Vec<(String, Vec<FileDiff>)>) -> Env {
    let world = Arc::new(World::default());
    *world.prs.lock().unwrap() = prs.clone();
    world.files.lock().unwrap().extend(files);
    let dir = tempfile::tempdir().unwrap();
    let paths = prr_core::paths::Paths::new(dir.path());
    let db = prr_core::db::Db::open_in_memory().await.unwrap();
    let factory: AdapterFactory = {
        let world = world.clone();
        Arc::new(move |_, _| Ok(Arc::new(Fake(world.clone())) as Arc<dyn ForgeAdapter>))
    };
    let slot: Arc<Mutex<Option<AppState>>> = Arc::default();
    let mut cfg = ServerConfig::new(0, SESSION.into(), Arc::new(NoAssets), paths, db);
    cfg.secrets = Some(Box::new(SharedStore(Arc::new(MemoryStore::new()))));
    cfg.adapters = Some(factory);
    cfg.poll_interval = Duration::from_secs(3600);
    cfg.init = Some({
        let slot = slot.clone();
        Box::new(move |st| *slot.lock().unwrap() = Some(st.clone()))
    });
    let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();
    let state = slot.lock().unwrap().clone().expect("init ran");
    let env = Env {
        addr,
        c: Client::new(),
        world,
        state,
        _dir: dir,
    };
    let (s, v) = env
        .post(
            "/api/accounts/github",
            &json!({ "token": "ghp_FAKEclusters" }),
        )
        .await;
    assert_eq!(s, 200, "{v}");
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
    async fn delete(&self, path: &str) -> (u16, Value) {
        self.send(self.req(reqwest::Method::DELETE, path)).await
    }

    /// Wait for an inbox of `n` PRs whose sync finished after `after` (`syncedAt`).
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

    /// Run another sync and wait until it is done (the recompute runs before `syncedAt` moves).
    async fn resync(&self, n: usize) -> Value {
        let (_, before) = self.get("/api/inbox").await;
        let (s, _) = self.post("/api/sync", &json!({})).await;
        assert_eq!(s, 202);
        self.wait_inbox(n, Some(&before["syncedAt"])).await
    }

    async fn clusters(&self) -> Vec<Value> {
        let (s, v) = self.get("/api/clusters").await;
        assert_eq!(s, 200, "{v}");
        v.as_array().unwrap().clone()
    }

    async fn cluster_id(&self, kind: &str) -> i64 {
        self.clusters()
            .await
            .iter()
            .find(|c| c["kind"] == kind)
            .unwrap_or_else(|| panic!("no {kind} cluster"))["id"]
            .as_i64()
            .unwrap()
    }

    async fn detail(&self, id: i64) -> Value {
        let (s, v) = self.get(&format!("/api/clusters/{id}")).await;
        assert_eq!(s, 200, "{v}");
        v
    }
}

fn member<'a>(detail: &'a Value, key: &str) -> &'a Value {
    detail["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["prKey"] == key)
        .unwrap_or_else(|| panic!("{key} is not a member"))
}

fn has_member(detail: &Value, key: &str) -> bool {
    detail["members"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["prKey"] == key)
}

/// Every file of the PR viewed, with the bump patch.
fn viewed_bump() -> Vec<FileDiff> {
    vec![file("package.json", BUMP_PATCH, ViewedState::Viewed)]
}

fn files_for(prs: &[u32], files: &[FileDiff]) -> Vec<(String, Vec<FileDiff>)> {
    prs.iter().map(|n| (key(*n), files.to_vec())).collect()
}

#[tokio::test]
async fn clusters_after_sync_include_drafts_and_mine_and_badge_the_inbox() {
    let mut draft = pr(2, BUMP);
    draft.draft = true;
    let mut mine = pr(3, BUMP);
    mine.sections = vec![Section::Mine];
    let mut lone = human(pr(4, "Fix the flaky retry test"), "carol");
    lone.paths = Some(vec!["src/retry.rs".into()]);
    lone.additions = 7;
    let env = start(vec![pr(1, BUMP), draft, mine, lone], vec![]).await;

    let list = env.clusters().await;
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0]["kind"], "bot_bump");
    assert_eq!(
        list[0]["memberCount"], 3,
        "drafts and my own PRs are clustered"
    );
    assert_eq!(list[0]["status"], "not_started");
    assert!(list[0]["title"].as_str().unwrap().contains("lodash"));

    let inbox = env.wait_inbox(4, None).await;
    let rows: HashMap<&str, &Value> = inbox["prs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["prKey"].as_str().unwrap(), p))
        .collect();
    for n in 1..=3 {
        let badges = rows[key(n).as_str()]["clusters"].as_array().unwrap();
        assert_eq!(badges.len(), 1, "#{n}");
        assert_eq!(badges[0]["kind"], "bot_bump");
        assert_eq!(badges[0]["id"], list[0]["id"]);
        assert_eq!(badges[0]["title"], list[0]["title"]);
    }
    assert!(
        rows[key(4).as_str()].get("clusters").is_none(),
        "a PR in no cluster has no badges"
    );

    let d = env.detail(list[0]["id"].as_i64().unwrap()).await;
    assert!(member(&d, &key(2))["draft"].as_bool().unwrap());
    assert!(member(&d, &key(3))["mine"].as_bool().unwrap());
    assert_eq!(d["bump"]["package"], "lodash");
    assert_eq!(d["bump"]["jump"], "patch");
    // The head branch is not in the inbox cache: no author batch from it.
    assert!(
        env.clusters()
            .await
            .iter()
            .all(|c| c["kind"] != "author_batch")
    );
}

#[tokio::test]
async fn a_pr_in_two_clusters_gets_both_badges_in_kind_order() {
    // Bots and two humans share the title template: a bot bump and a same-title cluster.
    let env = start(
        vec![
            pr(1, BUMP),
            pr(2, BUMP),
            human(pr(3, BUMP), "carol"),
            human(pr(4, BUMP), "dave"),
        ],
        vec![],
    )
    .await;
    let inbox = env.wait_inbox(4, None).await;
    let row = inbox["prs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["prKey"] == key(1).as_str())
        .unwrap();
    let kinds: Vec<&str> = row["clusters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["bot_bump", "same_title"]);
    let bot = env.cluster_id("bot_bump").await;
    let d = env.detail(bot).await;
    assert_eq!(
        member(&d, &key(1))["otherClusters"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "the hint names the other cluster"
    );
}

#[tokio::test]
async fn check_gives_same_and_deviates_with_reason_and_sends_progress() {
    let files = vec![
        (
            key(1),
            vec![file("package.json", BUMP_PATCH, ViewedState::Unviewed)],
        ),
        (
            key(2),
            vec![file(
                "package.json",
                BUMP_PATCH_OLDER,
                ViewedState::Unviewed,
            )],
        ),
        (
            key(3),
            vec![file(
                "package.json",
                BUMP_PATCH_EXTRA,
                ViewedState::Unviewed,
            )],
        ),
        (
            key(4),
            vec![file("yarn.lock", BUMP_PATCH, ViewedState::Unviewed)],
        ),
    ];
    let mut prs: Vec<PrSummary> = (1..=4).map(|n| pr(n, BUMP)).collect();
    // The representative has the smallest diff.
    for p in &mut prs[1..] {
        p.additions = 3;
    }
    let env = start(prs, files).await;
    let id = env.cluster_id("bot_bump").await;
    let before = env.detail(id).await;
    assert_eq!(before["representative"], key(1).as_str());
    assert!(member(&before, &key(2))["equivalence"].is_null());
    assert_eq!(member(&before, &key(2))["exclude"], "not_checked");

    let mut events = env
        .req(reqwest::Method::GET, "/api/events")
        .send()
        .await
        .unwrap();
    let (s, d) = env
        .post(&format!("/api/clusters/{id}/check"), &json!({}))
        .await;
    assert_eq!(s, 200, "{d}");

    assert_eq!(member(&d, &key(2))["equivalence"], "same");
    assert_eq!(member(&d, &key(3))["equivalence"], "deviates");
    assert!(
        member(&d, &key(3))["reason"]
            .as_str()
            .unwrap()
            .starts_with("extra line in package.json"),
        "{}",
        member(&d, &key(3))["reason"]
    );
    assert_eq!(member(&d, &key(4))["equivalence"], "deviates");
    let reason = member(&d, &key(4))["reason"].as_str().unwrap();
    assert!(
        reason.contains("yarn.lock") || reason.contains("package.json"),
        "{reason}"
    );
    assert_eq!(member(&d, &key(3))["exclude"], "deviates");

    let mut seen = String::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !seen.contains(r#""done":3,"total":3"#) {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        let chunk = tokio::time::timeout(left, events.chunk())
            .await
            .unwrap_or_else(|_| panic!("no clusterCheck 3 of 3 in: {seen}"))
            .unwrap()
            .expect("stream ended");
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
    assert!(seen.contains(r#""type":"clusterCheck""#), "{seen}");
    assert!(seen.contains(&format!(r#""clusterId":{id}"#)), "{seen}");

    // A head that moved makes the result stale again.
    {
        let mut prs = env.world.prs.lock().unwrap();
        prs[1].head_sha = "moved".into();
    }
    env.resync(4).await;
    let after = env.detail(id).await;
    let m = member(&after, &key(2));
    assert!(m["equivalence"].is_null());
    assert_eq!(m["stale"], true);
}

fn no_patch_file(path: &str, sha: &str) -> FileDiff {
    let mut f = file(path, "", ViewedState::Unviewed);
    f.patch = None;
    f.truncated = true;
    f.blob_sha = Some(sha.into());
    f
}

#[tokio::test]
async fn check_compares_files_without_a_patch_by_sha() {
    let files = vec![
        (key(1), vec![no_patch_file("package-lock.json", "aaa")]),
        (key(2), vec![no_patch_file("package-lock.json", "aaa")]),
        (key(3), vec![no_patch_file("package-lock.json", "bbb")]),
    ];
    let mut prs: Vec<PrSummary> = (1..=3).map(|n| pr(n, BUMP)).collect();
    for p in &mut prs[1..] {
        p.additions = 3;
    }
    let env = start(prs, files).await;
    let id = env.cluster_id("bot_bump").await;
    let (s, d) = env
        .post(&format!("/api/clusters/{id}/check"), &json!({}))
        .await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(member(&d, &key(2))["equivalence"], "same");
    assert_eq!(member(&d, &key(3))["equivalence"], "deviates");
    assert_eq!(
        member(&d, &key(3))["reason"],
        "too large to compare: package-lock.json"
    );
}

#[tokio::test]
async fn check_learns_unknown_paths_and_forces_lockfile_members_into_the_sample() {
    let both = |viewed| {
        vec![
            file("package.json", BUMP_PATCH, viewed),
            file("package-lock.json", BUMP_PATCH, viewed),
        ]
    };
    let files = vec![
        (key(1), both(ViewedState::Unviewed)),
        (key(2), both(ViewedState::Unviewed)),
        (key(3), both(ViewedState::Unviewed)),
    ];
    let mut prs: Vec<PrSummary> = (1..=3).map(|n| pr(n, BUMP)).collect();
    for p in &mut prs {
        // Bitbucket: the inbox gives no paths.
        p.paths = None;
    }
    for p in &mut prs[1..] {
        p.additions = 3;
    }
    let env = start(prs, files).await;
    let id = env.cluster_id("bot_bump").await;
    let (s, d) = env
        .post(&format!("/api/clusters/{id}/check"), &json!({}))
        .await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(member(&d, &key(2))["equivalence"], "same");
    for n in [2, 3] {
        assert_eq!(member(&d, &key(n))["sampled"], true, "member {n}: {d}");
    }
    assert_eq!(d["sampleDone"], false, "{d}");
}

#[tokio::test]
async fn lockfile_members_are_forced_into_the_sample_beyond_the_review_cache() {
    // 40 members: the review cache keeps 32 file lists, so the first ones fall out while the
    // check runs. Their paths are fetched again; none may count as "no sensitive path".
    let both = vec![
        file("package.json", BUMP_PATCH, ViewedState::Unviewed),
        file("package-lock.json", BUMP_PATCH, ViewedState::Unviewed),
    ];
    let nums: Vec<u32> = (1..=40).collect();
    let mut prs: Vec<PrSummary> = nums.iter().map(|n| pr(*n, BUMP)).collect();
    for p in &mut prs {
        p.paths = None;
    }
    for p in &mut prs[1..] {
        p.additions = 3;
    }
    let env = start(prs, files_for(&nums, &both)).await;
    let id = env.cluster_id("bot_bump").await;
    let (s, d) = env
        .post(&format!("/api/clusters/{id}/check"), &json!({}))
        .await;
    assert_eq!(s, 200, "{d}");
    let rep = d["representative"].as_str().unwrap().to_owned();
    for n in &nums {
        let k = key(*n);
        if k != rep {
            assert_eq!(member(&d, &k)["sampled"], true, "member {n}: {d}");
        }
    }
    assert_eq!(d["sampleDone"], false, "{d}");
    let sample = d["checks"]
        .as_array()
        .and_then(|c| c.iter().find(|c| c["id"] == "sample"));
    if let Some(c) = sample {
        assert!(
            !c["detail"].as_str().unwrap_or("").contains("paths unknown"),
            "{d}"
        );
    }
}

#[tokio::test]
async fn sample_size_picks_and_repick_keep_the_size() {
    let files = files_for(&[1, 2, 3, 4, 5], &viewed_bump());
    let env = start((1..=5).map(|n| pr(n, BUMP)).collect(), files).await;
    let id = env.cluster_id("bot_bump").await;
    let (s, d) = env
        .post(&format!("/api/clusters/{id}/check"), &json!({}))
        .await;
    assert_eq!(s, 200, "{d}");
    // Pool = 4 (all but the representative): suggested max(2, ceil(0.4)) = 2.
    assert_eq!(d["samplePool"], 4);
    assert_eq!(d["suggestedSample"], 2);
    assert!(d["sampleSize"].is_null());
    assert_eq!(d["sampleDone"], false, "no size set yet");

    let (s, d) = env
        .put(&format!("/api/clusters/{id}"), &json!({ "sampleSize": 3 }))
        .await;
    assert_eq!(s, 200, "{d}");
    let picked = |d: &Value| {
        d["members"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["sampled"] == true)
            .count()
    };
    assert_eq!(d["sampleSize"], 3);
    assert_eq!(picked(&d), 3);
    // All files are viewed, so every pick is viewed and the sample is done.
    assert_eq!(d["sampleDone"], true);

    // A size above the pool is cut to the pool.
    let (_, d) = env
        .put(&format!("/api/clusters/{id}"), &json!({ "sampleSize": 99 }))
        .await;
    assert_eq!(d["sampleSize"], 4);
    let (s, d) = env
        .post(&format!("/api/clusters/{id}/repick"), &json!({}))
        .await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(picked(&d), 4);
    // Viewed picks stay on a repick.
    let (_, d) = env
        .put(&format!("/api/clusters/{id}"), &json!({ "sampleSize": 2 }))
        .await;
    let (_, d2) = env
        .post(&format!("/api/clusters/{id}/repick"), &json!({}))
        .await;
    assert_eq!(picked(&d), 2);
    assert_eq!(picked(&d2), 2);
    let names = |d: &Value| -> Vec<String> {
        d["members"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["sampled"] == true)
            .map(|m| m["prKey"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names(&d), names(&d2), "viewed picks are not redrawn");

    // Another representative clears the results and the picks.
    let (s, d) = env
        .put(
            &format!("/api/clusters/{id}"),
            &json!({ "representative": key(2) }),
        )
        .await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(d["representative"], key(2).as_str());
    assert_eq!(picked(&d), 0);
    assert!(member(&d, &key(3))["equivalence"].is_null());
    // Not a member: refused.
    let (s, _) = env
        .put(
            &format!("/api/clusters/{id}"),
            &json!({ "representative": key(99) }),
        )
        .await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn a_removed_member_is_not_added_again_by_the_next_sync() {
    let env = start((1..=4).map(|n| pr(n, BUMP)).collect(), vec![]).await;
    let id = env.cluster_id("bot_bump").await;
    let (s, _) = env
        .delete(&format!("/api/clusters/{id}/members/{}", enc(&key(3))))
        .await;
    assert_eq!(s, 204);
    let (s, _) = env
        .delete(&format!("/api/clusters/{id}/members/{}", enc(&key(3))))
        .await;
    assert_eq!(s, 404, "already out");
    assert!(!has_member(&env.detail(id).await, &key(3)));

    let inbox = env.resync(4).await;
    let d = env.detail(id).await;
    assert!(!has_member(&d, &key(3)), "a sync must not bring it back");
    assert_eq!(d["summary"]["memberCount"], 3);
    let row = inbox["prs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["prKey"] == key(3).as_str())
        .unwrap();
    // Out of the bot bump cluster only: the same-title cluster (all four) still has it.
    let kinds: Vec<&str> = row["clusters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["same_title"], "the bot bump badge is gone");
}

#[tokio::test]
async fn author_batch_keeps_id_representative_and_removals_after_its_oldest_member_closes() {
    // Same author, same title template, two repos: an author batch (no head branch known).
    let title = "Move logging to tracing";
    let mut prs = vec![
        human(pr_in("ianwijma/prr-sandbox", 1, title), "carol"),
        human(pr_in("ianwijma/prr-sandbox", 2, title), "carol"),
        human(pr_in("ianwijma/other", 3, title), "carol"),
        human(pr_in("ianwijma/other", 4, title), "carol"),
    ];
    for (i, p) in prs.iter_mut().enumerate() {
        p.created_at = ts(&format!("2026-12-10T1{i}:00:00Z"));
    }
    let env = start(prs.clone(), vec![]).await;
    let id = env.cluster_id("author_batch").await;
    assert!(
        env.clusters()
            .await
            .iter()
            .all(|c| c["kind"] != "same_title"),
        "the same member set is kept once, under the higher kind"
    );

    let rep = key_in("ianwijma/other", 3);
    let (s, d) = env
        .put(
            &format!("/api/clusters/{id}"),
            &json!({ "representative": rep }),
        )
        .await;
    assert_eq!(s, 200, "{d}");
    let out = key_in("ianwijma/other", 4);
    let (s, _) = env
        .delete(&format!("/api/clusters/{id}/members/{}", enc(&out)))
        .await;
    assert_eq!(s, 204);

    // The oldest member closes.
    env.world.prs.lock().unwrap().remove(0);
    env.resync(3).await;

    assert_eq!(env.cluster_id("author_batch").await, id, "same id");
    let d = env.detail(id).await;
    assert_eq!(d["representative"], rep.as_str());
    assert!(!has_member(&d, &out), "the removal holds");
    assert!(!has_member(&d, &key_in("ianwijma/prr-sandbox", 1)));
    assert_eq!(d["summary"]["memberCount"], 2);
}

/// The reason a member is out of this cluster, `null` when it would be approved.
fn exclude(d: &Value, n: u32) -> Value {
    member(d, &key(n))["exclude"].clone()
}

#[tokio::test]
async fn eligibility_reasons_per_member_and_the_any_cluster_rule() {
    // #1 representative; #2 plain; #3 mine; #4 draft; #5 CI failing; #6 deviates;
    // #7 touches a workflow (sensitive, held); #8 touches a lockfile (forced pick, not held).
    let mut prs: Vec<PrSummary> = (1..=8).map(|n| pr(n, BUMP)).collect();
    prs[2].sections = vec![Section::Mine];
    prs[3].draft = true;
    prs[4].ci_state = CiState::Failure;
    prs[6].paths = Some(vec![".github/workflows/ci.yml".into()]);
    prs[7].paths = Some(vec!["package-lock.json".into()]);
    for p in &mut prs[1..] {
        p.additions = 3;
    }
    // Two humans with the same title put #2 in a second cluster (same title) as well.
    prs.push(human(pr(9, BUMP), "carol"));
    prs.push(human(pr(10, BUMP), "dave"));
    let mut lone = human(pr(11, "Something else entirely"), "erin");
    lone.paths = Some(vec!["README.md".into()]);
    lone.additions = 9;
    prs.push(lone);
    let mut files = files_for(&[1, 2, 3, 4, 5, 7, 8, 9, 10], &viewed_bump());
    files.push((
        key(6),
        vec![file("package.json", BUMP_PATCH_EXTRA, ViewedState::Viewed)],
    ));
    files.push((key(11), viewed_bump()));
    let env = start(prs, files).await;
    let bot = env.cluster_id("bot_bump").await;

    // Not checked yet.
    let d = env.detail(bot).await;
    assert_eq!(exclude(&d, 2), "not_checked");
    assert_eq!(exclude(&d, 3), "your_own_pr");
    assert_eq!(exclude(&d, 4), "draft");

    // Checked, no sample size: the sample is not done.
    let (s, d) = env
        .post(&format!("/api/clusters/{bot}/check"), &json!({}))
        .await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(exclude(&d, 2), "not_sampled");
    assert_eq!(exclude(&d, 6), "deviates");
    // Pool: #2, #5, #7, #8 (not mine, not draft, not deviating); forced: #7 and #8.
    assert_eq!(d["samplePool"], 4);
    assert_eq!(
        d["sampleForced"], 2,
        "sensitive paths force a pick, lockfiles included"
    );
    assert!(member(&d, &key(7))["sampled"].as_bool().unwrap());
    assert!(member(&d, &key(8))["sampled"].as_bool().unwrap());

    let (s, d) = env
        .put(&format!("/api/clusters/{bot}"), &json!({ "sampleSize": 2 }))
        .await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(d["sampleDone"], true);
    assert_eq!(exclude(&d, 2), Value::Null, "{}", member(&d, &key(2)));
    assert_eq!(member(&d, &key(2))["eligible"], true);
    assert_eq!(exclude(&d, 3), "your_own_pr");
    assert_eq!(exclude(&d, 4), "draft");
    assert_eq!(exclude(&d, 5), "ci_failing");
    assert_eq!(exclude(&d, 6), "deviates");
    assert_eq!(exclude(&d, 7), "sensitive_path");
    assert_eq!(member(&d, &key(7))["excludeDetail"], ".github/workflows/**");
    assert_eq!(
        exclude(&d, 8),
        Value::Null,
        "a lockfile does not hold (decision 171)"
    );
    assert_eq!(exclude(&d, 1), Value::Null, "the representative passes");
    let safety: HashMap<&str, bool> = d["safety"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["id"].as_str().unwrap(), c["ok"].as_bool().unwrap()))
        .collect();
    assert!(safety["representative"]);
    assert!(safety["sample"]);
    assert!(!safety["equivalence"], "#6 deviates");
    assert!(!safety["ci"], "#5 fails");
    assert!(!safety["sensitive"], "#7 is held");

    // The server function bulk runs use.
    let keys: Vec<String> = [2, 3, 4, 5, 6, 7, 8, 11, 99]
        .iter()
        .map(|n| key(*n))
        .collect();
    let any = eligibility(&env, &keys, None).await;
    let reason =
        |n: u32| -> Option<ExcludeReason> { any.iter().find(|(k, _)| *k == key(n)).unwrap().1 };
    // #2 is in the bot bump cluster (passes) and the same-title cluster (not checked): any wins.
    assert_eq!(reason(2), None);
    assert_eq!(reason(3), Some(ExcludeReason::YourOwnPr));
    assert_eq!(reason(4), Some(ExcludeReason::Draft));
    assert_eq!(reason(5), Some(ExcludeReason::CiFailing));
    assert_eq!(reason(6), Some(ExcludeReason::Deviates));
    assert_eq!(reason(7), Some(ExcludeReason::SensitivePath));
    assert_eq!(reason(8), None);
    assert_eq!(reason(11), Some(ExcludeReason::NotInCluster));
    assert_eq!(reason(99), Some(ExcludeReason::NotOpen));

    // Judged in the same-title cluster alone, #2 is not checked there.
    let same_title = env.cluster_id("same_title").await;
    let one = eligibility(&env, &[key(2)], Some(same_title)).await;
    assert_eq!(one[0].1, Some(ExcludeReason::NotChecked));
    let one = eligibility(&env, &[key(2)], Some(bot)).await;
    assert_eq!(one[0].1, None);
    // Not a member of that cluster: not in a cluster.
    let one = eligibility(&env, &[key(11)], Some(bot)).await;
    assert_eq!(one[0].1, Some(ExcludeReason::NotInCluster));
}

/// `cluster_eligibility` with the failure reduced to its reason (`None` = eligible).
async fn eligibility(
    env: &Env,
    keys: &[String],
    cluster_id: Option<i64>,
) -> Vec<(String, Option<ExcludeReason>)> {
    match prr_server::clusters::cluster_eligibility(&env.state, keys, cluster_id).await {
        Ok(v) => v
            .into_iter()
            .map(|(k, r)| (k, r.err().map(|e| e.reason)))
            .collect(),
        Err(_) => panic!("cluster_eligibility failed"),
    }
}

#[tokio::test]
async fn representative_not_reviewed_holds_everything_back() {
    let mut files = files_for(&[2, 3], &viewed_bump());
    files.push((
        key(1),
        vec![file("package.json", BUMP_PATCH, ViewedState::Unviewed)],
    ));
    let mut prs: Vec<PrSummary> = (1..=3).map(|n| pr(n, BUMP)).collect();
    for p in &mut prs[1..] {
        p.additions = 3;
    }
    let env = start(prs, files).await;
    let id = env.cluster_id("bot_bump").await;
    let (_, d) = env
        .post(&format!("/api/clusters/{id}/check"), &json!({}))
        .await;
    let (_, d2) = env
        .put(&format!("/api/clusters/{id}"), &json!({ "sampleSize": 2 }))
        .await;
    for d in [&d, &d2] {
        assert_eq!(exclude(d, 2), "representative_not_reviewed");
        assert_eq!(d["representativeProgress"]["viewed"], 0);
    }
    assert_eq!(d2["summary"]["status"], "not_started");
}

#[tokio::test]
async fn unknown_cluster_is_404_and_a_hidden_one_too() {
    let env = start(vec![pr(1, BUMP), pr(2, BUMP)], vec![]).await;
    let (s, _) = env.get("/api/clusters/999").await;
    assert_eq!(s, 404);
    let (s, _) = env.post("/api/clusters/999/check", &json!({})).await;
    assert_eq!(s, 404);
    // Remove one of two members: the cluster has fewer than 2 and is hidden.
    let id = env.cluster_id("bot_bump").await;
    let (s, _) = env
        .delete(&format!("/api/clusters/{id}/members/{}", enc(&key(2))))
        .await;
    assert_eq!(s, 204);
    let (s, _) = env.get(&format!("/api/clusters/{id}")).await;
    assert_eq!(s, 404);
    assert!(env.clusters().await.is_empty());
}
