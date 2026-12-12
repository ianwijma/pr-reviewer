//! Thin `reqwest` client: auth, headers, error mapping, retry, budget.

use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use prr_core::model::{Forge, RateBudget};
use prr_forge::{ForgeError, ForgeResult, Viewer};
use rand::Rng;
use reqwest::Method;
use serde_json::{Value, json};

use crate::meta::{ResponseMeta, Sso, parse_meta};

pub const DEFAULT_BASE_URL: &str = "https://api.github.com";
const MAX_RETRIES: u32 = 3;
const SECONDARY_DEFAULT_WAIT: Duration = Duration::from_secs(60);

/// Time source and sleeper. Tests inject [`NoSleepClock`].
#[async_trait::async_trait]
pub trait Clock: Send + Sync {
    async fn sleep(&self, d: Duration);
    fn now(&self) -> Timestamp;
}

#[derive(Debug, Default)]
pub struct TokioClock;

#[async_trait::async_trait]
impl Clock for TokioClock {
    async fn sleep(&self, d: Duration) {
        tokio::time::sleep(d).await;
    }
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }
}

/// Never sleeps; records what it was asked to sleep.
#[derive(Debug, Default)]
pub struct NoSleepClock {
    slept: Mutex<Vec<Duration>>,
}

impl NoSleepClock {
    pub fn slept(&self) -> Vec<Duration> {
        self.slept.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl Clock for NoSleepClock {
    async fn sleep(&self, d: Duration) {
        self.slept.lock().unwrap().push(d);
    }
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }
}

/// A token that never prints.
#[derive(Clone)]
struct Secret(String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

/// Keeps the lowest `remaining` seen in the current reset window.
#[derive(Debug, Default)]
pub struct BudgetTracker {
    current: Option<RateBudget>,
}

impl BudgetTracker {
    pub fn get(&self) -> Option<RateBudget> {
        self.current.clone()
    }

    pub fn observe(&mut self, remaining: u32, limit: u32, reset_at: Timestamp, now: Timestamp) {
        let new = RateBudget {
            forge: Forge::Github,
            remaining,
            limit,
            reset_at,
            level: RateBudget::level_for(remaining, limit),
            estimated: false,
        };
        match &self.current {
            None => self.current = Some(new),
            Some(cur) if now >= cur.reset_at => {
                // Old window is over: only a newer window replaces it.
                if reset_at > cur.reset_at {
                    self.current = Some(new);
                }
            }
            Some(cur) if remaining < cur.remaining => self.current = Some(new),
            Some(_) => {}
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphqlError {
    pub message: String,
    pub kind: Option<String>,
}

#[derive(Debug, Clone)]
pub struct GraphqlResponse {
    /// Kept even when `errors` is not empty (partial results).
    pub data: Option<Value>,
    pub errors: Vec<GraphqlError>,
    pub meta: ResponseMeta,
}

impl GraphqlResponse {
    /// Human-readable notes for partial results.
    pub fn warnings(&self) -> Vec<String> {
        let mut w = Vec::new();
        if let Some(first) = self.errors.first() {
            w.push(format!(
                "GitHub returned {} error(s) next to data: {}",
                self.errors.len(),
                first.message
            ));
        }
        if let Some(Sso::PartialResults { organizations }) = &self.meta.sso {
            w.push(format!(
                "Partial results: SSO authorization missing for organizations {}",
                organizations.join(", ")
            ));
        }
        w
    }
}

struct Inner {
    base: String,
    token: Secret,
    http: reqwest::Client,
    clock: Arc<dyn Clock>,
    budget: Mutex<BudgetTracker>,
}

#[derive(Clone)]
pub struct GitHubClient {
    inner: Arc<Inner>,
    /// Interactive calls: a rate limit returns at once instead of sleeping.
    no_wait: bool,
}

impl fmt::Debug for GitHubClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GitHubClient")
            .field("base", &self.inner.base)
            .field("token", &self.inner.token)
            .finish()
    }
}

/// A request that ran out of time (not a connect timeout) means the host is up but not
/// answering; every other transport failure (DNS, refused, reset) is offline.
fn transport_error(e: reqwest::Error) -> ForgeError {
    if e.is_timeout() && !e.is_connect() {
        ForgeError::Timeout
    } else {
        ForgeError::Offline
    }
}

impl GitHubClient {
    /// `base_url` defaults to [`DEFAULT_BASE_URL`]; GraphQL lives at `<base>/graphql`.
    pub fn new(base_url: Option<&str>, token: impl Into<String>) -> ForgeResult<Self> {
        Self::with_clock(base_url, token, Arc::new(TokioClock))
    }

    pub fn with_clock(
        base_url: Option<&str>,
        token: impl Into<String>,
        clock: Arc<dyn Clock>,
    ) -> ForgeResult<Self> {
        Self::with_request_timeout(base_url, token, clock, Duration::from_secs(30))
    }

    /// Like [`Self::with_clock`] with a chosen whole-request timeout (tests use a short one).
    pub fn with_request_timeout(
        base_url: Option<&str>,
        token: impl Into<String>,
        clock: Arc<dyn Clock>,
        request_timeout: Duration,
    ) -> ForgeResult<Self> {
        let http = reqwest::Client::builder()
            .user_agent("prr")
            .connect_timeout(Duration::from_secs(10))
            .timeout(request_timeout)
            .build()
            .map_err(|_| ForgeError::Decode("cannot build http client".into()))?;
        let base = base_url
            .unwrap_or(DEFAULT_BASE_URL)
            .trim_end_matches('/')
            .to_owned();
        Ok(Self {
            inner: Arc::new(Inner {
                base,
                token: Secret(token.into()),
                http,
                clock,
                budget: Mutex::new(BudgetTracker::default()),
            }),
            no_wait: false,
        })
    }

    /// Same client (shared budget) for interactive calls: a secondary or
    /// primary rate limit returns `ForgeError` at once with the wait time
    /// instead of sleeping and retrying.
    #[must_use]
    pub fn no_wait(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            no_wait: true,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.inner.base
    }

    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.inner.clock
    }

    /// True when the token has the fine-grained prefix.
    pub fn token_is_fine_grained(&self) -> bool {
        self.inner.token.0.starts_with("github_pat_")
    }

    pub fn budget(&self) -> Option<RateBudget> {
        self.inner.budget.lock().unwrap().get()
    }

    fn observe(&self, remaining: u32, limit: u32, reset_at: Timestamp) {
        let now = self.inner.clock.now();
        self.inner
            .budget
            .lock()
            .unwrap()
            .observe(remaining, limit, reset_at, now);
    }

    /// `GET /user`: login, id, avatar and the response headers (scopes).
    pub async fn get_user(&self) -> ForgeResult<(Viewer, ResponseMeta)> {
        let (v, meta) = self.get_json(&format!("{}/user", self.inner.base)).await?;
        let login = v
            .get("login")
            .and_then(Value::as_str)
            .ok_or_else(|| ForgeError::Decode("missing login".into()))?
            .to_owned();
        let id = match v.get("id") {
            Some(Value::Number(n)) => n.to_string(),
            Some(Value::String(s)) => s.clone(),
            _ => return Err(ForgeError::Decode("missing id".into())),
        };
        let avatar_url = v
            .get("avatar_url")
            .and_then(Value::as_str)
            .map(str::to_owned);
        Ok((
            Viewer {
                login,
                id,
                avatar_url,
            },
            meta,
        ))
    }

    /// REST GET of an absolute URL.
    pub async fn get_json(&self, url: &str) -> ForgeResult<(Value, ResponseMeta)> {
        self.execute(Method::GET, url, None).await
    }

    /// REST GET of a path below the base URL, e.g. `/user/repos?per_page=100`.
    pub async fn get_path(&self, path: &str) -> ForgeResult<(Value, ResponseMeta)> {
        self.get_json(&format!("{}{}", self.inner.base, path)).await
    }

    /// Follow a `Link: rel="next"` URL, but only on our own base URL so the
    /// token never goes to another host.
    pub fn is_own_url(&self, url: &str) -> bool {
        let (Ok(base), Ok(u)) = (
            reqwest::Url::parse(&self.inner.base),
            reqwest::Url::parse(url),
        ) else {
            return false;
        };
        if u.scheme() != base.scheme()
            || u.host_str() != base.host_str()
            || u.port_or_known_default() != base.port_or_known_default()
            || !u.username().is_empty()
            || u.password().is_some()
        {
            return false;
        }
        let bp = base.path().trim_end_matches('/');
        bp.is_empty() || u.path() == bp || u.path().starts_with(&format!("{bp}/"))
    }

    pub async fn graphql(&self, query: &str, variables: Value) -> ForgeResult<GraphqlResponse> {
        self.graphql_inner(query, variables, true).await
    }

    /// GraphQL mutation. Never retried and never sleeps: a 5xx, a rate limit
    /// or a transport error returns at once and the user decides to retry.
    /// Any GraphQL error, even next to data, is a failure. Returns `data`.
    pub async fn graphql_mutation(&self, query: &str, variables: Value) -> ForgeResult<Value> {
        let resp = self.graphql_inner(query, variables, false).await?;
        if let Some(e) = resp.errors.first() {
            return Err(mutation_error(e, resp.meta.status));
        }
        resp.data
            .ok_or_else(|| ForgeError::Decode("empty GraphQL response".into()))
    }

    async fn graphql_inner(
        &self,
        query: &str,
        variables: Value,
        retry: bool,
    ) -> ForgeResult<GraphqlResponse> {
        let url = format!("{}/graphql", self.inner.base);
        let body = json!({ "query": query, "variables": variables });
        let (v, meta) = self
            .execute_with(Method::POST, &url, Some(&body), retry)
            .await
            .map_err(map_permission)?;
        let data = v.get("data").filter(|d| !d.is_null()).cloned();
        let errors: Vec<GraphqlError> = v
            .get("errors")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|e| GraphqlError {
                        message: e
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown error")
                            .to_owned(),
                        kind: e.get("type").and_then(Value::as_str).map(str::to_owned),
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(rl) = data.as_ref().and_then(|d| d.get("rateLimit")) {
            let remaining = rl.get("remaining").and_then(Value::as_u64);
            let limit = rl.get("limit").and_then(Value::as_u64);
            let reset = rl
                .get("resetAt")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<Timestamp>().ok());
            if let (Some(remaining), Some(limit), Some(reset)) = (remaining, limit, reset) {
                self.observe(
                    u32::try_from(remaining).unwrap_or(u32::MAX),
                    u32::try_from(limit).unwrap_or(u32::MAX),
                    reset,
                );
            }
        }
        if data.is_none() {
            if let Some(e) = errors.first() {
                if is_permission_message(&e.message) {
                    return Err(ForgeError::TokenPermission {
                        message: e.message.clone(),
                    });
                }
                return Err(match e.kind.as_deref() {
                    Some("RATE_LIMITED") => ForgeError::RateLimited {
                        forge: Forge::Github,
                        reset_at: Some(self.reset_from(&meta)),
                    },
                    Some("NOT_FOUND") => ForgeError::NotFound,
                    _ => ForgeError::Http {
                        status: meta.status,
                        message: e.message.clone(),
                    },
                });
            }
            return Err(ForgeError::Decode("empty GraphQL response".into()));
        }
        Ok(GraphqlResponse { data, errors, meta })
    }

    fn reset_from(&self, meta: &ResponseMeta) -> Timestamp {
        meta.rate
            .and_then(|r| r.reset_epoch)
            .and_then(|s| Timestamp::from_second(s).ok())
            .unwrap_or_else(|| {
                self.inner
                    .clock
                    .now()
                    .checked_add(SignedDuration::from_secs(60))
                    .unwrap_or_else(|_| self.inner.clock.now())
            })
    }

    fn jitter() -> Duration {
        Duration::from_millis(rand::rng().random_range(0..250))
    }

    async fn execute(
        &self,
        method: Method,
        url: &str,
        body: Option<&Value>,
    ) -> ForgeResult<(Value, ResponseMeta)> {
        self.execute_with(method, url, body, true).await
    }

    /// `retry == false`: no 5xx retry and no secondary-limit sleep.
    async fn execute_with(
        &self,
        method: Method,
        url: &str,
        body: Option<&Value>,
        retry: bool,
    ) -> ForgeResult<(Value, ResponseMeta)> {
        let mut attempt: u32 = 0;
        loop {
            let mut req = self
                .inner
                .http
                .request(method.clone(), url)
                .bearer_auth(&self.inner.token.0)
                .header("accept", "application/vnd.github+json");
            if let Some(b) = body {
                req = req.json(b);
            }
            // A transport failure counts as offline, a request timeout as the forge not answering;
            // the error is dropped so nothing from the request can leak into messages.
            let resp = req.send().await.map_err(transport_error)?;
            let status = resp.status().as_u16();
            let meta = parse_meta(status, resp.headers());
            // Only the core and GraphQL buckets feed the shared budget. Search has its own
            // small bucket (30 a minute), which would read as "nearly out" here.
            let shared_bucket = match resp
                .headers()
                .get("x-ratelimit-resource")
                .and_then(|v| v.to_str().ok())
            {
                Some(r) => matches!(r.trim(), "core" | "graphql"),
                None => !url.contains("/search/"),
            };
            if shared_bucket
                && let Some(rate) = meta.rate
                && rate.reset_epoch.is_some()
            {
                self.observe(rate.remaining, rate.limit, self.reset_from(&meta));
            }
            let bytes = resp.bytes().await.map_err(transport_error)?;

            if (200..300).contains(&status) {
                let v = if bytes.is_empty() {
                    Value::Null
                } else {
                    serde_json::from_slice(&bytes).map_err(|e| ForgeError::Decode(e.to_string()))?
                };
                return Ok((v, meta));
            }

            let message = error_message(&bytes);
            if status == 401 {
                return Err(ForgeError::TokenInvalid);
            }
            if let Some(Sso::Required { url }) = &meta.sso
                && matches!(status, 403 | 404)
            {
                return Err(ForgeError::SsoRequired { url: url.clone() });
            }
            if matches!(status, 403 | 429) {
                let exhausted = meta.rate.is_some_and(|r| r.remaining == 0);
                if meta.retry_after.is_none() && exhausted {
                    return Err(ForgeError::RateLimited {
                        forge: Forge::Github,
                        reset_at: Some(self.reset_from(&meta)),
                    });
                }
                let limited = meta.retry_after.is_some()
                    || status == 429
                    || message.to_lowercase().contains("rate limit");
                if limited {
                    let wait = meta.retry_after.unwrap_or(SECONDARY_DEFAULT_WAIT);
                    if self.no_wait || !retry || attempt >= MAX_RETRIES {
                        return Err(ForgeError::SecondaryLimit {
                            forge: Forge::Github,
                            retry_after: Some(wait),
                        });
                    }
                    self.inner.clock.sleep(wait + Self::jitter()).await;
                    attempt += 1;
                    continue;
                }
            }
            if status >= 500 && retry && attempt < MAX_RETRIES {
                let backoff = Duration::from_millis(500 * (1u64 << attempt)) + Self::jitter();
                self.inner.clock.sleep(backoff).await;
                attempt += 1;
                continue;
            }
            if status == 404 {
                return Err(ForgeError::NotFound);
            }
            return Err(ForgeError::Http { status, message });
        }
    }
}

const PERMISSION_MESSAGE: &str = "Resource not accessible by personal access token";

fn is_permission_message(message: &str) -> bool {
    message.contains(PERMISSION_MESSAGE)
}

/// A REST-style 403 with GitHub's token-permission message.
fn map_permission(e: ForgeError) -> ForgeError {
    match e {
        ForgeError::Http { message, .. } if is_permission_message(&message) => {
            ForgeError::TokenPermission { message }
        }
        other => other,
    }
}

fn mutation_error(e: &GraphqlError, status: u16) -> ForgeError {
    if is_permission_message(&e.message) {
        return ForgeError::TokenPermission {
            message: e.message.clone(),
        };
    }
    match e.kind.as_deref() {
        Some("NOT_FOUND") => ForgeError::NotFound,
        _ => ForgeError::Http {
            // A GraphQL error rides on HTTP 200; report it as unprocessable.
            status: if status == 200 { 422 } else { status },
            message: e.message.clone(),
        },
    }
}

fn error_message(bytes: &[u8]) -> String {
    let from_json = serde_json::from_slice::<Value>(bytes)
        .ok()
        .and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_owned));
    let text = from_json.unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned());
    text.chars().take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    #[test]
    fn budget_keeps_lowest_in_window() {
        let mut b = BudgetTracker::default();
        let now = ts("2026-12-08T10:00:00Z");
        let reset = ts("2026-12-08T11:00:00Z");
        b.observe(4000, 5000, reset, now);
        b.observe(4500, 5000, reset, now);
        assert_eq!(b.get().unwrap().remaining, 4000);
        b.observe(600, 5000, reset, now);
        let g = b.get().unwrap();
        assert_eq!(g.remaining, 600);
        assert_eq!(g.level, prr_core::model::BudgetLevel::Red);
        // Window over: a newer window replaces, a stale one is ignored.
        let later = ts("2026-12-08T11:05:00Z");
        b.observe(100, 5000, reset, later);
        assert_eq!(b.get().unwrap().remaining, 600);
        b.observe(4900, 5000, ts("2026-12-08T12:00:00Z"), later);
        assert_eq!(b.get().unwrap().remaining, 4900);
    }

    #[test]
    fn own_url_compares_scheme_host_and_port() {
        let c = GitHubClient::new(None, "ghp_FAKEx").unwrap();
        assert!(c.is_own_url("https://api.github.com/user/repos?page=2"));
        assert!(c.is_own_url("https://api.github.com:443/user/repos"));
        assert!(!c.is_own_url("https://api.github.com.evil.com/user/repos"));
        assert!(!c.is_own_url("https://api.github.com:8443/user/repos"));
        assert!(!c.is_own_url("http://api.github.com/user/repos"));
        assert!(!c.is_own_url("https://api.github.com@evil.com/user/repos"));
        assert!(!c.is_own_url("https://user:pw@api.github.com/user/repos"));
        assert!(!c.is_own_url("not a url"));

        let c = GitHubClient::new(Some("https://ghe.example.com/api/v3/"), "ghp_FAKEx").unwrap();
        assert!(c.is_own_url("https://ghe.example.com/api/v3/user/repos"));
        assert!(!c.is_own_url("https://ghe.example.com/api/v34/user/repos"));
        assert!(!c.is_own_url("https://ghe.example.com/other"));
    }

    #[test]
    fn debug_hides_token() {
        let c = GitHubClient::new(None, "ghp_FAKEsecret").unwrap();
        let s = format!("{c:?}");
        assert!(!s.contains("ghp_FAKEsecret"));
    }
}
