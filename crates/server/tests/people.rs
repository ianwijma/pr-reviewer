//! M6b watched people through the real server and Bitbucket adapter against `FakeBitbucket`:
//! the `/api/people` routes and what an enabled group does to the inbox.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use prr_bitbucket::{BitbucketAdapter, BitbucketClient, NoSleepClock};
use prr_core::db::{Db, NewWatchedRepo};
use prr_core::secrets::{MemoryStore, SecretResult, SecretStore, StoreKind};
use prr_server::factory::{AdapterFactory, BitbucketSecret};
use prr_server::{Asset, AssetSource, ServerConfig, serve};
use prr_testkit::FakeBitbucket;
use prr_testkit::bitbucket::{EMAIL, VALID_TOKEN, WORKSPACE};
use reqwest::Client;
use serde_json::{Value, json};

const SESSION: &str = "session-token-FAKE";
const ALICE_UUID: &str = "{11111111-aaaa-4bbb-8ccc-000000000002}";
const ALICE_ACCOUNT: &str = "712020:11111111-aaaa-4bbb-8ccc-000000000002";
const API1: &str = "bitbucket:bitbucket.org/prr-sandbox/api#1";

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

struct Env {
    addr: SocketAddr,
    c: Client,
    _fake: FakeBitbucket,
    db: Db,
    account_id: i64,
    _dir: tempfile::TempDir,
}

async fn start() -> Env {
    let fake = FakeBitbucket::start().await;
    let dir = tempfile::tempdir().unwrap();
    let paths = prr_core::paths::Paths::new(dir.path());
    let db = Db::open_in_memory().await.unwrap();
    let base = fake.base_url();
    let factory: AdapterFactory = Arc::new(move |_, raw| {
        let s = BitbucketSecret::parse(raw)?;
        let client = BitbucketClient::with_clock(
            Some(&base),
            s.email,
            s.token,
            Arc::new(NoSleepClock::default()),
        )?;
        Ok(Arc::new(BitbucketAdapter::new(client)) as _)
    });
    let mut cfg = ServerConfig::new(0, SESSION.into(), Arc::new(NoAssets), paths, db.clone());
    cfg.secrets = Some(Box::new(SharedStore(Arc::new(MemoryStore::new()))));
    cfg.adapters = Some(factory);
    cfg.poll_interval = Duration::from_secs(3600);
    let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();
    let mut env = Env {
        addr,
        c: Client::new(),
        _fake: fake,
        db,
        account_id: 0,
        _dir: dir,
    };
    let (s, v) = env
        .send(
            reqwest::Method::POST,
            "/api/accounts/bitbucket",
            Some(json!({"email": EMAIL, "token": VALID_TOKEN})),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let account = env.db.list_accounts().await.unwrap().remove(0);
    env.account_id = account.id;
    // Only `web` is watched: Alice's PRs can only arrive through her own call.
    env.db
        .replace_watched_repos(
            account.id,
            vec![NewWatchedRepo {
                owner: WORKSPACE.into(),
                repo: "web".into(),
                enabled: true,
            }],
        )
        .await
        .unwrap();
    env
}

impl Env {
    async fn send(&self, m: reqwest::Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut rb = self
            .c
            .request(m, format!("http://{}{path}", self.addr))
            .header("cookie", format!("prr_session={SESSION}"));
        if let Some(b) = body {
            rb = rb.json(&b);
        }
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
        self.send(reqwest::Method::GET, path, None).await
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        self.send(reqwest::Method::POST, path, Some(body)).await
    }

    async fn patch(&self, path: &str, body: Value) -> (u16, Value) {
        self.send(reqwest::Method::PATCH, path, Some(body)).await
    }

    async fn delete(&self, path: &str) -> (u16, Value) {
        self.send(reqwest::Method::DELETE, path, None).await
    }

    async fn make_group(&self, name: &str) -> i64 {
        let (s, v) = self
            .post(
                "/api/people/groups",
                json!({"accountId": self.account_id, "name": name}),
            )
            .await;
        assert_eq!(s, 200, "{v}");
        v["id"].as_i64().unwrap()
    }

    /// Poll the inbox until `cond` holds.
    async fn wait_inbox(&self, what: &str, cond: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..100 {
            let (s, v) = self.get("/api/inbox").await;
            if s == 200 && cond(&v) {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("inbox never showed: {what}");
    }
}

fn people_keys(inbox: &Value) -> Vec<String> {
    let mut keys: Vec<String> = inbox["prs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| {
            p["sections"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s == "watchedAuthor")
        })
        .map(|p| p["prKey"].as_str().unwrap().to_owned())
        .collect();
    keys.sort();
    keys
}

#[tokio::test]
async fn group_routes_validate_and_cascade() {
    let env = start().await;
    let (s, v) = env.get("/api/people/groups").await;
    assert_eq!((s, v["groups"].as_array().unwrap().len()), (200, 0));

    let g = env.make_group("  Team A ").await;
    let (s, v) = env.get("/api/people/groups").await;
    assert_eq!(s, 200);
    assert_eq!(v["groups"][0]["name"], "Team A");
    assert_eq!(v["groups"][0]["enabled"], true);

    // Bad name, duplicate name, unknown account.
    let body = |name: &str| json!({"accountId": env.account_id, "name": name});
    assert_eq!(env.post("/api/people/groups", body("  ")).await.0, 400);
    let (s, v) = env.post("/api/people/groups", body("Team A")).await;
    assert_eq!((s, v["code"].as_str()), (409, Some("groupExists")));
    let (s, _) = env
        .post("/api/people/groups", json!({"accountId": 999, "name": "X"}))
        .await;
    assert_eq!(s, 404);

    // Rename and switch off; a taken name is refused; unknown group is 404.
    let other = env.make_group("Team B").await;
    let (s, v) = env
        .patch(
            &format!("/api/people/groups/{g}"),
            json!({"name": "Core", "enabled": false}),
        )
        .await;
    assert_eq!(
        (s, v["name"].as_str(), v["enabled"].as_bool()),
        (200, Some("Core"), Some(false))
    );
    let (s, _) = env
        .patch(
            &format!("/api/people/groups/{other}"),
            json!({"name": "Core"}),
        )
        .await;
    assert_eq!(s, 409);
    assert_eq!(env.patch("/api/people/groups/999", json!({})).await.0, 404);

    // People: add by UUID, by account id (same person: refused), unknown id, no key.
    let url = format!("/api/people/groups/{g}/people");
    let (s, v) = env.post(&url, json!({"userId": ALICE_UUID})).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["userId"], ALICE_UUID);
    assert_eq!(v["login"], ALICE_ACCOUNT);
    assert_eq!(v["displayName"], "Alice Author");
    let person_id = v["id"].as_i64().unwrap();
    let (s, v) = env.post(&url, json!({"userId": ALICE_ACCOUNT})).await;
    assert_eq!((s, v["code"].as_str()), (409, Some("personExists")));
    let (s, v) = env
        .post(
            &url,
            json!({"userId": "{00000000-0000-0000-0000-000000000000}"}),
        )
        .await;
    assert_eq!((s, v["error"].as_str()), (404, Some("no such user")));
    assert_eq!(env.post(&url, json!({})).await.0, 400);
    assert_eq!(
        env.post(
            "/api/people/groups/999/people",
            json!({"userId": ALICE_UUID})
        )
        .await
        .0,
        404
    );

    // The list carries the person; removing works once.
    let (_, v) = env
        .get(&format!("/api/people/groups?accountId={}", env.account_id))
        .await;
    let group = v["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == g)
        .unwrap();
    assert_eq!(group["people"].as_array().unwrap().len(), 1);
    assert_eq!(env.delete(&format!("{url}/{person_id}")).await.0, 204);
    assert_eq!(env.delete(&format!("{url}/{person_id}")).await.0, 404);

    // Deleting a group takes its people along.
    assert_eq!(env.post(&url, json!({"userId": ALICE_UUID})).await.0, 200);
    assert_eq!(env.delete(&format!("/api/people/groups/{g}")).await.0, 204);
    assert_eq!(env.delete(&format!("/api/people/groups/{g}")).await.0, 404);
    let left: Vec<_> = env.db.list_enabled_people(env.account_id).await.unwrap();
    assert!(left.is_empty());
}

#[tokio::test]
async fn members_route_searches_a_workspace() {
    let env = start().await;
    let (s, v) = env
        .get(&format!(
            "/api/people/bitbucket/members?accountId={}&workspace={WORKSPACE}&q=bob",
            env.account_id
        ))
        .await;
    assert_eq!(s, 200, "{v}");
    let members = v["members"].as_array().unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0]["displayName"], "Bob Builder");
    assert_eq!(
        env.get("/api/people/bitbucket/members?workspace=").await.0,
        400
    );
}

