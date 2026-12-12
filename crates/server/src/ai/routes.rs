//! HTTP API of the AI features (spec section 11): engines, reviews, jobs, queue,
//! findings, summary and the secrets warning. Chat lives in `chat.rs`.
//!
//! Writes sit behind the same session-cookie, Host and Origin guard as every other
//! route. No route takes an engine output and calls a forge write (spec 4.9): the
//! only way a finding reaches the forge is a local draft the user submits.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use jiff::Timestamp;
use prr_core::ai::{
    AiFinding, AiJobSummary, Anchor, DismissReason, EngineId, FindingStatus, RunFilter, RunState,
};
use prr_core::model::{DiffSide, ServerEvent};
use prr_core::write::{Draft, DraftOrigin, DraftSubject, NewDraft};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::jobs::{AiError, EnginesStatus, JobDetail, Origin, StartResult};
use super::secrets::{self, AddedHit};
use crate::api::{ApiError, ApiResult};
use crate::review::{context, forge_error, live_meta, not_found, parse_pr_key};
use crate::state::AppState;
use crate::write::check_summary;

/// Jobs per page of `GET /api/ai/jobs`.
const JOBS_PAGE: i64 = 100;
/// Most PRs one start request may name.
const MAX_START_PRS: usize = 200;
/// Longest dismiss note.
const MAX_NOTE: usize = 2000;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/ai/engines", get(engines))
        .route("/api/ai/engines/refresh", post(refresh_engines))
        .route("/api/ai/reviews", post(start_reviews))
        .route("/api/ai/jobs", get(list_jobs))
        .route("/api/ai/jobs/{id}", get(job_detail))
        .route("/api/ai/jobs/{id}/cancel", post(cancel_job))
        .route("/api/ai/jobs/{id}/retry", post(retry_job))
        .route("/api/ai/queue/pause", post(pause))
        .route("/api/ai/queue/resume", post(resume))
        .route("/api/prs/{key}/findings", get(list_findings))
        .route("/api/prs/{key}/summary", get(summary))
        .route("/api/prs/{key}/secrets", get(pr_secrets))
        .route("/api/prs/{key}/review-draft/ai", post(draft_review_text))
        .route("/api/clusters/{id}/summary", post(summarize_cluster))
        .route("/api/findings/{id}/accept", post(accept))
        .route("/api/findings/{id}/dismiss", post(dismiss))
        .route("/api/findings/{id}/reopen", post(reopen))
        .merge(super::chat::routes())
}

/// An [`AiError`] as an HTTP error.
pub(crate) fn ai_error(e: AiError) -> ApiError {
    match e {
        AiError::NotFound(m) => ApiError::new(StatusCode::NOT_FOUND, "notFound", m),
        AiError::Invalid(m) => ApiError::new(StatusCode::CONFLICT, "invalid", m),
        AiError::Internal(m) => {
            tracing::error!("ai: {m}");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "internal error",
            )
        }
    }
}

/// The wire spelling of a serde enum value (`error-handling`, `high`).
fn wire<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// A model name goes to the CLI as an argument: no flags, no oddities.
pub(crate) fn check_model(model: &Option<String>) -> ApiResult<()> {
    match model {
        Some(m) if m.is_empty() || m.len() > 255 || m.starts_with('-') || m.contains('\0') => {
            Err(ApiError::bad_request("invalid model"))
        }
        _ => Ok(()),
    }
}

// ---- engines ----

async fn engines(State(st): State<AppState>) -> Json<EnginesStatus> {
    Json(st.ai.engines_status().await)
}

async fn refresh_engines(State(st): State<AppState>) -> Json<EnginesStatus> {
    Json(st.ai.refresh_engines().await)
}

// ---- reviews and jobs ----

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StartReviewsRequest {
    pub pr_keys: Vec<String>,
    pub engine: EngineId,
    #[serde(default)]
    #[ts(optional)]
    pub model: Option<String>,
    pub origin: Origin,
    /// PRs reviewed at this head already that the user wants run again (decision 129).
    #[serde(default)]
    pub rerun: Vec<String>,
}

