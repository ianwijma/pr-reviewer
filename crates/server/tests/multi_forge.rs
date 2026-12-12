//! Both forges connected at once, through a fake adapter per forge (M4 step 4).
//! No HTTP to a forge: the factory hands out fakes.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::Timestamp;
use prr_core::model::{
    Author, CiState, Forge, MyState, PrRef, PrState, PrSummary, RateBudget, RepoGroup, RepoOption,
    ReviewDecision, Section, TokenKind, TokenTestResult,
};
use prr_core::secrets::{MemoryStore, SecretResult, SecretStore, StoreKind};
use prr_forge::{Caps, ForgeAdapter, ForgeError, ForgeResult, InboxPage, InboxQuery, Viewer};
use prr_server::factory::AdapterFactory;
use prr_server::{Asset, AssetSource, ServerConfig, serve};
use reqwest::Client;
use serde_json::{Value, json};

const SESSION: &str = "session-token-FAKE";
const GH_TOKEN: &str = "ghp_FAKEmulti";
const BB_TOKEN: &str = "ATBB-FAKE-secret-token";
const BB_EMAIL: &str = "me@example.com";
const BB_ACCOUNT_ID: &str = "557058:fake-account";
const GH_KEY: &str = "github:github.com/ianwijma/prr-sandbox#1";
const BB_KEY: &str = "bitbucket:bitbucket.org/prr-sandbox/widgets#1";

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

/// Switches shared by the fakes of one test.
#[derive(Default)]
struct Mode {
    /// `test_token` answers 401.
    bad_creds: AtomicBool,
    /// Bitbucket `test_token` answers a missing-scope 403.
    missing_scope: AtomicBool,
    /// Bitbucket `list_inbox` answers 401.
    bitbucket_inbox_401: AtomicBool,
    /// GitHub `list_inbox` answers Offline.
    github_inbox_offline: AtomicBool,
    /// Bitbucket `list_inbox` answers a plain 500, and counts the calls that did.
    bitbucket_inbox_500: AtomicBool,
    bitbucket_500_calls: std::sync::atomic::AtomicUsize,
}

fn ts(s: &str) -> Timestamp {
    s.parse().unwrap()
}

struct Fake {
    forge: Forge,
    mode: Arc<Mode>,
}

impl Fake {
    fn host(&self) -> &'static str {
        match self.forge {
            Forge::Github => "github.com",
            Forge::Bitbucket => "bitbucket.org",
        }
    }

    fn summary(&self) -> PrSummary {
        let (owner, repo, key) = match self.forge {
            Forge::Github => ("ianwijma", "prr-sandbox", GH_KEY),
            Forge::Bitbucket => ("prr-sandbox", "widgets", BB_KEY),
        };
        PrSummary {
            pr_key: key.into(),
            pr_ref: PrRef {
                forge: self.forge,
                host: self.host().into(),
                owner: owner.into(),
                repo: repo.into(),
                number: 1,
            },
            id: "1".into(),
            url: format!("https://{}/{owner}/{repo}/pull/1", self.host()),
            repo: format!("{owner}/{repo}"),
            title: format!("A {} pull request", self.forge),
            author: Author {
                login: "alice".into(),
                avatar_url: None,
                is_bot: false,
                display_name: None,
                id: None,
            },
            state: PrState::Open,
            draft: false,
            created_at: ts("2026-12-01T10:00:00Z"),
            updated_at: ts(match self.forge {
                Forge::Github => "2026-12-02T10:00:00Z",
                Forge::Bitbucket => "2026-12-03T10:00:00Z",
            }),
            head_sha: "h".into(),
            base_sha: "b".into(),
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
        }
    }

    fn budget_value(&self) -> RateBudget {
        let (remaining, limit) = match self.forge {
            Forge::Github => (4000, 5000),
            Forge::Bitbucket => (800, 900),
        };
        RateBudget {
            forge: self.forge,
            remaining,
            limit,
            reset_at: ts("2099-01-01T00:00:00Z"),
            level: RateBudget::level_for(remaining, limit),
            estimated: self.forge == Forge::Bitbucket,
        }
    }
}

