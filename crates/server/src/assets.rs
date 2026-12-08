//! Static UI serving over an [`AssetSource`] (the cli crate implements it over `rust-embed`).

use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

/// One embedded file.
#[derive(Debug, Clone)]
pub struct Asset {
    pub bytes: Cow<'static, [u8]>,
    pub mime: String,
    /// Content hash, with or without surrounding quotes.
    pub etag: String,
}

/// Where the built UI comes from. `path` has no leading slash, e.g. `index.html`.
pub trait AssetSource: Send + Sync + 'static {
    fn get(&self, path: &str) -> Option<Asset>;
}

const INDEX: &str = "index.html";
const NO_UI: &str = "The prr web UI is not built into this binary.\n\
Run `pnpm -C web install && pnpm -C web build`, then rebuild with `cargo build -p prr-cli`.\n";

/// Router that serves every path from `assets`. Mount it as the fallback of the full app.
pub fn static_router(assets: Arc<dyn AssetSource>) -> Router {
    Router::new().fallback(get(serve)).with_state(assets)
}

/// Theme values written into `index.html` at serve time (no flash on first paint).
#[derive(Debug, Clone)]
pub struct IndexTheme {
    /// Theme id, e.g. `raycast` or `user:twitch.css`.
    pub id: String,
    /// `light` or `dark`; `None` for system mode (no `data-theme` attribute).
    pub mode: Option<&'static str>,
    /// Stylesheet URL for the `<link id="prr-theme">`.
    pub href: String,
}

const PLACEHOLDER_ID: &str = "data-prr-theme=\"raycast\"";
const PLACEHOLDER_HREF: &str = "href=\"/themes/raycast.css\"";

/// Replace the known placeholders of `web/index.html`.
pub fn patch_index(html: &str, t: &IndexTheme) -> String {
    let attrs = match t.mode {
        Some(m) => format!("data-prr-theme=\"{}\" data-theme=\"{m}\"", t.id),
        None => format!("data-prr-theme=\"{}\"", t.id),
    };
    html.replacen(PLACEHOLDER_ID, &attrs, 1).replacen(
        PLACEHOLDER_HREF,
        &format!("href=\"{}\"", t.href),
        1,
    )
}

/// True when `path` is answered with `index.html` unless a real asset matches
/// (the root, `/index.html`, and SPA routes without a file extension).
pub fn wants_index(path: &str) -> bool {
    let trimmed = path.trim_start_matches('/');
    trimmed.is_empty() || trimmed == INDEX || !has_file_extension(trimmed)
}

/// True when the last path segment ends in a plain extension like `.js`. A review route carries the
/// percent-encoded PR key (`github:github.com/o/r#1`), whose dots are not an extension.
fn has_file_extension(path: &str) -> bool {
    path.rsplit('/')
        .next()
        .and_then(|s| s.rsplit_once('.'))
        .is_some_and(|(_, ext)| !ext.is_empty() && ext.bytes().all(|b| b.is_ascii_alphanumeric()))
}

async fn serve(
    State(assets): State<Arc<dyn AssetSource>>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    respond(assets.as_ref(), &uri, &headers, None)
}

/// Serve `uri` from `assets`; `theme` is applied to `index.html` responses.
pub fn respond(
    assets: &dyn AssetSource,
    uri: &Uri,
    headers: &HeaderMap,
    theme: Option<&IndexTheme>,
) -> Response {
    let path = uri.path();
    if path == "/api" || path.starts_with("/api/") {
        return (StatusCode::NOT_FOUND, "not found\n").into_response();
    }
    let trimmed = path.trim_start_matches('/');
    let wanted = if trimmed.is_empty() { INDEX } else { trimmed };

    let finish = |name: &str, asset: Asset| match theme {
        Some(t) if name == INDEX => asset_response(themed(asset, t), headers),
        _ => asset_response(asset, headers),
    };
    if let Some(asset) = assets.get(wanted) {
        return finish(wanted, asset);
    }
    // A missing file (it has an extension) is a real 404; anything else is an SPA route.
    if has_file_extension(wanted) && wanted != INDEX {
        return (StatusCode::NOT_FOUND, "not found\n").into_response();
    }
    match assets.get(INDEX) {
        Some(asset) => finish(INDEX, asset),
        None => (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            NO_UI,
        )
            .into_response(),
    }
}

/// Rewrite `index.html`; the ETag now covers the result, so it changes with the theme.
fn themed(asset: Asset, t: &IndexTheme) -> Asset {
    let html = patch_index(&String::from_utf8_lossy(&asset.bytes), t);
    let mut h = DefaultHasher::new();
    html.hash(&mut h);
    Asset {
        etag: format!("{}-{:016x}", asset.etag.trim_matches('"'), h.finish()),
        bytes: Cow::Owned(html.into_bytes()),
        mime: asset.mime,
    }
}

fn quote(etag: &str) -> String {
    if etag.starts_with('"') || etag.starts_with("W/") {
        etag.to_owned()
    } else {
        format!("\"{etag}\"")
    }
}

