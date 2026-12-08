//! Sync scheduler: polls the forge inbox, fills `pr_cache`, publishes events.
//!
//! One tokio task. It runs a cycle at start, then after every delay, and
//! at once when [`SyncCtx::trigger`] is called. The delay is the poll interval,
//! doubled while the budget is amber, and "until reset" while it is red.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use prr_core::db::{Db, PrCacheRow};
use prr_core::model::{BannerKind, BudgetLevel, PrSummary, RateBudget, ServerEvent};
use prr_core::secrets::SecretStore;
use prr_forge::{ForgeAdapter, ForgeError, ForgeResult, InboxQuery};
use prr_github::{GitHubAdapter, GitHubClient};
use tokio::sync::{Notify, broadcast};
use tokio::task::JoinHandle;

/// Default poll interval (spec 5.3).
pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(60);
/// Longest we sleep for a rate limit reset or a bad token.
const MAX_PAUSE: Duration = Duration::from_secs(2 * 60 * 60);
const TOKEN_INVALID_PAUSE: Duration = Duration::from_secs(24 * 60 * 60);
const EVENT_BUFFER: usize = 128;

/// Builds a forge adapter from a token.
pub type AdapterFactory = Arc<dyn Fn(&str) -> ForgeResult<Arc<dyn ForgeAdapter>> + Send + Sync>;

/// GitHub adapters on `base_url` (default `api.github.com`).
pub fn github_factory(base_url: Option<String>) -> AdapterFactory {
    Arc::new(move |token| {
        let client = GitHubClient::new(base_url.as_deref(), token)?;
        Ok(Arc::new(GitHubAdapter::new(client)) as Arc<dyn ForgeAdapter>)
    })
}

/// Base URL override for tests and e2e runs (env `PRR_GITHUB_API_URL`).
pub fn github_api_url_from_env() -> Option<String> {
    std::env::var("PRR_GITHUB_API_URL")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BannerState {
    pub kind: BannerKind,
    pub message: String,
    pub url: Option<String>,
}

impl BannerState {
    fn event(&self) -> ServerEvent {
        ServerEvent::Banner {
            kind: self.kind,
            message: self.message.clone(),
            url: self.url.clone(),
        }
    }
}

/// What the last cycles learned.
#[derive(Debug, Clone, Default)]
pub struct SyncStatus {
    pub synced_at: Option<Timestamp>,
    pub budget: Option<RateBudget>,
    pub truncated: Vec<String>,
    pub banner: Option<BannerState>,
}

/// Shared between the scheduler task and the request handlers.
pub struct SyncCtx {
    events: broadcast::Sender<ServerEvent>,
    status: Mutex<SyncStatus>,
    wake: Notify,
    interval: Duration,
}

impl SyncCtx {
    pub fn new(interval: Duration) -> Arc<Self> {
        let (events, _) = broadcast::channel(EVENT_BUFFER);
        Arc::new(Self {
            events,
            status: Mutex::new(SyncStatus::default()),
            wake: Notify::new(),
            interval,
        })
    }

    pub fn interval(&self) -> Duration {
        self.interval
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ServerEvent> {
        self.events.subscribe()
    }

    pub fn emit(&self, ev: ServerEvent) {
        // No receiver is fine.
        let _ = self.events.send(ev);
    }

    /// Run a cycle now.
    pub fn trigger(&self) {
        self.wake.notify_one();
    }

    pub fn status(&self) -> SyncStatus {
        self.lock().clone()
    }

    /// Forget everything learned from a removed account.
    pub fn reset(&self) {
        let had_banner = {
            let mut s = self.lock();
            let had = s.banner.is_some();
            *s = SyncStatus::default();
            had
        };
        if had_banner {
            self.emit(ServerEvent::BannerCleared);
        }
        self.emit(ServerEvent::InboxChanged);
    }

    fn lock(&self) -> MutexGuard<'_, SyncStatus> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_banner(&self, b: BannerState) {
        let changed = {
            let mut s = self.lock();
            let changed = s.banner.as_ref() != Some(&b);
            s.banner = Some(b.clone());
            changed
        };
        if changed {
            self.emit(b.event());
        }
    }

    fn clear_banner(&self) {
        let had = self.lock().banner.take().is_some();
        if had {
            self.emit(ServerEvent::BannerCleared);
        }
    }
}

/// Start the scheduler task.
pub fn spawn(
    ctx: Arc<SyncCtx>,
    db: Db,
    secrets: Arc<dyn SecretStore>,
    adapters: AdapterFactory,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut manual = true;
        loop {
            let delay = run_cycle(&ctx, &db, secrets.as_ref(), &adapters, manual).await;
            tokio::select! {
                () = tokio::time::sleep(delay) => manual = false,
                () = ctx.wake.notified() => manual = true,
            }
        }
    })
}

