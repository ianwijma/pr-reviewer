//! Static UI serving over an [`AssetSource`] (the cli crate implements it over `rust-embed`).

use std::borrow::Cow;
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

async fn serve(
    State(assets): State<Arc<dyn AssetSource>>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let path = uri.path();
    if path == "/api" || path.starts_with("/api/") {
        return (StatusCode::NOT_FOUND, "not found\n").into_response();
    }
    let trimmed = path.trim_start_matches('/');
    let wanted = if trimmed.is_empty() { INDEX } else { trimmed };

    if let Some(asset) = assets.get(wanted) {
        return asset_response(asset, &headers);
    }
    // A missing file (it has an extension) is a real 404; anything else is an SPA route.
    if wanted.rsplit('/').next().is_some_and(|s| s.contains('.')) && wanted != INDEX {
        return (StatusCode::NOT_FOUND, "not found\n").into_response();
    }
    match assets.get(INDEX) {
        Some(asset) => asset_response(asset, &headers),
        None => (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            NO_UI,
        )
            .into_response(),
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