#[async_trait::async_trait]
impl ForgeAdapter for Fake {
    fn forge(&self) -> Forge {
        self.forge
    }
    fn caps(&self) -> Caps {
        Caps::default()
    }
    async fn viewer(&self) -> ForgeResult<Viewer> {
        Ok(match self.forge {
            Forge::Github => Viewer {
                login: "octo".into(),
                id: "1".into(),
                avatar_url: None,
            },
            Forge::Bitbucket => Viewer {
                login: "bbnick".into(),
                id: BB_ACCOUNT_ID.into(),
                avatar_url: None,
            },
        })
    }
    async fn test_token(&self) -> ForgeResult<TokenTestResult> {
        if self.mode.bad_creds.load(Ordering::SeqCst) {
            return Err(ForgeError::TokenInvalid);
        }
        if self.forge == Forge::Bitbucket && self.mode.missing_scope.load(Ordering::SeqCst) {
            return Err(ForgeError::TokenPermission {
                message: "GET /user/workspaces needs read:workspace:bitbucket".into(),
            });
        }
        Ok(TokenTestResult {
            login: self.viewer().await?.login,
            token_kind: TokenKind::FineGrained,
            scopes_found: vec![],
            missing_scopes: vec![],
            optional_scopes: vec![],
            warnings: vec![],
            display_name: Some("Bitbucket Nick".into()),
            workspaces: vec!["prr-sandbox".into()],
        })
    }
    async fn list_repos(&self) -> ForgeResult<Vec<RepoGroup>> {
        let (owner, name) = match self.forge {
            Forge::Github => ("ianwijma", "prr-sandbox"),
            Forge::Bitbucket => ("prr-sandbox", "widgets"),
        };
        Ok(vec![RepoGroup {
            forge: self.forge,
            owner: owner.into(),
            repos: vec![RepoOption {
                owner: owner.into(),
                name: name.into(),
                private: false,
                suggested: false,
            }],
        }])
    }
    async fn list_inbox(&self, _q: InboxQuery) -> ForgeResult<InboxPage> {
        if self.forge == Forge::Bitbucket && self.mode.bitbucket_inbox_401.load(Ordering::SeqCst) {
            return Err(ForgeError::TokenInvalid);
        }
        if self.forge == Forge::Github && self.mode.github_inbox_offline.load(Ordering::SeqCst) {
            return Err(ForgeError::Offline);
        }
        if self.forge == Forge::Bitbucket && self.mode.bitbucket_inbox_500.load(Ordering::SeqCst) {
            self.mode.bitbucket_500_calls.fetch_add(1, Ordering::SeqCst);
            return Err(ForgeError::Http {
                status: 500,
                message: "boom".to_owned(),
            });
        }
        Ok(InboxPage {
            prs: vec![self.summary()],
            truncated: vec![],
            budget: Some(self.budget_value()),
            warnings: vec![],
            failed_sections: vec![],
            failed_watched: vec![],
            kept_people: vec![],
        })
    }
    async fn get_pr(&self, _pr: &PrRef) -> ForgeResult<prr_core::model::PrDetail> {
        Err(ForgeError::Unsupported)
    }
    async fn list_files(
        &self,
        _pr: &PrRef,
        _head_sha: &str,
    ) -> ForgeResult<Vec<prr_core::model::FileDiff>> {
        Err(ForgeError::Unsupported)
    }
    async fn compare(
        &self,
        _pr: &PrRef,
        _from_sha: &str,
        _to_sha: &str,
    ) -> ForgeResult<(Vec<prr_core::model::FileDiff>, String)> {
        Err(ForgeError::Unsupported)
    }
    async fn set_viewed(
        &self,
        _pr: &PrRef,
        _pr_node_id: &str,
        _path: &str,
        _viewed: bool,
    ) -> ForgeResult<prr_core::model::ViewedState> {
        Err(ForgeError::Unsupported)
    }
    fn budget(&self) -> Option<RateBudget> {
        Some(self.budget_value())
    }
}

struct Env {
    addr: SocketAddr,
    c: Client,
    store: Arc<MemoryStore>,
    mode: Arc<Mode>,
    /// `(forge, secret)` of every adapter the factory built.
    built: Arc<Mutex<Vec<(Forge, String)>>>,
    bodies: Mutex<Vec<String>>,
    _dir: tempfile::TempDir,
}

