//! Response headers GitHub sends on every call, parsed once.

use std::time::Duration;

use reqwest::header::HeaderMap;

/// `X-RateLimit-*` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateInfo {
    pub limit: u32,
    pub remaining: u32,
    /// Epoch seconds.
    pub reset_epoch: Option<i64>,
}

/// `X-GitHub-SSO`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sso {
    /// The token is not authorized for an org; `url` starts the authorization.
    Required { url: String },
    /// The response left out these org ids.
    PartialResults { organizations: Vec<String> },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResponseMeta {
    pub status: u16,
    pub rate: Option<RateInfo>,
    /// `X-OAuth-Scopes`. `None` when the header is absent (fine-grained tokens).
    pub oauth_scopes: Option<Vec<String>>,
    pub sso: Option<Sso>,
    pub accepted_permissions: Option<String>,
    pub retry_after: Option<Duration>,
    /// `rel="next"` target of the `Link` header.
    pub link_next: Option<String>,
}

fn text<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    h.get(name).and_then(|v| v.to_str().ok())
}

pub fn parse_meta(status: u16, h: &HeaderMap) -> ResponseMeta {
    let rate = match (
        text(h, "x-ratelimit-limit").and_then(|v| v.trim().parse().ok()),
        text(h, "x-ratelimit-remaining").and_then(|v| v.trim().parse().ok()),
    ) {
        (Some(limit), Some(remaining)) => Some(RateInfo {
            limit,
            remaining,
            reset_epoch: text(h, "x-ratelimit-reset").and_then(|v| v.trim().parse().ok()),
        }),
        _ => None,
    };
    ResponseMeta {
        status,
        rate,
        oauth_scopes: text(h, "x-oauth-scopes").map(|v| {
            v.split(',')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        }),
        sso: text(h, "x-github-sso").and_then(parse_sso),
        accepted_permissions: text(h, "x-accepted-github-permissions").map(str::to_owned),
        retry_after: text(h, "retry-after")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(Duration::from_secs),
        link_next: text(h, "link").and_then(parse_link_next),
    }
}

fn parse_sso(v: &str) -> Option<Sso> {
    let mut parts = v.split(';').map(str::trim);
    let kind = parts.next()?;
    let rest: Vec<&str> = parts.collect();
    let find = |key: &str| {
        rest.iter()
            .find_map(|p| p.strip_prefix(key))
            .map(str::to_owned)
    };
    match kind {
        "required" => Some(Sso::Required {
            url: find("url=").unwrap_or_default(),
        }),
        "partial-results" => Some(Sso::PartialResults {
            organizations: find("organizations=")
                .map(|o| {
                    o.split(',')
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
        }),
        _ => None,
    }
}

fn parse_link_next(v: &str) -> Option<String> {
    v.split(',').find_map(|part| {
        let (url, params) = part.split_once(';')?;
        if !params.contains("rel=\"next\"") {
            return None;
        }
        Some(
            url.trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .to_owned(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(*k, HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn parses_rate_scopes_sso_link() {
        let m = parse_meta(
            200,
            &headers(&[
                ("x-ratelimit-limit", "5000"),
                ("x-ratelimit-remaining", "4990"),
                ("x-ratelimit-reset", "4070908800"),
                ("x-oauth-scopes", "repo, read:org"),
                ("x-accepted-github-permissions", "pull_requests=read"),
                ("retry-after", "7"),
                (
                    "link",
                    "<https://x/user/repos?page=2>; rel=\"next\", <https://x/user/repos?page=3>; rel=\"last\"",
                ),
            ]),
        );
        assert_eq!(m.rate.unwrap().remaining, 4990);
        assert_eq!(m.oauth_scopes.unwrap(), vec!["repo", "read:org"]);
        assert_eq!(m.retry_after, Some(Duration::from_secs(7)));
        assert_eq!(m.link_next.as_deref(), Some("https://x/user/repos?page=2"));
        assert_eq!(
            m.accepted_permissions.as_deref(),
            Some("pull_requests=read")
        );
    }

    #[test]
    fn sso_variants_and_absent_scopes() {
        let m = parse_meta(
            403,
            &headers(&[(
                "x-github-sso",
                "required; url=https://github.com/orgs/o/sso?x=1",
            )]),
        );
        assert_eq!(
            m.sso,
            Some(Sso::Required {
                url: "https://github.com/orgs/o/sso?x=1".into()
            })
        );
        assert!(m.oauth_scopes.is_none());
        let m = parse_meta(
            200,
            &headers(&[("x-github-sso", "partial-results; organizations=12,34")]),
        );
        assert_eq!(
            m.sso,
            Some(Sso::PartialResults {
                organizations: vec!["12".into(), "34".into()]
            })
        );
        let m = parse_meta(200, &headers(&[("x-oauth-scopes", "")]));
        assert_eq!(m.oauth_scopes, Some(vec![]));
    }
}
