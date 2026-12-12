//! Wire structs to the unified model (M4 spec 6.1). Pure functions.

use std::collections::HashMap;

use jiff::Timestamp;
use prr_core::disclosure;
use prr_core::model::{
    Author, Check, CheckKind, CheckState, CiState, Comment, CommentKind, CommitInfo, DiffSide,
    FileDiff, FileStatus, Forge, MyState, PrRef, PrState, PrSummary, ReviewDecision, Reviewer,
    ReviewerState, Section, Thread, ViewedState,
};
use prr_core::noise::{is_test_path, noise_kind};

use crate::wire::{
    WireComment, WireCommit, WireDiffstat, WireEndpoint, WireInline, WireParticipant, WirePr,
    WireStatus, WireUser,
};

pub const HOST: &str = "bitbucket.org";
/// Diffstat status of a path with a merge conflict.
pub const MERGE_CONFLICT: &str = "merge conflict";

/// Timestamp of a Bitbucket date string; the epoch when missing or unreadable.
pub fn ts(s: Option<&str>) -> Timestamp {
    s.and_then(|s| s.parse().ok())
        .unwrap_or(Timestamp::UNIX_EPOCH)
}

/// `owner/repo` of a `full_name`.
pub fn split_full_name(full: &str) -> Option<(&str, &str)> {
    full.split_once('/')
        .filter(|(o, r)| !o.is_empty() && !r.is_empty())
}

/// Bitbucket gives short hashes in some places and full ones in others: two
/// hashes name the same commit when one is a prefix of the other.
pub fn same_sha(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let (a, b) = (a.to_ascii_lowercase(), b.to_ascii_lowercase());
    a.starts_with(&b) || b.starts_with(&a)
}

pub fn author(u: Option<&WireUser>) -> Author {
    let Some(u) = u else {
        return Author {
            login: "unknown".to_owned(),
            is_bot: false,
            avatar_url: None,
            display_name: None,
            id: None,
        };
    };
    let login = u
        .nickname
        .clone()
        .or_else(|| u.display_name.clone())
        .or_else(|| u.account_id.clone())
        .unwrap_or_else(|| "unknown".to_owned());
    Author {
        login,
        is_bot: false,
        avatar_url: u
            .links
            .as_ref()
            .and_then(|l| l.avatar.as_ref())
            .and_then(|a| a.href.clone()),
        display_name: u.display_name.clone(),
        id: u.account_id.clone(),
    }
}

fn is_me(u: Option<&WireUser>, viewer_id: Option<&str>) -> bool {
    match (u.and_then(|u| u.account_id.as_deref()), viewer_id) {
        (Some(a), Some(v)) => a == v,
        _ => false,
    }
}

pub fn pr_state(s: Option<&str>) -> PrState {
    match s {
        Some("MERGED") => PrState::Merged,
        Some("DECLINED" | "SUPERSEDED") => PrState::Closed,
        _ => PrState::Open,
    }
}

pub fn pr_ref(pr: &WirePr, fallback: Option<(&str, &str)>) -> Option<PrRef> {
    let (owner, repo) = pr
        .destination
        .as_ref()
        .and_then(|d| d.repository.as_ref())
        .and_then(|r| r.full_name.as_deref())
        .and_then(split_full_name)
        .or(fallback)?;
    Some(PrRef {
        forge: Forge::Bitbucket,
        host: HOST.to_owned(),
        owner: owner.to_owned(),
        repo: repo.to_owned(),
        number: u32::try_from(pr.id?).ok()?,
    })
}

pub fn head_hash(pr: &WirePr) -> String {
    pr.source
        .as_ref()
        .and_then(|e| e.commit.as_ref())
        .and_then(|c| c.hash.clone())
        .unwrap_or_default()
}

pub fn base_hash(pr: &WirePr) -> String {
    pr.destination
        .as_ref()
        .and_then(|e| e.commit.as_ref())
        .and_then(|c| c.hash.clone())
        .unwrap_or_default()
}

fn participant_state(p: &WireParticipant) -> Option<ReviewerState> {
    match p.state.as_deref() {
        Some("approved") => Some(ReviewerState::Approved),
        Some("changes_requested") => Some(ReviewerState::ChangesRequested),
        _ if p.approved == Some(true) => Some(ReviewerState::Approved),
        _ => None,
    }
}