async fn start() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let paths = prr_core::paths::Paths::new(dir.path());
    let db = prr_core::db::Db::open_in_memory().await.unwrap();
    let store = Arc::new(MemoryStore::new());
    let mode = Arc::new(Mode::default());
    let built: Arc<Mutex<Vec<(Forge, String)>>> = Arc::default();
    let factory: AdapterFactory = {
        let (mode, built) = (mode.clone(), built.clone());
        Arc::new(move |forge, secret| {
            built.lock().unwrap().push((forge, secret.to_owned()));
            Ok(Arc::new(Fake {
                forge,
                mode: mode.clone(),
            }) as Arc<dyn ForgeAdapter>)
        })
    };
    let mut cfg = ServerConfig::new(0, SESSION.into(), Arc::new(NoAssets), paths, db);
    cfg.secrets = Some(Box::new(SharedStore(store.clone())));
    cfg.adapters = Some(factory);
    cfg.poll_interval = Duration::from_secs(3600);
    let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();
    Env {
        addr,
        c: Client::new(),
        store,
        mode,
        built,
        bodies: Mutex::new(Vec::new()),
        _dir: dir,
    }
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
    async fn put(&self, path: &str, body: &Value) -> (u16, Value) {
        self.send(self.req(reqwest::Method::PUT, path).json(body))
            .await
    }
    async fn delete(&self, path: &str) -> (u16, Value) {
        self.send(self.req(reqwest::Method::DELETE, path)).await
    }

    async fn connect_github(&self) -> Value {
        let (s, v) = self
            .post("/api/accounts/github", &json!({ "token": GH_TOKEN }))
            .await;
        assert_eq!(s, 200, "{v}");
        v
    }

    async fn connect_bitbucket(&self) -> Value {
        let (s, v) = self
            .post(
                "/api/accounts/bitbucket",
                &json!({ "email": BB_EMAIL, "token": BB_TOKEN }),
            )
            .await;
        assert_eq!(s, 200, "{v}");
        v
    }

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

    /// Open the event stream and read until `want` matches (the first events replay the state).
    async fn events_until(&self, want: impl Fn(&Value) -> bool) -> Vec<Value> {
        let mut r = self
            .req(reqwest::Method::GET, "/api/events")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 200);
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
}

