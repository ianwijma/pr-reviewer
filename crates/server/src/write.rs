//! Write routes (M3 spec 5): local drafts, comments, replies, resolve, edit and
//! delete, review submit, merge, close and reopen, file content.
//!
//! Every route here runs only on a user gesture (the UI calls it from a click or
//! key). Nothing here is reachable from sync, polling or a GET that changes the
//! forge. Each forge write goes through one path: validate, disclosure, forge call
//! (never retried), audit row, then drop the PR's caches and emit `PrChanged`.

use std::collections::HashSet;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use jiff::Timestamp;
use prr_core::disclosure;
use prr_core::model::Forge;
use prr_core::model::{
    CommentKind, DiffSide, EditTaskInput, FileDiff, NewTaskInput, PrDetail, ReviewerState,
    ServerEvent, Task, TaskState,
};
use prr_core::write::{
    AuditAction, AuditResult, ClaimOutcome, Draft, DraftState, DraftSubject, NewDraft, ReviewDraft,
};
use prr_forge::wire::{
    BodyInput, ContentsWrite, DismissInput, EditCommentInput, MergeOptionsReply, MoveDraftsInput,
    MoveDraftsReply, NewCommentInput, NewDraftInput, PrStateAction, PrStateInput, ResolveInput,
    ReviewDraftInput, SubmitItemResult, SubmitResult, SubmitReviewRequest, WithdrawInput, WriteOk,
};
use prr_forge::{
    BranchOutcome, CommentSubject, FileContent, ForgeError, MergeMethod, MergeRequest,
    ReviewThreadInput, ReviewVerdict, SubmitReviewInput,
};
use serde::Deserialize;

use crate::api::{ApiError, ApiResult, forge_message};
use crate::audit;
use crate::hunks;
use crate::review::{
    Ctx, PrMeta, context, detail_of, forge_error, live_meta, meta, not_found, note_budget,
};
use crate::state::AppState;
use crate::submit;

/// Longest comment or summary text accepted (GitHub allows 65536 with the footer).
const MAX_BODY: usize = 60_000;
/// A draft stuck in `posting` this long (crash, lost response) may be submitted again.
pub(crate) const STALE_POSTING_SECS: i64 = 120;

/// GitHub's wording when a fine-grained token lacks a permission.
const PAT_MESSAGE: &str = "Resource not accessible by personal access token";

const MERGE_PERMISSION_MESSAGE: &str = "Your token lacks Contents: write (for merging). Add it to \
     the token on GitHub, then replace the token in Settings > Accounts.";

/// GitHub's `mergePullRequest` error when `expectedHeadOid` no longer matches the head.
const HEAD_MODIFIED_MESSAGE: &str = "Head branch was modified";

const MERGE_HEAD_MOVED_MESSAGE: &str =
    "New commits were pushed since you loaded this PR. Reload to see them.";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/prs/{key}/drafts",
            get(list_drafts).post(create_draft).delete(clear_drafts),
        )
        .route("/api/prs/{key}/drafts/move", post(move_drafts))
        .route("/api/prs/{key}/drafts/discard-stale", post(discard_stale))
        .route(
            "/api/prs/{key}/drafts/{id}",
            patch(edit_draft).delete(remove_draft),
        )
        .route(
            "/api/prs/{key}/review-draft",
            get(get_review_draft).put(put_review_draft),
        )
        .route("/api/prs/{key}/comments", post(create_comment))
        .route(
            "/api/prs/{key}/comments/{comment_id}",
            patch(edit_comment).delete(remove_comment),
        )
        .route("/api/prs/{key}/threads/{thread_id}/replies", post(reply))
        .route(
            "/api/prs/{key}/threads/{thread_id}/resolved",
            put(set_resolved),
        )
        .route("/api/prs/{key}/review", post(submit_review))
        .route(
            "/api/prs/{key}/reviews/{review_id}/dismiss",
            post(dismiss_review),
        )
        .route("/api/prs/{key}/withdraw", post(withdraw_verdict))
        .route("/api/prs/{key}/merge-options", get(merge_options))
        .route("/api/prs/{key}/merge", post(merge))
        .route("/api/prs/{key}/state", post(set_state))
        .route("/api/prs/{key}/file", get(get_file))
        .route("/api/prs/{key}/tasks", post(create_task))
        .route(
            "/api/prs/{key}/tasks/{id}",
            patch(edit_task).delete(remove_task),
        )
}

// ---- helpers ----

fn check_body(body: &str) -> ApiResult<()> {
    if body.trim().is_empty() {
        return Err(ApiError::bad_request("the text is empty"));
    }
    check_summary(body)
}

pub(crate) fn check_summary(text: &str) -> ApiResult<()> {
    if text.chars().count() > MAX_BODY {
        return Err(ApiError::bad_request("the text is too long"));
    }
    Ok(())
}

fn check_path(path: &str) -> ApiResult<()> {
    if path.is_empty() || path.len() > 4096 {
        return Err(ApiError::bad_request("invalid path"));
    }
    Ok(())
}

pub(crate) fn check_id(id: &str, what: &str) -> ApiResult<()> {
    if id.is_empty() || id.len() > 200 {
        return Err(ApiError::bad_request(format!("invalid {what}")));
    }
    Ok(())
}

/// `path:line` or `path:start-line` for audit summaries.
pub(crate) fn place(path: &str, start_line: Option<u32>, line: Option<u32>) -> String {
    match (start_line, line) {
        (Some(s), Some(l)) if s != l => format!("{path}:{s}-{l}"),
        (_, Some(l)) => format!("{path}:{l}"),
        _ => path.to_owned(),
    }
}

pub(crate) fn plural(n: usize) -> String {
    if n == 1 {
        "1 comment".to_owned()
    } else {
        format!("{n} comments")
    }
}