/// The viewer's own verdict on the PR (`Approved` or `ChangesRequested`).
pub fn my_verdict(pr: &WirePr, viewer_id: Option<&str>) -> Option<ReviewerState> {
    pr.participants
        .iter()
        .filter(|p| is_me(p.user.as_ref(), viewer_id))
        .find_map(participant_state)
}

/// `participated_on` of the viewer's participant row when it holds a verdict (empty when the
/// row has no date). It changes when the viewer gives a new verdict.
pub fn my_verdict_on(pr: &WirePr, viewer_id: Option<&str>) -> Option<String> {
    pr.participants
        .iter()
        .filter(|p| is_me(p.user.as_ref(), viewer_id))
        .find(|p| participant_state(p).is_some())
        .map(|p| p.participated_on.clone().unwrap_or_default())
}

/// Whether the viewer is on the reviewer list.
pub fn is_reviewer(pr: &WirePr, viewer_id: Option<&str>) -> bool {
    pr.reviewers.iter().any(|u| is_me(Some(u), viewer_id))
        || pr
            .participants
            .iter()
            .any(|p| p.role.as_deref() == Some("REVIEWER") && is_me(p.user.as_ref(), viewer_id))
}

pub fn is_author(pr: &WirePr, viewer_id: Option<&str>) -> bool {
    is_me(pr.author.as_ref(), viewer_id)
}

/// Reviewers (list and participants with role REVIEWER) plus anyone who gave a
/// verdict. State: approved, changes requested, else requested.
pub fn map_reviewers(pr: &WirePr, viewer_id: Option<&str>) -> Vec<Reviewer> {
    let mut out: Vec<(String, Reviewer)> = Vec::new();
    let mut push = |u: &WireUser, state: ReviewerState, strong: bool| {
        let a = author(Some(u));
        let key = u.account_id.clone().unwrap_or_else(|| a.login.clone());
        if let Some((_, r)) = out.iter_mut().find(|(k, _)| *k == key) {
            if strong {
                r.state = state;
            }
            return;
        }
        out.push((
            key,
            Reviewer {
                login: a.login,
                is_bot: false,
                state,
                is_me: is_me(Some(u), viewer_id),
            },
        ));
    };
    for u in &pr.reviewers {
        push(u, ReviewerState::Requested, false);
    }
    for p in &pr.participants {
        let Some(u) = p.user.as_ref() else { continue };
        let verdict = participant_state(p);
        if let Some(v) = verdict {
            push(u, v, true);
        } else if p.role.as_deref() == Some("REVIEWER") {
            push(u, ReviewerState::Requested, false);
        }
    }
    out.into_iter().map(|(_, r)| r).collect()
}

pub fn review_decision(reviewers: &[Reviewer]) -> ReviewDecision {
    if reviewers
        .iter()
        .any(|r| r.state == ReviewerState::ChangesRequested)
    {
        ReviewDecision::ChangesRequested
    } else if reviewers.iter().any(|r| r.state == ReviewerState::Approved) {
        ReviewDecision::Approved
    } else if reviewers
        .iter()
        .any(|r| r.state == ReviewerState::Requested)
    {
        ReviewDecision::ReviewRequired
    } else {
        ReviewDecision::None
    }
}

/// What the list payload does not carry; filled by the detail call.
#[derive(Debug, Clone, Copy, Default)]
pub struct Extras {
    pub additions: u32,
    pub deletions: u32,
    pub files_count: u32,
    pub ci_state: Option<CiState>,
}

