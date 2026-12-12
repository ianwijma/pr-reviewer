//! M9 background work (spec 4.2 and 4.4), run from the sync loop: the merge watch for PRs I
//! approved, the follow-up scan for those that merged, and the daily AI prune. Local only
//! (decision 21); the forge calls are plain reads under the adapter's own rate rules.

use std::collections::HashSet;

use jiff::{SignedDuration, Timestamp};
use prr_core::db::Db;
use prr_core::metrics::{
    FollowupRow, OriginalPr, OtherPr, PrRow, classify_followup, followup_expired, in_window,
    window_end,
};
use prr_core::model::{Forge, PrRef, PrState};
use prr_core::secrets::SecretStore;
use prr_forge::{ForgeAdapter, ForgeError};

use crate::factory::{Adapters, parse_forge};
use crate::sync::below_reserve;

/// Most forge calls per forge in one tick, so a long backlog spreads over several ticks.
const MAX_CALLS: usize = 10;

/// `PrRef` of a stored PR: `repo` is `host/owner/repo`.
fn pr_ref(pr: &PrRow, forge: Forge) -> Option<PrRef> {
    let mut parts = pr.repo.splitn(3, '/');
    let (host, owner, repo) = (parts.next()?, parts.next()?, parts.next()?);
    Some(PrRef {
        forge,
        host: host.to_owned(),
        owner: owner.to_owned(),
        repo: repo.to_owned(),
        number: u32::try_from(pr.number).ok()?,
    })
}

/// A limit or a bad token: stop for this tick, the next one tries again.
fn stops_tick(e: &ForgeError) -> bool {
    matches!(
        e,
        ForgeError::RateLimited { .. }
            | ForgeError::SecondaryLimit { .. }
            | ForgeError::TokenInvalid
            | ForgeError::Offline
            | ForgeError::Timeout
    )
}

/// Bitbucket below 15 % of its budget keeps to writes and the open PR (plan 4.5). Checked
/// before every forge call, not once per tick.
fn reserve_low(adapter: &dyn ForgeAdapter, forge: Forge) -> bool {
    forge == Forge::Bitbucket && adapter.budget().is_some_and(|b| below_reserve(&b))
}

/// One pass of the merge watch and the follow-up scan. Both are throttled per PR in the
/// database (at most hourly), so calling this on every sync loop is cheap.
pub async fn tick(db: &Db, secrets: &dyn SecretStore, adapters: &Adapters, now: Timestamp) {
    let accounts = match db.list_accounts().await {
        Ok(a) => a,
        Err(e) => {
            tracing::warn!("metrics watch: cannot read accounts: {e}");
            return;
        }
    };
    for account in &accounts {
        let Some(forge) = parse_forge(&account.forge) else {
            continue;
        };
        let Ok(adapter) = adapters.for_account(secrets, account) else {
            continue;
        };
        if reserve_low(adapter.as_ref(), forge) {
            continue;
        }
        let open: HashSet<String> = match db.list_pr_cache(account.id).await {
            Ok(rows) => rows.into_iter().map(|r| r.pr_key).collect(),
            Err(e) => {
                tracing::warn!("metrics watch: cannot read the inbox cache: {e}");
                continue;
            }
        };
        if let Err(e) = merge_watch(db, adapter.as_ref(), forge, &open, now).await {
            tracing::warn!("metrics watch: {e}");
        }
        if let Err(e) = followup_scan(db, adapter.as_ref(), forge, now).await {
            tracing::warn!("metrics follow-up scan: {e}");
        }
    }
}

