//! Bulk runs (M7 spec 4.2 and 9): local bulk actions, the preview, forge runs with their own
//! write path, the check of `unknown` steps and the retry.
//!
//! The write path is separate from the single-PR submit (`submit.rs`): it calls the forge adapter
//! directly, one `bulk_step` per call, and never reads or writes `submit_step`, `draft_review` or
//! `draft_comment`. There is no bulk merge: [`BulkAction`] has no such variant, so no route here
//! can name one. Nothing in this file is reachable from sync or from AI output.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use jiff::{SignedDuration, Timestamp};
use prr_core::bulk::{
    BulkAction, BulkExcluded, BulkItem, BulkPosting, BulkPreview, BulkRun, BulkRunState,
    BulkStepKind, BulkStepState, BulkTarget, NewBulkItem, NewBulkRun, StepOutcome, bulk_id,
};
use prr_core::cluster::{ExcludeReason, check_action};
use prr_core::disclosure::{self, DISCLOSURE_NOTE};
use prr_core::model::{
    CommentKind, Forge, PrDetail, PrSummary, ReviewerState, Section, ServerEvent,
};
use prr_core::write::{AuditAction, AuditResult};
use prr_forge::{CommentSubject, ForgeError, NewComment, ReviewVerdict, SubmitReviewInput};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::api::{ApiError, ApiResult, forge_message};
use crate::audit;
use crate::clusters::{self, PrChecks};
use crate::pacer::{MAX_WAIT, Pacer, rate_wait};
use crate::review::{self, Ctx, detail_of, not_found, note_budget, parse_pr_key};
use crate::state::AppState;
use crate::submit::outcome_unknown;
use crate::write::{check_summary, review_action};

/// Most PRs one bulk request names.
const MAX_TARGETS: usize = 200;
/// A confirm phrase is asked for above this many targets.
const CONFIRM_ABOVE: usize = 10;
/// A GitHub write is sent at most this often when the forge keeps answering with a rate limit.
const MAX_ATTEMPTS: u32 = 3;
/// The forge clock may run a little behind ours: a comment this much older than `started_at`
/// still counts as the one we sent.
const CLOCK_SKEW_SECS: i64 = 5;
/// Longest error text kept on a step.
const MAX_ERROR: usize = 300;
const DEFAULT_RUN_LIMIT: u32 = 50;
const MAX_RUN_LIMIT: u32 = 200;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/bulk/local", post(local))
        .route("/api/bulk/preview", post(preview))
        .route("/api/bulk/runs", post(start_run).get(list_runs))
        .route("/api/bulk/runs/{id}", get(get_run))
        .route("/api/bulk/runs/{id}/check", post(check_run))
        .route("/api/bulk/runs/{id}/retry", post(retry_run))
}

// ---- request and reply bodies ----

/// `POST /api/bulk/preview`. Only the three forge actions; there is no merge.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkPreviewRequest {
    pub action: BulkAction,
    pub pr_keys: Vec<String>,
    /// Judge approve in this cluster only (cluster screen).
    #[serde(default)]
    #[ts(type = "number", optional)]
    pub cluster_id: Option<i64>,
}

/// One PR of a run and the head the preview checked.
#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkRunTarget {
    pub pr_key: String,
    pub head_sha: String,
}

/// A PR the preview left out, as the confirm dialog listed it (stored as `bulk_item.left_out`).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkRunLeftOut {
    pub pr_key: String,
    pub reason: ExcludeReason,
}

/// `POST /api/bulk/runs`.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkRunRequest {
    pub action: BulkAction,
    #[serde(default)]
    #[ts(type = "number", optional)]
    pub cluster_id: Option<i64>,
    pub targets: Vec<BulkRunTarget>,
    /// The preview's left-outs, kept on the run so the result can say what was held back.
    #[serde(default)]
    #[ts(optional)]
    pub left_out: Option<Vec<BulkRunLeftOut>>,
    /// Shared text as typed, before the disclosure footer.
    #[serde(default)]
    #[ts(optional)]
    pub body: Option<String>,
    /// `approve N` above 10 targets.
    #[serde(default)]
    #[ts(optional)]
    pub confirm: Option<String>,
}

/// 202 reply of a run or a retry.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkRunStarted {
    #[ts(type = "number")]
    pub run_id: i64,
}

/// Tags to add and remove on every PR of a local bulk action.
#[derive(Debug, Clone, Default, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkTagChange {
    #[serde(default)]
    pub add: Vec<String>,
    #[serde(default)]
    pub remove: Vec<String>,
}

/// `POST /api/bulk/local`: exactly one of `done`, `snoozeUntil`, `tags`.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkLocalRequest {
    pub pr_keys: Vec<String>,
    /// `true` marks the PRs done at their current head, `false` clears it.
    #[serde(default)]
    #[ts(optional)]
    pub done: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub snooze_until: Option<Timestamp>,
    #[serde(default)]
    #[ts(optional)]
    pub tags: Option<BulkTagChange>,
}

#[derive(Debug, Deserialize)]
struct RunsQuery {
    #[serde(default)]
    limit: Option<u32>,
}

