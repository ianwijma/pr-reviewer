use std::borrow::Cow;
use std::net::SocketAddr;
use std::sync::Arc;

use prr_server::{Asset, AssetSource, ServerConfig, serve};
use reqwest::{Client, StatusCode, redirect::Policy};
use serde_json::{Value, json};

const TOKEN: &str = "good-token-FAKE";
const INDEX: &str = "<!doctype html>\n<html lang=\"en\" data-prr-theme=\"raycast\">\n<head>\n\
<link id=\"prr-theme\" rel=\"stylesheet\" href=\"/themes/raycast.css\" />\n</head></html>";

struct Fake;
impl AssetSource for Fake {
    fn get(&self, path: &str) -> Option<Asset> {
        (path == "index.html").then(|| Asset {
            bytes: Cow::Borrowed(INDEX.as_bytes()),
            mime: "text/html".into(),
            etag: "x".into(),
        })
    }
}

struct Env {
    addr: SocketAddr,
    c: Client,
    dir: tempfile::TempDir,
}

async fn start() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let paths = prr_core::paths::Paths::new(dir.path());
    std::fs::create_dir_all(paths.themes()).unwrap();
    let db = prr_core::db::Db::open_in_memory().await.unwrap();
    let cfg = ServerConfig::new(0, TOKEN.into(), Arc::new(Fake), paths, db);
    let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();
    let c = Client::builder().redirect(Policy::none()).build().unwrap();
    Env { addr, c, dir }
}

impl Env {
    fn get(&self, p: &str) -> reqwest::RequestBuilder {
        self.c
            .get(format!("http://{}{p}", self.addr))
            .header("cookie", format!("prr_session={TOKEN}"))
    }

    fn put_settings(&self, body: &Value) -> reqwest::RequestBuilder {
        self.c
            .put(format!("http://{}/api/settings", self.addr))
            .header("cookie", format!("prr_session={TOKEN}"))
            .json(body)
    }

    fn write_theme(&self, name: &str, css: &str) {
        std::fs::write(self.dir.path().join("themes").join(name), css).unwrap();
    }

    async fn index(&self) -> String {
        self.get("/").send().await.unwrap().text().await.unwrap()
    }
}

