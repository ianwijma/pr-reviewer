use std::borrow::Cow;
use std::net::SocketAddr;
use std::sync::Arc;

use prr_server::{Asset, AssetSource, ServerConfig, serve};
use reqwest::{Client, StatusCode, redirect::Policy};

const TOKEN: &str = "good-token-FAKE";

struct Fake;
impl AssetSource for Fake {
    fn get(&self, path: &str) -> Option<Asset> {
        (path == "index.html").then(|| Asset {
            bytes: Cow::Borrowed(b"<html>app</html>"),
            mime: "text/html".into(),
            etag: "x".into(),
        })
    }
}

async fn start() -> (
    SocketAddr,
    tokio::task::JoinHandle<anyhow::Result<()>>,
    Client,
) {
    let db = prr_core::db::Db::open_in_memory().await.unwrap();
    let paths = prr_core::paths::Paths::new(std::env::temp_dir().join("prr-security-test"));
    let cfg = ServerConfig::new(0, TOKEN.into(), Arc::new(Fake), paths, db);
    let (addr, h) = serve(cfg, std::future::pending()).await.unwrap();
    let c = Client::builder().redirect(Policy::none()).build().unwrap();
    (addr, h, c)
}

fn url(addr: SocketAddr, p: &str) -> String {
    format!("http://{addr}{p}")
}

#[tokio::test]
async fn api_without_cookie_is_403() {
    let (a, _h, c) = start().await;
    let r = c.get(url(a, "/api/x")).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = c.get(url(a, "/themes/user/a.css")).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    // With the cookie it passes the guard (and is then a plain 404).
    let r = c
        .get(url(a, "/api/x"))
        .header("cookie", format!("prr_session={TOKEN}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
    let r = c
        .get(url(a, "/api/x"))
        .header("cookie", "prr_session=wrong")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn bad_host_is_403() {
    let (a, _h, c) = start().await;
    for host in ["evil.example", "127.0.0.1", "localhost:1"] {
        let r = c
            .get(url(a, "/api/health"))
            .header("host", host)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN, "{host}");
    }
    let r = c
        .get(url(a, "/api/health"))
        .header("host", format!("localhost:{}", a.port()))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
}

#[tokio::test]
async fn bad_origin_is_403() {
    let (a, _h, c) = start().await;
    for o in ["http://evil.example", "null", "https://127.0.0.1:1"] {
        let r = c
            .get(url(a, "/api/health"))
            .header("origin", o)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN, "{o}");
    }
    let r = c
        .get(url(a, "/api/health"))
        .header("origin", format!("http://127.0.0.1:{}", a.port()))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
}

#[tokio::test]
async fn good_token_sets_cookie_and_redirects() {
    let (a, _h, c) = start().await;
    let r = c.get(url(a, &format!("/?t={TOKEN}"))).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::SEE_OTHER);
    assert_eq!(r.headers()["location"], "/");
    let cookie = r.headers()["set-cookie"].to_str().unwrap();
    assert_eq!(
        cookie,
        format!("prr_session={TOKEN}; HttpOnly; SameSite=Strict; Path=/")
    );
}

#[tokio::test]
async fn bad_token_is_403() {
    let (a, _h, c) = start().await;
    let r = c.get(url(a, "/?t=bad")).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    assert!(r.headers().get("set-cookie").is_none());
}

#[tokio::test]
async fn health_without_cookie_and_no_cors() {
    let (a, _h, c) = start().await;
    let r = c.get(url(a, "/api/health")).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert!(
        r.headers()
            .keys()
            .all(|k| !k.as_str().starts_with("access-control-"))
    );
    assert_eq!(r.text().await.unwrap(), r#"{"ok":true}"#);
}

#[tokio::test]
async fn html_has_csp_and_hardening_headers() {
    let (a, _h, c) = start().await;
    let r = c.get(url(a, "/")).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let csp = r.headers()["content-security-policy"].to_str().unwrap();
    assert!(csp.starts_with("default-src 'self'; style-src 'self' 'unsafe-inline'"));
    assert!(csp.ends_with("frame-ancestors 'none'"));
    assert_eq!(r.headers()["x-content-type-options"], "nosniff");
    assert_eq!(r.headers()["referrer-policy"], "no-referrer");
    assert!(
        r.headers()
            .keys()
            .all(|k| !k.as_str().starts_with("access-control-"))
    );
}

#[tokio::test]
async fn shutdown_needs_token_and_stops_server() {
    let (a, h, c) = start().await;
    let r = c.post(url(a, "/api/shutdown")).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = c
        .post(url(a, "/api/shutdown"))
        .header("x-prr-token", TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    tokio::time::timeout(std::time::Duration::from_secs(5), h)
        .await
        .expect("server stops")
        .unwrap()
        .unwrap();
}
