//! Large inputs (M10 WP3): a 5,000 PR inbox, GitHub PRs at and past the 3,000 file cap, a 20,000 line file,
//! 500 review threads. Fixtures are generated in `prr_testkit::large`. Measured numbers print with
//! `--nocapture` (see `docs/specs/m10-hardening.md` section 9).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use prr_core::db::Db;
use prr_core::secrets::{MemoryStore, SecretStore};
use prr_server::{Asset, AssetSource, ServerConfig, serve};
use prr_testkit::large::{self, INBOX_PRS, INBOX_REPOS};
use prr_testkit::{CLASSIC_TOKEN, FakeGitHub};
use reqwest::Client;
use serde_json::{Value, json};

const SESSION: &str = "session-token-FAKE";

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
    _dir: tempfile::TempDir,
}

async fn start(github: &str) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let paths = prr_core::paths::Paths::new(dir.path());
    let db = Db::open_in_memory().await.unwrap();
    let mut cfg = ServerConfig::new(0, SESSION.into(), Arc::new(NoAssets), paths, db.clone());
    cfg.secrets = Some(Box::new(Shared(Arc::new(MemoryStore::new()))));
    cfg.github_api_url = Some(github.to_owned());
    let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();
    Env {
        addr,
        c: Client::new(),
        db,
        _dir: dir,
    }
}

fn enc(key: &str) -> String {
    key.replace(':', "%3A")
        .replace('/', "%2F")
        .replace('#', "%23")
}

fn pr_key(short: &str) -> String {
    format!("github:github.com/{short}")
}

impl Env {
    fn req(&self, m: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.c
            .request(m, format!("http://{}{path}", self.addr))
            .header("cookie", format!("prr_session={SESSION}"))
    }

    async fn get(&self, path: &str) -> (u16, Value) {
        let r = self.req(reqwest::Method::GET, path).send().await.unwrap();
        let status = r.status().as_u16();
        let text = r.text().await.unwrap();
        (
            status,
            serde_json::from_str(&text).unwrap_or(Value::String(text)),
        )
    }