async fn start_reviews(
    State(st): State<AppState>,
    Json(req): Json<StartReviewsRequest>,
) -> ApiResult<Json<StartResult>> {
    if req.pr_keys.is_empty() || req.pr_keys.len() > MAX_START_PRS {
        return Err(ApiError::bad_request(
            "name between 1 and 200 pull requests",
        ));
    }
    if req
        .pr_keys
        .iter()
        .chain(&req.rerun)
        .any(|k| parse_pr_key(k).is_none())
    {
        return Err(ApiError::bad_request("invalid pull request key"));
    }
    check_model(&req.model)?;
    let out = st
        .ai
        .start_reviews(req.pr_keys, req.engine, req.model, req.origin, req.rerun)
        .await
        .map_err(ai_error)?;
    Ok(Json(out))
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DraftTextRequest {
    /// `comment`, `approve` or `requestChanges`.
    pub verdict: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DraftTextStarted {
    #[ts(type = "number")]
    pub run_id: i64,
}

/// Starts the "Draft with AI" run for the review summary (M6 spec section 7).
async fn draft_review_text(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(req): Json<DraftTextRequest>,
) -> ApiResult<Json<DraftTextStarted>> {
    if parse_pr_key(&key).is_none() {
        return Err(ApiError::bad_request("invalid pull request key"));
    }
    if !matches!(
        req.verdict.as_str(),
        "comment" | "approve" | "requestChanges"
    ) {
        return Err(ApiError::bad_request("unknown verdict"));
    }
    let run = st
        .ai
        .start_draft_text(&key, &req.verdict)
        .await
        .map_err(ai_error)?;
    Ok(Json(DraftTextStarted { run_id: run.id }))
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClusterSummaryStarted {
    #[ts(type = "number")]
    pub run_id: i64,
}

/// Starts the "Summarize with AI" run of a cluster (M7 spec section 8).
async fn summarize_cluster(
    State(st): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<ClusterSummaryStarted>> {
    let run = st.ai.start_cluster_summary(id).await.map_err(ai_error)?;
    Ok(Json(ClusterSummaryStarted { run_id: run.id }))
}

#[derive(Debug, Deserialize)]
struct JobsQuery {
    state: Option<RunState>,
    pr: Option<String>,
    offset: Option<i64>,
}

async fn list_jobs(
    State(st): State<AppState>,
    Query(q): Query<JobsQuery>,
) -> ApiResult<Json<Vec<AiJobSummary>>> {
    let runs = st
        .db
        .list_runs(
            RunFilter {
                state: q.state,
                pr_key: q.pr,
            },
            JOBS_PAGE,
            q.offset.unwrap_or(0).max(0),
        )
        .await?;
    Ok(Json(runs.iter().map(AiJobSummary::from).collect()))
}

async fn job_detail(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<JobDetail>> {
    st.ai
        .job_detail(id)
        .await
        .map_err(ai_error)?
        .map(Json)
        .ok_or_else(|| not_found("no such job"))
}

async fn cancel_job(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    st.ai.cancel(id).await.map_err(ai_error)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn retry_job(
    State(st): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<AiJobSummary>> {
    let run = st.ai.retry(id).await.map_err(ai_error)?;
    Ok(Json(AiJobSummary::from(&run)))
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct QueueRequest {
    /// One engine, or the whole queue when absent.
    #[ts(optional)]
    pub engine: Option<EngineId>,
}

async fn pause(State(st): State<AppState>, Json(req): Json<QueueRequest>) -> Json<EnginesStatus> {
    st.ai.pause(req.engine);
    Json(st.ai.engines_status().await)
}

async fn resume(State(st): State<AppState>, Json(req): Json<QueueRequest>) -> Json<EnginesStatus> {
    st.ai.resume(req.engine);
    Json(st.ai.engines_status().await)
}

// ---- findings ----

/// A finding as the rail shows it: the row with the run's engine, model and head, and
/// whether the PR has a newer head than that run (computed, decision 118).
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FindingItem {
    #[serde(flatten)]
    #[ts(flatten)]
    pub finding: AiFinding,
    pub outdated: bool,
}

impl FindingItem {
    fn new(finding: AiFinding, head: &str) -> Self {
        let outdated = finding.run_head_sha != head;
        Self { finding, outdated }
    }
}

async fn list_findings(
    State(st): State<AppState>,
    Path(key): Path<String>,
) -> ApiResult<Json<Vec<FindingItem>>> {
    let cx = context(&st, &key).await?;
    let head = live_meta(&st, &cx, &key).await?.head_sha;
    let items = st
        .db
        .list_visible_findings(&key)
        .await?
        .into_iter()
        .map(|f| FindingItem::new(f, &head))
        .collect();
    Ok(Json(items))
}

async fn finding_or_404(st: &AppState, id: i64) -> ApiResult<AiFinding> {
    st.db
        .get_finding(id)
        .await?
        .ok_or_else(|| not_found("no such finding"))
}

/// The finding after a change, with its outdated flag against `head`.
async fn reloaded(st: &AppState, id: i64, head: &str) -> ApiResult<FindingItem> {
    Ok(FindingItem::new(finding_or_404(st, id).await?, head))
}

fn conflict(message: &'static str) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "findingState", message)
}

/// Default draft text of an accepted finding (decision 134).
pub fn default_draft_body(f: &AiFinding) -> String {
    format!(
        "**{}**\n\n{}\n\n_{} · {} severity_",
        f.title,
        f.body,
        wire(&f.category),
        wire(&f.severity)
    )
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct AcceptRequest {
    /// Replaces the default text.
    #[ts(optional)]
    pub body: Option<String>,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AcceptReply {
    pub finding: FindingItem,
    pub draft: Draft,
    /// The finding comes from an older head: the UI warns before and on the draft (decision 118).
    pub outdated: bool,
}

async fn accept(
    State(st): State<AppState>,
    Path(id): Path<i64>,
    body: Option<Json<AcceptRequest>>,
) -> ApiResult<Json<AcceptReply>> {
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let f = finding_or_404(&st, id).await?;
    if f.status != FindingStatus::Open {
        return Err(conflict("only an open finding can be accepted"));
    }
    let cx = context(&st, &f.pr_key).await?;
    let head = live_meta(&st, &cx, &f.pr_key).await?.head_sha;
    let mut text = match req.body.as_deref().map(str::trim) {
        Some(b) if !b.is_empty() => b.to_owned(),
        _ => default_draft_body(&f),
    };
    // GitHub rejects a line comment outside the diff: such a finding becomes a file draft
    // and the body keeps the line reference (decision 137). The same holds for a finding
    // of an older head: its lines may have moved, so no line anchor on the new head (decision 118).
    let current = f.run_head_sha == head;
    let line_anchor = match (f.anchor, f.start_line, f.end_line) {
        (Anchor::Line, start, Some(end)) if f.in_diff && current => Some((start, end)),
        (Anchor::Line, start, Some(end)) => {
            text = match start.filter(|s| *s != end) {
                Some(s) => format!("Lines {s}-{end}:\n\n{text}"),
                None => format!("Line {end}:\n\n{text}"),
            };
            None
        }
        _ => None,
    };
    check_summary(&text)?;
    let (subject, side, line, start_line, start_side) = match line_anchor {
        Some((start, end)) => (
            DraftSubject::Line,
            Some(f.side),
            Some(end),
            start.filter(|s| *s != end),
            start.filter(|s| *s != end).map(|_| f.side),
        ),
        _ => (DraftSubject::File, None::<DiffSide>, None, None, None),
    };
    let draft = st
        .db
        .insert_draft(NewDraft {
            pr_key: f.pr_key.clone(),
            subject,
            path: f.path.clone(),
            side,
            line,
            start_line,
            start_side,
            body: text,
            origin: DraftOrigin::Ai,
            finding_id: Some(id.to_string()),
            head_sha: head.clone(),
            now: Timestamp::now(),
        })
        .await?;
    if !st.db.accept_finding(id, draft.id, Timestamp::now()).await? {
        // Lost a race with another accept or dismiss: undo the draft.
        let _ = st.db.delete_draft(&f.pr_key, draft.id).await;
        return Err(conflict("only an open finding can be accepted"));
    }
    st.ai.emit(ServerEvent::AiFindings {
        pr_key: f.pr_key.clone(),
    });
    let finding = reloaded(&st, id, &head).await?;
    let outdated = finding.outdated;
    let draft = st.db.get_draft(draft.id).await?.unwrap_or(draft);
    Ok(Json(AcceptReply {
        finding,
        draft,
        outdated,
    }))
}

#[derive(Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DismissRequest {
    pub reason: DismissReason,
    /// Required for `other`.
    #[serde(default)]
    #[ts(optional)]
    pub note: Option<String>,
}

async fn dismiss(
    State(st): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<DismissRequest>,
) -> ApiResult<Json<FindingItem>> {
    let note = req
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned);
    if req.reason.needs_note() && note.is_none() {
        return Err(ApiError::bad_request("a note is required for \"other\""));
    }
    if note.as_ref().is_some_and(|n| n.chars().count() > MAX_NOTE) {
        return Err(ApiError::bad_request("the note is too long"));
    }
    let f = finding_or_404(&st, id).await?;
    if !st
        .db
        .dismiss_finding(id, req.reason, note, Timestamp::now())
        .await?
    {
        return Err(conflict("only an open finding can be dismissed"));
    }
    st.ai.emit(ServerEvent::AiFindings {
        pr_key: f.pr_key.clone(),
    });
    let cx = context(&st, &f.pr_key).await?;
    let head = live_meta(&st, &cx, &f.pr_key).await?.head_sha;
    Ok(Json(reloaded(&st, id, &head).await?))
}

async fn reopen(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<FindingItem>> {
    let f = finding_or_404(&st, id).await?;
    if !st.db.reopen_finding(id, Timestamp::now()).await? {
        return Err(conflict("only a dismissed finding can be reopened"));
    }
    st.ai.emit(ServerEvent::AiFindings {
        pr_key: f.pr_key.clone(),
    });
    let cx = context(&st, &f.pr_key).await?;
    let head = live_meta(&st, &cx, &f.pr_key).await?.head_sha;
    Ok(Json(reloaded(&st, id, &head).await?))
}

// ---- summary ----

/// The Overview AI card: the summary of the latest finished review.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SummaryReply {
    /// `None` until a review is done.
    pub summary: Option<String>,
    /// The main concerns, shown as a numbered list. Empty for an old plain-text summary.
    pub concerns: Vec<String>,
    /// Files of each concern, index-aligned with `concerns`. Empty on old summaries.
    pub concern_files: Vec<Vec<String>>,
    /// The intent check; `None` on old summaries.
    #[ts(optional)]
    pub intent: Option<prr_core::ai::Intent>,
    pub run: Option<AiJobSummary>,
    /// The PR has a newer head than the review.
    pub outdated: bool,
}

async fn summary(
    State(st): State<AppState>,
    Path(key): Path<String>,
) -> ApiResult<Json<SummaryReply>> {
    let cx = context(&st, &key).await?;
    let head = live_meta(&st, &cx, &key).await?.head_sha;
    let run = st.db.latest_done_review_any(&key).await?;
    Ok(Json(match run {
        Some(r) => {
            let stored = r
                .summary
                .as_deref()
                .map(prr_core::ai::StoredSummary::decode);
            let stored = stored.unwrap_or_default();
            SummaryReply {
                outdated: r.head_sha != head,
                concerns: stored.concerns,
                concern_files: stored.concern_files,
                intent: stored.intent,
                summary: r.summary.is_some().then_some(stored.text),
                run: Some(AiJobSummary::from(&r)),
            }
        }
        None => SummaryReply {
            summary: None,
            concerns: Vec::new(),
            concern_files: Vec::new(),
            intent: None,
            run: None,
            outdated: false,
        },
    }))
}

// ---- secrets warning ----

/// Secrets in the added lines of the PR diff: path, line and kind, never the value.
async fn pr_secrets(
    State(st): State<AppState>,
    Path(key): Path<String>,
) -> ApiResult<Json<Vec<AddedHit>>> {
    let cx = context(&st, &key).await?;
    let m = live_meta(&st, &cx, &key).await?;
    let files = cx
        .adapter
        .list_files(&cx.pr, &m.head_sha)
        .await
        .map_err(forge_error)?;
    let mut hits = Vec::new();
    for fd in files {
        if fd.binary || fd.noise.is_some() {
            continue;
        }
        let patch = match fd.patch {
            Some(p) => Some(p),
            None if fd.lazy && !fd.too_large => cx
                .adapter
                .file_patch(&cx.pr, &m.head_sha, &m.base_sha, &fd.path)
                .await
                .ok()
                .and_then(|p| p.patch),
            None => None,
        };
        if let Some(p) = patch {
            // The scanner reads the file name from the `+++` header.
            hits.extend(secrets::scan_added_lines(&format!(
                "+++ b/{}\n{p}",
                fd.path
            )));
        }
    }
    crate::review::note_budget(&st, &cx);
    Ok(Json(hits))
}
