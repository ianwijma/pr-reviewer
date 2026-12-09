//! Write side (M3 spec 4): comments, replies, resolve, edit/delete, review
//! submit, merge, close/reopen, file content. Every mutation goes through
//! `GitHubClient::graphql_mutation`: never retried, no sleep on a limit.

use prr_core::model::{Check, CheckState, CommentKind, DiffSide, PrRef};
use prr_forge::{
    BranchOutcome, CommentSubject, FileContent, ForgeError, ForgeResult, MergeBlocker,
    MergeBlockerKind, MergeMethod, MergeOptions, MergeOutcome, MergeRequest, MergeTexts,
    NewComment, PostedComment, ReviewThreadInput, ReviewVerdict, SubmitOutcome, SubmitReviewInput,
};
use serde_json::{Value, json};

use crate::client::GitHubClient;
use crate::review::{check_ref, map_contexts, plain};

const ADD_LINE_COMMENT: &str = include_str!("queries/add_line_comment.graphql");
const ADD_PENDING_REVIEW: &str = include_str!("queries/add_pending_review.graphql");
const ADD_REVIEW_THREAD: &str = include_str!("queries/add_review_thread.graphql");
const SUBMIT_REVIEW: &str = include_str!("queries/submit_review.graphql");
const DELETE_REVIEW: &str = include_str!("queries/delete_review.graphql");
const DISMISS_REVIEW: &str = include_str!("queries/dismiss_review.graphql");
const ADD_PR_COMMENT: &str = include_str!("queries/add_pr_comment.graphql");
const REPLY_THREAD: &str = include_str!("queries/reply_thread.graphql");
const RESOLVE_THREAD: &str = include_str!("queries/resolve_thread.graphql");
const UNRESOLVE_THREAD: &str = include_str!("queries/unresolve_thread.graphql");
const EDIT_REVIEW_COMMENT: &str = include_str!("queries/edit_review_comment.graphql");
const EDIT_ISSUE_COMMENT: &str = include_str!("queries/edit_issue_comment.graphql");
const DELETE_REVIEW_COMMENT: &str = include_str!("queries/delete_review_comment.graphql");
const DELETE_ISSUE_COMMENT: &str = include_str!("queries/delete_issue_comment.graphql");
const CLOSE_PR: &str = include_str!("queries/close_pr.graphql");
const REOPEN_PR: &str = include_str!("queries/reopen_pr.graphql");
const MERGE_PR: &str = include_str!("queries/merge_pr.graphql");
const DELETE_REF: &str = include_str!("queries/delete_ref.graphql");
const MERGE_OPTIONS: &str = include_str!("queries/merge_options.graphql");
const FILE_CONTENT: &str = include_str!("queries/file_content.graphql");

/// Files above this size are not fetched for the diff (spec 4).
const MAX_FILE_BYTES: u64 = 1_048_576;

fn invalid(message: &str) -> ForgeError {
    ForgeError::Http {
        status: 422,
        message: message.to_owned(),
    }
}

fn side(s: DiffSide) -> &'static str {
    match s {
        DiffSide::Left => "LEFT",
        DiffSide::Right => "RIGHT",
    }
}

/// GitHub's wording when a pending review already exists.
fn pending_review(e: ForgeError) -> ForgeError {
    match e {
        ForgeError::Http { message, .. } if message.to_lowercase().contains("pending review") => {
            ForgeError::PendingReview
        }
        other => other,
    }
}