#[tokio::test]
async fn settings_round_trip() {
    let e = start().await;
    let v: Value = e
        .get("/api/settings")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ai = json!({
        "engine": "claude-code", "models": {"claudeCode": null, "codex": null},
        "maxConcurrent": 2, "handOver": false, "claudeStrictMcp": true,
        "limits": {"reviewTurns": 60, "reviewMinutes": 20, "chatTurns": 30, "chatMinutes": 10},
        "rules": {}, "verify": true,
        "claude": {"binaryPath": null, "configDir": null},
        "codex": {"binaryPath": null, "configDir": null}
    });
    let defaults = json!(prr_core::risk::default_sensitive());
    assert!(defaults.as_array().is_some_and(|a| !a.is_empty()));
    assert_eq!(
        v,
        json!({
            "theme": "raycast", "modes": {}, "sort": "risk",
            "diffLayout": "unified", "diffContinuous": false,
            "hideNoise": true, "hideWhitespace": false, "fileOrder": "concern",
            "notify": "reviewRequests", "ai": ai,
            "risk": {"repos": {}}, "riskDefaults": defaults,
            "checkout": {"enabled": true, "cleanupDays": 7, "scanRoots": []},
            "update": {"check": true}
        })
    );

    // A PUT without `ai` keeps the stored AI settings, which the answer shows.
    let mut body = json!({
        "theme": "linear", "modes": {"linear": "dark", "raycast": "light"}, "sort": "size",
        "diffLayout": "split", "diffContinuous": true, "hideNoise": false, "hideWhitespace": true,
        "fileOrder": "folder"
    });
    let r = e.put_settings(&body).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    body["notify"] = json!("reviewRequests");
    body["ai"] = ai;
    body["risk"] = json!({"repos": {}});
    body["riskDefaults"] = defaults;
    body["checkout"] = json!({"enabled": true, "cleanupDays": 7, "scanRoots": []});
    body["update"] = json!({"check": true});
    assert_eq!(r.json::<Value>().await.unwrap(), body);

    let v: Value = e
        .get("/api/settings")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v, body);

    let r = e
        .put_settings(&json!({"theme": "", "modes": {}, "sort": "size"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
}

/// Relative binary and config paths, and bad scan roots, are refused on save.
#[tokio::test]
async fn relative_ai_paths_and_bad_scan_roots_are_rejected() {
    let e = start().await;
    let put = |extra: Value| {
        let mut body = json!({"theme": "raycast", "modes": {}, "sort": "risk"});
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        e.put_settings(&body)
    };
    let ai = |claude: Value| {
        json!({"ai": {
            "engine": "claude-code", "models": {"claudeCode": null, "codex": null},
            "maxConcurrent": 2, "handOver": false, "claudeStrictMcp": true,
            "limits": {"reviewTurns": 60, "reviewMinutes": 20, "chatTurns": 30, "chatMinutes": 10},
            "rules": {}, "verify": true,
            "claude": claude, "codex": {"binaryPath": null, "configDir": null}
        }})
    };
    for bad in [
        json!({"binaryPath": "bin/claude", "configDir": null}),
        json!({"binaryPath": null, "configDir": "cfg"}),
        json!({"binaryPath": "~bob/claude", "configDir": null}),
    ] {
        let r = put(ai(bad)).send().await.unwrap();
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    }
    let ok = json!({"binaryPath": "claude2", "configDir": "/tmp/cfg"});
    assert_eq!(put(ai(ok)).send().await.unwrap().status(), StatusCode::OK);

    let co =
        |roots: Value| json!({"checkout": {"enabled": true, "cleanupDays": 7, "scanRoots": roots}});
    let too_many: Vec<String> = (0..51).map(|i| format!("/r{i}")).collect();
    for bad in [json!(["code"]), json!(["../x"]), json!(too_many)] {
        let r = put(co(bad)).send().await.unwrap();
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    }
    let r = put(co(json!(["~/code", "/srv/git"]))).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
}

/// The update switch is saved by a PUT; a PUT without it leaves it alone; the skipped version cannot be written.
#[tokio::test]
async fn update_check_switch_round_trip_and_skipped_version_is_read_only() {
    let e = start().await;
    let put = |extra: Value| {
        let mut body = json!({"theme": "raycast", "modes": {}, "sort": "risk"});
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        e.put_settings(&body)
    };
    let r = put(json!({"update": {"check": false, "skippedVersion": "9.9.9"}}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(
        r.json::<Value>().await.unwrap()["update"],
        json!({"check": false}),
        "the switch is saved, the skipped version is not taken from a PUT"
    );
    // A PUT without `update` keeps the switch.
    let r = put(json!({})).send().await.unwrap();
    assert_eq!(
        r.json::<Value>().await.unwrap()["update"],
        json!({"check": false})
    );
    let r = put(json!({"update": {"check": true}}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        r.json::<Value>().await.unwrap()["update"],
        json!({"check": true})
    );
}

#[tokio::test]
async fn risk_settings_round_trip_and_bounds() {
    let e = start().await;
    let risk = json!({"repos": {
        "github:o/r": {"add": ["db/**"], "remove": ["**/go.sum"]},
        "github:o/empty": {"add": [], "remove": []}
    }});
    let body = json!({"theme": "raycast", "modes": {}, "sort": "risk", "risk": risk});
    let r = e.put_settings(&body).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    // Only edits are stored: the repo without any is dropped.
    let v = r.json::<Value>().await.unwrap();
    assert_eq!(
        v["risk"],
        json!({"repos": {"github:o/r": {"add": ["db/**"], "remove": ["**/go.sum"]}}})
    );
    // A PUT without `risk` keeps what is stored.
    let body = json!({"theme": "raycast", "modes": {}, "sort": "risk"});
    let v = e.put_settings(&body).send().await.unwrap();
    assert_eq!(
        v.json::<Value>().await.unwrap()["risk"]["repos"]["github:o/r"]["add"][0],
        "db/**"
    );
    // An empty glob is refused.
    let bad = json!({"theme": "raycast", "modes": {}, "sort": "risk",
        "risk": {"repos": {"github:o/r": {"add": [" "], "remove": []}}}});
    let r = e.put_settings(&bad).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    // Too many segments in one glob, and too many globs per repo, are refused (F5).
    let long = "**/".repeat(40);
    let bad = json!({"theme": "raycast", "modes": {}, "sort": "risk",
        "risk": {"repos": {"github:o/r": {"add": [long], "remove": []}}}});
    let r = e.put_settings(&bad).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    let many: Vec<String> = (0..101).map(|i| format!("d{i}/**")).collect();
    let bad = json!({"theme": "raycast", "modes": {}, "sort": "risk",
        "risk": {"repos": {"github:o/r": {"add": many, "remove": []}}}});
    let r = e.put_settings(&bad).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn themes_listing_with_user_dir() {
    let e = start().await;
    e.write_theme("twitch.css", "a{}");
    e.write_theme("my theme.css", "a{}");
    e.write_theme("notes.txt", "x");
    e.write_theme("bad$name.css", "x");
    let v: Value = e
        .get("/api/themes")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let themes = v["themes"].as_array().unwrap();
    assert_eq!(themes.len(), 13);
    let ids: Vec<&str> = themes.iter().map(|t| t["id"].as_str().unwrap()).collect();
    for b in [
        "raycast", "linear", "gmail", "arc", "cursor", "chatgpt", "discord", "win95", "aqua",
        "gnome", "kde",
    ] {
        assert!(ids.contains(&b), "{b}");
    }
    let t = themes
        .iter()
        .find(|t| t["id"] == "user:twitch.css")
        .unwrap();
    assert_eq!(t["name"], "twitch");
    assert_eq!(t["builtin"], false);
    assert_eq!(t["file"], "twitch.css");
    assert!(ids.contains(&"user:my theme.css"));
    assert!(
        !ids.iter()
            .any(|i| i.contains("notes") || i.contains("bad$"))
    );
    let kde = themes.iter().find(|t| t["id"] == "kde").unwrap();
    assert_eq!(kde["name"], "KDE Plasma 6");
    assert_eq!(kde["builtin"], true);
    // Shown as `~/...` when under $HOME, else the full path.
    let full = e.dir.path().join("themes").to_string_lossy().into_owned();
    let shown = v["userFolder"].as_str().unwrap();
    assert!(
        shown == full || (shown.starts_with("~/") && full.ends_with(&shown[1..])),
        "userFolder {shown} vs {full}"
    );

    // Rescanned on each request.
    e.write_theme("late.css", "a{}");
    let v: Value = e
        .get("/api/themes")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["themes"].as_array().unwrap().len(), 14);
}

#[tokio::test]
async fn user_theme_is_served_as_css() {
    let e = start().await;
    e.write_theme("twitch.css", "body{color:red}");
    e.write_theme("my theme.css", "x{}");
    let r = e.get("/themes/user/twitch.css").send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(r.headers()["content-type"], "text/css; charset=utf-8");
    assert_eq!(r.text().await.unwrap(), "body{color:red}");
    let r = e.get("/themes/user/my%20theme.css").send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    // No cookie: guard says 403.
    let r =
        e.c.get(format!("http://{}/themes/user/twitch.css", e.addr))
            .send()
            .await
            .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn bad_theme_names_are_rejected() {
    let e = start().await;
    e.write_theme("x.txt", "x");
    e.write_theme("ok.css", "x");
    std::fs::write(e.dir.path().join("secret.css"), "top secret").unwrap();
    for p in [
        "/themes/user/../x.css",
        "/themes/user/..%2fsecret.css",
        "/themes/user/%2e%2e%2fsecret.css",
        // A bare `%2e%2e` segment is normalised away by the HTTP client, so it never reaches us.
        "/themes/user/%2e%2e%2f%2e%2e%2fsecret.css",
        "/themes/user/%2e%2e%5csecret.css",
        "/themes/user/a/b.css",
        "/themes/user/x.txt",
        "/themes/user/missing.css",
        "/themes/user/.css",
        "/themes/user/a..b.css",
        "/themes/user/a%24.css",
    ] {
        let r = e.get(p).send().await.unwrap();
        assert!(
            matches!(r.status(), StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST),
            "{p} gave {}",
            r.status()
        );
        assert!(!r.text().await.unwrap().contains("top secret"), "{p}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn symlink_out_of_themes_dir_is_rejected() {
    let e = start().await;
    std::fs::write(e.dir.path().join("secret.css"), "top secret").unwrap();
    std::os::unix::fs::symlink(
        e.dir.path().join("secret.css"),
        e.dir.path().join("themes").join("link.css"),
    )
    .unwrap();
    let r = e.get("/themes/user/link.css").send().await.unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn index_default_is_raycast_system() {
    let e = start().await;
    let html = e.index().await;
    assert!(html.contains("data-prr-theme=\"raycast\""));
    assert!(!html.contains("data-theme="));
    assert!(html.contains("href=\"/themes/raycast.css\""));
}

#[tokio::test]
async fn index_builtin_dark() {
    let e = start().await;
    let body = json!({"theme": "linear", "modes": {"linear": "dark"}, "sort": "newestActivity"});
    e.put_settings(&body).send().await.unwrap();
    for p in ["/", "/inbox/some/route"] {
        let html = e.get(p).send().await.unwrap().text().await.unwrap();
        assert!(
            html.contains("data-prr-theme=\"linear\" data-theme=\"dark\""),
            "{html}"
        );
        assert!(html.contains("href=\"/themes/linear.css\""), "{html}");
        assert!(!html.contains("raycast"));
    }
}

#[tokio::test]
async fn index_user_theme_and_fallback() {
    let e = start().await;
    e.write_theme("twitch.css", "a{}");
    e.write_theme("my theme.css", "a{}");
    let set = |t: &str, m: &str| json!({"theme": t, "modes": {t: m}, "sort": "newestActivity"});

    e.put_settings(&set("user:twitch.css", "light"))
        .send()
        .await
        .unwrap();
    let html = e.index().await;
    assert!(
        html.contains("data-prr-theme=\"user:twitch.css\" data-theme=\"light\""),
        "{html}"
    );
    assert!(html.contains("href=\"/themes/user/twitch.css\""), "{html}");

    e.put_settings(&set("user:my theme.css", "dark"))
        .send()
        .await
        .unwrap();
    let html = e.index().await;
    assert!(
        html.contains("href=\"/themes/user/my%20theme.css\""),
        "{html}"
    );

    // Missing user theme falls back to raycast; the mode is raycast's own (system).
    e.put_settings(&set("user:gone.css", "dark"))
        .send()
        .await
        .unwrap();
    let html = e.index().await;
    assert!(html.contains("data-prr-theme=\"raycast\""), "{html}");
    assert!(!html.contains("data-theme="), "{html}");
    assert!(html.contains("href=\"/themes/raycast.css\""), "{html}");

    // Unknown built-in id, and a traversal-looking id, fall back too.
    for t in ["nope", "user:../x.css"] {
        e.put_settings(&set(t, "dark")).send().await.unwrap();
        let html = e.index().await;
        assert!(html.contains("href=\"/themes/raycast.css\""), "{t}: {html}");
    }
}

#[tokio::test]
async fn index_system_mode_has_no_data_theme_and_etag_varies() {
    let e = start().await;
    let r = e.get("/").send().await.unwrap();
    let etag1 = r.headers()["etag"].to_str().unwrap().to_owned();
    assert!(!r.text().await.unwrap().contains("data-theme="));

    let body = json!({"theme": "gmail", "modes": {"gmail": "system"}, "sort": "newestActivity"});
    e.put_settings(&body).send().await.unwrap();
    let r = e.get("/").send().await.unwrap();
    let etag2 = r.headers()["etag"].to_str().unwrap().to_owned();
    let html = r.text().await.unwrap();
    assert!(html.contains("data-prr-theme=\"gmail\">"), "{html}");
    assert!(!html.contains("data-theme="));
    assert_ne!(etag1, etag2);

    // Conditional request with the old etag no longer matches.
    let r = e
        .get("/")
        .header("if-none-match", &etag1)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let r = e
        .get("/")
        .header("if-none-match", &etag2)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NOT_MODIFIED);
}
