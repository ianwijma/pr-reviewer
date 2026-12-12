//! Chat (spec section 10): sessions per PR and engine, the context dir that lives
//! as long as the chat, the turn pipeline, to-draft, and the sweep of idle chat dirs.
//!
//! The job service runs the engine ([`AiCtx::enqueue_chat`]); this module owns the
//! session rows, the message rows, the engine session id and the cost baseline.

use std::path::{Path as FsPath, PathBuf};
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use jiff::Timestamp;
use prr_ai::schema::{ChatFinding, ChatSelection as PromptSelection, chat_prompt};
use prr_core::ai::{
    AiFinding, ChatMessage, ChatRole, ChatSelection, ChatSession, EngineId, NewChatMessage,
    RunFilter, RunKind, RunState,
};
use prr_core::db::Db;
use prr_core::model::{DiffSide, ServerEvent};
use prr_core::settings::Settings;
use prr_core::write::{Draft, DraftOrigin, DraftSubject, NewDraft, ReviewDraft};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::context::{self, ContextPr};
use super::jobs::{AiCtx, ChatJobSpec, ChatOutcome, ChatQuestion, repo_key};
use super::routes::{ai_error, check_model};
use crate::api::{ApiError, ApiResult};
use crate::checkout::wiring::{self, CheckoutRun};
use crate::review::{context as pr_context, detail_of, live_meta, not_found};
use crate::state::AppState;
use crate::write::check_summary;

/// A chat context dir is deleted this long after the last turn (decision 122).
pub const IDLE_DAYS: i64 = 7;
/// The sweep runs at start and then this often.
const SWEEP_EVERY: Duration = Duration::from_secs(3600);
/// Longest question.
const MAX_TEXT: usize = 20_000;
/// Longest selection text read from the context for the prompt.
const MAX_SELECTION_BYTES: usize = 20_000;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/prs/{key}/chat", get(list_chat).post(send))
        .route("/api/chat/{session}", delete(clear))
        .route("/api/chat/messages/{id}/draft", post(to_draft))
}

// ---- context dir lifetime ----

/// The key a chat session's context uses as its "run id": negative, so it can
/// never collide with a review run's directory.
pub(super) fn ctx_key(session_id: i64) -> i64 {
    -session_id
}

/// Name of a chat context dir inside a worktree: `c<session id>`.
pub(super) fn worktree_key(session_id: i64) -> String {
    format!("c{session_id}")
}

/// The session id of a context dir inside a worktree
/// (`<worktree>/.prr-context/c<id>`), `None` for any other dir.
fn worktree_ctx_session(ctx_dir: &FsPath) -> Option<i64> {
    let in_worktree = ctx_dir
        .parent()
        .and_then(FsPath::file_name)
        .is_some_and(|n| n == context::WORKTREE_CONTEXT_DIR);
    if !in_worktree {
        return None;
    }
    ctx_dir
        .file_name()?
        .to_str()?
        .strip_prefix('c')?
        .parse::<i64>()
        .ok()
}

/// The engine's working dir of a context dir: the worktree for a context inside one
/// (`<worktree>/.prr-context/c<id>`), else the context dir itself.
fn workdir_of(ctx_dir: &FsPath) -> PathBuf {
    if worktree_ctx_session(ctx_dir).is_some()
        && let Some(worktree) = ctx_dir.parent().and_then(FsPath::parent)
    {
        return worktree.to_path_buf();
    }
    ctx_dir.to_path_buf()
}

/// The private dir that belongs to a chat context dir.
pub(super) fn private_dir_of(runs_root: &FsPath, ctx_dir: &FsPath) -> PathBuf {
    match worktree_ctx_session(ctx_dir) {
        Some(id) => {
            let run = context::run_dir(runs_root, ctx_key(id));
            run.canonicalize().unwrap_or(run).join("private")
        }
        None => ctx_dir
            .parent()
            .map_or_else(|| ctx_dir.join("private"), |p| p.join("private")),
    }
}