fn matches_if_none_match(headers: &HeaderMap, etag: &str) -> bool {
    let Some(value) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let bare = |s: &str| {
        s.trim()
            .trim_start_matches("W/")
            .trim_matches('"')
            .to_owned()
    };
    let ours = bare(etag);
    value.split(',').any(|c| c.trim() == "*" || bare(c) == ours)
}

fn asset_response(asset: Asset, headers: &HeaderMap) -> Response {
    let etag = quote(&asset.etag);
    let mut out = if matches_if_none_match(headers, &etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let mut r = asset.bytes.into_owned().into_response();
        if let Ok(mime) = HeaderValue::from_str(&asset.mime) {
            r.headers_mut().insert(header::CONTENT_TYPE, mime);
        }
        r
    };
    if let Ok(v) = HeaderValue::from_str(&etag) {
        out.headers_mut().insert(header::ETAG, v);
    }
    // Revalidate every time; the ETag makes that cheap.
    out.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use std::collections::HashMap;
    use tower::ServiceExt;

    struct Fake(HashMap<&'static str, (&'static str, &'static str, &'static str)>);

    impl AssetSource for Fake {
        fn get(&self, path: &str) -> Option<Asset> {
            self.0.get(path).map(|(body, mime, etag)| Asset {
                bytes: Cow::Borrowed(body.as_bytes()),
                mime: (*mime).to_owned(),
                etag: (*etag).to_owned(),
            })
        }
    }

    fn with_ui() -> Router {
        let mut m = HashMap::new();
        m.insert("index.html", ("<html>app</html>", "text/html", "idx1"));
        m.insert(
            "assets/app.js",
            ("console.log(1)", "text/javascript", "js1"),
        );
        static_router(Arc::new(Fake(m)))
    }

    async fn call(app: Router, uri: &str, inm: Option<&str>) -> (StatusCode, HeaderMap, String) {
        let mut req = Request::builder().uri(uri);
        if let Some(v) = inm {
            req = req.header(header::IF_NONE_MATCH, v);
        }
        let res = app.oneshot(req.body(Body::empty()).unwrap()).await.unwrap();
        let (parts, body) = res.into_parts();
        let bytes = to_bytes(body, usize::MAX).await.unwrap();
        (
            parts.status,
            parts.headers,
            String::from_utf8(bytes.to_vec()).unwrap(),
        )
    }

    #[tokio::test]
    async fn serves_index_at_root() {
        let (s, h, b) = call(with_ui(), "/", None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(b, "<html>app</html>");
        assert_eq!(h[header::CONTENT_TYPE], "text/html");
    }

    #[tokio::test]
    async fn review_route_with_dots_in_the_encoded_key_is_an_spa_route() {
        let uri = "/pr/github%3Agithub.com%2Fo%2Fr%231?tab=files";
        let (s, _, b) = call(with_ui(), uri, None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(b, "<html>app</html>");
        assert!(wants_index("/pr/github%3Agithub.com%2Fo%2Fr%231"));
        assert!(!wants_index("/assets/missing.js"));
    }

    #[tokio::test]
    async fn serves_asset_with_mime_and_etag() {
        let (s, h, b) = call(with_ui(), "/assets/app.js", None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(b, "console.log(1)");
        assert_eq!(h[header::CONTENT_TYPE], "text/javascript");
        assert_eq!(h[header::ETAG], "\"js1\"");
    }

    #[tokio::test]
    async fn if_none_match_gives_304() {
        for inm in ["\"js1\"", "W/\"js1\"", "\"x\", \"js1\"", "*"] {
            let (s, h, b) = call(with_ui(), "/assets/app.js", Some(inm)).await;
            assert_eq!(s, StatusCode::NOT_MODIFIED, "{inm}");
            assert!(b.is_empty());
            assert_eq!(h[header::ETAG], "\"js1\"");
        }
        let (s, _, _) = call(with_ui(), "/assets/app.js", Some("\"other\"")).await;
        assert_eq!(s, StatusCode::OK);
    }

    #[tokio::test]
    async fn unknown_route_falls_back_to_index() {
        let (s, _, b) = call(with_ui(), "/inbox/some/route", None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(b, "<html>app</html>");
    }

    #[tokio::test]
    async fn missing_file_with_extension_is_404() {
        let (s, _, _) = call(with_ui(), "/assets/missing.js", None).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn unknown_api_path_is_404() {
        for p in ["/api/x", "/api"] {
            let (s, _, b) = call(with_ui(), p, None).await;
            assert_eq!(s, StatusCode::NOT_FOUND, "{p}");
            assert!(!b.contains("<html>"));
        }
    }

    #[tokio::test]
    async fn missing_index_says_ui_not_built() {
        let app = static_router(Arc::new(Fake(HashMap::new())));
        for p in ["/", "/inbox"] {
            let (s, _, b) = call(app.clone(), p, None).await;
            assert_eq!(s, StatusCode::NOT_FOUND, "{p}");
            assert!(b.contains("not built"), "{b}");
            assert!(b.contains("pnpm -C web build"));
        }
    }
}