fn str_at(v: &Value, pointer: &str) -> Option<String> {
    v.pointer(pointer)
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// `{id, url}` at `pointer`.
fn posted(data: &Value, pointer: &str) -> ForgeResult<PostedComment> {
    let node = data
        .pointer(pointer)
        .filter(|v| !v.is_null())
        .ok_or_else(|| ForgeError::Decode(format!("missing {pointer} in mutation result")))?;
    Ok(PostedComment {
        id: str_at(node, "/id").unwrap_or_default(),
        url: str_at(node, "/url").unwrap_or_default(),
    })
}

/// Variables of `addPullRequestReviewThread` (also the shape of a
/// `DraftPullRequestReviewThread` for line threads).
fn thread_vars(t: &ReviewThreadInput) -> ForgeResult<Value> {
    match t.subject {
        CommentSubject::Line => {
            let (Some(line), Some(s)) = (t.line, t.side) else {
                return Err(invalid("A line comment needs a line and a side"));
            };
            // A one-line range is a plain line comment: GitHub rejects start == end.
            let start = t.start_line.filter(|s| *s != line);
            let start_side = start.and(t.start_side.or(Some(s)));
            Ok(json!({
                "path": t.path, "body": t.body, "subject": "LINE",
                "line": line, "side": side(s),
                "startLine": start, "startSide": start_side.map(side),
            }))
        }
        CommentSubject::File => Ok(json!({
            "path": t.path, "body": t.body, "subject": "FILE",
            "line": null, "side": null, "startLine": null, "startSide": null,
        })),
        CommentSubject::Pr => Err(invalid("A review thread is a line or file comment")),
    }
}

fn check_sha(sha: &str) -> ForgeResult<()> {
    if plain(sha) {
        Ok(())
    } else {
        Err(invalid("Invalid commit sha"))
    }
}

// ---- comments ----

pub async fn post_comment(
    client: &GitHubClient,
    pr: &PrRef,
    pr_node_id: &str,
    head_sha: &str,
    c: NewComment,
) -> ForgeResult<PostedComment> {
    match c.subject {
        CommentSubject::Pr => {
            let data = client
                .graphql_mutation(ADD_PR_COMMENT, json!({"pr": pr_node_id, "body": c.body}))
                .await?;
            posted(&data, "/addComment/commentEdge/node")
        }
        CommentSubject::Line => {
            check_sha(head_sha)?;
            let input = ReviewThreadInput {
                path: c
                    .path
                    .ok_or_else(|| invalid("A line comment needs a path"))?,
                subject: CommentSubject::Line,
                side: c.side,
                line: c.line,
                start_line: c.start_line,
                start_side: c.start_side,
                body: c.body,
            };
            // The draft thread input has no subject field.
            let mut draft = thread_vars(&input)?;
            if let Some(o) = draft.as_object_mut() {
                o.remove("subject");
                o.retain(|_, v| !v.is_null());
            }
            let data = client
                .graphql_mutation(
                    ADD_LINE_COMMENT,
                    json!({"pr": pr_node_id, "oid": head_sha, "threads": [draft]}),
                )
                .await
                .map_err(pending_review)?;
            posted(
                &data,
                "/addPullRequestReview/pullRequestReview/comments/nodes/0",
            )
            .or_else(|_| {
                Ok(PostedComment {
                    id: str_at(&data, "/addPullRequestReview/pullRequestReview/id")
                        .unwrap_or_default(),
                    url: str_at(&data, "/addPullRequestReview/pullRequestReview/url")
                        .unwrap_or_default(),
                })
            })
        }
        CommentSubject::File => {
            check_sha(head_sha)?;
            let thread = ReviewThreadInput {
                path: c
                    .path
                    .ok_or_else(|| invalid("A file comment needs a path"))?,
                subject: CommentSubject::File,
                side: None,
                line: None,
                start_line: None,
                start_side: None,
                body: c.body,
            };
            let published = publish_review(
                client,
                pr,
                pr_node_id,
                head_sha,
                "COMMENT",
                "",
                std::slice::from_ref(&thread),
            )
            .await?;
            Ok(published
                .comments
                .into_iter()
                .next()
                .unwrap_or(PostedComment {
                    id: String::new(),
                    url: published.url.unwrap_or_default(),
                }))
        }
    }
}

pub async fn reply(
    client: &GitHubClient,
    thread_id: &str,
    body: &str,
) -> ForgeResult<PostedComment> {
    let data = client
        .graphql_mutation(REPLY_THREAD, json!({"thread": thread_id, "body": body}))
        .await?;
    posted(&data, "/addPullRequestReviewThreadReply/comment")
}

pub async fn set_thread_resolved(
    client: &GitHubClient,
    thread_id: &str,
    resolved: bool,
) -> ForgeResult<()> {
    let query = if resolved {
        RESOLVE_THREAD
    } else {
        UNRESOLVE_THREAD
    };
    client
        .graphql_mutation(query, json!({"thread": thread_id}))
        .await
        .map(|_| ())
}

pub async fn edit_comment(
    client: &GitHubClient,
    id: &str,
    kind: CommentKind,
    body: &str,
) -> ForgeResult<()> {
    let query = match kind {
        CommentKind::Review => EDIT_REVIEW_COMMENT,
        CommentKind::Issue => EDIT_ISSUE_COMMENT,
    };
    client
        .graphql_mutation(query, json!({"id": id, "body": body}))
        .await
        .map(|_| ())
}

pub async fn delete_comment(client: &GitHubClient, id: &str, kind: CommentKind) -> ForgeResult<()> {
    let query = match kind {
        CommentKind::Review => DELETE_REVIEW_COMMENT,
        CommentKind::Issue => DELETE_ISSUE_COMMENT,
    };
    client
        .graphql_mutation(query, json!({"id": id}))
        .await
        .map(|_| ())
}

// ---- review ----

struct Published {
    url: Option<String>,
    /// First comment of each thread, in order.
    comments: Vec<PostedComment>,
}

/// Pending review, one thread per input, then submit. Any failure deletes the
/// pending review (best effort) so nothing is published.
async fn publish_review(
    client: &GitHubClient,
    pr: &PrRef,
    pr_node_id: &str,
    commit_sha: &str,
    event: &str,
    body: &str,
    threads: &[ReviewThreadInput],
) -> ForgeResult<Published> {
    let data = client
        .graphql_mutation(
            ADD_PENDING_REVIEW,
            json!({"pr": pr_node_id, "oid": commit_sha}),
        )
        .await
        .map_err(pending_review)?;
    let review_id = str_at(&data, "/addPullRequestReview/pullRequestReview/id")
        .ok_or_else(|| ForgeError::Decode("missing review id".into()))?;

    let mut comments = Vec::new();
    for (i, t) in threads.iter().enumerate() {
        let step = async {
            let mut vars = thread_vars(t)?;
            vars["review"] = json!(review_id);
            let data = client.graphql_mutation(ADD_REVIEW_THREAD, vars).await?;
            posted(&data, "/addPullRequestReviewThread/thread/comments/nodes/0")
        }
        .await;
        match step {
            Ok(c) => comments.push(c),
            Err(e) => return Err(roll_back(client, pr, &review_id, Some(i), e).await),
        }
    }

    let body_var = if body.is_empty() {
        Value::Null
    } else {
        json!(body)
    };
    match client
        .graphql_mutation(
            SUBMIT_REVIEW,
            json!({"review": review_id, "event": event, "body": body_var}),
        )
        .await
    {
        Ok(data) => Ok(Published {
            url: str_at(&data, "/submitPullRequestReview/pullRequestReview/url"),
            comments,
        }),
        Err(e) => Err(roll_back(client, pr, &review_id, None, e).await),
    }
}

/// Failures GitHub explains become `ReviewFailed`; token, network and limit
/// errors keep their own variant.
fn wrap_failure(index: Option<usize>, e: ForgeError) -> ForgeError {
    match e {
        ForgeError::Http { message, .. } | ForgeError::Decode(message) => {
            ForgeError::ReviewFailed {
                thread_index: index,
                message,
            }
        }
        ForgeError::NotFound => ForgeError::ReviewFailed {
            thread_index: index,
            message: "not found".into(),
        },
        other => other,
    }
}

/// Delete the pending review after `cause`, then return the error to report. When the
/// deletion fails too, the error says a pending review may remain and how to discard it.
async fn roll_back(
    client: &GitHubClient,
    pr: &PrRef,
    review_id: &str,
    index: Option<usize>,
    cause: ForgeError,
) -> ForgeError {
    let deleted = client
        .graphql_mutation(DELETE_REVIEW, json!({"review": review_id}))
        .await;
    let Err(delete_err) = deleted else {
        return wrap_failure(index, cause);
    };
    tracing::warn!("could not delete the pending review after a failure: {delete_err}");
    let reason = match wrap_failure(index, cause) {
        ForgeError::ReviewFailed { message, .. } => message,
        other => other.to_string(),
    };
    ForgeError::ReviewFailed {
        thread_index: index,
        message: format!(
            "{reason}. A pending review may remain on GitHub: open https://{}/{}/{}/pull/{}/files, \
             click Review changes, then discard the pending review before trying again",
            pr.host, pr.owner, pr.repo, pr.number
        ),
    }
}

pub async fn submit_review(
    client: &GitHubClient,
    pr: &PrRef,
    pr_node_id: &str,
    input: SubmitReviewInput,
) -> ForgeResult<SubmitOutcome> {
    check_sha(&input.commit_sha)?;
    let event = match input.verdict {
        ReviewVerdict::Comment => "COMMENT",
        ReviewVerdict::Approve => "APPROVE",
        ReviewVerdict::RequestChanges => "REQUEST_CHANGES",
    };
    // Reject malformed threads before anything is created.
    for (i, t) in input.threads.iter().enumerate() {
        thread_vars(t).map_err(|e| wrap_failure(Some(i), e))?;
    }
    let published = publish_review(
        client,
        pr,
        pr_node_id,
        &input.commit_sha,
        event,
        &input.body,
        &input.threads,
    )
    .await?;
    Ok(SubmitOutcome {
        review_url: published.url,
    })
}

/// Withdraws an approval or change request by dismissing the review
/// (`dismissPullRequestReview`; GitHub requires write access to the repository).
pub async fn dismiss_review(
    client: &GitHubClient,
    review_id: &str,
    message: &str,
) -> ForgeResult<()> {
    client
        .graphql_mutation(
            DISMISS_REVIEW,
            json!({"review": review_id, "message": message}),
        )
        .await
        .map(|_| ())
}

// ---- PR state and merge ----

pub async fn set_pr_state(client: &GitHubClient, pr_node_id: &str, close: bool) -> ForgeResult<()> {
    let query = if close { CLOSE_PR } else { REOPEN_PR };
    client
        .graphql_mutation(query, json!({"pr": pr_node_id}))
        .await
        .map(|_| ())
}

/// GitHub knows three methods; the Bitbucket strategies are `Unsupported` here.
fn method_name(m: MergeMethod) -> ForgeResult<&'static str> {
    match m {
        MergeMethod::Merge => Ok("MERGE"),
        MergeMethod::Squash => Ok("SQUASH"),
        MergeMethod::Rebase => Ok("REBASE"),
        MergeMethod::FastForward
        | MergeMethod::SquashFastForward
        | MergeMethod::RebaseFastForward
        | MergeMethod::RebaseMerge => Err(ForgeError::Unsupported),
    }
}

