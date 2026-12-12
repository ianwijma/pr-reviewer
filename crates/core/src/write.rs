//! Write-side data (M3 spec section 3): draft comments, the review draft,
//! the action (audit) log, and the per-account contents-write flag.
//! camelCase JSON, ids are numbers, timestamps are RFC 3339.

use jiff::Timestamp;
use rusqlite::{OptionalExtension, Row, params, params_from_iter, types::Value};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use ts_rs::TS;

use crate::db::{Db, DbResult};
use crate::review::DiffSide;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DraftSubject {
    Line,
    File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DraftState {
    Draft,
    Posting,
    Posted,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DraftOrigin {
    #[default]
    Human,
    Ai,
}

/// A local draft comment, not yet on the forge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Draft {
    #[ts(type = "number")]
    pub id: i64,
    pub pr_key: String,
    pub subject: DraftSubject,
    pub path: String,
    #[ts(optional)]
    pub side: Option<DiffSide>,
    #[ts(type = "number", optional)]
    pub line: Option<i64>,
    #[ts(type = "number", optional)]
    pub start_line: Option<i64>,
    #[ts(optional)]
    pub start_side: Option<DiffSide>,
    pub body: String,
    pub origin: DraftOrigin,
    #[ts(optional)]
    pub finding_id: Option<String>,
    pub head_sha: String,
    pub state: DraftState,
    #[ts(optional)]
    pub error: Option<String>,
    #[ts(optional)]
    pub remote_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    /// Written on an older commit than the live head (decision 92). Filled by the server on
    /// read; never stored.
    #[serde(default)]
    pub stale: bool,
}

/// Result of `claim_drafts_for_posting`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimOutcome {
    /// Every draft is now `posting`; the drafts as they were claimed, in the order asked.
    Claimed(Vec<Draft>),
    /// This id is not an unposted draft of the PR.
    Unknown(i64),
    /// A draft is already being posted (or posted); nothing was changed.
    Busy,
}

/// The non-comment steps of a sequenced submit (M4 spec 7.1). Table `submit_step`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubmitStepKind {
    /// The summary as a PR comment.
    Summary,
    /// The approve / request-changes call.
    Verdict,
    /// The short disclosure comment after the verdict (decisions 11, 24).
    Note,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubmitStepState {
    Pending,
    Posting,
    Posted,
    Failed,
}

/// One row of `submit_step`: what a sequenced submit did for a step, so a retry
/// resumes at the first step that is not posted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmitStep {
    pub pr_key: String,
    pub run_id: String,
    pub kind: SubmitStepKind,
    pub state: SubmitStepState,
    pub remote_id: Option<String>,
    pub error: Option<String>,
}

/// Input for a new draft. `now` becomes created_at and updated_at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewDraft {
    pub pr_key: String,
    pub subject: DraftSubject,
    pub path: String,
    pub side: Option<DiffSide>,
    pub line: Option<i64>,
    pub start_line: Option<i64>,
    pub start_side: Option<DiffSide>,
    pub body: String,
    pub origin: DraftOrigin,
    pub finding_id: Option<String>,
    pub head_sha: String,
    pub now: Timestamp,
}

/// The batched review text and verdict for a PR. `verdict` is the wire name
/// chosen by the UI (`comment`, `approve`, `requestChanges`) or none yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReviewDraft {
    pub pr_key: String,
    #[ts(optional)]
    pub verdict: Option<String>,
    pub summary: String,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum AuditAction {
    #[serde(rename = "comment.line")]
    CommentLine,
    #[serde(rename = "comment.file")]
    CommentFile,
    #[serde(rename = "comment.pr")]
    CommentPr,
    #[serde(rename = "comment.reply")]
    CommentReply,
    #[serde(rename = "comment.edit")]
    CommentEdit,
    #[serde(rename = "comment.delete")]
    CommentDelete,
    #[serde(rename = "thread.resolve")]
    ThreadResolve,
    #[serde(rename = "thread.unresolve")]
    ThreadUnresolve,
    #[serde(rename = "review.comment")]
    ReviewComment,
    #[serde(rename = "review.approve")]
    ReviewApprove,
    #[serde(rename = "review.request_changes")]
    ReviewRequestChanges,
    #[serde(rename = "review.withdraw")]
    ReviewWithdraw,
    #[serde(rename = "pr.merge")]
    PrMerge,
    #[serde(rename = "pr.close")]
    PrClose,
    #[serde(rename = "pr.reopen")]
    PrReopen,
    #[serde(rename = "task.create")]
    TaskCreate,
    #[serde(rename = "task.edit")]
    TaskEdit,
    #[serde(rename = "task.resolve")]
    TaskResolve,
    #[serde(rename = "task.reopen")]
    TaskReopen,
    #[serde(rename = "task.delete")]
    TaskDelete,
    /// Local bulk actions (decision 179).
    #[serde(rename = "local.done")]
    LocalDone,
    #[serde(rename = "local.snooze")]
    LocalSnooze,
    #[serde(rename = "local.tag")]
    LocalTag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AuditResult {
    Ok,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AuditEntry {
    #[ts(type = "number")]
    pub id: i64,
    pub at: Timestamp,
    pub forge: String,
    #[ts(optional)]
    pub pr_key: Option<String>,
    #[ts(optional)]
    pub repo: Option<String>,
    #[ts(type = "number", optional)]
    pub number: Option<i64>,
    pub action: AuditAction,
    pub summary: String,
    #[ts(optional)]
    pub bulk_id: Option<String>,
    pub result: AuditResult,
    #[ts(optional)]
    pub detail: Option<String>,
    #[ts(optional)]
    pub url: Option<String>,
}

/// Input for a new audit row. Never put tokens or full comment bodies in
/// `summary` or `detail`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAuditEntry {
    pub at: Timestamp,
    pub forge: String,
    pub pr_key: Option<String>,
    pub repo: Option<String>,
    pub number: Option<i64>,
    pub action: AuditAction,
    pub summary: String,
    pub bulk_id: Option<String>,
    pub result: AuditResult,
    pub detail: Option<String>,
    pub url: Option<String>,
}

/// Filters for [`Db::query_audit`]. Newest first; `before` is an exclusive
/// id cursor for paging (pass the last id of the previous page).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuditQuery {
    pub action: Option<AuditAction>,
    pub result: Option<AuditResult>,
    pub bulk_id: Option<String>,
    pub limit: Option<u32>,
    pub before: Option<i64>,
}

