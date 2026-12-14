//! API and scheduler integration tests against a fake GitHub (httpmock).

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use httpmock::{Method, Mock, MockServer};
use prr_core::secrets::{MemoryStore, SecretResult, SecretStore, StoreKind};
use prr_server::{Asset, AssetSource, ServerConfig, serve};
use prr_testkit::{
    BAD_TOKEN, CLASSIC_TOKEN, FINE_GRAINED_TOKEN, FakeGitHub, inbox_response, rate_headers,
};
use reqwest::Client;
use serde_json::{Value, json};

const SESSION: &str = "session-token-FAKE";
const SANDBOX1: &str = "github:github.com/ianwijma/prr-sandbox#1";
const SANDBOX2: &str = "github:github.com/ianwijma/prr-sandbox#2";

// ---- log capture ----

static LOGS: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();

struct LogWriter(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// One global subscriber for the whole test binary, capturing everything at TRACE
/// except the fake GitHub itself (httpmock logs the requests it receives, which
/// carry the Authorization header by design).
fn captured_logs() -> String {
    let buf = LOGS.get_or_init(|| {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let b = buf.clone();
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new("trace,httpmock=off"))
            .with_ansi(false)
            .with_writer(move || LogWriter(b.clone()))
            .try_init();
        buf
    });
    String::from_utf8_lossy(&buf.lock().unwrap()).into_owned()
}

// ---- helpers ----

struct NoAssets;
impl AssetSource for NoAssets {
    fn get(&self, _path: &str) -> Option<Asset> {
        None
    }
}

/// Secret store the test can look into.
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

struct Env {
    addr: SocketAddr,
    c: Client,
    store: Arc<MemoryStore>,
    /// Every response body seen through the helpers.
    bodies: Mutex<Vec<String>>,
    _dir: tempfile::TempDir,
}

