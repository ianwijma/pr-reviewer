//! Bitbucket sync scheduler against `FakeBitbucket` with a fake clock (M4 step 7).
//! The scheduler takes `now` as a parameter and the Bitbucket client runs on
//! `NoSleepClock`, so nothing here waits.

use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use prr_bitbucket::{BitbucketAdapter, BitbucketClient, NoSleepClock};
use prr_core::db::{Db, NewAccount, NewWatchedRepo, PrLocal};
use prr_core::model::{BannerKind, BudgetLevel, Forge, MyState, RateBudget, Section, ServerEvent};
use prr_core::secrets::{MemoryStore, SecretStore};
use prr_server::factory::{AdapterFactory, Adapters, BitbucketSecret};
use prr_server::inbox::apply_local;
use prr_server::sync::{
    Schedule, SyncCtx, below_reserve, bitbucket_delay, bitbucket_inbox_interval, open_pr_interval,
    run_cycle,
};
use prr_testkit::FakeBitbucket;
use prr_testkit::bitbucket::{EMAIL, INVALID_TOKEN, VALID_TOKEN, VIEWER_ACCOUNT_ID, WORKSPACE};
use tokio::time::Instant;

const BASE: Duration = Duration::from_secs(60);

struct Env {
    /// Keeps the mock server alive.
    _fake: FakeBitbucket,
    db: Db,
    secrets: MemoryStore,
    adapters: Arc<Adapters>,
    ctx: Arc<SyncCtx>,
    account_id: i64,
}

async fn start(token: &str, watched: Vec<(String, String)>) -> Env {
    let fake = FakeBitbucket::start().await;
    let db = Db::open_in_memory().await.unwrap();
    let account_id = db
        .insert_account(NewAccount {
            forge: "bitbucket".into(),
            host: "bitbucket.org".into(),
            login: "prr-tester".into(),
            user_id: VIEWER_ACCOUNT_ID.into(),
            token_kind: "api_token".into(),
            keychain_ref: "bitbucket.org/test".into(),
            created_at: "2026-12-01T00:00:00Z".parse().unwrap(),
        })
        .await
        .unwrap();
    db.replace_watched_repos(
        account_id,
        watched
            .into_iter()
            .map(|(owner, repo)| NewWatchedRepo {
                owner,
                repo,
                enabled: true,
            })
            .collect(),
    )
    .await
    .unwrap();
    let secrets = MemoryStore::new();
    secrets
        .set(
            "bitbucket.org/test",
            &BitbucketSecret {
                email: EMAIL.into(),
                token: token.into(),
            }
            .to_json(),
        )
        .unwrap();
    let base = fake.base_url();
    let factory: AdapterFactory = Arc::new(move |_, raw| {
        let s = BitbucketSecret::parse(raw)?;
        let client = BitbucketClient::with_clock(
            Some(&base),
            s.email,
            s.token,
            Arc::new(NoSleepClock::default()),
        )?;
        Ok(Arc::new(BitbucketAdapter::new(client)) as _)
    });
    Env {
        _fake: fake,
        db,
        secrets,
        adapters: Adapters::new(factory),
        ctx: SyncCtx::new(BASE),
        account_id,
    }
}

impl Env {
    async fn cycle(&self, manual: bool, now: Instant, schedule: &mut Schedule) -> Duration {
        run_cycle(
            &self.ctx,
            &self.db,
            &self.secrets,
            &self.adapters,
            manual,
            now,
            schedule,
        )
        .await
    }
}

fn count_started(rx: &mut tokio::sync::broadcast::Receiver<ServerEvent>) -> usize {
    let mut n = 0;
    while let Ok(ev) = rx.try_recv() {
        if matches!(ev, ServerEvent::SyncStarted) {
            n += 1;
        }
    }
    n
}

fn real_repos() -> Vec<(String, String)> {
    ["api", "web"]
        .into_iter()
        .map(|r| (WORKSPACE.to_owned(), r.to_owned()))
        .collect()
}

