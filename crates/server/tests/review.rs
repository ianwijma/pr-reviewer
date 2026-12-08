//! Review API integration tests (M2 spec T3) against the fake GitHub.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use httpmock::{HttpMockRequest, HttpMockResponse, Method, MockServer};
use prr_core::db::Db;
use prr_core::secrets::{MemoryStore, SecretStore};
use prr_server::{Asset, AssetSource, ServerConfig, serve};
use prr_testkit::review::{PR1_HEAD, PR1_REVIEWED_SHA, PR2_HEAD, PR2_REVIEWED_SHA, detail_node};
use prr_testkit::{CLASSIC_TOKEN, FakeGitHub, RESET_EPOCH};
use reqwest::Client;
use serde_json::{Value, json};

const SESSION: &str = "session-token-FAKE";
const SANDBOX1: &str = "github:github.com/ianwijma/prr-sandbox#1";
const SANDBOX2: &str = "github:github.com/ianwijma/prr-sandbox#2";
const SANDBOX3: &str = "github:github.com/ianwijma/prr-sandbox#3";
const WIDGETS: &str = "github:github.com/acme/widgets#12";

struct NoAssets;
impl AssetSource for NoAssets {
    fn get(&self, _path: &str) -> Option<Asset> {
        None
    }
}

struct Env {
    addr: SocketAddr,
    c: Client,
    db: Db,
    store: Arc<MemoryStore>,
    bodies: Mutex<Vec<String>>,
    _dir: tempfile::TempDir,
}