async fn start(github: &str, interval: Duration) -> Env {
    captured_logs();
    let dir = tempfile::tempdir().unwrap();
    let paths = prr_core::paths::Paths::new(dir.path());
    let db = prr_core::db::Db::open_in_memory().await.unwrap();
    let store = Arc::new(MemoryStore::new());
    let mut cfg = ServerConfig::new(0, SESSION.into(), Arc::new(NoAssets), paths, db);
    cfg.secrets = Some(Box::new(SharedStore(store.clone())));
    cfg.github_api_url = Some(github.to_owned());
    cfg.poll_interval = interval;
    let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();
    Env {
        addr,
        c: Client::new(),
        store,
        bodies: Mutex::new(Vec::new()),
        _dir: dir,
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
    async fn post(&self, path: &str, body: &Value) -> (u16, Value) {
        self.send(self.req(reqwest::Method::POST, path).json(body))
            .await
    }
    async fn post_empty(&self, path: &str) -> (u16, Value) {
        self.send(self.req(reqwest::Method::POST, path)).await
    }
    async fn put(&self, path: &str, body: &Value) -> (u16, Value) {
        self.send(self.req(reqwest::Method::PUT, path).json(body))
            .await
    }
    async fn delete(&self, path: &str) -> (u16, Value) {
        self.send(self.req(reqwest::Method::DELETE, path)).await
    }

    async fn connect(&self, token: &str) {
        let (s, v) = self
            .post("/api/accounts/github", &json!({ "token": token }))
            .await;
        assert_eq!(s, 200, "{v}");
    }

    async fn watch_sandbox(&self) {
        let (s, _) = self
            .put(
                "/api/watched-repos",
                &json!({ "repos": [{ "owner": "ianwijma", "name": "prr-sandbox" }] }),
            )
            .await;
        assert_eq!(s, 204);
    }

    /// Poll the inbox until `cond` holds.
    async fn wait_inbox(&self, what: &str, cond: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..200 {
            let (s, v) = self.get("/api/inbox").await;
            assert_eq!(s, 200);
            if cond(&v) {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("timed out waiting for: {what}");
    }

    async fn wait_synced(&self) -> Value {
        self.wait_inbox("first sync", |v| !v["syncedAt"].is_null())
            .await
    }

    /// The sync that includes the watched repo (all six fixture PRs).
    async fn wait_all_prs(&self) -> Value {
        self.wait_inbox("six PRs", |v| {
            v["prs"].as_array().is_some_and(|p| p.len() == 6)
        })
        .await
    }

    /// The stored token of the one account (either secret slot).
    fn stored_token(&self) -> Option<String> {
        ["github.com/ianwijma", "github.com/ianwijma#2"]
            .iter()
            .find_map(|k| self.store.get(k).unwrap())
    }

    async fn events(&self) -> reqwest::Response {
        let r = self
            .req(reqwest::Method::GET, "/api/events")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 200);
        assert!(
            r.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with("text/event-stream")
        );
        r
    }
}

fn pr<'a>(inbox: &'a Value, key: &str) -> &'a Value {
    inbox["prs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["prKey"] == key)
        .unwrap_or_else(|| panic!("{key} not in inbox"))
}

fn sections(inbox: &Value, key: &str) -> Vec<String> {
    pr(inbox, key)["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect()
}

/// Read SSE `data:` events until `want` matches one; returns all events so far.
async fn read_events(r: &mut reqwest::Response, want: impl Fn(&Value) -> bool) -> Vec<Value> {
    let mut buf = String::new();
    let mut seen = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        let chunk = tokio::time::timeout(left, r.chunk())
            .await
            .unwrap_or_else(|_| panic!("timed out; events so far: {seen:?}"))
            .unwrap()
            .expect("event stream ended");
        buf.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(i) = buf.find("\n\n") {
            let block: String = buf.drain(..i + 2).collect();
            for line in block.lines() {
                if let Some(d) = line.strip_prefix("data:") {
                    let v: Value = serde_json::from_str(d.trim()).unwrap();
                    let hit = want(&v);
                    seen.push(v);
                    if hit {
                        return seen;
                    }
                }
            }
        }
    }
}

// ---- a controllable fake GitHub ----

struct Gh {
    server: MockServer,
}

impl Gh {
    async fn start() -> Self {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(Method::GET).path("/user");
                let mut t = then
                    .status(200)
                    .header("content-type", "application/json")
                    .header("x-oauth-scopes", "repo");
                for (k, v) in rate_headers(4990) {
                    t = t.header(k, v);
                }
                t.json_body(json!({
                    "login": "ianwijma", "id": 1_234_567,
                    "avatar_url": "https://avatars.githubusercontent.com/u/1234567?v=4"
                }));
            })
            .await;
        // The adapter asks for the viewer login once, before the first inbox query.
        server
            .mock_async(|when, then| {
                when.method(Method::POST)
                    .path("/graphql")
                    .body_includes("query ViewerLogin");
                then.status(200)
                    .header("content-type", "application/json")
                    .json_body(json!({"data": {
                        "viewer": {"login": "ianwijma"},
                        "rateLimit": {"cost": 1, "remaining": 4990, "limit": 5000,
                                      "resetAt": "2099-01-01T00:00:00Z"}
                    }}));
            })
            .await;
        Self { server }
    }

    fn url(&self) -> String {
        self.server.base_url()
    }

    /// Mount an inbox answer; keep the handle to replace or count it.
    async fn inbox(&self, body: Value) -> Mock<'_> {
        self.server
            .mock_async(|when, then| {
                when.method(Method::POST)
                    .path("/graphql")
                    .body_includes("query Inbox(");
                let mut t = then.status(200).header("content-type", "application/json");
                for (k, v) in rate_headers(4985) {
                    t = t.header(k, v);
                }
                t.json_body(body);
            })
            .await
    }

    async fn inbox_401(&self) -> Mock<'_> {
        self.server
            .mock_async(|when, then| {
                when.method(Method::POST).path("/graphql");
                then.status(401)
                    .header("content-type", "application/json")
                    .json_body(json!({ "message": "Bad credentials" }));
            })
            .await
    }
}

/// The standard inbox answer with `remaining`, then `edit` applied to PR sandbox#1.
fn inbox_body(remaining: u32, edit: impl Fn(&mut Value)) -> Value {
    let mut v = inbox_response();
    v["data"]["rateLimit"]["remaining"] = remaining.into();
    for alias in ["reviewRequested", "authored", "reviewedBy", "watched0"] {
        if let Some(nodes) = v["data"][alias]["nodes"].as_array_mut() {
            for n in nodes {
                if n["number"] == 1 && n["repository"]["nameWithOwner"] == "ianwijma/prr-sandbox" {
                    edit(n);
                }
            }
        }
    }
    v
}