pub async fn merge(
    client: &GitHubClient,
    pr_node_id: &str,
    req: MergeRequest,
) -> ForgeResult<MergeOutcome> {
    check_sha(&req.expected_head_sha)?;
    let method = method_name(req.method)?;
    // A rebase merge writes no new commit message.
    let text = |s: &str| {
        if req.method == MergeMethod::Rebase || s.is_empty() {
            Value::Null
        } else {
            json!(s)
        }
    };
    let data = client
        .graphql_mutation(
            MERGE_PR,
            json!({
                "pr": pr_node_id, "method": method,
                "headline": text(&req.commit_headline), "body": text(&req.commit_body),
                "oid": req.expected_head_sha,
            }),
        )
        .await?;
    let cross = data
        .pointer("/mergePullRequest/pullRequest/isCrossRepository")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let ref_id = str_at(&data, "/mergePullRequest/pullRequest/headRef/id");
    let mut warning = None;
    let mut branch = BranchOutcome::Kept;
    if req.delete_branch && cross {
        branch = BranchOutcome::SkippedCrossRepo;
    } else if req.delete_branch {
        branch = BranchOutcome::Deleted;
        match ref_id {
            Some(id) => {
                if let Err(e) = client
                    .graphql_mutation(DELETE_REF, json!({"ref": id}))
                    .await
                {
                    branch = BranchOutcome::DeleteFailed;
                    warning = Some(format!(
                        "Merged, but the source branch could not be deleted: {e}"
                    ));
                }
            }
            None => {
                branch = BranchOutcome::DeleteFailed;
                warning = Some("Merged, but the source branch was already gone".to_owned());
            }
        }
    }
    Ok(MergeOutcome { warning, branch })
}

