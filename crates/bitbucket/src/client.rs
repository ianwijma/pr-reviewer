//! Thin `reqwest` client: auth, paging, redirects, error mapping, retry and
//! the token-bucket budget (M4 spec 5.1 and 5.2).

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use prr_core::model::{Forge, RateBudget};
use prr_forge::{ForgeError, ForgeResult};
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::wire::{Page, WireError, WireUser};

pub const DEFAULT_BASE_URL: &str = "https://api.bitbucket.org/2.0";
/// 1,000 requests per hour minus a 10 % safety margin.
pub const BITBUCKET_BUDGET_CAPACITY: u32 = 900;

const MAX_RETRIES: u32 = 3;
const MAX_REDIRECTS: u32 = 5;
const MAX_PAGES: usize = 500;
const FALLBACK_PAGELEN: u32 = 50;
/// Below this share of the bucket only P0 and P1 run.
const RESERVE_FRACTION: f64 = 0.15;
/// Tokens of `remaining` above the reserve that keeps P2 and P3 calls out (15 % of the bucket).
/// Optional work (watched people, decision 161) takes its share of this spare part only.
pub fn spare_budget(remaining: u32) -> u32 {
    let reserve = (f64::from(BITBUCKET_BUDGET_CAPACITY) * RESERVE_FRACTION).round() as u32;
    remaining.saturating_sub(reserve)
}

/// Tokens per millisecond: the whole bucket per rolling hour.
const REFILL_PER_MS: f64 = BITBUCKET_BUDGET_CAPACITY as f64 / 3_600_000.0;
const BACKOFF_START: Duration = Duration::from_secs(5 * 60);
const BACKOFF_MAX: Duration = Duration::from_secs(60 * 60);

/// Page sizes per resource (spec 5.1). Diffstat falls back to 50 on a 400.
pub mod pagelen {
    pub const PR_LIST: u32 = 50;
    pub const COMMENTS: u32 = 100;
    pub const TASKS: u32 = 100;
    pub const STATUSES: u32 = 100;
    pub const DIFFSTAT: u32 = 500;
    pub const ACTIVITY: u32 = 50;
    /// Workspace members: 50 is the verified maximum.
    pub const MEMBERS: u32 = 50;
}

/// Scheduler priority (plan 4.5). Writes are P0; the default for reads is P1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    /// Writes: never wait for the bucket.
    P0,
    /// Data for the open PR screen.
    P1,
    /// Prefetch.
    P2,
    /// Inbox polling.
    P3,
}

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

/// Fake clock: never really sleeps. A sleep is recorded and moves the virtual
/// time forward; [`NoSleepClock::advance`] moves it by hand.
#[derive(Debug)]
pub struct NoSleepClock {
    base: Timestamp,
    state: Mutex<(Duration, Vec<Duration>)>,
}

impl Default for NoSleepClock {
    fn default() -> Self {
        Self {
            base: Timestamp::now(),
            state: Mutex::new((Duration::ZERO, Vec::new())),
        }
    }
}

impl NoSleepClock {
    pub fn slept(&self) -> Vec<Duration> {
        self.state.lock().unwrap().1.clone()
    }

    pub fn advance(&self, d: Duration) {
        self.state.lock().unwrap().0 += d;
    }
}

#[async_trait::async_trait]
impl Clock for NoSleepClock {
    async fn sleep(&self, d: Duration) {
        let mut s = self.state.lock().unwrap();
        s.1.push(d);
        s.0 += d;
    }
    fn now(&self) -> Timestamp {
        let off = self.state.lock().unwrap().0;
        ts_plus(self.base, off)
    }
}

fn ts_plus(t: Timestamp, d: Duration) -> Timestamp {
    SignedDuration::try_from(d)
        .ok()
        .and_then(|s| t.checked_add(s).ok())
        .unwrap_or(t)
}

