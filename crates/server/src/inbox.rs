//! Inbox response: cached PRs merged with local done/snooze state (spec 5.2).

use std::cmp::Ordering;
use std::collections::HashMap;

use jiff::Timestamp;
use prr_bitbucket::{apply_last_reviewed, same_sha};
use prr_core::db::{PrCacheRow, PrLocal};
use prr_core::model::{ClusterBadge, Forge, InboxResponse, PrSummary, Section};
use prr_core::risk::{self, RiskInput};
use prr_core::settings::RiskSettings;

use crate::sync::SyncStatus;

const ALL_SECTIONS: [Section; 7] = [
    Section::ReviewRequested,
    Section::ChangesSinceReview,
    Section::Mine,
    Section::Watched,
    Section::WatchedAuthor,
    Section::Done,
    Section::Snoozed,
];

/// Done while the head is still the one it was marked done at.
fn is_done(local: &PrLocal, head_sha: &str) -> bool {
    // Bitbucket heads come short or full: compare by prefix.
    local
        .done_until_sha
        .as_deref()
        .is_some_and(|d| same_sha(d, head_sha))
}

/// Snoozed until a time, or until the PR is updated past the stored `updatedAt`.
fn is_snoozed(local: &PrLocal, updated_at: Timestamp, now: Timestamp) -> bool {
    local.snoozed_until.is_some_and(|t| now < t)
        || local
            .snooze_until_update_at
            .is_some_and(|u| updated_at <= u)
}

/// Sections and local fields of one PR after applying its local state.
/// Done wins over snoozed; both hide the PR from every other section.
pub fn apply_local(mut pr: PrSummary, local: Option<&PrLocal>, now: Timestamp) -> PrSummary {
    pr.done_until_sha = None;
    pr.snoozed_until = None;
    pr.snooze_until_update_at = None;
    let Some(local) = local else {
        return pr;
    };
    // Bitbucket has no reviewed-by search: "Changes since my review" compares the
    // head with the local `last_reviewed_head_sha` (spec 5.4).
    if pr.pr_ref.forge == Forge::Bitbucket {
        apply_last_reviewed(&mut pr, local.last_reviewed_head_sha.as_deref());
    }
    if is_done(local, &pr.head_sha) {
        pr.done_until_sha.clone_from(&local.done_until_sha);
        pr.sections = vec![Section::Done];
    } else if is_snoozed(local, pr.updated_at, now) {
        pr.snoozed_until = local.snoozed_until.filter(|t| now < *t);
        pr.snooze_until_update_at = local.snooze_until_update_at.filter(|u| pr.updated_at <= *u);
        pr.sections = vec![Section::Snoozed];
    }
    pr
}

/// Changed paths of a PR at a head, when known: `(pr_key, head_sha)`.
pub type PathsFn<'a> = &'a dyn Fn(&str, &str) -> Option<Vec<String>>;

/// Risk order: score high first, then older first (waiting longest), then newest activity.
pub fn risk_order(a: &PrSummary, b: &PrSummary) -> Ordering {
    let score = |p: &PrSummary| p.risk.as_ref().map_or(0, |r| r.score);
    score(b)
        .cmp(&score(a))
        .then_with(|| a.created_at.cmp(&b.created_at))
        .then_with(|| b.updated_at.cmp(&a.updated_at))
        .then_with(|| a.pr_key.cmp(&b.pr_key))
}

/// Risk first (see [`risk_order`]); no changed paths known.
pub fn build(
    rows: &[PrCacheRow],
    locals: &[PrLocal],
    status: &SyncStatus,
    now: Timestamp,
) -> InboxResponse {
    build_with_paths(
        rows,
        locals,
        status,
        now,
        &|_, _| None,
        &RiskSettings::default(),
    )
}