async fn start(github: &str) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let paths = prr_core::paths::Paths::new(dir.path());
    let db = Db::open_in_memory().await.unwrap();
    let store = Arc::new(MemoryStore::new());
    let mut cfg = ServerConfig::new(0, SESSION.into(), Arc::new(NoAssets), paths, db.clone());
    cfg.secrets = Some(Box::new(Shared(store.clone())));
    cfg.github_api_url = Some(github.to_owned());
    let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();
    Env {
        addr,
        c: Client::new(),
        db,
        store,
        bodies: Mutex::new(Vec::new()),
        _dir: dir,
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
        self.bodies.lock().unwrap().push(text.clone());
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

    async fn put(&self, path: &str, body: &Value) -> (u16, Value) {
        self.send(self.req(reqwest::Method::PUT, path).json(body))
            .await
    }

    async fn post(&self, path: &str, body: &Value) -> (u16, Value) {
        self.send(self.req(reqwest::Method::POST, path).json(body))
            .await
    }

    async fn connect(&self) {
        let (s, v) = self
            .post("/api/accounts/github", &json!({ "token": CLASSIC_TOKEN }))
            .await;
        assert_eq!(s, 200, "{v}");
        // The sandbox repository is a connected one; others are not (spec 5.5).
        let account = self.db.list_accounts().await.unwrap().remove(0);
        self.db
            .replace_watched_repos(
                account.id,
                vec![prr_core::db::NewWatchedRepo {
                    owner: "ianwijma".into(),
                    repo: "prr-sandbox".into(),
                    enabled: true,
                }],
            )
            .await
            .unwrap();
    }

    /// The sync that `connect` triggers fills the inbox cache.
    async fn wait_for_inbox_cache(&self) {
        let account = self.db.list_accounts().await.unwrap().remove(0);
        for _ in 0..100 {
            if !self.db.list_pr_cache(account.id).await.unwrap().is_empty() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("the inbox cache stayed empty");
    }

    async fn forget_inbox_cache(&self) {
        let account = self.db.list_accounts().await.unwrap().remove(0);
        self.db
            .delete_pr_cache_by_account(account.id)
            .await
            .unwrap();
    }

    async fn files(&self, key: &str, range: &str) -> (u16, Value) {
        self.get(&format!("/api/prs/{}/files?range={range}", enc(key)))
            .await
    }

    async fn set_viewed(&self, key: &str, path: &str, viewed: bool) -> (u16, Value) {
        self.put(
            &format!("/api/prs/{}/viewed", enc(key)),
            &json!({ "path": path, "viewed": viewed }),
        )
        .await
    }
}

async fn ready() -> (FakeGitHub, Env) {
    let fake = FakeGitHub::start().await;
    let env = start(&fake.base_url()).await;
    env.connect().await;
    (fake, env)
}

fn viewed_of(files: &Value, path: &str) -> String {
    files["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == path)
        .unwrap_or_else(|| panic!("no {path}"))["viewed"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn detail_returns_the_pr_and_marks_it_opened() {
    let (_fake, env) = ready().await;
    assert!(env.db.get_pr_local(SANDBOX1).await.unwrap().is_none());
    let (s, d) = env.get(&format!("/api/prs/{}", enc(SANDBOX1))).await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(d["headSha"], PR1_HEAD);
    assert_eq!(d["viewer"], "ianwijma");
    assert_eq!(d["summary"]["prKey"], SANDBOX1);
    assert_eq!(d["myLastReviewSha"], PR1_REVIEWED_SHA);
    assert_eq!(d["threads"].as_array().unwrap().len(), 4);
    assert_eq!(d["checks"].as_array().unwrap().len(), 7);
    assert_eq!(d["mergeState"], "blocked");
    assert_eq!(d["reviewers"][0]["isMe"], true);
    let local = env.db.get_pr_local(SANDBOX1).await.unwrap().unwrap();
    assert!(local.last_opened_at.is_some());
}

#[tokio::test]
async fn bad_keys_and_unknown_prs_are_404() {
    let (_fake, env) = ready().await;
    for key in [
        "nonsense".to_owned(),
        enc("github:github.com/ianwijma/prr-sandbox#abc"),
        enc("github:ghe.example.com/ianwijma/prr-sandbox#1"),
        enc("github:github.com/../x#1"),
        enc("github:github.com/ianwijma/prr-sandbox#99"),
        enc("github:github.com/ianwijma/no-such-repo#1"),
    ] {
        let (s, v) = env.get(&format!("/api/prs/{key}")).await;
        assert_eq!(s, 404, "{key}: {v}");
        assert_eq!(v["code"], "notFound");
        let (s, _) = env.get(&format!("/api/prs/{key}/files")).await;
        assert_eq!(s, 404, "{key} files");
        let (s, _) = env
            .put(
                &format!("/api/prs/{key}/viewed"),
                &json!({"path": "a", "viewed": true}),
            )
            .await;
        assert_eq!(s, 404, "{key} viewed");
    }
}

#[tokio::test]
async fn a_repo_the_account_has_not_connected_is_404() {
    let (_fake, env) = ready().await;
    // The fake serves acme/widgets#12 (a review request), but the repo is not watched. Once the
    // inbox cache no longer holds it, the review routes say 404 although GitHub would answer.
    env.wait_for_inbox_cache().await;
    env.forget_inbox_cache().await;
    let (s, v) = env.get(&format!("/api/prs/{}", enc(WIDGETS))).await;
    assert_eq!(s, 404, "{v}");
    assert_eq!(v["code"], "notFound");
    let (s, _) = env.files(WIDGETS, "all").await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn a_pr_in_the_inbox_cache_loads_and_stays_reachable_after_it_left() {
    let (_fake, env) = ready().await;
    env.wait_for_inbox_cache().await;
    // Unwatched repo, but the PR is in the inbox cache.
    let (s, v) = env.get(&format!("/api/prs/{}", enc(WIDGETS))).await;
    assert_eq!(s, 200, "{v}");
    // The next sync drops it from the inbox; it was opened here, so it stays reachable.
    env.forget_inbox_cache().await;
    let (s, v) = env.get(&format!("/api/prs/{}", enc(WIDGETS))).await;
    assert_eq!(s, 200, "{v}");
    let (s, v) = env.files(WIDGETS, "all").await;
    assert_eq!(s, 200, "{v}");
}

#[tokio::test]
async fn without_an_account_the_routes_say_so() {
    let fake = FakeGitHub::start().await;
    let env = start(&fake.base_url()).await;
    let (s, v) = env.get(&format!("/api/prs/{}", enc(SANDBOX1))).await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["code"], "noAccount");
}

#[tokio::test]
async fn files_all_and_since_review() {
    let (_fake, env) = ready().await;
    let (s, all) = env.files(SANDBOX1, "all").await;
    assert_eq!(s, 200, "{all}");
    assert_eq!(all["files"].as_array().unwrap().len(), 12);
    assert_eq!(all["shown"], 12);
    assert_eq!(all["changedFiles"], 12);
    assert_eq!(all["headSha"], PR1_HEAD);
    assert_eq!(all["range"]["kind"], "all");
    // The default range is all.
    let (_, dflt) = env.get(&format!("/api/prs/{}/files", enc(SANDBOX1))).await;
    assert_eq!(dflt, all);

    let (s, since) = env.files(SANDBOX1, "sinceReview").await;
    assert_eq!(s, 200, "{since}");
    assert_eq!(since["files"].as_array().unwrap().len(), 2);
    assert_eq!(since["range"]["kind"], "sinceReview");
    assert_eq!(since["range"]["fromSha"], PR1_REVIEWED_SHA);
    assert_eq!(since["range"]["compareStatus"], "ahead");
    assert_eq!(since["changedFiles"], 12, "the PR total, not the range");
    assert_eq!(since["files"][0]["viewed"], "unviewed");

    // The large PR: 3 of 3,200 files, a file without patch.
    let (s, big) = env.files(SANDBOX2, "all").await;
    assert_eq!(s, 200);
    assert_eq!(big["shown"], 3);
    assert_eq!(big["changedFiles"], 3200);
    assert_eq!(big["headSha"], PR2_HEAD);
    let trunc = big["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == "data/huge.json")
        .unwrap();
    assert_eq!(trunc["truncated"], true);
    assert!(trunc.get("patch").is_none_or(Value::is_null));
    let (_, s2) = env.files(SANDBOX2, "sinceReview").await;
    assert_eq!(s2["range"]["fromSha"], PR2_REVIEWED_SHA);
}

#[tokio::test]
async fn since_review_needs_a_base() {
    let (_fake, env) = ready().await;
    let (s, v) = env.files(SANDBOX3, "sinceReview").await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["code"], "noReviewBase");
    let (s, v) = env.files(SANDBOX1, "bogus").await;
    assert_eq!(s, 400, "{v}");
}

#[tokio::test]
async fn files_are_cached_per_head_and_range() {
    let (fake, env) = ready().await;
    let (_, first) = env.files(SANDBOX1, "all").await;
    assert_eq!(viewed_of(&first, "Cargo.lock"), "unviewed");
    // Change the forge behind the server's back: a cached answer stays.
    let r = reqwest::Client::new()
        .post(format!("{}/graphql", fake.base_url()))
        .json(&json!({
            "query": "mutation MarkViewed($pr: ID!, $path: String!) { x }",
            "variables": {"pr": "PR_kwDOSandbox0001", "path": "Cargo.lock"}
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    // A detail call (same head) does not drop the cache either.
    env.get(&format!("/api/prs/{}", enc(SANDBOX1))).await;
    let (_, second) = env.files(SANDBOX1, "all").await;
    assert_eq!(
        viewed_of(&second, "Cargo.lock"),
        "unviewed",
        "served from cache"
    );
    // Another range is another entry, fetched fresh.
    let (_, since) = env.files(SANDBOX1, "sinceReview").await;
    assert_eq!(since["files"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn viewed_put_reflects_in_the_next_files_call() {
    let (fake, env) = ready().await;
    let (_, before) = env.files(SANDBOX1, "all").await;
    assert_eq!(viewed_of(&before, "Cargo.lock"), "unviewed");
    assert_eq!(viewed_of(&before, "docs/decisions.md"), "viewed");
    assert_eq!(viewed_of(&before, "crates/server/src/lib.rs"), "dismissed");

    let (s, v) = env.set_viewed(SANDBOX1, "Cargo.lock", true).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v, json!({"path": "Cargo.lock", "viewed": "viewed"}));
    let (_, after) = env.files(SANDBOX1, "all").await;
    assert_eq!(viewed_of(&after, "Cargo.lock"), "viewed");

    let (s, v) = env.set_viewed(SANDBOX1, "docs/decisions.md", false).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["viewed"], "unviewed");
    let (_, after) = env.files(SANDBOX1, "all").await;
    assert_eq!(viewed_of(&after, "docs/decisions.md"), "unviewed");
    assert_eq!(viewed_of(&after, "Cargo.lock"), "viewed");

    // The forge holds the state: a second server over the same fake agrees.
    let other = start(&fake.base_url()).await;
    other.connect().await;
    let (_, fresh) = other.files(SANDBOX1, "all").await;
    assert_eq!(viewed_of(&fresh, "Cargo.lock"), "viewed");
    assert_eq!(viewed_of(&fresh, "docs/decisions.md"), "unviewed");

    // Unknown file: GitHub says not found.
    let (s, _) = env.set_viewed(SANDBOX1, "nope.rs", true).await;
    assert_eq!(s, 404);
    let (s, _) = env.set_viewed(SANDBOX1, "", true).await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn metrics_events_are_stored() {
    let (_fake, env) = ready().await;
    let (s, v) = env
        .post(
            "/api/metrics/events",
            &json!({"events": [
                {"prKey": SANDBOX1, "kind": "open", "at": "2026-12-09T10:00:00Z"},
                {"prKey": SANDBOX1, "kind": "focus", "visibleMs": 61000, "at": "2026-12-09T10:01:00Z"},
                {"prKey": SANDBOX1, "kind": "fileView", "path": "Cargo.lock", "at": "2026-12-09T10:02:00Z"},
            ]}),
        )
        .await;
    assert_eq!(s, 204, "{v}");
    let rows = env.db.list_metric_events(SANDBOX1).await.unwrap();
    let kinds: Vec<&str> = rows.iter().map(|r| r.kind.as_str()).collect();
    assert_eq!(kinds, vec!["open", "focus", "fileView"]);
    assert_eq!(rows[1].visible_ms, Some(61000));
    assert_eq!(rows[2].path.as_deref(), Some("Cargo.lock"));
    assert_eq!(rows[0].at.to_string(), "2026-12-09T10:00:00Z");

    // At most 100 per request; unknown kinds are rejected.
    let many: Vec<Value> = (0..101)
        .map(|_| json!({"prKey": SANDBOX1, "kind": "open", "at": "2026-12-09T10:00:00Z"}))
        .collect();
    let (s, _) = env
        .post("/api/metrics/events", &json!({"events": many}))
        .await;
    assert_eq!(s, 400);
    let (s, _) = env
        .post(
            "/api/metrics/events",
            &json!({"events": [{"prKey": SANDBOX1, "kind": "click", "at": "2026-12-09T10:00:00Z"}]}),
        )
        .await;
    assert!(s == 400 || s == 422, "{s}");
    assert_eq!(env.db.list_metric_events(SANDBOX1).await.unwrap().len(), 3);
    // 100 is fine, and an empty batch too.
    let hundred: Vec<Value> = many.into_iter().take(100).collect();
    let (s, _) = env
        .post("/api/metrics/events", &json!({"events": hundred}))
        .await;
    assert_eq!(s, 204);
    let (s, _) = env
        .post("/api/metrics/events", &json!({"events": []}))
        .await;
    assert_eq!(s, 204);
}

#[tokio::test]
async fn all_routes_need_the_session_cookie() {
    let (_fake, env) = ready().await;
    let key = enc(SANDBOX1);
    let bare = Client::new();
    let base = format!("http://{}", env.addr);
    for (m, p) in [
        (reqwest::Method::GET, format!("/api/prs/{key}")),
        (reqwest::Method::GET, format!("/api/prs/{key}/files")),
        (reqwest::Method::PUT, format!("/api/prs/{key}/viewed")),
        (reqwest::Method::POST, "/api/metrics/events".to_owned()),
    ] {
        let r = bare
            .request(m.clone(), format!("{base}{p}"))
            .json(&json!({"path": "a", "viewed": true, "events": []}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 403, "{m} {p}");
    }
}

#[tokio::test]
async fn the_token_never_appears_in_a_body() {
    let (_fake, env) = ready().await;
    env.get(&format!("/api/prs/{}", enc(SANDBOX1))).await;
    env.files(SANDBOX1, "all").await;
    env.files(SANDBOX1, "sinceReview").await;
    env.set_viewed(SANDBOX1, "Cargo.lock", true).await;
    env.get(&format!("/api/prs/{}", enc("github:github.com/o/r#1")))
        .await;
    let stored = ["github.com/ianwijma", "github.com/ianwijma#2"]
        .iter()
        .find_map(|k| env.store.get(k).unwrap())
        .expect("token stored");
    assert_eq!(stored, CLASSIC_TOKEN);
    for b in env.bodies.lock().unwrap().iter() {
        assert!(!b.contains(CLASSIC_TOKEN), "token in a body");
        assert!(!b.contains("ghp_"), "token-like string in a body");
    }
}

#[tokio::test]
async fn settings_round_trip_the_diff_fields() {
    let (_fake, env) = ready().await;
    let (s, v) = env.get("/api/settings").await;
    assert_eq!(s, 200);
    assert_eq!(v["diffLayout"], "unified");
    assert_eq!(v["diffContinuous"], false);
    assert_eq!(v["hideNoise"], true);
    assert_eq!(v["hideWhitespace"], false);
    let mut next = v.clone();
    next["diffLayout"] = json!("split");
    next["diffContinuous"] = json!(true);
    next["hideNoise"] = json!(false);
    next["hideWhitespace"] = json!(true);
    let (s, put) = env.put("/api/settings", &next).await;
    assert_eq!(s, 200, "{put}");
    assert_eq!(put["diffLayout"], "split");
    let (_, got) = env.get("/api/settings").await;
    assert_eq!(got["diffLayout"], "split");
    assert_eq!(got["diffContinuous"], true);
    assert_eq!(got["hideNoise"], false);
    assert_eq!(got["hideWhitespace"], true);
    // An old client without the new fields: serde defaults apply.
    let (s, old) = env
        .put(
            "/api/settings",
            &json!({"theme": "raycast", "modes": {}, "sort": "newestActivity"}),
        )
        .await;
    assert_eq!(s, 200, "{old}");
    assert_eq!(old["diffLayout"], "unified");
    assert_eq!(old["hideNoise"], true);
}

// ---- a review commit that no longer exists ----

fn json_resp(status: u16, body: &Value) -> HttpMockResponse {
    HttpMockResponse::builder()
        .status(status)
        .header("content-type", "application/json")
        .header("x-ratelimit-limit", "5000")
        .header("x-ratelimit-remaining", "4900")
        .header("x-ratelimit-reset", RESET_EPOCH)
        .header("x-oauth-scopes", "repo")
        .body(body.to_string())
        .build()
}

#[tokio::test]
async fn since_review_with_a_vanished_commit_is_a_clear_404() {
    let github = MockServer::start_async().await;
    let mut node = detail_node("ianwijma/prr-sandbox#1").unwrap();
    let gone = "e".repeat(40);
    node["myReviews"]["nodes"][0]["commit"]["oid"] = json!(gone);
    github
        .mock_async(|when, then| {
            when.method(Method::GET).path("/user");
            then.respond_with(|_req: &HttpMockRequest| {
                json_resp(
                    200,
                    &json!({"login": "ianwijma", "id": 1234567, "avatar_url": "https://a/x"}),
                )
            });
        })
        .await;
    github
        .mock_async(move |when, then| {
            when.method(Method::POST).path("/graphql");
            then.respond_with(move |req: &HttpMockRequest| {
                let body: Value = serde_json::from_str(&req.body_string()).unwrap();
                let q = body["query"].as_str().unwrap_or("");
                if q.contains("query PrDetail(") {
                    json_resp(
                        200,
                        &json!({"data": {"viewer": {"login": "ianwijma"},
                            "repository": {"pullRequest": node.clone()}}}),
                    )
                } else if q.contains("query ViewerLogin") {
                    json_resp(200, &json!({"data": {"viewer": {"login": "ianwijma"}}}))
                } else {
                    // Inbox and everything else: an empty answer.
                    json_resp(
                        200,
                        &json!({"data": {"viewer": {"login": "ianwijma"},
                            "reviewRequested": {"issueCount": 0, "pageInfo": {"hasNextPage": false}, "nodes": []},
                            "authored": {"issueCount": 0, "pageInfo": {"hasNextPage": false}, "nodes": []},
                            "reviewedBy": {"issueCount": 0, "pageInfo": {"hasNextPage": false}, "nodes": []}}}),
                    )
                }
            });
        })
        .await;
    let env = start(&github.base_url()).await;
    env.connect().await;
    let (s, d) = env.get(&format!("/api/prs/{}", enc(SANDBOX1))).await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(d["myLastReviewSha"], gone);
    let (s, v) = env.files(SANDBOX1, "sinceReview").await;
    assert_eq!(s, 404, "{v}");
    assert_eq!(v["code"], "reviewCommitGone");
}