#[tokio::test]
async fn polls_every_120s_not_before() {
    let env = start(VALID_TOKEN, real_repos()).await;
    let mut rx = env.ctx.subscribe();
    let mut schedule = Schedule::default();
    let t0 = Instant::now();

    // First cycle polls, then waits the Bitbucket inbox interval.
    let wait = env.cycle(false, t0, &mut schedule).await;
    assert_eq!(wait, Duration::from_secs(120));
    assert_eq!(wait, bitbucket_inbox_interval(BASE));
    assert_eq!(count_started(&mut rx), 1);
    let status = env.ctx.status();
    assert!(status.synced_at.is_some());
    let b = status.budget_of(Forge::Bitbucket).unwrap();
    assert!(b.estimated);
    assert!(
        !env.db
            .list_pr_cache(env.account_id)
            .await
            .unwrap()
            .is_empty()
    );

    // 60 s later nothing is due.
    let wait = env
        .cycle(false, t0 + Duration::from_secs(60), &mut schedule)
        .await;
    assert_eq!(wait, Duration::from_secs(60));
    assert_eq!(count_started(&mut rx), 0);

    // At 120 s it polls again; a manual refresh polls at once.
    env.cycle(false, t0 + Duration::from_secs(120), &mut schedule)
        .await;
    assert_eq!(count_started(&mut rx), 1);
    env.cycle(true, t0 + Duration::from_secs(121), &mut schedule)
        .await;
    assert_eq!(count_started(&mut rx), 1);
}

#[tokio::test]
async fn repo_cap_fills_repo_caps_and_keeps_rows() {
    // 45 watched repos: two exist on the fake, the rest answer 404.
    let mut watched = real_repos();
    watched.extend((0..43).map(|i| (WORKSPACE.to_owned(), format!("ghost-{i}"))));
    let env = start(VALID_TOKEN, watched).await;
    let mut schedule = Schedule::default();
    let t0 = Instant::now();
    env.cycle(true, t0, &mut schedule).await;

    let status = env.ctx.status();
    assert_eq!(status.repo_caps.len(), 1);
    let cap = status.repo_caps[0];
    assert_eq!(
        (cap.forge, cap.polled, cap.total),
        (Forge::Bitbucket, 30, 45)
    );
    let inbox = prr_server::inbox::build(
        &env.db.list_pr_cache(env.account_id).await.unwrap(),
        &[],
        &status,
        Timestamp::now(),
    );
    assert_eq!(inbox.repo_caps, status.repo_caps);
    assert_eq!(inbox.budgets.len(), 1);

    // Rows of repos left out of a later cycle stay in the cache.
    let before = env.db.list_pr_cache(env.account_id).await.unwrap().len();
    assert!(before > 0);
    for i in 1..=3u64 {
        env.cycle(true, t0 + Duration::from_secs(120 * i), &mut schedule)
            .await;
        let now = env.db.list_pr_cache(env.account_id).await.unwrap().len();
        assert_eq!(now, before, "cycle {i} dropped rows of skipped repos");
    }
}

#[tokio::test]
async fn token_401_shows_the_banner_and_pauses() {
    let env = start(INVALID_TOKEN, real_repos()).await;
    let mut schedule = Schedule::default();
    let wait = env.cycle(true, Instant::now(), &mut schedule).await;
    let banner = env.ctx.status().banner.expect("banner");
    assert_eq!(banner.kind, BannerKind::TokenInvalid);
    assert!(
        banner
            .message
            .starts_with("Bitbucket token stopped working")
    );
    // No hammering with a dead token.
    assert!(wait >= Duration::from_secs(60 * 60), "{wait:?}");
}

