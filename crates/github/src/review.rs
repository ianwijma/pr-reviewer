//! Review read side (M2 spec 5.3): PR detail, changed files, compare and the
//! native viewed state, mapped to the unified model.

use std::collections::HashMap;

use jiff::Timestamp;
use prr_core::model::{
    Author, Caps, Check, CheckKind, CheckState, Comment, CommentKind, CommitInfo, DiffSide,
    FileDiff, FileStatus, LinkedIssue, Mergeable, PrDetail, PrRef, ReviewInfo, Reviewer,
    ReviewerState, Thread, ViewedState,
};
use prr_core::noise;
use prr_forge::{ForgeError, ForgeResult};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::client::GitHubClient;
use crate::inbox::{ActorNode, LoginNode, Nodes, OidNode, PrNode};
use crate::mapping::{is_bot, map_summary, review_decision};

const PR_DETAIL: &str = concat!(
    include_str!("queries/pr_detail.graphql"),
    "\n",
    include_str!("queries/review_thread.graphql")
);
const PR_THREADS_PAGE: &str = concat!(
    include_str!("queries/pr_threads_page.graphql"),
    "\n",
    include_str!("queries/review_thread.graphql")
);
const PR_VIEWED_FILES: &str = include_str!("queries/pr_viewed_files.graphql");
const MARK_VIEWED: &str = include_str!("queries/mark_viewed.graphql");
const UNMARK_VIEWED: &str = include_str!("queries/unmark_viewed.graphql");

/// REST page size and page cap: 3,000 files, the most GitHub lists.
const FILES_PER_PAGE: usize = 100;
const MAX_FILE_PAGES: usize = 30;
const MAX_THREAD_PAGES: usize = 20;
const DISCLOSURE: &str = "Posted with prr";

/// `owner`, `repo` and shas go into URL paths: only plain names pass.
pub(crate) fn plain(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && s != ".."
}

pub(crate) fn check_ref(pr: &PrRef) -> ForgeResult<()> {
    if plain(&pr.owner) && plain(&pr.repo) {
        Ok(())
    } else {
        Err(ForgeError::NotFound)
    }
}

// ---- raw GraphQL nodes ----

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    #[serde(default)]
    has_next_page: bool,
    #[serde(default)]
    end_cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DetailNode {
    url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    mergeable: Option<String>,
    #[serde(default)]
    merge_state_status: Option<String>,
    head_ref_name: String,
    base_ref_name: String,
    head_ref_oid: String,
    base_ref_oid: String,
    changed_files: u32,
    #[serde(default)]
    review_decision: Option<String>,
    #[serde(default)]
    closing_issues_references: Option<Nodes<IssueNode>>,
    #[serde(default)]
    review_requests: Option<Nodes<RequestNode>>,
    #[serde(default)]
    latest_reviews: Option<Nodes<LatestReview>>,
    #[serde(default)]
    my_reviews: Option<Nodes<LatestReview>>,
    #[serde(default)]
    reviews: Option<Nodes<ReviewNode>>,
    #[serde(default)]
    comments: Option<Nodes<CommentNode>>,
    #[serde(default)]
    commit_list: Option<Nodes<CommitListNode>>,
    #[serde(default)]
    review_threads: Option<ThreadConn>,
    #[serde(default)]
    commits: Option<Nodes<RollupCommit>>,
}