/// Two dirs are the same one (canonical paths when they resolve, else as given).
pub(super) fn same_dir(a: &FsPath, b: &FsPath) -> bool {
    let canon = |p: &FsPath| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    canon(a) == canon(b)
}

/// Deletes the run dir that holds `ctx_dir` (`<runs>/<key>/ctx`), only when it
/// really sits directly under the runs root. A context in a worktree is deleted
/// itself, and so is the private dir of its session.
pub fn remove_context(runs_root: &FsPath, ctx_dir: &str) {
    if let Some(session) = worktree_ctx_session(FsPath::new(ctx_dir)) {
        let _ = context::delete(FsPath::new(ctx_dir));
        let _ = context::delete(&context::run_dir(runs_root, ctx_key(session)));
        return;
    }
    let Some(run) = FsPath::new(ctx_dir).parent() else {
        return;
    };
    let root = runs_root
        .canonicalize()
        .unwrap_or_else(|_| runs_root.to_path_buf());
    if run.parent() == Some(root.as_path()) {
        let _ = context::delete(run);
    }
}

/// Deletes the context dir of every chat session last used before `cutoff` and
/// clears it on the row. Returns how many were deleted.
pub async fn sweep_before(db: &Db, runs_root: &FsPath, cutoff: Timestamp) -> usize {
    let stale = db
        .chat_sessions_with_stale_context(cutoff)
        .await
        .unwrap_or_default();
    let mut n = 0;
    for s in stale {
        if let Some(dir) = &s.context_dir {
            remove_context(runs_root, dir);
        }
        // Keeps the row's own clock: the session is only idle, not new.
        let _ = db
            .set_chat_context_dir(s.id, None, &s.head_sha, s.updated_at)
            .await;
        n += 1;
    }
    n
}

/// Deletes the context dir of every chat session of `pr_key` that was built from another
/// head than `head` (decision 122: deleted when the PR gets a new head). The session and
/// its messages stay; the next turn builds a new context. A session with a queued or
/// running chat turn keeps its dir (the turn reads it); a later call deletes it once the
/// turn ended. Returns how many were deleted.
pub async fn drop_outdated_contexts(
    db: &Db,
    runs_root: &FsPath,
    pr_key: &str,
    head: &str,
) -> usize {
    let sessions = db.list_chat_sessions(pr_key).await.unwrap_or_default();
    let busy: std::collections::HashSet<i64> = if sessions
        .iter()
        .any(|s| s.context_dir.is_some() && s.head_sha != head)
    {
        db.list_runs(
            RunFilter {
                state: None,
                pr_key: Some(pr_key.to_owned()),
            },
            500,
            0,
        )
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| {
            r.kind == RunKind::Chat && matches!(r.state, RunState::Queued | RunState::Running)
        })
        .filter_map(|r| r.chat_session_id)
        .collect()
    } else {
        std::collections::HashSet::new()
    };
    let mut n = 0;
    for s in sessions {
        let Some(dir) = &s.context_dir else { continue };
        if s.head_sha == head || busy.contains(&s.id) {
            continue;
        }
        remove_context(runs_root, dir);
        // Keeps the row's own clock and head: the next turn sees an outdated session.
        let _ = db
            .set_chat_context_dir(s.id, None, &s.head_sha, s.updated_at)
            .await;
        n += 1;
    }
    n
}

/// Sweep of chat dirs idle for 7 days, now and hourly (decision 122).
pub fn spawn_sweeper(db: Db, runs_root: PathBuf) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let cutoff = Timestamp::now()
                .checked_sub(jiff::SignedDuration::from_hours(IDLE_DAYS * 24))
                .unwrap_or_else(|_| Timestamp::now());
            let n = sweep_before(&db, &runs_root, cutoff).await;
            if n > 0 {
                tracing::info!("removed {n} idle chat context dir(s)");
            }
            tokio::time::sleep(SWEEP_EVERY).await;
        }
    })
}

// ---- wire types ----

/// A chat session with its messages.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatSessionView {
    pub session: ChatSession,
    pub messages: Vec<ChatMessage>,
}