#[tokio::test]
async fn last_error_is_cleared_when_no_account_remains() {
    let env = start(INVALID_TOKEN, real_repos()).await;
    let mut schedule = Schedule::default();
    env.cycle(true, Instant::now(), &mut schedule).await;
    assert!(env.ctx.status().last_error.is_some());
    // Without a reset (a late write raced in), a cycle with no accounts still clears it.
    assert!(env.db.delete_account(env.account_id).await.unwrap());
    env.cycle(true, Instant::now(), &mut schedule).await;
    assert!(env.ctx.status().last_error.is_none());
}

fn budget(remaining: u32) -> RateBudget {
    RateBudget {
        forge: Forge::Bitbucket,
        remaining,
        limit: 900,
        reset_at: "2026-12-09T13:00:00Z".parse().unwrap(),
        level: RateBudget::level_for(remaining, 900),
        estimated: true,
    }
}

#[test]
fn inbox_pauses_below_15_percent() {
    let iv = bitbucket_inbox_interval(BASE);
    assert_eq!(open_pr_interval(BASE), Duration::from_secs(30));
    assert!(!below_reserve(&budget(135)));
    assert!(below_reserve(&budget(134)));
    assert_eq!(bitbucket_delay(Some(&budget(900)), iv), iv);
    assert_eq!(bitbucket_delay(Some(&budget(400)), iv), iv * 2);
    assert_eq!(budget(400).level, BudgetLevel::Amber);
    // 134 of 900: one token short of the reserve, refill is 0.25 per second.
    assert_eq!(bitbucket_delay(Some(&budget(134)), iv), iv);
    // Empty bucket: 135 tokens at 0.25 per second = 9 minutes.
    assert_eq!(
        bitbucket_delay(Some(&budget(0)), iv),
        Duration::from_secs(540)
    );
    assert_eq!(bitbucket_delay(None, iv), iv);
}

#[test]
fn changes_since_review_compares_short_and_full_heads() {
    use prr_core::model::{Author, CiState, PrRef, PrState, PrSummary, ReviewDecision};
    let full = "0123456789abcdef0123456789abcdef01234567";
    let r = PrRef {
        forge: Forge::Bitbucket,
        host: "bitbucket.org".into(),
        owner: WORKSPACE.into(),
        repo: "api".into(),
        number: 1,
    };
    let ts: Timestamp = "2026-12-08T10:00:00Z".parse().unwrap();
    let pr = |head: &str| PrSummary {
        pr_key: r.pr_key(),
        pr_ref: r.clone(),
        id: "1".into(),
        url: String::new(),
        repo: format!("{WORKSPACE}/api"),
        title: "t".into(),
        author: Author {
            login: "a".into(),
            is_bot: false,
            avatar_url: None,
            display_name: None,
            id: None,
        },
        state: PrState::Open,
        draft: false,
        created_at: ts,
        updated_at: ts,
        head_sha: head.into(),
        base_sha: "b".into(),
        additions: 0,
        deletions: 0,
        files_count: 0,
        comments_count: 0,
        ci_state: CiState::None,
        review_decision: ReviewDecision::None,
        my_state: MyState::New,
        labels: vec![],
        sections: vec![Section::Watched],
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
    };
    let local = |sha: &str| PrLocal {
        pr_key: r.pr_key(),
        last_reviewed_head_sha: Some(sha.into()),
        ..PrLocal::default()
    };
    let now: Timestamp = "2026-12-09T10:00:00Z".parse().unwrap();

    // Inbox head is short, local one is full: same commit, nothing changed.
    let out = apply_local(pr(&full[..12]), Some(&local(full)), now);
    assert!(!out.sections.contains(&Section::ChangesSinceReview));
    assert_eq!(out.my_state, MyState::Reviewed);

    // A different head moves the PR into Changes since my review.
    let out = apply_local(pr("fedcba987654"), Some(&local(full)), now);
    assert!(out.sections.contains(&Section::ChangesSinceReview));
    assert_eq!(out.my_state, MyState::ChangedSinceReview);

    // Never reviewed locally: untouched.
    let out = apply_local(pr(&full[..12]), None, now);
    assert_eq!(out.sections, vec![Section::Watched]);
}