/// Like [`build`], with the changed paths of the PRs whose file list is cached in memory and
/// the per-repo sensitive path edits. Paths and the author flag come from the cached summary
/// first; both are cleared from the response rows.
pub fn build_with_paths(
    rows: &[PrCacheRow],
    locals: &[PrLocal],
    status: &SyncStatus,
    now: Timestamp,
    paths_for: PathsFn<'_>,
    risk_settings: &RiskSettings,
) -> InboxResponse {
    let mut sensitive: HashMap<String, Vec<String>> = HashMap::new();
    let local_by_key: HashMap<&str, &PrLocal> =
        locals.iter().map(|l| (l.pr_key.as_str(), l)).collect();
    let mut prs: Vec<PrSummary> = rows
        .iter()
        .filter_map(
            |r| match serde_json::from_str::<PrSummary>(&r.summary_json) {
                Ok(pr) => Some(pr),
                Err(e) => {
                    tracing::warn!("skipping unreadable cache row: {e}");
                    None
                }
            },
        )
        .map(|pr| {
            let local = local_by_key.get(pr.pr_key.as_str()).copied();
            let mut pr = apply_local(pr, local, now);
            let stored = pr.paths.take();
            let first_time_author = pr.first_time_author.take();
            pr.reviewed_head = None;
            pr.reviewed_read_for = None;
            // Lockfile lines do not count toward the size (decisions 145 and 147).
            let lockfile = u64::from(pr.lockfile_lines.take().unwrap_or(0));
            let additions = u64::from(pr.additions);
            let deletions = u64::from(pr.deletions);
            let size_cut = (additions + deletions).saturating_sub(lockfile);
            // Split the cut over additions and deletions: only the sum is scored.
            let additions = additions.min(size_cut);
            let deletions = size_cut - additions;
            let paths = stored.or_else(|| paths_for(&pr.pr_key, &pr.head_sha));
            let globs = sensitive
                .entry(pr.pr_ref.repo_key())
                .or_insert_with_key(|k| risk_settings.sensitive_for(k));
            pr.risk = Some(risk::assess(&RiskInput {
                additions,
                deletions,
                files_count: u64::from(pr.files_count),
                ci_state: pr.ci_state,
                paths: paths.as_deref(),
                sensitive: globs,
                first_time_author,
            }));
            pr
        })
        .collect();
    prs.sort_by(risk_order);

    let mut section_counts: HashMap<Section, u32> = ALL_SECTIONS.iter().map(|s| (*s, 0)).collect();
    let mut repo_counts: HashMap<String, u32> = HashMap::new();
    for pr in &prs {
        for s in &pr.sections {
            *section_counts.entry(*s).or_insert(0) += 1;
        }
        // Repo counts are the PRs still in play: not done, not snoozed.
        if !pr
            .sections
            .iter()
            .any(|s| matches!(s, Section::Done | Section::Snoozed))
        {
            *repo_counts.entry(pr.repo.clone()).or_insert(0) += 1;
        }
    }
    InboxResponse {
        prs,
        section_counts,
        repo_counts,
        synced_at: status.synced_at,
        // The chips come from the budget events, one per forge; this one is the GitHub value.
        budget: status.budget().cloned(),
        budgets: status.budgets.clone(),
        repo_caps: status.repo_caps.clone(),
        truncated: status.truncated.clone(),
    }
}

