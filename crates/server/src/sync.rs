//! Sync scheduler: polls the forge inbox, fills `pr_cache`, publishes events.
//!
//! One tokio task. It runs a cycle at start, then after every delay, and
//! at once when [`SyncCtx::trigger`] is called. The delay is the poll interval,
//! doubled while the budget is amber, and "until reset" while it is red.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use prr_bitbucket::same_sha;
use prr_core::db::{Db, PrCacheRow};
use prr_core::model::{
    BannerKind, BudgetLevel, Forge, NotifyMode, PrSummary, RateBudget, RepoCap, Section,
    ServerEvent, WatchedReason,
};
use prr_core::secrets::SecretStore;
use prr_forge::{ForgeError, ForgeResult, InboxQuery, WatchedPersonRef, forge_name};
use tokio::sync::{Notify, broadcast};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::factory::{Adapters, parse_forge};
use crate::notify::{Candidate, Notifier, NotifyTracker, Observation};

// The CLI builds GitHub adapters through these.
pub use crate::factory::{AdapterFactory, github_api_url_from_env, github_factory};

/// How often the AI data prune runs (M9, decision 128).
const PRUNE_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Default poll interval (spec 5.3).
pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(60);
/// Longest we sleep for a rate limit reset or a bad token.
const MAX_PAUSE: Duration = Duration::from_secs(2 * 60 * 60);
const TOKEN_INVALID_PAUSE: Duration = Duration::from_secs(24 * 60 * 60);
const EVENT_BUFFER: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BannerState {
    pub kind: BannerKind,
    pub message: String,
    pub url: Option<String>,
    pub forge: Forge,
}

impl BannerState {
    fn event(&self) -> ServerEvent {
        ServerEvent::Banner {
            kind: self.kind,
            message: self.message.clone(),
            url: self.url.clone(),
            forge: Some(self.forge),
        }
    }
}

/// What the last cycles learned.
#[derive(Debug, Clone, Default)]
pub struct SyncStatus {
    pub synced_at: Option<Timestamp>,
    /// Latest budget of each connected forge (decision 100: one chip per forge).
    pub budgets: Vec<RateBudget>,
    pub truncated: Vec<String>,
    /// Truncated searches per forge; `truncated` is their union.
    truncated_by: Vec<(Forge, Vec<String>)>,
    /// Forges that poll only some of their watched repos per cycle (spec 5.4).
    pub repo_caps: Vec<RepoCap>,
    pub banner: Option<BannerState>,
    /// The message of the last failed sync, until a cycle ends with no failure. Resent to
    /// clients that connect later (the SSE stream only carries live events).
    pub last_error: Option<String>,
}

impl SyncStatus {
    /// The budget of `forge`.
    pub fn budget_of(&self, forge: Forge) -> Option<&RateBudget> {
        self.budgets.iter().find(|b| b.forge == forge)
    }

    /// One budget for callers that show a single value: GitHub first, then the first other.
    pub fn budget(&self) -> Option<&RateBudget> {
        self.budget_of(Forge::Github)
            .or_else(|| self.budgets.first())
    }

    fn put_budget(&mut self, budget: RateBudget) {
        match self.budgets.iter_mut().find(|b| b.forge == budget.forge) {
            Some(slot) => *slot = budget,
            None => self.budgets.push(budget),
        }
    }

    /// `None` clears the cap of `forge` (every repo is polled).
    fn put_repo_cap(&mut self, forge: Forge, cap: Option<RepoCap>) {
        self.repo_caps.retain(|c| c.forge != forge);
        self.repo_caps.extend(cap);
    }

    fn put_truncated(&mut self, forge: Forge, names: Vec<String>) {
        self.truncated_by.retain(|(f, _)| *f != forge);
        self.truncated_by.push((forge, names));
        self.truncated = self
            .truncated_by
            .iter()
            .flat_map(|(_, n)| n.iter().cloned())
            .collect();
    }
}

/// Shared between the scheduler task and the request handlers.
pub struct SyncCtx {
    events: broadcast::Sender<ServerEvent>,
    status: Mutex<SyncStatus>,
    /// Bumped by `reset`. A cycle that started before a reset must not
    /// publish what it learned from the removed account. Only written
    /// while `status` is locked.
    generation: AtomicU64,
    wake: Notify,
    /// Notified after every scheduler cycle (the worktree sweeper, the only waiter, runs then).
    cycle_done: Notify,
    interval: Duration,
}

impl SyncCtx {
    pub fn new(interval: Duration) -> Arc<Self> {
        let (events, _) = broadcast::channel(EVENT_BUFFER);
        Arc::new(Self {
            events,
            status: Mutex::new(SyncStatus::default()),
            generation: AtomicU64::new(0),
            wake: Notify::new(),
            cycle_done: Notify::new(),
            interval,
        })
    }