/// `GET /api/prs/{key}/chat`: sessions of the PR, most recently used first.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatList {
    pub sessions: Vec<ChatSessionView>,
}

#[derive(Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatRequest {
    /// The session to continue. Absent, or of another engine: a new session starts.
    #[serde(default)]
    #[ts(type = "number", optional)]
    pub session_id: Option<i64>,
    pub text: String,
    #[serde(default)]
    #[ts(optional)]
    pub selection: Option<ChatSelection>,
    #[serde(default)]
    #[ts(type = "number", optional)]
    pub finding_id: Option<i64>,
    pub engine: EngineId,
    #[serde(default)]
    #[ts(optional)]
    pub model: Option<String>,
}

/// The turn is queued; the answer streams as `AiChatDelta` and is stored when done.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatSent {
    pub session: ChatSession,
    /// The stored question.
    pub message: ChatMessage,
    /// The job; cancel it to stop the answer.
    #[ts(type = "number")]
    pub run_id: i64,
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ChatDraftRequest {
    /// A line range: the text becomes a draft there. Absent: it joins the review summary.
    #[ts(optional)]
    pub selection: Option<ChatSelection>,
}

#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatDraftReply {
    /// The line draft, when a selection was given.
    pub draft: Option<Draft>,
    /// The review summary draft, when the text was appended to it.
    pub review_draft: Option<ReviewDraft>,
}

// ---- routes ----

async fn list_chat(
    State(st): State<AppState>,
    Path(key): Path<String>,
) -> ApiResult<Json<ChatList>> {
    pr_context(&st, &key).await?;
    let mut sessions = Vec::new();
    for session in st.db.list_chat_sessions(&key).await? {
        let messages = st.db.list_chat_messages(session.id).await?;
        sessions.push(ChatSessionView { session, messages });
    }
    Ok(Json(ChatList { sessions }))
}

/// The lines of a selection read from the masked context copy, for the prompt.
fn selection_text(ctx_dir: &FsPath, sel: &ChatSelection) -> String {
    let rel = FsPath::new(&sel.path);
    let safe = !sel.path.is_empty()
        && rel.is_relative()
        && rel
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
    if !safe {
        return String::new();
    }
    let side = match sel.side {
        DiffSide::Right => "head",
        DiffSide::Left => "base",
    };
    let Ok(text) = std::fs::read_to_string(ctx_dir.join("files").join(side).join(rel)) else {
        return String::new();
    };
    let start = usize::try_from(sel.start_line.max(1)).unwrap_or(1);
    let end = usize::try_from(sel.end_line.max(sel.start_line)).unwrap_or(start);
    let mut out: String = text
        .lines()
        .skip(start - 1)
        .take(end + 1 - start)
        .collect::<Vec<_>>()
        .join("\n");
    if out.len() > MAX_SELECTION_BYTES {
        let mut cut = MAX_SELECTION_BYTES;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
    }
    out
}

fn valid_selection(s: &ChatSelection) -> bool {
    !s.path.is_empty() && s.path.len() <= 4096 && s.start_line >= 1 && s.end_line >= s.start_line
}