// ---- tests ----

#[tokio::test]
async fn repo_pages_round_trip_the_cursor_and_reject_bad_input() {
    let fake = FakeGitHub::start().await;
    let e = start(&fake.base_url(), Duration::from_secs(3600)).await;
    let (s, v) = e.get("/api/forges/github/repos/page").await;
    assert_eq!((s, v["code"].as_str()), (409, Some("noAccount")));
    let (s, _) = e.get("/api/forges/gitlab/repos/page").await;
    assert_eq!(s, 404);
    e.connect(CLASSIC_TOKEN).await;

    let (s, first) = e.get("/api/forges/github/repos/page").await;
    assert_eq!(s, 200, "{first}");
    assert_eq!(first["forge"], "github");
    assert_eq!(first["repos"][0]["suggested"], true);
    assert_eq!(first["warnings"], json!([]));
    let cursor = first["nextCursor"]
        .as_str()
        .expect("a second page")
        .to_owned();

    let (s, second) = e
        .get(&format!("/api/forges/github/repos/page?cursor={cursor}"))
        .await;
    assert_eq!(s, 200, "{second}");
    assert!(second["nextCursor"].is_null());
    let total =
        first["repos"].as_array().unwrap().len() + second["repos"].as_array().unwrap().len();
    assert_eq!(total, 5);

    // Search, trimmed and filtered.
    let (s, found) = e.get("/api/forges/github/repos/page?q=%20widgets%20").await;
    assert_eq!(s, 200, "{found}");
    assert!(
        found["repos"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["name"] == "widgets")
    );
    assert!(!found["repos"].as_array().unwrap().is_empty());

    // Bad cursor and a too long query.
    let (s, v) = e.get("/api/forges/github/repos/page?cursor=!!!").await;
    assert_eq!((s, v["code"].as_str()), (400, Some("badCursor")));
    // An older cursor (no version, no `x`) is refused too, never read as page 2.
    // "eyJwIjoyfQ" is base64url of {"p":2}.
    let (s, v) = e
        .get("/api/forges/github/repos/page?cursor=eyJwIjoyfQ")
        .await;
    assert_eq!(
        (s, v["code"].as_str(), v["error"].as_str()),
        (400, Some("badCursor"), Some("bad cursor"))
    );
    let long = "a".repeat(101);
    let (s, v) = e
        .get(&format!("/api/forges/github/repos/page?q={long}"))
        .await;
    assert_eq!((s, v["code"].as_str()), (400, Some("badRequest")));
    let ok = "a".repeat(100);
    let (s, _) = e
        .get(&format!("/api/forges/github/repos/page?q={ok}"))
        .await;
    assert_eq!(s, 200);
    // The full list stays as it was.
    let (s, groups) = e.get("/api/github/repos").await;
    assert_eq!(s, 200);
    assert!(groups.is_array());
}