/// A token that never prints.
#[derive(Clone)]
struct Secret(String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

#[derive(Debug, PartialEq)]
enum Take {
    Taken,
    /// P1 waits this long for a token.
    Wait(Duration),
    /// P2 and P3 are refused for this long (until the reserve is back).
    Refuse(Duration),
}

/// Token bucket, refilled continuously.
#[derive(Debug)]
struct Bucket {
    tokens: f64,
    last: Timestamp,
    near_limit: bool,
}

impl Bucket {
    fn new(now: Timestamp) -> Self {
        Self {
            tokens: f64::from(BITBUCKET_BUDGET_CAPACITY),
            last: now,
            near_limit: false,
        }
    }

    fn refill(&mut self, now: Timestamp) {
        let ms = now.as_millisecond() - self.last.as_millisecond();
        if ms > 0 {
            self.tokens =
                (self.tokens + ms as f64 * REFILL_PER_MS).min(f64::from(BITBUCKET_BUDGET_CAPACITY));
            self.last = now;
        }
    }

    fn time_to_gain(need: f64) -> Duration {
        Duration::from_millis((need / REFILL_PER_MS).ceil() as u64)
    }

    fn take(&mut self, prio: Priority, now: Timestamp) -> Take {
        self.refill(now);
        if prio == Priority::P0 {
            self.tokens = (self.tokens - 1.0).max(0.0);
            return Take::Taken;
        }
        let reserve = f64::from(BITBUCKET_BUDGET_CAPACITY) * RESERVE_FRACTION;
        if prio >= Priority::P2 && self.tokens < reserve {
            return Take::Refuse(Self::time_to_gain(reserve - self.tokens));
        }
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            Take::Taken
        } else {
            Take::Wait(Self::time_to_gain(1.0 - self.tokens))
        }
    }

    fn budget(&mut self, now: Timestamp) -> RateBudget {
        self.refill(now);
        let limit = BITBUCKET_BUDGET_CAPACITY;
        let remaining = (self.tokens.floor() as u32).min(limit);
        let to_full = Self::time_to_gain(f64::from(limit) - self.tokens);
        RateBudget {
            forge: Forge::Bitbucket,
            remaining,
            limit,
            reset_at: ts_plus(now, to_full),
            level: if self.near_limit {
                prr_core::model::BudgetLevel::Red
            } else {
                RateBudget::level_for(remaining, limit)
            },
            estimated: true,
        }
    }
}

/// 429 state: requests fail fast until `until`; the wait doubles on repeated
/// 429s without `Retry-After`.
#[derive(Debug)]
struct Backoff {
    until: Option<Timestamp>,
    next: Duration,
}

struct Inner {
    base: String,
    email: String,
    token: Secret,
    http: reqwest::Client,
    clock: Arc<dyn Clock>,
    bucket: Mutex<Bucket>,
    backoff: Mutex<Backoff>,
    /// Original URL -> resolved `Location` of a diff or diffstat redirect.
    redirects: Mutex<HashMap<String, String>>,
    pagelen_cap: AtomicU32,
    pagelen_logged: AtomicBool,
}

#[derive(Clone)]
pub struct BitbucketClient {
    inner: Arc<Inner>,
    /// Priority of reads made through this handle.
    priority: Priority,
}

impl fmt::Debug for BitbucketClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BitbucketClient")
            .field("base", &self.inner.base)
            .field("email", &self.inner.email)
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

impl BitbucketClient {
    /// `base_url` defaults to [`DEFAULT_BASE_URL`]. Auth is Basic `email:token`.
    pub fn new(
        base_url: Option<&str>,
        email: impl Into<String>,
        token: impl Into<String>,
    ) -> ForgeResult<Self> {
        Self::with_clock(base_url, email, token, Arc::new(TokioClock))
    }

    pub fn with_clock(
        base_url: Option<&str>,
        email: impl Into<String>,
        token: impl Into<String>,
        clock: Arc<dyn Clock>,
    ) -> ForgeResult<Self> {
        Self::with_request_timeout(base_url, email, token, clock, Duration::from_secs(30))
    }

