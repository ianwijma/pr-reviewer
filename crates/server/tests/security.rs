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
    assert!(csp.ends_with("frame-ancestors 'none'; base-uri 'none'; form-action 'self'"));
    // Avatars are shown (inbox rows, review header): GitHub's avatar host and Atlassian's avatar host for Bitbucket
    // (decision 209). No other remote origin may be listed.
    assert!(csp.contains(
        "img-src 'self' data: https://avatars.githubusercontent.com https://avatar-management--avatars.us-west-2.prod.public.atl-paas.net;"
    ));
    assert_eq!(csp.matches("https://").count(), 2, "{csp}");
    assert_eq!(r.headers()["x-content-type-options"], "nosniff");
    assert_eq!(r.headers()["referrer-policy"], "no-referrer");
    assert!(
        r.headers()
            .keys()
            .all(|k| !k.as_str().starts_with("access-control-"))
    );
}

const HARDENING: [(&str, &str); 2] = [
    ("x-content-type-options", "nosniff"),
    ("referrer-policy", "no-referrer"),
];

fn assert_hardened(r: &reqwest::Response) {
    for (k, v) in HARDENING {
        assert_eq!(
            r.headers().get(k).map(|v| v.as_bytes()),
            Some(v.as_bytes()),
            "{k}"
        );
    }
}

/// Every kind of route: the API, the event stream (SSE), the page, a static asset, a user theme.
const ROUTES: [&str; 6] = [
    "/api/health",
    "/api/events",
    "/",
    "/index.html",
    "/assets/app.js",
    "/themes/user/a.css",
];

#[tokio::test]
async fn host_and_origin_are_checked_on_every_kind_of_route() {
    let (a, _h, c) = start().await;
    for path in ROUTES {
        for (name, value) in [
            ("host", "evil.example".to_owned()),
            ("host", "127.0.0.1".to_owned()),
            ("origin", "http://evil.example".to_owned()),
            ("origin", "null".to_owned()),
            (
                "origin",
                format!("http://127.0.0.1:{}.evil.example", a.port()),
            ),
        ] {
            // Even with a valid cookie: a wrong Host or Origin is never enough.
            let r = c
                .get(url(a, path))
                .header("cookie", format!("prr_session={TOKEN}"))
                .header(name, &value)
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), StatusCode::FORBIDDEN, "{path} {name}: {value}");
        }
    }
}

#[tokio::test]
async fn cross_site_writes_with_the_cookie_are_refused() {
    let (a, _h, c) = start().await;
    // A page on another origin makes the browser send the cookie; the Origin header gives it away.
    let r = c
        .post(url(a, "/api/accounts/github"))
        .header("cookie", format!("prr_session={TOKEN}"))
        .header("origin", "http://evil.example")
        .header("content-type", "text/plain")
        .body(r#"{"token":"x"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn forbidden_answers_carry_the_hardening_headers() {
    let (a, _h, c) = start().await;
    let r = c.get(url(a, "/api/x")).send().await.unwrap(); // no cookie
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    assert_hardened(&r);
    let r = c.get(url(a, "/?t=bad")).send().await.unwrap(); // bad token
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    assert_hardened(&r);
    let r = c
        .get(url(a, "/api/health"))
        .header("host", "evil.example")
        .send()
        .await
        .unwrap(); // bad host
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    assert_hardened(&r);
    let r = c
        .get(url(a, "/api/health"))
        .header("origin", "http://evil.example")
        .send()
        .await
        .unwrap(); // bad origin
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    assert_hardened(&r);
}

#[tokio::test]
async fn token_compare_rejects_near_misses() {
    let (a, _h, c) = start().await;
    let mut variants = vec![
        String::new(),
        TOKEN[..TOKEN.len() - 1].to_owned(),
        format!("{TOKEN}x"),
        TOKEN.to_uppercase(),
    ];
    // One flipped character in every position.
    for i in 0..TOKEN.len() {
        let mut b = TOKEN.as_bytes().to_vec();
        b[i] = if b[i] == b'z' { b'y' } else { b'z' };
        variants.push(String::from_utf8(b).unwrap());
    }
    for v in variants {
        let r = c.get(url(a, &format!("/?t={v}"))).send().await.unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN, "?t={v}");
        let r = c
            .get(url(a, "/api/x"))
            .header("cookie", format!("prr_session={v}"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN, "cookie {v}");
        let r = c
            .post(url(a, "/api/shutdown"))
            .header("x-prr-token", &v)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN, "header {v}");
    }
}

#[tokio::test]
async fn server_listens_on_loopback_only() {
    let (a, _h, _c) = start().await;
    assert_eq!(a.ip().to_string(), "127.0.0.1");
    assert_ne!(a.port(), 0);
    // Reachable on loopback; not on any other local address of this machine's wildcard.
    let r = Client::new()
        .get(url(a, "/api/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let other = SocketAddr::from(([127, 0, 0, 2], a.port()));
    let r = Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .build()
        .unwrap()
        .get(format!("http://{other}/api/health"))
        .header("host", format!("127.0.0.1:{}", a.port()))
        .send()
        .await;
    assert!(r.is_err(), "bound to more than 127.0.0.1");
}

#[tokio::test]
async fn writes_need_the_cookie_and_a_json_body_and_never_come_from_get() {
    let (a, _h, c) = start().await;
    let body = r#"{"token":"ghp_FAKEx"}"#;
    // No cookie.
    let r = c
        .post(url(a, "/api/accounts/github"))
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    // Cookie but not JSON (what a cross-site form or `fetch` with `text/plain` can send).
    for ct in [
        "text/plain",
        "application/x-www-form-urlencoded",
        "multipart/form-data",
    ] {
        let r = c
            .post(url(a, "/api/accounts/github"))
            .header("cookie", format!("prr_session={TOKEN}"))
            .header("content-type", ct)
            .body(body)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE, "{ct}");
    }
    // A GET on a write path never writes.
    let r = c
        .get(url(a, "/api/accounts/github"))
        .header("cookie", format!("prr_session={TOKEN}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::METHOD_NOT_ALLOWED);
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