/// One page of audit rows plus the count matching the filters (ignoring
/// `limit` and `before`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditPage {
    pub entries: Vec<AuditEntry>,
    pub total: i64,
}

pub(crate) fn enum_text<T: Serialize>(v: &T) -> String {
    match serde_json::to_value(v) {
        Ok(serde_json::Value::String(s)) => s,
        _ => String::new(),
    }
}

fn parse_enum<T: DeserializeOwned>(idx: usize, s: &str) -> rusqlite::Result<T> {
    serde_json::from_value(serde_json::Value::String(s.to_owned())).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(idx, rusqlite::types::Type::Text, Box::new(e))
    })
}

pub(crate) fn side_text(s: Option<DiffSide>) -> Option<String> {
    s.map(|s| enum_text(&s).to_uppercase())
}

pub(crate) fn side_col(row: &Row<'_>, idx: usize) -> rusqlite::Result<Option<DiffSide>> {
    let s: Option<String> = row.get(idx)?;
    s.map(|s| parse_enum(idx, &s.to_lowercase())).transpose()
}

pub(crate) fn enum_col<T: DeserializeOwned>(row: &Row<'_>, idx: usize) -> rusqlite::Result<T> {
    let s: String = row.get(idx)?;
    parse_enum(idx, &s)
}

pub(crate) fn ts_col(row: &Row<'_>, idx: usize) -> rusqlite::Result<Timestamp> {
    let s: String = row.get(idx)?;
    s.parse().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(idx, rusqlite::types::Type::Text, Box::new(e))
    })
}

const DRAFT_COLS: &str = "id, pr_key, subject, path, side, line, start_line, start_side, body, \
     origin, finding_id, head_sha, state, error, remote_id, created_at, updated_at";

fn draft_row(r: &Row<'_>) -> rusqlite::Result<Draft> {
    Ok(Draft {
        id: r.get(0)?,
        pr_key: r.get(1)?,
        subject: enum_col(r, 2)?,
        path: r.get(3)?,
        side: side_col(r, 4)?,
        line: r.get(5)?,
        start_line: r.get(6)?,
        start_side: side_col(r, 7)?,
        body: r.get(8)?,
        origin: enum_col(r, 9)?,
        finding_id: r.get(10)?,
        head_sha: r.get(11)?,
        state: enum_col(r, 12)?,
        error: r.get(13)?,
        remote_id: r.get(14)?,
        created_at: ts_col(r, 15)?,
        updated_at: ts_col(r, 16)?,
        stale: false,
    })
}

const AUDIT_COLS: &str =
    "id, at, forge, pr_key, repo, number, action, summary, bulk_id, result, detail, url";

fn audit_row(r: &Row<'_>) -> rusqlite::Result<AuditEntry> {
    Ok(AuditEntry {
        id: r.get(0)?,
        at: ts_col(r, 1)?,
        forge: r.get(2)?,
        pr_key: r.get(3)?,
        repo: r.get(4)?,
        number: r.get(5)?,
        action: enum_col(r, 6)?,
        summary: r.get(7)?,
        bulk_id: r.get(8)?,
        result: enum_col(r, 9)?,
        detail: r.get(10)?,
        url: r.get(11)?,
    })
}

fn contents_write_key(account_id: i64) -> String {
    format!("contents_write:{account_id}")
}

impl Db {
    // drafts

    /// Drafts for a PR that are not yet posted (draft, posting, failed), oldest first.
    pub async fn list_drafts(&self, pr_key: &str) -> DbResult<Vec<Draft>> {
        let key = pr_key.to_owned();
        self.read(move |c| {
            let mut st = c.prepare(&format!(
                "SELECT {DRAFT_COLS} FROM draft_comment \
                 WHERE pr_key = ?1 AND state != 'posted' ORDER BY id"
            ))?;
            st.query_map([key], draft_row)?.collect()
        })
        .await
    }

