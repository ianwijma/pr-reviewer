//! Sync scheduler: polls the forge inbox, fills `pr_cache`, publishes events.
//!
//! One tokio task. It runs a cycle at start, then after every delay, and
//! at once when [`SyncCtx::trigger`] is called. The delay is the poll interval,
//! doubled while the budget is amber, and "until reset" while it is red.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use prr_core::db::{Db, PrCacheRow};
use prr_core::model::{
    BannerKind, BudgetLevel, Forge, PrSummary, RateBudget, Section, ServerEvent,
};
use prr_core::secrets::SecretStore;
use prr_forge::{ForgeError, ForgeResult, InboxQuery, forge_name};
use tokio::sync::{Notify, broadcast};
use tokio::task::JoinHandle;

use crate::factory::{Adapters, parse_forge};

// The CLI builds GitHub adapters through these.
pub use crate::factory::{AdapterFactory, github_api_url_from_env, github_factory};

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
    /// Latest budget of each connected forge (decision 100: one chip per forge).
    pub budgets: Vec<RateBudget>,
    pub truncated: Vec<String>,
    /// Truncated searches per forge; `truncated` is their union.
    truncated_by: Vec<(Forge, Vec<String>)>,
    pub banner: Option<BannerState>,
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
    Some(BannerState { kind, message, url })
}

/// One cycle. Returns how long to wait before the next one.
async fn run_cycle(
    ctx: &SyncCtx,
    db: &Db,
    secrets: &dyn SecretStore,
    adapters: &Adapters,
    manual: bool,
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
    if accounts.is_empty() {
        return interval;
    }

    ctx.emit(ServerEvent::SyncStarted);
    let mut delay: Option<Duration> = None;
    let mut banner: Option<BannerState> = None;
    let mut failed = false;
    for (forge, account) in &accounts {
        let result = fetch(ctx, db, secrets, adapters, account, generation).await;
        if ctx.generation.load(Ordering::SeqCst) != generation {
            // An account was removed or replaced mid-cycle: drop the outcome.
            // The reset's own trigger (or the next tick) starts a fresh cycle.
            tracing::info!(manual, "sync outcome dropped, account changed");
            return interval;
        }
        let d = match result {
            Ok(()) => {
                tracing::info!(manual, forge = %forge, "sync done");
                let status = ctx.status();
                next_delay(status.budget_of(*forge), interval, Timestamp::now())
            }
            Err(e) => {
                tracing::warn!(manual, forge = %forge, "sync failed: {e}");
                failed = true;
                ctx.emit(ServerEvent::SyncError {
                    message: e.to_string(),
                });
                if banner.is_none() {
                    banner = banner_for(&e, *forge);
                }
                error_delay(ctx, &e, *forge, interval)
            }
        };
        delay = Some(delay.map_or(d, |p| p.min(d)));
    }
    if !failed {
        ctx.clear_banner();
        ctx.emit(ServerEvent::SyncDone);
    } else if let Some(b) = banner {
        ctx.set_banner(b);
    }
    delay.unwrap_or(interval)
}

/// How long to wait after a failed cycle of `forge`.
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
        _ => next_delay(ctx.status().budget_of(forge), interval, now),
    }
}

async fn fetch(
    ctx: &SyncCtx,
    db: &Db,
    secrets: &dyn SecretStore,
    adapters: &Adapters,
    account: &prr_core::db::Account,
    generation: u64,
) -> ForgeResult<()> {
    let forge = parse_forge(&account.forge).ok_or(ForgeError::Unsupported)?;
    let adapter = adapters.for_account(secrets, account)?;
    let watched = db
        .list_watched_repos(account.id)
        .await
        .map_err(|e| ForgeError::Decode(format!("database: {e}")))?
        .into_iter()
        .filter(|w| w.enabled)
        .map(|w| (w.owner, w.repo))
        .collect();
    let page = adapter
        .list_inbox(InboxQuery {
            watched,
            viewer_login: Some(account.login.clone()).filter(|l| !l.is_empty()),
        })
        .await?;
    for w in &page.warnings {
        tracing::warn!("sync warning: {w}");
    }

    let fetched_at = Timestamp::now();
    let db_err = |e: prr_core::db::DbError| ForgeError::Decode(format!("database: {e}"));
    let mut prs = page.prs;
    if !page.failed_sections.is_empty() {
        let old = db.list_pr_cache(account.id).await.map_err(db_err)?;
        merge_failed(&old, &mut prs, &page.failed_sections, &page.failed_watched);
    }
    let mut rows = Vec::with_capacity(prs.len());
    let mut heads = Vec::with_capacity(prs.len());
    for pr in &prs {
        rows.push(cache_row(pr, account.id, fetched_at)?);
        heads.push((pr.pr_key.clone(), pr.head_sha.clone()));
    }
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
        if ctx.generation.load(Ordering::SeqCst) != generation {
            return Ok(());
        }
        s.synced_at = Some(fetched_at);
        s.put_truncated(forge, page.truncated);
        if let Some(b) = &budget {
            s.put_budget(b.clone());
        }
    }
    if let Some(budget) = budget {
        ctx.emit(ServerEvent::Budget { budget });
    }
    ctx.emit(ServerEvent::InboxChanged);
    Ok(())
}

fn section_rank(s: Section) -> u8 {
    match s {
        Section::ReviewRequested => 0,
        Section::ChangesSinceReview => 1,
        Section::Mine => 2,
        Section::Watched => 3,
        Section::Done => 4,
        Section::Snoozed => 5,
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
            local_tags: vec![],
            done_until_sha: None,
            snoozed_until: None,
            snooze_until_update_at: None,
        }
    }

    fn rows(prs: &[PrSummary]) -> Vec<PrCacheRow> {
        prs.iter()
            .map(|p| cache_row(p, 1, ts("2026-12-08T10:00:00Z")).unwrap())
            .collect()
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