#[tokio::test]
async fn an_enabled_group_fills_the_people_section_and_switching_it_off_empties_it() {
    let env = start().await;
    let g = env.make_group("Team A").await;
    let (s, v) = env
        .post(
            &format!("/api/people/groups/{g}/people"),
            json!({"userId": ALICE_UUID}),
        )
        .await;
    assert_eq!(s, 200, "{v}");

    // Adding a person starts a sync: Alice's two PRs arrive, one of them with the reason.
    let inbox = env
        .wait_inbox("Alice's PRs in People", |v| people_keys(v).len() == 2)
        .await;
    assert_eq!(inbox["sectionCounts"]["watchedAuthor"], 2);
    let api1 = inbox["prs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["prKey"] == API1)
        .unwrap();
    assert_eq!(api1["watchedBy"][0]["group"], "Team A");
    assert_eq!(api1["watchedBy"][0]["person"], "Alice Author");
    // `api` is not watched, so the review request stays out: People only (decision 165).
    assert_eq!(api1["sections"], json!(["watchedAuthor"]));

    // Off: the rows go with the next sync.
    let (s, _) = env
        .patch(
            &format!("/api/people/groups/{g}"),
            json!({"enabled": false}),
        )
        .await;
    assert_eq!(s, 200);
    let inbox = env
        .wait_inbox("People empty", |v| people_keys(v).is_empty())
        .await;
    assert_eq!(inbox["sectionCounts"]["watchedAuthor"], 0);
    assert!(
        !inbox["prs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["prKey"] == API1)
    );
}