/// Record a write that went through, then tell everyone the PR changed.
pub(crate) async fn done(
    st: &AppState,
    cx: &Ctx,
    key: &str,
    action: AuditAction,
    summary: String,
    url: Option<String>,
) {
    audit::record(st, &cx.pr, action, summary, AuditResult::Ok, None, url).await;
    st.review.drop_pr(cx.account_id, key);
    st.sync.emit(ServerEvent::PrChanged {
        key: key.to_owned(),
    });
}

/// Record a write the forge refused and map the error for the response.
async fn failed(
    st: &AppState,
    cx: &Ctx,
    action: AuditAction,
    summary: String,
    e: ForgeError,
) -> ApiError {
    audit::record(
        st,
        &cx.pr,
        action,
        summary,
        AuditResult::Failed,
        Some(&e.to_string()),
        None,
    )
    .await;
    forge_error(e)
}

fn ok_reply() -> Json<WriteOk> {
    Json(WriteOk {
        ok: true,
        url: None,
        warning: None,
    })
}

/// Context and the PR meta (node id, head sha) of the last detail call.
async fn prepare(st: &AppState, key: &str) -> ApiResult<(Ctx, PrMeta)> {
    let cx = context(st, key).await?;
    let m = meta(st, &cx, key).await?;
    Ok((cx, m))
}

pub(crate) const HEAD_CHANGED_MESSAGE: &str =
    "The PR changed since you loaded it (new commits). Reload to review the latest changes.";

pub(crate) const STALE_DRAFTS_MESSAGE: &str = "Some drafts were written on an older commit. Move them to \
     the new head or discard them first.";

pub(crate) fn head_changed() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "headChanged", HEAD_CHANGED_MESSAGE)
}

/// Context and the live PR meta, refusing (409) when the head is not the one the UI shows.
async fn prepare_at(st: &AppState, key: &str, expected_head_sha: &str) -> ApiResult<(Ctx, PrMeta)> {
    check_id(expected_head_sha, "expectedHeadSha")?;
    let cx = context(st, key).await?;
    let m = live_meta(st, &cx, key).await?;
    if m.head_sha != expected_head_sha {
        return Err(head_changed());
    }
    Ok((cx, m))
}

/// A one-line range is a plain line: no start.
fn range_start(start_line: Option<u32>, line: u32) -> Option<u32> {
    start_line.filter(|s| *s != line)
}

fn nonempty(s: String) -> Option<String> {
    (!s.is_empty()).then_some(s)
}

// ---- tasks (M4 spec 9; no disclosure note, decision 99) ----

/// The context of a PR whose forge has tasks; others answer 404 `unsupported`.
async fn tasks_context(st: &AppState, key: &str) -> ApiResult<Ctx> {
    let cx = context(st, key).await?;
    if !cx.adapter.caps().tasks {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "unsupported",
            "This forge has no tasks",
        ));
    }
    Ok(cx)
}

async fn create_task(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(input): Json<NewTaskInput>,
) -> ApiResult<Json<Task>> {
    check_body(&input.body)?;
    if let Some(c) = &input.comment_id {
        check_id(c, "commentId")?;
    }
    let cx = tasks_context(&st, &key).await?;
    let result = cx
        .adapter
        .create_task(&cx.pr, &input.body, input.comment_id.as_deref())
        .await;
    note_budget(&st, &cx);
    match result {
        Ok(task) => {
            let summary = format!("Task {} created", task.id);
            done(&st, &cx, &key, AuditAction::TaskCreate, summary, None).await;
            Ok(Json(task))
        }
        Err(e) => {
            let summary = "Task could not be created".to_owned();
            Err(failed(&st, &cx, AuditAction::TaskCreate, summary, e).await)
        }
    }
}

async fn edit_task(
    State(st): State<AppState>,
    Path((key, id)): Path<(String, String)>,
    Json(input): Json<EditTaskInput>,
) -> ApiResult<Json<Task>> {
    check_id(&id, "task id")?;
    let (action, summary) = match (&input.state, &input.body) {
        (Some(TaskState::Resolved), None) => {
            (AuditAction::TaskResolve, format!("Task {id} resolved"))
        }
        (Some(TaskState::Open), None) => (AuditAction::TaskReopen, format!("Task {id} reopened")),
        (None, Some(body)) => {
            check_body(body)?;
            (AuditAction::TaskEdit, format!("Task {id} edited"))
        }
        _ => {
            return Err(ApiError::bad_request(
                "send either state or body, not both or neither",
            ));
        }
    };
    let cx = tasks_context(&st, &key).await?;
    let result = match (&input.state, &input.body) {
        (Some(state), _) => {
            cx.adapter
                .set_task_state(&cx.pr, &id, *state == TaskState::Resolved)
                .await
        }
        (None, body) => {
            cx.adapter
                .edit_task(&cx.pr, &id, body.as_deref().unwrap_or_default())
                .await
        }
    };
    note_budget(&st, &cx);
    match result {
        Ok(task) => {
            done(&st, &cx, &key, action, summary, None).await;
            Ok(Json(task))
        }
        Err(e) => Err(failed(&st, &cx, action, format!("Task {id} change failed"), e).await),
    }
}

async fn remove_task(
    State(st): State<AppState>,
    Path((key, id)): Path<(String, String)>,
) -> ApiResult<Json<WriteOk>> {
    check_id(&id, "task id")?;
    let cx = tasks_context(&st, &key).await?;
    let result = cx.adapter.delete_task(&cx.pr, &id).await;
    note_budget(&st, &cx);
    match result {
        Ok(()) => {
            done(
                &st,
                &cx,
                &key,
                AuditAction::TaskDelete,
                format!("Task {id} deleted"),
                None,
            )
            .await;
            Ok(ok_reply())
        }
        Err(e) => Err(failed(
            &st,
            &cx,
            AuditAction::TaskDelete,
            format!("Task {id} could not be deleted"),
            e,
        )
        .await),
    }
}

// ---- drafts ----