    /// Resolves after the next scheduler cycle ended.
    pub async fn cycle_done(&self) {
        self.cycle_done.notified().await;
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

    /// Record the budget seen by another caller (the review routes) and tell the UI.
    pub fn record_budget(&self, budget: RateBudget) {
        self.lock().put_budget(budget.clone());
        self.emit(ServerEvent::Budget { budget });
    }

    /// Forget everything learned from a removed account.
    pub fn reset(&self) {
        let had_banner = {
            let mut s = self.lock();
            let had = s.banner.is_some();
            self.generation.fetch_add(1, Ordering::SeqCst);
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
    adapters: Arc<Adapters>,
    notifier: Arc<dyn Notifier>,
    base_url: String,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut manual = true;
        let mut schedule = Schedule {
            notify: Some((notifier, base_url)),
            ..Schedule::default()
        };
        // M9: AI data prune on start and then daily (decision 128).
        let mut last_prune: Option<Instant> = None;
        loop {
            if last_prune.is_none_or(|t| t.elapsed() >= PRUNE_EVERY) {
                last_prune = Some(Instant::now());
                crate::metrics_watch::prune(&db).await;
            }
            let delay = run_cycle(
                &ctx,
                &db,
                secrets.as_ref(),
                &adapters,
                manual,
                Instant::now(),
                &mut schedule,
            )
            .await;
            // `notify_one` keeps a permit, so a cycle that ends during a sweep is not lost.
            // It goes first: a long metrics scan must not hold up the checkout waiter.
            ctx.cycle_done.notify_one();
            // M9 merge watch and follow-up scan; each PR is throttled to hourly in the database.
            crate::metrics_watch::tick(&db, secrets.as_ref(), &adapters, Timestamp::now()).await;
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

/// Bitbucket inbox poll: twice the base interval, 120 s at the default 60 s (spec 5.4).
pub fn bitbucket_inbox_interval(base: Duration) -> Duration {
    base * 2
}

/// Open PR poll (P1): half the base interval, 30 s by default. The review routes
/// use it for the PR on screen; it keeps running below 15 %, see [`below_reserve`].
pub fn open_pr_interval(base: Duration) -> Duration {
    base / 2
}

/// Interval of `forge`'s inbox poll.
pub fn forge_interval(forge: Forge, base: Duration) -> Duration {
    match forge {
        Forge::Github => base,
        Forge::Bitbucket => bitbucket_inbox_interval(base),
    }
}

/// Under 15 % of the bucket left: only writes and the open PR run (spec 5.2).
pub fn below_reserve(b: &RateBudget) -> bool {
    u64::from(b.remaining) * 100 < u64::from(b.limit) * 15
}

/// Delay before the next Bitbucket inbox poll. Below 15 % the inbox pauses
/// until the bucket (`limit` tokens per hour) has refilled to 15 %. Amber doubles.
pub fn bitbucket_delay(budget: Option<&RateBudget>, interval: Duration) -> Duration {
    let Some(b) = budget.filter(|b| b.limit > 0) else {
        return interval;
    };
    if below_reserve(b) {
        let reserve = (u64::from(b.limit) * 15).div_ceil(100);
        let missing = reserve.saturating_sub(u64::from(b.remaining));
        let secs = (missing * 3600).div_ceil(u64::from(b.limit));
        return Duration::from_secs(secs).clamp(interval, MAX_PAUSE.max(interval));
    }
    match b.level {
        BudgetLevel::Amber => interval * 2,
        _ => interval,
    }
}

/// When each forge polls next and which forges failed their last poll.
#[derive(Default)]
pub struct Schedule {
    due: HashMap<Forge, Instant>,
    failed: HashMap<Forge, Option<BannerState>>,
    /// Desktop notifications: who shows them and the base url of the links. `None` only tracks.
    pub notify: Option<(Arc<dyn Notifier>, String)>,
    /// One tracker per account id (decision 224).
    trackers: HashMap<i64, NotifyTracker>,
    /// The last notification mode that loaded; used when the settings cannot be read.
    last_notify_mode: Option<NotifyMode>,
}

fn banner_for(e: &ForgeError, forge: Forge) -> Option<BannerState> {
    let name = forge_name(forge);
    let (kind, message, url) = match e {
        ForgeError::TokenInvalid => (
            BannerKind::TokenInvalid,
            match forge {
                Forge::Github => {
                    "GitHub rejected the token. Add a new token in Settings.".to_owned()
                }
                Forge::Bitbucket => {
                    "Bitbucket token stopped working. Add a new token in Settings.".to_owned()
                }
            },
            None,
        ),
        ForgeError::Offline => (
            BannerKind::Offline,
            format!("Cannot reach {name}. Showing the last synced data."),
            None,
        ),
        // The host answered the connection but not the request: the forge is down, not the network.
        ForgeError::Timeout => (
            BannerKind::ForgeDown,
            format!("{name} did not answer in time. Showing the last synced data."),
            None,
        ),
        // A 5xx is the forge's fault, not the network's: say so (plan 3.14, "forge down").
        ForgeError::Http { status, .. } if *status >= 500 => (
            BannerKind::ForgeDown,
            format!("{name} answered with an error ({status}). Showing the last synced data."),
            None,
        ),
        ForgeError::Http { .. } | ForgeError::Decode(_) => (
            BannerKind::SyncFailed,
            format!("Sync with {name} failed: {e}"),
            None,
        ),
        ForgeError::SsoRequired { url } => (
            BannerKind::SsoRequired,
            "The token needs SSO authorization for an organization.".to_owned(),
            Some(url.clone()).filter(|u| !u.is_empty()),
        ),
        ForgeError::RateLimited { .. } | ForgeError::SecondaryLimit { .. } => (
            BannerKind::RateLimited,
            format!("{name} rate limit reached. Sync resumes automatically."),
            None,
        ),
        _ => return None,
    };
    Some(BannerState {
        kind,
        message,
        url,
        forge,
    })
}

/// One cycle. A forge polls when it is due (`schedule`, `now` is the fake-able
/// clock) or when `manual`. Returns how long to wait before the next one.
pub async fn run_cycle(
    ctx: &SyncCtx,
    db: &Db,
    secrets: &dyn SecretStore,
    adapters: &Adapters,
    manual: bool,
    now: Instant,
    schedule: &mut Schedule,
) -> Duration {
    let interval = ctx.interval;
    // Before reading the accounts, so a reset after this point is noticed.
    let generation = ctx.generation.load(Ordering::SeqCst);

    // One account per forge (decision 95).
    let accounts = match db.list_accounts().await {
        Ok(a) => a
            .into_iter()
            .filter_map(|a| parse_forge(&a.forge).map(|f| (f, a)))
            .collect::<Vec<_>>(),
        Err(e) => {
            tracing::error!("sync: cannot read accounts: {e}");
            return interval;
        }
    };
    schedule
        .due
        .retain(|f, _| accounts.iter().any(|(a, _)| a == f));
    schedule
        .failed
        .retain(|f, _| accounts.iter().any(|(a, _)| a == f));
    if accounts.is_empty() {
        // No account left: an old failure must not replay to clients that connect later.
        ctx.lock().last_error = None;
        return interval;
    }
    let wait = |schedule: &Schedule| {
        schedule
            .due
            .values()
            .map(|d| d.saturating_duration_since(now))
            .min()
            .unwrap_or(interval)
    };
    let is_due =
        |schedule: &Schedule, f: &Forge| manual || schedule.due.get(f).is_none_or(|d| *d <= now);
    if !accounts.iter().any(|(f, _)| is_due(schedule, f)) {
        return wait(schedule);
    }

    ctx.emit(ServerEvent::SyncStarted);
    // A failed load keeps the last mode; none known yet sends nothing (tracking still runs).
    let loaded = prr_core::settings::Settings::load(db)
        .await
        .map(|s| s.notify);
    let send_mode = crate::notify::choose_mode(loaded, &mut schedule.last_notify_mode);
    let notify_mode = send_mode.unwrap_or(NotifyMode::Off);
    let mut candidates: Vec<Candidate> = Vec::new();
    for (forge, account) in &accounts {
        if !is_due(schedule, forge) {
            continue;
        }
        let result = fetch(ctx, db, secrets, adapters, account, generation).await;
        if ctx.generation.load(Ordering::SeqCst) != generation {
            // An account was removed or replaced mid-cycle: drop the outcome.
            // The reset's own trigger (or the next tick) starts a fresh cycle.
            tracing::info!(manual, "sync outcome dropped, account changed");
            return interval;
        }
        let fi = forge_interval(*forge, interval);
        let d = match result {
            Ok(seen) => {
                if let Some(seen) = seen {
                    let obs = Observation {
                        prs: &seen.prs,
                        fetched_repos: seen.fetched_repos,
                        review_feed_ok: seen.review_feed_ok,
                        unfetched_repos: seen.unfetched_repos,
                    };
                    candidates.extend(schedule.trackers.entry(account.id).or_default().observe(
                        &obs,
                        &account.login,
                        notify_mode,
                    ));
                }
                tracing::info!(manual, forge = %forge, "sync done");
                schedule.failed.remove(forge);
                let status = ctx.status();
                match forge {
                    Forge::Github => next_delay(status.budget_of(*forge), fi, Timestamp::now()),
                    Forge::Bitbucket => bitbucket_delay(status.budget_of(*forge), fi),
                }
            }
            Err(e) => {
                tracing::warn!(manual, forge = %forge, "sync failed: {e}");
                ctx.lock().last_error = Some(e.to_string());
                ctx.emit(ServerEvent::SyncError {
                    message: e.to_string(),
                });
                schedule.failed.insert(*forge, banner_for(&e, *forge));
                error_delay(ctx, &e, *forge, fi)
            }
        };
        schedule.due.insert(*forge, now + d);
    }
    if let Some((notifier, base_url)) = &schedule.notify {
        crate::notify::send(notifier.as_ref(), base_url, &candidates);
    }
    if schedule.failed.is_empty() {
        ctx.lock().last_error = None;
        ctx.clear_banner();
        ctx.emit(ServerEvent::SyncDone);
    } else if let Some(b) = accounts
        .iter()
        .find_map(|(f, _)| schedule.failed.get(f).cloned().flatten())
    {
        ctx.set_banner(b);
    } else {
        // Only forges without a banner kind (a missing PR, say) are failing: a banner left by a forge
        // that has recovered since must not stay.
        ctx.clear_banner();
    }
    wait(schedule)
}

/// How long to wait after a failed cycle of `forge` (`interval` is its own).
fn error_delay(ctx: &SyncCtx, e: &ForgeError, forge: Forge, interval: Duration) -> Duration {
    let now = Timestamp::now();
    match e {
        ForgeError::TokenInvalid => TOKEN_INVALID_PAUSE,
        ForgeError::RateLimited { reset_at, .. } => {
            reset_at.map_or(interval * 2, |r| until(r, now, interval))
        }
        ForgeError::SecondaryLimit { retry_after, .. } => {
            retry_after.map_or(interval * 2, |d| d.max(interval))
        }
        _ => match forge {
            Forge::Github => next_delay(ctx.status().budget_of(forge), interval, now),
            Forge::Bitbucket => bitbucket_delay(ctx.status().budget_of(forge), interval),
        },
    }
}

/// What a successful fetch saw, for the notification tracker.
struct Seen {
    prs: Vec<PrSummary>,
    /// Lowercased `owner/name` of the enabled watched repos whose PR list was fetched completely
    /// this cycle: not skipped by the Bitbucket repo cap, not in a failed repo call or GitHub
    /// watched search.
    fetched_repos: HashSet<String>,
    /// The review-request data was fetched (the GitHub search did not fail).
    review_feed_ok: bool,
    /// Enabled watched repos left out (Bitbucket cap) or failed this cycle.
    unfetched_repos: HashSet<String>,
}

/// `None` when nothing was fetched (paused) or the outcome is stale.
async fn fetch(
    ctx: &SyncCtx,
    db: &Db,
    secrets: &dyn SecretStore,
    adapters: &Adapters,
    account: &prr_core::db::Account,
    generation: u64,
) -> ForgeResult<Option<Seen>> {
    let forge = parse_forge(&account.forge).ok_or(ForgeError::Unsupported)?;
    let adapter = adapters.for_account(secrets, account)?;
    // Below 15 % only writes and the open PR run: skip the inbox, show the budget.
    if forge == Forge::Bitbucket
        && let Some(b) = adapter.budget().filter(below_reserve)
    {
        tracing::info!(remaining = b.remaining, "bitbucket inbox paused below 15 %");
        ctx.record_budget(b);
        return Ok(None);
    }
    let watched: Vec<(String, String)> = db
        .list_watched_repos(account.id)
        .await
        .map_err(|e| ForgeError::Decode(format!("database: {e}")))?
        .into_iter()
        .filter(|w| w.enabled)
        .map(|w| (w.owner, w.repo))
        .collect();
    let watched_set: HashSet<String> = watched
        .iter()
        .map(|(o, r)| format!("{o}/{r}").to_lowercase())
        .collect();
    let people: Vec<WatchedPersonRef> = db
        .list_enabled_people(account.id)
        .await
        .map_err(|e| ForgeError::Decode(format!("database: {e}")))?
        .into_iter()
        .map(|e| WatchedPersonRef {
            user_id: e.person.user_id,
            person: e
                .person
                .display_name
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| e.person.login.clone()),
            login: e.person.login,
            group: e.group,
        })
        .collect();
    let allowed_reasons: Vec<WatchedReason> = people.iter().map(WatchedPersonRef::reason).collect();
    let total = watched.len();
    let cap_before = adapter
        .budget()
        .map_or(total, |b| prr_bitbucket::repo_cap(b.remaining));
    let db_err = |e: prr_core::db::DbError| ForgeError::Decode(format!("database: {e}"));
    let old = db.list_pr_cache(account.id).await.map_err(db_err)?;
    let cached = cached_paths(&old);
    let known_heads: HashMap<String, String> = cached
        .iter()
        .filter(|(_, c)| c.paths.is_some())
        .map(|(k, c)| (k.clone(), c.head_sha.clone()))
        .collect();
    let known_reviewed_heads: HashMap<String, String> = cached
        .iter()
        .filter_map(|(k, c)| Some((k.clone(), c.reviewed_head.clone()?)))
        .collect();
    let known_review_reads: HashMap<String, String> = cached
        .iter()
        .filter_map(|(k, c)| Some((k.clone(), c.reviewed_read_for.clone()?)))
        .collect();
    let page = adapter
        .list_inbox(InboxQuery {
            watched,
            people,
            viewer_login: Some(account.login.clone()).filter(|l| !l.is_empty()),
            known_heads,
            known_reviewed_heads,
            known_review_reads,
        })
        .await?;
    for w in &page.warnings {
        tracing::warn!("sync warning: {w}");
    }

    let fetched_at = Timestamp::now();
    // For the notification tracker, before `page` is taken apart: watched repos the forge did not
    // fetch completely (Bitbucket cap or failed call, failed GitHub watched search) are no source.
    let not_fetched: HashSet<String> = page
        .failed_watched
        .iter()
        .map(|(o, r)| format!("{o}/{r}").to_lowercase())
        .collect();
    let fetched_repos: HashSet<String> = watched_set.difference(&not_fetched).cloned().collect();
    let unfetched_repos: HashSet<String> =
        watched_set.intersection(&not_fetched).cloned().collect();
    let review_feed_ok = !page.failed_sections.contains(&Section::ReviewRequested);
    let mut prs = page.prs;
    carry_forward(&mut prs, &cached);
    // Bitbucket reports repos it left out (cap, quiet) or that failed; their previous rows stay.
    let (kept_repos, failed_watched) = match forge {
        Forge::Bitbucket => (page.failed_watched.clone(), Vec::new()),
        Forge::Github => (Vec::new(), page.failed_watched.clone()),
    };
    if !page.failed_sections.is_empty() || !kept_repos.is_empty() {
        if !page.failed_sections.is_empty() {
            merge_failed(&old, &mut prs, &page.failed_sections, &failed_watched);
        }
        keep_repo_rows(&old, &mut prs, &kept_repos);
    }
    keep_people_rows(&old, &mut prs, &page.kept_people);
    prune_unwatched(&mut prs, &allowed_reasons);
    // "Bitbucket: 30 of 45 repos per cycle": the cap the adapter planned with.
    let repo_cap = (forge == Forge::Bitbucket && cap_before < total).then(|| RepoCap {
        forge,
        polled: u32::try_from(cap_before).unwrap_or(u32::MAX),
        total: u32::try_from(total).unwrap_or(u32::MAX),
    });
    let mut rows = Vec::with_capacity(prs.len());
    let mut heads = Vec::with_capacity(prs.len());
    for pr in &prs {
        rows.push(cache_row(pr, account.id, fetched_at)?);
        heads.push((pr.pr_key.clone(), pr.head_sha.clone()));
    }
    db.replace_pr_cache(account.id, rows)
        .await
        .map_err(db_err)?;
    // M9: the metrics know every PR the inbox showed, and when it first did. Never fails the sync.
    let seen: Vec<_> = prs
        .iter()
        .map(|pr| prr_core::metrics::MetricPrSeen::from_summary(pr, Some(fetched_at)))
        .collect();
    if let Err(e) = db.upsert_metric_prs_open(seen).await {
        tracing::warn!("metrics: cannot note inbox PRs: {e}");
    }
    // Every inbox row is clustered again (decision 175); a failure here must not fail the sync.
    if let Err(e) = crate::clusters::recompute(db).await {
        tracing::warn!("cluster recompute failed: {e}");
    }

    // A done PR whose head moved is no longer done (spec 5.2).
    for local in db.list_pr_local().await.map_err(db_err)? {
        let Some(done) = &local.done_until_sha else {
            continue;
        };
        // Bitbucket heads come short or full: compare by prefix.
        if heads
            .iter()
            .any(|(k, h)| *k == local.pr_key && !same_sha(h, done))
        {
            db.set_done_until_sha(&local.pr_key, None)
                .await
                .map_err(db_err)?;
        }
    }

    let budget = page.budget.or_else(|| adapter.budget());
    {
        let mut s = ctx.lock();
        if ctx.generation.load(Ordering::SeqCst) != generation {
            return Ok(None);
        }
        s.synced_at = Some(fetched_at);
        s.put_truncated(forge, page.truncated);
        s.put_repo_cap(forge, repo_cap);
        if let Some(b) = &budget {
            s.put_budget(b.clone());
        }
    }
    if let Some(budget) = budget {
        ctx.emit(ServerEvent::Budget { budget });
    }
    ctx.emit(ServerEvent::InboxChanged);
    Ok(Some(Seen {
        prs,
        fetched_repos,
        review_feed_ok,
        unfetched_repos,
    }))
}

/// What a cached row stored for the risk score (decision 141).
struct CachedExtras {
    head_sha: String,
    paths: Option<Vec<String>>,
    first_time_author: Option<bool>,
    lockfile_lines: Option<u32>,
    reviewed_head: Option<String>,
    reviewed_read_for: Option<String>,
}

fn cached_paths(old: &[PrCacheRow]) -> HashMap<String, CachedExtras> {
    old.iter()
        .filter_map(|row| {
            let s: PrSummary = serde_json::from_str(&row.summary_json).ok()?;
            Some((
                s.pr_key,
                CachedExtras {
                    head_sha: s.head_sha,
                    paths: s.paths,
                    first_time_author: s.first_time_author,
                    lockfile_lines: s.lockfile_lines,
                    reviewed_head: s.reviewed_head,
                    reviewed_read_for: s.reviewed_read_for,
                },
            ))
        })
        .collect()
}

/// A row whose head is the cached row's head keeps the stored paths and author flag instead
/// of fetching them again; a changed head starts from what the fetch brought.
fn carry_forward(prs: &mut [PrSummary], cached: &HashMap<String, CachedExtras>) {
    for pr in prs {
        let Some(c) = cached.get(&pr.pr_key) else {
            continue;
        };
        if !same_sha(&c.head_sha, &pr.head_sha) {
            continue;
        }
        // Only what this sync did not fetch: a fetched value is newer than the cached one.
        if pr.paths.is_none() {
            pr.paths.clone_from(&c.paths);
        }
        if pr.lockfile_lines.is_none() {
            pr.lockfile_lines = c.lockfile_lines;
        }
        // The reviewed head (Bitbucket) is carried by the adapter itself, from
        // `InboxQuery::known_reviewed_heads` and `known_review_reads`.
        if pr.first_time_author.is_none() {
            pr.first_time_author = c.first_time_author;
        }
    }
}

/// Repos the forge did not poll this cycle: keep their previous Watched and
/// Review requested rows (Mine comes from the per-workspace call).
fn keep_repo_rows(old: &[PrCacheRow], prs: &mut Vec<PrSummary>, repos: &[(String, String)]) {
    if repos.is_empty() {
        return;
    }
    for row in old {
        let Ok(prev) = serde_json::from_str::<PrSummary>(&row.summary_json) else {
            continue;
        };
        if !repos
            .iter()
            .any(|(o, r)| format!("{o}/{r}").eq_ignore_ascii_case(&prev.repo))
        {
            continue;
        }
        let kept: Vec<Section> = prev
            .sections
            .iter()
            .copied()
            .filter(|s| matches!(s, Section::Watched | Section::ReviewRequested))
            .collect();
        if kept.is_empty() {
            continue;
        }
        if let Some(cur) = prs.iter_mut().find(|p| p.pr_key == prev.pr_key) {
            for s in kept {
                if !cur.sections.contains(&s) {
                    cur.sections.push(s);
                }
            }
            cur.sections.sort_by_key(|s| section_rank(*s));
        } else {
            let mut p = prev;
            p.sections = kept;
            prs.push(p);
        }
    }
}

/// People the forge did not poll this cycle (`kept`): keep the People section and the reasons
/// of their previous rows. A person who left a group or whose group is off is not in `kept`,
/// so those rows go away with the next sync.
fn keep_people_rows(old: &[PrCacheRow], prs: &mut Vec<PrSummary>, kept: &[(String, String)]) {
    if kept.is_empty() {
        return;
    }
    for row in old {
        let Ok(prev) = serde_json::from_str::<PrSummary>(&row.summary_json) else {
            continue;
        };
        if !prev.sections.contains(&Section::WatchedAuthor) {
            continue;
        }
        let reasons: Vec<WatchedReason> = prev
            .watched_by
            .iter()
            .filter(|r| {
                kept.iter().any(|(ws, id)| {
                    *id == r.person_id
                        && prev
                            .repo
                            .split_once('/')
                            .is_some_and(|(o, _)| o.eq_ignore_ascii_case(ws))
                })
            })
            .cloned()
            .collect();
        if reasons.is_empty() {
            continue;
        }
        if let Some(cur) = prs.iter_mut().find(|p| p.pr_key == prev.pr_key) {
            if !cur.sections.contains(&Section::WatchedAuthor) {
                cur.sections.push(Section::WatchedAuthor);
                cur.sections.sort_by_key(|s| section_rank(*s));
            }
            for r in reasons {
                if !cur.watched_by.contains(&r) {
                    cur.watched_by.push(r);
                }
            }
        } else {
            let mut p = prev;
            p.sections = vec![Section::WatchedAuthor];
            p.watched_by = reasons;
            prs.push(p);
        }
    }
}

/// Rows kept from repos or sections skipped this cycle still carry the reasons of people or
/// groups that are no longer watched or enabled. Drop those reasons, then the People section
/// of a row left with none, and the row itself when no section is left.
fn prune_unwatched(prs: &mut Vec<PrSummary>, allowed: &[WatchedReason]) {
    for pr in prs.iter_mut() {
        if pr.watched_by.is_empty() && !pr.sections.contains(&Section::WatchedAuthor) {
            continue;
        }
        pr.watched_by.retain(|r| {
            allowed
                .iter()
                .any(|a| a.group == r.group && a.person_id == r.person_id)
        });
        if pr.watched_by.is_empty() {
            pr.sections.retain(|s| *s != Section::WatchedAuthor);
        }
    }
    prs.retain(|pr| !pr.sections.is_empty());
}

fn section_rank(s: Section) -> u8 {
    match s {
        Section::ReviewRequested => 0,
        Section::ChangesSinceReview => 1,
        Section::Mine => 2,
        Section::Watched => 3,
        Section::WatchedAuthor => 4,
        Section::Done => 5,
        Section::Snoozed => 6,
    }
}

/// Did the search that feeds `section` of a PR in `repo` fail this cycle?
fn section_failed(
    section: Section,
    repo: &str,
    failed_sections: &[Section],
    failed_watched: &[(String, String)],
) -> bool {
    match section {
        Section::Watched => {
            failed_sections.contains(&Section::Watched)
                && failed_watched
                    .iter()
                    .any(|(o, r)| format!("{o}/{r}").eq_ignore_ascii_case(repo))
        }
        s => failed_sections.contains(&s),
    }
}

/// A search that errored returned nothing, so its PRs would vanish from the
/// cache. Keep the previous rows for sections whose search failed: PRs not in
/// `prs` come back with only their failed sections; PRs in `prs` get their
/// failed Mine, ReviewRequested and Watched sections added again.
fn merge_failed(
    old: &[PrCacheRow],
    prs: &mut Vec<PrSummary>,
    failed_sections: &[Section],
    failed_watched: &[(String, String)],
) {
    for row in old {
        let Ok(mut prev) = serde_json::from_str::<PrSummary>(&row.summary_json) else {
            continue;
        };
        let kept: Vec<Section> = prev
            .sections
            .iter()
            .copied()
            .filter(|s| section_failed(*s, &prev.repo, failed_sections, failed_watched))
            .collect();
        if kept.is_empty() {
            continue;
        }
        if let Some(cur) = prs.iter_mut().find(|p| p.pr_key == prev.pr_key) {
            // `my_state` comes from the PR node itself, so it is already right.
            for s in kept {
                if s != Section::ChangesSinceReview && !cur.sections.contains(&s) {
                    cur.sections.push(s);
                }
            }
            cur.sections.sort_by_key(|s| section_rank(*s));
        } else {
            prev.sections = kept;
            prs.push(prev);
        }
    }
}

fn cache_row(pr: &PrSummary, account_id: i64, fetched_at: Timestamp) -> ForgeResult<PrCacheRow> {
    let json = |e: serde_json::Error| ForgeError::Decode(e.to_string());
    // Risk is computed at read time and never stored.
    let stored = PrSummary {
        risk: None,
        ..pr.clone()
    };
    Ok(PrCacheRow {
        pr_key: pr.pr_key.clone(),
        account_id,
        head_sha: pr.head_sha.clone(),
        summary_json: serde_json::to_string(&stored).map_err(json)?,
        sections_json: serde_json::to_string(&pr.sections).map_err(json)?,
        fetched_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use prr_core::model::RateBudget;
    use prr_forge::ForgeAdapter;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn budget(remaining: u32, reset: &str) -> RateBudget {
        RateBudget {
            forge: prr_core::model::Forge::Github,
            remaining,
            limit: 5000,
            reset_at: ts(reset),
            level: RateBudget::level_for(remaining, 5000),
            estimated: false,
        }
    }

    #[test]
    fn review_calls_publish_their_budget() {
        let ctx = SyncCtx::new(Duration::from_secs(60));
        let mut rx = ctx.subscribe();
        ctx.record_budget(budget(4000, "2026-12-08T11:00:00Z"));
        assert_eq!(ctx.status().budget().unwrap().remaining, 4000);
        assert!(matches!(rx.try_recv(), Ok(ServerEvent::Budget { .. })));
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

    fn pr(key: &str, number: u32, repo: &str, sections: Vec<Section>) -> PrSummary {
        let (owner, name) = repo.split_once('/').unwrap();
        let pr_ref = prr_core::model::PrRef {
            forge: prr_core::model::Forge::Github,
            host: "github.com".into(),
            owner: owner.into(),
            repo: name.into(),
            number,
        };
        PrSummary {
            pr_key: key.into(),
            pr_ref,
            id: key.into(),
            url: format!("https://github.com/{repo}/pull/{number}"),
            repo: repo.into(),
            title: "t".into(),
            author: prr_core::model::Author {
                login: "alice".into(),
                avatar_url: None,
                is_bot: false,
                display_name: None,
                id: None,
            },
            state: prr_core::model::PrState::Open,
            draft: false,
            created_at: ts("2026-12-01T10:00:00Z"),
            updated_at: ts("2026-12-02T10:00:00Z"),
            head_sha: "h".into(),
            base_sha: "b".into(),
            additions: 1,
            deletions: 1,
            files_count: 1,
            comments_count: 0,
            ci_state: prr_core::model::CiState::None,
            review_decision: prr_core::model::ReviewDecision::None,
            my_state: prr_core::model::MyState::New,
            labels: vec![],
            sections,
            watched_by: vec![],
            local_tags: vec![],
            done_until_sha: None,
            snoozed_until: None,
            snooze_until_update_at: None,
            risk: None,
            paths: None,
            first_time_author: None,
            external_contributor: false,
            lockfile_lines: None,
            reviewed_head: None,
            reviewed_read_for: None,
            clusters: vec![],
        }
    }

    fn rows(prs: &[PrSummary]) -> Vec<PrCacheRow> {
        prs.iter()
            .map(|p| cache_row(p, 1, ts("2026-12-08T10:00:00Z")).unwrap())
            .collect()
    }

    #[test]
    fn paths_carry_forward_while_the_head_is_unchanged() {
        let mut old = pr("a", 1, "o/r", vec![Section::Mine]);
        old.paths = Some(vec!["src/a.rs".into()]);
        old.first_time_author = Some(true);
        old.lockfile_lines = Some(40);
        old.reviewed_head = Some("abc123".into());
        old.reviewed_read_for = Some("h@2026-12-09T12:00:00Z".into());
        let cached = cached_paths(&rows(&[old]));
        assert_eq!(cached["a"].paths.as_deref().map(<[String]>::len), Some(1));

        // Same head: the stored paths win, the flag fills in when the fetch has none.
        let mut same = vec![pr("a", 1, "o/r", vec![Section::Mine])];
        carry_forward(&mut same, &cached);
        assert_eq!(same[0].paths.as_deref(), Some(&["src/a.rs".to_owned()][..]));
        assert_eq!(same[0].first_time_author, Some(true));
        assert_eq!(same[0].lockfile_lines, Some(40));
        assert_eq!(cached["a"].reviewed_head.as_deref(), Some("abc123"));
        assert_eq!(
            cached["a"].reviewed_read_for.as_deref(),
            Some("h@2026-12-09T12:00:00Z")
        );

        // New head: nothing is copied, the fetched values stay.
        let mut moved = pr("a", 1, "o/r", vec![Section::Mine]);
        moved.head_sha = "zz".into();
        moved.first_time_author = Some(false);
        let mut moved = vec![moved];
        carry_forward(&mut moved, &cached);
        assert!(moved[0].paths.is_none());
        assert!(moved[0].lockfile_lines.is_none());
        assert_eq!(moved[0].first_time_author, Some(false));

        // The cache row keeps both fields and drops the risk.
        let mut p = pr("a", 1, "o/r", vec![]);
        p.paths = Some(vec!["x".into()]);
        let row = cache_row(&p, 1, ts("2026-12-08T10:00:00Z")).unwrap();
        assert!(row.summary_json.contains("\"paths\":[\"x\"]"));
    }

    #[test]
    fn fetched_values_win_over_the_cached_ones() {
        // The old row has paths but no lockfile lines (written before they were fetched).
        let mut old = pr("a", 1, "o/r", vec![Section::Mine]);
        old.paths = Some(vec!["old.rs".into()]);
        let cached = cached_paths(&rows(&[old]));

        // This sync brought lockfile lines (GitHub): the old cached `None` must not erase them.
        let mut fetched = pr("a", 1, "o/r", vec![Section::Mine]);
        fetched.lockfile_lines = Some(7);
        fetched.paths = Some(vec!["new.rs".into()]);
        let mut prs = vec![fetched];
        carry_forward(&mut prs, &cached);
        assert_eq!(prs[0].lockfile_lines, Some(7));
        assert_eq!(prs[0].paths.as_deref(), Some(&["new.rs".to_owned()][..]));

        // Nothing fetched: the cached paths fill in, lockfile lines stay unknown.
        let mut prs = vec![pr("a", 1, "o/r", vec![Section::Mine])];
        carry_forward(&mut prs, &cached);
        assert_eq!(prs[0].paths.as_deref(), Some(&["old.rs".to_owned()][..]));
        assert_eq!(prs[0].lockfile_lines, None);
    }

    #[test]
    fn old_cache_row_with_head_committed_at_still_loads() {
        let p = pr("a", 1, "o/r", vec![Section::Mine]);
        let row = cache_row(&p, 1, ts("2026-12-08T10:00:00Z")).unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&row.summary_json).unwrap();
        v["headCommittedAt"] = serde_json::json!("2026-12-08T09:00:00Z");
        let old = PrCacheRow {
            summary_json: v.to_string(),
            ..row
        };
        let cached = cached_paths(&[old]);
        assert!(cached.contains_key("a"));
        assert_eq!(cached["a"].reviewed_head, None);
    }

    #[test]
    fn people_not_refreshed_keep_their_rows_and_reasons() {
        let why = |id: &str| WatchedReason {
            group: "G".into(),
            person: id.into(),
            person_id: id.into(),
        };
        let mut a = pr("a", 1, "ws/r", vec![Section::WatchedAuthor]);
        a.watched_by = vec![why("U1")];
        let mut b = pr("b", 2, "ws/r", vec![Section::WatchedAuthor]);
        b.watched_by = vec![why("U2")];
        let mut c = pr("c", 3, "other/r", vec![Section::WatchedAuthor]);
        c.watched_by = vec![why("U1")];
        let old = rows(&[a, b, c, pr("d", 4, "ws/r", vec![Section::Mine])]);
        // This cycle brought `b` fresh (as Watched) and nothing else.
        let mut prs = vec![pr("b", 2, "ws/r", vec![Section::Watched])];
        // U1 was not refreshed in `ws`: `a` comes back, `c` (another workspace) does not.
        keep_people_rows(&old, &mut prs, &[("ws".into(), "U1".into())]);
        let keys: Vec<&str> = prs.iter().map(|p| p.pr_key.as_str()).collect();
        assert_eq!(keys, vec!["b", "a"]);
        assert_eq!(prs[1].sections, vec![Section::WatchedAuthor]);
        assert_eq!(prs[1].watched_by, vec![why("U1")]);
        // U2 not refreshed: `b` is already there, it gets People and the reason added.
        keep_people_rows(&old, &mut prs, &[("ws".into(), "U2".into())]);
        assert_eq!(
            prs[0].sections,
            vec![Section::Watched, Section::WatchedAuthor]
        );
        assert_eq!(prs[0].watched_by, vec![why("U2")]);
        // Nothing kept: nothing added.
        let mut none: Vec<PrSummary> = vec![];
        keep_people_rows(&old, &mut none, &[]);
        assert!(none.is_empty());
    }

    #[test]
    fn reasons_of_groups_no_longer_watched_are_dropped_from_kept_rows() {
        let why = |group: &str| WatchedReason {
            group: group.into(),
            person: "P".into(),
            person_id: "U1".into(),
        };
        // `a`: two groups, one switched off. `b`: only the switched-off group, also Watched.
        // `c`: only the switched-off group, People only.
        let mut a = pr(
            "a",
            1,
            "o/r",
            vec![Section::Watched, Section::WatchedAuthor],
        );
        a.watched_by = vec![why("On"), why("Off")];
        let mut b = pr(
            "b",
            2,
            "o/r",
            vec![Section::Watched, Section::WatchedAuthor],
        );
        b.watched_by = vec![why("Off")];
        let mut c = pr("c", 3, "o/r", vec![Section::WatchedAuthor]);
        c.watched_by = vec![why("Off")];
        let mut prs = vec![a, b, c, pr("d", 4, "o/r", vec![Section::Mine])];
        prune_unwatched(&mut prs, &[why("On")]);
        let keys: Vec<&str> = prs.iter().map(|p| p.pr_key.as_str()).collect();
        assert_eq!(keys, vec!["a", "b", "d"]);
        assert_eq!(prs[0].watched_by, vec![why("On")]);
        assert_eq!(
            prs[0].sections,
            vec![Section::Watched, Section::WatchedAuthor]
        );
        assert!(prs[1].watched_by.is_empty());
        assert_eq!(prs[1].sections, vec![Section::Watched]);
    }

    #[test]
    fn failed_sections_keep_previous_rows() {
        let old = rows(&[
            pr("a", 1, "o/r", vec![Section::Mine]),
            pr("b", 2, "o/r", vec![Section::ReviewRequested]),
            pr("c", 3, "o/r", vec![Section::Mine, Section::Watched]),
            pr("d", 4, "o/other", vec![Section::Watched]),
        ]);
        // Mine failed. `c` is still found by the watched search.
        let mut prs = vec![
            pr("b", 2, "o/r", vec![Section::ReviewRequested]),
            pr("c", 3, "o/r", vec![Section::Watched]),
        ];
        merge_failed(&old, &mut prs, &[Section::Mine], &[]);
        let keys: Vec<&str> = prs.iter().map(|p| p.pr_key.as_str()).collect();
        assert_eq!(keys, vec!["b", "c", "a"]);
        assert_eq!(prs[1].sections, vec![Section::Mine, Section::Watched]);
        assert_eq!(prs[2].sections, vec![Section::Mine]);

        // A failed watched chunk only keeps PRs of its own repos.
        let mut prs = vec![];
        merge_failed(
            &old,
            &mut prs,
            &[Section::Watched],
            &[("o".into(), "other".into())],
        );
        assert_eq!(prs.len(), 1);
        assert_eq!(prs[0].pr_key, "d");

        // Nothing failed: nothing is kept.
        let mut prs = vec![];
        merge_failed(&old, &mut prs, &[], &[]);
        assert!(prs.is_empty());
    }

    /// Adapter whose second answer lacks the `authored` search.
    struct Flaky {
        calls: Mutex<u32>,
    }

    #[async_trait::async_trait]
    impl ForgeAdapter for Flaky {
        fn forge(&self) -> prr_core::model::Forge {
            prr_core::model::Forge::Github
        }
        fn caps(&self) -> prr_forge::Caps {
            prr_forge::Caps::default()
        }
        async fn viewer(&self) -> ForgeResult<prr_forge::Viewer> {
            Err(ForgeError::Offline)
        }
        async fn test_token(&self) -> ForgeResult<prr_core::model::TokenTestResult> {
            Err(ForgeError::Offline)
        }
        async fn list_repos(&self) -> ForgeResult<Vec<prr_core::model::RepoGroup>> {
            Ok(vec![])
        }
        async fn list_inbox(&self, _q: InboxQuery) -> ForgeResult<prr_forge::InboxPage> {
            let mut n = self.calls.lock().unwrap();
            *n += 1;
            let first = *n == 1;
            Ok(prr_forge::InboxPage {
                prs: if first {
                    vec![
                        pr("mine", 1, "o/r", vec![Section::Mine]),
                        pr("req", 2, "o/r", vec![Section::ReviewRequested]),
                    ]
                } else {
                    vec![pr("req", 2, "o/r", vec![Section::ReviewRequested])]
                },
                truncated: vec![],
                budget: None,
                warnings: vec![],
                failed_sections: if first { vec![] } else { vec![Section::Mine] },
                failed_watched: vec![],
                kept_people: vec![],
            })
        }
        async fn get_pr(
            &self,
            _pr: &prr_core::model::PrRef,
        ) -> ForgeResult<prr_core::model::PrDetail> {
            Err(ForgeError::Offline)
        }
        async fn list_files(
            &self,
            _pr: &prr_core::model::PrRef,
            _head_sha: &str,
        ) -> ForgeResult<Vec<prr_core::model::FileDiff>> {
            Err(ForgeError::Offline)
        }
        async fn compare(
            &self,
            _pr: &prr_core::model::PrRef,
            _from_sha: &str,
            _to_sha: &str,
        ) -> ForgeResult<(Vec<prr_core::model::FileDiff>, String)> {
            Err(ForgeError::Offline)
        }
        async fn set_viewed(
            &self,
            _pr: &prr_core::model::PrRef,
            _pr_node_id: &str,
            _path: &str,
            _viewed: bool,
        ) -> ForgeResult<prr_core::model::ViewedState> {
            Err(ForgeError::Offline)
        }
        fn budget(&self) -> Option<RateBudget> {
            None
        }
    }

    #[tokio::test]
    async fn second_cycle_with_failed_alias_keeps_its_prs() {
        let db = Db::open_in_memory().await.unwrap();
        let id = db
            .insert_account(prr_core::db::NewAccount {
                forge: "github".into(),
                host: "github.com".into(),
                login: "me".into(),
                user_id: "1".into(),
                token_kind: "classic".into(),
                keychain_ref: "k".into(),
                created_at: ts("2026-12-01T00:00:00Z"),
            })
            .await
            .unwrap();
        let secrets = prr_core::secrets::MemoryStore::new();
        secrets.set("k", "ghp_FAKEtoken").unwrap();
        let adapter: Arc<dyn ForgeAdapter> = Arc::new(Flaky {
            calls: Mutex::new(0),
        });
        let factory: AdapterFactory = Arc::new(move |_, _| Ok(adapter.clone()));
        let adapters = Adapters::new(factory);
        let ctx = SyncCtx::new(Duration::from_secs(60));
        let account = db.list_accounts().await.unwrap().remove(0);
        assert_eq!(account.id, id);
        for _ in 0..2 {
            fetch(&ctx, &db, &secrets, &adapters, &account, 0)
                .await
                .unwrap();
        }
        let mut keys: Vec<String> = db
            .list_pr_cache(id)
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.pr_key)
            .collect();
        keys.sort();
        assert_eq!(keys, vec!["mine", "req"]);
    }

    #[test]
    fn banners_for_errors() {
        let gh = Forge::Github;
        assert_eq!(
            banner_for(&ForgeError::TokenInvalid, gh).unwrap().kind,
            BannerKind::TokenInvalid
        );
        let b = banner_for(
            &ForgeError::SsoRequired {
                url: "https://github.com/orgs/x/sso".into(),
            },
            gh,
        )
        .unwrap();
        assert_eq!(b.kind, BannerKind::SsoRequired);
        assert_eq!(b.url.as_deref(), Some("https://github.com/orgs/x/sso"));
        assert_eq!(
            banner_for(&ForgeError::Offline, gh).unwrap().kind,
            BannerKind::Offline
        );
        assert!(banner_for(&ForgeError::NotFound, gh).is_none());
    }

    #[test]
    fn a_timeout_is_forge_down_not_offline() {
        for forge in [Forge::Github, Forge::Bitbucket] {
            let b = banner_for(&ForgeError::Timeout, forge).unwrap();
            assert_eq!(b.kind, BannerKind::ForgeDown);
        }
    }

    #[test]
    fn a_5xx_is_forge_down_and_other_failures_say_why() {
        let http = |status| ForgeError::Http {
            status,
            message: "boom".into(),
        };
        let down = banner_for(&http(503), Forge::Github).unwrap();
        assert_eq!(down.kind, BannerKind::ForgeDown);
        assert!(down.message.contains("GitHub") && down.message.contains("503"));
        let failed = banner_for(&http(422), Forge::Bitbucket).unwrap();
        assert_eq!(failed.kind, BannerKind::SyncFailed);
        assert!(failed.message.contains("Bitbucket") && failed.message.contains("boom"));
        let decode = banner_for(&ForgeError::Decode("bad json".into()), Forge::Github).unwrap();
        assert_eq!(decode.kind, BannerKind::SyncFailed);
    }

    #[test]
    fn banners_name_the_forge() {
        let bb = Forge::Bitbucket;
        let b = banner_for(&ForgeError::TokenInvalid, bb).unwrap();
        assert_eq!(b.kind, BannerKind::TokenInvalid);
        assert!(b.message.starts_with("Bitbucket token stopped working"));
        assert!(
            banner_for(&ForgeError::Offline, bb)
                .unwrap()
                .message
                .contains("Bitbucket")
        );
        let limited = ForgeError::RateLimited {
            forge: bb,
            reset_at: None,
        };
        assert!(
            banner_for(&limited, bb)
                .unwrap()
                .message
                .starts_with("Bitbucket rate limit")
        );
    }
}