async fn send(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(req): Json<ChatRequest>,
) -> ApiResult<Json<ChatSent>> {
    let text = req.text.trim().to_owned();
    if text.is_empty() || text.chars().count() > MAX_TEXT {
        return Err(ApiError::bad_request("the question is empty or too long"));
    }
    check_model(&req.model)?;
    if req.selection.as_ref().is_some_and(|s| !valid_selection(s)) {
        return Err(ApiError::bad_request("invalid selection"));
    }
    let cx = pr_context(&st, &key).await?;
    let detail = detail_of(&st, &cx, &key).await?;
    let head = detail.head_sha.clone();
    let settings = Settings::load(&st.db).await?.ai;
    let now = Timestamp::now();

    // The session: the named one when it belongs to this PR and engine, else a new one.
    let existing = match req.session_id {
        Some(id) => st
            .db
            .get_chat_session(id)
            .await?
            .filter(|s| s.pr_key == key)
            .ok_or_else(|| not_found("no such chat session"))?,
        None => ChatSession {
            id: 0,
            pr_key: key.clone(),
            engine: req.engine,
            model: None,
            engine_session_id: None,
            head_sha: head.clone(),
            context_dir: None,
            last_total_cost_usd: None,
            created_at: now,
            updated_at: now,
        },
    };
    let mut session = if existing.id != 0 && existing.engine == req.engine {
        existing
    } else {
        let model = req.model.clone().or_else(|| match req.engine {
            EngineId::ClaudeCode => settings.models.claude_code.clone(),
            EngineId::Codex => settings.models.codex.clone(),
        });
        st.db
            .create_chat_session(&key, req.engine, model, &head, now)
            .await?
    };
    let model = req.model.clone().or_else(|| session.model.clone());

    // The finding the question is about.
    let finding: Option<AiFinding> = match req.finding_id {
        Some(id) => Some(
            st.db
                .get_finding(id)
                .await?
                .filter(|f| f.pr_key == key)
                .ok_or_else(|| not_found("no such finding"))?,
        ),
        None => None,
    };

    // The context dir: built once per session, rebuilt (same path) when the PR has a new head.
    // An empty id marks a session whose engine session was dropped (see `moved` below).
    let first_turn = session
        .engine_session_id
        .as_deref()
        .is_none_or(str::is_empty);
    let old_workdir = session
        .context_dir
        .as_deref()
        .map(|d| workdir_of(FsPath::new(d)));
    let kept = session
        .context_dir
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| p.is_dir() && session.head_sha == head);
    let mut refreshed = false;
    let pr = ContextPr::from(&detail);
    let mut checkout_log: Vec<String> = Vec::new();
    let mut checkout: Option<CheckoutRun> = None;
    // A context that already sits in a worktree needs the worktree again for this turn.
    let kept = match kept {
        Some(dir) if worktree_ctx_session(&dir).is_some() => {
            checkout = wiring::reacquire(
                &st.db,
                st.ai.worktrees(),
                &key,
                &pr,
                &dir,
                &worktree_key(session.id),
                &mut checkout_log,
            )
            .await;
            checkout.is_some().then_some(dir)
        }
        other => other,
    };
    let ctx_dir = match kept {
        Some(dir) => dir,
        None => {
            if let Some(old) = &session.context_dir {
                remove_context(st.ai.runs_root(), old);
            }
            let rules = settings
                .rules
                .get(&repo_key(&pr.pr))
                .cloned()
                .unwrap_or_default();
            let report = context::build(
                cx.adapter.as_ref(),
                st.ai.runs_root(),
                ctx_key(session.id),
                &pr,
                &rules,
            )
            .await
            .map_err(|e| {
                tracing::error!("chat context: {e:#}");
                ApiError::new(
                    StatusCode::BAD_GATEWAY,
                    "context",
                    "could not build the chat context",
                )
            })?;
            let mut dir = report.ctx_dir.clone();
            checkout_log.clear();
            if let wiring::Placed::Checkout(c) = wiring::place(
                &st.db,
                st.ai.worktrees(),
                &key,
                &pr,
                &report.ctx_dir,
                &worktree_key(session.id),
                &mut checkout_log,
            )
            .await
            {
                dir.clone_from(&c.ctx_dir);
                checkout = Some(*c);
            }
            st.db
                .set_chat_context_dir(
                    session.id,
                    Some(dir.to_string_lossy().into_owned()),
                    &head,
                    now,
                )
                .await?;
            refreshed = session.context_dir.is_some() || session.head_sha != head;
            session.head_sha.clone_from(&head);
            dir
        }
    };
    let private_dir = private_dir_of(st.ai.runs_root(), &ctx_dir);

    // The engine keeps its sessions per working dir (Claude Code) and the prompt tells the AI where
    // the code is. When the dir changed since the last turn (API and checkout mode switched, or the
    // worktree moved), resuming would use a wrong cwd and a stale prompt: start a new engine session
    // with the full prompt instead.
    let workdir = checkout
        .as_ref()
        .map_or_else(|| ctx_dir.clone(), |c| c.lease.dir.clone());
    let moved = !first_turn
        && old_workdir
            .as_deref()
            .is_some_and(|old| !same_dir(old, &workdir));
    if moved {
        checkout_log.push(
            "Chat: working directory changed since the last turn; starting a new engine session"
                .to_owned(),
        );
    }
    let fresh = first_turn || moved;
    if moved {
        // Forget the old engine session now: if this turn fails, the next one must not resume it
        // from the wrong working dir. A successful turn stores the new id.
        st.db
            .set_chat_engine_session(session.id, "", Timestamp::now())
            .await?;
    }

    // The prompt: the full preamble on the first turn or with fenced context, else the plain question.
    let prompt_selection = req.selection.as_ref().map(|s| PromptSelection {
        path: s.path.clone(),
        start_line: Some(s.start_line),
        end_line: Some(s.end_line),
        text: selection_text(&ctx_dir, s),
    });
    let prompt_finding = finding.as_ref().map(|f| ChatFinding {
        path: f.path.clone(),
        start_line: f.start_line,
        end_line: f.end_line,
        title: f.title.clone(),
        body: f.body.clone(),
    });
    let mut prompt = if fresh || prompt_selection.is_some() || prompt_finding.is_some() {
        chat_prompt(
            &text,
            prompt_selection.as_ref(),
            prompt_finding.as_ref(),
            context::rules_changed_in_private(&private_dir),
            checkout.as_ref().map(|c| &c.prompt),
        )
    } else {
        text.clone()
    };
    if moved {
        prompt = format!(
            "Note: this chat continues in a new session; earlier messages are not visible to you.\n\n{prompt}"
        );
    } else if refreshed && !first_turn {
        prompt = format!(
            "Note: the pull request has new commits. The files under ./ were refreshed.\n\n{prompt}"
        );
    }

    let handle = st
        .ai
        .enqueue_chat(ChatJobSpec {
            pr_key: key.clone(),
            head_sha: head,
            engine: session.engine,
            model,
            chat_session_id: session.id,
            prompt,
            workdir,
            private_dir,
            resume_session: if fresh {
                None
            } else {
                session.engine_session_id.clone()
            },
            // A new engine session counts its cost from zero.
            cost_baseline: if fresh {
                None
            } else {
                session.last_total_cost_usd
            },
            checkout: checkout.map(CheckoutRun::into_pending),
            checkout_log,
            question: Some(ChatQuestion {
                text: text.clone(),
                selection: prompt_selection,
                finding: prompt_finding,
            }),
        })
        .await
        .map_err(ai_error)?;
    let run_id = handle.run_id;
    let message = st
        .db
        .insert_chat_message(NewChatMessage {
            session_id: session.id,
            role: ChatRole::User,
            content: text,
            selection: req.selection,
            finding_id: finding.map(|f| f.id),
            run_id: Some(run_id),
            tools: None,
            now: Timestamp::now(),
        })
        .await?;
    tokio::spawn(store_answer(
        st.ai.clone(),
        st.db.clone(),
        session.id,
        handle,
    ));
    let session = st.db.get_chat_session(session.id).await?.unwrap_or(session);
    Ok(Json(ChatSent {
        session,
        message,
        run_id,
    }))
}

