//! M4 step 9: lazy patches, local viewed, local tags and tasks routes, through a fake
//! adapter per forge (no HTTP to a forge).

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::Timestamp;
use prr_core::db::{Db, NewWatchedRepo};
use prr_core::model::{
    Author, CiState, FileDiff, FileStatus, Forge, Mergeable, MyState, PrDetail, PrRef, PrState,
    PrSummary, RateBudget, RepoGroup, ReviewDecision, Section, Task, TaskState, TokenKind,
    TokenTestResult, ViewedState,
};
use prr_core::secrets::{MemoryStore, SecretResult, SecretStore, StoreKind};
use prr_forge::{Caps, ForgeAdapter, ForgeError, ForgeResult, InboxPage, InboxQuery, Viewer};
use prr_server::factory::AdapterFactory;
use prr_server::{Asset, AssetSource, ServerConfig, serve};
use reqwest::Client;
use serde_json::{Value, json};

const SESSION: &str = "session-token-FAKE";
const GH_KEY: &str = "github:github.com/ianwijma/prr-sandbox#1";
const BB1: &str = "bitbucket:bitbucket.org/prr-sandbox/widgets#1";
const BB2: &str = "bitbucket:bitbucket.org/prr-sandbox/widgets#2";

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

/// What the fakes share with the test.
struct World {
    head: Mutex<String>,
    /// Paths `changed_paths` reports.
    changed: Mutex<Vec<String>>,
    patch_calls: AtomicUsize,
    /// The `base` the last `file_patch` was asked for.
    patch_base: Mutex<String>,
    changed_calls: AtomicUsize,
    tasks: Mutex<Vec<Task>>,
    next_task: AtomicUsize,
    /// Task writes fail with a forge error.
    fail_tasks: AtomicBool,
}

fn author() -> Author {
    Author {
        login: "bbnick".into(),
        is_bot: false,
        avatar_url: None,
        display_name: None,
        id: Some("acct".into()),
    }
}

struct Fake {
    forge: Forge,
    world: Arc<World>,
}

impl Fake {
    fn summary(&self, n: u32) -> PrSummary {
        let (host, owner, repo) = match self.forge {
            Forge::Github => ("github.com", "ianwijma", "prr-sandbox"),
            Forge::Bitbucket => ("bitbucket.org", "prr-sandbox", "widgets"),
        };
        let r = PrRef {
            forge: self.forge,
            host: host.into(),
            owner: owner.into(),
            repo: repo.into(),
            number: n,
        };
        PrSummary {
            pr_key: r.pr_key(),
            pr_ref: r,
            id: n.to_string(),
            url: format!("https://{host}/{owner}/{repo}/pull/{n}"),
            repo: format!("{owner}/{repo}"),
            title: format!("PR {n}"),
            author: author(),
            state: PrState::Open,
            draft: false,
            created_at: ts("2026-12-01T10:00:00Z"),
            updated_at: ts(&format!("2026-12-0{}T10:00:00Z", 2 + n)),
            head_sha: self.world.head.lock().unwrap().clone(),
            base_sha: "base".into(),
            additions: 1,
            deletions: 1,
            files_count: 2,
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
        }
    }

    fn file(path: &str, lazy: bool) -> FileDiff {
        FileDiff {
            path: path.into(),
            old_path: None,
            status: FileStatus::Modified,
            additions: 1,
            deletions: 0,
            patch: (!lazy).then(|| "@@ -1 +1 @@\n-a\n+b".to_owned()),
            binary: false,
            truncated: false,
            noise: None,
            is_test: false,
            viewed: ViewedState::Unviewed,
            blob_sha: None,
            lazy,
            too_large: false,
        }
    }

    fn task(&self, id: usize, body: &str) -> Task {
        Task {
            id: id.to_string(),
            body: body.into(),
            state: TaskState::Open,
            author: author(),
            created_at: ts("2026-12-09T10:00:00Z"),
            resolved_by: None,
            resolved_at: None,
            comment_id: None,
        }
    }