    pub async fn get_draft(&self, id: i64) -> DbResult<Option<Draft>> {
        self.read(move |c| {
            c.query_row(
                &format!("SELECT {DRAFT_COLS} FROM draft_comment WHERE id = ?1"),
                [id],
                draft_row,
            )
            .optional()
        })
        .await
    }

    pub async fn insert_draft(&self, d: NewDraft) -> DbResult<Draft> {
        self.write(move |c| {
            let now = d.now.to_string();
            c.execute(
                "INSERT INTO draft_comment (pr_key, subject, path, side, line, start_line, \
                 start_side, body, origin, finding_id, head_sha, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
                params![
                    d.pr_key,
                    enum_text(&d.subject),
                    d.path,
                    side_text(d.side),
                    d.line,
                    d.start_line,
                    side_text(d.start_side),
                    d.body,
                    enum_text(&d.origin),
                    d.finding_id,
                    d.head_sha,
                    now,
                ],
            )?;
            let id = c.last_insert_rowid();
            c.query_row(
                &format!("SELECT {DRAFT_COLS} FROM draft_comment WHERE id = ?1"),
                [id],
                draft_row,
            )
        })
        .await
    }

    /// Replace the body of an unposted draft of a PR and clear a past failure, in one
    /// conditional UPDATE: a draft that is `posting` (or `posted`) is never touched, so an
    /// edit cannot race a submit. Returns the updated draft, or none when no row matched
    /// (unknown id, other PR, or the draft is being posted).
    pub async fn update_draft_body(
        &self,
        pr_key: &str,
        id: i64,
        body: &str,
        now: Timestamp,
    ) -> DbResult<Option<Draft>> {
        let body = body.to_owned();
        let key = pr_key.to_owned();
        self.write(move |c| {
            let n = c.execute(
                "UPDATE draft_comment SET body = ?3, updated_at = ?4, \
                 state = 'draft', error = NULL \
                 WHERE id = ?1 AND pr_key = ?2 AND (state IN ('draft', 'failed') \
                 OR (state = 'posting' AND error IS NOT NULL))",
                params![id, key, body, now.to_string()],
            )?;
            if n == 0 {
                return Ok(None);
            }
            c.query_row(
                &format!("SELECT {DRAFT_COLS} FROM draft_comment WHERE id = ?1"),
                [id],
                draft_row,
            )
            .optional()
        })
        .await
    }