/// Seconds from `now` to `reset`, plus one, at least `min`, at most [`MAX_PAUSE`].
fn until(reset: Timestamp, now: Timestamp, min: Duration) -> Duration {
    let secs = u64::try_from(reset.as_second() - now.as_second()).unwrap_or(0);
    Duration::from_secs(secs.saturating_add(1)).clamp(min, MAX_PAUSE.max(min))
}

/// Delay before the next poll given the budget (spec 5.3).
pub fn next_delay(budget: Option<&RateBudget>, interval: Duration, now: Timestamp) -> Duration {
    match budget {
        Some(b) => match b.level {
            BudgetLevel::Green => interval,
            BudgetLevel::Amber => interval * 2,
            BudgetLevel::Red if b.reset_at > now => until(b.reset_at, now, interval),
            BudgetLevel::Red => interval,
        },
        None => interval,
    }
}

fn banner_for(e: &ForgeError) -> Option<BannerState> {
    let (kind, message, url) = match e {
        ForgeError::TokenInvalid => (
            BannerKind::TokenInvalid,
            "GitHub rejected the token. Add a new token in Settings.".to_owned(),
            None,
        ),
        ForgeError::Offline => (
            BannerKind::Offline,
            "Cannot reach GitHub. Showing the last synced data.".to_owned(),
            None,
        ),
        ForgeError::SsoRequired { url } => (
            BannerKind::SsoRequired,
            "The token needs SSO authorization for an organization.".to_owned(),
            Some(url.clone()).filter(|u| !u.is_empty()),
        ),
        ForgeError::RateLimited { .. } | ForgeError::SecondaryLimit { .. } => (
            BannerKind::RateLimited,
            "GitHub rate limit reached. Sync resumes automatically.".to_owned(),
            None,
        ),
        _ => return None,
    };
    Some(BannerState { kind, message, url })
}

/// One cycle. Returns how long to wait before the next one.
async fn run_cycle(
    ctx: &SyncCtx,
    db: &Db,
    secrets: &dyn SecretStore,
    adapters: &AdapterFactory,
    manual: bool,
) -> Duration {
    let interval = ctx.interval;

    let account = match db.list_accounts().await {
        Ok(a) => a.into_iter().find(|a| a.forge == "github"),
        Err(e) => {
            tracing::error!("sync: cannot read accounts: {e}");
            return interval;
        }
    };
    let Some(account) = account else {
        return interval;
    };

    ctx.emit(ServerEvent::SyncStarted);
    let result = fetch(ctx, db, secrets, adapters, &account).await;
    match result {
        Ok(()) => {
            ctx.clear_banner();
            let status = ctx.status();
            tracing::info!(manual, "sync done");
            ctx.emit(ServerEvent::SyncDone);
            next_delay(status.budget.as_ref(), interval, Timestamp::now())
        }
        Err(e) => {
            tracing::warn!(manual, "sync failed: {e}");
            ctx.emit(ServerEvent::SyncError {
                message: e.to_string(),
            });
            if let Some(b) = banner_for(&e) {
                ctx.set_banner(b);
            }
            let now = Timestamp::now();
            match e {
                ForgeError::TokenInvalid => TOKEN_INVALID_PAUSE,
                ForgeError::RateLimited { reset_at } => until(reset_at, now, interval),
                ForgeError::SecondaryLimit { retry_after } => {
                    retry_after.map_or(interval * 2, |d| d.max(interval))
                }
                _ => next_delay(ctx.status().budget.as_ref(), interval, now),
            }
        }
    }
}

