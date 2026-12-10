//! Inbox fan-out and sections (M4 spec 5.4): one call per watched repo, one
//! "my PRs" call per workspace. Sections are built from those rows.

use std::collections::HashMap;

use jiff::{SignedDuration, Timestamp};
use prr_core::model::{MyState, PrSummary, Section};
use prr_forge::{ForgeError, ForgeResult};

use crate::client::{BitbucketClient, pagelen};
use crate::mapping::{
    Extras, is_author, is_reviewer, map_summary, my_verdict, my_verdict_at, same_sha, ts,
};
use crate::review::{commit_date, list_files, pct};
use crate::wire::WirePr;

/// Hard maximum of repos polled per cycle.
pub const MAX_REPOS_PER_CYCLE: usize = 30;
/// A repo without PR activity for this long is quiet.
pub const QUIET_AFTER_DAYS: i64 = 7;
/// Quiet repos are polled every this many cycles.
pub const QUIET_EVERY: u64 = 4;

/// Extra fields the list needs next to the defaults (spike B7).
const LIST_FIELDS: &str = "+values.draft,+values.reviewers.account_id,+values.participants.role,+values.participants.state,+values.participants.approved,+values.participants.user.account_id";

pub type RepoKey = (String, String);

/// Repos polled per cycle for a bucket with `remaining` tokens: half of what
/// is left, at most [`MAX_REPOS_PER_CYCLE`].
pub fn repo_cap(remaining: u32) -> usize {
    ((remaining / 2) as usize).min(MAX_REPOS_PER_CYCLE)
}

/// Which watched repos a cycle polls and which it leaves for later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoPlan {
    pub polled: Vec<RepoKey>,
    pub skipped: Vec<RepoKey>,
}