    /// Like [`Self::with_clock`] with a chosen whole-request timeout (tests use a short one).
    pub fn with_request_timeout(
        base_url: Option<&str>,
        email: impl Into<String>,
        token: impl Into<String>,
        clock: Arc<dyn Clock>,
        request_timeout: Duration,
    ) -> ForgeResult<Self> {
        // Redirects are followed by hand: each hop costs a token and the
        // token goes to our own host only.
        let http = reqwest::Client::builder()
            .user_agent("prr")
            .connect_timeout(Duration::from_secs(10))
            .timeout(request_timeout)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| ForgeError::Decode("cannot build http client".into()))?;
        let base = base_url
            .unwrap_or(DEFAULT_BASE_URL)
            .trim_end_matches('/')
            .to_owned();
        let now = clock.now();
        Ok(Self {
            inner: Arc::new(Inner {
                base,
                email: email.into(),
                token: Secret(token.into()),
                http,
                clock,
                bucket: Mutex::new(Bucket::new(now)),
                backoff: Mutex::new(Backoff {
                    until: None,
                    next: BACKOFF_START,
                }),
                redirects: Mutex::new(HashMap::new()),
                pagelen_cap: AtomicU32::new(u32::MAX),
                pagelen_logged: AtomicBool::new(false),
            }),
            priority: Priority::P1,
        })
    }

    /// Same client (shared budget) whose reads run at `priority`.
    #[must_use]
    pub fn with_priority(&self, priority: Priority) -> Self {
        Self {
            inner: self.inner.clone(),
            priority,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.inner.base
    }

    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.inner.clock
    }

    /// Our own estimate (`estimated: true`): Bitbucket sends no remaining count.
    pub fn budget(&self) -> RateBudget {
        let now = self.inner.clock.now();
        self.inner.bucket.lock().unwrap().budget(now)
    }

    /// Only our own base URL gets the credentials and is followed as `next`.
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

    fn abs(&self, path_or_url: &str) -> String {
        if path_or_url.starts_with("https://") || path_or_url.starts_with("http://") {
            path_or_url.to_owned()
        } else {
            format!("{}{}", self.inner.base, path_or_url)
        }
    }

    /// `GET /user`.
    pub async fn get_user(&self) -> ForgeResult<WireUser> {
        let bytes = self.get_bytes("/user").await?;
        serde_json::from_slice(&bytes).map_err(|e| ForgeError::Decode(e.to_string()))
    }

    /// GET of a path below the base URL (or an absolute own URL) as JSON.
    pub async fn get_json(&self, path_or_url: &str) -> ForgeResult<Value> {
        let bytes = self.get_bytes(path_or_url).await?;
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&bytes).map_err(|e| ForgeError::Decode(e.to_string()))
    }

    /// GET as text (diffs). Follows the PR `/diff` redirect.
    pub async fn get_text(&self, path_or_url: &str) -> ForgeResult<String> {
        let bytes = self.get_bytes(path_or_url).await?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// One page of a collection.
    pub async fn get_page<T: DeserializeOwned>(&self, path_or_url: &str) -> ForgeResult<Page<T>> {
        let bytes = self.get_bytes(path_or_url).await?;
        serde_json::from_slice(&bytes).map_err(|e| ForgeError::Decode(e.to_string()))
    }

    /// All pages of a collection: first call with `pagelen`, then `next` only.
    /// A 400 naming `pagelen` on the first call falls back to 50 (logged once,
    /// remembered for later calls).
    pub async fn get_all<T: DeserializeOwned>(
        &self,
        path: &str,
        pagelen: u32,
    ) -> ForgeResult<Vec<T>> {
        let mut len = pagelen.min(self.inner.pagelen_cap.load(Ordering::Relaxed));
        let mut url = with_query(&self.abs(path), "pagelen", len);
        let mut out = Vec::new();
        let mut pages = 0usize;
        loop {
            let bytes = match self
                .send(Method::GET, &url, None, self.priority, true)
                .await
            {
                Err(ForgeError::Http {
                    status: 400,
                    message,
                }) if pages == 0
                    && len > FALLBACK_PAGELEN
                    && message.to_lowercase().contains("pagelen") =>
                {
                    if !self.inner.pagelen_logged.swap(true, Ordering::Relaxed) {
                        tracing::warn!(
                            requested = len,
                            "bitbucket rejected pagelen, falling back to {FALLBACK_PAGELEN}"
                        );
                    }
                    self.inner
                        .pagelen_cap
                        .store(FALLBACK_PAGELEN, Ordering::Relaxed);
                    len = FALLBACK_PAGELEN;
                    url = with_query(&self.abs(path), "pagelen", len);
                    continue;
                }
                other => other?,
            };
            let page: Page<T> =
                serde_json::from_slice(&bytes).map_err(|e| ForgeError::Decode(e.to_string()))?;
            out.extend(page.values);
            pages += 1;
            match page.next {
                Some(next) if pages < MAX_PAGES => {
                    if !self.is_own_url(&next) {
                        return Err(ForgeError::Decode("next link leaves the API host".into()));
                    }
                    url = next;
                }
                _ => return Ok(out),
            }
        }
    }

    /// P0 write. Never retried, never waits for the bucket.
    pub async fn post_json(&self, path: &str, body: &Value) -> ForgeResult<Value> {
        self.write(Method::POST, path, Some(body)).await
    }

    pub async fn put_json(&self, path: &str, body: &Value) -> ForgeResult<Value> {
        self.write(Method::PUT, path, Some(body)).await
    }

    pub async fn delete_path(&self, path: &str) -> ForgeResult<Value> {
        self.write(Method::DELETE, path, None).await
    }

    /// Like [`Self::post_json`], also returning the response `Location` header
    /// (the 202 merge answer names its task-status URL there).
    pub async fn post_json_located(
        &self,
        path: &str,
        body: &Value,
    ) -> ForgeResult<(Value, Option<String>)> {
        let url = self.abs(path);
        let (bytes, location) = self
            .send_located(Method::POST, &url, Some(body), Priority::P0, false)
            .await?;
        Ok((decode_body(&bytes)?, location))
    }

    async fn write(&self, method: Method, path: &str, body: Option<&Value>) -> ForgeResult<Value> {
        let url = self.abs(path);
        let bytes = self.send(method, &url, body, Priority::P0, false).await?;
        decode_body(&bytes)
    }

    async fn get_bytes(&self, path_or_url: &str) -> ForgeResult<Vec<u8>> {
        let url = self.abs(path_or_url);
        self.send(Method::GET, &url, None, self.priority, true)
            .await
    }

    fn check_blocked(&self) -> ForgeResult<()> {
        let now = self.inner.clock.now();
        let b = self.inner.backoff.lock().unwrap();
        match b.until {
            Some(until) if until > now => Err(ForgeError::RateLimited {
                forge: Forge::Bitbucket,
                reset_at: Some(until),
            }),
            _ => Ok(()),
        }
    }

    /// Take a token (a redirect hop takes its own). P1 may sleep for one.
    async fn acquire(&self, prio: Priority) -> ForgeResult<()> {
        loop {
            let now = self.inner.clock.now();
            let decision = self.inner.bucket.lock().unwrap().take(prio, now);
            match decision {
                Take::Taken => return Ok(()),
                Take::Wait(d) => self.inner.clock.sleep(d).await,
                Take::Refuse(d) => {
                    return Err(ForgeError::RateLimited {
                        forge: Forge::Bitbucket,
                        reset_at: Some(ts_plus(now, d)),
                    });
                }
            }
        }
    }

    /// Record a 429 and return when requests may resume.
    fn on_rate_limited(&self, retry_after: Option<Duration>) -> Timestamp {
        let now = self.inner.clock.now();
        let mut b = self.inner.backoff.lock().unwrap();
        let wait = match retry_after {
            Some(d) => d,
            None => {
                let w = b.next;
                b.next = (b.next * 2).min(BACKOFF_MAX);
                w
            }
        };
        let until = ts_plus(now, wait);
        b.until = Some(until);
        until
    }

    fn on_success(&self) {
        self.inner.backoff.lock().unwrap().next = BACKOFF_START;
    }

    /// `retry == false`: no 5xx retry (writes). Redirects are followed for GET.
    async fn send(
        &self,
        method: Method,
        url: &str,
        body: Option<&Value>,
        prio: Priority,
        retry: bool,
    ) -> ForgeResult<Vec<u8>> {
        self.send_located(method, url, body, prio, retry)
            .await
            .map(|(bytes, _)| bytes)
    }

    /// [`Self::send`] plus the `Location` header of a 2xx answer.
    async fn send_located(
        &self,
        method: Method,
        url: &str,
        body: Option<&Value>,
        prio: Priority,
        retry: bool,
    ) -> ForgeResult<(Vec<u8>, Option<String>)> {
        let is_get = method == Method::GET;
        self.check_blocked()?;
        let cacheable = is_get && redirect_cacheable(url);
        let cached = if cacheable {
            self.inner.redirects.lock().unwrap().get(url).cloned()
        } else {
            None
        };
        let via_cache = cached.is_some();
        let mut current = cached.unwrap_or_else(|| url.to_owned());
        let mut hops = 0u32;
        let mut attempt = 0u32;
        loop {
            self.acquire(prio).await?;
            let mut req = self.inner.http.request(method.clone(), &current);
            if self.is_own_url(&current) {
                req = req.basic_auth(&self.inner.email, Some(&self.inner.token.0));
            }
            if is_get {
                req = req.header("cache-control", "no-cache");
            }
            if let Some(b) = body {
                req = req.json(b);
            }
            // A transport failure counts as offline, a request timeout as the forge not answering;
            // the error is dropped so nothing from the request can leak into messages.
            let resp = req.send().await.map_err(transport_error)?;
            let status = resp.status().as_u16();
            let header = |name: &str| {
                resp.headers()
                    .get(name)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned)
            };
            let near =
                header("x-ratelimit-nearlimit").is_some_and(|v| v.eq_ignore_ascii_case("true"));
            let retry_after = header("retry-after")
                .and_then(|v| v.trim().parse::<u64>().ok())
                .map(Duration::from_secs);
            let location = header("location");
            self.inner.bucket.lock().unwrap().near_limit = near;
            let bytes = resp.bytes().await.map_err(transport_error)?;

            if (200..300).contains(&status) {
                self.on_success();
                return Ok((bytes.to_vec(), location));
            }
            if is_get
                && matches!(status, 301 | 302 | 303 | 307 | 308)
                && let Some(loc) = location
            {
                if hops >= MAX_REDIRECTS {
                    return Err(ForgeError::Http {
                        status,
                        message: "too many redirects".into(),
                    });
                }
                let next = reqwest::Url::parse(&current)
                    .and_then(|u| u.join(&loc))
                    .map_err(|_| ForgeError::Decode("bad redirect location".into()))?
                    .to_string();
                if hops == 0 && !via_cache && cacheable {
                    self.inner
                        .redirects
                        .lock()
                        .unwrap()
                        .insert(url.to_owned(), next.clone());
                }
                current = next;
                hops += 1;
                continue;
            }
            if via_cache {
                // The resolved URL no longer works: resolve again next time.
                self.inner.redirects.lock().unwrap().remove(url);
            }
            if status == 429 {
                let until = self.on_rate_limited(retry_after);
                return Err(ForgeError::RateLimited {
                    forge: Forge::Bitbucket,
                    reset_at: Some(until),
                });
            }
            if status >= 500 && status != 555 && retry && attempt < MAX_RETRIES {
                let backoff = Duration::from_millis(500 * (1u64 << attempt));
                self.inner.clock.sleep(backoff).await;
                attempt += 1;
                continue;
            }
            let message = error_message(&bytes);
            return Err(match status {
                401 => ForgeError::TokenInvalid,
                403 => ForgeError::TokenPermission { message },
                404 => ForgeError::NotFound,
                555 => ForgeError::DiffTooLarge,
                _ => ForgeError::Http { status, message },
            });
        }
    }
}