async fn fetch(
    ctx: &SyncCtx,
    db: &Db,
    secrets: &dyn SecretStore,
    adapters: &AdapterFactory,
    account: &prr_core::db::Account,
) -> ForgeResult<()> {
    let token = match secrets.get(&account.keychain_ref) {
        Ok(Some(t)) => t,
        Ok(None) => return Err(ForgeError::TokenInvalid),
        Err(e) => {
            tracing::error!("sync: secret store: {e}");
            return Err(ForgeError::Decode("secret store unavailable".into()));
        }
    };
    let watched = db
        .list_watched_repos(account.id)
        .await
        .map_err(|e| ForgeError::Decode(format!("database: {e}")))?
        .into_iter()
        .filter(|w| w.enabled)
        .map(|w| (w.owner, w.repo))
        .collect();
    let adapter = adapters(&token)?;
    drop(token);
    let page = adapter.list_inbox(InboxQuery { watched }).await?;
    for w in &page.warnings {
        tracing::warn!("sync warning: {w}");
    }

    let fetched_at = Timestamp::now();
    let mut rows = Vec::with_capacity(page.prs.len());
    let mut heads = Vec::with_capacity(page.prs.len());
    for pr in &page.prs {
        rows.push(cache_row(pr, account.id, fetched_at)?);
        heads.push((pr.pr_key.clone(), pr.head_sha.clone()));
    }
    let db_err = |e: prr_core::db::DbError| ForgeError::Decode(format!("database: {e}"));
    db.replace_pr_cache(account.id, rows)
        .await
        .map_err(db_err)?;

    // A done PR whose head moved is no longer done (spec 5.2).
    for local in db.list_pr_local().await.map_err(db_err)? {
        let Some(done) = &local.done_until_sha else {
            continue;
        };
        if heads.iter().any(|(k, h)| *k == local.pr_key && h != done) {
            db.set_done_until_sha(&local.pr_key, None)
                .await
                .map_err(db_err)?;
        }
    }

    let budget = page.budget.or_else(|| adapter.budget());
    {
        let mut s = ctx.lock();
        s.synced_at = Some(fetched_at);
        s.truncated = page.truncated;
        if budget.is_some() {
            s.budget.clone_from(&budget);
        }
    }
    if let Some(budget) = budget {
        ctx.emit(ServerEvent::Budget { budget });
    }
    ctx.emit(ServerEvent::InboxChanged);
    Ok(())
}

fn cache_row(pr: &PrSummary, account_id: i64, fetched_at: Timestamp) -> ForgeResult<PrCacheRow> {
    let json = |e: serde_json::Error| ForgeError::Decode(e.to_string());
    Ok(PrCacheRow {
        pr_key: pr.pr_key.clone(),
        account_id,
        head_sha: pr.head_sha.clone(),
        summary_json: serde_json::to_string(pr).map_err(json)?,
        sections_json: serde_json::to_string(&pr.sections).map_err(json)?,
        fetched_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use prr_core::model::RateBudget;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn budget(remaining: u32, reset: &str) -> RateBudget {
        RateBudget {
            remaining,
            limit: 5000,
            reset_at: ts(reset),
            level: RateBudget::level_for(remaining, 5000),
        }
    }

    #[test]
    fn delay_follows_budget() {
        let now = ts("2026-12-08T10:00:00Z");
        let iv = Duration::from_secs(60);
        assert_eq!(next_delay(None, iv, now), iv);
        assert_eq!(
            next_delay(Some(&budget(4000, "2026-12-08T11:00:00Z")), iv, now),
            iv
        );
        assert_eq!(
            next_delay(Some(&budget(2000, "2026-12-08T11:00:00Z")), iv, now),
            iv * 2
        );
        assert_eq!(
            next_delay(Some(&budget(100, "2026-12-08T10:10:00Z")), iv, now),
            Duration::from_secs(601)
        );
        // Reset passed: poll again.
        assert_eq!(
            next_delay(Some(&budget(100, "2026-12-08T09:00:00Z")), iv, now),
            iv
        );
        // Far reset is capped.
        assert_eq!(
            next_delay(Some(&budget(100, "2099-01-01T00:00:00Z")), iv, now),
            MAX_PAUSE
        );
    }

    #[test]
    fn banners_for_errors() {
        assert_eq!(
            banner_for(&ForgeError::TokenInvalid).unwrap().kind,
            BannerKind::TokenInvalid
        );
        let b = banner_for(&ForgeError::SsoRequired {
            url: "https://github.com/orgs/x/sso".into(),
        })
        .unwrap();
        assert_eq!(b.kind, BannerKind::SsoRequired);
        assert_eq!(b.url.as_deref(), Some("https://github.com/orgs/x/sso"));
        assert_eq!(
            banner_for(&ForgeError::Offline).unwrap().kind,
            BannerKind::Offline
        );
        assert!(banner_for(&ForgeError::NotFound).is_none());
    }
}