/// PRs I approved that left the open inbox: ask the forge how they ended.
pub async fn merge_watch(
    db: &Db,
    adapter: &dyn ForgeAdapter,
    forge: Forge,
    open: &HashSet<String>,
    now: Timestamp,
) -> Result<(), prr_core::db::DbError> {
    let due = db.list_merge_watch(now).await?;
    let mut calls = 0;
    for pr in due
        .iter()
        .filter(|p| p.forge == forge_str(forge) && !open.contains(&p.pr_key))
    {
        let Some(pr_ref) = pr_ref(pr, forge) else {
            continue;
        };
        if calls >= MAX_CALLS || reserve_low(adapter, forge) {
            break;
        }
        calls += 1;
        match adapter.pr_outcome(&pr_ref).await {
            Ok(o) => match o.state {
                PrState::Merged => {
                    db.set_metric_outcome(&pr.pr_key, Some(o.at.unwrap_or(now)), None, now)
                        .await?;
                }
                PrState::Closed => {
                    db.set_metric_outcome(&pr.pr_key, None, Some(o.at.unwrap_or(now)), now)
                        .await?;
                }
                PrState::Open => db.set_metric_outcome(&pr.pr_key, None, None, now).await?,
            },
            Err(e) if stops_tick(&e) => break,
            // Gone for good: give up on this PR. `closed_at` takes it out of the watch and
            // lets the prune remove it later.
            Err(ForgeError::NotFound) => {
                tracing::info!(pr = %pr.pr_key, "merge watch: not found, giving up");
                db.set_metric_outcome(&pr.pr_key, None, Some(now), now)
                    .await?;
            }
            // No access: ask again in a day instead of every hour.
            Err(e @ (ForgeError::TokenPermission { .. } | ForgeError::SsoRequired { .. })) => {
                tracing::info!(pr = %pr.pr_key, "merge watch: {e}, backing off");
                db.set_metric_outcome(&pr.pr_key, None, None, now + NO_ACCESS_BACKOFF)
                    .await?;
            }
            Err(e) => {
                tracing::info!(pr = %pr.pr_key, "merge watch: {e}");
                db.set_metric_outcome(&pr.pr_key, None, None, now).await?;
            }
        }
    }
    Ok(())
}

/// Extra wait after a no-access answer. The hourly throttle already adds one hour, so the
/// stored check time is set this far ahead: 23 h + 1 h = a day.
const NO_ACCESS_BACKOFF: SignedDuration = SignedDuration::from_hours(23);

fn forge_str(f: Forge) -> &'static str {
    match f {
        Forge::Github => "github",
        Forge::Bitbucket => "bitbucket",
    }
}

/// Merged PRs I approved, inside the 14-day window (plus one final scan after it): list the
/// repo's PRs created since the merge and keep reverts and fix-ups of mine.
pub async fn followup_scan(
    db: &Db,
    adapter: &dyn ForgeAdapter,
    forge: Forge,
    now: Timestamp,
) -> Result<(), prr_core::db::DbError> {
    let due = db.list_followup_scan(now).await?;
    let mut calls = 0;
    for pr in due.iter().filter(|p| p.forge == forge_str(forge)) {
        let (Some(pr_ref), Some(merged_at)) = (pr_ref(pr, forge), pr.merged_at) else {
            continue;
        };
        // An old backfilled approval: its window is long over, no forge call for it.
        if followup_expired(merged_at, pr.followup_checked_at, now) {
            db.finish_followup_scan(&pr.pr_key, Vec::new(), window_end(merged_at))
                .await?;
            continue;
        }
        if calls >= MAX_CALLS || reserve_low(adapter, forge) {
            break;
        }
        calls += 1;
        let original = OriginalPr {
            number: pr_ref.number,
            title: &pr.title,
            url: pr.url.as_deref(),
        };
        match adapter
            .list_prs_created_since(
                &pr_ref.owner,
                &pr_ref.repo,
                merged_at,
                window_end(merged_at),
            )
            .await
        {
            Ok(list) => {
                let found: Vec<FollowupRow> = list
                    .iter()
                    .filter(|o| o.number != pr_ref.number && in_window(merged_at, o.created_at))
                    .filter_map(|o| {
                        let kind = classify_followup(
                            original,
                            OtherPr {
                                title: &o.title,
                                body: &o.body,
                            },
                        )?;
                        Some(FollowupRow {
                            pr_key: pr.pr_key.clone(),
                            kind,
                            other_pr_key: format!(
                                "{}:{}/{}/{}#{}",
                                forge_str(forge),
                                pr_ref.host,
                                pr_ref.owner,
                                pr_ref.repo,
                                o.number
                            ),
                            other_title: o.title.clone(),
                            other_url: Some(o.url.clone()).filter(|u| !u.is_empty()),
                            other_created_at: o.created_at,
                        })
                    })
                    .collect();
                db.finish_followup_scan(&pr.pr_key, found, now).await?;
            }
            Err(e) if stops_tick(&e) => break,
            Err(e) => {
                tracing::info!(pr = %pr.pr_key, "follow-up scan: {e}");
                db.finish_followup_scan(&pr.pr_key, Vec::new(), now).await?;
            }
        }
    }
    Ok(())
}