/// PR-level `/pullrequests/{id}/diffstat` and `/diff` redirect to a URL that
/// names the current commits; a cached target would serve the old head after
/// a push. Those redirects are resolved again on every call.
fn redirect_cacheable(url: &str) -> bool {
    !url.split('?')
        .next()
        .unwrap_or(url)
        .contains("/pullrequests/")
}

fn with_query(url: &str, key: &str, value: u32) -> String {
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}{key}={value}")
}

/// JSON body of a write answer; an empty body is `null`.
fn decode_body(bytes: &[u8]) -> ForgeResult<Value> {
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(bytes).map_err(|e| ForgeError::Decode(e.to_string()))
}

/// Bitbucket error JSON, or plain text (a 429 body may be text).
fn error_message(bytes: &[u8]) -> String {
    let from_json = serde_json::from_slice::<WireError>(bytes)
        .ok()
        .and_then(|e| e.error.and_then(|d| d.message.or(d.detail)).or(e.message));
    let text = from_json.unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned());
    text.chars().take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use httpmock::{Method as M, MockServer};
    use prr_core::model::BudgetLevel;
    use serde_json::json;

    fn client(server: &MockServer) -> (BitbucketClient, Arc<NoSleepClock>) {
        let clock = Arc::new(NoSleepClock::default());
        let c =
            BitbucketClient::with_clock(Some(&server.base_url()), "me@x.io", "tok", clock.clone())
                .unwrap();
        (c, clock)
    }

    fn set_tokens(c: &BitbucketClient, t: f64) {
        c.inner.bucket.lock().unwrap().tokens = t;
    }

    #[tokio::test]
    async fn sends_basic_auth_and_no_cache() {
        let server = MockServer::start_async().await;
        let m = server
            .mock_async(|when, then| {
                when.method(M::GET)
                    .path("/user")
                    .header("authorization", "Basic bWVAeC5pbzp0b2s=")
                    .header("cache-control", "no-cache");
                then.status(200)
                    .json_body(json!({"account_id": "a1", "nickname": "me", "uuid": "{u}"}));
            })
            .await;
        let (c, _) = client(&server);
        let u = c.get_user().await.unwrap();
        assert_eq!(u.account_id.as_deref(), Some("a1"));
        assert_eq!(u.nickname.as_deref(), Some("me"));
        m.assert_calls_async(1).await;
    }

    #[tokio::test]
    async fn follows_next_only() {
        let server = MockServer::start_async().await;
        let next = server.url("/items?page=2&pagelen=100");
        let p1 = server
            .mock_async(|when, then| {
                when.method(M::GET)
                    .path("/items")
                    .query_param("pagelen", "100")
                    .query_param_missing("page");
                then.status(200)
                    .json_body(json!({"values": [1, 2], "next": next}));
            })
            .await;
        let p2 = server
            .mock_async(|when, then| {
                when.method(M::GET).path("/items").query_param("page", "2");
                then.status(200).json_body(json!({"values": [3]}));
            })
            .await;
        let (c, _) = client(&server);
        let all: Vec<u32> = c.get_all("/items", pagelen::COMMENTS).await.unwrap();
        assert_eq!(all, vec![1, 2, 3]);
        p1.assert_calls_async(1).await;
        p2.assert_calls_async(1).await;
    }

    #[tokio::test]
    async fn next_on_another_host_is_refused() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(M::GET).path("/items");
                then.status(200)
                    .json_body(json!({"values": [1], "next": "https://evil.example/items?page=2"}));
            })
            .await;
        let (c, _) = client(&server);
        let r: ForgeResult<Vec<u32>> = c.get_all("/items", 50).await;
        assert!(matches!(r, Err(ForgeError::Decode(_))));
    }

    #[tokio::test]
    async fn pagelen_400_falls_back_to_50_and_is_remembered() {
        let server = MockServer::start_async().await;
        let bad = server
            .mock_async(|when, then| {
                when.method(M::GET)
                    .path("/stat")
                    .query_param("pagelen", "500");
                then.status(400)
                    .json_body(json!({"type": "error", "error": {"message": "Invalid pagelen"}}));
            })
            .await;
        let ok = server
            .mock_async(|when, then| {
                when.method(M::GET)
                    .path("/stat")
                    .query_param("pagelen", "50");
                then.status(200).json_body(json!({"values": ["a"]}));
            })
            .await;
        let (c, _) = client(&server);
        let v: Vec<String> = c.get_all("/stat", pagelen::DIFFSTAT).await.unwrap();
        assert_eq!(v, vec!["a"]);
        // Remembered: the second call goes straight to 50.
        let v: Vec<String> = c.get_all("/stat", pagelen::DIFFSTAT).await.unwrap();
        assert_eq!(v, vec!["a"]);
        bad.assert_calls_async(1).await;
        ok.assert_calls_async(2).await;
    }

    #[tokio::test]
    async fn pr_level_redirect_is_resolved_on_every_call() {
        let server = MockServer::start_async().await;
        let target = server.url("/repo/diff/abc");
        let hop = server
            .mock_async(|when, then| {
                when.method(M::GET).path("/pullrequests/1/diff");
                then.status(302).header("location", target);
            })
            .await;
        let dest = server
            .mock_async(|when, then| {
                when.method(M::GET).path("/repo/diff/abc");
                then.status(200).body("diff --git a b");
            })
            .await;
        let (c, _) = client(&server);
        assert_eq!(
            c.get_text("/pullrequests/1/diff").await.unwrap(),
            "diff --git a b"
        );
        assert_eq!(c.budget().remaining, 898);
        assert_eq!(
            c.get_text("/pullrequests/1/diff").await.unwrap(),
            "diff --git a b"
        );
        assert_eq!(c.budget().remaining, 896);
        hop.assert_calls_async(2).await;
        dest.assert_calls_async(2).await;
    }

    #[tokio::test]
    async fn other_redirect_costs_two_tokens_then_is_called_directly() {
        let server = MockServer::start_async().await;
        let target = server.url("/repo/diff/abc");
        let hop = server
            .mock_async(|when, then| {
                when.method(M::GET).path("/pr/1/diff");
                then.status(302).header("location", target);
            })
            .await;
        let dest = server
            .mock_async(|when, then| {
                when.method(M::GET)
                    .path("/repo/diff/abc")
                    .header("cache-control", "no-cache");
                then.status(200).body("diff --git a b");
            })
            .await;
        let (c, _) = client(&server);
        assert_eq!(c.get_text("/pr/1/diff").await.unwrap(), "diff --git a b");
        assert_eq!(c.budget().remaining, 898);
        assert_eq!(c.get_text("/pr/1/diff").await.unwrap(), "diff --git a b");
        assert_eq!(c.budget().remaining, 897);
        hop.assert_calls_async(1).await;
        dest.assert_calls_async(2).await;
    }

    #[tokio::test]
    async fn status_555_is_diff_too_large() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(M::GET).path("/big");
                then.status(555).body("timeout");
            })
            .await;
        let (c, _) = client(&server);
        assert!(matches!(
            c.get_text("/big").await,
            Err(ForgeError::DiffTooLarge)
        ));
    }

    #[tokio::test]
    async fn status_mapping() {
        let server = MockServer::start_async().await;
        for (path, status) in [("/a", 401), ("/b", 403), ("/c", 404)] {
            server
                .mock_async(move |when, then| {
                    when.method(M::GET).path(path);
                    then.status(status).json_body(
                        json!({"type": "error", "error": {"message": "Your credentials lack scope"}}),
                    );
                })
                .await;
        }
        let (c, _) = client(&server);
        assert!(matches!(
            c.get_json("/a").await,
            Err(ForgeError::TokenInvalid)
        ));
        match c.get_json("/b").await {
            Err(ForgeError::TokenPermission { message }) => {
                assert_eq!(message, "Your credentials lack scope");
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(c.get_json("/c").await, Err(ForgeError::NotFound)));
    }

    #[tokio::test]
    async fn rate_limit_text_body_without_retry_after_backs_off_5_then_10_minutes() {
        let server = MockServer::start_async().await;
        let m = server
            .mock_async(|when, then| {
                when.method(M::GET).path("/slow");
                then.status(429)
                    .body("Rate limit for this resource has been exceeded");
            })
            .await;
        let (c, clock) = client(&server);
        let now = clock.now().as_second();
        let Err(ForgeError::RateLimited { forge, reset_at }) = c.get_json("/slow").await else {
            panic!("expected RateLimited");
        };
        assert_eq!(forge, Forge::Bitbucket);
        assert_eq!(reset_at.unwrap().as_second() - now, 300);
        // Blocked: fails fast, no request.
        assert!(matches!(
            c.get_json("/slow").await,
            Err(ForgeError::RateLimited { .. })
        ));
        m.assert_calls_async(1).await;
        // Writes honour the block as well.
        assert!(matches!(
            c.post_json("/slow", &json!({})).await,
            Err(ForgeError::RateLimited { .. })
        ));
        clock.advance(Duration::from_secs(301));
        let now = clock.now().as_second();
        let Err(ForgeError::RateLimited { reset_at, .. }) = c.get_json("/slow").await else {
            panic!("expected RateLimited");
        };
        assert_eq!(reset_at.unwrap().as_second() - now, 600);
        m.assert_calls_async(2).await;
    }

    #[tokio::test]
    async fn rate_limit_with_retry_after_uses_it() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(M::GET).path("/slow");
                then.status(429)
                    .header("retry-after", "42")
                    .body("slow down");
            })
            .await;
        let (c, clock) = client(&server);
        let now = clock.now().as_second();
        let Err(ForgeError::RateLimited { reset_at, .. }) = c.get_json("/slow").await else {
            panic!("expected RateLimited");
        };
        assert_eq!(reset_at.unwrap().as_second() - now, 42);
        // After the wait the next call goes out again.
        clock.advance(Duration::from_secs(43));
        assert!(matches!(
            c.get_json("/slow").await,
            Err(ForgeError::RateLimited { .. })
        ));
    }

    #[tokio::test]
    async fn near_limit_header_turns_budget_red_until_cleared() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(M::GET).path("/near");
                then.status(200)
                    .header("x-ratelimit-nearlimit", "true")
                    .json_body(json!({}));
            })
            .await;
        server
            .mock_async(|when, then| {
                when.method(M::GET).path("/calm");
                then.status(200).json_body(json!({}));
            })
            .await;
        let (c, _) = client(&server);
        assert_eq!(c.budget().level, BudgetLevel::Green);
        c.get_json("/near").await.unwrap();
        let b = c.budget();
        assert_eq!(b.level, BudgetLevel::Red);
        assert!(b.estimated);
        assert_eq!(b.forge, Forge::Bitbucket);
        c.get_json("/calm").await.unwrap();
        assert_eq!(c.budget().level, BudgetLevel::Green);
    }

    #[tokio::test]
    async fn bucket_refills_continuously_and_caps_at_capacity() {
        let server = MockServer::start_async().await;
        let (c, clock) = client(&server);
        set_tokens(&c, 0.0);
        assert_eq!(c.budget().remaining, 0);
        clock.advance(Duration::from_secs(120));
        assert_eq!(c.budget().remaining, 30);
        clock.advance(Duration::from_secs(2 * 3600));
        let b = c.budget();
        assert_eq!(b.remaining, BITBUCKET_BUDGET_CAPACITY);
        assert_eq!(b.level, BudgetLevel::Green);
    }

    #[tokio::test]
    async fn priorities_under_the_reserve() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.path("/x");
                then.status(200).json_body(json!({}));
            })
            .await;
        let (c, clock) = client(&server);

        // Below 15 %: P2 and P3 are refused, P1 runs.
        set_tokens(&c, 100.0);
        for p in [Priority::P2, Priority::P3] {
            assert!(matches!(
                c.with_priority(p).get_json("/x").await,
                Err(ForgeError::RateLimited { .. })
            ));
        }
        c.get_json("/x").await.unwrap();

        // Empty bucket: a write never waits, a P1 read waits for one token.
        set_tokens(&c, 0.0);
        c.post_json("/x", &json!({})).await.unwrap();
        assert!(clock.slept().is_empty());
        assert_eq!(c.budget().remaining, 0);
        c.get_json("/x").await.unwrap();
        assert_eq!(clock.slept(), vec![Duration::from_secs(4)]);

        // At or above 15 % P3 runs.
        set_tokens(&c, 200.0);
        c.with_priority(Priority::P3).get_json("/x").await.unwrap();
    }

    #[tokio::test]
    async fn writes_are_not_retried_on_5xx_reads_are() {
        let server = MockServer::start_async().await;
        let w = server
            .mock_async(|when, then| {
                when.method(M::POST).path("/w");
                then.status(502).body("bad gateway");
            })
            .await;
        let r = server
            .mock_async(|when, then| {
                when.method(M::GET).path("/r");
                then.status(502).body("bad gateway");
            })
            .await;
        let (c, _) = client(&server);
        assert!(matches!(
            c.post_json("/w", &json!({})).await,
            Err(ForgeError::Http { status: 502, .. })
        ));
        assert!(matches!(
            c.get_json("/r").await,
            Err(ForgeError::Http { status: 502, .. })
        ));
        w.assert_calls_async(1).await;
        r.assert_calls_async(4).await;
    }

    #[tokio::test]
    async fn post_json_located_returns_the_location_header() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(M::POST).path("/merge");
                then.status(202)
                    .header("location", "https://x.test/task/7")
                    .json_body(json!({"task_status": "PENDING"}));
            })
            .await;
        server
            .mock_async(|when, then| {
                when.method(M::POST).path("/plain");
                then.status(201).json_body(json!({"id": 1}));
            })
            .await;
        let (c, _) = client(&server);
        let (body, loc) = c.post_json_located("/merge", &json!({})).await.unwrap();
        assert_eq!(body["task_status"], "PENDING");
        assert_eq!(loc.as_deref(), Some("https://x.test/task/7"));
        let (_, loc) = c.post_json_located("/plain", &json!({})).await.unwrap();
        assert_eq!(loc, None);
    }

    #[test]
    fn own_url_compares_scheme_host_and_port() {
        let c = BitbucketClient::new(None, "e@x.io", "t").unwrap();
        assert!(c.is_own_url("https://api.bitbucket.org/2.0/repositories/a/b?page=2"));
        assert!(!c.is_own_url("https://api.bitbucket.org.evil.com/2.0/x"));
        assert!(!c.is_own_url("https://api.bitbucket.org/other"));
        assert!(!c.is_own_url("http://api.bitbucket.org/2.0/x"));
        assert!(!c.is_own_url("https://user:pw@api.bitbucket.org/2.0/x"));
        assert!(!c.is_own_url("not a url"));
    }

    #[test]
    fn debug_hides_token() {
        let c = BitbucketClient::new(None, "e@x.io", "ATATT-secret").unwrap();
        assert!(!format!("{c:?}").contains("ATATT-secret"));
    }
}
