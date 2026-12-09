//! Inbox response: cached PRs merged with local done/snooze state (spec 5.2).

use std::collections::HashMap;

use jiff::Timestamp;
use prr_bitbucket::{apply_last_reviewed, same_sha};
use prr_core::db::{PrCacheRow, PrLocal};
use prr_core::model::{Forge, InboxResponse, PrSummary, Section};

use crate::sync::SyncStatus;

const ALL_SECTIONS: [Section; 6] = [
    Section::ReviewRequested,
    Section::ChangesSinceReview,
    Section::Mine,
    Section::Watched,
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

/// Newest activity first.
pub fn build(
    rows: &[PrCacheRow],
    locals: &[PrLocal],
    status: &SyncStatus,
    now: Timestamp,
) -> InboxResponse {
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
            apply_local(pr, local, now)
        })
        .collect();
    prs.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.pr_key.cmp(&b.pr_key))
    });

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
            local_tags: vec![],
            done_until_sha: None,
            snoozed_until: None,
            snooze_until_update_at: None,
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
}