fn clamp(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// A fork PR (decision 203): the source repo is known and is not the destination repo.
/// A missing source repo (deleted fork) is not flagged.
pub fn is_external(pr: &WirePr) -> bool {
    let name = |e: &Option<WireEndpoint>| {
        e.as_ref()
            .and_then(|e| e.repository.as_ref())
            .and_then(|r| r.full_name.as_deref())
            .map(str::to_ascii_lowercase)
    };
    match (name(&pr.source), name(&pr.destination)) {
        (Some(src), Some(dst)) => src != dst,
        _ => false,
    }
}

pub fn map_summary(
    pr: &WirePr,
    fallback: Option<(&str, &str)>,
    viewer_id: Option<&str>,
    sections: Vec<Section>,
    extras: Extras,
) -> Option<PrSummary> {
    let pr_ref = pr_ref(pr, fallback)?;
    let reviewers = map_reviewers(pr, viewer_id);
    let url = pr
        .links
        .as_ref()
        .and_then(|l| l.html.as_ref())
        .and_then(|h| h.href.clone())
        .unwrap_or_else(|| {
            format!(
                "https://{HOST}/{}/{}/pull-requests/{}",
                pr_ref.owner, pr_ref.repo, pr_ref.number
            )
        });
    let my_state = if my_verdict(pr, viewer_id).is_some() {
        MyState::Reviewed
    } else {
        MyState::New
    };
    Some(PrSummary {
        pr_key: pr_ref.pr_key(),
        id: pr_ref.number.to_string(),
        url,
        repo: format!("{}/{}", pr_ref.owner, pr_ref.repo),
        title: pr.title.clone().unwrap_or_default(),
        author: author(pr.author.as_ref()),
        state: pr_state(pr.state.as_deref()),
        draft: pr.draft.unwrap_or(false),
        created_at: ts(pr.created_on.as_deref()),
        updated_at: ts(pr.updated_on.as_deref()),
        head_sha: head_hash(pr),
        base_sha: base_hash(pr),
        additions: extras.additions,
        deletions: extras.deletions,
        files_count: extras.files_count,
        comments_count: clamp(pr.comment_count.unwrap_or(0)),
        ci_state: extras.ci_state.unwrap_or(CiState::None),
        review_decision: review_decision(&reviewers),
        my_state,
        labels: Vec::new(),
        sections,
        watched_by: Vec::new(),
        local_tags: Vec::new(),
        done_until_sha: None,
        snoozed_until: None,
        snooze_until_update_at: None,
        risk: None,
        paths: None,
        first_time_author: None,
        external_contributor: is_external(pr),
        lockfile_lines: None,
        reviewed_head: None,
        reviewed_read_for: None,
        clusters: vec![],
        pr_ref,
    })
}

// ---- comments and threads ----

fn map_comment(c: &WireComment, kind: CommentKind, viewer_id: Option<&str>) -> Comment {
    let body = c
        .content
        .as_ref()
        .and_then(|c| c.raw.clone())
        .unwrap_or_default();
    let created = ts(c.created_on.as_deref());
    let updated = ts(c.updated_on.as_deref());
    Comment {
        id: c.id.unwrap_or_default().to_string(),
        kind,
        author: author(c.user.as_ref()),
        is_mine: is_me(c.user.as_ref(), viewer_id),
        has_disclosure: disclosure::has(&body),
        body,
        created_at: created,
        edited_at: (updated > created).then_some(updated),
        url: c
            .links
            .as_ref()
            .and_then(|l| l.html.as_ref())
            .and_then(|h| h.href.clone())
            .unwrap_or_default(),
        parent_id: c
            .parent
            .as_ref()
            .and_then(|p| p.id)
            .map(|id| id.to_string()),
    }
}

/// Commit the comment was made on: the first hash of `links.code.href`
/// (`.../diff/{a}..{b}?path=`) that is not the PR's destination commit.
pub fn comment_anchor(c: &WireComment, base_sha: &str) -> Option<String> {
    let href = c.links.as_ref()?.code.as_ref()?.href.as_deref()?;
    let range = href.split("/diff/").nth(1)?.split('?').next()?;
    range
        .split("..")
        .filter(|h| !h.is_empty())
        .find(|h| !same_sha(h, base_sha))
        .map(str::to_owned)
}

fn thread_shape(i: &WireInline) -> (DiffSide, Option<u32>, Option<u32>) {
    match (i.to, i.from) {
        (Some(to), _) => (DiffSide::Right, Some(to), i.start_to),
        (None, Some(from)) => (DiffSide::Left, Some(from), i.start_from),
        (None, None) => (DiffSide::Right, None, None),
    }
}

/// A thread plus the commit its root comment was made on (when the API says).
#[derive(Debug, Clone, PartialEq)]
pub struct AnchoredThread {
    pub thread: Thread,
    pub anchor: Option<String>,
}

/// Splits comments into PR-level comments and inline threads. Deleted and
/// pending comments are hidden. Replies join the thread of their root comment;
/// a root without `inline` makes its replies PR-level comments.
pub fn build_threads(
    comments: &[WireComment],
    viewer_id: Option<&str>,
    base_sha: &str,
) -> (Vec<Comment>, Vec<AnchoredThread>) {
    let by_id: HashMap<u64, &WireComment> = comments
        .iter()
        .filter_map(|c| c.id.map(|id| (id, c)))
        .collect();
    let root_of = |c: &WireComment| -> u64 {
        let mut id = c.id.unwrap_or_default();
        let mut cur = c;
        for _ in 0..64 {
            match cur.parent.as_ref().and_then(|p| p.id) {
                Some(pid) => {
                    id = pid;
                    match by_id.get(&pid) {
                        Some(next) => cur = next,
                        None => break,
                    }
                }
                None => break,
            }
        }
        id
    };

    let mut pr_comments = Vec::new();
    let mut order: Vec<u64> = Vec::new();
    let mut buckets: HashMap<u64, Vec<&WireComment>> = HashMap::new();
    for c in comments {
        if c.deleted == Some(true) || c.pending == Some(true) {
            continue;
        }
        let root = root_of(c);
        let root_inline = by_id
            .get(&root)
            .and_then(|r| r.inline.as_ref())
            .or(c.inline.as_ref());
        if root_inline.is_some_and(|i| i.path.is_some()) {
            buckets
                .entry(root)
                .or_insert_with(|| {
                    order.push(root);
                    Vec::new()
                })
                .push(c);
        } else {
            pr_comments.push(map_comment(c, CommentKind::Issue, viewer_id));
        }
    }

    let mut threads = Vec::new();
    for root in order {
        let members = &buckets[&root];
        let root_c = by_id.get(&root).copied().unwrap_or(members[0]);
        let inline = root_c
            .inline
            .as_ref()
            .or(members[0].inline.as_ref())
            .cloned()
            .unwrap_or_default();
        let (side, line, start_line) = thread_shape(&inline);
        threads.push(AnchoredThread {
            anchor: comment_anchor(root_c, base_sha),
            thread: Thread {
                id: root.to_string(),
                path: inline.path.clone().unwrap_or_default(),
                line,
                start_line,
                original_line: None,
                original_start_line: None,
                side,
                outdated: false,
                resolved: root_c.resolution.as_ref().is_some_and(|r| !r.is_null()),
                comments: members
                    .iter()
                    .map(|c| map_comment(c, CommentKind::Review, viewer_id))
                    .collect(),
            },
        });
    }
    (pr_comments, threads)
}

/// Local outdated rule (spec 6.4): the thread keeps its line as `original_line`
/// and loses `line` when its path changed since the anchor commit. File
/// comments (no line) are never outdated.
pub fn mark_outdated(t: &mut Thread, changed_paths: &[String]) {
    if t.line.is_some() && changed_paths.contains(&t.path) {
        t.original_line = t.line.take();
        t.original_start_line = t.start_line.take();
        t.outdated = true;
    }
}

// ---- checks, commits ----

pub fn check_state(s: Option<&str>) -> CheckState {
    match s {
        Some("SUCCESSFUL") => CheckState::Pass,
        Some("FAILED") => CheckState::Fail,
        Some("INPROGRESS") => CheckState::Pending,
        _ => CheckState::Neutral,
    }
}

pub fn map_check(s: &WireStatus) -> Check {
    let state = check_state(s.state.as_deref());
    Check {
        name: s
            .name
            .clone()
            .or_else(|| s.key.clone())
            .unwrap_or_else(|| "status".to_owned()),
        kind: CheckKind::Status,
        state,
        required: false,
        url: s.url.clone(),
        started_at: s.created_on.as_deref().map(|d| ts(Some(d))),
        completed_at: (state != CheckState::Pending)
            .then(|| s.updated_on.as_deref().map(|d| ts(Some(d))))
            .flatten(),
        workflow: None,
    }
}

pub fn ci_state(checks: &[Check]) -> CiState {
    if checks.iter().any(|c| c.state == CheckState::Fail) {
        CiState::Failure
    } else if checks.iter().any(|c| c.state == CheckState::Pending) {
        CiState::Pending
    } else if checks.iter().any(|c| c.state == CheckState::Pass) {
        CiState::Success
    } else {
        CiState::None
    }
}

pub fn map_commit(c: &WireCommit) -> CommitInfo {
    let who = c.author.as_ref();
    CommitInfo {
        oid: c.hash.clone().unwrap_or_default(),
        headline: c
            .message
            .as_deref()
            .and_then(|m| m.lines().next())
            .unwrap_or_default()
            .to_owned(),
        author: who
            .and_then(|a| a.user.as_ref())
            .and_then(|u| u.nickname.clone().or(u.display_name.clone()))
            .or_else(|| who.and_then(|a| a.raw.clone()))
            .unwrap_or_default(),
        committed_at: ts(c.date.as_deref()),
    }
}

// ---- files ----

fn file_status(s: Option<&str>) -> FileStatus {
    match s {
        Some("added") => FileStatus::Added,
        Some("removed") => FileStatus::Removed,
        Some("modified") => FileStatus::Modified,
        Some("renamed") => FileStatus::Renamed,
        _ => FileStatus::Changed,
    }
}

/// Paths of a diffstat entry (new first, then old when it differs).
pub fn diffstat_paths(d: &WireDiffstat) -> Vec<String> {
    let new = d.new.as_ref().and_then(|p| p.path.clone());
    let old = d.old.as_ref().and_then(|p| p.path.clone());
    let mut v = Vec::new();
    if let Some(n) = new.clone() {
        v.push(n);
    }
    if let Some(o) = old
        && Some(&o) != new.as_ref()
    {
        v.push(o);
    }
    v
}

/// One diffstat entry as a lazy file: the patch is fetched when the file opens.
pub fn map_diffstat(d: &WireDiffstat) -> Option<FileDiff> {
    let new = d.new.as_ref().and_then(|p| p.path.clone());
    let old = d.old.as_ref().and_then(|p| p.path.clone());
    let path = new.clone().or_else(|| old.clone())?;
    let status = file_status(d.status.as_deref());
    let additions = clamp(d.lines_added.unwrap_or(0));
    let deletions = clamp(d.lines_removed.unwrap_or(0));
    Some(FileDiff {
        old_path: old.filter(|o| *o != path),
        noise: noise_kind(&path, status, additions, deletions),
        is_test: is_test_path(&path),
        path,
        status,
        additions,
        deletions,
        patch: None,
        binary: false,
        truncated: false,
        viewed: ViewedState::Unviewed,
        blob_sha: None,
        lazy: true,
        too_large: false,
    })
}

/// Hunks of a git diff: everything from the first `@@` line on. Binary diffs
/// give `None`.
pub fn patch_hunks(diff: &str) -> (Option<String>, bool) {
    let head: &str = diff.split("\n@@").next().unwrap_or(diff);
    if head.contains("Binary files") || head.contains("GIT binary patch") {
        return (None, true);
    }
    let start = if diff.starts_with("@@") {
        Some(0)
    } else {
        diff.find("\n@@").map(|i| i + 1)
    };
    (start.map(|i| diff[i..].to_owned()), false)
}

/// Added and removed lines of a hunks-only patch.
pub fn count_lines(patch: &str) -> (u32, u32) {
    let (mut add, mut del) = (0u32, 0u32);
    for l in patch.lines() {
        if l.starts_with('+') && !l.starts_with("+++") {
            add += 1;
        } else if l.starts_with('-') && !l.starts_with("---") {
            del += 1;
        }
    }
    (add, del)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn comment(v: serde_json::Value) -> WireComment {
        serde_json::from_value(v).unwrap()
    }

    fn pr_between(src: Option<&str>, dst: Option<&str>) -> WirePr {
        let end = |n: Option<&str>| match n {
            Some(n) => json!({ "repository": { "full_name": n } }),
            None => json!({}),
        };
        serde_json::from_value(json!({ "id": 1, "source": end(src), "destination": end(dst) }))
            .unwrap()
    }

    #[test]
    fn fork_pr_is_external_same_repo_is_not() {
        assert!(is_external(&pr_between(
            Some("fork-user/api"),
            Some("ws/api")
        )));
        assert!(!is_external(&pr_between(Some("ws/api"), Some("ws/api"))));
        assert!(!is_external(&pr_between(Some("WS/api"), Some("ws/API"))));
        // Source repo gone (deleted fork) or not sent: not flagged.
        assert!(!is_external(&pr_between(None, Some("ws/api"))));
        assert!(!is_external(&pr_between(Some("ws/api"), None)));
    }

    #[test]
    fn mapped_summary_carries_the_external_flag() {
        let pr = pr_between(Some("fork-user/api"), Some("ws/api"));
        let s = map_summary(&pr, None, None, vec![], Extras::default()).unwrap();
        assert!(s.external_contributor);
        let pr = pr_between(Some("ws/api"), Some("ws/api"));
        let s = map_summary(&pr, None, None, vec![], Extras::default()).unwrap();
        assert!(!s.external_contributor);
    }

    #[test]
    fn same_sha_is_a_prefix_match() {
        assert!(same_sha(
            "a1b2c3d4e5f6",
            "a1b2c3d4e5f60000000000000000000000000000"
        ));
        assert!(!same_sha("a1b2c3", "b1b2c3"));
        assert!(!same_sha("", "abc"));
    }

    #[test]
    fn thread_sides_and_ranges() {
        let i = WireInline {
            path: Some("p".into()),
            from: Some(8),
            to: Some(9),
            ..Default::default()
        };
        assert_eq!(thread_shape(&i), (DiffSide::Right, Some(9), None));
        let i = WireInline {
            path: Some("p".into()),
            from: Some(7),
            ..Default::default()
        };
        assert_eq!(thread_shape(&i), (DiffSide::Left, Some(7), None));
        let i = WireInline {
            path: Some("p".into()),
            start_to: Some(18),
            to: Some(22),
            ..Default::default()
        };
        assert_eq!(thread_shape(&i), (DiffSide::Right, Some(22), Some(18)));
    }

    #[test]
    fn anchor_skips_the_destination_commit() {
        let c = comment(json!({"id": 1, "links": {"code": {"href":
            "https://api.bitbucket.org/2.0/repositories/w/r/diff/9f8e7d6c5b4a..0f1e2d3c4b5a?path=x"}}}));
        assert_eq!(
            comment_anchor(&c, "0f1e2d3c4b5a").as_deref(),
            Some("9f8e7d6c5b4a")
        );
        assert_eq!(
            comment_anchor(&c, "9f8e7d6c5b4a").as_deref(),
            Some("0f1e2d3c4b5a")
        );
        assert_eq!(comment_anchor(&comment(json!({"id": 2})), "x"), None);
    }

    #[test]
    fn replies_join_their_root_and_deleted_are_hidden() {
        let cs = vec![
            comment(json!({"id": 1, "content": {"raw": "pr"}})),
            comment(json!({"id": 2, "parent": {"id": 1}, "content": {"raw": "reply"}})),
            comment(
                json!({"id": 3, "inline": {"path": "a.rs", "to": 4}, "content": {"raw": "root"}}),
            ),
            comment(
                json!({"id": 4, "parent": {"id": 3}, "inline": {"path": "a.rs", "to": 4},
                "content": {"raw": "r"}}),
            ),
            comment(json!({"id": 5, "deleted": true, "inline": {"path": "a.rs", "to": 9}})),
            comment(
                json!({"id": 6, "inline": {"path": "b.rs"}, "resolution": {"type": "x"},
                "content": {"raw": "file"}}),
            ),
        ];
        let (pr, threads) = build_threads(&cs, None, "");
        assert_eq!(
            pr.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["1", "2"]
        );
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[0].thread.id, "3");
        assert_eq!(threads[0].thread.comments.len(), 2);
        assert_eq!(threads[1].thread.line, None);
        assert!(threads[1].thread.resolved);
    }

    #[test]
    fn outdated_moves_the_line() {
        let mut t = Thread {
            id: "1".into(),
            path: "a.rs".into(),
            line: Some(5),
            start_line: Some(3),
            original_line: None,
            original_start_line: None,
            side: DiffSide::Right,
            outdated: false,
            resolved: false,
            comments: vec![],
        };
        mark_outdated(&mut t, &["b.rs".into()]);
        assert!(!t.outdated);
        mark_outdated(&mut t, &["a.rs".into()]);
        assert!(t.outdated && t.line.is_none());
        assert_eq!((t.original_line, t.original_start_line), (Some(5), Some(3)));
    }

    #[test]
    fn patch_hunks_strip_the_header_and_spot_binary() {
        let d =
            "diff --git a/x b/x\nindex 1..2 100644\n--- a/x\n+++ b/x\n@@ -1 +1,2 @@\n-a\n+b\n+c\n";
        let (p, bin) = patch_hunks(d);
        assert!(!bin);
        let p = p.unwrap();
        assert!(p.starts_with("@@"));
        assert_eq!(count_lines(&p), (2, 1));
        let (p, bin) = patch_hunks("diff --git a/x b/x\nBinary files a/x and b/x differ\n");
        assert!(bin && p.is_none());
    }
}