    async fn connect(&self) {
        let r = self
            .req(reqwest::Method::POST, "/api/accounts/github")
            .json(&json!({ "token": CLASSIC_TOKEN }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 200, "{:?}", r.text().await);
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

    async fn files(&self, short: &str) -> (Value, Duration) {
        let t = Instant::now();
        let (s, v) = self
            .get(&format!("/api/prs/{}/files?range=all", enc(&pr_key(short))))
            .await;
        let took = t.elapsed();
        assert_eq!(s, 200, "{v}");
        (v, took)
    }
}

#[tokio::test]
async fn inbox_of_5000_prs_over_200_repos_syncs_and_lists_fast() {
    let fake = FakeGitHub::start_large_inbox().await;
    let env = start(&fake.base_url()).await;
    let r = env
        .req(reqwest::Method::POST, "/api/accounts/github")
        .json(&json!({ "token": CLASSIC_TOKEN }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let repos: Vec<Value> = (0..INBOX_REPOS)
        .map(|r| json!({ "owner": large::INBOX_OWNER, "name": format!("svc-{r:03}") }))
        .collect();
    let before = large::inbox_requests();
    let started = Instant::now();
    let r = env
        .req(reqwest::Method::PUT, "/api/watched-repos")
        .json(&json!({ "repos": repos }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 204);

    let account = env.db.list_accounts().await.unwrap().remove(0);
    let mut cached = 0;
    while started.elapsed() < Duration::from_secs(90) {
        cached = env.db.list_pr_cache(account.id).await.unwrap().len();
        if cached == INBOX_PRS {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let sync = started.elapsed();
    assert_eq!(cached, INBOX_PRS, "the sync cached every PR");
    let requests = large::inbox_requests() - before;

    let t = Instant::now();
    let rows = env.db.list_pr_cache(account.id).await.unwrap();
    eprintln!("LARGE db read of {} rows: {:?}", rows.len(), t.elapsed());
    let t = Instant::now();
    // Time the server (request to last body byte), not the test's own JSON parse.
    let r = env
        .req(reqwest::Method::GET, "/api/inbox")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let text = r.text().await.unwrap();
    let route = t.elapsed();
    let inbox: Value = serde_json::from_str(&text).unwrap();
    eprintln!("LARGE inbox body {} bytes", text.len());
    assert_eq!(inbox["prs"].as_array().map_or(0, Vec::len), INBOX_PRS);
    // Measured 0.3 s in a release build and 0.85 s in a debug build on a dev machine; a loaded shared
    // CI runner took 2.4 s (debug). The ceiling only catches a gross regression (per-row queries,
    // quadratic work), so it is several times the worst observed time. The row count above is the
    // speed-independent check.
    let budget = if cfg!(debug_assertions) { 12 } else { 5 };
    assert!(
        route < Duration::from_secs(budget),
        "inbox route took {route:?}"
    );
    // Each search stays far below GitHub's 1,000 result cap, so nothing is reported as cut off.
    assert!(
        inbox["truncated"].as_array().is_none_or(Vec::is_empty),
        "{}",
        inbox["truncated"]
    );
    eprintln!("LARGE inbox: sync {sync:?}, {requests} GraphQL requests, /api/inbox {route:?}");
}

#[tokio::test]
async fn pr_with_3001_files_lists_the_first_3000_and_says_so() {
    let fake = FakeGitHub::start().await;
    let env = start(&fake.base_url()).await;
    env.connect().await;
    let (v, took) = env.files(large::CAPPED).await;
    assert_eq!(v["shown"], large::GITHUB_FILE_CAP);
    assert_eq!(v["changedFiles"], large::CAPPED_FILES);
    assert_eq!(v["files"].as_array().unwrap().len(), large::GITHUB_FILE_CAP);
    assert!(took < Duration::from_secs(60), "{took:?}");
    eprintln!("LARGE 3001 files: files route {took:?}");
}

#[tokio::test]
async fn file_without_patch_is_flagged_truncated_and_the_rest_keep_theirs() {
    let fake = FakeGitHub::start().await;
    let env = start(&fake.base_url()).await;
    env.connect().await;
    let (v, _) = env.files(large::NO_PATCH).await;
    let files = v["files"].as_array().unwrap();
    assert_eq!(files.len(), large::NO_PATCH_FILES);
    let big = files
        .iter()
        .find(|f| f["path"] == large::NO_PATCH_PATH)
        .unwrap();
    assert_eq!(big["truncated"], true);
    assert!(big["patch"].is_null());
    assert_eq!(
        files.iter().filter(|f| f["patch"].is_string()).count(),
        large::NO_PATCH_FILES - 1
    );
}

#[tokio::test]
async fn pr_with_350_files_pages_past_the_compare_cap() {
    let fake = FakeGitHub::start().await;
    let env = start(&fake.base_url()).await;
    env.connect().await;
    let (v, _) = env.files(large::BIG_LIST).await;
    assert_eq!(v["shown"], large::BIG_LIST_FILES);
    assert_eq!(v["changedFiles"], large::BIG_LIST_FILES);
}

#[tokio::test]
async fn one_20000_line_file_comes_through_whole() {
    let fake = FakeGitHub::start().await;
    let env = start(&fake.base_url()).await;
    env.connect().await;
    let (v, took) = env.files(large::BIG_FILE).await;
    let f = &v["files"][0];
    let patch = f["patch"].as_str().unwrap();
    assert_eq!(patch.lines().count(), large::BIG_FILE_LINES as usize + 1);
    assert_eq!(f["additions"], large::BIG_FILE_LINES);
    eprintln!(
        "LARGE 20,000 line file: files route {took:?}, patch {} bytes",
        patch.len()
    );
}

#[tokio::test]
async fn detail_with_500_review_threads() {
    let fake = FakeGitHub::start().await;
    let env = start(&fake.base_url()).await;
    env.connect().await;
    let t = Instant::now();
    let (s, d) = env
        .get(&format!("/api/prs/{}", enc(&pr_key(large::THREADS))))
        .await;
    let took = t.elapsed();
    assert_eq!(s, 200, "{d}");
    assert_eq!(d["threads"].as_array().unwrap().len(), large::THREAD_COUNT);
    eprintln!("LARGE 500 threads: detail route {took:?}");
}
