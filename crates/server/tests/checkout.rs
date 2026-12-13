//! Checkout mode routes (M8 spec 4.5, 4.6, 4.8, 4.9) against the fake GitHub and real git.

mod common;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use httpmock::{Method, Mock};
use prr_core::db::Db;
use prr_core::model::Forge;
use prr_core::secrets::{MemoryStore, SecretStore};
use prr_core::settings::{CheckoutSettings, Settings};
use prr_server::checkout::{CheckoutRequest, DetectedCheckout, WorktreeManager};
use prr_server::{Asset, AssetSource, ServerConfig, serve};
use prr_testkit::review::PR1_HEAD;
use prr_testkit::{CLASSIC_TOKEN, FakeGitHub};
use reqwest::Client;
use serde_json::{Value, json};

use common::{GitFx, fixture};

const SESSION: &str = "session-token-FAKE";
const OWNER: &str = "ianwijma";
const REPO: &str = "prr-sandbox";
const KEY: &str = "github:github.com/ianwijma/prr-sandbox#1";

struct NoAssets;
impl AssetSource for NoAssets {
    fn get(&self, _path: &str) -> Option<Asset> {
        None
    }
}

#[derive(Debug, Clone)]
struct Shared(Arc<MemoryStore>);

impl SecretStore for Shared {
    fn get(&self, key: &str) -> prr_core::secrets::SecretResult<Option<String>> {
        self.0.get(key)
    }
    fn set(&self, key: &str, value: &str) -> prr_core::secrets::SecretResult<()> {
        self.0.set(key, value)
    }
    fn delete(&self, key: &str) -> prr_core::secrets::SecretResult<()> {
        self.0.delete(key)
    }
    fn kind(&self) -> prr_core::secrets::StoreKind {
        prr_core::secrets::StoreKind::Memory
    }
}

struct Env {
    addr: SocketAddr,
    c: Client,
    db: Db,
    wt: WorktreeManager,
    fx: GitFx,
    fake: FakeGitHub,
    repo_id: i64,
    _dir: tempfile::TempDir,
}

fn enc(key: &str) -> String {
    key.replace(':', "%3A")
        .replace('/', "%2F")
        .replace('#', "%23")
}