fn blocker(kind: MergeBlockerKind, label: &str, detail: Option<&str>) -> MergeBlocker {
    MergeBlocker {
        kind,
        label: label.to_owned(),
        detail: detail.map(str::to_owned),
    }
}

/// What stops a merge, and what only deserves a warning. Pure: raw GitHub
/// enum strings in, no I/O.
pub fn merge_blockers(
    state: &str,
    is_draft: bool,
    mergeable: &str,
    merge_state_status: &str,
    review_decision: Option<&str>,
    checks: &[Check],
) -> (Vec<MergeBlocker>, Vec<String>) {
    let mut blockers = Vec::new();
    let mut warnings = Vec::new();
    if state != "OPEN" {
        let label = if state == "MERGED" {
            "Pull request is already merged"
        } else {
            "Pull request is closed"
        };
        return (
            vec![blocker(MergeBlockerKind::Closed, label, None)],
            warnings,
        );
    }
    if is_draft || merge_state_status == "DRAFT" {
        blockers.push(blocker(
            MergeBlockerKind::Draft,
            "This pull request is a draft",
            Some("Mark it ready for review on GitHub first"),
        ));
    }
    if mergeable == "CONFLICTING" || merge_state_status == "DIRTY" {
        blockers.push(blocker(
            MergeBlockerKind::Conflicts,
            "Merge conflicts must be resolved",
            None,
        ));
    }
    if merge_state_status == "BEHIND" {
        blockers.push(blocker(
            MergeBlockerKind::Behind,
            "Branch is out of date with the base branch",
            None,
        ));
    }
    if merge_state_status == "BLOCKED" {
        let before = blockers.len();
        match review_decision {
            Some("REVIEW_REQUIRED") => blockers.push(blocker(
                MergeBlockerKind::Approvals,
                "Review required",
                Some("A required approval is missing"),
            )),
            Some("CHANGES_REQUESTED") => blockers.push(blocker(
                MergeBlockerKind::Approvals,
                "Changes requested",
                Some("A reviewer requested changes"),
            )),
            _ => {}
        }
        for c in checks.iter().filter(|c| c.required) {
            let detail = match c.state {
                CheckState::Fail => "Required check is failing",
                CheckState::Pending => "Required check is pending",
                _ => continue,
            };
            blockers.push(blocker(MergeBlockerKind::Checks, &c.name, Some(detail)));
        }
        if blockers.len() == before && !is_draft {
            blockers.push(blocker(
                MergeBlockerKind::Other,
                "Branch protection blocks this merge",
                None,
            ));
        }
    }
    if merge_state_status == "UNKNOWN" || mergeable == "UNKNOWN" {
        blockers.push(blocker(
            MergeBlockerKind::Unknown,
            "GitHub is still checking mergeability",
            Some("Try again in a few seconds"),
        ));
    }
    if merge_state_status == "UNSTABLE" {
        let failing: Vec<&str> = checks
            .iter()
            .filter(|c| !c.required && c.state == CheckState::Fail)
            .map(|c| c.name.as_str())
            .collect();
        warnings.push(if failing.is_empty() {
            "Some non-required checks are failing".to_owned()
        } else {
            format!("Non-required checks are failing: {}", failing.join(", "))
        });
    }
    (blockers, warnings)
}