#[tokio::test]
async fn connect_watch_inbox() {
    let fake = FakeGitHub::start().await;
    let e = start(&fake.base_url(), Duration::from_secs(3600)).await;

    // Fresh state.
    let (s, v) = e.get("/api/state").await;
    assert_eq!(s, 200);
    assert_eq!(v["accounts"], json!([]));
    assert_eq!(v["watchedRepoCount"], 0);
    assert_eq!(v["secretStore"], "keychain");
    assert_eq!(e.get("/api/watched-repos").await, (200, json!([])));
    let (_, empty) = e.get("/api/inbox").await;
    assert_eq!(empty["prs"], json!([]));
    assert_eq!(empty["sectionCounts"]["done"], 0);

    // Test does not store.
    let (s, t) = e
        .post(
            "/api/accounts/github/test",
            &json!({ "token": CLASSIC_TOKEN }),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(t["login"], "ianwijma");
    assert_eq!(t["tokenKind"], "classic");
    assert_eq!(t["missingScopes"], json!([]));
    assert_eq!(e.get("/api/state").await.1["accounts"], json!([]));
    assert_eq!(e.store.get("github.com/ianwijma").unwrap(), None);

    // Bad token and bad input.
    let (s, v) = e
        .post("/api/accounts/github/test", &json!({ "token": BAD_TOKEN }))
        .await;
    assert_eq!((s, v["code"].as_str()), (400, Some("tokenInvalid")));
    let (s, _) = e
        .post("/api/accounts/github/test", &json!({ "token": "  " }))
        .await;
    assert_eq!(s, 400);
    let (s, _) = e.get("/api/github/repos").await;
    assert_eq!(s, 409);

    // Connect.
    e.connect(CLASSIC_TOKEN).await;
    assert_eq!(
        e.store.get("github.com/ianwijma").unwrap().as_deref(),
        Some(CLASSIC_TOKEN)
    );
    let (_, st) = e.get("/api/state").await;
    assert_eq!(st["accounts"][0]["login"], "ianwijma");
    assert!(st["accounts"][0].get("token").is_none());

    // Repos with suggestions on top.
    let (s, groups) = e.get("/api/github/repos").await;
    assert_eq!(s, 200);
    let first = &groups[0]["repos"][0];
    assert_eq!(first["suggested"], true);
    assert!(
        groups
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["owner"] == "ianwijma")
    );

    // Watch, then the inbox fills (the account is already syncing).
    e.watch_sandbox().await;
    assert_eq!(e.get("/api/state").await.1["watchedRepoCount"], 1);
    assert_eq!(
        e.get("/api/watched-repos").await,
        (
            200,
            json!([{ "forge": "github", "owner": "ianwijma", "name": "prr-sandbox", "enabled": true, "checkoutPath": null }])
        )
    );
    let inbox = e
        .wait_inbox("watched PRs", |v| {
            v["prs"].as_array().is_some_and(|p| p.len() == 6)
        })
        .await;

    // Risk order: score high first, then the PR waiting longest; every row carries its risk.
    let order: Vec<(u64, &str)> = inbox["prs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["risk"]["score"].as_u64().unwrap(),
                p["createdAt"].as_str().unwrap(),
            )
        })
        .collect();
    let mut sorted = order.clone();
    sorted.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    assert_eq!(order, sorted);
    // Sync stored the changed paths of every row (decision 141); the response omits them.
    for p in inbox["prs"].as_array().unwrap() {
        assert_eq!(p["risk"]["pathsKnown"], true, "{}", p["prKey"]);
        assert!(p.get("paths").is_none() && p.get("firstTimeAuthor").is_none());
    }

    // Sections.
    assert_eq!(sections(&inbox, SANDBOX2)[0], "reviewRequested");
    assert!(sections(&inbox, SANDBOX2).contains(&"changesSinceReview".to_owned()));
    assert!(sections(&inbox, SANDBOX1).contains(&"mine".to_owned()));
    assert!(sections(&inbox, SANDBOX1).contains(&"watched".to_owned()));
    assert_eq!(inbox["sectionCounts"]["reviewRequested"], 2);
    assert_eq!(inbox["sectionCounts"]["changesSinceReview"], 1);
    assert_eq!(inbox["sectionCounts"]["mine"], 2);
    assert_eq!(inbox["sectionCounts"]["done"], 0);
    assert_eq!(inbox["sectionCounts"]["snoozed"], 0);
    assert_eq!(inbox["repoCounts"]["acme/widgets"], 1);
    assert_eq!(inbox["repoCounts"]["ianwijma/prr-sandbox"], 5);
    assert_eq!(inbox["budget"]["limit"], 5000);
    assert_eq!(inbox["truncated"], json!([]));

    // Replace the account (decision 77): still one, watched repos stay.
    e.connect(FINE_GRAINED_TOKEN).await;
    let (_, st) = e.get("/api/state").await;
    assert_eq!(st["accounts"].as_array().unwrap().len(), 1);
    assert_eq!(st["accounts"][0]["tokenKind"], "fineGrained");
    assert_eq!(st["watchedRepoCount"], 1);
    assert_eq!(e.stored_token().as_deref(), Some(FINE_GRAINED_TOKEN));
    // The old secret is gone once the swap committed.
    assert_eq!(e.store.get("github.com/ianwijma").unwrap(), None);

    // Delete removes the secret and the cache.
    let id = st["accounts"][0]["id"].as_i64().unwrap();
    assert_eq!(e.delete(&format!("/api/accounts/{id}")).await.0, 204);
    assert_eq!(e.delete(&format!("/api/accounts/{id}")).await.0, 404);
    assert_eq!(e.stored_token(), None);
    let (_, inbox) = e.get("/api/inbox").await;
    assert_eq!(inbox["prs"], json!([]));
    assert!(inbox["syncedAt"].is_null());
}