/// Put each PR's cluster badges on its row. `badges` come ordered by kind precedence, then size
/// (`Db::cluster_badges`).
pub fn fill_clusters(out: &mut InboxResponse, badges: &HashMap<String, Vec<ClusterBadge>>) {
    for pr in &mut out.prs {
        pr.clusters = badges.get(&pr.pr_key).cloned().unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prr_core::model::{Author, CiState, Forge, MyState, PrRef, PrState, ReviewDecision};

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn pr(n: u32, head: &str, updated: &str, sections: Vec<Section>) -> PrSummary {
        let r = PrRef {
            forge: Forge::Github,
            host: "github.com".into(),
            owner: "o".into(),
            repo: "r".into(),
            number: n,
        };
        PrSummary {
            pr_key: r.pr_key(),
            pr_ref: r,
            id: n.to_string(),
            url: String::new(),
            repo: "o/r".into(),
            title: format!("pr {n}"),
            author: Author {
                login: "a".into(),
                is_bot: false,
                avatar_url: None,
                display_name: None,
                id: None,
            },
            state: PrState::Open,
            draft: false,
            created_at: ts("2026-12-01T00:00:00Z"),
            updated_at: ts(updated),
            head_sha: head.into(),
            base_sha: "b".into(),
            additions: 1,
            deletions: 1,
            files_count: 1,
            comments_count: 0,
            ci_state: CiState::None,
            review_decision: ReviewDecision::None,
            my_state: MyState::New,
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

    fn row(p: &PrSummary) -> PrCacheRow {
        PrCacheRow {
            pr_key: p.pr_key.clone(),
            account_id: 1,
            head_sha: p.head_sha.clone(),
            summary_json: serde_json::to_string(p).unwrap(),
            sections_json: "[]".into(),
            fetched_at: ts(NOW),
        }
    }

    fn local(key: &str) -> PrLocal {
        PrLocal {
            pr_key: key.into(),
            ..PrLocal::default()
        }
    }

    const NOW: &str = "2026-12-08T12:00:00Z";

    #[test]
    fn done_until_head_changes() {
        let p = pr(1, "aaa", "2026-12-08T10:00:00Z", vec![Section::Mine]);
        let mut l = local(&p.pr_key);
        l.done_until_sha = Some("aaa".into());
        let out = apply_local(p.clone(), Some(&l), ts(NOW));
        assert_eq!(out.sections, vec![Section::Done]);
        assert_eq!(out.done_until_sha.as_deref(), Some("aaa"));

        let moved = pr(1, "bbb", "2026-12-08T10:00:00Z", vec![Section::Mine]);
        let out = apply_local(moved, Some(&l), ts(NOW));
        assert_eq!(out.sections, vec![Section::Mine]);
        assert_eq!(out.done_until_sha, None);
    }

    #[test]
    fn snooze_until_time() {
        let p = pr(1, "aaa", "2026-12-08T10:00:00Z", vec![Section::Watched]);
        let mut l = local(&p.pr_key);
        l.snoozed_until = Some(ts("2026-12-08T13:00:00Z"));
        let out = apply_local(p.clone(), Some(&l), ts(NOW));
        assert_eq!(out.sections, vec![Section::Snoozed]);
        assert_eq!(out.snoozed_until, l.snoozed_until);
        // Expired.
        let out = apply_local(p, Some(&l), ts("2026-12-08T13:00:00Z"));
        assert_eq!(out.sections, vec![Section::Watched]);
        assert_eq!(out.snoozed_until, None);
    }

    #[test]
    fn snooze_until_update() {
        let p = pr(1, "aaa", "2026-12-08T10:00:00Z", vec![Section::Watched]);
        let mut l = local(&p.pr_key);
        l.snooze_until_update_at = Some(ts("2026-12-08T10:00:00Z"));
        let out = apply_local(p, Some(&l), ts(NOW));
        assert_eq!(out.sections, vec![Section::Snoozed]);
        // Updated after the snooze.
        let newer = pr(1, "aaa", "2026-12-08T10:00:01Z", vec![Section::Watched]);
        let out = apply_local(newer, Some(&l), ts(NOW));
        assert_eq!(out.sections, vec![Section::Watched]);
    }

    #[test]
    fn done_wins_over_snooze() {
        let p = pr(1, "aaa", "2026-12-08T10:00:00Z", vec![Section::Mine]);
        let mut l = local(&p.pr_key);
        l.done_until_sha = Some("aaa".into());
        l.snoozed_until = Some(ts("2099-01-01T00:00:00Z"));
        assert_eq!(
            apply_local(p, Some(&l), ts(NOW)).sections,
            vec![Section::Done]
        );
    }

    #[test]
    fn counts_and_order() {
        let a = pr(
            1,
            "a",
            "2026-12-08T09:00:00Z",
            vec![Section::ReviewRequested, Section::ChangesSinceReview],
        );
        let b = pr(2, "b", "2026-12-08T11:00:00Z", vec![Section::Mine]);
        let c = pr(3, "c", "2026-12-08T10:00:00Z", vec![Section::Watched]);
        let rows: Vec<PrCacheRow> = [&a, &b, &c]
            .iter()
            .map(|p| PrCacheRow {
                pr_key: p.pr_key.clone(),
                account_id: 1,
                head_sha: p.head_sha.clone(),
                summary_json: serde_json::to_string(p).unwrap(),
                sections_json: "[]".into(),
                fetched_at: ts(NOW),
            })
            .collect();
        let mut done = local(&c.pr_key);
        done.done_until_sha = Some("c".into());
        let out = build(&rows, &[done], &SyncStatus::default(), ts(NOW));
        let keys: Vec<&str> = out.prs.iter().map(|p| p.pr_key.as_str()).collect();
        assert_eq!(keys, [&b.pr_key, &c.pr_key, &a.pr_key]);
        assert_eq!(out.section_counts[&Section::ReviewRequested], 1);
        assert_eq!(out.section_counts[&Section::ChangesSinceReview], 1);
        assert_eq!(out.section_counts[&Section::Mine], 1);
        assert_eq!(out.section_counts[&Section::Watched], 0);
        assert_eq!(out.section_counts[&Section::Done], 1);
        assert_eq!(out.section_counts[&Section::Snoozed], 0);
        assert_eq!(out.repo_counts["o/r"], 2);
    }

    #[test]
    fn risk_sorts_first_then_age_then_activity() {
        let mut big = pr(1, "a", "2026-12-08T01:00:00Z", vec![Section::Mine]);
        big.additions = 600;
        // Same score 0, older creation first.
        let mut old = pr(2, "b", "2026-12-08T02:00:00Z", vec![Section::Mine]);
        old.created_at = ts("2026-11-01T00:00:00Z");
        let new_busy = pr(3, "c", "2026-12-08T09:00:00Z", vec![Section::Mine]);
        let new_idle = pr(4, "d", "2026-12-08T03:00:00Z", vec![Section::Mine]);
        let rows: Vec<PrCacheRow> = [&new_idle, &new_busy, &old, &big].map(row).to_vec();
        let out = build(&rows, &[], &SyncStatus::default(), ts(NOW));
        let keys: Vec<u32> = out.prs.iter().map(|p| p.pr_ref.number).collect();
        // big (score 3), old (older), then equal age by newest activity.
        assert_eq!(keys, [1, 2, 3, 4]);
        assert_eq!(out.prs[0].risk.as_ref().unwrap().score, 3);
        assert!(!out.prs[0].risk.as_ref().unwrap().paths_known);
    }

    #[test]
    fn cached_paths_feed_the_sensitive_factor() {
        let p = pr(1, "a", "2026-12-08T01:00:00Z", vec![Section::Mine]);
        let q = pr(2, "b", "2026-12-08T02:00:00Z", vec![Section::Mine]);
        let rows = [row(&p), row(&q)];
        let out = build_with_paths(
            &rows,
            &[],
            &SyncStatus::default(),
            ts(NOW),
            &|key, head| {
                (key == p.pr_key && head == "a").then(|| vec!["src/auth/login.rs".to_owned()])
            },
            &RiskSettings::default(),
        );
        let first = &out.prs[0];
        assert_eq!(first.pr_ref.number, 1);
        let r = first.risk.as_ref().unwrap();
        assert!(r.paths_known);
        assert_eq!(r.score, 3);
        assert!(!out.prs[1].risk.as_ref().unwrap().paths_known);
    }

    #[test]
    fn stored_paths_score_and_are_cleared_from_the_response() {
        let mut p = pr(1, "a", "2026-12-08T01:00:00Z", vec![Section::Mine]);
        p.paths = Some(vec!["Cargo.lock".to_owned()]);
        p.first_time_author = Some(true);
        let out = build(&[row(&p)], &[], &SyncStatus::default(), ts(NOW));
        let r = out.prs[0].risk.as_ref().unwrap();
        assert!(r.paths_known);
        // 3 (lockfile is a sensitive path) + 1 (first-time contributor, decision 148).
        assert_eq!(r.score, 4);
        assert!(out.prs[0].paths.is_none() && out.prs[0].first_time_author.is_none());
        let v = serde_json::to_value(&out.prs[0]).unwrap();
        assert!(v.get("paths").is_none() && v.get("firstTimeAuthor").is_none());
    }

    #[test]
    fn repo_edits_change_the_effective_list() {
        use prr_core::settings::RepoRiskRules;
        let mut p = pr(1, "a", "2026-12-08T01:00:00Z", vec![Section::Mine]);
        p.paths = Some(vec!["Cargo.lock".to_owned(), "db/schema.sql".to_owned()]);
        let mut settings = RiskSettings::default();
        settings.repos.insert(
            p.pr_ref.repo_key(),
            RepoRiskRules {
                add: vec!["db/**".into()],
                remove: vec!["**/Cargo.lock".into()],
            },
        );
        let out = build_with_paths(
            &[row(&p)],
            &[],
            &SyncStatus::default(),
            ts(NOW),
            &|_, _| None,
            &settings,
        );
        let r = out.prs[0].risk.as_ref().unwrap();
        assert_eq!(r.score, 3);
        assert_eq!(r.reasons[0].label, "Touches db (sensitive path)");
    }

    #[test]
    fn stored_changed_since_review_survives_without_a_local_row() {
        // Bitbucket sync stores the state a verdict older than the head commit gives
        // (decision 149); the inbox keeps it and drops the commit date.
        let mut p = pr(
            1,
            "a",
            "2026-12-08T01:00:00Z",
            vec![Section::ChangesSinceReview],
        );
        p.pr_ref.forge = Forge::Bitbucket;
        p.my_state = MyState::ChangedSinceReview;
        p.reviewed_head = Some("0123456789ab".into());
        let out = build_with_paths(
            &[row(&p)],
            &[],
            &SyncStatus::default(),
            ts(NOW),
            &|_, _| None,
            &RiskSettings::default(),
        );
        assert_eq!(out.prs[0].my_state, MyState::ChangedSinceReview);
        assert_eq!(out.prs[0].sections, vec![Section::ChangesSinceReview]);
        assert!(out.prs[0].reviewed_head.is_none());
    }

    #[test]
    fn lockfile_lines_leave_the_inbox_size_out() {
        let mut p = pr(1, "a", "2026-12-08T01:00:00Z", vec![Section::Mine]);
        p.additions = 400;
        p.deletions = 150;
        p.lockfile_lines = Some(500);
        let run = |p: &PrSummary| {
            build_with_paths(
                &[row(p)],
                &[],
                &SyncStatus::default(),
                ts(NOW),
                &|_, _| None,
                &RiskSettings::default(),
            )
        };
        // 550 lines, 500 of them lockfile: 50 left is the lowest size step.
        let out = run(&p);
        let r = out.prs[0].risk.as_ref().unwrap();
        assert_eq!(r.reasons[0].label, "Change: 50 lines");
        assert!(out.prs[0].lockfile_lines.is_none());
        // Unknown: the full size counts.
        p.lockfile_lines = None;
        let out = run(&p);
        assert_eq!(
            out.prs[0].risk.as_ref().unwrap().reasons[0].label,
            "Large change: 550 lines"
        );
    }

    #[test]
    fn risk_is_not_serialized_when_absent() {
        let v = serde_json::to_value(pr(1, "a", "2026-12-08T01:00:00Z", vec![])).unwrap();
        assert!(v.get("risk").is_none());
    }
}