/// Daily prune of old AI data (decision 128).
pub async fn prune(db: &Db) {
    match db.prune_ai_data(Timestamp::now()).await {
        Ok(c) if c.runs + c.findings + c.messages > 0 => {
            tracing::info!(
                runs = c.runs,
                findings = c.findings,
                messages = c.messages,
                "pruned old AI data"
            );
        }
        Ok(_) => {}
        Err(e) => tracing::warn!("AI prune failed: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use prr_core::model::RateBudget;
    use prr_forge::{ForgeResult, PrOutcome, RepoPrBrief};

    use super::*;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    struct Stub {
        outcome: Mutex<Option<PrOutcome>>,
        /// `pr_outcome` fails with this error first: `not_found` or `no_access`.
        fail: Mutex<Option<&'static str>>,
        listed: Mutex<Vec<RepoPrBrief>>,
        calls: Mutex<u32>,
        range: Mutex<Option<(Timestamp, Timestamp)>>,
    }

    #[async_trait::async_trait]
    impl ForgeAdapter for Stub {
        fn forge(&self) -> Forge {
            Forge::Github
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
        async fn list_inbox(&self, _q: prr_forge::InboxQuery) -> ForgeResult<prr_forge::InboxPage> {
            Err(ForgeError::Offline)
        }
        async fn get_pr(&self, _pr: &PrRef) -> ForgeResult<prr_core::model::PrDetail> {
            Err(ForgeError::Offline)
        }
        async fn list_files(
            &self,
            _pr: &PrRef,
            _head_sha: &str,
        ) -> ForgeResult<Vec<prr_core::model::FileDiff>> {
            Err(ForgeError::Offline)
        }
        async fn compare(
            &self,
            _pr: &PrRef,
            _from_sha: &str,
            _to_sha: &str,
        ) -> ForgeResult<(Vec<prr_core::model::FileDiff>, String)> {
            Err(ForgeError::Offline)
        }
        async fn set_viewed(
            &self,
            _pr: &PrRef,
            _pr_node_id: &str,
            _path: &str,
            _viewed: bool,
        ) -> ForgeResult<prr_core::model::ViewedState> {
            Err(ForgeError::Offline)
        }
        fn budget(&self) -> Option<RateBudget> {
            None
        }
        async fn pr_outcome(&self, _pr: &PrRef) -> ForgeResult<PrOutcome> {
            *self.calls.lock().unwrap() += 1;
            match *self.fail.lock().unwrap() {
                Some("not_found") => return Err(ForgeError::NotFound),
                Some(_) => {
                    return Err(ForgeError::TokenPermission {
                        message: "no access".into(),
                    });
                }
                None => {}
            }
            self.outcome.lock().unwrap().ok_or(ForgeError::Unsupported)
        }
        async fn list_prs_created_since(
            &self,
            _owner: &str,
            _repo: &str,
            since: Timestamp,
            until: Timestamp,
        ) -> ForgeResult<Vec<RepoPrBrief>> {
            *self.calls.lock().unwrap() += 1;
            *self.range.lock().unwrap() = Some((since, until));
            Ok(self.listed.lock().unwrap().clone())
        }
    }

    fn stub() -> Stub {
        Stub {
            outcome: Mutex::new(None),
            fail: Mutex::new(None),
            listed: Mutex::new(vec![]),
            calls: Mutex::new(0),
            range: Mutex::new(None),
        }
    }

    const KEY: &str = "github:github.com/o/r#7";

    async fn approved_pr() -> Db {
        let db = Db::open_in_memory().await.unwrap();
        db.upsert_metric_prs(vec![prr_core::metrics::MetricPrSeen {
            pr_key: KEY.into(),
            forge: "github".into(),
            repo: "github.com/o/r".into(),
            number: 7,
            title: "Add retries".into(),
            url: Some("https://github.com/o/r/pull/7".into()),
            files_total: None,
            lines_changed: None,
            first_seen_at: None,
        }])
        .await
        .unwrap();
        db.insert_audit(prr_core::write::NewAuditEntry {
            at: ts("2026-12-10T10:00:00Z"),
            forge: "github".into(),
            pr_key: Some(KEY.into()),
            repo: Some("o/r".into()),
            number: Some(7),
            action: prr_core::write::AuditAction::ReviewApprove,
            summary: String::new(),
            bulk_id: None,
            result: prr_core::write::AuditResult::Ok,
            detail: None,
            url: None,
        })
        .await
        .unwrap();
        db
    }

    #[tokio::test]
    async fn merge_watch_skips_open_inbox_prs_and_records_the_merge() {
        let db = approved_pr().await;
        let now = ts("2026-12-12T12:00:00Z");
        let stub = stub();
        *stub.outcome.lock().unwrap() = Some(PrOutcome {
            state: PrState::Merged,
            at: Some(ts("2026-12-11T09:00:00Z")),
        });
        // Still in the open inbox: no call.
        let open: HashSet<String> = [KEY.to_owned()].into();
        merge_watch(&db, &stub, Forge::Github, &open, now)
            .await
            .unwrap();
        assert_eq!(*stub.calls.lock().unwrap(), 0);
        merge_watch(&db, &stub, Forge::Github, &HashSet::new(), now)
            .await
            .unwrap();
        assert_eq!(*stub.calls.lock().unwrap(), 1);
        let pr = db.get_metric_pr(KEY).await.unwrap().unwrap();
        assert_eq!(pr.merged_at, Some(ts("2026-12-11T09:00:00Z")));
        // Merged: not watched again.
        merge_watch(&db, &stub, Forge::Github, &HashSet::new(), now)
            .await
            .unwrap();
        assert_eq!(*stub.calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn merge_watch_checks_still_open_prs_at_most_hourly() {
        let db = approved_pr().await;
        let stub = stub();
        *stub.outcome.lock().unwrap() = Some(PrOutcome {
            state: PrState::Open,
            at: None,
        });
        let none = HashSet::new();
        let t0 = ts("2026-12-12T12:00:00Z");
        merge_watch(&db, &stub, Forge::Github, &none, t0)
            .await
            .unwrap();
        merge_watch(&db, &stub, Forge::Github, &none, ts("2026-12-12T12:30:00Z"))
            .await
            .unwrap();
        assert_eq!(*stub.calls.lock().unwrap(), 1);
        merge_watch(&db, &stub, Forge::Github, &none, ts("2026-12-12T13:00:00Z"))
            .await
            .unwrap();
        assert_eq!(*stub.calls.lock().unwrap(), 2);
        // A closed PR sets closed_at.
        *stub.outcome.lock().unwrap() = Some(PrOutcome {
            state: PrState::Closed,
            at: Some(ts("2026-12-12T13:30:00Z")),
        });
        merge_watch(&db, &stub, Forge::Github, &none, ts("2026-12-12T14:30:00Z"))
            .await
            .unwrap();
        let pr = db.get_metric_pr(KEY).await.unwrap().unwrap();
        assert_eq!(pr.closed_at, Some(ts("2026-12-12T13:30:00Z")));
        assert_eq!(pr.merged_at, None);
    }

    #[tokio::test]
    async fn merge_watch_gives_up_on_not_found_and_backs_off_on_no_access() {
        let none = HashSet::new();
        let t0 = ts("2026-12-12T12:00:00Z");
        // Not found: one call, then the PR is out of the watch.
        let db = approved_pr().await;
        let stub = stub();
        *stub.fail.lock().unwrap() = Some("not_found");
        merge_watch(&db, &stub, Forge::Github, &none, t0)
            .await
            .unwrap();
        let pr = db.get_metric_pr(KEY).await.unwrap().unwrap();
        assert_eq!(pr.closed_at, Some(t0));
        merge_watch(&db, &stub, Forge::Github, &none, ts("2026-12-12T20:00:00Z"))
            .await
            .unwrap();
        assert_eq!(*stub.calls.lock().unwrap(), 1);
        // No access: not asked again for a day, then asked once more.
        let db = approved_pr().await;
        let stub = self::stub();
        *stub.fail.lock().unwrap() = Some("no_access");
        merge_watch(&db, &stub, Forge::Github, &none, t0)
            .await
            .unwrap();
        merge_watch(&db, &stub, Forge::Github, &none, ts("2026-12-13T08:00:00Z"))
            .await
            .unwrap();
        assert_eq!(*stub.calls.lock().unwrap(), 1);
        assert_eq!(
            db.get_metric_pr(KEY).await.unwrap().unwrap().closed_at,
            None
        );
        merge_watch(&db, &stub, Forge::Github, &none, ts("2026-12-13T12:00:00Z"))
            .await
            .unwrap();
        assert_eq!(*stub.calls.lock().unwrap(), 2);
    }

    fn brief(number: u32, title: &str, created: &str) -> RepoPrBrief {
        RepoPrBrief {
            number,
            title: title.into(),
            body: String::new(),
            url: format!("https://github.com/o/r/pull/{number}"),
            created_at: ts(created),
        }
    }

    #[tokio::test]
    async fn followup_scan_keeps_reverts_and_fixups_inside_the_window() {
        let db = approved_pr().await;
        db.set_metric_outcome(
            KEY,
            Some(ts("2026-12-11T09:00:00Z")),
            None,
            ts("2026-12-11T09:00:00Z"),
        )
        .await
        .unwrap();
        let stub = stub();
        *stub.listed.lock().unwrap() = vec![
            brief(30, "Revert \"Add retries\"", "2026-12-12T08:00:00Z"),
            brief(29, "Fix retry delay (#7)", "2026-12-12T07:00:00Z"),
            brief(28, "Fix typo", "2026-12-12T06:00:00Z"),
            // Created before the merge: out of the window.
            brief(20, "Fix #7 early", "2026-12-10T06:00:00Z"),
            // The PR itself.
            brief(7, "Fix #7", "2026-12-11T09:00:00Z"),
        ];
        let now = ts("2026-12-12T12:00:00Z");
        followup_scan(&db, &stub, Forge::Github, now).await.unwrap();
        let input = db.metrics_input(ts("2026-12-01T00:00:00Z")).await.unwrap();
        let mut kinds: Vec<_> = input
            .followups
            .iter()
            .map(|f| (f.other_pr_key.clone(), f.kind))
            .collect();
        kinds.sort_by_key(|k| k.0.clone());
        assert_eq!(
            kinds,
            [
                (
                    "github:github.com/o/r#29".to_owned(),
                    prr_core::metrics::FollowupKind::Fixup
                ),
                (
                    "github:github.com/o/r#30".to_owned(),
                    prr_core::metrics::FollowupKind::Revert
                ),
            ]
        );
        // Hourly: a second pass right after does not call the forge.
        followup_scan(&db, &stub, Forge::Github, now).await.unwrap();
        assert_eq!(*stub.calls.lock().unwrap(), 1);
        // The listing is bounded to the 14-day window.
        assert_eq!(
            *stub.range.lock().unwrap(),
            Some((ts("2026-12-11T09:00:00Z"), ts("2026-12-25T09:00:00Z")))
        );
    }

    #[tokio::test]
    async fn followup_scan_skips_windows_that_ended_long_ago() {
        let db = approved_pr().await;
        // A backfilled approval merged in November: the window closed on 11-15.
        db.set_metric_outcome(
            KEY,
            Some(ts("2026-11-01T09:00:00Z")),
            None,
            ts("2026-11-01T09:00:00Z"),
        )
        .await
        .unwrap();
        let stub = stub();
        followup_scan(&db, &stub, Forge::Github, ts("2026-12-12T12:00:00Z"))
            .await
            .unwrap();
        assert_eq!(*stub.calls.lock().unwrap(), 0);
        let pr = db.get_metric_pr(KEY).await.unwrap().unwrap();
        assert_eq!(pr.followup_checked_at, Some(ts("2026-11-15T09:00:00Z")));
        // Not due again.
        followup_scan(&db, &stub, Forge::Github, ts("2026-12-13T12:00:00Z"))
            .await
            .unwrap();
        assert_eq!(*stub.calls.lock().unwrap(), 0);
    }
}