fn keys(inbox: &Value) -> Vec<String> {
    inbox["prs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["prKey"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn both_forges_connect_side_by_side() {
    let env = start().await;
    let gh = env.connect_github().await;
    let bb = env.connect_bitbucket().await;
    assert_eq!(gh["forge"], "github");
    assert_eq!(gh["host"], "github.com");
    assert_eq!(bb["forge"], "bitbucket");
    assert_eq!(bb["host"], "bitbucket.org");
    assert_eq!(bb["login"], "bbnick");

    let (_, state) = env.get("/api/state").await;
    let forges: Vec<&str> = state["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["forge"].as_str().unwrap())
        .collect();
    assert_eq!(forges.len(), 2);
    assert!(forges.contains(&"github") && forges.contains(&"bitbucket"));
    assert_eq!(state["watchedRepoCount"], 0);

    // The Bitbucket secret is JSON under bitbucket.org/<account_id>, never in a response.
    let secret = env
        .store
        .get(&format!("bitbucket.org/{BB_ACCOUNT_ID}"))
        .unwrap()
        .expect("bitbucket secret stored");
    let parsed: Value = serde_json::from_str(&secret).unwrap();
    assert_eq!(parsed, json!({ "email": BB_EMAIL, "token": BB_TOKEN }));
    assert_eq!(
        env.store.get("github.com/octo").unwrap().as_deref(),
        Some(GH_TOKEN)
    );
    for body in env.bodies.lock().unwrap().iter() {
        assert!(
            !body.contains(BB_TOKEN) && !body.contains(GH_TOKEN),
            "{body}"
        );
    }
    // The factory saw a Bitbucket secret with both parts.
    let built = env.built.lock().unwrap();
    assert!(
        built
            .iter()
            .any(|(f, s)| *f == Forge::Bitbucket && s.contains(BB_EMAIL))
    );
}

#[tokio::test]
async fn reconnecting_bitbucket_swaps_secret_slots_and_keeps_github() {
    let env = start().await;
    env.connect_github().await;
    env.connect_bitbucket().await;
    let (s, _) = env
        .post(
            "/api/accounts/bitbucket",
            &json!({ "email": "other@example.com", "token": "ATBB-second" }),
        )
        .await;
    assert_eq!(s, 200);
    let base = format!("bitbucket.org/{BB_ACCOUNT_ID}");
    assert!(env.store.get(&base).unwrap().is_none(), "old slot deleted");
    let slot2 = env.store.get(&format!("{base}#2")).unwrap().unwrap();
    assert!(slot2.contains("ATBB-second"));
    let (_, state) = env.get("/api/state").await;
    assert_eq!(state["accounts"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn bitbucket_connect_errors_name_the_problem() {
    let env = start().await;

    // No email, a bad email.
    let (s, v) = env
        .post("/api/accounts/bitbucket", &json!({ "token": BB_TOKEN }))
        .await;
    assert_eq!(s, 400, "{v}");
    assert!(v["error"].as_str().unwrap().contains("email"));
    let (s, _) = env
        .post(
            "/api/accounts/bitbucket/test",
            &json!({ "email": "not-an-email", "token": BB_TOKEN }),
        )
        .await;
    assert_eq!(s, 400);

    // Wrong email or token.
    env.mode.bad_creds.store(true, Ordering::SeqCst);
    let (s, v) = env
        .post(
            "/api/accounts/bitbucket",
            &json!({ "email": BB_EMAIL, "token": BB_TOKEN }),
        )
        .await;
    assert_eq!(s, 400);
    assert_eq!(v["code"], "tokenInvalid");
    assert!(v["error"].as_str().unwrap().contains("email or token"));
    env.mode.bad_creds.store(false, Ordering::SeqCst);

    // A missing scope is named, and nothing is stored.
    env.mode.missing_scope.store(true, Ordering::SeqCst);
    let (s, v) = env
        .post(
            "/api/accounts/bitbucket",
            &json!({ "email": BB_EMAIL, "token": BB_TOKEN }),
        )
        .await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["code"], "tokenPermission");
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .contains("`read:workspace:bitbucket`")
    );
    let (_, state) = env.get("/api/state").await;
    assert!(state["accounts"].as_array().unwrap().is_empty());
    assert!(
        env.store
            .get(&format!("bitbucket.org/{BB_ACCOUNT_ID}"))
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn bitbucket_test_route_notes_the_write_check() {
    let env = start().await;
    let (s, v) = env
        .post(
            "/api/accounts/bitbucket/test",
            &json!({ "email": BB_EMAIL, "token": BB_TOKEN }),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["login"], "bbnick");
    assert_eq!(v["displayName"], "Bitbucket Nick");
    assert_eq!(v["workspaces"], json!(["prr-sandbox"]));
    assert!(
        v["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap().contains("write:pullrequest:bitbucket"))
    );
    // The GitHub test route keeps its shape.
    let (s, v) = env
        .post("/api/accounts/github/test", &json!({ "token": GH_TOKEN }))
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["login"], "octo");
    assert_eq!(v["warnings"], json!([]));
    // Testing stores nothing.
    let (_, state) = env.get("/api/state").await;
    assert!(state["accounts"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn repos_per_forge_and_the_old_github_alias() {
    let env = start().await;
    let (s, v) = env.get("/api/forges/bitbucket/repos").await;
    assert_eq!(s, 409);
    assert_eq!(v["error"], "no Bitbucket account connected");
    let (s, _) = env.get("/api/forges/gitlab/repos").await;
    assert_eq!(s, 404);

    env.connect_github().await;
    env.connect_bitbucket().await;
    let (s, v) = env.get("/api/forges/bitbucket/repos").await;
    assert_eq!(s, 200);
    assert_eq!(v[0]["forge"], "bitbucket");
    assert_eq!(v[0]["owner"], "prr-sandbox");
    let (s, v) = env.get("/api/forges/github/repos").await;
    assert_eq!(s, 200);
    assert_eq!(v[0]["forge"], "github");
    let (s, alias) = env.get("/api/github/repos").await;
    assert_eq!(s, 200);
    assert_eq!(alias, v);
}

#[tokio::test]
async fn watched_repos_are_kept_per_forge() {
    let env = start().await;
    env.connect_github().await;
    env.connect_bitbucket().await;

    // No forge in the body means GitHub, as before.
    let (s, _) = env
        .put(
            "/api/watched-repos",
            &json!({ "repos": [{ "owner": "ianwijma", "name": "prr-sandbox" }] }),
        )
        .await;
    assert_eq!(s, 204);
    let (s, _) = env
        .put(
            "/api/watched-repos",
            &json!({ "forge": "bitbucket", "repos": [
                { "owner": "prr-sandbox", "name": "widgets" },
                { "owner": "prr-sandbox", "name": "gadgets" },
            ] }),
        )
        .await;
    assert_eq!(s, 204);

    let (_, all) = env.get("/api/watched-repos").await;
    assert_eq!(all.as_array().unwrap().len(), 3);
    let (_, bb) = env.get("/api/watched-repos?forge=bitbucket").await;
    let bb = bb.as_array().unwrap();
    assert_eq!(bb.len(), 2);
    assert!(bb.iter().all(|r| r["forge"] == "bitbucket"));
    let (_, gh) = env.get("/api/watched-repos?forge=github").await;
    assert_eq!(gh.as_array().unwrap().len(), 1);
    assert_eq!(gh[0]["forge"], "github");

    // Replacing one forge leaves the other.
    env.put(
        "/api/watched-repos",
        &json!({ "forge": "bitbucket", "repos": [] }),
    )
    .await;
    let (_, all) = env.get("/api/watched-repos").await;
    assert_eq!(all.as_array().unwrap().len(), 1);

    // A forge without an account is a 409.
    let (_, state) = env.get("/api/state").await;
    let bb_id = state["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["forge"] == "bitbucket")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    assert_eq!(env.delete(&format!("/api/accounts/{bb_id}")).await.0, 204);
    let (s, _) = env
        .put(
            "/api/watched-repos",
            &json!({ "forge": "bitbucket", "repos": [] }),
        )
        .await;
    assert_eq!(s, 409);
}

#[tokio::test]
async fn watched_repos_with_per_item_forge_replace_every_forge() {
    let env = start().await;
    env.connect_github().await;
    env.connect_bitbucket().await;
    let (s, _) = env
        .put(
            "/api/watched-repos",
            &json!({ "repos": [
                { "forge": "github", "owner": "ianwijma", "name": "prr-sandbox" },
                { "forge": "bitbucket", "owner": "prr-sandbox", "name": "widgets" },
            ] }),
        )
        .await;
    assert_eq!(s, 204);
    let (_, all) = env.get("/api/watched-repos").await;
    assert_eq!(all.as_array().unwrap().len(), 2);

    // A forge without an item is emptied.
    let (s, _) = env
        .put(
            "/api/watched-repos",
            &json!({ "repos": [
                { "forge": "bitbucket", "owner": "prr-sandbox", "name": "gadgets" },
            ] }),
        )
        .await;
    assert_eq!(s, 204);
    let (_, all) = env.get("/api/watched-repos").await;
    let all = all.as_array().unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["forge"], "bitbucket");
    assert_eq!(all[0]["name"], "gadgets");
}

#[tokio::test]
async fn inbox_holds_both_forges_and_each_has_a_budget_chip() {
    let env = start().await;
    env.connect_github().await;
    env.connect_bitbucket().await;

    let inbox = env
        .wait_inbox("both forges synced", |v| {
            v["prs"].as_array().is_some_and(|p| p.len() == 2)
        })
        .await;
    let k = keys(&inbox);
    assert!(k.contains(&GH_KEY.to_owned()) && k.contains(&BB_KEY.to_owned()));
    let bb = inbox["prs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["prKey"] == BB_KEY)
        .unwrap();
    assert_eq!(bb["ref"]["forge"], "bitbucket");
    // The inbox answer carries one budget per forge, so chips show before the first event.
    let mut chips: Vec<&str> = inbox["budgets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["forge"].as_str().unwrap())
        .collect();
    chips.sort_unstable();
    assert_eq!(chips, vec!["bitbucket", "github"]);
    assert_eq!(inbox["repoCaps"], json!([]));

    // One budget event per forge replays to a new subscriber.
    let seen = env
        .events_until(|e| e["type"] == "budget" && e["budget"]["forge"] == "bitbucket")
        .await;
    let mut forges: Vec<&str> = seen
        .iter()
        .filter(|e| e["type"] == "budget")
        .map(|e| e["budget"]["forge"].as_str().unwrap())
        .collect();
    forges.sort_unstable();
    forges.dedup();
    assert_eq!(forges, vec!["bitbucket", "github"], "{seen:?}");
    let bb_budget = seen
        .iter()
        .find(|e| e["type"] == "budget" && e["budget"]["forge"] == "bitbucket")
        .unwrap();
    assert_eq!(bb_budget["budget"]["estimated"], true);
}

#[tokio::test]
async fn bitbucket_token_failure_shows_a_bitbucket_banner_and_keeps_github() {
    let env = start().await;
    env.connect_github().await;
    env.connect_bitbucket().await;
    env.wait_inbox("both synced", |v| {
        v["prs"].as_array().is_some_and(|p| p.len() == 2)
    })
    .await;

    env.mode.bitbucket_inbox_401.store(true, Ordering::SeqCst);
    assert_eq!(env.post("/api/sync", &json!({})).await.0, 202);
    let seen = env
        .events_until(|e| e["type"] == "banner" && e["kind"] == "tokenInvalid")
        .await;
    let banner = seen.last().unwrap();
    assert_eq!(
        banner["message"],
        "Bitbucket token stopped working. Add a new token in Settings."
    );
    // GitHub's rows stay, and so do Bitbucket's last known ones.
    let (_, inbox) = env.get("/api/inbox").await;
    assert!(keys(&inbox).contains(&GH_KEY.to_owned()));
}

#[tokio::test]
async fn a_banner_of_a_recovered_forge_clears_while_the_other_forge_fails_without_one() {
    let env = start().await;
    env.connect_github().await;
    env.connect_bitbucket().await;
    env.wait_inbox("both synced", |v| {
        v["prs"].as_array().is_some_and(|p| p.len() == 2)
    })
    .await;

    env.mode.github_inbox_offline.store(true, Ordering::SeqCst);
    assert_eq!(env.post("/api/sync", &json!({})).await.0, 202);
    env.events_until(|e| e["type"] == "banner" && e["kind"] == "offline")
        .await;

    // GitHub recovers, Bitbucket answers 500 ("forge down": its own banner kind, M10 WP4).
    env.mode.github_inbox_offline.store(false, Ordering::SeqCst);
    env.mode.bitbucket_inbox_500.store(true, Ordering::SeqCst);
    assert_eq!(env.post("/api/sync", &json!({})).await.0, 202);
    for _ in 0..200 {
        if env.mode.bitbucket_500_calls.load(Ordering::SeqCst) > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    // A new subscriber replays the banner first, if there still is one.
    let seen = env
        .events_until(|e| e["type"] == "budget" && e["budget"]["forge"] == "bitbucket")
        .await;
    let banners: Vec<_> = seen.iter().filter(|e| e["type"] == "banner").collect();
    assert_eq!(
        banners.len(),
        1,
        "one banner, not the recovered forge's: {seen:?}"
    );
    assert_eq!(banners[0]["kind"], "forgeDown", "{seen:?}");
    assert_eq!(banners[0]["forge"], "bitbucket", "{seen:?}");
}

#[tokio::test]
async fn removing_one_account_leaves_the_other_forge() {
    let env = start().await;
    env.connect_github().await;
    env.connect_bitbucket().await;
    env.wait_inbox("both synced", |v| {
        v["prs"].as_array().is_some_and(|p| p.len() == 2)
    })
    .await;
    let (_, state) = env.get("/api/state").await;
    let bb_id = state["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["forge"] == "bitbucket")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    assert_eq!(env.delete(&format!("/api/accounts/{bb_id}")).await.0, 204);
    assert_eq!(env.delete("/api/accounts/nope").await.0, 404);
    assert!(
        env.store
            .get(&format!("bitbucket.org/{BB_ACCOUNT_ID}"))
            .unwrap()
            .is_none()
    );
    let inbox = env
        .wait_inbox("github only", |v| {
            v["prs"].as_array().is_some_and(|p| p.len() == 1)
        })
        .await;
    assert_eq!(keys(&inbox), vec![GH_KEY.to_owned()]);
}

#[tokio::test]
async fn local_state_works_on_a_bitbucket_row() {
    let env = start().await;
    env.connect_bitbucket().await;
    env.wait_inbox("bitbucket synced", |v| {
        v["prs"].as_array().is_some_and(|p| p.len() == 1)
    })
    .await;
    let enc = BB_KEY
        .replace(':', "%3A")
        .replace('/', "%2F")
        .replace('#', "%23");
    let (s, v) = env
        .put(&format!("/api/prs/{enc}/local"), &json!({ "done": true }))
        .await;
    assert_eq!(s, 204, "{v}");
    let (_, inbox) = env.get("/api/inbox").await;
    assert!(inbox["prs"][0]["doneUntilSha"].is_string(), "{inbox}");
}