#[tokio::test]
async fn done_hides_until_head_changes() {
    let gh = Gh::start().await;
    let v1 = gh.inbox(inbox_body(4985, |_| {})).await;
    let e = start(&gh.url(), Duration::from_secs(3600)).await;
    e.connect(CLASSIC_TOKEN).await;
    e.watch_sandbox().await;
    e.wait_all_prs().await;

    // Mark done (key is URL-encoded like the web client does).
    let path = format!("/api/prs/{}/local", enc(SANDBOX1));
    assert_eq!(e.put(&path, &json!({ "done": true })).await.0, 204);
    let inbox = e.get("/api/inbox").await.1;
    assert_eq!(sections(&inbox, SANDBOX1), ["done"]);
    assert_eq!(inbox["sectionCounts"]["done"], 1);
    assert_eq!(inbox["sectionCounts"]["mine"], 1, "done PR leaves Mine");
    assert_eq!(inbox["repoCounts"]["ianwijma/prr-sandbox"], 4);
    assert_eq!(
        pr(&inbox, SANDBOX1)["doneUntilSha"],
        "1111111111111111111111111111111111111111"
    );

    // Undone and done again.
    assert_eq!(e.put(&path, &json!({ "done": false })).await.0, 204);
    assert!(sections(&e.get("/api/inbox").await.1, SANDBOX1).contains(&"mine".to_owned()));
    assert_eq!(e.put(&path, &json!({ "done": true })).await.0, 204);

    // Same head on the next sync: still done.
    assert_eq!(e.post_empty("/api/sync").await.0, 202);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(sections(&e.get("/api/inbox").await.1, SANDBOX1), ["done"]);

    // New head: back in its sections.
    v1.delete_async().await;
    let new_head = "9999999999999999999999999999999999999999";
    gh.inbox(inbox_body(4985, |n| {
        n["headRefOid"] = json!(new_head);
    }))
    .await;
    assert_eq!(e.post_empty("/api/sync").await.0, 202);
    let inbox = e
        .wait_inbox("new head", |v| pr(v, SANDBOX1)["headSha"] == new_head)
        .await;
    assert!(sections(&inbox, SANDBOX1).contains(&"mine".to_owned()));
    assert!(pr(&inbox, SANDBOX1)["doneUntilSha"].is_null());
    assert_eq!(inbox["sectionCounts"]["done"], 0);

    // Unknown PR.
    let bad = format!("/api/prs/{}/local", enc("github:github.com/x/y#1"));
    assert_eq!(e.put(&bad, &json!({ "done": true })).await.0, 404);
}

#[tokio::test]
async fn snooze_until_time_and_until_update() {
    let gh = Gh::start().await;
    let v1 = gh.inbox(inbox_body(4985, |_| {})).await;
    let e = start(&gh.url(), Duration::from_secs(3600)).await;
    e.connect(CLASSIC_TOKEN).await;
    e.watch_sandbox().await;
    e.wait_all_prs().await;
    let path = format!("/api/prs/{}/local", enc(SANDBOX1));

    // Until a time in the future.
    let body = json!({ "snooze": { "until": "2099-01-01T09:00:00Z" } });
    assert_eq!(e.put(&path, &body).await.0, 204);
    let inbox = e.get("/api/inbox").await.1;
    assert_eq!(sections(&inbox, SANDBOX1), ["snoozed"]);
    assert_eq!(pr(&inbox, SANDBOX1)["snoozedUntil"], "2099-01-01T09:00:00Z");
    assert_eq!(inbox["sectionCounts"]["snoozed"], 1);
    assert_eq!(inbox["sectionCounts"]["mine"], 1);

    // A time that has passed means not snoozed.
    let body = json!({ "snooze": { "until": "2020-01-01T09:00:00Z" } });
    assert_eq!(e.put(&path, &body).await.0, 204);
    assert!(sections(&e.get("/api/inbox").await.1, SANDBOX1).contains(&"mine".to_owned()));

    // Clear.
    assert_eq!(e.put(&path, &json!({ "snooze": null })).await.0, 204);
    // Empty snooze is rejected.
    assert_eq!(e.put(&path, &json!({ "snooze": {} })).await.0, 400);

    // Until the PR updates.
    let body = json!({ "snooze": { "untilUpdate": true } });
    assert_eq!(e.put(&path, &body).await.0, 204);
    let inbox = e.get("/api/inbox").await.1;
    assert_eq!(sections(&inbox, SANDBOX1), ["snoozed"]);
    assert_eq!(
        pr(&inbox, SANDBOX1)["snoozeUntilUpdateAt"],
        pr(&inbox, SANDBOX1)["updatedAt"]
    );

    // Sync without change: still snoozed.
    assert_eq!(e.post_empty("/api/sync").await.0, 202);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        sections(&e.get("/api/inbox").await.1, SANDBOX1),
        ["snoozed"]
    );

    // The PR gets activity: back.
    v1.delete_async().await;
    gh.inbox(inbox_body(4985, |n| {
        n["updatedAt"] = json!("2026-12-08T11:00:00Z");
    }))
    .await;
    assert_eq!(e.post_empty("/api/sync").await.0, 202);
    let inbox = e
        .wait_inbox("update", |v| {
            pr(v, SANDBOX1)["updatedAt"] == "2026-12-08T11:00:00Z"
        })
        .await;
    assert!(sections(&inbox, SANDBOX1).contains(&"mine".to_owned()));
    assert!(pr(&inbox, SANDBOX1)["snoozeUntilUpdateAt"].is_null());
}

