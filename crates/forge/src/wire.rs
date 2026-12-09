//! Request and reply bodies of the write routes (M3 spec 5). Exported to TS so
//! the UI uses the same shapes. camelCase JSON.

use prr_core::model::{CommentKind, DiffSide};
use prr_core::write::{AuditEntry, DraftOrigin, DraftSubject};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{MergeOptions, NewComment, ReviewVerdict};

/// `POST /api/prs/{key}/drafts`. `side` and `line` are required for a line draft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NewDraftInput {
    pub subject: DraftSubject,
    pub path: String,
    #[serde(default)]
    #[ts(optional)]
    pub side: Option<DiffSide>,
    #[serde(default)]
    #[ts(optional)]
    pub line: Option<u32>,
    #[serde(default)]
    #[ts(optional)]
    pub start_line: Option<u32>,
    #[serde(default)]
    #[ts(optional)]
    pub start_side: Option<DiffSide>,
    pub body: String,
    #[serde(default)]
    #[ts(optional)]
    pub origin: Option<DraftOrigin>,
    #[serde(default)]
    #[ts(optional)]
    pub finding_id: Option<String>,
    /// The head sha the UI is showing; the route refuses (409) when the PR moved on.
    pub expected_head_sha: String,
}

/// `POST /api/prs/{key}/comments`. `expected_head_sha` is required for line and file
/// comments (the head the UI is showing), unused for a PR-level comment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NewCommentInput {
    #[serde(flatten)]
    #[ts(flatten)]
    pub comment: NewComment,
    #[serde(default)]
    #[ts(optional)]
    pub expected_head_sha: Option<String>,
}

/// `PATCH /api/prs/{key}/drafts/{id}` and `POST .../threads/{id}/replies`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BodyInput {
    pub body: String,
}

/// `PUT /api/prs/{key}/review-draft`. `verdict` is `comment`, `approve` or `requestChanges`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReviewDraftInput {
    #[serde(default)]
    #[ts(optional)]
    pub verdict: Option<String>,
    pub summary: String,
}

/// `PUT /api/prs/{key}/threads/{id}/resolved`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ResolveInput {
    pub resolved: bool,
}

/// `PATCH /api/prs/{key}/comments/{id}`. `body` is the text without the disclosure footer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EditCommentInput {
    pub kind: CommentKind,
    pub body: String,
}

/// `POST /api/prs/{key}/drafts/move`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MoveDraftsInput {
    /// The head sha the UI is showing; the route refuses (409) when the PR moved on again.
    pub expected_head_sha: String,
}

/// Answer of the move route: stale drafts now on the new head, and stale drafts that stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MoveDraftsReply {
    pub moved: u32,
    pub kept: u32,
}

/// `POST /api/prs/{key}/reviews/{id}/dismiss`. `message` is the user's text, required.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DismissInput {
    pub message: String,
}

/// `POST /api/prs/{key}/review`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SubmitReviewRequest {
    pub verdict: ReviewVerdict,
    pub summary: String,
    #[ts(type = "Array<number>")]
    pub draft_ids: Vec<i64>,
    /// The head sha the UI is showing; the drafts must belong to it, else 409.
    pub expected_head_sha: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SubmitItemResult {
    #[ts(type = "number")]
    pub draft_id: i64,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
}

/// Answer of the submit route. A review the forge refused is a 200 with
/// `ok: false`, so the UI gets the per-draft results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SubmitResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub review_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
    pub items: Vec<SubmitItemResult>,
    /// Sequenced submit (forges without an atomic review): steps posted so far in this
    /// run, earlier attempts included. Counts drafts, summary, verdict and note.
    #[serde(default)]
    pub posted: u32,
    /// Steps the run has in all (`posted` of `total`).
    #[serde(default)]
    pub total: u32,
    /// The step that stopped the run: `comment`, `summary`, `verdict` or `note`. A retry
    /// resumes there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub failed_at: Option<String>,
    /// The PR head moved before the verdict: show the stale banner, then retry.
    #[serde(default)]
    pub head_changed: bool,
}

/// Body of `POST /api/prs/:key/withdraw`: take back my approval or change request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WithdrawInput {
    /// `approve` or `requestChanges`; it must match my state on the PR.
    pub verdict: ReviewVerdict,
}

/// Answer of a write that went through.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WriteOk {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub warning: Option<String>,
}

/// Whether the account's token is known to lack Contents: write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ContentsWrite {
    No,
    Unknown,
}

/// `GET /api/prs/{key}/merge-options`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MergeOptionsReply {
    #[serde(flatten)]
    #[ts(flatten)]
    pub options: MergeOptions,
    pub contents_write: ContentsWrite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PrStateAction {
    Close,
    Reopen,
}

/// `POST /api/prs/{key}/state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PrStateInput {
    pub action: PrStateAction,
}

/// `GET /api/audit`. `total` counts every row matching the filters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AuditPageReply {
    pub entries: Vec<AuditEntry>,
    #[ts(type = "number")]
    pub total: i64,
}