/// Waits for the turn, then stores the answer, the engine session id and the cost baseline.
async fn store_answer(
    ai: std::sync::Arc<AiCtx>,
    db: Db,
    session_id: i64,
    handle: super::jobs::ChatHandle,
) {
    let run_id = handle.run_id;
    let Ok(ChatOutcome::Done {
        text,
        session_id: engine_session,
        total_cost_usd,
        ..
    }) = handle.done.await
    else {
        // Failed or cancelled: the job row says why; nothing to store.
        return;
    };
    let tools: Vec<String> = ai
        .job_detail(run_id)
        .await
        .ok()
        .flatten()
        .map(|d| {
            d.log
                .iter()
                .filter_map(|l| l.strip_prefix("tool: ").map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let now = Timestamp::now();
    let stored = db
        .insert_chat_message(NewChatMessage {
            session_id,
            role: ChatRole::Assistant,
            content: text,
            selection: None,
            finding_id: None,
            run_id: Some(run_id),
            tools: (!tools.is_empty()).then_some(tools),
            now,
        })
        .await;
    if stored.is_err() {
        // The session was cleared while the turn ran.
        return;
    }
    if let Some(sid) = engine_session {
        let _ = db.set_chat_engine_session(session_id, &sid, now).await;
    }
    if let Some(total) = total_cost_usd {
        let _ = db.set_chat_cost_baseline(session_id, total, now).await;
    }
    // Tells the UI the answer is stored: it refetches on a job event.
    if let Ok(Some(run)) = db.get_run(run_id).await {
        ai.emit(ServerEvent::AiJob {
            job: Box::new(prr_core::ai::AiJobSummary::from(&run)),
        });
    }
}

/// Clears a chat: stops its running turns, deletes the context dir and the session.
/// Its runs stay (decision 109).
async fn clear(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    let session = st
        .db
        .get_chat_session(id)
        .await?
        .ok_or_else(|| not_found("no such chat session"))?;
    let runs = st
        .db
        .list_runs(
            RunFilter {
                state: None,
                pr_key: Some(session.pr_key.clone()),
            },
            500,
            0,
        )
        .await?;
    for r in runs {
        if r.kind == RunKind::Chat
            && r.chat_session_id == Some(id)
            && matches!(r.state, RunState::Queued | RunState::Running)
        {
            let _ = st.ai.cancel(r.id).await;
        }
    }
    if let Some(dir) = &session.context_dir {
        remove_context(st.ai.runs_root(), dir);
    }
    st.db.delete_chat_session(id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Turns an answer into a draft: a line draft on the selection, else appended to the
/// review summary draft (decision 123).
async fn to_draft(
    State(st): State<AppState>,
    Path(id): Path<i64>,
    body: Option<Json<ChatDraftRequest>>,
) -> ApiResult<Json<ChatDraftReply>> {
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let msg = st
        .db
        .get_chat_message(id)
        .await?
        .ok_or_else(|| not_found("no such message"))?;
    let session = st
        .db
        .get_chat_session(msg.session_id)
        .await?
        .ok_or_else(|| not_found("no such chat session"))?;
    let key = session.pr_key;
    check_summary(&msg.content)?;
    let cx = pr_context(&st, &key).await?;
    let head = live_meta(&st, &cx, &key).await?.head_sha;
    let now = Timestamp::now();
    match req.selection {
        Some(sel) => {
            if !valid_selection(&sel) {
                return Err(ApiError::bad_request("invalid selection"));
            }
            let start = (sel.start_line != sel.end_line).then_some(sel.start_line);
            let draft = st
                .db
                .insert_draft(NewDraft {
                    pr_key: key,
                    subject: DraftSubject::Line,
                    path: sel.path,
                    side: Some(sel.side),
                    line: Some(sel.end_line),
                    start_line: start,
                    start_side: start.map(|_| sel.side),
                    body: msg.content,
                    origin: DraftOrigin::Ai,
                    finding_id: None,
                    head_sha: head,
                    now,
                })
                .await?;
            Ok(Json(ChatDraftReply {
                draft: Some(draft),
                review_draft: None,
            }))
        }
        None => {
            let existing = st.db.get_review_draft(&key).await?;
            let (verdict, old) = existing.map_or((None, String::new()), |d| (d.verdict, d.summary));
            let summary = if old.trim().is_empty() {
                msg.content
            } else {
                format!("{}\n\n{}", old.trim_end(), msg.content)
            };
            check_summary(&summary)?;
            let saved = st.db.put_review_draft(&key, verdict, &summary, now).await?;
            Ok(Json(ChatDraftReply {
                draft: None,
                review_draft: Some(saved),
            }))
        }
    }
}