/// Round-robin over the repos by `cycle`, at most `cap` per cycle. Quiet repos
/// (known last activity older than 7 days) only take part every 4th cycle.
/// A repo without a known activity counts as active.
pub fn plan_repos(
    watched: &[RepoKey],
    activity: &HashMap<RepoKey, Timestamp>,
    now: Timestamp,
    cycle: u64,
    cap: usize,
) -> RepoPlan {
    let quiet_since = now
        .checked_sub(SignedDuration::from_hours(QUIET_AFTER_DAYS * 24))
        .unwrap_or(Timestamp::UNIX_EPOCH);
    let quiet_turn = cycle.is_multiple_of(QUIET_EVERY);
    let mut candidates: Vec<&RepoKey> = Vec::new();
    let mut skipped: Vec<RepoKey> = Vec::new();
    for r in watched {
        let quiet = activity.get(r).is_some_and(|t| *t < quiet_since);
        if quiet && !quiet_turn {
            skipped.push(r.clone());
        } else {
            candidates.push(r);
        }
    }
    // Most recent activity first; unknown activity leads.
    candidates
        .sort_by_key(|r| std::cmp::Reverse(activity.get(*r).copied().unwrap_or(Timestamp::MAX)));
    let n = candidates.len();
    let mut polled = Vec::new();
    if n > 0 && cap > 0 {
        let take = cap.min(n);
        let start = (usize::try_from(cycle).unwrap_or(0).wrapping_mul(take)) % n;
        let mut chosen = vec![false; n];
        for k in 0..take {
            let i = (start + k) % n;
            chosen[i] = true;
        }
        for (i, r) in candidates.iter().enumerate() {
            if chosen[i] {
                polled.push((*r).clone());
            } else {
                skipped.push((*r).clone());
            }
        }
    } else {
        skipped.extend(candidates.into_iter().cloned());
    }
    RepoPlan { polled, skipped }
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

/// "Changes since my review" (spec 5.4): the PR is one I gave a verdict on or
/// have a local `last_reviewed_head_sha` for, and the head moved since. The
/// server calls this with the value of `pr_local.last_reviewed_head_sha`.
pub fn apply_last_reviewed(pr: &mut PrSummary, last_reviewed_head_sha: Option<&str>) {
    let Some(sha) = last_reviewed_head_sha.filter(|s| !s.is_empty()) else {
        return;
    };
    if same_sha(&pr.head_sha, sha) {
        pr.my_state = MyState::Reviewed;
        return;
    }
    pr.my_state = MyState::ChangedSinceReview;
    if !pr.sections.contains(&Section::ChangesSinceReview) {
        pr.sections.push(Section::ChangesSinceReview);
    }
    pr.sections.sort_by_key(|s| section_rank(*s));
}

/// A verdict given before the head commit was made no longer counts (decisions 146, 149):
/// the PR is `ChangedSinceReview` again. Without a verdict time or a commit date nothing
/// changes.
pub fn apply_head_commit(pr: &mut PrSummary, verdict_at: Option<Timestamp>) {
    let (Some(verdict), Some(committed)) = (verdict_at, pr.head_committed_at) else {
        return;
    };
    if pr.my_state != MyState::Reviewed || verdict >= committed {
        return;
    }
    pr.my_state = MyState::ChangedSinceReview;
    if !pr.sections.contains(&Section::ChangesSinceReview) {
        pr.sections.push(Section::ChangesSinceReview);
    }
    pr.sections.sort_by_key(|s| section_rank(*s));
}

/// Sections a row gets on its own, without the local `last_reviewed_head_sha`.
/// Review requested: on the reviewer list, not mine, no verdict given yet.
pub fn row_sections(pr: &WirePr, viewer_id: &str, watched: bool, mine: bool) -> Vec<Section> {
    let mut s = Vec::new();
    if is_reviewer(pr, Some(viewer_id))
        && !is_author(pr, Some(viewer_id))
        && my_verdict(pr, Some(viewer_id)).is_none()
    {
        s.push(Section::ReviewRequested);
    }
    if mine {
        s.push(Section::Mine);
    }
    if watched {
        s.push(Section::Watched);
    }
    s
}

/// Result of one fan-out.
#[derive(Debug, Default)]
pub struct Fetched {
    pub prs: Vec<PrSummary>,
    pub failed_sections: Vec<Section>,
    /// Repos whose call failed.
    pub failed_repos: Vec<RepoKey>,
    pub warnings: Vec<String>,
    /// Newest PR update per polled repo (the epoch when it has no open PR).
    pub activity: HashMap<RepoKey, Timestamp>,
}

/// An error that stops the whole cycle (the next call would fail the same way).
fn fatal(e: &ForgeError) -> bool {
    matches!(
        e,
        ForgeError::TokenInvalid
            | ForgeError::RateLimited { .. }
            | ForgeError::SecondaryLimit { .. }
            | ForgeError::Offline
    )
}

fn list_url(client: &BitbucketClient, path: &str) -> ForgeResult<String> {
    let base = format!("{}{path}", client.base_url());
    reqwest::Url::parse_with_params(
        &base,
        [
            ("state", "OPEN"),
            ("sort", "-updated_on"),
            ("fields", LIST_FIELDS),
        ],
    )
    .map(String::from)
    .map_err(|_| ForgeError::Decode("bad list url".into()))
}

fn merge_row(rows: &mut Vec<PrSummary>, index: &mut HashMap<String, usize>, row: PrSummary) {
    match index.get(&row.pr_key) {
        Some(&i) => {
            for s in row.sections {
                if !rows[i].sections.contains(&s) {
                    rows[i].sections.push(s);
                }
            }
            if row.my_state == MyState::Reviewed {
                rows[i].my_state = MyState::Reviewed;
            }
        }
        None => {
            index.insert(row.pr_key.clone(), rows.len());
            rows.push(row);
        }
    }
}

/// Watched repos (`polled`) and per-workspace "my PRs" (`workspaces`).
/// `client` should run at P3. Rate limit, bad token and offline stop the
/// fan-out; any other failure marks that repo or section as failed.
pub async fn fetch(
    client: &BitbucketClient,
    viewer_id: &str,
    workspaces: &[String],
    polled: &[RepoKey],
    known_heads: &HashMap<String, String>,
    known_head_dates: &HashMap<String, Timestamp>,
) -> ForgeResult<Fetched> {
    let mut out = Fetched::default();
    // When the viewer gave their verdict, by `pr_key` (dropped with the wire rows).
    let mut verdict_at: HashMap<String, Timestamp> = HashMap::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut rows: Vec<PrSummary> = Vec::new();
    let vid = Some(viewer_id);

    for (ws, repo) in polled {
        let url = list_url(client, &format!("/repositories/{ws}/{repo}/pullrequests"))?;
        match client.get_all::<WirePr>(&url, pagelen::PR_LIST).await {
            Ok(list) => {
                let mut newest = Timestamp::UNIX_EPOCH;
                for w in &list {
                    newest = newest.max(ts(w.updated_on.as_deref()));
                    let sections = row_sections(w, viewer_id, true, false);
                    if let Some(row) =
                        map_summary(w, Some((ws, repo)), vid, sections, Extras::default())
                    {
                        if let Some(t) = my_verdict_at(w, vid) {
                            verdict_at.insert(row.pr_key.clone(), t);
                        }
                        merge_row(&mut rows, &mut index, row);
                    }
                }
                out.activity.insert((ws.clone(), repo.clone()), newest);
            }
            Err(e) if fatal(&e) => return Err(e),
            Err(e) => {
                out.warnings.push(format!("{ws}/{repo}: {e}"));
                out.failed_repos.push((ws.clone(), repo.clone()));
            }
        }
    }

    for ws in workspaces {
        let path = format!("/workspaces/{ws}/pullrequests/{}", pct(viewer_id));
        let url = list_url(client, &path)?;
        match client.get_all::<WirePr>(&url, pagelen::PR_LIST).await {
            Ok(list) => {
                for w in &list {
                    // The endpoint lists PRs the user authored.
                    let sections = row_sections(w, viewer_id, false, true);
                    if let Some(row) = map_summary(w, None, vid, sections, Extras::default()) {
                        if let Some(t) = my_verdict_at(w, vid) {
                            verdict_at.insert(row.pr_key.clone(), t);
                        }
                        merge_row(&mut rows, &mut index, row);
                    }
                }
            }
            Err(e) if fatal(&e) => return Err(e),
            Err(e) => {
                out.warnings.push(format!("{ws}: {e}"));
                if !out.failed_sections.contains(&Section::Mine) {
                    out.failed_sections.push(Section::Mine);
                }
            }
        }
    }

    for r in &mut rows {
        r.sections.sort_by_key(|s| section_rank(*s));
        r.sections.dedup();
    }

    // Changed paths for the risk score (decision 141): one paged diffstat per PR whose head
    // changed since the cached row, at most `repo_cap` per cycle. The next cycle gets the rest.
    let mut left = repo_cap(client.budget().remaining);
    for r in &mut rows {
        if known_heads
            .get(&r.pr_key)
            .is_some_and(|h| same_sha(h, &r.head_sha))
        {
            // Same head as the cached row: its commit date stays (decision 149).
            r.head_committed_at = known_head_dates.get(&r.pr_key).copied();
            apply_head_commit(r, verdict_at.get(&r.pr_key).copied());
            continue;
        }
        if left == 0 {
            break;
        }
        left -= 1;
        // The head commit date rides on the same budget slot as the diffstat call. A failed
        // call leaves it unknown and never fails the sync.
        match commit_date(client, &r.pr_ref, &r.head_sha).await {
            Ok(d) => r.head_committed_at = d,
            Err(e) if fatal(&e) => return Err(e),
            Err(e) => out
                .warnings
                .push(format!("{}: head commit date: {e}", r.pr_key)),
        }
        apply_head_commit(r, verdict_at.get(&r.pr_key).copied());
        match list_files(client, &r.pr_ref).await {
            Ok(files) => {
                let lockfile: u32 = files
                    .iter()
                    .filter(|f| prr_core::noise::is_lockfile(&f.path))
                    .map(|f| f.additions.saturating_add(f.deletions))
                    .fold(0, u32::saturating_add);
                r.lockfile_lines = Some(lockfile);
                r.paths = Some(files.into_iter().map(|f| f.path).collect());
            }
            Err(e) if fatal(&e) => return Err(e),
            Err(e) => out
                .warnings
                .push(format!("{}: changed files: {e}", r.pr_key)),
        }
    }
    out.prs = rows;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repos(n: usize) -> Vec<RepoKey> {
        (0..n).map(|i| ("w".to_owned(), format!("r{i}"))).collect()
    }

    fn now() -> Timestamp {
        "2026-12-09T12:00:00Z".parse().unwrap()
    }

    #[test]
    fn cap_is_half_the_bucket_and_at_most_30() {
        assert_eq!(repo_cap(900), 30);
        assert_eq!(repo_cap(40), 20);
        assert_eq!(repo_cap(1), 0);
        assert_eq!(repo_cap(0), 0);
    }

    #[test]
    fn round_robin_covers_every_repo() {
        let w = repos(45);
        let a = HashMap::new();
        let mut seen = std::collections::HashSet::new();
        for cycle in 1..=3 {
            let p = plan_repos(&w, &a, now(), cycle, 30);
            assert_eq!(p.polled.len(), 30);
            assert_eq!(p.skipped.len(), 15);
            seen.extend(p.polled);
        }
        assert_eq!(seen.len(), 45);
    }

    #[test]
    fn quiet_repos_wait_for_every_fourth_cycle() {
        let w = repos(2);
        let mut a = HashMap::new();
        a.insert(w[1].clone(), "2026-11-01T00:00:00Z".parse().unwrap());
        let p = plan_repos(&w, &a, now(), 1, 30);
        assert_eq!(p.polled, vec![w[0].clone()]);
        assert_eq!(p.skipped, vec![w[1].clone()]);
        let p = plan_repos(&w, &a, now(), 4, 30);
        assert_eq!(p.polled.len(), 2);
    }

    #[test]
    fn zero_cap_skips_all() {
        let w = repos(3);
        let p = plan_repos(&w, &HashMap::new(), now(), 1, 0);
        assert!(p.polled.is_empty());
        assert_eq!(p.skipped.len(), 3);
    }
}
