//! Plan 4.9 "local data": the config dir, the DB and its WAL/SHM, and the secrets fallback file
//! are private; the DB holds no token.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use prr_core::db::Db;
use prr_core::paths::Paths;
use prr_core::secrets::FileStore;
use prr_server::{Asset, AssetSource, ServerConfig, serve};
use prr_testkit::{CLASSIC_TOKEN, FakeGitHub};
use serde_json::json;

const SESSION: &str = "session-token-FAKE";

struct NoAssets;
impl AssetSource for NoAssets {
    fn get(&self, _path: &str) -> Option<Asset> {
        None
    }
}

fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

#[tokio::test]
async fn data_files_are_private_and_the_db_holds_no_token() {
    // SAFETY: only the creation mask of this process; 022 is the common default.
    unsafe { libc::umask(0o022) };
    let fake = FakeGitHub::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let paths = Paths::new(tmp.path().join("config/prr"));
    paths.ensure().unwrap();
    let db = Db::open(paths.db()).await.unwrap();
    let mut cfg = ServerConfig::new(0, SESSION.into(), Arc::new(NoAssets), paths.clone(), db);
    cfg.secrets = Some(Box::new(FileStore::new(paths.tokens())));
    cfg.github_api_url = Some(fake.base_url());
    cfg.poll_interval = Duration::from_secs(3600);
    let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();

    let c = reqwest::Client::new();
    let r = c
        .post(format!("http://{addr}/api/accounts/github"))
        .header("cookie", format!("prr_session={SESSION}"))
        .json(&json!({ "token": CLASSIC_TOKEN }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    // Let the first sync write its rows (and the WAL grow).
    for _ in 0..100 {
        let v: serde_json::Value = c
            .get(format!("http://{addr}/api/inbox"))
            .header("cookie", format!("prr_session={SESSION}"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if !v["syncedAt"].is_null() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let dir = paths.dir();
    assert_eq!(mode(dir), 0o700, "config dir");
    for name in ["prr.db", "prr.db-wal", "prr.db-shm", "tokens"] {
        let p = dir.join(name);
        if p.exists() {
            assert_eq!(mode(&p), 0o600, "{name}");
        } else {
            assert_ne!(name, "prr.db", "missing db");
            assert_ne!(name, "tokens", "the secrets file must exist after auth add");
        }
    }
    assert!(
        dir.join("prr.db-wal").exists(),
        "WAL file expected while the db is open"
    );

    // The token is in the secrets file and in no database file.
    assert!(
        std::fs::read_to_string(paths.tokens())
            .unwrap()
            .contains(CLASSIC_TOKEN)
    );
    for name in ["prr.db", "prr.db-wal", "prr.db-shm"] {
        let bytes = std::fs::read(dir.join(name)).unwrap_or_default();
        assert!(
            !bytes
                .windows(CLASSIC_TOKEN.len())
                .any(|w| w == CLASSIC_TOKEN.as_bytes()),
            "token found in {name}"
        );
        assert!(
            !bytes
                .windows(b"FAKEclassic".len())
                .any(|w| w == b"FAKEclassic"),
            "token material found in {name}"
        );
    }
}