pub async fn merge_options(client: &GitHubClient, pr: &PrRef) -> ForgeResult<MergeOptions> {
    check_ref(pr)?;
    let resp = client
        .graphql(
            MERGE_OPTIONS,
            json!({"owner": pr.owner, "name": pr.repo, "number": pr.number}),
        )
        .await?;
    let data = resp
        .data
        .ok_or_else(|| ForgeError::Decode("empty GraphQL response".into()))?;
    let repo = data
        .pointer("/repository")
        .filter(|v| !v.is_null())
        .ok_or(ForgeError::NotFound)?;
    let pr_node = repo
        .get("pullRequest")
        .filter(|v| !v.is_null())
        .ok_or(ForgeError::NotFound)?;

    let flag = |v: &Value, k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    let text = |k: &str| str_at(pr_node, &format!("/{k}")).unwrap_or_default();

    let mut allowed = Vec::new();
    if flag(repo, "mergeCommitAllowed") {
        allowed.push(MergeMethod::Merge);
    }
    if flag(repo, "squashMergeAllowed") {
        allowed.push(MergeMethod::Squash);
    }
    if flag(repo, "rebaseMergeAllowed") {
        allowed.push(MergeMethod::Rebase);
    }
    let preferred = match repo.get("viewerDefaultMergeMethod").and_then(Value::as_str) {
        Some("SQUASH") => MergeMethod::Squash,
        Some("REBASE") => MergeMethod::Rebase,
        _ => MergeMethod::Merge,
    };
    let default_method = if allowed.contains(&preferred) {
        preferred
    } else {
        allowed.first().copied().unwrap_or(preferred)
    };

    let checks = pr_node
        .pointer("/commits/nodes")
        .and_then(Value::as_array)
        .and_then(|a| a.last())
        .and_then(|c| c.pointer("/commit/statusCheckRollup/contexts"))
        .map(map_contexts)
        .unwrap_or_default();
    let (blockers, warnings) = merge_blockers(
        &text("state"),
        flag(pr_node, "isDraft"),
        &text("mergeable"),
        &text("mergeStateStatus"),
        pr_node.get("reviewDecision").and_then(Value::as_str),
        &checks,
    );
    let head_ref = pr_node.get("headRef").is_some_and(|v| !v.is_null());
    Ok(MergeOptions {
        allowed,
        default_method,
        delete_branch_default: flag(repo, "deleteBranchOnMerge"),
        can_delete_branch: head_ref && !flag(pr_node, "isCrossRepository"),
        headlines: MergeTexts {
            merge: text("mergeHeadline"),
            squash: text("squashHeadline"),
            rebase: text("rebaseHeadline"),
        },
        bodies: MergeTexts {
            merge: text("mergeBody"),
            squash: text("squashBody"),
            rebase: text("rebaseBody"),
        },
        head_sha: text("headRefOid"),
        blockers,
        warnings,
    })
}