async fn list_drafts(
    State(st): State<AppState>,
    Path(key): Path<String>,
) -> ApiResult<Json<Vec<Draft>>> {
    let cx = context(&st, &key).await?;
    let mut drafts = st.db.list_drafts(&key).await?;
    if !drafts.is_empty() {
        // A draft written on another commit than the live head is stale (decision 92).
        let m = meta(&st, &cx, &key).await?;
        for d in &mut drafts {
            d.stale = d.head_sha != m.head_sha;
        }
    }
    Ok(Json(drafts))
}

async fn create_draft(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(input): Json<NewDraftInput>,
) -> ApiResult<Json<Draft>> {
    check_body(&input.body)?;
    check_path(&input.path)?;
    let (side, line, start_line, start_side) = match input.subject {
        DraftSubject::Line => {
            let (Some(side), Some(line)) = (input.side, input.line) else {
                return Err(ApiError::bad_request(
                    "a line draft needs a side and a line",
                ));
            };
            if line == 0 || input.start_line.is_some_and(|s| s == 0 || s > line) {
                return Err(ApiError::bad_request("invalid line range"));
            }
            let start = range_start(input.start_line, line);
            let start_side = start.map(|_| input.start_side.unwrap_or(side));
            (Some(side), Some(i64::from(line)), start, start_side)
        }
        DraftSubject::File => (None, None, None, None),
    };
    let (_, m) = prepare_at(&st, &key, &input.expected_head_sha).await?;
    let draft = st
        .db
        .insert_draft(NewDraft {
            pr_key: key,
            subject: input.subject,
            path: input.path,
            side,
            line,
            start_line: start_line.map(i64::from),
            start_side,
            body: input.body,
            origin: input.origin.unwrap_or_default(),
            finding_id: input.finding_id,
            head_sha: m.head_sha,
            now: Timestamp::now(),
        })
        .await?;
    Ok(Json(draft))
}

/// A conditional write matched no row: the draft is gone (404) or is being posted (409).
async fn draft_refusal(st: &AppState, key: &str, id: i64) -> ApiResult<ApiError> {
    let exists = st.db.get_draft(id).await?.is_some_and(|d| d.pr_key == key);
    Ok(if exists {
        ApiError::new(
            StatusCode::CONFLICT,
            "draftBusy",
            "this draft is being posted",
        )
    } else {
        not_found("no such draft")
    })
}

async fn edit_draft(
    State(st): State<AppState>,
    Path((key, id)): Path<(String, i64)>,
    Json(input): Json<BodyInput>,
) -> ApiResult<Json<Draft>> {
    check_body(&input.body)?;
    context(&st, &key).await?;
    // One conditional UPDATE: a draft that is posting is never touched (no check-then-write).
    match st
        .db
        .update_draft_body(&key, id, &input.body, Timestamp::now())
        .await?
    {
        Some(updated) => Ok(Json(updated)),
        None => Err(draft_refusal(&st, &key, id).await?),
    }
}

async fn remove_draft(
    State(st): State<AppState>,
    Path((key, id)): Path<(String, i64)>,
) -> ApiResult<StatusCode> {
    context(&st, &key).await?;
    if st.db.delete_draft(&key, id).await? {
        // A finding accepted into this draft is open again (decision 109).
        st.ai.emit(ServerEvent::AiFindings { pr_key: key });
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(draft_refusal(&st, &key, id).await?)
    }
}

// ---- stale drafts (decision 92) ----

/// GitHub's compare lists at most this many files.
const COMPARE_FILE_CAP: usize = 300;

/// Decides where a stale draft sits at the live head, from the PR diff at that head.
struct MoveCtx<'a> {
    /// The PR diff at the live head, by path.
    pr_files: &'a [FileDiff],
}

impl MoveCtx<'_> {
    fn pr_hunks(&self, path: &str) -> Option<Vec<hunks::Hunk>> {
        let f = self.pr_files.iter().find(|f| f.path == path)?;
        f.patch.as_deref().map(hunks::parse)
    }

    /// New `(line, start_line)` for the draft at the live head, or `None` when it cannot move
    /// (the line changed, left the diff, or the file did). `since` holds the files changed
    /// from the draft's head to the live head (`None` when that cannot be known).
    fn place(&self, d: &Draft, since: Option<&[FileDiff]>) -> Option<(Option<i64>, Option<i64>)> {
        if d.subject == DraftSubject::File {
            // A file comment only needs the file to be in the PR diff.
            return self
                .pr_files
                .iter()
                .any(|f| f.path == d.path)
                .then_some((None, None));
        }
        let side = d.side?;
        let line = u32::try_from(d.line?).ok()?;
        let start = match d.start_line {
            Some(s) => u32::try_from(s).ok().filter(|s| *s <= line)?,
            None => line,
        };
        if start != line && d.start_side.is_some_and(|s| s != side) {
            return None;
        }
        if line - start > 2000 {
            return None;
        }
        let pr_hunks = self.pr_hunks(&d.path)?;
        let (new_start, new_line) = match side {
            // A base line only stays put while the PR base is unchanged, and the draft does not
            // store the base sha it was made against: it stays stale.
            DiffSide::Left => return None,
            DiffSide::Right => {
                let changes = since?;
                let touched = changes
                    .iter()
                    .find(|f| f.path == d.path || f.old_path.as_deref() == Some(d.path.as_str()));
                let Some(f) = touched else {
                    // Not listed means untouched only when the list is complete: GitHub stops at
                    // 300 files, and a file past the cap may have changed.
                    if changes.len() >= COMPARE_FILE_CAP {
                        return None;
                    }
                    // Untouched since the draft's head: same lines.
                    return self.commentable(&pr_hunks, side, start, line);
                };
                if f.path != d.path || f.old_path.as_deref().is_some_and(|o| o != d.path) {
                    return None;
                }
                let h = hunks::parse(f.patch.as_deref()?);
                // Every line of the range must survive unchanged and keep its distance.
                let new_start = hunks::map_old_line(&h, start)?;
                for n in start..=line {
                    hunks::map_old_line(&h, n)?;
                }
                let new_line = hunks::map_old_line(&h, line)?;
                if new_line - new_start != line - start {
                    return None;
                }
                (new_start, new_line)
            }
        };
        self.commentable(&pr_hunks, side, new_start, new_line)
    }

    /// The lines must sit in one hunk of the PR diff, the only place GitHub takes comments.
    fn commentable(
        &self,
        pr_hunks: &[hunks::Hunk],
        side: DiffSide,
        start: u32,
        line: u32,
    ) -> Option<(Option<i64>, Option<i64>)> {
        let a = hunks::hunk_of(pr_hunks, side, start)?;
        let b = hunks::hunk_of(pr_hunks, side, line)?;
        (a == b).then(|| {
            (
                Some(i64::from(line)),
                (start != line).then_some(i64::from(start)),
            )
        })
    }
}