// ---- shared state: one run at a time, the pacer ----

/// The bulk engine's state in [`AppState::ext`]: the pacer and the run in flight.
#[derive(Debug, Default)]
pub struct BulkCtx {
    pacer: Pacer,
    /// `Some(run id)` while a forge run executes; `Some(0)` while one is being started.
    active: Mutex<Option<i64>>,
}

/// Held while a run executes. Dropping it frees the engine for the next run.
struct RunGuard {
    ctx: Arc<BulkCtx>,
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        *self
            .ctx
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }
}

impl BulkCtx {
    fn claim(self: &Arc<Self>) -> Option<RunGuard> {
        let mut a = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        if a.is_some() {
            return None;
        }
        *a = Some(0);
        Some(RunGuard { ctx: self.clone() })
    }

    fn set_run(&self, id: i64) {
        *self.active.lock().unwrap_or_else(PoisonError::into_inner) = Some(id);
    }

    fn is_running(&self, id: i64) -> bool {
        *self.active.lock().unwrap_or_else(PoisonError::into_inner) == Some(id)
    }
}

fn ctx_of(st: &AppState) -> Arc<BulkCtx> {
    st.ext.get_or_insert_with(BulkCtx::default)
}

fn busy() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "bulk_busy",
        "Another bulk run is still posting. Wait for it to finish.",
    )
}

// ---- small helpers ----

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The keys without repeats, in order.
fn unique(keys: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    keys.iter()
        .filter(|k| seen.insert((*k).clone()))
        .cloned()
        .collect()
}

fn check_keys(keys: &[String]) -> ApiResult<()> {
    if keys.is_empty() {
        return Err(ApiError::bad_request("no pull requests selected"));
    }
    if keys.len() > MAX_TARGETS {
        return Err(ApiError::bad_request(format!(
            "at most {MAX_TARGETS} pull requests at a time"
        )));
    }
    Ok(())
}

/// The first line of an error, cut short. Forge errors hold no token.
fn one_line(s: &str) -> String {
    s.lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(MAX_ERROR)
        .collect()
}

/// The cached rows of `keys` (any state), by `pr_key`.
async fn cached_summaries(
    st: &AppState,
    keys: &HashSet<&str>,
) -> ApiResult<HashMap<String, PrSummary>> {
    let mut out = HashMap::new();
    for account in st.db.list_accounts().await? {
        for row in st.db.list_pr_cache(account.id).await? {
            if keys.contains(row.pr_key.as_str())
                && let Ok(pr) = serde_json::from_str::<PrSummary>(&row.summary_json)
            {
                out.insert(row.pr_key, pr);
            }
        }
    }
    Ok(out)
}

fn forge_action(action: BulkAction) -> ApiResult<()> {
    if action.is_forge() {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "done, snooze and tag go to /api/bulk/local",
        ))
    }
}

/// Steps of an item in the order they run, per action and forge (spec 4.1, decision 11).
fn step_order(action: BulkAction, forge: Forge) -> &'static [BulkStepKind] {
    use BulkStepKind::{Comment, Note, Review, Verdict};
    match (forge, action) {
        (Forge::Github, BulkAction::Approve | BulkAction::RequestChanges) => &[Review],
        (Forge::Bitbucket, BulkAction::Approve) => &[Verdict, Comment, Note],
        (Forge::Bitbucket, BulkAction::RequestChanges) => &[Comment, Verdict],
        (_, BulkAction::Comment) => &[Comment],
        _ => &[],
    }
}

/// The steps a new item gets: the ordered ones minus the shared comment when there is no text
/// (a Bitbucket approve without text has no comment step, only the verdict and the note).
fn steps_for(action: BulkAction, forge: Forge, has_body: bool) -> Vec<BulkStepKind> {
    step_order(action, forge)
        .iter()
        .copied()
        .filter(|k| has_body || *k != BulkStepKind::Comment || action == BulkAction::Comment)
        .collect()
}

fn forge_of_key(key: &str) -> Option<Forge> {
    parse_pr_key(key).map(|p| p.forge)
}

fn nonempty(body: Option<String>) -> Option<String> {
    body.map(|b| b.trim().to_owned()).filter(|b| !b.is_empty())
}

/// Text and verdict rules per action (spec 7): request changes and comment need text.
fn check_body(action: BulkAction, body: Option<&str>) -> ApiResult<()> {
    if let Some(b) = body {
        check_summary(b)?;
    }
    if matches!(action, BulkAction::RequestChanges | BulkAction::Comment) && body.is_none() {
        return Err(ApiError::bad_request("write the comment to post first"));
    }
    Ok(())
}

// ---- local bulk actions (decision 179) ----