#[tokio::test]
async fn token_invalid_banner_and_recovery() {
    let gh = Gh::start().await;
    let bad = gh.inbox_401().await;
    let e = start(&gh.url(), Duration::from_secs(3600)).await;
    let mut ev = e.events().await;

    e.connect(CLASSIC_TOKEN).await;
    let seen = read_events(&mut ev, |v| v["type"] == "banner").await;
    let banner = seen.last().unwrap();
    assert_eq!(banner["kind"], "tokenInvalid");
    assert!(seen.iter().any(|v| v["type"] == "syncStarted"));
    assert!(seen.iter().any(|v| v["type"] == "syncError"));

    // A new client gets the last sync error and the banner on connect.
    let mut late = e.events().await;
    let seen = read_events(&mut late, |v| v["type"] == "banner").await;
    assert_eq!(seen.last().unwrap()["kind"], "tokenInvalid");
    assert!(
        seen.iter().any(|v| v["type"] == "syncError"),
        "no syncError on connect: {seen:?}"
    );

    // Token fixed: the next sync clears it.
    bad.delete_async().await;
    gh.inbox(inbox_body(4985, |_| {})).await;
    assert_eq!(e.post_empty("/api/sync").await.0, 202);
    let seen = read_events(&mut ev, |v| v["type"] == "syncDone").await;
    for want in ["syncStarted", "budget", "inboxChanged", "bannerCleared"] {
        assert!(
            seen.iter().any(|v| v["type"] == want),
            "missing {want}: {seen:?}"
        );
    }

    // Recovered: a new client is not told about the old error.
    let mut after = e.events().await;
    let seen = read_events(&mut after, |v| v["type"] == "budget").await;
    assert!(
        seen.iter().all(|v| v["type"] != "syncError"),
        "stale syncError: {seen:?}"
    );
}