// ---- file content ----

pub async fn get_file(
    client: &GitHubClient,
    pr: &PrRef,
    sha: &str,
    path: &str,
) -> ForgeResult<FileContent> {
    check_ref(pr)?;
    check_sha(sha)?;
    let resp = client
        .graphql(
            FILE_CONTENT,
            json!({"owner": pr.owner, "name": pr.repo, "expr": format!("{sha}:{path}")}),
        )
        .await?;
    let object = resp
        .data
        .as_ref()
        .and_then(|d| d.pointer("/repository/object"))
        .filter(|v| !v.is_null());
    let mut out = FileContent {
        path: path.to_owned(),
        sha: sha.to_owned(),
        text: None,
        binary: false,
        too_large: false,
    };
    let Some(blob) = object else {
        return Ok(out);
    };
    out.binary = blob
        .get("isBinary")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let truncated = blob
        .get("isTruncated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let size = blob.get("byteSize").and_then(Value::as_u64).unwrap_or(0);
    out.too_large = truncated || size > MAX_FILE_BYTES;
    if !out.binary && !out.too_large {
        out.text = Some(str_at(blob, "/text").unwrap_or_default());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prr_core::model::CheckKind;

    fn check(name: &str, state: CheckState, required: bool) -> Check {
        Check {
            name: name.to_owned(),
            kind: CheckKind::CheckRun,
            state,
            required,
            url: None,
            started_at: None,
            completed_at: None,
            workflow: None,
        }
    }

    fn kinds(b: &[MergeBlocker]) -> Vec<MergeBlockerKind> {
        b.iter().map(|b| b.kind).collect()
    }

    #[test]
    fn closed_and_merged_block_and_stop() {
        let (b, w) = merge_blockers("CLOSED", true, "CONFLICTING", "DIRTY", None, &[]);
        assert_eq!(kinds(&b), vec![MergeBlockerKind::Closed]);
        assert!(w.is_empty());
        let (b, _) = merge_blockers("MERGED", false, "UNKNOWN", "UNKNOWN", None, &[]);
        assert_eq!(b[0].label, "Pull request is already merged");
    }

    #[test]
    fn clean_and_hooks_have_no_blockers() {
        for s in ["CLEAN", "HAS_HOOKS"] {
            let (b, w) = merge_blockers("OPEN", false, "MERGEABLE", s, Some("APPROVED"), &[]);
            assert!(b.is_empty() && w.is_empty(), "{s}");
        }
    }

    #[test]
    fn draft_conflicts_behind() {
        let (b, _) = merge_blockers("OPEN", true, "MERGEABLE", "CLEAN", None, &[]);
        assert_eq!(kinds(&b), vec![MergeBlockerKind::Draft]);
        let (b, _) = merge_blockers("OPEN", false, "CONFLICTING", "DIRTY", None, &[]);
        assert_eq!(kinds(&b), vec![MergeBlockerKind::Conflicts]);
        let (b, _) = merge_blockers("OPEN", false, "MERGEABLE", "DIRTY", None, &[]);
        assert_eq!(kinds(&b), vec![MergeBlockerKind::Conflicts]);
        let (b, _) = merge_blockers("OPEN", false, "MERGEABLE", "BEHIND", None, &[]);
        assert_eq!(kinds(&b), vec![MergeBlockerKind::Behind]);
        assert_eq!(b[0].label, "Branch is out of date with the base branch");
    }

    #[test]
    fn blocked_by_approvals_and_required_checks() {
        let checks = [
            check("build", CheckState::Fail, true),
            check("lint", CheckState::Pending, true),
            check("docs", CheckState::Fail, false),
            check("test", CheckState::Pass, true),
        ];
        let (b, _) = merge_blockers(
            "OPEN",
            false,
            "MERGEABLE",
            "BLOCKED",
            Some("REVIEW_REQUIRED"),
            &checks,
        );
        assert_eq!(
            kinds(&b),
            vec![
                MergeBlockerKind::Approvals,
                MergeBlockerKind::Checks,
                MergeBlockerKind::Checks
            ]
        );
        assert_eq!(b[1].label, "build");
        assert_eq!(b[2].label, "lint");
        let (b, _) = merge_blockers(
            "OPEN",
            false,
            "MERGEABLE",
            "BLOCKED",
            Some("CHANGES_REQUESTED"),
            &[],
        );
        assert_eq!(b[0].label, "Changes requested");
    }

    #[test]
    fn blocked_without_a_known_reason_is_other() {
        let (b, _) = merge_blockers(
            "OPEN",
            false,
            "MERGEABLE",
            "BLOCKED",
            Some("APPROVED"),
            &[check("build", CheckState::Pass, true)],
        );
        assert_eq!(kinds(&b), vec![MergeBlockerKind::Other]);
        assert_eq!(b[0].label, "Branch protection blocks this merge");
    }

    #[test]
    fn unknown_state_blocks() {
        let (b, _) = merge_blockers("OPEN", false, "MERGEABLE", "UNKNOWN", None, &[]);
        assert_eq!(kinds(&b), vec![MergeBlockerKind::Unknown]);
        let (b, _) = merge_blockers("OPEN", false, "UNKNOWN", "CLEAN", None, &[]);
        assert_eq!(kinds(&b), vec![MergeBlockerKind::Unknown]);
        assert_eq!(b[0].label, "GitHub is still checking mergeability");
    }

    #[test]
    fn unstable_only_warns() {
        let checks = [
            check("docs", CheckState::Fail, false),
            check("build", CheckState::Pass, true),
        ];
        let (b, w) = merge_blockers("OPEN", false, "MERGEABLE", "UNSTABLE", None, &checks);
        assert!(b.is_empty());
        assert_eq!(w, vec!["Non-required checks are failing: docs"]);
    }
}
