//! Request guard: Host and Origin checks, session cookie, token exchange, response headers.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::state::AppState;

pub const COOKIE_NAME: &str = "prr_session";
pub const TOKEN_HEADER: &str = "x-prr-token";

pub const CSP: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https://avatars.githubusercontent.com https://avatar-management--avatars.us-west-2.prod.public.atl-paas.net; font-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

/// Constant-time equality (length leaks, content does not).
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn forbidden() -> Response {
    (StatusCode::FORBIDDEN, "forbidden\n").into_response()
}

fn host_ok(headers: &HeaderMap, port: u16) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    host == format!("127.0.0.1:{port}") || host == format!("localhost:{port}")
}

fn origin_ok(headers: &HeaderMap, port: u16) -> bool {
    match headers.get(header::ORIGIN) {
        None => true,
        Some(v) => v.to_str().is_ok_and(|o| {
            o == format!("http://127.0.0.1:{port}") || o == format!("http://localhost:{port}")
        }),
    }
}

/// True when the request carries the session cookie with the right token.
pub fn has_valid_cookie(headers: &HeaderMap, token: &str) -> bool {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(';'))
        .filter_map(|p| p.trim().split_once('='))
        .any(|(k, v)| k == COOKIE_NAME && ct_eq(v.as_bytes(), token.as_bytes()))
}

/// True when the `x-prr-token` header carries the right token.
pub fn has_valid_header(headers: &HeaderMap, token: &str) -> bool {
    headers
        .get(TOKEN_HEADER)
        .is_some_and(|v| ct_eq(v.as_bytes(), token.as_bytes()))
}

fn query_token(query: &str) -> Option<&str> {
    query.split('&').find_map(|p| p.strip_prefix("t="))
}

/// `/pr/<key>` for a `next=<key>` query value that is a plain percent-encoded token: never another
/// host, path or scheme, so the sign-in redirect cannot be turned into an open redirect.
fn next_review_path(query: &str) -> Option<String> {
    let key = query.split('&').find_map(|p| p.strip_prefix("next="))?;
    let ok = !key.is_empty()
        && key.len() <= 512
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'%' | b'.' | b'_' | b'-' | b'~'));
    ok.then(|| format!("/pr/{key}"))
}

fn needs_cookie(path: &str) -> bool {
    // `/api/shutdown` also accepts the header; its handler checks both.
    if path == "/api/health" || path == "/api/shutdown" {
        return false;
    }
    path == "/api" || path.starts_with("/api/") || path.starts_with("/themes/user/")
}

pub async fn guard(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let headers = req.headers();
    if !host_ok(headers, st.port) || !origin_ok(headers, st.port) {
        return harden(forbidden());
    }
    let path = req.uri().path();

    if req.method() == Method::GET
        && path == "/"
        && let Some(t) = req.uri().query().and_then(query_token)
    {
        if !ct_eq(t.as_bytes(), st.token.as_bytes()) {
            return harden(forbidden());
        }
        let cookie = format!(
            "{COOKIE_NAME}={}; HttpOnly; SameSite=Strict; Path=/",
            st.token
        );
        let mut res = Response::new(axum::body::Body::empty());
        *res.status_mut() = StatusCode::SEE_OTHER;
        if let Ok(v) = HeaderValue::from_str(&cookie) {
            res.headers_mut().insert(header::SET_COOKIE, v);
        }
        // `prr open <pr-url>` adds `next=<percent-encoded PR key>`: land on the review screen.
        let location = req
            .uri()
            .query()
            .and_then(next_review_path)
            .and_then(|p| HeaderValue::from_str(&p).ok())
            .unwrap_or_else(|| HeaderValue::from_static("/"));
        res.headers_mut().insert(header::LOCATION, location);
        return harden(res);
    }

    if needs_cookie(path) && !has_valid_cookie(headers, &st.token) {
        return harden(forbidden());
    }
    harden(next.run(req).await)
}

/// Add the fixed security headers; CSP only on HTML.
fn harden(mut res: Response) -> Response {
    let h = res.headers_mut();
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    let is_html = h
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"));
    if is_html {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CSP),
        );
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_redirect_only_goes_to_a_review_path() {
        let ok = next_review_path("t=abc&next=github%3Agithub.com%2Fo%2Fr%2342");
        assert_eq!(ok.as_deref(), Some("/pr/github%3Agithub.com%2Fo%2Fr%2342"));
        for bad in [
            "t=abc",
            "t=abc&next=",
            "t=abc&next=/evil",
            "t=abc&next=//evil.example",
            "t=abc&next=a/b",
            "t=abc&next=a:b",
            "t=abc&next=a\\b",
            "t=abc&next=a b",
            "t=abc&next=a\r\nSet-Cookie:x",
        ] {
            assert!(next_review_path(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn ct_eq_compares_every_byte_and_the_length() {
        assert!(ct_eq(b"", b""));
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"ab"));
        assert!(!ct_eq(b"ab", b"abc"));
        assert!(!ct_eq(b"\x00bc", b"\x01bc"));
        // A difference in the last byte only, in a long value.
        let a = vec![7u8; 4096];
        let mut b = a.clone();
        assert!(ct_eq(&a, &b));
        *b.last_mut().unwrap() ^= 1;
        assert!(!ct_eq(&a, &b));
    }

    #[test]
    fn csp_closes_base_and_form_targets() {
        for d in [
            "default-src 'self'",
            "base-uri 'none'",
            "form-action 'self'",
            "frame-ancestors 'none'",
            "connect-src 'self'",
        ] {
            assert!(CSP.contains(d), "{d}");
        }
        assert!(!CSP.contains("unsafe-eval") && !CSP.contains("script-src"));
    }
}