async fn local(
    State(st): State<AppState>,
    Json(req): Json<BulkLocalRequest>,
) -> ApiResult<Json<BulkRun>> {
    let keys = unique(&req.pr_keys);
    check_keys(&keys)?;
    let chosen = [
        req.done.is_some(),
        req.snooze_until.is_some(),
        req.tags.is_some(),
    ];
    if chosen.iter().filter(|c| **c).count() != 1 {
        return Err(ApiError::bad_request(
            "choose exactly one of done, snoozeUntil and tags",
        ));
    }
    let tag_change = match &req.tags {
        Some(t) => {
            let add = prr_core::model::normalize_tags(&t.add).map_err(ApiError::bad_request)?;
            let remove =
                prr_core::model::normalize_tags(&t.remove).map_err(ApiError::bad_request)?;
            if add.is_empty() && remove.is_empty() {
                return Err(ApiError::bad_request("no tags to add or remove"));
            }
            Some((add, remove))
        }
        None => None,
    };
    let wanted: HashSet<&str> = keys.iter().map(String::as_str).collect();
    let found = cached_summaries(&st, &wanted).await?;
    if keys.iter().any(|k| !found.contains_key(k)) {
        return Err(not_found("no such pull request"));
    }

    let (action, audit_action, params) = if let Some(done) = req.done {
        (
            BulkAction::Done,
            AuditAction::LocalDone,
            serde_json::json!({ "done": done }),
        )
    } else if let Some(until) = req.snooze_until {
        (
            BulkAction::Snooze,
            AuditAction::LocalSnooze,
            serde_json::json!({ "snoozeUntil": until }),
        )
    } else {
        (
            BulkAction::Tag,
            AuditAction::LocalTag,
            serde_json::json!({ "tags": req.tags }),
        )
    };
    let now = Timestamp::now();
    let run_id = st
        .db
        .create_bulk_run(NewBulkRun {
            action,
            cluster_id: None,
            cluster_title: None,
            body: None,
            params: Some(params),
            finished: true,
            now,
            items: keys
                .iter()
                .map(|k| NewBulkItem {
                    pr_key: k.clone(),
                    head_sha: found.get(k).map(|p| p.head_sha.clone()),
                    left_out: None,
                    steps: Vec::new(),
                })
                .collect(),
        })
        .await?;
    let id = bulk_id(run_id);

    for key in &keys {
        let Some(pr) = found.get(key) else { continue };
        let summary = if let Some(done) = req.done {
            let sha = done.then(|| pr.head_sha.clone());
            st.db.set_done_until_sha(key, sha).await?;
            if done { "Marked done" } else { "Done cleared" }.to_owned()
        } else if let Some(until) = req.snooze_until {
            st.db.set_snooze(key, Some(until), None).await?;
            format!("Snoozed until {until}")
        } else if let Some((add, remove)) = &tag_change {
            let current = st.db.list_pr_tags(key).await?;
            let drop: HashSet<String> = remove.iter().map(|t| t.to_lowercase()).collect();
            let mut next: Vec<String> = current
                .into_iter()
                .filter(|t| !drop.contains(&t.to_lowercase()))
                .collect();
            next.extend(add.iter().cloned());
            let next = prr_core::model::normalize_tags(&next).map_err(ApiError::bad_request)?;
            st.db.set_pr_tags(key, next, now).await?;
            tag_summary(add, remove)
        } else {
            continue;
        };
        audit::record_in(
            &st,
            &pr.pr_ref,
            audit_action,
            summary,
            AuditResult::Ok,
            None,
            None,
            Some(id.clone()),
        )
        .await;
    }
    st.sync.emit(ServerEvent::InboxChanged);
    let run = st
        .db
        .get_bulk_run(run_id)
        .await?
        .ok_or_else(|| not_found("no such bulk run"))?;
    Ok(Json(run))
}

fn tag_summary(add: &[String], remove: &[String]) -> String {
    let mut parts = Vec::new();
    if !add.is_empty() {
        parts.push(format!("added {}", add.join(", ")));
    }
    if !remove.is_empty() {
        parts.push(format!("removed {}", remove.join(", ")));
    }
    format!("Tags {}", parts.join("; "))
}

// ---- preview ----