async fn move_drafts(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(input): Json<MoveDraftsInput>,
) -> ApiResult<Json<MoveDraftsReply>> {
    let (cx, m) = prepare_at(&st, &key, &input.expected_head_sha).await?;
    let stale: Vec<Draft> = st
        .db
        .list_drafts(&key)
        .await?
        .into_iter()
        .filter(|d| {
            d.head_sha != m.head_sha
                && (matches!(d.state, DraftState::Draft | DraftState::Failed)
                    // A post of unknown outcome (timeout): nothing is in flight.
                    || (d.state == DraftState::Posting && d.error.is_some()))
        })
        .collect();
    if stale.is_empty() {
        return Ok(Json(MoveDraftsReply { moved: 0, kept: 0 }));
    }
    // Reads only: the PR diff at the live head, and what changed since each old head.
    let listed = cx.adapter.list_files(&cx.pr, &m.head_sha).await;
    note_budget(&st, &cx);
    let pr_files = listed.map_err(forge_error)?;
    let mctx = MoveCtx {
        pr_files: &pr_files,
    };
    let mut since: Vec<(String, Option<Vec<FileDiff>>)> = Vec::new();
    let (mut moved, mut kept) = (0u32, 0u32);
    for d in &stale {
        // Only a draft on a base line needs no comparison.
        let needs_compare = d.subject == DraftSubject::Line && d.side == Some(DiffSide::Right);
        let changes = if needs_compare {
            if !since.iter().any(|(sha, _)| *sha == d.head_sha) {
                let compared = cx.adapter.compare(&cx.pr, &d.head_sha, &m.head_sha).await;
                note_budget(&st, &cx);
                // A commit that left the branch (force push) cannot be compared: nothing moves.
                let files = match compared {
                    Ok((files, status)) if status == "ahead" => Some(files),
                    _ => None,
                };
                since.push((d.head_sha.clone(), files));
            }
            since
                .iter()
                .find(|(sha, _)| *sha == d.head_sha)
                .and_then(|(_, f)| f.as_deref())
        } else {
            None
        };
        let done = match mctx.place(d, changes) {
            Some((line, start_line)) => {
                st.db
                    .move_draft(
                        d.id,
                        &d.head_sha,
                        &m.head_sha,
                        line,
                        start_line,
                        Timestamp::now(),
                    )
                    .await?
            }
            None => false,
        };
        if done {
            moved += 1;
        } else {
            kept += 1;
        }
    }
    Ok(Json(MoveDraftsReply { moved, kept }))
}