    fn check_tasks(&self) -> ForgeResult<()> {
        if self.world.fail_tasks.load(Ordering::SeqCst) {
            return Err(ForgeError::Http {
                status: 500,
                message: "boom".into(),
            });
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl ForgeAdapter for Fake {
    fn forge(&self) -> Forge {
        self.forge
    }
    fn caps(&self) -> Caps {
        match self.forge {
            Forge::Github => Caps {
                viewed_files: true,
                ..Caps::default()
            },
            Forge::Bitbucket => Caps {
                tasks: true,
                ..Caps::default()
            },
        }
    }
    async fn viewer(&self) -> ForgeResult<Viewer> {
        Ok(Viewer {
            login: "bbnick".into(),
            id: "acct".into(),
            avatar_url: None,
        })
    }
    async fn test_token(&self) -> ForgeResult<TokenTestResult> {
        Ok(TokenTestResult {
            login: "bbnick".into(),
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
        Ok(vec![])
    }
    async fn list_inbox(&self, _q: InboxQuery) -> ForgeResult<InboxPage> {
        let prs = match self.forge {
            Forge::Github => vec![self.summary(1)],
            Forge::Bitbucket => vec![self.summary(1), self.summary(2)],
        };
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
        let summary = self.summary(pr.number);
        let tasks = self.world.tasks.lock().unwrap().clone();
        Ok(PrDetail {
            node_id: pr.number.to_string(),
            body: String::new(),
            head_ref: "feature".into(),
            source_repo: None,
            base_ref: "main".into(),
            head_sha: summary.head_sha.clone(),
            base_sha: summary.base_sha.clone(),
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
            changed_files: 2,
            url: summary.url.clone(),
            viewer: "bbnick".into(),
            can_dismiss: false,
            caps: Caps::default(),
            task_count: u32::try_from(tasks.len()).unwrap(),
            tasks,
            local_tags: vec![],
            risk: prr_core::risk::assess_summary(&summary),
            summary,
        })
    }
    async fn list_files(&self, _pr: &PrRef, _head: &str) -> ForgeResult<Vec<FileDiff>> {
        let lazy = self.forge == Forge::Bitbucket;
        Ok(vec![
            Self::file("a.rs", lazy),
            Self::file("b.rs", lazy),
            Self::file("huge.txt", lazy),
        ])
    }
    async fn compare(
        &self,
        _pr: &PrRef,
        _from: &str,
        _to: &str,
    ) -> ForgeResult<(Vec<FileDiff>, String)> {
        Err(ForgeError::Unsupported)
    }
    async fn set_viewed(
        &self,
        _pr: &PrRef,
        _node: &str,
        _path: &str,
        viewed: bool,
    ) -> ForgeResult<ViewedState> {
        Ok(if viewed {
            ViewedState::Viewed
        } else {
            ViewedState::Unviewed
        })
    }
    fn budget(&self) -> Option<RateBudget> {
        None
    }

    async fn file_patch(
        &self,
        _pr: &PrRef,
        _head: &str,
        base: &str,
        path: &str,
    ) -> ForgeResult<FileDiff> {
        self.world.patch_calls.fetch_add(1, Ordering::SeqCst);
        *self.world.patch_base.lock().unwrap() = base.to_owned();
        if path == "huge.txt" {
            return Err(ForgeError::DiffTooLarge);
        }
        Ok(Self::file(path, false))
    }
    async fn changed_paths(&self, _pr: &PrRef, _from: &str, _to: &str) -> ForgeResult<Vec<String>> {
        self.world.changed_calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.world.changed.lock().unwrap().clone())
    }
    async fn list_tasks(&self, _pr: &PrRef) -> ForgeResult<Vec<Task>> {
        Ok(self.world.tasks.lock().unwrap().clone())
    }
    async fn create_task(
        &self,
        _pr: &PrRef,
        body: &str,
        comment_id: Option<&str>,
    ) -> ForgeResult<Task> {
        self.check_tasks()?;
        let id = self.world.next_task.fetch_add(1, Ordering::SeqCst);
        let mut t = self.task(id, body);
        t.comment_id = comment_id.map(str::to_owned);
        self.world.tasks.lock().unwrap().push(t.clone());
        Ok(t)
    }
    async fn set_task_state(&self, _pr: &PrRef, id: &str, resolved: bool) -> ForgeResult<Task> {
        self.check_tasks()?;
        let mut g = self.world.tasks.lock().unwrap();
        let t = g
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(ForgeError::NotFound)?;
        t.state = if resolved {
            TaskState::Resolved
        } else {
            TaskState::Open
        };
        Ok(t.clone())
    }
    async fn edit_task(&self, _pr: &PrRef, id: &str, body: &str) -> ForgeResult<Task> {
        self.check_tasks()?;
        let mut g = self.world.tasks.lock().unwrap();
        let t = g
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(ForgeError::NotFound)?;
        t.body = body.into();
        Ok(t.clone())
    }
    async fn delete_task(&self, _pr: &PrRef, id: &str) -> ForgeResult<()> {
        self.check_tasks()?;
        let mut g = self.world.tasks.lock().unwrap();
        let before = g.len();
        g.retain(|t| t.id != id);
        if g.len() == before {
            return Err(ForgeError::NotFound);
        }
        Ok(())
    }
}

struct Env {
    addr: SocketAddr,
    c: Client,
    world: Arc<World>,
    _dir: tempfile::TempDir,
}

/// Both forges connected, their repos watched, inbox synced.
async fn start() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let paths = prr_core::paths::Paths::new(dir.path());
    let db = Db::open_in_memory().await.unwrap();
    let world = Arc::new(World {
        head: Mutex::new("head1".into()),
        changed: Mutex::new(vec![]),
        patch_calls: AtomicUsize::new(0),
        patch_base: Mutex::new(String::new()),
        changed_calls: AtomicUsize::new(0),
        tasks: Mutex::new(vec![]),
        next_task: AtomicUsize::new(1),
        fail_tasks: AtomicBool::new(false),
    });
    let factory: AdapterFactory = {
        let world = world.clone();
        Arc::new(move |forge, _secret| {
            Ok(Arc::new(Fake {
                forge,
                world: world.clone(),
            }) as Arc<dyn ForgeAdapter>)
        })
    };
    let mut cfg = ServerConfig::new(0, SESSION.into(), Arc::new(NoAssets), paths, db.clone());
    cfg.secrets = Some(Box::new(SharedStore(Arc::new(MemoryStore::new()))));
    cfg.adapters = Some(factory);
    cfg.poll_interval = Duration::from_secs(3600);
    let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();
    let env = Env {
        addr,
        c: Client::new(),
        world,
        _dir: dir,
    };
    let (s, v) = env
        .post("/api/accounts/github", &json!({"token": "ghp_FAKE"}))
        .await;
    assert_eq!(s, 200, "{v}");
    let (s, v) = env
        .post(
            "/api/accounts/bitbucket",
            &json!({"email": "me@example.com", "token": "ATBB-FAKE"}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    for account in db.list_accounts().await.unwrap() {
        let (owner, repo) = if account.forge == "github" {
            ("ianwijma", "prr-sandbox")
        } else {
            ("prr-sandbox", "widgets")
        };
        db.replace_watched_repos(
            account.id,
            vec![NewWatchedRepo {
                owner: owner.into(),
                repo: repo.into(),
                enabled: true,
            }],
        )
        .await
        .unwrap();
    }
    for _ in 0..200 {
        let (_, inbox) = env.get("/api/inbox").await;
        if inbox["prs"].as_array().is_some_and(|p| p.len() == 3) {
            return env;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("inbox never filled");
}

fn enc(key: &str) -> String {
    key.replace(':', "%3A")
        .replace('/', "%2F")
        .replace('#', "%23")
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
    async fn patch(&self, path: &str, body: &Value) -> (u16, Value) {
        self.send(self.req(reqwest::Method::PATCH, path).json(body))
            .await
    }
    async fn delete(&self, path: &str) -> (u16, Value) {
        self.send(self.req(reqwest::Method::DELETE, path)).await
    }

    async fn set_viewed(&self, key: &str, path: &str, viewed: bool) -> (u16, Value) {
        self.put(
            &format!("/api/prs/{}/viewed", enc(key)),
            &json!({"path": path, "viewed": viewed}),
        )
        .await
    }

    async fn audit(&self) -> Vec<Value> {
        let (s, v) = self.get("/api/audit").await;
        assert_eq!(s, 200);
        v["entries"].as_array().unwrap().clone()
    }

    async fn viewed_of(&self, key: &str) -> Vec<(String, String)> {
        let (s, v) = self.get(&format!("/api/prs/{}/files", enc(key))).await;
        assert_eq!(s, 200, "{v}");
        v["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f["path"].as_str().unwrap().to_owned(),
                    f["viewed"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }
}

// ---- lazy patch ----

#[tokio::test]
async fn patch_route_fetches_once_per_head_and_path() {
    let env = start().await;
    let url = format!("/api/prs/{}/files/patch?path=a.rs", enc(BB1));
    let (s, v) = env.get(&url).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["path"], "a.rs");
    assert!(v["patch"].as_str().unwrap().contains("@@"));
    let (s, _) = env.get(&url).await;
    assert_eq!(s, 200);
    assert_eq!(env.world.patch_calls.load(Ordering::SeqCst), 1, "cached");
    // Another path is another call.
    let (s, _) = env
        .get(&format!("/api/prs/{}/files/patch?path=b.rs", enc(BB1)))
        .await;
    assert_eq!(s, 200);
    assert_eq!(env.world.patch_calls.load(Ordering::SeqCst), 2);
    // A path with odd characters round-trips.
    let (s, v) = env
        .get(&format!(
            "/api/prs/{}/files/patch?path=src%2Fa%20b.rs",
            enc(BB1)
        ))
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["path"], "src/a b.rs");
    // Missing or empty path.
    let (s, _) = env.get(&format!("/api/prs/{}/files/patch", enc(BB1))).await;
    assert_eq!(s, 400);
    let (s, _) = env
        .get(&format!("/api/prs/{}/files/patch?path=", enc(BB1)))
        .await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn patch_route_with_from_fetches_the_two_commit_diff_and_caches_it_apart() {
    let env = start().await;
    let plain = format!("/api/prs/{}/files/patch?path=a.rs", enc(BB1));
    let since = format!("/api/prs/{}/files/patch?path=a.rs&from=abc123", enc(BB1));
    let (s, _) = env.get(&plain).await;
    assert_eq!(s, 200);
    let plain_base = env.world.patch_base.lock().unwrap().clone();
    assert_ne!(plain_base, "abc123");
    // `from` is a separate cache entry and becomes the diff base.
    let (s, v) = env.get(&since).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(env.world.patch_calls.load(Ordering::SeqCst), 2);
    assert_eq!(*env.world.patch_base.lock().unwrap(), "abc123");
    let (s, _) = env.get(&since).await;
    assert_eq!(s, 200);
    assert_eq!(env.world.patch_calls.load(Ordering::SeqCst), 2, "cached");
    // The plain entry still answers from its own key.
    let (s, _) = env.get(&plain).await;
    assert_eq!(s, 200);
    assert_eq!(env.world.patch_calls.load(Ordering::SeqCst), 2);
    // Not a sha.
    let (s, _) = env
        .get(&format!(
            "/api/prs/{}/files/patch?path=a.rs&from=a..b",
            enc(BB1)
        ))
        .await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn patch_cache_follows_the_head() {
    let env = start().await;
    let url = format!("/api/prs/{}/files/patch?path=a.rs", enc(BB1));
    env.get(&url).await;
    // A new head: reload the detail (the cache key holds the head).
    *env.world.head.lock().unwrap() = "head2".into();
    let (s, _) = env.get(&format!("/api/prs/{}", enc(BB1))).await;
    assert_eq!(s, 200);
    let (s, _) = env.get(&url).await;
    assert_eq!(s, 200);
    assert_eq!(env.world.patch_calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn too_large_diff_has_its_own_code_and_is_cached() {
    let env = start().await;
    let url = format!("/api/prs/{}/files/patch?path=huge.txt", enc(BB1));
    let (s, v) = env.get(&url).await;
    assert_eq!(s, 422);
    assert_eq!(v["code"], "diffTooLarge");
    assert_eq!(v["error"], "Diff too large to show here");
    let (s, v) = env.get(&url).await;
    assert_eq!((s, v["code"].as_str()), (422, Some("diffTooLarge")));
    assert_eq!(
        env.world.patch_calls.load(Ordering::SeqCst),
        1,
        "555 cached"
    );
}

// ---- local viewed ----

#[tokio::test]
async fn local_viewed_marks_and_resets_on_changed_files() {
    let env = start().await;
    let put = |path: &'static str, viewed: bool| env.set_viewed(BB1, path, viewed);
    let (s, v) = put("a.rs", true).await;
    assert_eq!((s, v["viewed"].as_str()), (200, Some("viewed")));
    put("b.rs", true).await;

    let files = env.viewed_of(BB1).await;
    assert_eq!(files[0], ("a.rs".into(), "viewed".into()));
    assert_eq!(files[1], ("b.rs".into(), "viewed".into()));
    assert_eq!(files[2], ("huge.txt".into(), "unviewed".into()));
    assert_eq!(
        env.world.changed_calls.load(Ordering::SeqCst),
        0,
        "same head"
    );

    // New head; a.rs changed since.
    *env.world.head.lock().unwrap() = "head2".into();
    *env.world.changed.lock().unwrap() = vec!["a.rs".into()];
    env.get(&format!("/api/prs/{}", enc(BB1))).await;
    let files = env.viewed_of(BB1).await;
    assert_eq!(files[0], ("a.rs".into(), "dismissed".into()));
    assert_eq!(files[1], ("b.rs".into(), "viewed".into()));
    assert_eq!(files[2], ("huge.txt".into(), "unviewed".into()));
    // One diffstat call for the sha pair, then cached.
    env.viewed_of(BB1).await;
    assert_eq!(env.world.changed_calls.load(Ordering::SeqCst), 1);

    // Viewing the dismissed file again marks it at the new head; unviewing clears.
    let (_, v) = put("a.rs", true).await;
    assert_eq!(v["viewed"], "viewed");
    assert_eq!(env.viewed_of(BB1).await[0].1, "viewed");
    let (_, v) = put("b.rs", false).await;
    assert_eq!(v["viewed"], "unviewed");
    assert_eq!(env.viewed_of(BB1).await[1].1, "unviewed");
}

#[tokio::test]
async fn local_viewed_is_per_pr_and_github_keeps_its_native_state() {
    let env = start().await;
    let (s, _) = env
        .put(
            &format!("/api/prs/{}/viewed", enc(BB1)),
            &json!({"path": "a.rs", "viewed": true}),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(env.viewed_of(BB2).await[0].1, "unviewed");
    // GitHub (viewedFiles true) goes to the adapter, not to the local table.
    let (s, v) = env
        .put(
            &format!("/api/prs/{}/viewed", enc(GH_KEY)),
            &json!({"path": "a.rs", "viewed": true}),
        )
        .await;
    assert_eq!((s, v["viewed"].as_str()), (200, Some("viewed")));
    assert_eq!(
        env.viewed_of(GH_KEY).await[0].1,
        "unviewed",
        "the fake lists unviewed"
    );
}

// ---- tags ----

#[tokio::test]
async fn tags_crud_normalize_and_count() {
    let env = start().await;
    let (s, v) = env.get("/api/tags").await;
    assert_eq!((s, v["tags"].as_array().unwrap().len()), (200, 0));

    let (s, v) = env
        .put(
            &format!("/api/prs/{}/tags", enc(BB1)),
            &json!({"tags": ["  Urgent ", "urgent", "Needs work"]}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["tags"], json!(["Urgent", "Needs work"]));
    env.put(
        &format!("/api/prs/{}/tags", enc(GH_KEY)),
        &json!({"tags": ["URGENT"]}),
    )
    .await;

    let (_, v) = env.get("/api/tags").await;
    let tags = v["tags"].as_array().unwrap();
    assert_eq!(tags.len(), 2);
    let urgent = tags
        .iter()
        .find(|t| t["tag"].as_str().unwrap().eq_ignore_ascii_case("urgent"))
        .unwrap();
    assert_eq!(urgent["count"], 2, "case-insensitive grouping");
    // The split by forge comes from the pr_key prefix: one GitHub PR and one Bitbucket PR.
    assert_eq!(
        (urgent["github"].as_u64(), urgent["bitbucket"].as_u64()),
        (Some(1), Some(1))
    );

    // The detail and the inbox carry them.
    let (_, d) = env.get(&format!("/api/prs/{}", enc(BB1))).await;
    assert_eq!(d["localTags"], json!(["Urgent", "Needs work"]));
    assert_eq!(d["summary"]["localTags"], json!(["Urgent", "Needs work"]));
    let (_, inbox) = env.get("/api/inbox").await;
    let pr = |k: &str| {
        inbox["prs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["prKey"] == k)
            .unwrap()
            .clone()
    };
    assert_eq!(pr(BB1)["localTags"], json!(["Urgent", "Needs work"]));
    assert_eq!(pr(BB2)["localTags"], json!([]));

    // Replacing the list and clearing it.
    let (_, v) = env
        .put(
            &format!("/api/prs/{}/tags", enc(BB1)),
            &json!({"tags": ["Later"]}),
        )
        .await;
    assert_eq!(v["tags"], json!(["Later"]));
    env.put(&format!("/api/prs/{}/tags", enc(BB1)), &json!({"tags": []}))
        .await;
    let (_, d) = env.get(&format!("/api/prs/{}", enc(BB1))).await;
    assert_eq!(d["localTags"], json!([]));
}

#[tokio::test]
async fn tags_rename_and_delete_across_prs() {
    let env = start().await;
    for (key, tags) in [
        (BB1, json!(["Urgent", "Keep"])),
        (BB2, json!(["urgent"])),
        (GH_KEY, json!(["Other"])),
    ] {
        env.put(
            &format!("/api/prs/{}/tags", enc(key)),
            &json!({ "tags": tags }),
        )
        .await;
    }

    // Rename matches case-insensitively and touches every PR.
    let (s, v) = env
        .patch("/api/tags/URGENT", &json!({"name": " Hot "}))
        .await;
    assert_eq!((s, &v["prs"]), (200, &json!(2)), "{v}");
    let (_, d) = env.get(&format!("/api/prs/{}", enc(BB1))).await;
    assert_eq!(d["localTags"], json!(["Hot", "Keep"]));
    let (_, d) = env.get(&format!("/api/prs/{}", enc(BB2))).await;
    assert_eq!(d["localTags"], json!(["Hot"]));

    // Case-only change of the same tag is allowed.
    let (s, v) = env.patch("/api/tags/Hot", &json!({"name": "HOT"})).await;
    assert_eq!((s, &v["prs"]), (200, &json!(2)), "{v}");

    // Another existing tag: 409 tag_exists, nothing changed.
    let (s, v) = env.patch("/api/tags/HOT", &json!({"name": "keep"})).await;
    assert_eq!((s, &v["code"]), (409, &json!("tag_exists")), "{v}");
    let (_, d) = env.get(&format!("/api/prs/{}", enc(BB1))).await;
    assert_eq!(d["localTags"], json!(["HOT", "Keep"]));

    // Invalid name 400, unknown tag 404.
    for name in ["", "   ", &"x".repeat(33)] {
        let (s, _) = env.patch("/api/tags/HOT", &json!({"name": name})).await;
        assert_eq!(s, 400, "{name:?}");
    }
    let (s, _) = env.patch("/api/tags/nope", &json!({"name": "a"})).await;
    assert_eq!(s, 404);

    // Delete removes it everywhere.
    let (s, v) = env.delete("/api/tags/hot").await;
    assert_eq!((s, &v["prs"]), (200, &json!(2)), "{v}");
    let (s, _) = env.delete("/api/tags/hot").await;
    assert_eq!(s, 404);
    let (_, d) = env.get(&format!("/api/prs/{}", enc(BB1))).await;
    assert_eq!(d["localTags"], json!(["Keep"]));
    let (_, v) = env.get("/api/tags").await;
    assert_eq!(v["tags"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn tags_are_validated() {
    let env = start().await;
    let url = format!("/api/prs/{}/tags", enc(BB1));
    for bad in [
        json!({"tags": [""]}),
        json!({"tags": ["   "]}),
        json!({"tags": ["x".repeat(33)]}),
        json!({"tags": ["ok", "a\u{0}b"]}),
    ] {
        let (s, v) = env.put(&url, &bad).await;
        assert_eq!((s, v["code"].as_str()), (400, Some("badRequest")), "{bad}");
    }
    let (s, _) = env.put(&url, &json!({"tags": ["x".repeat(32)]})).await;
    assert_eq!(s, 200);
    // A PR the app does not know.
    let (s, _) = env
        .put(
            &format!(
                "/api/prs/{}/tags",
                enc("bitbucket:bitbucket.org/prr-sandbox/other#9")
            ),
            &json!({"tags": ["a"]}),
        )
        .await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn inbox_filters_by_repeatable_tag_any_match() {
    let env = start().await;
    env.put(
        &format!("/api/prs/{}/tags", enc(BB1)),
        &json!({"tags": ["alpha"]}),
    )
    .await;
    env.put(
        &format!("/api/prs/{}/tags", enc(BB2)),
        &json!({"tags": ["Beta", "gamma"]}),
    )
    .await;
    env.put(
        &format!("/api/prs/{}/tags", enc(GH_KEY)),
        &json!({"tags": ["delta"]}),
    )
    .await;

    let keys = |v: &Value| -> Vec<String> {
        let mut k: Vec<String> = v["prs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["prKey"].as_str().unwrap().to_owned())
            .collect();
        k.sort();
        k
    };
    let (_, all) = env.get("/api/inbox").await;
    assert_eq!(keys(&all).len(), 3);
    let (_, one) = env.get("/api/inbox?tag=ALPHA").await;
    assert_eq!(keys(&one), [BB1]);
    let (_, any) = env.get("/api/inbox?tag=alpha&tag=beta").await;
    assert_eq!(keys(&any), [BB1, BB2]);
    // Spaces and encoding.
    env.put(
        &format!("/api/prs/{}/tags", enc(BB2)),
        &json!({"tags": ["needs work"]}),
    )
    .await;
    let (_, enc_q) = env.get("/api/inbox?tag=Needs%20Work").await;
    assert_eq!(keys(&enc_q), [BB2]);
    let (_, none) = env.get("/api/inbox?tag=nothing").await;
    assert!(keys(&none).is_empty());
    // Counts follow the filter; the tags stay on the rows.
    assert_eq!(none["sectionCounts"]["watched"], 0);
    assert_eq!(one["sectionCounts"]["watched"], 1);
    assert_eq!(one["prs"][0]["localTags"], json!(["alpha"]));
    // An empty `tag=` filters nothing.
    let (_, empty) = env.get("/api/inbox?tag=").await;
    assert_eq!(keys(&empty).len(), 3);
}

// ---- tasks ----

#[tokio::test]
async fn task_routes_round_trip_with_audit_rows() {
    let env = start().await;
    let base = format!("/api/prs/{}/tasks", enc(BB1));
    let (s, t) = env
        .post(&base, &json!({"body": "Fix the thing", "commentId": "55"}))
        .await;
    assert_eq!(s, 200, "{t}");
    assert_eq!(
        (t["state"].as_str(), t["commentId"].as_str()),
        (Some("open"), Some("55"))
    );
    let id = t["id"].as_str().unwrap().to_owned();

    // The detail lists it.
    let (_, d) = env.get(&format!("/api/prs/{}", enc(BB1))).await;
    assert_eq!(d["taskCount"], 1);
    assert_eq!(d["tasks"][0]["body"], "Fix the thing");

    let item = format!("{base}/{id}");
    let (s, t) = env.patch(&item, &json!({"state": "resolved"})).await;
    assert_eq!((s, t["state"].as_str()), (200, Some("resolved")));
    let (s, t) = env.patch(&item, &json!({"state": "open"})).await;
    assert_eq!((s, t["state"].as_str()), (200, Some("open")));
    let (s, t) = env.patch(&item, &json!({"body": "Fix it properly"})).await;
    assert_eq!((s, t["body"].as_str()), (200, Some("Fix it properly")));
    let (s, v) = env.delete(&item).await;
    assert_eq!((s, v["ok"].as_bool()), (200, Some(true)));
    assert_eq!(env.world.tasks.lock().unwrap().len(), 0);

    // One audit row per action, forge from the PR key, never the task text.
    let rows = env.audit().await;
    let mut actions: Vec<&str> = rows.iter().map(|r| r["action"].as_str().unwrap()).collect();
    actions.reverse();
    assert_eq!(
        actions,
        [
            "task.create",
            "task.resolve",
            "task.reopen",
            "task.edit",
            "task.delete"
        ]
    );
    for r in &rows {
        assert_eq!(r["forge"], "bitbucket");
        assert_eq!(r["prKey"], BB1);
        assert_eq!(r["result"], "ok");
        assert!(!r["summary"].as_str().unwrap().contains("Fix"));
    }
}

#[tokio::test]
async fn task_input_is_validated() {
    let env = start().await;
    let base = format!("/api/prs/{}/tasks", enc(BB1));
    let (s, _) = env.post(&base, &json!({"body": "   "})).await;
    assert_eq!(s, 400);
    let (s, t) = env.post(&base, &json!({"body": "one"})).await;
    assert_eq!(s, 200);
    let item = format!("{base}/{}", t["id"].as_str().unwrap());
    for bad in [
        json!({}),
        json!({"state": "open", "body": "x"}),
        json!({"body": ""}),
    ] {
        let (s, _) = env.patch(&item, &bad).await;
        assert_eq!(s, 400, "{bad}");
    }
    let (s, _) = env
        .patch(&format!("{base}/999"), &json!({"state": "resolved"}))
        .await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn tasks_are_not_available_without_the_cap() {
    let env = start().await;
    let base = format!("/api/prs/{}/tasks", enc(GH_KEY));
    let (s, v) = env.post(&base, &json!({"body": "nope"})).await;
    assert_eq!((s, v["code"].as_str()), (404, Some("unsupported")));
    let (s, _) = env
        .patch(&format!("{base}/1"), &json!({"state": "resolved"}))
        .await;
    assert_eq!(s, 404);
    let (s, _) = env.delete(&format!("{base}/1")).await;
    assert_eq!(s, 404);
    assert!(env.audit().await.is_empty());
}

#[tokio::test]
async fn failed_task_write_is_audited_as_failed() {
    let env = start().await;
    env.world.fail_tasks.store(true, Ordering::SeqCst);
    let (s, v) = env
        .post(
            &format!("/api/prs/{}/tasks", enc(BB1)),
            &json!({"body": "x"}),
        )
        .await;
    assert_eq!(s, 502, "{v}");
    let rows = env.audit().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["action"], "task.create");
    assert_eq!(rows[0]["result"], "failed");
    assert_eq!(rows[0]["forge"], "bitbucket");
}
