//! Inbox fan-out and sections (M4 spec 5.4): one call per watched repo, one
//! "my PRs" call per workspace. Sections are built from those rows.

use std::collections::HashMap;

use jiff::{SignedDuration, Timestamp};
use prr_core::model::{MyState, PrSummary, Section};
use prr_forge::{ForgeError, ForgeResult};

use crate::client::{BitbucketClient, pagelen};
use crate::mapping::{
    Extras, is_author, is_reviewer, map_summary, my_verdict, my_verdict_on, same_sha, ts,
};
use crate::people::{self, PeopleCtx, author_reasons};
use crate::review::{list_files, pct, reviewed_head};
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
    /// Repos eligible this cycle (quiet repos waiting for their turn excluded).
    pub candidates: usize,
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
    RepoPlan {
        polled,
        skipped,
        candidates: n,
    }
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

/// A verdict that applied to another head than the current one no longer counts (decisions
/// 146, 151): the PR is `ChangedSinceReview` again. Without a known reviewed head nothing
/// changes.
pub fn apply_reviewed_head(pr: &mut PrSummary) {
    let Some(reviewed) = pr.reviewed_head.as_deref() else {
        return;
    };
    if pr.my_state != MyState::Reviewed || same_sha(reviewed, &pr.head_sha) {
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
    /// `(workspace, user_id)` of watched people not refreshed this cycle.
    pub kept_people: Vec<(String, String)>,
}

/// An error that stops the whole cycle (the next call would fail the same way).
fn fatal(e: &ForgeError) -> bool {
    matches!(
        e,
        ForgeError::TokenInvalid
            | ForgeError::RateLimited { .. }
            | ForgeError::SecondaryLimit { .. }
            | ForgeError::Offline
            | ForgeError::Timeout
    )
}

/// `/repositories/{ws}/{repo}/pullrequests`, each segment percent-encoded.
fn repo_prs_path(ws: &str, repo: &str) -> String {
    format!("/repositories/{}/{}/pullrequests", pct(ws), pct(repo))
}

/// `/workspaces/{ws}/pullrequests/{user}`, each segment percent-encoded.
pub(crate) fn workspace_prs_path(ws: &str, user_id: &str) -> String {
    format!("/workspaces/{}/pullrequests/{}", pct(ws), pct(user_id))
}

/// List URL of a PR collection. `pagelen` is added when given (`get_all` adds its own).
pub(crate) fn list_url(
    client: &BitbucketClient,
    path: &str,
    pagelen: Option<u32>,
) -> ForgeResult<String> {
    let base = format!("{}{path}", client.base_url());
    let len = pagelen.map(|n| n.to_string());
    let mut params = vec![
        ("state", "OPEN"),
        ("sort", "-updated_on"),
        ("fields", LIST_FIELDS),
    ];
    if let Some(len) = &len {
        params.push(("pagelen", len));
    }
    reqwest::Url::parse_with_params(&base, params)
        .map(String::from)
        .map_err(|_| ForgeError::Decode("bad list url".into()))
}

pub(crate) fn merge_row(
    rows: &mut Vec<PrSummary>,
    index: &mut HashMap<String, usize>,
    row: PrSummary,
) {
    match index.get(&row.pr_key) {
        Some(&i) => {
            for s in row.sections {
                if !rows[i].sections.contains(&s) {
                    rows[i].sections.push(s);
                }
            }
            for r in row.watched_by {
                if !rows[i].watched_by.contains(&r) {
                    rows[i].watched_by.push(r);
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
#[allow(clippy::too_many_arguments)]
pub async fn fetch(
    client: &BitbucketClient,
    viewer_id: &str,
    workspaces: &[String],
    polled: &[RepoKey],
    known_heads: &HashMap<String, String>,
    known_reviewed_heads: &HashMap<String, String>,
    known_review_reads: &HashMap<String, String>,
    people: &PeopleCtx,
) -> ForgeResult<Fetched> {
    fetch_limited(
        client,
        viewer_id,
        workspaces,
        polled,
        known_heads,
        known_reviewed_heads,
        known_review_reads,
        people,
        usize::MAX,
    )
    .await
}

/// [`fetch`] with the per-cycle allowance for diffstat and activity calls also capped at `limit`.
#[allow(clippy::too_many_arguments)]
async fn fetch_limited(
    client: &BitbucketClient,
    viewer_id: &str,
    workspaces: &[String],
    polled: &[RepoKey],
    known_heads: &HashMap<String, String>,
    known_reviewed_heads: &HashMap<String, String>,
    known_review_reads: &HashMap<String, String>,
    people: &PeopleCtx,
    limit: usize,
) -> ForgeResult<Fetched> {
    let mut out = Fetched::default();
    // The viewer's `participated_on` per PR with a verdict (part of what a feed read is for).
    let mut verdict_on: HashMap<String, String> = HashMap::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut rows: Vec<PrSummary> = Vec::new();
    let vid = Some(viewer_id);

    for (ws, repo) in polled {
        let url = list_url(client, &repo_prs_path(ws, repo), None)?;
        match client.get_all::<WirePr>(&url, pagelen::PR_LIST).await {
            Ok(list) => {
                let mut newest = Timestamp::UNIX_EPOCH;
                for w in &list {
                    newest = newest.max(ts(w.updated_on.as_deref()));
                    let mut sections = row_sections(w, viewer_id, true, false);
                    // Free match: the author is a watched person, no extra call needed.
                    let reasons = author_reasons(&people.people, w);
                    if !reasons.is_empty() {
                        sections.push(Section::WatchedAuthor);
                    }
                    if let Some(mut row) =
                        map_summary(w, Some((ws, repo)), vid, sections, Extras::default())
                    {
                        row.watched_by = reasons;
                        if let Some(on) = my_verdict_on(w, vid) {
                            verdict_on.insert(row.pr_key.clone(), on);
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
        let path = workspace_prs_path(ws, viewer_id);
        let url = list_url(client, &path, None)?;
        match client.get_all::<WirePr>(&url, pagelen::PR_LIST).await {
            Ok(list) => {
                for w in &list {
                    // The endpoint lists PRs the user authored.
                    let mut sections = row_sections(w, viewer_id, false, true);
                    let reasons = author_reasons(&people.people, w);
                    if !reasons.is_empty() {
                        sections.push(Section::WatchedAuthor);
                    }
                    if let Some(mut row) = map_summary(w, None, vid, sections, Extras::default()) {
                        row.watched_by = reasons;
                        if let Some(on) = my_verdict_on(w, vid) {
                            verdict_on.insert(row.pr_key.clone(), on);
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

    // Watched people (decisions 161, 167, 168): one call per person and workspace, within the
    // budget share. A person who errors or is not due keeps their previous rows.
    let polled_people = people::poll(client, people, viewer_id).await?;
    out.warnings.extend(polled_people.warnings);
    out.kept_people = polled_people.kept;
    verdict_on.extend(polled_people.verdicts);
    for (_, list) in polled_people.rows {
        for row in list {
            merge_row(&mut rows, &mut index, row);
        }
    }

    for r in &mut rows {
        r.sections.sort_by_key(|s| section_rank(*s));
        r.sections.dedup();
    }

    // Changed paths for the risk score (decision 141): one paged diffstat per PR whose head
    // changed since the cached row, at most `repo_cap` per cycle. The next cycle gets the rest.
    let mut left = repo_cap(client.budget().remaining).min(limit);
    for r in &mut rows {
        if known_heads
            .get(&r.pr_key)
            .is_some_and(|h| same_sha(h, &r.head_sha))
        {
            continue;
        }
        if left == 0 {
            break;
        }
        left -= 1;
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

    // Reviewed head (decision 151): one activity read per PR with a verdict whose cached
    // reviewed head is missing or not the current head, and only when the head or the viewer's
    // `participated_on` changed since the last read (`reviewed_read_for`). Each read takes a
    // slot of the same per-cycle allowance as the diffstat calls; with none left the cached
    // value stays. A failed read never fails the sync: the cached value (if any) stays,
    // nothing is stored for the row, and the next sync reads the feed again.
    for r in &mut rows {
        if r.my_state != MyState::Reviewed {
            continue;
        }
        let cached = known_reviewed_heads.get(&r.pr_key);
        if let Some(h) = cached.filter(|h| same_sha(h, &r.head_sha)) {
            r.reviewed_head = Some(h.clone());
            continue;
        }
        let stamp = format!(
            "{}@{}",
            r.head_sha,
            verdict_on.get(&r.pr_key).map_or("", String::as_str)
        );
        let last = known_review_reads.get(&r.pr_key);
        if last == Some(&stamp) {
            // Nothing changed since the last read: its result (maybe "unknown") still holds.
            r.reviewed_head = cached.cloned();
            r.reviewed_read_for = Some(stamp);
            apply_reviewed_head(r);
            continue;
        }
        if left == 0 {
            r.reviewed_head = cached.cloned();
            apply_reviewed_head(r);
            continue;
        }
        left -= 1;
        match reviewed_head(client, &r.pr_ref, viewer_id).await {
            Ok(h) => {
                r.reviewed_head = h;
                r.reviewed_read_for = Some(stamp);
            }
            Err(e) if fatal(&e) => return Err(e),
            Err(e) => {
                out.warnings
                    .push(format!("{}: reviewed head: {e}", r.pr_key));
                r.reviewed_head = cached.cloned();
            }
        }
        apply_reviewed_head(r);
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
    fn workspace_and_repo_segments_are_percent_encoded() {
        assert_eq!(
            repo_prs_path("a b", "r/x?y"),
            "/repositories/a%20b/r%2Fx%3Fy/pullrequests"
        );
        assert_eq!(
            workspace_prs_path("w#1", "{u-id}"),
            "/workspaces/w%231/pullrequests/%7Bu-id%7D"
        );
        assert_eq!(
            repo_prs_path("ws-1", "repo_a.b"),
            "/repositories/ws-1/repo_a.b/pullrequests"
        );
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
    fn candidates_exclude_quiet_repos_waiting_for_their_turn() {
        // 40 watched, 25 quiet, cap 30, non-quiet turn: the cap cuts nothing.
        let w = repos(40);
        let mut a = HashMap::new();
        for r in &w[..25] {
            a.insert(r.clone(), "2026-11-01T00:00:00Z".parse().unwrap());
        }
        let p = plan_repos(&w, &a, now(), 1, 30);
        assert_eq!(p.candidates, 15);
        assert!(30 >= p.candidates, "no budget warning");
        assert_eq!(p.polled.len(), 15);
        // Quiet turn: all 40 are candidates and the cap of 30 does cut.
        let p = plan_repos(&w, &a, now(), 4, 30);
        assert_eq!(p.candidates, 40);
        assert!(30 < p.candidates, "budget warning");
        assert_eq!(p.polled.len(), 30);
    }

    #[tokio::test]
    async fn activity_read_needs_an_allowance_slot_and_keeps_the_cached_value() {
        use crate::client::NoSleepClock;
        use prr_testkit::FakeBitbucket;
        use prr_testkit::bitbucket::{EMAIL, VALID_TOKEN, VIEWER_ACCOUNT_ID, WORKSPACE};
        use std::sync::Arc;

        const KEY: &str = "bitbucket:bitbucket.org/prr-sandbox/api#1";
        let fake = FakeBitbucket::start().await;
        let client = BitbucketClient::with_clock(
            Some(&fake.base_url()),
            EMAIL,
            VALID_TOKEN,
            Arc::new(NoSleepClock::default()),
        )
        .unwrap();
        assert!(fake.approve_as_viewer("api", 1));
        assert!(fake.push_commit("api", 1, "aabbccddeeff"));
        let polled = vec![(WORKSPACE.to_owned(), "api".to_owned())];
        let cached = HashMap::from([(KEY.to_owned(), "0123456789ab".to_owned())]);

        // No allowance left: the cached reviewed head stays, no feed call is made.
        let out = fetch_limited(
            &client,
            VIEWER_ACCOUNT_ID,
            &[],
            &polled,
            &HashMap::new(),
            &cached,
            &HashMap::new(),
            &PeopleCtx::default(),
            0,
        )
        .await
        .unwrap();
        let row = out.prs.iter().find(|p| p.pr_key == KEY).unwrap();
        assert_eq!(row.reviewed_head.as_deref(), Some("0123456789ab"));
        assert_eq!(row.my_state, MyState::ChangedSinceReview);
        assert!(row.reviewed_read_for.is_none());
        assert_eq!(fake.activity_calls(), 0);

        // With an allowance the feed is read once and the read is stamped.
        let heads: HashMap<String, String> = out
            .prs
            .iter()
            .map(|p| (p.pr_key.clone(), p.head_sha.clone()))
            .collect();
        let out = fetch_limited(
            &client,
            VIEWER_ACCOUNT_ID,
            &[],
            &polled,
            &heads,
            &cached,
            &HashMap::new(),
            &PeopleCtx::default(),
            1,
        )
        .await
        .unwrap();
        assert_eq!(fake.activity_calls(), 1);
        let row = out.prs.iter().find(|p| p.pr_key == KEY).unwrap();
        assert!(row.reviewed_read_for.is_some());
    }

    #[test]
    fn zero_cap_skips_all() {
        let w = repos(3);
        let p = plan_repos(&w, &HashMap::new(), now(), 1, 0);
        assert!(p.polled.is_empty());
        assert_eq!(p.skipped.len(), 3);
    }
}