async fn discard_stale(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(input): Json<MoveDraftsInput>,
) -> ApiResult<StatusCode> {
    // Only the drafts stale at the head the UI shows go; a newer head is a 409.
    let (_cx, m) = prepare_at(&st, &key, &input.expected_head_sha).await?;
    st.db.delete_stale_drafts(&key, &m.head_sha).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn clear_drafts(
    State(st): State<AppState>,
    Path(key): Path<String>,
) -> ApiResult<StatusCode> {
    context(&st, &key).await?;
    st.db.delete_drafts(&key).await?;
    st.ai.emit(ServerEvent::AiFindings { pr_key: key });
    Ok(StatusCode::NO_CONTENT)
}

// ---- review draft ----

async fn get_review_draft(
    State(st): State<AppState>,
    Path(key): Path<String>,
) -> ApiResult<Json<ReviewDraft>> {
    context(&st, &key).await?;
    let stored = st.db.get_review_draft(&key).await?;
    Ok(Json(stored.unwrap_or_else(|| ReviewDraft {
        pr_key: key,
        verdict: None,
        summary: String::new(),
        updated_at: Timestamp::now(),
    })))
}

async fn put_review_draft(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(input): Json<ReviewDraftInput>,
) -> ApiResult<Json<ReviewDraft>> {
    check_summary(&input.summary)?;
    if let Some(v) = &input.verdict
        && !matches!(v.as_str(), "comment" | "approve" | "requestChanges")
    {
        return Err(ApiError::bad_request("unknown verdict"));
    }
    context(&st, &key).await?;
    let saved = st
        .db
        .put_review_draft(&key, input.verdict, &input.summary, Timestamp::now())
        .await?;
    Ok(Json(saved))
}

// ---- comments ----

async fn create_comment(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(input): Json<NewCommentInput>,
) -> ApiResult<Json<WriteOk>> {
    let NewCommentInput {
        comment: mut c,
        expected_head_sha,
    } = input;
    check_body(&c.body)?;
    let (action, summary) = match c.subject {
        CommentSubject::Pr => {
            (c.path, c.side, c.line) = (None, None, None);
            (c.start_line, c.start_side) = (None, None);
            (
                AuditAction::CommentPr,
                "Comment posted on the PR".to_owned(),
            )
        }
        CommentSubject::File => {
            let path = c.path.as_deref().unwrap_or_default();
            check_path(path)?;
            let summary = format!("File comment posted ({path})");
            (c.side, c.line, c.start_line, c.start_side) = (None, None, None, None);
            (AuditAction::CommentFile, summary)
        }
        CommentSubject::Line => {
            let path = c.path.as_deref().unwrap_or_default();
            check_path(path)?;
            let (Some(side), Some(line)) = (c.side, c.line) else {
                return Err(ApiError::bad_request(
                    "a line comment needs a side and a line",
                ));
            };
            if line == 0 || c.start_line.is_some_and(|s| s == 0 || s > line) {
                return Err(ApiError::bad_request("invalid line range"));
            }
            c.start_line = range_start(c.start_line, line);
            c.start_side = c.start_line.map(|_| c.start_side.unwrap_or(side));
            let summary = format!(
                "Line comment posted ({})",
                place(path, c.start_line, Some(line))
            );
            (AuditAction::CommentLine, summary)
        }
    };
    let (cx, m) = if c.subject == CommentSubject::Pr {
        prepare(&st, &key).await?
    } else {
        let expected = expected_head_sha
            .ok_or_else(|| ApiError::bad_request("expectedHeadSha is required"))?;
        prepare_at(&st, &key, &expected).await?
    };
    c.body = disclosure::append(&c.body);
    let result = cx
        .adapter
        .post_comment(&cx.pr, &m.node_id, &m.head_sha, c)
        .await;
    note_budget(&st, &cx);
    match result {
        Ok(posted) => {
            let url = nonempty(posted.url);
            done(&st, &cx, &key, action, summary, url.clone()).await;
            Ok(Json(WriteOk {
                ok: true,
                url,
                warning: None,
            }))
        }
        Err(e) => Err(failed(&st, &cx, action, summary, e).await),
    }
}

/// The thread must belong to this PR (from a fresh PR detail), else 404.
/// With `pr_level`, a PR-level comment counts too when the forge has replies to them
/// (Bitbucket, decision 96).
async fn own_thread(
    st: &AppState,
    cx: &Ctx,
    key: &str,
    thread_id: &str,
    pr_level: bool,
) -> ApiResult<()> {
    let detail = detail_of(st, cx, key).await?;
    let on_pr = pr_level
        && detail.caps.pr_comment_replies
        && detail.comments.iter().any(|c| c.id == thread_id);
    if on_pr || detail.threads.iter().any(|t| t.id == thread_id) {
        Ok(())
    } else {
        Err(not_found("no such thread"))
    }
}

async fn reply(
    State(st): State<AppState>,
    Path((key, thread_id)): Path<(String, String)>,
    Json(input): Json<BodyInput>,
) -> ApiResult<Json<WriteOk>> {
    check_body(&input.body)?;
    check_id(&thread_id, "thread id")?;
    let cx = context(&st, &key).await?;
    own_thread(&st, &cx, &key, &thread_id, true).await?;
    let body = disclosure::append(&input.body);
    let result = cx.adapter.reply(&cx.pr, &thread_id, &body).await;
    note_budget(&st, &cx);
    let summary = "Reply posted in a review thread".to_owned();
    match result {
        Ok(posted) => {
            done(
                &st,
                &cx,
                &key,
                AuditAction::CommentReply,
                summary,
                nonempty(posted.url),
            )
            .await;
            Ok(ok_reply())
        }
        Err(e) => Err(failed(&st, &cx, AuditAction::CommentReply, summary, e).await),
    }
}

async fn set_resolved(
    State(st): State<AppState>,
    Path((key, thread_id)): Path<(String, String)>,
    Json(input): Json<ResolveInput>,
) -> ApiResult<Json<WriteOk>> {
    check_id(&thread_id, "thread id")?;
    let cx = context(&st, &key).await?;
    own_thread(&st, &cx, &key, &thread_id, false).await?;
    let result = cx
        .adapter
        .set_thread_resolved(&cx.pr, &thread_id, input.resolved)
        .await;
    note_budget(&st, &cx);
    let (action, summary) = if input.resolved {
        (AuditAction::ThreadResolve, "Thread resolved")
    } else {
        (AuditAction::ThreadUnresolve, "Thread unresolved")
    };
    match result {
        Ok(()) => {
            done(&st, &cx, &key, action, summary.to_owned(), None).await;
            Ok(ok_reply())
        }
        Err(e) => Err(failed(&st, &cx, action, summary.to_owned(), e).await),
    }
}

/// A comment of the PR as the forge shows it right now.
struct Found {
    kind: CommentKind,
    is_mine: bool,
    /// ` (path:line)` for a thread comment, ` on the PR` for a PR-level one.
    at: String,
}

fn find_comment(d: &PrDetail, id: &str) -> Option<Found> {
    if let Some(c) = d.comments.iter().find(|c| c.id == id) {
        return Some(Found {
            kind: c.kind,
            is_mine: c.is_mine,
            at: " on the PR".to_owned(),
        });
    }
    d.threads.iter().find_map(|t| {
        t.comments.iter().find(|c| c.id == id).map(|c| Found {
            kind: c.kind,
            is_mine: c.is_mine,
            at: format!(
                " ({})",
                place(
                    &t.path,
                    t.start_line.or(t.original_start_line),
                    t.line.or(t.original_line)
                )
            ),
        })
    })
}

/// The comment, from a fresh PR detail, and only when it is the viewer's.
async fn own_comment(
    st: &AppState,
    cx: &Ctx,
    key: &str,
    id: &str,
    kind: Option<CommentKind>,
) -> ApiResult<Found> {
    check_id(id, "comment id")?;
    let detail = detail_of(st, cx, key).await?;
    let found = find_comment(&detail, id).ok_or_else(|| not_found("no such comment"))?;
    if !found.is_mine {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "notYours",
            "You can only change your own comments",
        ));
    }
    if kind.is_some_and(|k| k != found.kind) {
        return Err(ApiError::bad_request("the comment kind does not match"));
    }
    Ok(found)
}