#[derive(Debug, Deserialize)]
struct IssueNode {
    number: u32,
    title: String,
    url: String,
    state: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RequestNode {
    #[serde(default)]
    requested_reviewer: Option<Requested>,
}

#[derive(Debug, Deserialize)]
struct Requested {
    #[serde(default)]
    login: Option<String>,
    #[serde(default)]
    slug: Option<String>,
    #[serde(rename = "__typename", default)]
    typename: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LatestReview {
    #[serde(default)]
    author: Option<ActorNode>,
    state: String,
    #[serde(default)]
    commit: Option<OidNode>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewNode {
    id: String,
    state: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    submitted_at: Option<Timestamp>,
    #[serde(default)]
    author: Option<LoginNode>,
    #[serde(default)]
    commit: Option<OidNode>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommentNode {
    id: String,
    #[serde(default)]
    body: Option<String>,
    created_at: Timestamp,
    #[serde(default)]
    last_edited_at: Option<Timestamp>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    author: Option<ActorNode>,
}

#[derive(Debug, Deserialize)]
struct CommitListNode {
    commit: CommitListInner,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommitListInner {
    oid: String,
    #[serde(default)]
    message_headline: String,
    committed_date: Timestamp,
    #[serde(default)]
    author: Option<GitActor>,
}

#[derive(Debug, Deserialize)]
struct GitActor {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    user: Option<LoginNode>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadConn {
    #[serde(default)]
    page_info: PageInfo,
    #[serde(default)]
    nodes: Vec<Option<ThreadNode>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadNode {
    id: String,
    #[serde(default)]
    is_resolved: bool,
    #[serde(default)]
    is_outdated: bool,
    path: String,
    #[serde(default)]
    line: Option<u32>,
    #[serde(default)]
    start_line: Option<u32>,
    #[serde(default)]
    original_line: Option<u32>,
    #[serde(default)]
    original_start_line: Option<u32>,
    #[serde(default)]
    diff_side: Option<String>,
    #[serde(default)]
    comments: Option<Nodes<CommentNode>>,
}

#[derive(Debug, Deserialize)]
struct RollupCommit {
    commit: RollupInner,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RollupInner {
    #[serde(default)]
    status_check_rollup: Option<Rollup>,
}

#[derive(Debug, Deserialize)]
struct Rollup {
    #[serde(default)]
    contexts: Option<Nodes<ContextNode>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ContextNode {
    #[serde(rename = "__typename", default)]
    typename: String,
    // CheckRun
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    conclusion: Option<String>,
    #[serde(default)]
    details_url: Option<String>,
    #[serde(default)]
    started_at: Option<Timestamp>,
    #[serde(default)]
    completed_at: Option<Timestamp>,
    #[serde(default)]
    check_suite: Option<CheckSuite>,
    // StatusContext
    #[serde(default)]
    context: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    target_url: Option<String>,
    #[serde(default)]
    created_at: Option<Timestamp>,
    #[serde(default)]
    is_required: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckSuite {
    #[serde(default)]
    workflow_run: Option<WorkflowRun>,
}

#[derive(Debug, Deserialize)]
struct WorkflowRun {
    #[serde(default)]
    workflow: Option<NamedNode>,
}

#[derive(Debug, Deserialize)]
struct NamedNode {
    name: String,
}

fn items<T>(n: &Option<Nodes<T>>) -> impl DoubleEndedIterator<Item = &T> {
    n.iter().flat_map(|n| n.nodes.iter().flatten())
}

// ---- mapping ----

fn author(a: Option<&ActorNode>) -> Author {
    match a {
        Some(a) => Author {
            login: a.login.clone(),
            is_bot: is_bot(a.typename.as_deref(), &a.login),
            avatar_url: a.avatar_url.clone(),
            display_name: None,
            id: None,
        },
        None => Author {
            login: "ghost".to_owned(),
            is_bot: false,
            avatar_url: None,
            display_name: None,
            id: None,
        },
    }
}

fn map_comment(c: &CommentNode, viewer: &str, kind: CommentKind) -> Comment {
    let a = author(c.author.as_ref());
    let body = c.body.clone().unwrap_or_default();
    Comment {
        id: c.id.clone(),
        kind,
        is_mine: a.login.eq_ignore_ascii_case(viewer),
        has_disclosure: body.contains(DISCLOSURE),
        author: a,
        body,
        created_at: c.created_at,
        edited_at: c.last_edited_at,
        url: c.url.clone().unwrap_or_default(),
        parent_id: None,
    }
}

fn map_thread(t: &ThreadNode, viewer: &str) -> Option<Thread> {
    let comments: Vec<Comment> = items(&t.comments)
        .map(|c| map_comment(c, viewer, CommentKind::Review))
        .collect();
    if comments.is_empty() {
        return None;
    }
    Some(Thread {
        id: t.id.clone(),
        path: t.path.clone(),
        line: t.line,
        start_line: t.start_line,
        original_line: t.original_line,
        original_start_line: t.original_start_line,
        side: if t.diff_side.as_deref() == Some("LEFT") {
            DiffSide::Left
        } else {
            DiffSide::Right
        },
        outdated: t.is_outdated,
        resolved: t.is_resolved,
        comments,
    })
}

/// A submitted review state. `PENDING` and unknown states are not reviews yet.
fn review_state(s: &str) -> Option<ReviewerState> {
    match s {
        "APPROVED" => Some(ReviewerState::Approved),
        "CHANGES_REQUESTED" => Some(ReviewerState::ChangesRequested),
        "COMMENTED" => Some(ReviewerState::Commented),
        "DISMISSED" => Some(ReviewerState::Dismissed),
        _ => None,
    }
}

pub(crate) fn check_run_state(status: Option<&str>, conclusion: Option<&str>) -> CheckState {
    if status != Some("COMPLETED") {
        return CheckState::Pending;
    }
    match conclusion {
        Some("SUCCESS") => CheckState::Pass,
        Some("FAILURE" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE") => {
            CheckState::Fail
        }
        Some("SKIPPED") => CheckState::Skipped,
        _ => CheckState::Neutral,
    }
}

pub(crate) fn status_context_state(state: Option<&str>) -> CheckState {
    match state {
        Some("SUCCESS") => CheckState::Pass,
        Some("FAILURE" | "ERROR") => CheckState::Fail,
        _ => CheckState::Pending,
    }
}

fn map_check(c: &ContextNode) -> Option<Check> {
    match c.typename.as_str() {
        "CheckRun" => Some(Check {
            name: c.name.clone()?,
            kind: CheckKind::CheckRun,
            state: check_run_state(c.status.as_deref(), c.conclusion.as_deref()),
            required: c.is_required.unwrap_or(false),
            url: c.details_url.clone(),
            started_at: c.started_at,
            completed_at: c.completed_at,
            workflow: c
                .check_suite
                .as_ref()
                .and_then(|s| s.workflow_run.as_ref())
                .and_then(|r| r.workflow.as_ref())
                .map(|w| w.name.clone()),
        }),
        "StatusContext" => Some(Check {
            name: c.context.clone()?,
            kind: CheckKind::Status,
            state: status_context_state(c.state.as_deref()),
            required: c.is_required.unwrap_or(false),
            url: c.target_url.clone(),
            started_at: c.created_at,
            completed_at: None,
            workflow: None,
        }),
        _ => None,
    }
}

/// Checks of a `contexts` connection value (`{nodes: [...]}`), as the detail
/// query reads them. Unknown node types are skipped.
pub(crate) fn map_contexts(v: &Value) -> Vec<Check> {
    serde_json::from_value::<Nodes<ContextNode>>(v.clone())
        .map(|n| n.nodes.iter().flatten().filter_map(map_check).collect())
        .unwrap_or_default()
}

/// Requested reviewers without a review are `requested`; everyone else shows
/// the state of their latest review.
fn map_reviewers(d: &DetailNode, viewer: &str) -> Vec<Reviewer> {
    let mut out: Vec<Reviewer> = Vec::new();
    for r in items(&d.latest_reviews) {
        let (Some(a), Some(state)) = (r.author.as_ref(), review_state(&r.state)) else {
            continue;
        };
        if out.iter().any(|o| o.login.eq_ignore_ascii_case(&a.login)) {
            continue;
        }
        out.push(Reviewer {
            is_bot: is_bot(a.typename.as_deref(), &a.login),
            is_me: a.login.eq_ignore_ascii_case(viewer),
            login: a.login.clone(),
            state,
        });
    }
    for req in items(&d.review_requests) {
        let Some(r) = req.requested_reviewer.as_ref() else {
            continue;
        };
        let Some(login) = r.login.clone().or_else(|| r.slug.clone()) else {
            continue;
        };
        if out.iter().any(|o| o.login.eq_ignore_ascii_case(&login)) {
            continue;
        }
        out.push(Reviewer {
            is_bot: is_bot(r.typename.as_deref(), &login),
            is_me: login.eq_ignore_ascii_case(viewer),
            login,
            state: ReviewerState::Requested,
        });
    }
    out
}

/// Commit of the viewer's newest submitted review, the interdiff base.
fn my_last_review_sha(d: &DetailNode, viewer: &str) -> Option<String> {
    if let Some(oid) = items(&d.my_reviews)
        .rfind(|r| review_state(&r.state).is_some())
        .and_then(|r| r.commit.as_ref())
    {
        return Some(oid.oid.clone());
    }
    let mine = |login: Option<&str>| login.is_some_and(|l| l.eq_ignore_ascii_case(viewer));
    if let Some(r) = items(&d.latest_reviews).find(|r| {
        review_state(&r.state).is_some() && mine(r.author.as_ref().map(|a| a.login.as_str()))
    }) {
        return r.commit.as_ref().map(|c| c.oid.clone());
    }
    items(&d.reviews)
        .rfind(|r| {
            review_state(&r.state).is_some() && mine(r.author.as_ref().map(|a| a.login.as_str()))
        })
        .and_then(|r| r.commit.as_ref().map(|c| c.oid.clone()))
}

fn map_detail(
    pr: &PrRef,
    node_json: &Value,
    viewer: &str,
    extra_threads: Vec<Thread>,
    viewer_permission: Option<&str>,
) -> ForgeResult<PrDetail> {
    let decode = |e: serde_json::Error| ForgeError::Decode(e.to_string());
    let pr_node: PrNode = serde_json::from_value(node_json.clone()).map_err(decode)?;
    let d: DetailNode = serde_json::from_value(node_json.clone()).map_err(decode)?;
    let node_id = node_json
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| ForgeError::Decode("missing PR id".into()))?
        .to_owned();
    let summary = map_summary(&pr_node, &pr.host, viewer)?;

    let mut threads: Vec<Thread> = d
        .review_threads
        .iter()
        .flat_map(|c| c.nodes.iter().flatten())
        .filter_map(|t| map_thread(t, viewer))
        .collect();
    threads.extend(extra_threads);

    let checks: Vec<Check> = d
        .commits
        .iter()
        .flat_map(|c| c.nodes.iter().flatten())
        .next_back()
        .and_then(|c| c.commit.status_check_rollup.as_ref())
        .into_iter()
        .flat_map(|r| items(&r.contexts))
        .filter_map(map_check)
        .collect();

    let reviews: Vec<ReviewInfo> = items(&d.reviews)
        .filter_map(|r| {
            Some(ReviewInfo {
                id: r.id.clone(),
                author: r
                    .author
                    .as_ref()
                    .map_or_else(|| "ghost".to_owned(), |a| a.login.clone()),
                state: review_state(&r.state)?,
                body: r.body.clone().unwrap_or_default(),
                submitted_at: r.submitted_at,
                commit_oid: r.commit.as_ref().map(|c| c.oid.clone()),
            })
        })
        .collect();

    Ok(PrDetail {
        node_id,
        body: d.body.clone().unwrap_or_default(),
        head_ref: d.head_ref_name.clone(),
        source_repo: None,
        base_ref: d.base_ref_name.clone(),
        head_sha: d.head_ref_oid.clone(),
        base_sha: d.base_ref_oid.clone(),
        mergeable: match d.mergeable.as_deref() {
            Some("MERGEABLE") => Mergeable::Mergeable,
            Some("CONFLICTING") => Mergeable::Conflicting,
            _ => Mergeable::Unknown,
        },
        merge_state: d
            .merge_state_status
            .as_deref()
            .unwrap_or("unknown")
            .to_lowercase(),
        review_decision: d
            .review_decision
            .as_deref()
            .map(|s| review_decision(Some(s))),
        reviewers: map_reviewers(&d, viewer),
        commits: items(&d.commit_list)
            .map(|c| CommitInfo {
                oid: c.commit.oid.clone(),
                headline: c.commit.message_headline.clone(),
                author: c
                    .commit
                    .author
                    .as_ref()
                    .and_then(|a| a.user.as_ref().map(|u| u.login.clone()).or(a.name.clone()))
                    .unwrap_or_default(),
                committed_at: c.commit.committed_date,
            })
            .collect(),
        reviews,
        comments: items(&d.comments)
            .map(|c| map_comment(c, viewer, CommentKind::Issue))
            .collect(),
        threads,
        checks,
        linked_issues: items(&d.closing_issues_references)
            .map(|i| LinkedIssue {
                number: i.number,
                title: i.title.clone(),
                url: i.url.clone(),
                state: i.state.to_lowercase(),
            })
            .collect(),
        my_last_review_sha: my_last_review_sha(&d, viewer),
        changed_files: d.changed_files,
        url: d.url.clone(),
        viewer: viewer.to_owned(),
        can_dismiss: matches!(viewer_permission, Some("WRITE" | "MAINTAIN" | "ADMIN")),
        // The adapter fills the real caps; the server fills local tags.
        caps: Caps::default(),
        tasks: vec![],
        task_count: 0,
        local_tags: vec![],
        risk: prr_core::risk::assess_summary(&summary),
        summary,
    })
}

// ---- detail ----

/// Detail of one PR, fresh. Only the first page of reviews, comments and
/// commits is read (the newest 50 reviews, the first 100 comments and
/// commits, the first 100 checks); review threads are paged to the end.
pub async fn get_pr(
    client: &GitHubClient,
    pr: &PrRef,
    viewer_login: &str,
) -> ForgeResult<PrDetail> {
    check_ref(pr)?;
    let vars = json!({
        "owner": pr.owner, "name": pr.repo, "number": pr.number,
        "viewerLogin": viewer_login,
    });
    let resp = client.graphql(PR_DETAIL, vars).await?;
    let data = resp
        .data
        .ok_or_else(|| ForgeError::Decode("empty GraphQL response".into()))?;
    let node = data
        .pointer("/repository/pullRequest")
        .filter(|v| !v.is_null())
        .ok_or(ForgeError::NotFound)?;
    let viewer = data
        .pointer("/viewer/login")
        .and_then(Value::as_str)
        .unwrap_or(viewer_login)
        .to_owned();

    // Remaining thread pages.
    let first: ThreadConn = node
        .get("reviewThreads")
        .map(|v| serde_json::from_value(v.clone()))
        .transpose()
        .map_err(|e| ForgeError::Decode(e.to_string()))?
        .unwrap_or_default();
    let mut page = first.page_info;
    let mut extra: Vec<Thread> = Vec::new();
    let mut rounds = 0;
    while page.has_next_page && rounds < MAX_THREAD_PAGES {
        rounds += 1;
        let Some(cursor) = page.end_cursor.take() else {
            break;
        };
        let resp = client
            .graphql(
                PR_THREADS_PAGE,
                json!({"owner": pr.owner, "name": pr.repo, "number": pr.number, "after": cursor}),
            )
            .await?;
        let conn: ThreadConn = resp
            .data
            .as_ref()
            .and_then(|d| d.pointer("/repository/pullRequest/reviewThreads"))
            .filter(|v| !v.is_null())
            .map(|v| serde_json::from_value(v.clone()))
            .transpose()
            .map_err(|e| ForgeError::Decode(e.to_string()))?
            .ok_or(ForgeError::NotFound)?;
        extra.extend(
            conn.nodes
                .iter()
                .flatten()
                .filter_map(|t| map_thread(t, &viewer)),
        );
        page = conn.page_info;
    }
    let permission = data
        .pointer("/repository/viewerPermission")
        .and_then(Value::as_str);
    map_detail(pr, node, &viewer, extra, permission)
}

// ---- files ----

fn file_status(s: &str) -> FileStatus {
    match s {
        "added" => FileStatus::Added,
        "removed" => FileStatus::Removed,
        "renamed" => FileStatus::Renamed,
        "copied" => FileStatus::Copied,
        "modified" => FileStatus::Modified,
        _ => FileStatus::Changed,
    }
}

fn count(v: &Value, key: &str) -> u32 {
    v.get(key)
        .and_then(Value::as_u64)
        .map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX))
}

/// One REST file entry. Viewed state is filled by the caller.
pub(crate) fn map_rest_file(v: &Value) -> Option<FileDiff> {
    let path = v.get("filename").and_then(Value::as_str)?.to_owned();
    let status = file_status(v.get("status").and_then(Value::as_str).unwrap_or("changed"));
    let additions = count(v, "additions");
    let deletions = count(v, "deletions");
    let changes = v
        .get("changes")
        .and_then(Value::as_u64)
        .map_or(additions.saturating_add(deletions), |n| {
            u32::try_from(n).unwrap_or(u32::MAX)
        });
    let patch = v
        .get("patch")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|p| !p.is_empty());
    // GitHub omits the patch of binary files (no changes counted) and of
    // diffs it finds too large (changes counted). A rename or copy without
    // edits has no patch either, but is not binary.
    let truncated = patch.is_none() && changes > 0;
    let binary = patch.is_none()
        && changes == 0
        && !matches!(status, FileStatus::Renamed | FileStatus::Copied);
    Some(FileDiff {
        noise: noise::noise_kind(&path, status, additions, deletions),
        is_test: noise::is_test_path(&path),
        old_path: v
            .get("previous_filename")
            .and_then(Value::as_str)
            .map(str::to_owned),
        status,
        additions,
        deletions,
        patch,
        binary,
        truncated,
        viewed: ViewedState::Unviewed,
        blob_sha: v.get("sha").and_then(Value::as_str).map(str::to_owned),
        lazy: false,
        too_large: false,
        path,
    })
}

/// Changed files at the current head, REST, up to 3,000, with GraphQL viewed
/// state merged in by path.
pub async fn list_files(client: &GitHubClient, pr: &PrRef) -> ForgeResult<Vec<FileDiff>> {
    check_ref(pr)?;
    let mut files: Vec<FileDiff> = Vec::new();
    for page in 1..=MAX_FILE_PAGES {
        let (v, _) = client
            .get_path(&format!(
                "/repos/{}/{}/pulls/{}/files?per_page={FILES_PER_PAGE}&page={page}",
                pr.owner, pr.repo, pr.number
            ))
            .await?;
        let arr = v
            .as_array()
            .ok_or_else(|| ForgeError::Decode("files: expected array".into()))?;
        files.extend(arr.iter().filter_map(map_rest_file));
        if arr.len() < FILES_PER_PAGE {
            break;
        }
    }
    let viewed = viewed_states(client, pr).await?;
    for f in &mut files {
        if let Some(s) = viewed.get(&f.path) {
            f.viewed = *s;
        }
    }
    Ok(files)
}

fn viewed_state(s: &str) -> ViewedState {
    match s {
        "VIEWED" => ViewedState::Viewed,
        "DISMISSED" => ViewedState::Dismissed,
        _ => ViewedState::Unviewed,
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ViewedNode {
    path: String,
    #[serde(default)]
    viewer_viewed_state: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ViewedConn {
    #[serde(default)]
    page_info: PageInfo,
    #[serde(default)]
    nodes: Vec<Option<ViewedNode>>,
}

async fn viewed_states(
    client: &GitHubClient,
    pr: &PrRef,
) -> ForgeResult<HashMap<String, ViewedState>> {
    let mut out = HashMap::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_FILE_PAGES {
        let resp = client
            .graphql(
                PR_VIEWED_FILES,
                json!({"owner": pr.owner, "name": pr.repo, "number": pr.number, "after": after}),
            )
            .await?;
        let conn: ViewedConn = resp
            .data
            .as_ref()
            .and_then(|d| d.pointer("/repository/pullRequest/files"))
            .filter(|v| !v.is_null())
            .map(|v| serde_json::from_value(v.clone()))
            .transpose()
            .map_err(|e| ForgeError::Decode(e.to_string()))?
            .ok_or(ForgeError::NotFound)?;
        for n in conn.nodes.into_iter().flatten() {
            out.insert(
                n.path,
                viewed_state(n.viewer_viewed_state.as_deref().unwrap_or("UNVIEWED")),
            );
        }
        if !conn.page_info.has_next_page {
            break;
        }
        after = conn.page_info.end_cursor;
        if after.is_none() {
            break;
        }
    }
    Ok(out)
}

// ---- compare ----

/// Files changed between two commits and the compare status (`ahead`,
/// `diverged`, ...). One request: GitHub lists up to 300 files in it. An
/// unknown commit is `NotFound`.
pub async fn compare(
    client: &GitHubClient,
    pr: &PrRef,
    from_sha: &str,
    to_sha: &str,
) -> ForgeResult<(Vec<FileDiff>, String)> {
    check_ref(pr)?;
    if !plain(from_sha) || !plain(to_sha) {
        return Err(ForgeError::NotFound);
    }
    let (v, _) = client
        .get_path(&format!(
            "/repos/{}/{}/compare/{from_sha}...{to_sha}",
            pr.owner, pr.repo
        ))
        .await
        .map_err(|e| match e {
            // GitHub answers 422 for a sha it cannot resolve in some cases.
            ForgeError::Http { status: 422, .. } => ForgeError::NotFound,
            other => other,
        })?;
    let status = v
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_owned();
    let files = v
        .get("files")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(map_rest_file).collect())
        .unwrap_or_default();
    Ok((files, status))
}

// ---- viewed write ----

/// Mark or unmark a file; the state is read back from the mutation result
/// (falls back to the requested state when the file is not in its first 100).
pub async fn set_viewed(
    client: &GitHubClient,
    pr_node_id: &str,
    path: &str,
    viewed: bool,
) -> ForgeResult<ViewedState> {
    let (query, field) = if viewed {
        (MARK_VIEWED, "markFileAsViewed")
    } else {
        (UNMARK_VIEWED, "unmarkFileAsViewed")
    };
    let resp = client
        .graphql(query, json!({"pr": pr_node_id, "path": path}))
        .await?;
    let nodes = resp
        .data
        .as_ref()
        .and_then(|d| d.pointer(&format!("/{field}/pullRequest/files/nodes")))
        .and_then(Value::as_array);
    let read_back = nodes
        .into_iter()
        .flatten()
        .filter_map(|n| serde_json::from_value::<ViewedNode>(n.clone()).ok())
        .find(|n| n.path == path)
        .and_then(|n| n.viewer_viewed_state);
    Ok(match read_back {
        Some(s) => viewed_state(&s),
        None if viewed => ViewedState::Viewed,
        None => ViewedState::Unviewed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_states_follow_the_spec_table() {
        let run = |s, c| check_run_state(Some(s), c);
        assert_eq!(run("IN_PROGRESS", None), CheckState::Pending);
        assert_eq!(run("QUEUED", Some("SUCCESS")), CheckState::Pending);
        assert_eq!(run("COMPLETED", Some("SUCCESS")), CheckState::Pass);
        for c in [
            "FAILURE",
            "TIMED_OUT",
            "CANCELLED",
            "ACTION_REQUIRED",
            "STARTUP_FAILURE",
        ] {
            assert_eq!(run("COMPLETED", Some(c)), CheckState::Fail, "{c}");
        }
        assert_eq!(run("COMPLETED", Some("SKIPPED")), CheckState::Skipped);
        assert_eq!(run("COMPLETED", Some("NEUTRAL")), CheckState::Neutral);
        assert_eq!(run("COMPLETED", Some("STALE")), CheckState::Neutral);
        assert_eq!(status_context_state(Some("SUCCESS")), CheckState::Pass);
        assert_eq!(status_context_state(Some("ERROR")), CheckState::Fail);
        assert_eq!(status_context_state(Some("FAILURE")), CheckState::Fail);
        assert_eq!(status_context_state(Some("PENDING")), CheckState::Pending);
        assert_eq!(status_context_state(Some("EXPECTED")), CheckState::Pending);
    }

    #[test]
    fn rest_file_flags() {
        let f = |v: Value| map_rest_file(&v).unwrap();
        let text = f(json!({"filename": "src/a.rs", "status": "modified",
            "additions": 2, "deletions": 1, "changes": 3, "patch": "@@ -1 +1 @@\n-a\n+b"}));
        assert!(!text.binary && !text.truncated && text.patch.is_some());
        let big = f(json!({"filename": "a.json", "status": "modified",
            "additions": 3000, "deletions": 1000, "changes": 4000}));
        assert!(big.truncated && !big.binary && big.patch.is_none());
        let png = f(json!({"filename": "a.png", "status": "added",
            "additions": 0, "deletions": 0, "changes": 0}));
        assert!(png.binary && !png.truncated);
        let rename = f(json!({"filename": "b.md", "previous_filename": "a.md",
            "status": "renamed", "additions": 0, "deletions": 0, "changes": 0}));
        assert!(!rename.binary && !rename.truncated);
        assert_eq!(rename.old_path.as_deref(), Some("a.md"));
        assert_eq!(rename.noise, Some(prr_core::model::NoiseKind::Rename));
        let lock = f(json!({"filename": "Cargo.lock", "status": "modified",
            "additions": 1, "deletions": 1, "changes": 2, "patch": "@@ -1 +1 @@\n-a\n+b"}));
        assert_eq!(lock.noise, Some(prr_core::model::NoiseKind::Lockfile));
        let t = f(json!({"filename": "tests/api.rs", "status": "added",
            "additions": 1, "deletions": 0, "changes": 1, "patch": "@@ -0,0 +1 @@\n+x"}));
        assert!(t.is_test);
        assert!(map_rest_file(&json!({"status": "added"})).is_none());
    }

    #[test]
    fn plain_names_only() {
        assert!(plain("prr-sandbox"));
        assert!(plain("abc123"));
        assert!(!plain("a/b"));
        assert!(!plain(".."));
        assert!(!plain(""));
        assert!(!plain("a b"));
    }
}