async fn start(detected: bool) -> Env {
    let fake = FakeGitHub::start().await;
    let dir = tempfile::tempdir().unwrap();
    let paths = prr_core::paths::Paths::new(dir.path());
    let db = Db::open_in_memory().await.unwrap();
    let fx = fixture(OWNER, REPO, 1);
    let wt = WorktreeManager::new(dir.path().join("cache/prr/worktrees"))
        .with_git(prr_server::checkout::Git {
            allow_local_remotes: true,
            ..Default::default()
        })
        .with_free_space(Arc::new(|_| Ok(u64::MAX / 2)))
        .with_sparse_threshold(0);
    let mut cfg = ServerConfig::new(0, SESSION.into(), Arc::new(NoAssets), paths, db.clone());
    cfg.secrets = Some(Box::new(Shared(Arc::new(MemoryStore::new()))));
    cfg.github_api_url = Some(fake.base_url());
    cfg.cache_dir = Some(dir.path().join("cache"));
    cfg.worktrees = Some(wt.clone());
    if detected {
        cfg.detected_checkout = Some(DetectedCheckout {
            toplevel: fx.user.clone(),
            remotes: vec![(
                "origin".into(),
                format!("https://github.com/{OWNER}/{REPO}.git"),
            )],
        });
    }
    let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();
    let mut env = Env {
        addr,
        c: Client::new(),
        db,
        wt,
        fx,
        fake,
        repo_id: 0,
        _dir: dir,
    };
    let (s, v) = env
        .send(
            env.req(reqwest::Method::POST, "/api/accounts/github")
                .json(&json!({ "token": CLASSIC_TOKEN })),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let account = env.db.list_accounts().await.unwrap().remove(0);
    env.db
        .replace_watched_repos(
            account.id,
            vec![prr_core::db::NewWatchedRepo {
                owner: OWNER.into(),
                repo: REPO.into(),
                enabled: true,
            }],
        )
        .await
        .unwrap();
    env.repo_id = env.db.list_watched_repos(account.id).await.unwrap()[0].id;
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

    async fn status(&self) -> Value {
        let (s, v) = self.get(&format!("/api/prs/{}/checkout", enc(KEY))).await;
        assert_eq!(s, 200, "{v}");
        v
    }

    async fn put_path(&self, path: Option<&str>) -> (u16, Value) {
        self.send(
            self.req(
                reqwest::Method::PUT,
                &format!("/api/watched-repos/{}/checkout-path", self.repo_id),
            )
            .json(&json!({ "path": path })),
        )
        .await
    }

    async fn repos(&self) -> Value {
        let (s, v) = self.get("/api/checkout/repos").await;
        assert_eq!(s, 200, "{v}");
        v[0].clone()
    }

    fn request(&self) -> CheckoutRequest {
        CheckoutRequest {
            pr_key: KEY.into(),
            forge: Forge::Github,
            host: "github.com".into(),
            owner: OWNER.into(),
            repo: REPO.into(),
            number: 1,
            head_sha: self.fx.head.clone(),
            head_branch: "pr".into(),
            source_repo: None,
            checkout_path: self.fx.user.clone(),
            changed_paths: vec!["src/lib.rs".into()],
        }
    }

    /// A worktree on disk for the PR (the lease is dropped at once).
    async fn make_worktree(&self) {
        self.db
            .set_checkout_path(self.repo_id, self.fx.user.to_str())
            .await
            .unwrap();
        let lease = self.wt.acquire(self.request()).await.unwrap();
        assert!(lease.sparse);
        drop(lease);
        assert!(self.wt.exists(KEY));
    }

    async fn wait_gone(&self) {
        for _ in 0..100 {
            if !self.wt.exists(KEY) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("worktree was not removed");
    }
}

fn gql_ok(data: &Value) -> Value {
    json!({ "data": data })
}

async fn mount<'a>(fake: &'a FakeGitHub, op: &'static str, answer: Value) -> Mock<'a> {
    fake.server()
        .mock_async(move |when, then| {
            when.method(Method::POST).path("/graphql").body_includes(op);
            then.status(200)
                .header("content-type", "application/json")
                .json_body(answer);
        })
        .await
}

// ---- 4.5 ----

#[tokio::test]
async fn status_is_api_without_a_path() {
    let env = start(false).await;
    let v = env.status().await;
    assert_eq!(v["mode"], "api");
    assert_eq!(
        v["reason"],
        format!("no local checkout set for {OWNER}/{REPO}")
    );
    assert_eq!(v["sparse"], false);
    assert!(v["path"].is_null());
    let (s, _) = env.get("/api/prs/not-a-key/checkout").await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn status_is_checkout_with_a_mapped_clone_then_follows_the_switch_and_failures() {
    let env = start(false).await;
    let (s, v) = env.put_path(env.fx.user.to_str()).await;
    assert_eq!(s, 200, "{v}");
    let top = v["path"].as_str().unwrap().to_owned();

    let v = env.status().await;
    assert_eq!(v["mode"], "checkout", "{v}");
    assert!(v["reason"].is_null());
    assert_eq!(v["sparse"], false);
    assert_eq!(v["path"], top);

    // A recorded failure wins over the cheap prediction.
    env.wt.note_failure(KEY, "fetch failed: boom");
    let v = env.status().await;
    assert_eq!(v["mode"], "api");
    assert_eq!(v["reason"], "fetch failed: boom");
    assert_eq!(v["path"], top);

    // A successful run (it clears the reason) leaves a worktree: it reports its shape.
    env.make_worktree().await;
    let v = env.status().await;
    assert_eq!(v["mode"], "checkout", "{v}");
    assert_eq!(v["sparse"], true);

    // A later failure (e.g. fetch of a new head) wins over the old worktree.
    env.wt.note_failure(KEY, "fetch failed: new head");
    let v = env.status().await;
    assert_eq!(v["mode"], "api", "{v}");
    assert_eq!(v["reason"], "fetch failed: new head");
    assert_eq!(v["sparse"], false);
    env.make_worktree().await;

    // The global switch decides first.
    Settings::set_checkout(
        &env.db,
        &CheckoutSettings {
            enabled: false,
            ..CheckoutSettings::default()
        },
    )
    .await
    .unwrap();
    let v = env.status().await;
    assert_eq!(v["mode"], "api");
    assert_eq!(v["reason"], "Checkout mode is off");
}

#[tokio::test]
async fn status_is_api_when_the_path_is_no_longer_a_clone() {
    let env = start(false).await;
    env.db
        .set_checkout_path(env.repo_id, Some("/nonexistent/prr-clone"))
        .await
        .unwrap();
    let v = env.status().await;
    assert_eq!(v["mode"], "api");
    assert_eq!(
        v["reason"],
        "checkout path /nonexistent/prr-clone is not a git repository"
    );
}

#[tokio::test]
async fn a_corrected_path_forgets_the_recorded_failure_and_a_busy_worktree_is_not_recorded() {
    let env = start(false).await;
    let (s, _) = env.put_path(env.fx.user.to_str()).await;
    assert_eq!(s, 200);
    env.wt
        .note_failure(KEY, "checkout path /old is not a git repository");
    assert_eq!(env.status().await["mode"], "api");

    // Setting the path again clears what was recorded for the old one.
    let (s, _) = env.put_path(env.fx.user.to_str()).await;
    assert_eq!(s, 200);
    let v = env.status().await;
    assert_eq!(v["mode"], "checkout", "{v}");

    // A run that finds the worktree busy with another shape leaves no lasting reason.
    let lease = env.wt.acquire(env.request()).await.unwrap();
    let mut other = env.request();
    other.changed_paths = vec!["docs/x.md".into()];
    let reason = env.wt.acquire(other).await.unwrap_err();
    assert!(
        reason.starts_with("worktree in use by another run"),
        "{reason}"
    );
    drop(lease);
    let v = env.status().await;
    assert_eq!(v["mode"], "checkout", "{v}");
    assert!(v["reason"].is_null());
}

// ---- 4.6 ----

#[tokio::test]
async fn repos_list_offers_the_detected_clone_and_put_validates() {
    let env = start(true).await;
    let r = env.repos().await;
    assert_eq!(r["repoId"], env.repo_id);
    assert_eq!(r["forge"], "github");
    assert_eq!(r["owner"], OWNER);
    assert!(r["checkoutPath"].is_null());
    assert_eq!(r["detectedPath"], env.fx.user.to_str().unwrap());
    assert_eq!(r["mode"], "api");
    assert_eq!(
        r["reason"],
        format!("no local checkout set for {OWNER}/{REPO}")
    );

    // Not a git repository.
    let plain = tempfile::tempdir().unwrap();
    let (s, v) = env.put_path(plain.path().to_str()).await;
    assert_eq!(s, 400);
    assert_eq!(
        v["error"],
        format!(
            "checkout path {} is not a git repository",
            plain.path().display()
        )
    );
    // A clone of another repo.
    let other = fixture("someone", "else", 1);
    let (s, v) = env.put_path(other.user.to_str()).await;
    assert_eq!(s, 400);
    let msg = v["error"].as_str().unwrap();
    assert!(
        msg.contains("matches github.com/ianwijma/prr-sandbox"),
        "{msg}"
    );
    // A relative path.
    let (s, _) = env.put_path(Some("relative/clone")).await;
    assert_eq!(s, 400);
    assert!(env.repos().await["checkoutPath"].is_null());

    // A sub directory of the clone stores the toplevel.
    let sub = env.fx.user.join("src");
    let (s, v) = env.put_path(sub.to_str()).await;
    assert_eq!(s, 200, "{v}");
    let top = std::fs::canonicalize(&env.fx.user).unwrap();
    assert_eq!(
        std::fs::canonicalize(v["path"].as_str().unwrap()).unwrap(),
        top
    );
    let r = env.repos().await;
    assert_eq!(r["checkoutPath"], v["path"]);
    assert!(
        r["detectedPath"].is_null(),
        "offered only while no path is set"
    );
    assert_eq!(r["mode"], "checkout");
    assert!(r["reason"].is_null());

    // null clears it.
    let (s, v) = env.put_path(None).await;
    assert_eq!(s, 200, "{v}");
    let r = env.repos().await;
    assert!(r["checkoutPath"].is_null());
    assert_eq!(r["detectedPath"], env.fx.user.to_str().unwrap());

    let (s, _) = env
        .send(
            env.req(
                reqwest::Method::PUT,
                "/api/watched-repos/9999/checkout-path",
            )
            .json(&json!({ "path": null })),
        )
        .await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn repos_list_marks_sparse_worktrees() {
    let env = start(false).await;
    assert_eq!(env.repos().await["sparse"], false);
    env.make_worktree().await;
    assert_eq!(env.repos().await["sparse"], true);
}

// ---- 4.9 ----

#[tokio::test]
async fn worktrees_usage_then_clear() {
    let env = start(false).await;
    let (s, v) = env.get("/api/worktrees").await;
    assert_eq!(s, 200);
    assert_eq!(v["count"], 0);
    assert_eq!(v["bytes"], 0);
    assert!(v["root"].as_str().unwrap().ends_with("prr/worktrees"));

    env.make_worktree().await;
    let (_, v) = env.get("/api/worktrees").await;
    assert_eq!(v["count"], 1);
    assert!(v["bytes"].as_u64().unwrap() > 0);

    let (s, v) = env
        .send(env.req(reqwest::Method::DELETE, "/api/worktrees"))
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["removed"], 1);
    assert_eq!(v["skippedInUse"], 0);
    assert!(v["bytesFreed"].as_u64().unwrap() > 0);
    assert!(!env.wt.exists(KEY));
    let (_, v) = env.get("/api/worktrees").await;
    assert_eq!(v["count"], 0);

    // The user's clone keeps its files and stays a work tree.
    assert!(env.fx.user.join("src/lib.rs").is_file());
}

#[tokio::test]
async fn clear_skips_a_worktree_a_run_holds() {
    let env = start(false).await;
    env.make_worktree().await;
    let lease = env.wt.acquire(env.request()).await.unwrap();
    let (_, v) = env
        .send(env.req(reqwest::Method::DELETE, "/api/worktrees"))
        .await;
    assert_eq!(v["removed"], 0);
    assert_eq!(v["skippedInUse"], 1);
    assert!(env.wt.exists(KEY));
    drop(lease);
}

#[tokio::test]
async fn mutating_routes_need_the_session() {
    let env = start(false).await;
    let r = env
        .c
        .delete(format!("http://{}/api/worktrees", env.addr))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_client_error(), "{}", r.status());
}

#[tokio::test]
async fn discover_finds_the_clone_and_the_folder_browser_lists_dirs() {
    let env = start(false).await;
    // A scan root that holds the user's clone (the fixture dir) next to a plain folder.
    let root = env.fx.user.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(root.join("plain")).unwrap();
    let (s, v) = env
        .send(
            env.req(reqwest::Method::POST, "/api/checkout/discover")
                .json(&json!({ "roots": [root.to_str().unwrap(), "relative"] })),
        )
        .await;
    assert_eq!(s, 400, "{v}");
    let (s, v) = env
        .send(
            env.req(reqwest::Method::POST, "/api/checkout/discover")
                .json(&json!({ "roots": [root.to_str().unwrap()] })),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let hits: Vec<_> = v["suggestions"].as_array().unwrap().iter().collect();
    assert!(
        hits.iter().any(
            |h| h["watchedRepoId"] == env.repo_id && h["path"] == env.fx.user.to_str().unwrap()
        ),
        "{v}"
    );
    assert!(v["reposFound"].as_u64().unwrap() >= 1);
    assert_eq!(v["truncated"], false);
    // Nothing is stored by a scan.
    assert!(env.repos().await["checkoutPath"].is_null());

    let enc_path = root.to_str().unwrap().replace('/', "%2F");
    let (s, v) = env.get(&format!("/api/fs/dirs?path={enc_path}")).await;
    assert_eq!(s, 200, "{v}");
    let dirs = v["dirs"].as_array().unwrap();
    let user_name = env.fx.user.file_name().unwrap().to_str().unwrap();
    assert!(
        dirs.iter()
            .any(|d| d["name"] == user_name && d["isGit"] == true),
        "{v}"
    );
    assert!(
        dirs.iter()
            .any(|d| d["name"] == "plain" && d["isGit"] == false)
    );
    assert!(v["parent"].is_string());
    // Default path is the home folder; non-folders and relative paths are 400.
    let (s, _) = env.get("/api/fs/dirs").await;
    assert!(s == 200 || s == 400);
    let (s, _) = env.get("/api/fs/dirs?path=relative").await;
    assert_eq!(s, 400);
    let file = format!("{enc_path}%2Fplain%2Fnope");
    let (s, _) = env.get(&format!("/api/fs/dirs?path={file}")).await;
    assert_eq!(s, 400);
    // Both routes need the session.
    let r = env
        .c
        .get(format!("http://{}/api/fs/dirs", env.addr))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_client_error(), "{}", r.status());
    let r = env
        .c
        .post(format!("http://{}/api/checkout/discover", env.addr))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_client_error(), "{}", r.status());
}

// ---- 4.8 ----

#[tokio::test]
async fn merging_removes_the_worktree() {
    let env = start(false).await;
    env.make_worktree().await;
    mount(
        &env.fake,
        "mutation MergePr",
        gql_ok(&json!({"mergePullRequest": {"pullRequest": {
            "id": "PR_kwDOSandbox0001", "state": "MERGED", "url": "u",
            "isCrossRepository": false, "headRef": {"id": "REF_1"}
        }}})),
    )
    .await;
    mount(
        &env.fake,
        "mutation DeleteRef",
        gql_ok(&json!({"deleteRef": {"clientMutationId": null}})),
    )
    .await;
    let (s, v) = env
        .send(
            env.req(
                reqwest::Method::POST,
                &format!("/api/prs/{}/merge", enc(KEY)),
            )
            .json(&json!({
                "method": "squash", "commitHeadline": "Title (#1)", "commitBody": "body",
                "deleteBranch": true, "expectedHeadSha": PR1_HEAD,
            })),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    env.wait_gone().await;
}

#[tokio::test]
async fn closing_removes_the_worktree_and_reopening_does_not() {
    let env = start(false).await;
    env.make_worktree().await;
    mount(
        &env.fake,
        "mutation ReopenPr",
        gql_ok(&json!({"reopenPullRequest": {"pullRequest": {"id": "x", "state": "OPEN"}}})),
    )
    .await;
    let state = |action: &str| {
        env.send(
            env.req(
                reqwest::Method::POST,
                &format!("/api/prs/{}/state", enc(KEY)),
            )
            .json(&json!({ "action": action })),
        )
    };
    let (s, _) = state("reopen").await;
    assert_eq!(s, 200);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(env.wt.exists(KEY), "reopen keeps the worktree");

    mount(
        &env.fake,
        "mutation ClosePr",
        gql_ok(&json!({"closePullRequest": {"pullRequest": {"id": "x", "state": "CLOSED"}}})),
    )
    .await;
    let (s, _) = state("close").await;
    assert_eq!(s, 200);
    env.wait_gone().await;
}