async fn edit_comment(
    State(st): State<AppState>,
    Path((key, comment_id)): Path<(String, String)>,
    Json(input): Json<EditCommentInput>,
) -> ApiResult<Json<WriteOk>> {
    let body = disclosure::append(&disclosure::strip(&input.body));
    if disclosure::strip(&body).is_empty() {
        return Err(ApiError::bad_request("the text is empty"));
    }
    check_body(&body)?;
    let cx = context(&st, &key).await?;
    let found = own_comment(&st, &cx, &key, &comment_id, Some(input.kind)).await?;
    let result = cx
        .adapter
        .edit_comment(&cx.pr, &comment_id, found.kind, &body)
        .await;
    note_budget(&st, &cx);
    let summary = format!("Comment edited{}", found.at);
    match result {
        Ok(()) => {
            done(&st, &cx, &key, AuditAction::CommentEdit, summary, None).await;
            Ok(ok_reply())
        }
        Err(e) => Err(failed(&st, &cx, AuditAction::CommentEdit, summary, e).await),
    }
}

#[derive(Deserialize)]
struct KindQuery {
    #[serde(default)]
    kind: Option<CommentKind>,
}

async fn remove_comment(
    State(st): State<AppState>,
    Path((key, comment_id)): Path<(String, String)>,
    Query(q): Query<KindQuery>,
) -> ApiResult<StatusCode> {
    let cx = context(&st, &key).await?;
    let found = own_comment(&st, &cx, &key, &comment_id, q.kind).await?;
    let result = cx
        .adapter
        .delete_comment(&cx.pr, &comment_id, found.kind)
        .await;
    note_budget(&st, &cx);
    let summary = format!("Comment deleted{}", found.at);
    match result {
        Ok(()) => {
            done(&st, &cx, &key, AuditAction::CommentDelete, summary, None).await;
            Ok(StatusCode::NO_CONTENT)
        }
        Err(e) => Err(failed(&st, &cx, AuditAction::CommentDelete, summary, e).await),
    }
}

// ---- review ----

pub(crate) fn thread_of(d: &Draft) -> ReviewThreadInput {
    let to_u32 = |v: Option<i64>| v.and_then(|v| u32::try_from(v).ok());
    let line = to_u32(d.line);
    let start_line = match line {
        Some(l) => range_start(to_u32(d.start_line), l),
        None => None,
    };
    ReviewThreadInput {
        path: d.path.clone(),
        subject: match d.subject {
            DraftSubject::Line => CommentSubject::Line,
            DraftSubject::File => CommentSubject::File,
        },
        side: d.side,
        line,
        start_line,
        start_side: start_line.and(d.start_side),
        body: disclosure::append(&d.body),
    }
}

pub(crate) fn review_action(v: ReviewVerdict) -> (AuditAction, &'static str) {
    match v {
        ReviewVerdict::Comment => (AuditAction::ReviewComment, "Review posted"),
        ReviewVerdict::Approve => (AuditAction::ReviewApprove, "Approved"),
        ReviewVerdict::RequestChanges => (AuditAction::ReviewRequestChanges, "Changes requested"),
    }
}

async fn submit_review(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(req): Json<SubmitReviewRequest>,
) -> ApiResult<Json<SubmitResult>> {
    let summary = req.summary.trim().to_owned();
    check_summary(&summary)?;
    check_id(&req.expected_head_sha, "expectedHeadSha")?;
    let cx = context(&st, &key).await?;
    if !cx.adapter.caps().atomic_review {
        // Bitbucket: one call per step, with resume (M4 spec 7.1).
        return submit::submit_sequenced(&st, &key, cx, req, summary).await;
    }
    let m = live_meta(&st, &cx, &key).await?;
    if m.head_sha != req.expected_head_sha {
        return Err(head_changed());
    }

    let now = Timestamp::now();
    let mut ids: Vec<i64> = req.draft_ids.clone();
    ids.sort_unstable();
    ids.dedup();
    let wanted: HashSet<i64> = ids.iter().copied().collect();
    let all = st.db.list_drafts(&key).await?;
    if let Some(unknown) = wanted.iter().find(|id| !all.iter().any(|d| d.id == **id)) {
        return Err(ApiError::bad_request(format!("unknown draft {unknown}")));
    }
    // A draft written on an older commit is stale: it must be moved or discarded first.
    if all
        .iter()
        .any(|d| wanted.contains(&d.id) && d.head_sha != m.head_sha)
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "staleDrafts",
            STALE_DRAFTS_MESSAGE,
        ));
    }
    if ids.is_empty() && summary.is_empty() && req.verdict != ReviewVerdict::Approve {
        return Err(ApiError::bad_request(
            "Nothing to submit: add a summary or at least one comment",
        ));
    }

    // One atomic claim: a second submit of the same drafts finds them `posting`.
    let picked: Vec<Draft> = match st
        .db
        .claim_drafts_for_posting(&key, &ids, now, STALE_POSTING_SECS)
        .await?
    {
        ClaimOutcome::Claimed(drafts) => drafts,
        ClaimOutcome::Unknown(id) => {
            return Err(ApiError::bad_request(format!("unknown draft {id}")));
        }
        ClaimOutcome::Busy => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "draftBusy",
                "A review is already being posted",
            ));
        }
    };
    let input = SubmitReviewInput {
        commit_sha: m.head_sha.clone(),
        verdict: req.verdict,
        body: if summary.is_empty() {
            String::new()
        } else {
            disclosure::append(&summary)
        },
        threads: picked.iter().map(thread_of).collect(),
    };
    let result = cx.adapter.submit_review(&cx.pr, &m.node_id, input).await;
    note_budget(&st, &cx);

    let (action, label) = review_action(req.verdict);
    let audit_summary = if picked.is_empty() {
        label.to_owned()
    } else {
        format!("{label} with {}", plural(picked.len()))
    };
    let now = Timestamp::now();
    match result {
        Ok(outcome) => {
            for d in &picked {
                if let Err(e) = st
                    .db
                    .set_draft_state(d.id, DraftState::Posted, None, None, now)
                    .await
                {
                    tracing::warn!("could not mark a draft posted: {e}");
                }
            }
            if let Err(e) = st.db.delete_review_draft(&key).await {
                tracing::warn!("could not delete the review draft: {e}");
            }
            if let Err(e) = st.db.set_last_reviewed_head_sha(&key, &m.head_sha).await {
                tracing::warn!("could not record the reviewed head: {e}");
            }
            done(
                &st,
                &cx,
                &key,
                action,
                audit_summary,
                outcome.review_url.clone(),
            )
            .await;
            Ok(Json(SubmitResult {
                ok: true,
                review_url: outcome.review_url,
                error: None,
                items: picked
                    .iter()
                    .map(|d| SubmitItemResult {
                        draft_id: d.id,
                        ok: true,
                        error: None,
                    })
                    .collect(),
                posted: u32::try_from(picked.len()).unwrap_or(u32::MAX),
                total: u32::try_from(picked.len()).unwrap_or(u32::MAX),
                failed_at: None,
                head_changed: false,
            }))
        }
        Err(e) => {
            let failing = match &e {
                ForgeError::ReviewFailed {
                    thread_index: Some(i),
                    ..
                } => Some(*i),
                _ => None,
            };
            let message = forge_message(&e);
            let mut items = Vec::with_capacity(picked.len());
            for (i, d) in picked.iter().enumerate() {
                let is_failing = failing == Some(i);
                let (state, error) = if is_failing {
                    (DraftState::Failed, Some(message.clone()))
                } else {
                    (DraftState::Draft, None)
                };
                if let Err(db_err) = st
                    .db
                    .set_draft_state(d.id, state, error.clone(), None, now)
                    .await
                {
                    tracing::warn!("could not reset a draft: {db_err}");
                }
                items.push(SubmitItemResult {
                    draft_id: d.id,
                    ok: false,
                    error,
                });
            }
            audit::record(
                &st,
                &cx.pr,
                action,
                audit_summary,
                AuditResult::Failed,
                Some(&e.to_string()),
                None,
            )
            .await;
            Ok(Json(SubmitResult {
                ok: false,
                review_url: None,
                error: Some(message),
                items,
                posted: 0,
                total: u32::try_from(picked.len()).unwrap_or(u32::MAX),
                failed_at: None,
                head_changed: false,
            }))
        }
    }
}