    /// Delete one unposted draft of a PR, unless it is `posting` (one conditional DELETE).
    /// Returns whether a row was removed.
    pub async fn delete_draft(&self, pr_key: &str, id: i64) -> DbResult<bool> {
        let key = pr_key.to_owned();
        self.write(move |c| {
            c.execute(
                "DELETE FROM draft_comment WHERE id = ?1 AND pr_key = ?2 \
                 AND (state IN ('draft', 'failed') OR (state = 'posting' AND error IS NOT NULL))",
                params![id, key],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// Delete the unposted drafts of a PR written on a head other than `live_head`, except
    /// those being posted. Returns how many were removed.
    pub async fn delete_stale_drafts(&self, pr_key: &str, live_head: &str) -> DbResult<usize> {
        let key = pr_key.to_owned();
        let head = live_head.to_owned();
        self.write(move |c| {
            c.execute(
                "DELETE FROM draft_comment WHERE pr_key = ?1 AND head_sha != ?2 \
                 AND (state IN ('draft', 'failed') OR (state = 'posting' AND error IS NOT NULL))",
                params![key, head],
            )
        })
        .await
    }

    /// Move one draft written on `from_head` to `to_head` with its new line numbers (none
    /// for a file draft). Only a `draft` or `failed` draft still on `from_head` moves; a
    /// failure is cleared. Returns whether a row moved.
    pub async fn move_draft(
        &self,
        id: i64,
        from_head: &str,
        to_head: &str,
        line: Option<i64>,
        start_line: Option<i64>,
        now: Timestamp,
    ) -> DbResult<bool> {
        let (from, to) = (from_head.to_owned(), to_head.to_owned());
        self.write(move |c| {
            c.execute(
                "UPDATE draft_comment SET head_sha = ?3, line = ?4, start_line = ?5, \
                 state = 'draft', error = NULL, updated_at = ?6 \
                 WHERE id = ?1 AND head_sha = ?2 \
                 AND (state IN ('draft', 'failed') OR (state = 'posting' AND error IS NOT NULL))",
                params![id, from, to, line, start_line, now.to_string()],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// Delete every unposted draft of a PR (posted rows stay as history).
    pub async fn delete_drafts(&self, pr_key: &str) -> DbResult<usize> {
        let key = pr_key.to_owned();
        self.write(move |c| {
            c.execute(
                "DELETE FROM draft_comment WHERE pr_key = ?1 AND state != 'posted'",
                [key],
            )
        })
        .await
    }

    /// Set state, error and remote id together (`error` and `remote_id` are
    /// overwritten, pass none to clear). Returns whether the draft exists.
    pub async fn set_draft_state(
        &self,
        id: i64,
        state: DraftState,
        error: Option<String>,
        remote_id: Option<String>,
        now: Timestamp,
    ) -> DbResult<bool> {
        self.write(move |c| {
            c.execute(
                "UPDATE draft_comment SET state = ?2, error = ?3, remote_id = ?4, \
                 updated_at = ?5 WHERE id = ?1",
                params![id, enum_text(&state), error, remote_id, now.to_string()],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// Atomically move the drafts `ids` of a PR to `posting`, in one transaction. Only
    /// drafts in `draft` or `failed` state (or `posting` for longer than `stale_secs`)
    /// can be claimed; any other state, or an unknown id, claims nothing.
    pub async fn claim_drafts_for_posting(
        &self,
        pr_key: &str,
        ids: &[i64],
        now: Timestamp,
        stale_secs: i64,
    ) -> DbResult<ClaimOutcome> {
        let key = pr_key.to_owned();
        let ids = ids.to_vec();
        self.write(move |c| {
            let tx = c.transaction()?;
            let mut claimed = Vec::with_capacity(ids.len());
            for id in &ids {
                let Some(d) = tx
                    .query_row(
                        &format!(
                            "SELECT {DRAFT_COLS} FROM draft_comment \
                             WHERE id = ?1 AND pr_key = ?2 AND state != 'posted'"
                        ),
                        params![id, key],
                        draft_row,
                    )
                    .optional()?
                else {
                    return Ok(ClaimOutcome::Unknown(*id));
                };
                let stale = now.as_second() - d.updated_at.as_second() > stale_secs;
                // A `posting` draft with an error was left by a post of unknown outcome (lost
                // answer): no request is in flight for it, the retry may take it at once.
                let free = matches!(d.state, DraftState::Draft | DraftState::Failed)
                    || (d.state == DraftState::Posting && (stale || d.error.is_some()));
                if !free {
                    return Ok(ClaimOutcome::Busy);
                }
                claimed.push(d);
            }
            for d in &claimed {
                // The state guard makes a lost race affect no row.
                let n = tx.execute(
                    "UPDATE draft_comment SET state = 'posting', error = NULL, \
                     remote_id = NULL, updated_at = ?2 \
                     WHERE id = ?1 AND state = ?3",
                    params![d.id, now.to_string(), enum_text(&d.state)],
                )?;
                if n != 1 {
                    return Ok(ClaimOutcome::Busy);
                }
            }
            tx.commit()?;
            Ok(ClaimOutcome::Claimed(claimed))
        })
        .await
    }

    // submit steps (sequenced submit, M4 spec 7.1)

    /// Steps of the PR's open submit run (a run is deleted when it completes), oldest first.
    pub async fn list_submit_steps(&self, pr_key: &str) -> DbResult<Vec<SubmitStep>> {
        let key = pr_key.to_owned();
        self.read(move |c| {
            let mut st = c.prepare(
                "SELECT pr_key, run_id, kind, state, remote_id, error FROM submit_step \
                 WHERE pr_key = ?1 ORDER BY rowid",
            )?;
            st.query_map([key], |r| {
                Ok(SubmitStep {
                    pr_key: r.get(0)?,
                    run_id: r.get(1)?,
                    kind: enum_col(r, 2)?,
                    state: enum_col(r, 3)?,
                    remote_id: r.get(4)?,
                    error: r.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()
        })
        .await
    }

    /// Insert or update one step of a run (`error` and `remote_id` are overwritten).
    pub async fn put_submit_step(
        &self,
        pr_key: &str,
        run_id: &str,
        kind: SubmitStepKind,
        state: SubmitStepState,
        remote_id: Option<String>,
        error: Option<String>,
    ) -> DbResult<()> {
        let key = pr_key.to_owned();
        let run = run_id.to_owned();
        self.write(move |c| {
            c.execute(
                "INSERT INTO submit_step (pr_key, run_id, kind, state, remote_id, error) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT (pr_key, run_id, kind) DO UPDATE \
                 SET state = excluded.state, remote_id = excluded.remote_id, \
                 error = excluded.error",
                params![
                    key,
                    run,
                    enum_text(&kind),
                    enum_text(&state),
                    remote_id,
                    error
                ],
            )
            .map(|_| ())
        })
        .await
    }

    /// Forget every submit step of the PR (the run finished, or a new one starts).
    pub async fn delete_submit_steps(&self, pr_key: &str) -> DbResult<usize> {
        let key = pr_key.to_owned();
        self.write(move |c| c.execute("DELETE FROM submit_step WHERE pr_key = ?1", [key]))
            .await
    }

    // review draft

    pub async fn get_review_draft(&self, pr_key: &str) -> DbResult<Option<ReviewDraft>> {
        let key = pr_key.to_owned();
        self.read(move |c| {
            c.query_row(
                "SELECT pr_key, verdict, summary, updated_at FROM draft_review WHERE pr_key = ?1",
                [key],
                |r| {
                    Ok(ReviewDraft {
                        pr_key: r.get(0)?,
                        verdict: r.get(1)?,
                        summary: r.get(2)?,
                        updated_at: ts_col(r, 3)?,
                    })
                },
            )
            .optional()
        })
        .await
    }

    pub async fn put_review_draft(
        &self,
        pr_key: &str,
        verdict: Option<String>,
        summary: &str,
        now: Timestamp,
    ) -> DbResult<ReviewDraft> {
        let key = pr_key.to_owned();
        let summary = summary.to_owned();
        self.write(move |c| {
            c.execute(
                "INSERT INTO draft_review (pr_key, verdict, summary, updated_at) \
                 VALUES (?1, ?2, ?3, ?4) ON CONFLICT (pr_key) DO UPDATE SET \
                 verdict = excluded.verdict, summary = excluded.summary, \
                 updated_at = excluded.updated_at",
                params![key, verdict, summary, now.to_string()],
            )?;
            Ok(ReviewDraft {
                pr_key: key,
                verdict,
                summary,
                updated_at: now,
            })
        })
        .await
    }

    pub async fn delete_review_draft(&self, pr_key: &str) -> DbResult<bool> {
        let key = pr_key.to_owned();
        self.write(move |c| {
            c.execute("DELETE FROM draft_review WHERE pr_key = ?1", [key])
                .map(|n| n > 0)
        })
        .await
    }

    // action log

    pub async fn insert_audit(&self, e: NewAuditEntry) -> DbResult<i64> {
        self.write(move |c| {
            c.execute(
                "INSERT INTO action_log (at, forge, pr_key, repo, number, action, summary, \
                 bulk_id, result, detail, url) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    e.at.to_string(),
                    e.forge,
                    e.pr_key,
                    e.repo,
                    e.number,
                    enum_text(&e.action),
                    e.summary,
                    e.bulk_id,
                    enum_text(&e.result),
                    e.detail,
                    e.url,
                ],
            )?;
            let id = c.last_insert_rowid();
            // M9: an ok row also feeds the metrics (spec 4.2).
            crate::metrics::record_for_audit(c, &e)?;
            Ok(id)
        })
        .await
    }

    /// Audit rows newest first (by id), filtered, with the filtered total.
    pub async fn query_audit(&self, q: AuditQuery) -> DbResult<AuditPage> {
        self.read(move |c| {
            let mut conds: Vec<&str> = Vec::new();
            let mut args: Vec<Value> = Vec::new();
            if let Some(a) = q.action {
                conds.push("action = ?");
                args.push(Value::Text(enum_text(&a)));
            }
            if let Some(r) = q.result {
                conds.push("result = ?");
                args.push(Value::Text(enum_text(&r)));
            }
            if let Some(b) = q.bulk_id {
                conds.push("bulk_id = ?");
                args.push(Value::Text(b));
            }
            let filter = if conds.is_empty() {
                String::new()
            } else {
                format!(" WHERE {}", conds.join(" AND "))
            };
            let total: i64 = c.query_row(
                &format!("SELECT COUNT(*) FROM action_log{filter}"),
                params_from_iter(args.iter()),
                |r| r.get(0),
            )?;
            let mut page_conds = conds.clone();
            let mut page_args = args.clone();
            if let Some(b) = q.before {
                page_conds.push("id < ?");
                page_args.push(Value::Integer(b));
            }
            let page_filter = if page_conds.is_empty() {
                String::new()
            } else {
                format!(" WHERE {}", page_conds.join(" AND "))
            };
            let limit = i64::from(q.limit.unwrap_or(100));
            page_args.push(Value::Integer(limit));
            let mut st = c.prepare(&format!(
                "SELECT {AUDIT_COLS} FROM action_log{page_filter} ORDER BY id DESC LIMIT ?"
            ))?;
            let entries = st
                .query_map(params_from_iter(page_args.iter()), audit_row)?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(AuditPage { entries, total })
        })
        .await
    }

    // pr_local

    /// Record the head sha the user last reviewed (written on submit, decision 87).
    pub async fn set_last_reviewed_head_sha(&self, pr_key: &str, sha: &str) -> DbResult<()> {
        let key = pr_key.to_owned();
        let sha = sha.to_owned();
        self.write(move |c| {
            c.execute(
                "INSERT INTO pr_local (pr_key, last_reviewed_head_sha) VALUES (?1, ?2) \
                 ON CONFLICT (pr_key) DO UPDATE SET \
                 last_reviewed_head_sha = excluded.last_reviewed_head_sha",
                params![key, sha],
            )
            .map(|_| ())
        })
        .await
    }

    // contents-write flag (settings key `contents_write:<account_id>` = "no")

    /// True when a merge for this account failed for lack of Contents: write.
    pub async fn contents_write_denied(&self, account_id: i64) -> DbResult<bool> {
        Ok(self
            .get_setting(&contents_write_key(account_id))
            .await?
            .is_some_and(|v| v == "no"))
    }

    pub async fn set_contents_write_denied(&self, account_id: i64) -> DbResult<()> {
        self.set_setting(&contents_write_key(account_id), &"no".into())
            .await
    }

    /// Clear the flag (token replaced or removed).
    pub async fn clear_contents_write_denied(&self, account_id: i64) -> DbResult<()> {
        let key = contents_write_key(account_id);
        self.write(move |c| {
            c.execute("DELETE FROM setting WHERE key = ?1", [key])
                .map(|_| ())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn new_draft(pr: &str, body: &str) -> NewDraft {
        NewDraft {
            pr_key: pr.into(),
            subject: DraftSubject::Line,
            path: "src/a.rs".into(),
            side: Some(DiffSide::Right),
            line: Some(12),
            start_line: Some(10),
            start_side: Some(DiffSide::Right),
            body: body.into(),
            origin: DraftOrigin::Human,
            finding_id: None,
            head_sha: "abc".into(),
            now: ts("2026-02-01T10:00:00Z"),
        }
    }

    fn entry(
        at: &str,
        action: AuditAction,
        result: AuditResult,
        bulk: Option<&str>,
    ) -> NewAuditEntry {
        NewAuditEntry {
            at: ts(at),
            forge: "github".into(),
            pr_key: Some("github.com/o/r#1".into()),
            repo: Some("o/r".into()),
            number: Some(1),
            action,
            summary: "Line comment posted (src/a.rs:12)".into(),
            bulk_id: bulk.map(Into::into),
            result,
            detail: None,
            url: None,
        }
    }

    #[tokio::test]
    async fn draft_crud_and_states() {
        let db = Db::open_in_memory().await.unwrap();
        let d = db.insert_draft(new_draft("k", "first")).await.unwrap();
        assert_eq!(d.state, DraftState::Draft);
        assert_eq!(d.side, Some(DiffSide::Right));
        assert_eq!(d.start_line, Some(10));
        assert_eq!(d.created_at, d.updated_at);
        let mut file = new_draft("k", "file note");
        file.subject = DraftSubject::File;
        file.side = None;
        file.line = None;
        file.start_line = None;
        file.start_side = None;
        file.origin = DraftOrigin::Ai;
        file.finding_id = Some("f1".into());
        let f = db.insert_draft(file).await.unwrap();
        db.insert_draft(new_draft("other", "x")).await.unwrap();
        assert_eq!(
            db.get_draft(f.id).await.unwrap().unwrap().origin,
            DraftOrigin::Ai
        );
        assert_eq!(db.list_drafts("k").await.unwrap().len(), 2);

        let upd = db
            .update_draft_body("k", d.id, "edited", ts("2026-02-01T11:00:00Z"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(upd.body, "edited");
        assert_eq!(upd.updated_at, ts("2026-02-01T11:00:00Z"));
        assert!(
            db.update_draft_body("k", 999, "x", ts("2026-02-01T11:00:00Z"))
                .await
                .unwrap()
                .is_none()
        );
        // another PR's key reaches nothing
        assert!(
            db.update_draft_body("other", d.id, "x", ts("2026-02-01T11:00:00Z"))
                .await
                .unwrap()
                .is_none()
        );

        let now = ts("2026-02-01T12:00:00Z");
        assert!(
            db.set_draft_state(d.id, DraftState::Failed, Some("422".into()), None, now)
                .await
                .unwrap()
        );
        let failed = db.get_draft(d.id).await.unwrap().unwrap();
        assert_eq!(failed.state, DraftState::Failed);
        assert_eq!(failed.error.as_deref(), Some("422"));
        db.set_draft_state(f.id, DraftState::Posted, None, Some("node1".into()), now)
            .await
            .unwrap();
        // posted drafts are hidden from the list but kept
        let listed = db.list_drafts("k").await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(
            db.get_draft(f.id)
                .await
                .unwrap()
                .unwrap()
                .remote_id
                .as_deref(),
            Some("node1")
        );

        // delete is scoped to the PR
        assert!(!db.delete_draft("other", d.id).await.unwrap());
        assert!(db.delete_draft("k", d.id).await.unwrap());
        assert!(!db.delete_draft("k", d.id).await.unwrap());
        db.insert_draft(new_draft("k", "again")).await.unwrap();
        assert_eq!(db.delete_drafts("k").await.unwrap(), 1);
        assert!(db.get_draft(f.id).await.unwrap().is_some());
        assert_eq!(db.list_drafts("other").await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_posting_draft_cannot_be_edited_deleted_moved_or_discarded() {
        let db = Db::open_in_memory().await.unwrap();
        let d = db.insert_draft(new_draft("k", "a")).await.unwrap();
        let now = ts("2026-02-01T12:00:00Z");
        db.set_draft_state(d.id, DraftState::Posting, None, None, now)
            .await
            .unwrap();
        assert!(
            db.update_draft_body("k", d.id, "x", now)
                .await
                .unwrap()
                .is_none()
        );
        assert!(!db.delete_draft("k", d.id).await.unwrap());
        assert!(
            !db.move_draft(d.id, &d.head_sha, "new", Some(1), None, now)
                .await
                .unwrap()
        );
        assert_eq!(db.delete_stale_drafts("k", "new").await.unwrap(), 0);
        let kept = db.get_draft(d.id).await.unwrap().unwrap();
        assert_eq!((kept.state, kept.body.as_str()), (DraftState::Posting, "a"));
    }

    #[tokio::test]
    async fn a_timed_out_posting_draft_can_be_edited_moved_discarded_and_deleted() {
        let db = Db::open_in_memory().await.unwrap();
        let now = ts("2026-02-01T12:00:00Z");
        let lost = |body: &'static str| {
            let db = db.clone();
            async move {
                let d = db.insert_draft(new_draft("k", body)).await.unwrap();
                db.set_draft_state(
                    d.id,
                    DraftState::Posting,
                    Some("timed out".into()),
                    None,
                    now,
                )
                .await
                .unwrap();
                d
            }
        };
        let (a, b, c, e) = (
            lost("a").await,
            lost("b").await,
            lost("c").await,
            lost("e").await,
        );
        let upd = db
            .update_draft_body("k", a.id, "x", now)
            .await
            .unwrap()
            .unwrap();
        assert_eq!((upd.state, upd.error), (DraftState::Draft, None));
        assert!(db.delete_draft("k", b.id).await.unwrap());
        assert!(
            db.move_draft(c.id, &c.head_sha, "new", Some(1), None, now)
                .await
                .unwrap()
        );
        assert_eq!(
            db.get_draft(c.id).await.unwrap().unwrap().state,
            DraftState::Draft
        );
        assert_eq!(db.delete_stale_drafts("k", "new").await.unwrap(), 2);
        assert!(db.get_draft(e.id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn stale_drafts_move_and_discard() {
        let db = Db::open_in_memory().await.unwrap();
        let d = db.insert_draft(new_draft("k", "a")).await.unwrap();
        let now = ts("2026-02-01T12:00:00Z");
        assert!(
            db.move_draft(d.id, &d.head_sha, "new", Some(40), Some(38), now)
                .await
                .unwrap()
        );
        let moved = db.get_draft(d.id).await.unwrap().unwrap();
        assert_eq!(
            (moved.head_sha.as_str(), moved.line, moved.start_line),
            ("new", Some(40), Some(38))
        );
        // already on the new head: a second move changes nothing
        assert!(
            !db.move_draft(d.id, &d.head_sha, "newer", Some(1), None, now)
                .await
                .unwrap()
        );
        let other = db.insert_draft(new_draft("k", "b")).await.unwrap();
        assert_eq!(db.delete_stale_drafts("k", "new").await.unwrap(), 1);
        assert!(db.get_draft(other.id).await.unwrap().is_none());
        assert!(db.get_draft(d.id).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn claim_drafts_is_atomic() {
        let db = Db::open_in_memory().await.unwrap();
        let a = db.insert_draft(new_draft("k", "a")).await.unwrap();
        let b = db.insert_draft(new_draft("k", "b")).await.unwrap();
        let other = db.insert_draft(new_draft("o", "x")).await.unwrap();
        let now = ts("2026-02-01T12:00:00Z");

        let first = db
            .claim_drafts_for_posting("k", &[a.id, b.id], now, 120)
            .await
            .unwrap();
        assert!(matches!(first, ClaimOutcome::Claimed(ref v) if v.len() == 2));
        // the second claim sees `posting` and changes nothing
        let again = db
            .claim_drafts_for_posting("k", &[a.id], now, 120)
            .await
            .unwrap();
        assert_eq!(again, ClaimOutcome::Busy);
        // a stale posting draft can be claimed again
        let later = ts("2026-02-01T12:05:00Z");
        let stale = db
            .claim_drafts_for_posting("k", &[a.id], later, 120)
            .await
            .unwrap();
        assert!(matches!(stale, ClaimOutcome::Claimed(_)));

        // one busy draft in the set rolls the whole claim back
        let c = db.insert_draft(new_draft("k", "c")).await.unwrap();
        let mixed = db
            .claim_drafts_for_posting("k", &[c.id, b.id], ts("2026-02-01T12:00:30Z"), 120)
            .await
            .unwrap();
        assert_eq!(mixed, ClaimOutcome::Busy);
        assert_eq!(
            db.get_draft(c.id).await.unwrap().unwrap().state,
            DraftState::Draft
        );
        // other PR's draft and unknown ids are unknown
        assert_eq!(
            db.claim_drafts_for_posting("k", &[other.id], later, 120)
                .await
                .unwrap(),
            ClaimOutcome::Unknown(other.id)
        );
        // failed drafts can be claimed
        db.set_draft_state(c.id, DraftState::Failed, Some("x".into()), None, later)
            .await
            .unwrap();
        let retry = db
            .claim_drafts_for_posting("k", &[c.id], later, 120)
            .await
            .unwrap();
        assert!(
            matches!(retry, ClaimOutcome::Claimed(ref v) if v[0].error.as_deref() == Some("x"))
        );
        assert_eq!(db.get_draft(c.id).await.unwrap().unwrap().error, None);
    }

    #[tokio::test]
    async fn posting_draft_with_an_error_is_claimed_at_once() {
        let db = Db::open_in_memory().await.unwrap();
        let a = db.insert_draft(new_draft("k", "a")).await.unwrap();
        let now = ts("2026-02-01T12:00:00Z");
        // Left by a post of unknown outcome: `posting` plus the error, no request in flight.
        db.set_draft_state(a.id, DraftState::Posting, Some("offline".into()), None, now)
            .await
            .unwrap();
        let r = db
            .claim_drafts_for_posting("k", &[a.id], now, 120)
            .await
            .unwrap();
        assert!(
            matches!(r, ClaimOutcome::Claimed(ref v) if v[0].state == DraftState::Posting),
            "{r:?}"
        );
        // Now a claim in flight (no error): busy until stale.
        let again = db
            .claim_drafts_for_posting("k", &[a.id], now, 120)
            .await
            .unwrap();
        assert_eq!(again, ClaimOutcome::Busy);
    }

    #[tokio::test]
    async fn review_draft_round_trip() {
        let db = Db::open_in_memory().await.unwrap();
        assert!(db.get_review_draft("k").await.unwrap().is_none());
        db.put_review_draft(
            "k",
            Some("approve".into()),
            "lgtm",
            ts("2026-02-01T10:00:00Z"),
        )
        .await
        .unwrap();
        let got = db.get_review_draft("k").await.unwrap().unwrap();
        assert_eq!(got.verdict.as_deref(), Some("approve"));
        assert_eq!(got.summary, "lgtm");
        db.put_review_draft("k", None, "", ts("2026-02-01T11:00:00Z"))
            .await
            .unwrap();
        let got = db.get_review_draft("k").await.unwrap().unwrap();
        assert_eq!(got.verdict, None);
        assert_eq!(got.updated_at, ts("2026-02-01T11:00:00Z"));
        assert!(db.delete_review_draft("k").await.unwrap());
        assert!(!db.delete_review_draft("k").await.unwrap());
        assert!(db.get_review_draft("k").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn audit_insert_filter_and_paging() {
        let db = Db::open_in_memory().await.unwrap();
        let a = db
            .insert_audit(entry(
                "2026-02-01T10:00:00Z",
                AuditAction::CommentLine,
                AuditResult::Ok,
                None,
            ))
            .await
            .unwrap();
        let b = db
            .insert_audit(entry(
                "2026-02-01T10:01:00Z",
                AuditAction::PrMerge,
                AuditResult::Failed,
                Some("bulk1"),
            ))
            .await
            .unwrap();
        let c = db
            .insert_audit(entry(
                "2026-02-01T10:02:00Z",
                AuditAction::ReviewApprove,
                AuditResult::Ok,
                Some("bulk1"),
            ))
            .await
            .unwrap();

        let all = db.query_audit(AuditQuery::default()).await.unwrap();
        assert_eq!(all.total, 3);
        assert_eq!(
            all.entries.iter().map(|e| e.id).collect::<Vec<_>>(),
            [c, b, a]
        );
        assert_eq!(all.entries[1].action, AuditAction::PrMerge);
        assert_eq!(all.entries[1].result, AuditResult::Failed);

        let by_action = db
            .query_audit(AuditQuery {
                action: Some(AuditAction::PrMerge),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!((by_action.total, by_action.entries.len()), (1, 1));
        let by_bulk = db
            .query_audit(AuditQuery {
                bulk_id: Some("bulk1".into()),
                result: Some(AuditResult::Ok),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            by_bulk.entries.iter().map(|e| e.id).collect::<Vec<_>>(),
            [c]
        );

        // paging: total ignores limit and before
        let p1 = db
            .query_audit(AuditQuery {
                limit: Some(2),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!((p1.total, p1.entries.len()), (3, 2));
        let p2 = db
            .query_audit(AuditQuery {
                limit: Some(2),
                before: Some(p1.entries[1].id),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(p2.total, 3);
        assert_eq!(p2.entries.iter().map(|e| e.id).collect::<Vec<_>>(), [a]);
    }

    #[test]
    fn audit_action_wire_names() {
        let s = |a: AuditAction| enum_text(&a);
        assert_eq!(s(AuditAction::CommentLine), "comment.line");
        assert_eq!(
            s(AuditAction::ReviewRequestChanges),
            "review.request_changes"
        );
        assert_eq!(s(AuditAction::PrReopen), "pr.reopen");
        assert_eq!(side_text(Some(DiffSide::Left)).as_deref(), Some("LEFT"));
    }

    #[tokio::test]
    async fn last_reviewed_head_sha_upserts_pr_local() {
        let db = Db::open_in_memory().await.unwrap();
        db.set_done_until_sha("k", Some("d".into())).await.unwrap();
        db.set_last_reviewed_head_sha("k", "h1").await.unwrap();
        db.set_last_reviewed_head_sha("new", "h2").await.unwrap();
        let k = db.get_pr_local("k").await.unwrap().unwrap();
        assert_eq!(k.last_reviewed_head_sha.as_deref(), Some("h1"));
        assert_eq!(k.done_until_sha.as_deref(), Some("d"));
        assert_eq!(
            db.get_pr_local("new")
                .await
                .unwrap()
                .unwrap()
                .last_reviewed_head_sha
                .as_deref(),
            Some("h2")
        );
    }

    #[tokio::test]
    async fn contents_write_flag() {
        let db = Db::open_in_memory().await.unwrap();
        assert!(!db.contents_write_denied(7).await.unwrap());
        db.set_contents_write_denied(7).await.unwrap();
        assert!(db.contents_write_denied(7).await.unwrap());
        assert!(!db.contents_write_denied(8).await.unwrap());
        assert_eq!(
            db.get_setting("contents_write:7").await.unwrap(),
            Some(serde_json::json!("no"))
        );
        db.clear_contents_write_denied(7).await.unwrap();
        assert!(!db.contents_write_denied(7).await.unwrap());
    }
}