fn note_of(pr: &PrSummary, mine: bool) -> Option<String> {
    let mut parts = Vec::new();
    if pr.sections.contains(&Section::Done) {
        parts.push("Done");
    }
    if pr.sections.contains(&Section::Snoozed) {
        parts.push("Snoozed");
    }
    if pr.draft {
        parts.push("draft");
    }
    if mine {
        parts.push("your PR");
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

async fn preview(
    State(st): State<AppState>,
    Json(req): Json<BulkPreviewRequest>,
) -> ApiResult<Json<BulkPreview>> {
    forge_action(req.action)?;
    let keys = unique(&req.pr_keys);
    check_keys(&keys)?;
    let checks = clusters::pr_checks(&st, &keys, req.cluster_id).await?;
    let open = clusters::open_prs(&st).await?;
    let mut targets = Vec::new();
    let mut excluded = Vec::new();
    for key in &keys {
        let verdict = match checks.get(key) {
            Some(c) => check_action(req.action, &c.facts.facts(None), &c.clusters),
            None => Err(prr_core::cluster::Excluded {
                reason: ExcludeReason::NotOpen,
                detail: None,
            }),
        };
        match (verdict, open.get(key), checks.get(key)) {
            (Ok(()), Some(pr), Some(c)) => targets.push(BulkTarget {
                pr_key: key.clone(),
                head_sha: c.facts.head_sha.clone(),
                forge: pr.pr_ref.forge.as_str().to_owned(),
                repo: pr.repo.clone(),
                title: pr.title.clone(),
                ci: pr.ci_state,
                risk: pr.risk.as_ref().map(|r| r.tier),
                note: note_of(pr, c.facts.mine),
            }),
            (Err(ex), _, _) => excluded.push(BulkExcluded {
                pr_key: key.clone(),
                reason: ex.reason,
                detail: ex.detail,
            }),
            // Eligible but not an open row any more: nothing to post to.
            (Ok(()), _, _) => excluded.push(BulkExcluded {
                pr_key: key.clone(),
                reason: ExcludeReason::NotOpen,
                detail: None,
            }),
        }
    }
    let posting = BulkPosting {
        github: count(targets.iter().filter(|t| t.forge == "github").count()),
        bitbucket: count(targets.iter().filter(|t| t.forge == "bitbucket").count()),
    };
    let confirm_phrase = confirm_phrase(req.action, targets.len());
    Ok(Json(BulkPreview {
        targets,
        excluded,
        posting,
        confirm_phrase,
    }))
}

/// The phrase to type above 10 PRs: `approve N`, `request changes N` or `comment N`.
fn confirm_phrase(action: BulkAction, n: usize) -> Option<String> {
    let word = match action {
        BulkAction::Approve => "approve",
        BulkAction::RequestChanges => "request changes",
        BulkAction::Comment => "comment",
        _ => return None,
    };
    (n > CONFIRM_ABOVE).then(|| format!("{word} {n}"))
}

// ---- start a run ----

async fn start_run(
    State(st): State<AppState>,
    Json(req): Json<BulkRunRequest>,
) -> ApiResult<(StatusCode, Json<BulkRunStarted>)> {
    forge_action(req.action)?;
    let mut seen = HashSet::new();
    let targets: Vec<BulkRunTarget> = req
        .targets
        .iter()
        .filter(|t| seen.insert(t.pr_key.clone()))
        .cloned()
        .collect();
    let keys: Vec<String> = targets.iter().map(|t| t.pr_key.clone()).collect();
    check_keys(&keys)?;
    let body = nonempty(req.body.clone());
    check_body(req.action, body.as_deref())?;
    if let Some(expected) = confirm_phrase(req.action, targets.len())
        && req.confirm.as_deref().map(str::trim) != Some(expected.as_str())
    {
        return Err(ApiError::bad_request(format!(
            "type \"{expected}\" to confirm"
        )));
    }

    let ctx = ctx_of(&st);
    let guard = ctx.claim().ok_or_else(busy)?;

    // Eligibility again, at the head the preview showed (A9). No override path.
    let checks = clusters::pr_checks(&st, &keys, req.cluster_id).await?;
    let mut items = Vec::with_capacity(targets.len());
    for t in &targets {
        let verdict = match checks.get(&t.pr_key) {
            Some(c) => check_action(req.action, &c.facts.facts(Some(&t.head_sha)), &c.clusters),
            None => Err(prr_core::cluster::Excluded {
                reason: ExcludeReason::NotOpen,
                detail: None,
            }),
        };
        let forge = forge_of_key(&t.pr_key);
        items.push(match (verdict, forge) {
            (Ok(()), Some(forge)) => NewBulkItem {
                pr_key: t.pr_key.clone(),
                head_sha: Some(t.head_sha.clone()),
                left_out: None,
                steps: steps_for(req.action, forge, body.is_some()),
            },
            (Err(ex), _) => NewBulkItem {
                pr_key: t.pr_key.clone(),
                head_sha: Some(t.head_sha.clone()),
                left_out: Some(ex.reason),
                steps: Vec::new(),
            },
            (Ok(()), None) => NewBulkItem {
                pr_key: t.pr_key.clone(),
                head_sha: Some(t.head_sha.clone()),
                left_out: Some(ExcludeReason::NotOpen),
                steps: Vec::new(),
            },
        });
    }
    let left: Vec<&BulkRunLeftOut> = req
        .left_out
        .iter()
        .flatten()
        .filter(|l| seen.insert(l.pr_key.clone()))
        .collect();
    if left.len() > MAX_TARGETS {
        return Err(ApiError::bad_request(format!(
            "at most {MAX_TARGETS} left-out pull requests at a time"
        )));
    }
    for l in left {
        items.push(NewBulkItem {
            pr_key: l.pr_key.clone(),
            head_sha: None,
            left_out: Some(l.reason),
            steps: Vec::new(),
        });
    }
    let cluster_title = match req.cluster_id {
        Some(id) => st.db.get_cluster(id).await?.map(|c| c.title),
        None => None,
    };
    let nothing_to_do = items.iter().all(|i| i.left_out.is_some());
    let run_id = st
        .db
        .create_bulk_run(NewBulkRun {
            action: req.action,
            cluster_id: req.cluster_id,
            cluster_title,
            body,
            params: None,
            finished: nothing_to_do,
            now: Timestamp::now(),
            items,
        })
        .await?;
    if nothing_to_do {
        return Ok((StatusCode::ACCEPTED, Json(BulkRunStarted { run_id })));
    }
    ctx.set_run(run_id);
    let engine = Engine::new(st, ctx, run_id);
    tokio::spawn(async move {
        engine.execute(false).await;
        drop(guard);
    });
    Ok((StatusCode::ACCEPTED, Json(BulkRunStarted { run_id })))
}

// ---- read ----

async fn list_runs(
    State(st): State<AppState>,
    Query(q): Query<RunsQuery>,
) -> ApiResult<Json<Vec<BulkRun>>> {
    let limit = q.limit.unwrap_or(DEFAULT_RUN_LIMIT).clamp(1, MAX_RUN_LIMIT);
    Ok(Json(st.db.list_bulk_runs(limit).await?))
}

async fn load_run(st: &AppState, id: i64) -> ApiResult<BulkRun> {
    st.db
        .get_bulk_run(id)
        .await?
        .ok_or_else(|| not_found("no such bulk run"))
}

async fn get_run(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<BulkRun>> {
    Ok(Json(load_run(&st, id).await?))
}

// ---- check and retry ----

async fn check_run(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<BulkRun>> {
    let run = load_run(&st, id).await?;
    let ctx = ctx_of(&st);
    if ctx.is_running(id) {
        return Err(busy());
    }
    // Held while reading, so a run cannot start between the read and the write of the steps.
    let _guard = ctx.claim().ok_or_else(busy)?;
    confirm_unknown(&st, &run).await;
    Ok(Json(load_run(&st, id).await?))
}

async fn retry_run(
    State(st): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<(StatusCode, Json<BulkRunStarted>)> {
    let run = load_run(&st, id).await?;
    if !run.action.is_forge() {
        return Err(ApiError::bad_request(
            "a local bulk action has nothing to retry",
        ));
    }
    let ctx = ctx_of(&st);
    let guard = ctx.claim().ok_or_else(busy)?;
    ctx.set_run(id);
    st.db
        .set_bulk_run_state(id, BulkRunState::Running, Timestamp::now())
        .await?;
    let engine = Engine::new(st, ctx, id);
    tokio::spawn(async move {
        engine.execute(true).await;
        drop(guard);
    });
    Ok((StatusCode::ACCEPTED, Json(BulkRunStarted { run_id: id })))
}

// ---- the engine ----

/// What a sent step left on the forge.
struct Sent {
    remote_id: Option<String>,
    url: Option<String>,
}

struct Engine {
    st: AppState,
    ctx: Arc<BulkCtx>,
    run_id: i64,
    bulk_id: String,
}

fn has_unsent(item: &BulkItem) -> bool {
    item.steps
        .iter()
        .any(|s| matches!(s.state, BulkStepState::Pending | BulkStepState::Failed))
}

fn any_posted(item: &BulkItem) -> bool {
    item.steps.iter().any(|s| s.state == BulkStepState::Posted)
}

impl Engine {
    fn new(st: AppState, ctx: Arc<BulkCtx>, run_id: i64) -> Self {
        Self {
            st,
            ctx,
            run_id,
            bulk_id: bulk_id(run_id),
        }
    }

    fn emit(&self, pr_key: Option<String>, done: usize, total: usize, state: BulkRunState) {
        self.st.sync.emit(ServerEvent::BulkProgress {
            run_id: self.run_id,
            pr_key,
            done: count(done),
            total: count(total),
            state,
        });
    }

    /// Run the unsent steps of a run. `retry` first confirms `unknown` steps and re-checks
    /// eligibility; a first run starts straight away (its eligibility ran at the request).
    async fn execute(&self, retry: bool) {
        let st = &self.st;
        let Ok(Some(mut run)) = st.db.get_bulk_run(self.run_id).await else {
            return;
        };
        if retry {
            confirm_unknown(st, &run).await;
            if let Ok(Some(r)) = st.db.get_bulk_run(self.run_id).await {
                run = r;
            }
            if !self.recheck(&run).await {
                let _ = st
                    .db
                    .set_bulk_run_state(self.run_id, BulkRunState::Interrupted, Timestamp::now())
                    .await;
                self.emit(None, 0, 0, BulkRunState::Interrupted);
                return;
            }
            if let Ok(Some(r)) = st.db.get_bulk_run(self.run_id).await {
                run = r;
            }
        }
        let items: Vec<&BulkItem> = run.items.iter().filter(|i| i.left_out.is_none()).collect();
        let keys: HashSet<&str> = items.iter().map(|i| i.pr_key.as_str()).collect();
        let summaries = cached_summaries(st, &keys).await.unwrap_or_default();
        let total = items.len();
        for (i, item) in items.iter().enumerate() {
            self.process_item(&run, item, summaries.get(&item.pr_key))
                .await;
            self.emit(
                Some(item.pr_key.clone()),
                i + 1,
                total,
                BulkRunState::Running,
            );
        }
        if let Err(e) = st
            .db
            .set_bulk_run_state(self.run_id, BulkRunState::Finished, Timestamp::now())
            .await
        {
            tracing::warn!("could not finish bulk run: {e}");
        }
        self.emit(None, total, total, BulkRunState::Finished);
    }

    /// Eligibility again for the items that have not posted anything yet (A9): one that fails
    /// is left out and its unsent steps are dropped. An item with a posted step keeps going,
    /// so an approve is never left without its note. `false` when the checks could not run.
    async fn recheck(&self, run: &BulkRun) -> bool {
        let keys: Vec<String> = run
            .items
            .iter()
            .filter(|i| i.left_out.is_none() && has_unsent(i) && !any_posted(i))
            .map(|i| i.pr_key.clone())
            .collect();
        if keys.is_empty() {
            return true;
        }
        let checks: HashMap<String, PrChecks> =
            match clusters::pr_checks(&self.st, &keys, run.cluster_id).await {
                Ok(c) => c,
                Err(e) => {
                    tracing::warn!("bulk retry: eligibility could not run: {}", e.message());
                    return false;
                }
            };
        for item in run.items.iter().filter(|i| keys.contains(&i.pr_key)) {
            let verdict = match checks.get(&item.pr_key) {
                Some(c) => check_action(
                    run.action,
                    &c.facts.facts(item.head_sha.as_deref()),
                    &c.clusters,
                ),
                None => continue,
            };
            if let Err(ex) = verdict
                && let Err(e) = self
                    .st
                    .db
                    .leave_out_bulk_item(self.run_id, &item.pr_key, ex.reason, Timestamp::now())
                    .await
            {
                tracing::warn!("could not leave out a bulk item: {e}");
            }
        }
        true
    }

    async fn process_item(&self, run: &BulkRun, item: &BulkItem, summary: Option<&PrSummary>) {
        let Some(forge) = forge_of_key(&item.pr_key) else {
            return;
        };
        // In order; the item stops at the first `unknown` step as it does at a failed one: what
        // follows must not go out before the PR shows whether that step was applied.
        let mut unsent: Vec<BulkStepKind> = Vec::new();
        for kind in step_order(run.action, forge).iter().copied() {
            let state = item.steps.iter().find(|s| s.kind == kind).map(|s| s.state);
            match state {
                Some(BulkStepState::Unknown) => break,
                Some(BulkStepState::Pending | BulkStepState::Failed) => unsent.push(kind),
                _ => {}
            }
        }
        let Some(first) = unsent.first().copied() else {
            return;
        };
        let cx = match review::context(&self.st, &item.pr_key).await {
            Ok(cx) => cx,
            Err(e) => {
                self.fail_without_call(run, item, first, e.message()).await;
                return;
            }
        };
        let head = item.head_sha.clone().unwrap_or_default();
        // The PR may have moved since the check: look once before the first write of an item.
        if !any_posted(item) {
            let live = cx.adapter.head_sha(&cx.pr).await;
            match live {
                Ok(h) if h != head => {
                    if let Err(e) = self
                        .st
                        .db
                        .leave_out_bulk_item(
                            self.run_id,
                            &item.pr_key,
                            ExcludeReason::ChangedSinceCheck,
                            Timestamp::now(),
                        )
                        .await
                    {
                        tracing::warn!("could not leave out a bulk item: {e}");
                    }
                    return;
                }
                Ok(_) | Err(ForgeError::Unsupported) => {}
                Err(e) => {
                    self.fail_without_call(run, item, first, &forge_message(&e))
                        .await;
                    return;
                }
            }
        }
        let node_id = summary.map(|p| p.id.clone()).unwrap_or_default();
        let mut wrote = false;
        for kind in unsent {
            match self
                .send(run, &cx, &item.pr_key, &node_id, &head, kind)
                .await
            {
                Some(()) => wrote = true,
                None => break,
            }
        }
        if wrote {
            self.st.review.drop_pr(cx.account_id, &item.pr_key);
            self.st.sync.emit(ServerEvent::PrChanged {
                key: item.pr_key.clone(),
            });
        }
    }

    /// Record a step as failed before any call went out (no account, head read failed).
    async fn fail_without_call(
        &self,
        run: &BulkRun,
        item: &BulkItem,
        kind: BulkStepKind,
        msg: &str,
    ) {
        let now = Timestamp::now();
        let error = one_line(msg);
        let begun = self
            .st
            .db
            .begin_bulk_step(self.run_id, &item.pr_key, kind, now)
            .await
            .unwrap_or(false);
        if begun {
            let _ = self
                .st
                .db
                .finish_bulk_step(
                    self.run_id,
                    &item.pr_key,
                    kind,
                    StepOutcome::Failed {
                        error: error.clone(),
                    },
                    now,
                )
                .await;
        }
        if let Some(pr) = parse_pr_key(&item.pr_key) {
            let (action, label) = audit_of(run.action, kind);
            audit::record_in(
                &self.st,
                &pr,
                action,
                label.to_owned(),
                AuditResult::Failed,
                Some(&error),
                None,
                Some(self.bulk_id.clone()),
            )
            .await;
        }
    }

    /// Send one step. `Some(())` = posted, `None` = failed or skipped (the item stops).
    async fn send(
        &self,
        run: &BulkRun,
        cx: &Ctx,
        key: &str,
        node_id: &str,
        head: &str,
        kind: BulkStepKind,
    ) -> Option<()> {
        let st = &self.st;
        let pacer = &self.ctx.pacer;
        pacer.wait(cx.account_id, cx.pr.forge).await;
        // Written before the call: a restart in between leaves `posting`, which becomes `unknown`.
        match st
            .db
            .begin_bulk_step(self.run_id, key, kind, Timestamp::now())
            .await
        {
            Ok(true) => {}
            Ok(false) => return None,
            Err(e) => {
                tracing::warn!("bulk step could not start: {e}");
                return None;
            }
        }
        let mut attempt = 0;
        let result = loop {
            attempt += 1;
            let r = call(run, cx, node_id, head, kind).await;
            note_budget(st, cx);
            let Err(e) = &r else { break r };
            let Some(wait) = rate_wait(e) else { break r };
            pacer.back_off(cx.account_id, wait);
            // Only GitHub sits the limit out and sends again; a refused call changed nothing.
            // Bitbucket fails the step: the user retries once the limit is over.
            if cx.pr.forge != Forge::Github || attempt >= MAX_ATTEMPTS || wait > MAX_WAIT {
                break r;
            }
            pacer.wait(cx.account_id, cx.pr.forge).await;
        };
        let (action, label) = audit_of(run.action, kind);
        let now = Timestamp::now();
        match result {
            Ok(sent) => {
                if let Err(e) = st
                    .db
                    .finish_bulk_step(
                        self.run_id,
                        key,
                        kind,
                        StepOutcome::Posted {
                            remote_id: sent.remote_id,
                        },
                        now,
                    )
                    .await
                {
                    tracing::warn!("could not record a posted bulk step: {e}");
                }
                if matches!(kind, BulkStepKind::Review | BulkStepKind::Verdict)
                    && let Err(e) = st.db.set_last_reviewed_head_sha(key, head).await
                {
                    tracing::warn!("could not record the reviewed head: {e}");
                }
                audit::record_in(
                    st,
                    &cx.pr,
                    action,
                    label.to_owned(),
                    AuditResult::Ok,
                    None,
                    sent.url,
                    Some(self.bulk_id.clone()),
                )
                .await;
                Some(())
            }
            Err(e) => {
                let error = one_line(&forge_message(&e));
                // A timeout or gateway error may have been applied: `unknown`, so the retry
                // looks at the PR before it sends again (spec 4.2).
                let outcome = if outcome_unknown(&e) {
                    StepOutcome::Unknown {
                        error: error.clone(),
                    }
                } else {
                    StepOutcome::Failed {
                        error: error.clone(),
                    }
                };
                if let Err(db) = st
                    .db
                    .finish_bulk_step(self.run_id, key, kind, outcome, now)
                    .await
                {
                    tracing::warn!("could not record a failed bulk step: {db}");
                }
                audit::record_in(
                    st,
                    &cx.pr,
                    action,
                    label.to_owned(),
                    AuditResult::Failed,
                    Some(&error),
                    None,
                    Some(self.bulk_id.clone()),
                )
                .await;
                None
            }
        }
    }
}

/// Audit action and text of a step.
fn audit_of(action: BulkAction, kind: BulkStepKind) -> (AuditAction, &'static str) {
    match kind {
        BulkStepKind::Review | BulkStepKind::Verdict => match action {
            BulkAction::RequestChanges => review_action(ReviewVerdict::RequestChanges),
            _ => review_action(ReviewVerdict::Approve),
        },
        BulkStepKind::Comment => (AuditAction::CommentPr, "Comment posted"),
        BulkStepKind::Note => (AuditAction::CommentPr, "Verdict note posted"),
    }
}

fn verdict_of(action: BulkAction) -> ReviewVerdict {
    match action {
        BulkAction::RequestChanges => ReviewVerdict::RequestChanges,
        BulkAction::Comment => ReviewVerdict::Comment,
        _ => ReviewVerdict::Approve,
    }
}

/// The text of the shared comment as posted: the typed text and the disclosure footer.
fn shared_text(run: &BulkRun) -> String {
    disclosure::append(run.body.as_deref().unwrap_or_default())
}

fn pr_comment(body: String) -> NewComment {
    NewComment {
        subject: CommentSubject::Pr,
        path: None,
        side: None,
        line: None,
        start_line: None,
        start_side: None,
        body,
    }
}

/// One forge call of a step, straight on the adapter (spec 4.2). GitHub `commitOID` is the head
/// stored for the item.
async fn call(
    run: &BulkRun,
    cx: &Ctx,
    node_id: &str,
    head: &str,
    kind: BulkStepKind,
) -> Result<Sent, ForgeError> {
    match kind {
        BulkStepKind::Review => {
            let body = match run.body.as_deref().map(str::trim) {
                Some(b) if !b.is_empty() => disclosure::append(b),
                _ => String::new(),
            };
            let outcome = cx
                .adapter
                .submit_review(
                    &cx.pr,
                    node_id,
                    SubmitReviewInput {
                        commit_sha: head.to_owned(),
                        verdict: verdict_of(run.action),
                        body,
                        threads: Vec::new(),
                    },
                )
                .await?;
            Ok(Sent {
                remote_id: outcome.review_url.clone(),
                url: outcome.review_url,
            })
        }
        BulkStepKind::Verdict => {
            cx.adapter
                .set_verdict(&cx.pr, verdict_of(run.action), true)
                .await?;
            Ok(Sent {
                remote_id: None,
                url: None,
            })
        }
        BulkStepKind::Comment | BulkStepKind::Note => {
            let body = if kind == BulkStepKind::Note {
                DISCLOSURE_NOTE.to_owned()
            } else {
                shared_text(run)
            };
            let posted = cx
                .adapter
                .post_comment(&cx.pr, node_id, head, pr_comment(body))
                .await?;
            Ok(Sent {
                remote_id: Some(posted.id),
                url: Some(posted.url),
            })
        }
    }
}

// ---- confirming `unknown` steps (spec 4.2) ----

/// A body as compared by the check: footer off, whitespace trimmed.
fn normalized(body: &str) -> String {
    disclosure::strip(body).trim().to_owned()
}

/// Did this step reach the forge? `Some(remote id)` when the PR shows it.
fn find_posted(
    run: &BulkRun,
    item: &BulkItem,
    kind: BulkStepKind,
    started_at: Option<Timestamp>,
    d: &PrDetail,
) -> Option<Option<String>> {
    let since = started_at
        .and_then(|t| {
            t.checked_sub(SignedDuration::from_secs(CLOCK_SKEW_SECS))
                .ok()
        })
        .unwrap_or(Timestamp::MIN);
    let wanted = match run.action {
        BulkAction::RequestChanges => ReviewerState::ChangesRequested,
        _ => ReviewerState::Approved,
    };
    match kind {
        BulkStepKind::Review => d
            .reviews
            .iter()
            .find(|r| {
                r.author == d.viewer
                    && r.state == wanted
                    && r.commit_oid.as_deref() == item.head_sha.as_deref()
                    && r.submitted_at.is_some_and(|t| t >= since)
            })
            .map(|r| Some(r.id.clone())),
        BulkStepKind::Verdict => d
            .reviewers
            .iter()
            .any(|r| r.is_me && r.state == wanted)
            .then_some(None),
        BulkStepKind::Comment | BulkStepKind::Note => {
            let sent = if kind == BulkStepKind::Note {
                DISCLOSURE_NOTE.to_owned()
            } else {
                shared_text(run)
            };
            let sent = normalized(&sent);
            d.comments
                .iter()
                .find(|c| {
                    c.is_mine
                        && c.kind == CommentKind::Issue
                        && c.created_at >= since
                        && normalized(&c.body) == sent
                })
                .map(|c| Some(c.id.clone()))
        }
    }
}

/// Read each PR with an `unknown` step once and decide per step: found on the PR = `posted`,
/// not found = `failed`. A read that fails leaves the steps `unknown`. Never sends anything.
async fn confirm_unknown(st: &AppState, run: &BulkRun) {
    for item in &run.items {
        if item.left_out.is_some() || !item.steps.iter().any(|s| s.state == BulkStepState::Unknown)
        {
            continue;
        }
        let Ok(cx) = review::context(st, &item.pr_key).await else {
            continue;
        };
        let detail = match detail_of(st, &cx, &item.pr_key).await {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!("bulk check could not read a PR: {}", e.message());
                continue;
            }
        };
        for step in item
            .steps
            .iter()
            .filter(|s| s.state == BulkStepState::Unknown)
        {
            let found = find_posted(run, item, step.kind, step.started_at, &detail);
            let now = Timestamp::now();
            let (action, label) = audit_of(run.action, step.kind);
            let (outcome, result, text) = match found {
                Some(remote_id) => (StepOutcome::Posted { remote_id }, AuditResult::Ok, None),
                None => {
                    let error = "not found on the PR after the interruption".to_owned();
                    (
                        StepOutcome::Failed {
                            error: error.clone(),
                        },
                        AuditResult::Failed,
                        Some(error),
                    )
                }
            };
            let posted = matches!(outcome, StepOutcome::Posted { .. });
            match st
                .db
                .finish_bulk_step(run.id, &item.pr_key, step.kind, outcome, now)
                .await
            {
                Ok(true) => {}
                Ok(false) => continue,
                Err(e) => {
                    tracing::warn!("could not record a checked bulk step: {e}");
                    continue;
                }
            }
            if posted
                && matches!(step.kind, BulkStepKind::Review | BulkStepKind::Verdict)
                && let Some(head) = &item.head_sha
                && let Err(e) = st.db.set_last_reviewed_head_sha(&item.pr_key, head).await
            {
                tracing::warn!("could not record the reviewed head: {e}");
            }
            audit::record_in(
                st,
                &cx.pr,
                action,
                label.to_owned(),
                result,
                text.as_deref(),
                None,
                Some(bulk_id(run.id)),
            )
            .await;
        }
    }
}