// ---- withdraw (decision 93) ----

/// Withdraw the viewer's approval or change request by dismissing that review.
async fn dismiss_review(
    State(st): State<AppState>,
    Path((key, review_id)): Path<(String, String)>,
    Json(input): Json<DismissInput>,
) -> ApiResult<Json<WriteOk>> {
    check_body(&input.message)?;
    check_id(&review_id, "review id")?;
    let cx = context(&st, &key).await?;
    // The review must be the viewer's own, from a fresh detail.
    let detail = detail_of(&st, &cx, &key).await?;
    let review = detail
        .reviews
        .iter()
        .find(|r| r.id == review_id)
        .ok_or_else(|| not_found("no such review"))?;
    if !review.author.eq_ignore_ascii_case(&detail.viewer) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "notYours",
            "You can only withdraw your own review",
        ));
    }
    let (action, summary) = match review.state {
        ReviewerState::Approved => (AuditAction::ReviewWithdraw, "Approval withdrawn"),
        ReviewerState::ChangesRequested => {
            (AuditAction::ReviewWithdraw, "Change request withdrawn")
        }
        _ => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "notWithdrawable",
                "Only an approval or a change request can be withdrawn",
            ));
        }
    };
    if !detail.can_dismiss {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "tokenPermission",
            "Withdrawing a review needs write access to the repository",
        ));
    }
    let message = disclosure::append(&input.message);
    let result = cx.adapter.dismiss_review(&review_id, &message).await;
    note_budget(&st, &cx);
    match result {
        Ok(()) => {
            done(&st, &cx, &key, action, summary.to_owned(), None).await;
            Ok(ok_reply())
        }
        Err(e) => Err(failed(&st, &cx, action, summary.to_owned(), e).await),
    }
}

/// Withdraw my approval or change request as its own call (Bitbucket, M4 spec 7). The
/// UI offers it per my participant state: approved shows "withdraw approval", changes
/// requested shows "withdraw change request". GitHub keeps `dismiss_review` above.
async fn withdraw_verdict(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(input): Json<WithdrawInput>,
) -> ApiResult<Json<WriteOk>> {
    let (want, action, summary) = match input.verdict {
        ReviewVerdict::Approve => (
            ReviewerState::Approved,
            AuditAction::ReviewWithdraw,
            "Approval withdrawn",
        ),
        ReviewVerdict::RequestChanges => (
            ReviewerState::ChangesRequested,
            AuditAction::ReviewWithdraw,
            "Change request withdrawn",
        ),
        ReviewVerdict::Comment => {
            return Err(ApiError::bad_request(
                "only an approval or a change request can be withdrawn",
            ));
        }
    };
    let cx = context(&st, &key).await?;
    if cx.adapter.caps().atomic_review {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "unsupported",
            "This forge withdraws a review by dismissing it",
        ));
    }
    // My state, from a fresh detail: only a verdict I hold can be withdrawn.
    let detail = detail_of(&st, &cx, &key).await?;
    if !detail.reviewers.iter().any(|r| r.is_me && r.state == want) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "notWithdrawable",
            "Only an approval or a change request of yours can be withdrawn",
        ));
    }
    let result = cx.adapter.set_verdict(&cx.pr, input.verdict, false).await;
    note_budget(&st, &cx);
    match result {
        Ok(()) => {
            done(&st, &cx, &key, action, summary.to_owned(), None).await;
            Ok(ok_reply())
        }
        Err(e) => Err(failed(&st, &cx, action, summary.to_owned(), e).await),
    }
}

// ---- merge, close, reopen ----

async fn merge_options(
    State(st): State<AppState>,
    Path(key): Path<String>,
) -> ApiResult<Json<MergeOptionsReply>> {
    let cx = context(&st, &key).await?;
    let result = cx.adapter.merge_options(&cx.pr).await;
    note_budget(&st, &cx);
    let options = result.map_err(forge_error)?;
    let contents_write = if st.db.contents_write_denied(cx.account_id).await? {
        ContentsWrite::No
    } else {
        ContentsWrite::Unknown
    };
    Ok(Json(MergeOptionsReply {
        options,
        contents_write,
    }))
}