#[tokio::test]
async fn red_budget_pauses_polling_and_sync_triggers_a_cycle() {
    let gh = Gh::start().await;
    // 100 of 5000 left: red.
    let inbox = gh.inbox(inbox_body(100, |_| {})).await;
    let e = start(&gh.url(), Duration::from_millis(100)).await;
    e.connect(CLASSIC_TOKEN).await;
    let v = e.wait_synced().await;
    assert_eq!(v["budget"]["level"], "red");
    assert_eq!(v["budget"]["remaining"], 100);

    // Let any queued cycle finish, then watch: no more polls.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = inbox.calls_async().await;
    assert!(before >= 1);
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(inbox.calls_async().await, before, "polling must pause");

    // A manual sync runs now.
    assert_eq!(e.post_empty("/api/sync").await.0, 202);
    for _ in 0..100 {
        if inbox.calls_async().await > before {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("POST /api/sync did not trigger a cycle");
}

#[tokio::test]
async fn truncated_searches_reach_the_inbox_and_the_log() {
    let gh = Gh::start().await;
    let mut body = inbox_body(4985, |_| {});
    body["data"]["reviewRequested"]["issueCount"] = json!(1500);
    gh.inbox(body).await;
    let e = start(&gh.url(), Duration::from_secs(3600)).await;
    e.connect(CLASSIC_TOKEN).await;
    let inbox = e.wait_synced().await;
    assert_eq!(inbox["truncated"], json!(["reviewRequested"]));
    assert!(
        captured_logs().contains("inbox search results were truncated"),
        "warn line missing"
    );
}

#[tokio::test]
async fn shutdown_ends_open_event_streams_within_the_deadline() {
    let fake = FakeGitHub::start().await;
    let dir = tempfile::tempdir().unwrap();
    let paths = prr_core::paths::Paths::new(dir.path());
    let db = prr_core::db::Db::open_in_memory().await.unwrap();
    let mut cfg = ServerConfig::new(0, SESSION.into(), Arc::new(NoAssets), paths, db);
    cfg.secrets = Some(Box::new(SharedStore(Arc::new(MemoryStore::new()))));
    cfg.github_api_url = Some(fake.base_url());
    let (addr, handle) = serve(cfg, std::future::pending()).await.unwrap();
    let c = Client::new();
    let mut ev = c
        .get(format!("http://{addr}/api/events"))
        .header("cookie", format!("prr_session={SESSION}"))
        .send()
        .await
        .unwrap();
    assert_eq!(ev.status().as_u16(), 200);

    let r = c
        .post(format!("http://{addr}/api/shutdown"))
        .header("x-prr-token", SESSION)
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
    // The server task ends, and the open stream ends with it.
    tokio::time::timeout(Duration::from_secs(5), handle)
        .await
        .expect("server did not stop with an open SSE stream")
        .unwrap()
        .unwrap();
    let end = tokio::time::timeout(Duration::from_secs(2), async {
        while ev.chunk().await.ok().flatten().is_some() {}
    })
    .await;
    assert!(end.is_ok(), "event stream still open");
}

#[tokio::test]
async fn green_budget_keeps_polling() {
    let gh = Gh::start().await;
    let inbox = gh.inbox(inbox_body(4900, |_| {})).await;
    let e = start(&gh.url(), Duration::from_millis(100)).await;
    e.connect(CLASSIC_TOKEN).await;
    e.wait_synced().await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(inbox.calls_async().await >= 3);
}

#[tokio::test]
async fn token_never_in_bodies_or_logs() {
    let fake = FakeGitHub::start().await;
    let e = start(&fake.base_url(), Duration::from_millis(200)).await;
    let mut ev = e.events().await;

    e.connect(CLASSIC_TOKEN).await;
    e.watch_sandbox().await;
    e.wait_inbox("PRs", |v| v["prs"].as_array().is_some_and(|p| p.len() == 6))
        .await;
    e.get("/api/state").await;
    e.get("/api/github/repos").await;
    e.get("/api/themes").await;
    e.get("/api/settings").await;
    // Failures too.
    e.post("/api/accounts/github/test", &json!({ "token": BAD_TOKEN }))
        .await;
    e.post("/api/accounts/github", &json!({ "nope": 1 })).await;
    e.post("/api/accounts/github", &json!({ "token": "has space" }))
        .await;
    e.connect(FINE_GRAINED_TOKEN).await;
    let seen = read_events(&mut ev, |v| v["type"] == "syncDone").await;
    let stream = serde_json::to_string(&seen).unwrap();

    // The token is stored, and only there.
    assert_eq!(e.stored_token().as_deref(), Some(FINE_GRAINED_TOKEN));
    let bodies = e.bodies.lock().unwrap().join("\n");
    let logs = captured_logs();
    assert!(!logs.is_empty(), "log capture must work");
    for token in [CLASSIC_TOKEN, FINE_GRAINED_TOKEN, BAD_TOKEN] {
        assert!(!bodies.contains(token), "token in a response body");
        assert!(!stream.contains(token), "token in the event stream");
        if let Some(line) = logs.lines().find(|l| l.contains(token)) {
            let shown: String = line.chars().take(300).collect();
            panic!("token in the logs: {shown}");
        }
    }
    // Nor the raw key material of a fine-grained token.
    assert!(!logs.contains("FAKEfinegrained"));
    assert!(!bodies.contains("FAKEclassic"));
}