fn method_label(m: MergeMethod) -> &'static str {
    match m {
        MergeMethod::Merge => "a merge commit",
        MergeMethod::Squash => "squash",
        MergeMethod::Rebase => "rebase",
        MergeMethod::FastForward => "a fast-forward",
        MergeMethod::SquashFastForward => "squash with fast-forward",
        MergeMethod::RebaseFastForward => "rebase with fast-forward",
        MergeMethod::RebaseMerge => "rebase with a merge commit",
    }
}

async fn merge(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(req): Json<MergeRequest>,
) -> ApiResult<Json<WriteOk>> {
    if req.expected_head_sha.is_empty() {
        return Err(ApiError::bad_request("expectedHeadSha is required"));
    }
    check_summary(&req.commit_headline)?;
    check_summary(&req.commit_body)?;
    let (cx, m) = prepare(&st, &key).await?;
    if cx.pr.forge == Forge::Bitbucket {
        // Bitbucket's merge call has no expected-head parameter (GitHub's `expectedHeadOid`),
        // so the head is checked here, right before the POST. A push in the few milliseconds
        // between this check and the merge still merges the new head: the window is small
        // and accepted (M4 spec 7.4).
        let live = cx.adapter.head_sha(&cx.pr).await;
        note_budget(&st, &cx);
        let live = live.map_err(forge_error)?;
        if live != req.expected_head_sha {
            audit::record(
                &st,
                &cx.pr,
                AuditAction::PrMerge,
                "Merge refused: new commits were pushed".to_owned(),
                AuditResult::Failed,
                Some("head moved since the PR was loaded"),
                None,
            )
            .await;
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "headChanged",
                MERGE_HEAD_MOVED_MESSAGE,
            ));
        }
    }
    let method = req.method;
    let result = cx.adapter.merge(&cx.pr, &m.node_id, req).await;
    note_budget(&st, &cx);
    let base = format!("Merged with {}", method_label(method));
    match result {
        Ok(outcome) => {
            let summary = match outcome.branch {
                BranchOutcome::Kept => base,
                BranchOutcome::Deleted => format!("{base}, source branch deleted"),
                BranchOutcome::SkippedCrossRepo => {
                    format!("{base}, source branch not deleted (it lives in a fork)")
                }
                BranchOutcome::DeleteFailed => {
                    format!("{base}, source branch could not be deleted")
                }
            };
            done(&st, &cx, &key, AuditAction::PrMerge, summary, None).await;
            drop_worktree(&st, &key);
            Ok(Json(WriteOk {
                ok: true,
                url: None,
                warning: outcome.warning,
            }))
        }
        Err(e) => {
            // Only GitHub's personal-access-token refusal of the merge itself means the
            // token lacks Contents: write; any other permission error keeps its message.
            let permission = matches!(
                &e,
                ForgeError::TokenPermission { message } if message.contains(PAT_MESSAGE)
            );
            if permission && let Err(db_err) = st.db.set_contents_write_denied(cx.account_id).await
            {
                tracing::warn!("could not set the contents-write flag: {db_err}");
            }
            // GitHub refuses a merge whose expectedHeadOid is no longer the head.
            let head_moved = matches!(
                &e,
                ForgeError::Http { message, .. } if message.contains(HEAD_MODIFIED_MESSAGE)
            );
            let err = failed(&st, &cx, AuditAction::PrMerge, "Merge failed".to_owned(), e).await;
            if head_moved {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "headChanged",
                    MERGE_HEAD_MOVED_MESSAGE,
                ));
            }
            if permission {
                return Err(ApiError::new(
                    StatusCode::FORBIDDEN,
                    "tokenPermission",
                    MERGE_PERMISSION_MESSAGE,
                ));
            }
            Err(err)
        }
    }
}

async fn set_state(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(input): Json<PrStateInput>,
) -> ApiResult<Json<WriteOk>> {
    let (cx, m) = prepare(&st, &key).await?;
    let close = input.action == PrStateAction::Close;
    if !close && !cx.adapter.caps().reopen {
        // Bitbucket has no reopen (decline is final).
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "unsupported",
            "This forge cannot reopen a pull request",
        ));
    }
    let result = cx.adapter.set_pr_state(&cx.pr, &m.node_id, close).await;
    note_budget(&st, &cx);
    let (action, summary) = if close {
        (AuditAction::PrClose, "Pull request closed")
    } else {
        (AuditAction::PrReopen, "Pull request reopened")
    };
    match result {
        Ok(()) => {
            done(&st, &cx, &key, action, summary.to_owned(), None).await;
            if close {
                drop_worktree(&st, &key);
            }
            Ok(ok_reply())
        }
        Err(e) => Err(failed(&st, &cx, action, summary.to_owned(), e).await),
    }
}

/// Removes the checkout worktree of a merged or closed PR in the background (M8 spec 4.8).
/// A worktree a run still uses stays; the sweeper takes it later.
fn drop_worktree(st: &AppState, key: &str) {
    let wt = st.ai.worktrees().clone();
    let key = key.to_owned();
    tokio::spawn(async move {
        wt.remove_pr(&key).await;
    });
}

// ---- file content (read only) ----

#[derive(Deserialize)]
struct FileQuery {
    path: String,
    sha: String,
}

async fn get_file(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Query(q): Query<FileQuery>,
) -> ApiResult<Json<FileContent>> {
    check_path(&q.path)?;
    if !(7..=64).contains(&q.sha.len()) || !q.sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ApiError::bad_request("invalid sha"));
    }
    let cx = context(&st, &key).await?;
    let result = cx.adapter.get_file(&cx.pr, &q.sha, &q.path).await;
    note_budget(&st, &cx);
    Ok(Json(result.map_err(forge_error)?))
}
