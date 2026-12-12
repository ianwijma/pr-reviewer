//! M5 AI storage (spec sections 8, 9, 10, 13): runs, findings and chat.
//!
//! Engine, kind, error kind, category and dismiss reason are checked here in
//! Rust, not in SQL (decision 109). camelCase JSON, ids are numbers, times are
//! RFC 3339.

use jiff::Timestamp;
use rusqlite::{OptionalExtension, Row, params, params_from_iter, types::Value};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::db::{Db, DbResult};
use crate::review::DiffSide;
use crate::write::{enum_col, enum_text, side_col, side_text, ts_col};

// ---- enums ----

/// The two supported AI CLIs. Wire and storage value: `claude-code`, `codex`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum EngineId {
    #[default]
    ClaudeCode,
    Codex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RunKind {
    Review,
    Chat,
    /// Second pass over a review's findings (M6 spec section 6).
    Verify,
    /// Review summary text written from the reviewer's drafts (M6 spec section 7).
    #[serde(rename = "draft-text")]
    DraftText,
    /// Pattern summary of a cluster of pull requests (M7 spec section 8).
    #[serde(rename = "cluster-summary")]
    ClusterSummary,
}

/// What a run reads: only the API data, or also a worktree of the PR head (M8).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum RunMode {
    #[default]
    Api,
    Checkout,
}

/// Verify pass verdict on one finding. Stored in `ai_finding.verified`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Verdict {
    Valid,
    Invalid,
    Unsure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RunState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

/// Why a run failed or was cancelled. Stored as snake_case text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ErrorKind {
    Limit,
    Auth,
    Missing,
    Timeout,
    InvalidOutput,
    Process,
    Cancelled,
    Restarted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Severity {
    High,
    Medium,
    Low,
}

/// Finding categories (decision 116).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum Category {
    Security,
    Correctness,
    Concurrency,
    Performance,
    ErrorHandling,
    Tests,
    Maintainability,
    Docs,
}

/// Dismiss reasons (decision 115, spec section 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum DismissReason {
    NotReal,
    NotImportant,
    HandledElsewhere,
    Duplicate,
    OutOfScope,
    Other,
}

impl DismissReason {
    /// `other` needs a note (spec section 9).
    pub fn needs_note(self) -> bool {
        self == Self::Other
    }
}

/// `line`: start/end lines are set. `file`: no lines (decision 109).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Anchor {
    #[default]
    Line,
    File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FindingStatus {
    Open,
    Accepted,
    Dismissed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ChatRole {
    User,
    Assistant,
}

// ---- runs ----

/// One entry of the display-only `context_files` JSON on a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ContextFile {
    pub path: String,
    #[ts(type = "number")]
    pub bytes: i64,
    pub side: String,
    #[ts(type = "number")]
    pub masked: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RunUsage {
    #[ts(type = "number", optional)]
    pub input_tokens: Option<i64>,
    #[ts(type = "number", optional)]
    pub output_tokens: Option<i64>,
    #[ts(type = "number", optional)]
    pub cache_read_tokens: Option<i64>,
    #[ts(type = "number", optional)]
    pub cache_write_tokens: Option<i64>,
    /// CLI estimate, Claude only.
    #[ts(optional)]
    pub cost_usd: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRun {
    pub pr_key: String,
    pub head_sha: String,
    pub engine: EngineId,
    pub model: Option<String>,
    pub kind: RunKind,
    /// 0 chat, 1 open PR, 2 preview/next, 3 list.
    pub priority: i64,
    pub chat_session_id: Option<i64>,
    pub retry_of: Option<i64>,
    pub handed_over_from: Option<EngineId>,
    pub now: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AiRun {
    #[ts(type = "number")]
    pub id: i64,
    pub pr_key: String,
    pub head_sha: String,
    pub engine: EngineId,
    #[ts(optional)]
    pub model: Option<String>,
    pub kind: RunKind,
    #[ts(type = "number")]
    pub priority: i64,
    pub state: RunState,
    #[ts(type = "number", optional)]
    pub chat_session_id: Option<i64>,
    #[ts(type = "number", optional)]
    pub retry_of: Option<i64>,
    #[ts(optional)]
    pub handed_over_from: Option<EngineId>,
    pub queued_at: Timestamp,
    #[ts(optional)]
    pub started_at: Option<Timestamp>,
    #[ts(optional)]
    pub finished_at: Option<Timestamp>,
    pub usage: RunUsage,
    #[ts(optional)]
    pub session_id: Option<String>,
    #[ts(optional)]
    pub summary: Option<String>,
    #[ts(optional)]
    pub error_kind: Option<ErrorKind>,
    #[ts(optional)]
    pub error: Option<String>,
    #[ts(optional)]
    pub context_files: Option<Vec<ContextFile>>,
    pub mode: RunMode,
}

/// A run without its summary and context file list: what the `AiJob` SSE event
/// and the jobs table carry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AiJobSummary {
    #[ts(type = "number")]
    pub id: i64,
    pub pr_key: String,
    pub head_sha: String,
    pub engine: EngineId,
    #[ts(optional)]
    pub model: Option<String>,
    pub kind: RunKind,
    #[ts(type = "number")]
    pub priority: i64,
    pub state: RunState,
    #[ts(type = "number", optional)]
    pub chat_session_id: Option<i64>,
    #[ts(type = "number", optional)]
    pub retry_of: Option<i64>,
    #[ts(optional)]
    pub handed_over_from: Option<EngineId>,
    pub queued_at: Timestamp,
    #[ts(optional)]
    pub started_at: Option<Timestamp>,
    #[ts(optional)]
    pub finished_at: Option<Timestamp>,
    pub usage: RunUsage,
    #[ts(optional)]
    pub error_kind: Option<ErrorKind>,
    #[ts(optional)]
    pub error: Option<String>,
    pub mode: RunMode,
}

impl From<&AiRun> for AiJobSummary {
    fn from(r: &AiRun) -> Self {
        Self {
            id: r.id,
            pr_key: r.pr_key.clone(),
            head_sha: r.head_sha.clone(),
            engine: r.engine,
            model: r.model.clone(),
            kind: r.kind,
            priority: r.priority,
            state: r.state,
            chat_session_id: r.chat_session_id,
            retry_of: r.retry_of,
            handed_over_from: r.handed_over_from,
            queued_at: r.queued_at,
            started_at: r.started_at,
            finished_at: r.finished_at,
            usage: r.usage.clone(),
            error_kind: r.error_kind,
            error: r.error.clone(),
            mode: r.mode,
        }
    }
}

/// Result of a run that finished well.
#[derive(Debug, Clone, PartialEq)]
pub struct RunDone {
    pub usage: RunUsage,
    pub session_id: Option<String>,
    pub summary: Option<String>,
    pub now: Timestamp,
}

/// Result of a run that failed. `error` is one redacted line.
#[derive(Debug, Clone, PartialEq)]
pub struct RunFailure {
    pub kind: ErrorKind,
    pub error: String,
    pub usage: RunUsage,
    pub session_id: Option<String>,
    pub now: Timestamp,
}

/// Filter for `list_runs`; `None` means any.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunFilter {
    pub state: Option<RunState>,
    pub pr_key: Option<String>,
}

/// A review summary with its numbered concerns (decision 138). Stored as JSON in
/// `ai_run.summary`; an old plain-text value reads as the text with no concerns.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredSummary {
    pub text: String,
    #[serde(default)]
    pub concerns: Vec<String>,
    /// Files of each concern, index-aligned with `concerns` (decision 144). Empty on old rows.
    #[serde(default)]
    pub concern_files: Vec<Vec<String>>,
    #[serde(default)]
    pub intent: Option<Intent>,
}

/// Intent check: does the diff match the PR text? (decision 144).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum IntentVerdict {
    Matches,
    More,
    Unclear,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Intent {
    pub verdict: IntentVerdict,
    pub note: String,
}

impl StoredSummary {
    pub fn encode(
        text: &str,
        concerns: &[String],
        concern_files: &[Vec<String>],
        intent: Option<&Intent>,
    ) -> String {
        serde_json::to_string(&StoredSummary {
            text: text.to_owned(),
            concerns: concerns.to_vec(),
            concern_files: concern_files.to_vec(),
            intent: intent.cloned(),
        })
        .unwrap_or_else(|_| text.to_owned())
    }

    pub fn decode(stored: &str) -> StoredSummary {
        match serde_json::from_str::<StoredSummary>(stored) {
            Ok(s) => s,
            Err(_) => StoredSummary {
                text: stored.to_owned(),
                ..Default::default()
            },
        }
    }
}

const RUN_COLS: &str = "id, pr_key, head_sha, engine, model, kind, priority, state, \
     chat_session_id, retry_of, handed_over_from, queued_at, started_at, finished_at, \
     input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, cost_usd, \
     session_id, summary, error_kind, error, context_files, mode";

fn ts_opt(row: &Row<'_>, idx: usize) -> rusqlite::Result<Option<Timestamp>> {
    let s: Option<String> = row.get(idx)?;
    s.map(|s| {
        s.parse().map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(idx, rusqlite::types::Type::Text, Box::new(e))
        })
    })
    .transpose()
}

fn enum_opt<T: serde::de::DeserializeOwned>(
    row: &Row<'_>,
    idx: usize,
) -> rusqlite::Result<Option<T>> {
    let s: Option<String> = row.get(idx)?;
    s.map(|s| {
        serde_json::from_value(serde_json::Value::String(s)).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(idx, rusqlite::types::Type::Text, Box::new(e))
        })
    })
    .transpose()
}

fn run_row(r: &Row<'_>) -> rusqlite::Result<AiRun> {
    let files: Option<String> = r.get(23)?;
    let context_files = files
        .map(|s| serde_json::from_str(&s))
        .transpose()
        .map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(23, rusqlite::types::Type::Text, Box::new(e))
        })?;
    Ok(AiRun {
        id: r.get(0)?,
        pr_key: r.get(1)?,
        head_sha: r.get(2)?,
        engine: enum_col(r, 3)?,
        model: r.get(4)?,
        kind: enum_col(r, 5)?,
        priority: r.get(6)?,
        state: enum_col(r, 7)?,
        chat_session_id: r.get(8)?,
        retry_of: r.get(9)?,
        handed_over_from: enum_opt(r, 10)?,
        queued_at: ts_col(r, 11)?,
        started_at: ts_opt(r, 12)?,
        finished_at: ts_opt(r, 13)?,
        usage: RunUsage {
            input_tokens: r.get(14)?,
            output_tokens: r.get(15)?,
            cache_read_tokens: r.get(16)?,
            cache_write_tokens: r.get(17)?,
            cost_usd: r.get(18)?,
        },
        session_id: r.get(19)?,
        summary: r.get(20)?,
        error_kind: enum_opt(r, 21)?,
        error: r.get(22)?,
        context_files,
        mode: enum_col(r, 24)?,
    })
}

// ---- findings ----

#[derive(Debug, Clone, PartialEq)]
pub struct NewFinding {
    pub run_id: i64,
    pub pr_key: String,
    pub path: String,
    pub side: DiffSide,
    pub anchor: Anchor,
    /// Must be `None` for a file finding and set for a line finding.
    pub start_line: Option<i64>,
    pub end_line: Option<i64>,
    pub severity: Severity,
    pub category: Category,
    pub title: String,
    pub body: String,
    pub evidence: String,
    pub confidence: f64,
    pub in_diff: bool,
    pub now: Timestamp,
}

/// A finding with the engine, model and head of the run that made it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AiFinding {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub run_id: i64,
    pub pr_key: String,
    pub path: String,
    pub side: DiffSide,
    pub anchor: Anchor,
    #[ts(type = "number", optional)]
    pub start_line: Option<i64>,
    #[ts(type = "number", optional)]
    pub end_line: Option<i64>,
    pub severity: Severity,
    pub category: Category,
    pub title: String,
    pub body: String,
    pub evidence: String,
    pub confidence: f64,
    pub in_diff: bool,
    /// Verify pass verdict; `None` until a verify run answered for it.
    #[ts(optional)]
    pub verified: Option<Verdict>,
    /// The verify pass's evidence for the verdict (decision 143).
    #[ts(optional)]
    pub verify_note: Option<String>,
    pub status: FindingStatus,
    #[ts(optional)]
    pub dismiss_reason: Option<DismissReason>,
    #[ts(optional)]
    pub dismiss_note: Option<String>,
    #[ts(type = "number", optional)]
    pub draft_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub run_engine: EngineId,
    #[ts(optional)]
    pub run_model: Option<String>,
    pub run_head_sha: String,
}

const FINDING_SELECT: &str = "SELECT f.id, f.run_id, f.pr_key, f.path, f.side, f.anchor, \
     f.start_line, f.end_line, f.severity, f.category, f.title, f.body, f.evidence, \
     f.confidence, f.in_diff, f.status, f.dismiss_reason, f.dismiss_note, f.draft_id, \
     f.created_at, f.updated_at, r.engine, r.model, r.head_sha, f.verified, f.verify_note \
     FROM ai_finding f JOIN ai_run r ON r.id = f.run_id";

fn finding_row(r: &Row<'_>) -> rusqlite::Result<AiFinding> {
    let side = side_col(r, 4)?.ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            4,
            rusqlite::types::Type::Null,
            "finding side is null".into(),
        )
    })?;
    Ok(AiFinding {
        id: r.get(0)?,
        run_id: r.get(1)?,
        pr_key: r.get(2)?,
        path: r.get(3)?,
        side,
        anchor: enum_col(r, 5)?,
        start_line: r.get(6)?,
        end_line: r.get(7)?,
        severity: enum_col(r, 8)?,
        category: enum_col(r, 9)?,
        title: r.get(10)?,
        body: r.get(11)?,
        evidence: r.get(12)?,
        confidence: r.get(13)?,
        in_diff: r.get::<_, i64>(14)? != 0,
        status: enum_col(r, 15)?,
        dismiss_reason: enum_opt(r, 16)?,
        dismiss_note: r.get(17)?,
        draft_id: r.get(18)?,
        created_at: ts_col(r, 19)?,
        updated_at: ts_col(r, 20)?,
        run_engine: enum_col(r, 21)?,
        run_model: r.get(22)?,
        run_head_sha: r.get(23)?,
        verified: enum_opt(r, 24)?,
        verify_note: r.get(25)?,
    })
}

// ---- chat ----

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatSession {
    #[ts(type = "number")]
    pub id: i64,
    pub pr_key: String,
    pub engine: EngineId,
    #[ts(optional)]
    pub model: Option<String>,
    #[ts(optional)]
    pub engine_session_id: Option<String>,
    pub head_sha: String,
    #[ts(optional)]
    pub context_dir: Option<String>,
    #[ts(optional)]
    pub last_total_cost_usd: Option<f64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

const SESSION_COLS: &str = "id, pr_key, engine, model, engine_session_id, head_sha, \
     context_dir, last_total_cost_usd, created_at, updated_at";

fn session_row(r: &Row<'_>) -> rusqlite::Result<ChatSession> {
    Ok(ChatSession {
        id: r.get(0)?,
        pr_key: r.get(1)?,
        engine: enum_col(r, 2)?,
        model: r.get(3)?,
        engine_session_id: r.get(4)?,
        head_sha: r.get(5)?,
        context_dir: r.get(6)?,
        last_total_cost_usd: r.get(7)?,
        created_at: ts_col(r, 8)?,
        updated_at: ts_col(r, 9)?,
    })
}

/// The code the user selected when asking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatSelection {
    pub path: String,
    pub side: DiffSide,
    #[ts(type = "number")]
    pub start_line: i64,
    #[ts(type = "number")]
    pub end_line: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewChatMessage {
    pub session_id: i64,
    pub role: ChatRole,
    pub content: String,
    pub selection: Option<ChatSelection>,
    pub finding_id: Option<i64>,
    pub run_id: Option<i64>,
    /// Tool lines shown in grey, display only.
    pub tools: Option<Vec<String>>,
    pub now: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChatMessage {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub session_id: i64,
    pub role: ChatRole,
    pub content: String,
    #[ts(optional)]
    pub selection: Option<ChatSelection>,
    #[ts(type = "number", optional)]
    pub finding_id: Option<i64>,
    #[ts(type = "number", optional)]
    pub run_id: Option<i64>,
    #[ts(optional)]
    pub tools: Option<Vec<String>>,
    pub created_at: Timestamp,
}

const MESSAGE_COLS: &str = "id, session_id, role, content, sel_path, sel_side, sel_start, \
     sel_end, finding_id, run_id, tools, created_at";

fn message_row(r: &Row<'_>) -> rusqlite::Result<ChatMessage> {
    let sel_path: Option<String> = r.get(4)?;
    let sel_start: Option<i64> = r.get(6)?;
    let sel_end: Option<i64> = r.get(7)?;
    let selection = match (sel_path, side_col(r, 5)?, sel_start, sel_end) {
        (Some(path), Some(side), Some(start_line), Some(end_line)) => Some(ChatSelection {
            path,
            side,
            start_line,
            end_line,
        }),
        _ => None,
    };
    let tools: Option<String> = r.get(10)?;
    let tools = tools
        .map(|s| serde_json::from_str(&s))
        .transpose()
        .map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(10, rusqlite::types::Type::Text, Box::new(e))
        })?;
    Ok(ChatMessage {
        id: r.get(0)?,
        session_id: r.get(1)?,
        role: enum_col(r, 2)?,
        content: r.get(3)?,
        selection,
        finding_id: r.get(8)?,
        run_id: r.get(9)?,
        tools,
        created_at: ts_col(r, 11)?,
    })
}

fn json_text<T: Serialize>(v: &T) -> rusqlite::Result<String> {
    serde_json::to_string(v).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

fn insert_run_row(c: &rusqlite::Connection, n: &NewRun) -> rusqlite::Result<AiRun> {
    c.execute(
        "INSERT INTO ai_run (pr_key, head_sha, engine, model, kind, priority, state, \
         chat_session_id, retry_of, handed_over_from, queued_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'queued', ?7, ?8, ?9, ?10)",
        params![
            n.pr_key,
            n.head_sha,
            enum_text(&n.engine),
            n.model,
            enum_text(&n.kind),
            n.priority,
            n.chat_session_id,
            n.retry_of,
            n.handed_over_from.as_ref().map(enum_text),
            n.now.to_string(),
        ],
    )?;
    let id = c.last_insert_rowid();
    c.query_row(
        &format!("SELECT {RUN_COLS} FROM ai_run WHERE id = ?1"),
        [id],
        run_row,
    )
}

impl Db {
    // runs

    /// Insert a `queued` run. A second queued or running review for the same PR
    /// head fails on the unique index (decision 109).
    pub async fn insert_run(&self, n: NewRun) -> DbResult<AiRun> {
        self.write(move |c| insert_run_row(c, &n)).await
    }

    /// The cluster whose newest summary run is `run_id` (M7 spec section 8).
    pub async fn cluster_of_summary_run(&self, run_id: i64) -> DbResult<Option<i64>> {
        self.read(move |c| {
            c.query_row(
                "SELECT id FROM cluster WHERE summary_run_id = ?1",
                [run_id],
                |r| r.get(0),
            )
            .optional()
        })
        .await
    }

    /// Cached summaries of the active (not removed) members of a cluster, by pr key. A member
    /// without a cache row (or an unreadable one) is left out.
    pub async fn cluster_member_summaries(
        &self,
        cluster_id: i64,
    ) -> DbResult<Vec<crate::model::PrSummary>> {
        self.read(move |c| {
            let mut st = c.prepare(
                "SELECT p.summary_json FROM cluster_member m \
                 JOIN pr_cache p ON p.pr_key = m.pr_key \
                 WHERE m.cluster_id = ?1 AND m.removed = 0 ORDER BY m.pr_key",
            )?;
            let texts: Vec<String> = st
                .query_map([cluster_id], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            Ok(texts
                .iter()
                .filter_map(|t| serde_json::from_str(t).ok())
                .collect())
        })
        .await
    }

    /// Like `insert_run`, but the "a run of this kind is queued or running at this head"
    /// check and the insert are one write: of two concurrent callers only one inserts.
    /// `None` when an active run already exists.
    pub async fn insert_run_unless_active(&self, n: NewRun) -> DbResult<Option<AiRun>> {
        self.write(move |c| {
            let tx = c.unchecked_transaction()?;
            let active: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM ai_run WHERE pr_key = ?1 AND head_sha = ?2 \
                 AND kind = ?3 AND state IN ('queued', 'running'))",
                params![n.pr_key, n.head_sha, enum_text(&n.kind)],
                |r| r.get(0),
            )?;
            if active {
                return Ok(None);
            }
            let run = insert_run_row(&tx, &n)?;
            tx.commit()?;
            Ok(Some(run))
        })
        .await
    }

    pub async fn get_run(&self, id: i64) -> DbResult<Option<AiRun>> {
        self.read(move |c| {
            c.query_row(
                &format!("SELECT {RUN_COLS} FROM ai_run WHERE id = ?1"),
                [id],
                run_row,
            )
            .optional()
        })
        .await
    }

    /// Runs, newest first, filtered and paged.
    pub async fn list_runs(
        &self,
        filter: RunFilter,
        limit: i64,
        offset: i64,
    ) -> DbResult<Vec<AiRun>> {
        self.read(move |c| {
            let mut sql = format!("SELECT {RUN_COLS} FROM ai_run WHERE 1 = 1");
            let mut args: Vec<Value> = Vec::new();
            if let Some(s) = filter.state {
                args.push(Value::Text(enum_text(&s)));
                sql.push_str(&format!(" AND state = ?{}", args.len()));
            }
            if let Some(k) = filter.pr_key {
                args.push(Value::Text(k));
                sql.push_str(&format!(" AND pr_key = ?{}", args.len()));
            }
            args.push(Value::Integer(limit));
            args.push(Value::Integer(offset));
            sql.push_str(&format!(
                " ORDER BY queued_at DESC, id DESC LIMIT ?{} OFFSET ?{}",
                args.len() - 1,
                args.len()
            ));
            let mut st = c.prepare(&sql)?;
            st.query_map(params_from_iter(args), run_row)?.collect()
        })
        .await
    }

    /// The newest `done` review run at this head, for "already reviewed" (decision 129).
    pub async fn latest_done_review(
        &self,
        pr_key: &str,
        head_sha: &str,
    ) -> DbResult<Option<AiRun>> {
        let (key, head) = (pr_key.to_owned(), head_sha.to_owned());
        self.read(move |c| {
            c.query_row(
                &format!(
                    "SELECT {RUN_COLS} FROM ai_run WHERE pr_key = ?1 AND head_sha = ?2 \
                     AND kind = 'review' AND state = 'done' \
                     ORDER BY finished_at DESC, id DESC LIMIT 1"
                ),
                params![key, head],
                run_row,
            )
            .optional()
        })
        .await
    }

    /// The newest `done` review run of a PR at any head (the Overview summary).
    pub async fn latest_done_review_any(&self, pr_key: &str) -> DbResult<Option<AiRun>> {
        let key = pr_key.to_owned();
        self.read(move |c| {
            c.query_row(
                &format!(
                    "SELECT {RUN_COLS} FROM ai_run WHERE pr_key = ?1 \
                     AND kind = 'review' AND state = 'done' \
                     ORDER BY finished_at DESC, id DESC LIMIT 1"
                ),
                params![key],
                run_row,
            )
            .optional()
        })
        .await
    }

    /// Whether a review run is queued or running at this head.
    pub async fn active_review_exists(&self, pr_key: &str, head_sha: &str) -> DbResult<bool> {
        let (key, head) = (pr_key.to_owned(), head_sha.to_owned());
        self.read(move |c| {
            c.query_row(
                "SELECT EXISTS (SELECT 1 FROM ai_run WHERE pr_key = ?1 AND head_sha = ?2 \
                 AND kind = 'review' AND state IN ('queued', 'running'))",
                params![key, head],
                |r| r.get(0),
            )
        })
        .await
    }

    /// Whether a run of `kind` is queued or running at this head.
    pub async fn active_run_exists(
        &self,
        pr_key: &str,
        head_sha: &str,
        kind: RunKind,
    ) -> DbResult<bool> {
        let (key, head) = (pr_key.to_owned(), head_sha.to_owned());
        let kind = enum_text(&kind);
        self.read(move |c| {
            c.query_row(
                "SELECT EXISTS (SELECT 1 FROM ai_run WHERE pr_key = ?1 AND head_sha = ?2 \
                 AND kind = ?3 AND state IN ('queued', 'running'))",
                params![key, head, kind],
                |r| r.get(0),
            )
        })
        .await
    }

    /// Runs queued at or after `since` (decision 111, local midnight chosen by the caller).
    pub async fn count_runs_since(&self, since: Timestamp) -> DbResult<i64> {
        self.read(move |c| {
            c.query_row(
                "SELECT COUNT(*) FROM ai_run WHERE julianday(queued_at) >= julianday(?1)",
                [since.to_string()],
                |r| r.get(0),
            )
        })
        .await
    }

    /// `queued -> running`. Returns whether the run moved.
    pub async fn set_run_running(&self, id: i64, now: Timestamp) -> DbResult<bool> {
        self.write(move |c| {
            c.execute(
                "UPDATE ai_run SET state = 'running', started_at = ?2 \
                 WHERE id = ?1 AND state = 'queued'",
                params![id, now.to_string()],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// Record whether the run reads a worktree (`checkout`) or only the API data (`api`).
    pub async fn update_run_mode(&self, id: i64, mode: RunMode) -> DbResult<bool> {
        self.write(move |c| {
            c.execute(
                "UPDATE ai_run SET mode = ?2 WHERE id = ?1",
                params![id, enum_text(&mode)],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// Store the list of files sent to the engine (display only).
    pub async fn set_run_context_files(&self, id: i64, files: Vec<ContextFile>) -> DbResult<bool> {
        self.write(move |c| {
            c.execute(
                "UPDATE ai_run SET context_files = ?2 WHERE id = ?1",
                params![id, json_text(&files)?],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// `running -> done` with usage, session and summary. Returns whether the run moved.
    pub async fn set_run_done(&self, id: i64, d: RunDone) -> DbResult<bool> {
        self.write(move |c| {
            c.execute(
                "UPDATE ai_run SET state = 'done', finished_at = ?2, input_tokens = ?3, \
                 output_tokens = ?4, cache_read_tokens = ?5, cache_write_tokens = ?6, \
                 cost_usd = ?7, session_id = ?8, summary = ?9 \
                 WHERE id = ?1 AND state = 'running'",
                params![
                    id,
                    d.now.to_string(),
                    d.usage.input_tokens,
                    d.usage.output_tokens,
                    d.usage.cache_read_tokens,
                    d.usage.cache_write_tokens,
                    d.usage.cost_usd,
                    d.session_id,
                    d.summary,
                ],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// `queued | running -> failed` with the error kind and a redacted line.
    pub async fn set_run_failed(&self, id: i64, f: RunFailure) -> DbResult<bool> {
        self.write(move |c| {
            c.execute(
                "UPDATE ai_run SET state = 'failed', finished_at = ?2, error_kind = ?3, \
                 error = ?4, input_tokens = ?5, output_tokens = ?6, cache_read_tokens = ?7, \
                 cache_write_tokens = ?8, cost_usd = ?9, session_id = ?10 \
                 WHERE id = ?1 AND state IN ('queued', 'running')",
                params![
                    id,
                    f.now.to_string(),
                    enum_text(&f.kind),
                    f.error,
                    f.usage.input_tokens,
                    f.usage.output_tokens,
                    f.usage.cache_read_tokens,
                    f.usage.cache_write_tokens,
                    f.usage.cost_usd,
                    f.session_id,
                ],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// `queued | running -> cancelled`. Returns whether the run moved.
    pub async fn set_run_cancelled(
        &self,
        id: i64,
        kind: Option<ErrorKind>,
        error: Option<String>,
        now: Timestamp,
    ) -> DbResult<bool> {
        self.write(move |c| {
            c.execute(
                "UPDATE ai_run SET state = 'cancelled', finished_at = ?2, error_kind = ?3, \
                 error = ?4 WHERE id = ?1 AND state IN ('queued', 'running')",
                params![id, now.to_string(), kind.as_ref().map(enum_text), error],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// Hand-over (decision 120): put a `queued` or `running` run back in the queue
    /// on `to`, remembering the engine it came from. Returns whether it moved.
    pub async fn hand_over_run(
        &self,
        id: i64,
        to: EngineId,
        from: EngineId,
        model: Option<String>,
    ) -> DbResult<bool> {
        self.write(move |c| {
            c.execute(
                "UPDATE ai_run SET state = 'queued', started_at = NULL, engine = ?2, \
                 handed_over_from = ?3, model = ?4 \
                 WHERE id = ?1 AND state IN ('queued', 'running')",
                params![id, enum_text(&to), enum_text(&from), model],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// At prr start: every queued or running run becomes `cancelled` with
    /// `error_kind = restarted` (decision 124). Returns how many.
    pub async fn sweep_restarted_runs(&self, now: Timestamp) -> DbResult<usize> {
        self.write(move |c| {
            c.execute(
                "UPDATE ai_run SET state = 'cancelled', finished_at = ?1, \
                 error_kind = 'restarted', error = 'prr restarted' \
                 WHERE state IN ('queued', 'running')",
                [now.to_string()],
            )
        })
        .await
    }

    // findings

    /// Insert findings in one transaction; returns their ids in order. A file
    /// finding with lines (or a line finding without) fails the table CHECK.
    pub async fn insert_findings(&self, findings: Vec<NewFinding>) -> DbResult<Vec<i64>> {
        self.write(move |c| {
            let tx = c.transaction()?;
            let mut ids = Vec::with_capacity(findings.len());
            {
                let mut st = tx.prepare(
                    "INSERT INTO ai_finding (run_id, pr_key, path, side, anchor, start_line, \
                     end_line, severity, category, title, body, evidence, confidence, in_diff, \
                     created_at, updated_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15)",
                )?;
                for f in &findings {
                    st.execute(params![
                        f.run_id,
                        f.pr_key,
                        f.path,
                        side_text(Some(f.side)),
                        enum_text(&f.anchor),
                        f.start_line,
                        f.end_line,
                        enum_text(&f.severity),
                        enum_text(&f.category),
                        f.title,
                        f.body,
                        f.evidence,
                        f.confidence,
                        i64::from(f.in_diff),
                        f.now.to_string(),
                    ])?;
                    ids.push(tx.last_insert_rowid());
                }
            }
            tx.commit()?;
            Ok(ids)
        })
        .await
    }

    /// All findings of a PR, latest run first, then in insert order.
    pub async fn list_findings(&self, pr_key: &str) -> DbResult<Vec<AiFinding>> {
        let key = pr_key.to_owned();
        self.read(move |c| {
            let mut st = c.prepare(&format!(
                "{FINDING_SELECT} WHERE f.pr_key = ?1 ORDER BY f.run_id DESC, f.id ASC"
            ))?;
            st.query_map([key], finding_row)?.collect()
        })
        .await
    }

    /// The findings the rail shows (decision 135): like [`Self::list_findings`], but the
    /// open findings of a review that a newer finished review at the same head replaced
    /// are left out. Accepted and dismissed findings always stay.
    pub async fn list_visible_findings(&self, pr_key: &str) -> DbResult<Vec<AiFinding>> {
        let key = pr_key.to_owned();
        self.read(move |c| {
            let mut st = c.prepare(&format!(
                "{FINDING_SELECT} WHERE f.pr_key = ?1 AND (f.status != 'open' OR NOT EXISTS (\
                   SELECT 1 FROM ai_run r2 WHERE r2.pr_key = r.pr_key AND r2.head_sha = r.head_sha \
                   AND r2.kind = r.kind AND r2.state = 'done' AND r2.id > r.id)) \
                 ORDER BY f.run_id DESC, f.id ASC"
            ))?;
            st.query_map([key], finding_row)?.collect()
        })
        .await
    }

    pub async fn get_finding(&self, id: i64) -> DbResult<Option<AiFinding>> {
        self.read(move |c| {
            c.query_row(
                &format!("{FINDING_SELECT} WHERE f.id = ?1"),
                [id],
                finding_row,
            )
            .optional()
        })
        .await
    }

    /// Store a verify verdict. Returns whether the finding exists.
    pub async fn update_verified(
        &self,
        finding_id: i64,
        verdict: Verdict,
        note: Option<String>,
    ) -> DbResult<bool> {
        self.write(move |c| {
            c.execute(
                "UPDATE ai_finding SET verified = ?2, verify_note = ?3 WHERE id = ?1",
                params![finding_id, enum_text(&verdict), note],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// `open -> accepted`, linking the draft made from it. Returns whether it moved.
    pub async fn accept_finding(&self, id: i64, draft_id: i64, now: Timestamp) -> DbResult<bool> {
        self.write(move |c| {
            c.execute(
                "UPDATE ai_finding SET status = 'accepted', draft_id = ?2, updated_at = ?3 \
                 WHERE id = ?1 AND status = 'open'",
                params![id, draft_id, now.to_string()],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// `open -> dismissed` with a reason and optional note. Returns whether it moved.
    pub async fn dismiss_finding(
        &self,
        id: i64,
        reason: DismissReason,
        note: Option<String>,
        now: Timestamp,
    ) -> DbResult<bool> {
        self.write(move |c| {
            c.execute(
                "UPDATE ai_finding SET status = 'dismissed', dismiss_reason = ?2, \
                 dismiss_note = ?3, updated_at = ?4 WHERE id = ?1 AND status = 'open'",
                params![id, enum_text(&reason), note, now.to_string()],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// `dismissed -> open`, clearing reason and note. Returns whether it moved.
    pub async fn reopen_finding(&self, id: i64, now: Timestamp) -> DbResult<bool> {
        self.write(move |c| {
            c.execute(
                "UPDATE ai_finding SET status = 'open', dismiss_reason = NULL, \
                 dismiss_note = NULL, updated_at = ?2 WHERE id = ?1 AND status = 'dismissed'",
                params![id, now.to_string()],
            )
            .map(|n| n > 0)
        })
        .await
    }

    // chat

    pub async fn create_chat_session(
        &self,
        pr_key: &str,
        engine: EngineId,
        model: Option<String>,
        head_sha: &str,
        now: Timestamp,
    ) -> DbResult<ChatSession> {
        let (key, head) = (pr_key.to_owned(), head_sha.to_owned());
        self.write(move |c| {
            c.execute(
                "INSERT INTO chat_session (pr_key, engine, model, head_sha, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![key, enum_text(&engine), model, head, now.to_string()],
            )?;
            let id = c.last_insert_rowid();
            c.query_row(
                &format!("SELECT {SESSION_COLS} FROM chat_session WHERE id = ?1"),
                [id],
                session_row,
            )
        })
        .await
    }

    pub async fn get_chat_session(&self, id: i64) -> DbResult<Option<ChatSession>> {
        self.read(move |c| {
            c.query_row(
                &format!("SELECT {SESSION_COLS} FROM chat_session WHERE id = ?1"),
                [id],
                session_row,
            )
            .optional()
        })
        .await
    }

    /// Sessions of a PR, most recently used first.
    pub async fn list_chat_sessions(&self, pr_key: &str) -> DbResult<Vec<ChatSession>> {
        let key = pr_key.to_owned();
        self.read(move |c| {
            let mut st = c.prepare(&format!(
                "SELECT {SESSION_COLS} FROM chat_session WHERE pr_key = ?1 \
                 ORDER BY updated_at DESC, id DESC"
            ))?;
            st.query_map([key], session_row)?.collect()
        })
        .await
    }

    pub async fn set_chat_engine_session(
        &self,
        id: i64,
        engine_session_id: &str,
        now: Timestamp,
    ) -> DbResult<bool> {
        let sid = engine_session_id.to_owned();
        self.write(move |c| {
            c.execute(
                "UPDATE chat_session SET engine_session_id = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, sid, now.to_string()],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// Set (or clear with `None`) the context dir and the head it was built from.
    pub async fn set_chat_context_dir(
        &self,
        id: i64,
        context_dir: Option<String>,
        head_sha: &str,
        now: Timestamp,
    ) -> DbResult<bool> {
        let head = head_sha.to_owned();
        self.write(move |c| {
            c.execute(
                "UPDATE chat_session SET context_dir = ?2, head_sha = ?3, updated_at = ?4 \
                 WHERE id = ?1",
                params![id, context_dir, head, now.to_string()],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// Store Claude's running total cost, the baseline for the next turn's delta.
    pub async fn set_chat_cost_baseline(
        &self,
        id: i64,
        total_cost_usd: f64,
        now: Timestamp,
    ) -> DbResult<bool> {
        self.write(move |c| {
            c.execute(
                "UPDATE chat_session SET last_total_cost_usd = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, total_cost_usd, now.to_string()],
            )
            .map(|n| n > 0)
        })
        .await
    }

    /// Insert a message and mark its session as used (the 7 day clock, decision 122).
    pub async fn insert_chat_message(&self, m: NewChatMessage) -> DbResult<ChatMessage> {
        self.write(move |c| {
            let tx = c.transaction()?;
            let now = m.now.to_string();
            let (sel_path, sel_side, sel_start, sel_end) = match &m.selection {
                Some(s) => (
                    Some(s.path.clone()),
                    side_text(Some(s.side)),
                    Some(s.start_line),
                    Some(s.end_line),
                ),
                None => (None, None, None, None),
            };
            let tools = m.tools.as_ref().map(json_text).transpose()?;
            tx.execute(
                "INSERT INTO chat_message (session_id, role, content, sel_path, sel_side, \
                 sel_start, sel_end, finding_id, run_id, tools, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    m.session_id,
                    enum_text(&m.role),
                    m.content,
                    sel_path,
                    sel_side,
                    sel_start,
                    sel_end,
                    m.finding_id,
                    m.run_id,
                    tools,
                    now,
                ],
            )?;
            let id = tx.last_insert_rowid();
            tx.execute(
                "UPDATE chat_session SET updated_at = ?2 WHERE id = ?1",
                params![m.session_id, now],
            )?;
            let row = tx.query_row(
                &format!("SELECT {MESSAGE_COLS} FROM chat_message WHERE id = ?1"),
                [id],
                message_row,
            )?;
            tx.commit()?;
            Ok(row)
        })
        .await
    }

    pub async fn get_chat_message(&self, id: i64) -> DbResult<Option<ChatMessage>> {
        self.read(move |c| {
            c.query_row(
                &format!("SELECT {MESSAGE_COLS} FROM chat_message WHERE id = ?1"),
                [id],
                message_row,
            )
            .optional()
        })
        .await
    }

    /// Messages of a session in order.
    pub async fn list_chat_messages(&self, session_id: i64) -> DbResult<Vec<ChatMessage>> {
        self.read(move |c| {
            let mut st = c.prepare(&format!(
                "SELECT {MESSAGE_COLS} FROM chat_message WHERE session_id = ?1 ORDER BY id"
            ))?;
            st.query_map([session_id], message_row)?.collect()
        })
        .await
    }

    /// Delete a session and its messages; its runs stay (decision 109).
    pub async fn delete_chat_session(&self, id: i64) -> DbResult<bool> {
        self.write(move |c| {
            c.execute("DELETE FROM chat_session WHERE id = ?1", [id])
                .map(|n| n > 0)
        })
        .await
    }

    /// Sessions that still hold a context dir and were last used before `cutoff`.
    pub async fn chat_sessions_with_stale_context(
        &self,
        cutoff: Timestamp,
    ) -> DbResult<Vec<ChatSession>> {
        self.read(move |c| {
            let mut st = c.prepare(&format!(
                "SELECT {SESSION_COLS} FROM chat_session WHERE context_dir IS NOT NULL \
                 AND julianday(updated_at) < julianday(?1) ORDER BY id"
            ))?;
            st.query_map([cutoff.to_string()], session_row)?.collect()
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write::NewDraft;
    use crate::write::{DraftOrigin, DraftSubject};

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    #[test]
    fn stored_summary_round_trips_and_reads_plain_text() {
        let concerns = vec!["one".to_owned(), "two".to_owned()];
        let files = vec![vec!["a.rs".to_owned()], vec![]];
        let intent = Intent {
            verdict: IntentVerdict::More,
            note: "n".into(),
        };
        let got = StoredSummary::decode(&StoredSummary::encode(
            "text",
            &concerns,
            &files,
            Some(&intent),
        ));
        assert_eq!(got.text, "text");
        assert_eq!(got.concerns, concerns);
        assert_eq!(got.concern_files, files);
        assert_eq!(got.intent, Some(intent));
        let old = StoredSummary::decode("looks fine");
        assert_eq!((old.text.as_str(), old.concerns.len()), ("looks fine", 0));
        // a row written before decision 144
        let m5 = StoredSummary::decode(r#"{"text":"t","concerns":["c"]}"#);
        assert_eq!(
            (m5.concerns.len(), m5.concern_files.len(), m5.intent),
            (1, 0, None)
        );
    }

    fn new_run(pr: &str, head: &str, kind: RunKind) -> NewRun {
        NewRun {
            pr_key: pr.into(),
            head_sha: head.into(),
            engine: EngineId::ClaudeCode,
            model: None,
            kind,
            priority: 1,
            chat_session_id: None,
            retry_of: None,
            handed_over_from: None,
            now: ts("2026-12-10T10:00:00Z"),
        }
    }

    fn new_finding(run_id: i64, pr: &str) -> NewFinding {
        NewFinding {
            run_id,
            pr_key: pr.into(),
            path: "src/a.rs".into(),
            side: DiffSide::Right,
            anchor: Anchor::Line,
            start_line: Some(3),
            end_line: Some(5),
            severity: Severity::High,
            category: Category::ErrorHandling,
            title: "t".into(),
            body: "b".into(),
            evidence: "e".into(),
            confidence: 0.8,
            in_diff: true,
            now: ts("2026-12-10T10:05:00Z"),
        }
    }

    fn done() -> RunDone {
        RunDone {
            usage: RunUsage {
                input_tokens: Some(10),
                output_tokens: Some(20),
                cache_read_tokens: Some(30),
                cache_write_tokens: Some(40),
                cost_usd: Some(0.25),
            },
            session_id: Some("sess-1".into()),
            summary: Some("looks fine".into()),
            now: ts("2026-12-10T10:10:00Z"),
        }
    }

    async fn draft(db: &Db, pr: &str) -> i64 {
        db.insert_draft(NewDraft {
            pr_key: pr.into(),
            subject: DraftSubject::Line,
            path: "src/a.rs".into(),
            side: Some(DiffSide::Right),
            line: Some(5),
            start_line: None,
            start_side: None,
            body: "x".into(),
            origin: DraftOrigin::Ai,
            finding_id: None,
            head_sha: "h1".into(),
            now: ts("2026-12-10T10:06:00Z"),
        })
        .await
        .unwrap()
        .id
    }

    #[test]
    fn wire_names() {
        fn j<T: Serialize>(v: &T) -> String {
            serde_json::to_string(v).unwrap()
        }
        assert_eq!(j(&EngineId::ClaudeCode), "\"claude-code\"");
        assert_eq!(j(&EngineId::Codex), "\"codex\"");
        assert_eq!(j(&Category::ErrorHandling), "\"error-handling\"");
        assert_eq!(j(&DismissReason::HandledElsewhere), "\"handled-elsewhere\"");
        assert_eq!(j(&ErrorKind::InvalidOutput), "\"invalid_output\"");
        assert_eq!(j(&ErrorKind::Restarted), "\"restarted\"");
        assert!(serde_json::from_str::<EngineId>("\"gpt\"").is_err());
        assert!(DismissReason::Other.needs_note());
        assert!(!DismissReason::Duplicate.needs_note());
    }

    #[tokio::test]
    async fn migration_up_on_a_v4_db() {
        use rusqlite_migration::{M, Migrations};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prr.db");
        {
            let mut c = rusqlite::Connection::open(&path).unwrap();
            Migrations::new(vec![
                M::up(include_str!("../migrations/V1__init.sql")),
                M::up(include_str!("../migrations/V2__review.sql")),
                M::up(include_str!("../migrations/V3__write.sql")),
                M::up(include_str!("../migrations/V4__bitbucket.sql")),
            ])
            .to_latest(&mut c)
            .unwrap();
            let v: i64 = c
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(v, 4);
            c.execute(
                "INSERT INTO setting (key, value) VALUES ('theme', '\"github\"')",
                [],
            )
            .unwrap();
        }
        let db = Db::open(&path).await.unwrap();
        assert_eq!(db.schema_version().await.unwrap(), 10);
        assert_eq!(
            db.get_setting("theme").await.unwrap(),
            Some(serde_json::json!("github"))
        );
        let run = db
            .insert_run(new_run("gh:o/r#1", "h1", RunKind::Review))
            .await
            .unwrap();
        assert_eq!(run.state, RunState::Queued);
    }

    #[tokio::test]
    async fn run_mode_defaults_to_api_and_updates() {
        let db = Db::open_in_memory().await.unwrap();
        let run = db
            .insert_run(new_run("gh:o/r#1", "h1", RunKind::Review))
            .await
            .unwrap();
        assert_eq!(run.mode, RunMode::Api);
        assert!(db.update_run_mode(run.id, RunMode::Checkout).await.unwrap());
        let got = db.get_run(run.id).await.unwrap().unwrap();
        assert_eq!(got.mode, RunMode::Checkout);
        assert_eq!(AiJobSummary::from(&got).mode, RunMode::Checkout);
        assert!(!db.update_run_mode(9999, RunMode::Api).await.unwrap());
    }

    #[tokio::test]
    async fn run_lifecycle_and_queries() {
        let db = Db::open_in_memory().await.unwrap();
        let mut n = new_run("gh:o/r#1", "h1", RunKind::Review);
        n.model = Some("opus".into());
        let run = db.insert_run(n).await.unwrap();
        assert_eq!(run.state, RunState::Queued);
        assert_eq!(run.model.as_deref(), Some("opus"));
        assert_eq!(run.queued_at, ts("2026-12-10T10:00:00Z"));
        assert!(db.active_review_exists("gh:o/r#1", "h1").await.unwrap());
        assert!(!db.active_review_exists("gh:o/r#1", "h2").await.unwrap());
        assert!(
            db.latest_done_review("gh:o/r#1", "h1")
                .await
                .unwrap()
                .is_none()
        );

        // done needs running first
        assert!(!db.set_run_done(run.id, done()).await.unwrap());
        assert!(
            db.set_run_running(run.id, ts("2026-12-10T10:01:00Z"))
                .await
                .unwrap()
        );
        assert!(
            !db.set_run_running(run.id, ts("2026-12-10T10:01:00Z"))
                .await
                .unwrap()
        );
        let files = vec![ContextFile {
            path: "a.rs".into(),
            bytes: 12,
            side: "head".into(),
            masked: 1,
        }];
        db.set_run_context_files(run.id, files.clone())
            .await
            .unwrap();
        assert!(db.set_run_done(run.id, done()).await.unwrap());
        let got = db.get_run(run.id).await.unwrap().unwrap();
        assert_eq!(got.state, RunState::Done);
        assert_eq!(got.started_at, Some(ts("2026-12-10T10:01:00Z")));
        assert_eq!(got.finished_at, Some(ts("2026-12-10T10:10:00Z")));
        assert_eq!(got.usage, done().usage);
        assert_eq!(got.session_id.as_deref(), Some("sess-1"));
        assert_eq!(got.summary.as_deref(), Some("looks fine"));
        assert_eq!(got.context_files, Some(files));
        assert!(!db.active_review_exists("gh:o/r#1", "h1").await.unwrap());
        assert_eq!(
            db.latest_done_review("gh:o/r#1", "h1")
                .await
                .unwrap()
                .unwrap()
                .id,
            run.id
        );
        assert!(db.get_run(999).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn failed_cancelled_and_retry() {
        let db = Db::open_in_memory().await.unwrap();
        let a = db
            .insert_run(new_run("gh:o/r#1", "h1", RunKind::Review))
            .await
            .unwrap();
        db.set_run_running(a.id, ts("2026-12-10T10:01:00Z"))
            .await
            .unwrap();
        let f = RunFailure {
            kind: ErrorKind::Limit,
            error: "usage limit".into(),
            usage: RunUsage::default(),
            session_id: None,
            now: ts("2026-12-10T10:02:00Z"),
        };
        assert!(db.set_run_failed(a.id, f.clone()).await.unwrap());
        assert!(!db.set_run_failed(a.id, f).await.unwrap(), "already failed");
        let got = db.get_run(a.id).await.unwrap().unwrap();
        assert_eq!(got.state, RunState::Failed);
        assert_eq!(got.error_kind, Some(ErrorKind::Limit));
        assert_eq!(got.error.as_deref(), Some("usage limit"));

        // the failed run no longer blocks a retry at the same head
        let mut r = new_run("gh:o/r#1", "h1", RunKind::Review);
        r.retry_of = Some(a.id);
        r.handed_over_from = Some(EngineId::Codex);
        let b = db.insert_run(r).await.unwrap();
        assert_eq!(b.retry_of, Some(a.id));
        assert_eq!(b.handed_over_from, Some(EngineId::Codex));
        assert!(
            db.set_run_cancelled(
                b.id,
                Some(ErrorKind::Cancelled),
                None,
                ts("2026-12-10T10:03:00Z")
            )
            .await
            .unwrap()
        );
        let got = db.get_run(b.id).await.unwrap().unwrap();
        assert_eq!(got.state, RunState::Cancelled);
        assert_eq!(got.error_kind, Some(ErrorKind::Cancelled));
        assert!(
            !db.set_run_cancelled(b.id, None, None, ts("2026-12-10T10:04:00Z"))
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn list_runs_filters_and_pages_newest_first() {
        let db = Db::open_in_memory().await.unwrap();
        for i in 0..5 {
            let mut n = new_run(
                if i % 2 == 0 { "gh:o/r#1" } else { "gh:o/r#2" },
                &format!("h{i}"),
                RunKind::Review,
            );
            n.now = ts(&format!("2026-12-10T10:0{i}:00Z"));
            db.insert_run(n).await.unwrap();
        }
        let all = db.list_runs(RunFilter::default(), 100, 0).await.unwrap();
        assert_eq!(
            all.iter().map(|r| r.head_sha.as_str()).collect::<Vec<_>>(),
            ["h4", "h3", "h2", "h1", "h0"]
        );
        let page = db.list_runs(RunFilter::default(), 2, 2).await.unwrap();
        assert_eq!(
            page.iter().map(|r| r.head_sha.as_str()).collect::<Vec<_>>(),
            ["h2", "h1"]
        );
        db.set_run_running(all[0].id, ts("2026-12-10T11:00:00Z"))
            .await
            .unwrap();
        let running = db
            .list_runs(
                RunFilter {
                    state: Some(RunState::Running),
                    pr_key: None,
                },
                100,
                0,
            )
            .await
            .unwrap();
        assert_eq!(running.len(), 1);
        let pr2 = db
            .list_runs(
                RunFilter {
                    state: Some(RunState::Queued),
                    pr_key: Some("gh:o/r#2".into()),
                },
                100,
                0,
            )
            .await
            .unwrap();
        assert_eq!(pr2.len(), 2);
    }

    #[tokio::test]
    async fn unique_index_one_active_review_per_head() {
        let db = Db::open_in_memory().await.unwrap();
        db.insert_run(new_run("gh:o/r#1", "h1", RunKind::Review))
            .await
            .unwrap();
        assert!(
            db.insert_run(new_run("gh:o/r#1", "h1", RunKind::Review))
                .await
                .is_err()
        );
        // other head, other PR and chat runs are fine
        db.insert_run(new_run("gh:o/r#1", "h2", RunKind::Review))
            .await
            .unwrap();
        db.insert_run(new_run("gh:o/r#2", "h1", RunKind::Review))
            .await
            .unwrap();
        db.insert_run(new_run("gh:o/r#1", "h1", RunKind::Chat))
            .await
            .unwrap();
        db.insert_run(new_run("gh:o/r#1", "h1", RunKind::Chat))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn runs_today_count() {
        let db = Db::open_in_memory().await.unwrap();
        for (i, at) in [
            "2026-12-09T23:59:59Z",
            "2026-12-10T00:00:00Z",
            "2026-12-10T09:30:00Z",
        ]
        .iter()
        .enumerate()
        {
            let mut n = new_run("gh:o/r#1", &format!("h{i}"), RunKind::Review);
            n.now = ts(at);
            db.insert_run(n).await.unwrap();
        }
        assert_eq!(
            db.count_runs_since(ts("2026-12-10T00:00:00Z"))
                .await
                .unwrap(),
            2
        );
        assert_eq!(
            db.count_runs_since(ts("2026-12-11T00:00:00Z"))
                .await
                .unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn restart_sweep_cancels_queued_and_running() {
        let db = Db::open_in_memory().await.unwrap();
        let q = db
            .insert_run(new_run("gh:o/r#1", "h1", RunKind::Review))
            .await
            .unwrap();
        let r = db
            .insert_run(new_run("gh:o/r#1", "h2", RunKind::Review))
            .await
            .unwrap();
        let d = db
            .insert_run(new_run("gh:o/r#1", "h3", RunKind::Review))
            .await
            .unwrap();
        db.set_run_running(r.id, ts("2026-12-10T10:01:00Z"))
            .await
            .unwrap();
        db.set_run_running(d.id, ts("2026-12-10T10:01:00Z"))
            .await
            .unwrap();
        db.set_run_done(d.id, done()).await.unwrap();
        let now = ts("2026-12-10T12:00:00Z");
        assert_eq!(db.sweep_restarted_runs(now).await.unwrap(), 2);
        for id in [q.id, r.id] {
            let got = db.get_run(id).await.unwrap().unwrap();
            assert_eq!(got.state, RunState::Cancelled);
            assert_eq!(got.error_kind, Some(ErrorKind::Restarted));
            assert_eq!(got.error.as_deref(), Some("prr restarted"));
            assert_eq!(got.finished_at, Some(now));
        }
        assert_eq!(
            db.get_run(d.id).await.unwrap().unwrap().state,
            RunState::Done
        );
        assert_eq!(db.sweep_restarted_runs(now).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn findings_insert_list_get() {
        let db = Db::open_in_memory().await.unwrap();
        let mut n = new_run("gh:o/r#1", "h1", RunKind::Review);
        n.model = Some("opus".into());
        let r1 = db.insert_run(n).await.unwrap();
        let r2 = db
            .insert_run(new_run("gh:o/r#1", "h2", RunKind::Review))
            .await
            .unwrap();
        let mut file = new_finding(r1.id, "gh:o/r#1");
        file.anchor = Anchor::File;
        file.start_line = None;
        file.end_line = None;
        file.in_diff = false;
        let ids = db
            .insert_findings(vec![
                new_finding(r1.id, "gh:o/r#1"),
                file,
                new_finding(r2.id, "gh:o/r#1"),
            ])
            .await
            .unwrap();
        assert_eq!(ids.len(), 3);
        let list = db.list_findings("gh:o/r#1").await.unwrap();
        assert_eq!(
            list.iter().map(|f| f.id).collect::<Vec<_>>(),
            [ids[2], ids[0], ids[1]],
            "latest run first"
        );
        assert_eq!(list[0].run_head_sha, "h2");
        assert_eq!(list[1].run_model.as_deref(), Some("opus"));
        assert_eq!(list[1].run_engine, EngineId::ClaudeCode);
        assert_eq!(list[1].category, Category::ErrorHandling);
        assert_eq!(list[1].side, DiffSide::Right);
        assert_eq!(list[1].status, FindingStatus::Open);
        assert!(list[1].in_diff);
        let f = db.get_finding(ids[1]).await.unwrap().unwrap();
        assert_eq!(f.anchor, Anchor::File);
        assert_eq!((f.start_line, f.end_line), (None, None));
        assert!(!f.in_diff);
        assert!(db.list_findings("gh:o/r#9").await.unwrap().is_empty());
        assert!(db.get_finding(999).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn file_finding_check_rejects_lines() {
        let db = Db::open_in_memory().await.unwrap();
        let run = db
            .insert_run(new_run("gh:o/r#1", "h1", RunKind::Review))
            .await
            .unwrap();
        let mut bad_file = new_finding(run.id, "gh:o/r#1");
        bad_file.anchor = Anchor::File; // keeps lines 3..5
        assert!(db.insert_findings(vec![bad_file]).await.is_err());
        let mut bad_line = new_finding(run.id, "gh:o/r#1");
        bad_line.start_line = None;
        bad_line.end_line = None;
        assert!(db.insert_findings(vec![bad_line]).await.is_err());
        // a failed batch inserts nothing
        let ok = new_finding(run.id, "gh:o/r#1");
        let mut bad = new_finding(run.id, "gh:o/r#1");
        bad.confidence = 1.5;
        assert!(db.insert_findings(vec![ok, bad]).await.is_err());
        assert!(db.list_findings("gh:o/r#1").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn accept_dismiss_reopen() {
        let db = Db::open_in_memory().await.unwrap();
        let run = db
            .insert_run(new_run("gh:o/r#1", "h1", RunKind::Review))
            .await
            .unwrap();
        let ids = db
            .insert_findings(vec![
                new_finding(run.id, "gh:o/r#1"),
                new_finding(run.id, "gh:o/r#1"),
            ])
            .await
            .unwrap();
        let now = ts("2026-12-10T11:00:00Z");

        let d = draft(&db, "gh:o/r#1").await;
        assert!(db.accept_finding(ids[0], d, now).await.unwrap());
        let f = db.get_finding(ids[0]).await.unwrap().unwrap();
        assert_eq!(f.status, FindingStatus::Accepted);
        assert_eq!(f.draft_id, Some(d));
        assert_eq!(f.updated_at, now);
        assert!(!db.accept_finding(ids[0], d, now).await.unwrap());

        assert!(
            db.dismiss_finding(ids[1], DismissReason::Other, Some("because".into()), now)
                .await
                .unwrap()
        );
        let f = db.get_finding(ids[1]).await.unwrap().unwrap();
        assert_eq!(f.status, FindingStatus::Dismissed);
        assert_eq!(f.dismiss_reason, Some(DismissReason::Other));
        assert_eq!(f.dismiss_note.as_deref(), Some("because"));
        assert!(
            !db.dismiss_finding(ids[1], DismissReason::Duplicate, None, now)
                .await
                .unwrap()
        );

        assert!(db.reopen_finding(ids[1], now).await.unwrap());
        let f = db.get_finding(ids[1]).await.unwrap().unwrap();
        assert_eq!(f.status, FindingStatus::Open);
        assert_eq!((f.dismiss_reason, f.dismiss_note), (None, None));
        assert!(!db.reopen_finding(ids[1], now).await.unwrap());
    }

    #[tokio::test]
    async fn deleting_the_draft_reopens_the_finding() {
        let db = Db::open_in_memory().await.unwrap();
        let run = db
            .insert_run(new_run("gh:o/r#1", "h1", RunKind::Review))
            .await
            .unwrap();
        let ids = db
            .insert_findings(vec![
                new_finding(run.id, "gh:o/r#1"),
                new_finding(run.id, "gh:o/r#1"),
            ])
            .await
            .unwrap();
        let d0 = draft(&db, "gh:o/r#1").await;
        let d1 = draft(&db, "gh:o/r#1").await;
        // an old instant, so the trigger's real clock is later
        let now = ts("2020-01-01T00:00:00Z");
        db.accept_finding(ids[0], d0, now).await.unwrap();
        db.accept_finding(ids[1], d1, now).await.unwrap();

        assert!(db.delete_draft("gh:o/r#1", d0).await.unwrap());
        let f = db.get_finding(ids[0]).await.unwrap().unwrap();
        assert_eq!(f.status, FindingStatus::Open);
        assert_eq!(f.draft_id, None);
        assert!(f.updated_at > now, "trigger bumps updated_at");
        // the other finding keeps its draft
        let f = db.get_finding(ids[1]).await.unwrap().unwrap();
        assert_eq!(f.status, FindingStatus::Accepted);
        assert_eq!(f.draft_id, Some(d1));
    }

    #[tokio::test]
    async fn chat_sessions_messages_and_delete() {
        let db = Db::open_in_memory().await.unwrap();
        let t0 = ts("2026-12-01T10:00:00Z");
        let s = db
            .create_chat_session("gh:o/r#1", EngineId::Codex, Some("m".into()), "h1", t0)
            .await
            .unwrap();
        assert_eq!(s.engine, EngineId::Codex);
        assert_eq!(s.engine_session_id, None);
        assert_eq!(db.get_chat_session(s.id).await.unwrap().unwrap(), s);
        assert!(db.get_chat_session(999).await.unwrap().is_none());
        let s2 = db
            .create_chat_session(
                "gh:o/r#1",
                EngineId::ClaudeCode,
                None,
                "h1",
                ts("2026-12-02T10:00:00Z"),
            )
            .await
            .unwrap();
        db.create_chat_session("gh:o/r#2", EngineId::Codex, None, "h1", t0)
            .await
            .unwrap();
        let list = db.list_chat_sessions("gh:o/r#1").await.unwrap();
        assert_eq!(
            list.iter().map(|x| x.id).collect::<Vec<_>>(),
            [s2.id, s.id],
            "most recent first"
        );

        let t1 = ts("2026-12-03T10:00:00Z");
        assert!(db.set_chat_engine_session(s.id, "thr-1", t1).await.unwrap());
        assert!(
            db.set_chat_context_dir(s.id, Some("/tmp/ctx".into()), "h2", t1)
                .await
                .unwrap()
        );
        assert!(db.set_chat_cost_baseline(s.id, 1.5, t1).await.unwrap());
        let got = db.get_chat_session(s.id).await.unwrap().unwrap();
        assert_eq!(got.engine_session_id.as_deref(), Some("thr-1"));
        assert_eq!(got.context_dir.as_deref(), Some("/tmp/ctx"));
        assert_eq!(got.head_sha, "h2");
        assert_eq!(got.last_total_cost_usd, Some(1.5));
        assert_eq!(got.updated_at, t1);

        // messages, with and without selection and tools
        let run = db
            .insert_run(new_run("gh:o/r#1", "h1", RunKind::Chat))
            .await
            .unwrap();
        let t2 = ts("2026-12-04T10:00:00Z");
        let m1 = db
            .insert_chat_message(NewChatMessage {
                session_id: s.id,
                role: ChatRole::User,
                content: "why?".into(),
                selection: Some(ChatSelection {
                    path: "a.rs".into(),
                    side: DiffSide::Left,
                    start_line: 2,
                    end_line: 4,
                }),
                finding_id: None,
                run_id: None,
                tools: None,
                now: t2,
            })
            .await
            .unwrap();
        let m2 = db
            .insert_chat_message(NewChatMessage {
                session_id: s.id,
                role: ChatRole::Assistant,
                content: "because".into(),
                selection: None,
                finding_id: None,
                run_id: Some(run.id),
                tools: Some(vec!["Read a.rs".into()]),
                now: t2,
            })
            .await
            .unwrap();
        let msgs = db.list_chat_messages(s.id).await.unwrap();
        assert_eq!(msgs, vec![m1.clone(), m2.clone()]);
        assert_eq!(m1.selection.as_ref().unwrap().side, DiffSide::Left);
        assert_eq!(m2.tools, Some(vec!["Read a.rs".to_owned()]));
        assert_eq!(
            db.get_chat_session(s.id).await.unwrap().unwrap().updated_at,
            t2,
            "a message marks the session used"
        );

        // delete: messages go, the run stays with its link cleared
        let mut linked = new_run("gh:o/r#1", "h9", RunKind::Chat);
        linked.chat_session_id = Some(s.id);
        let lr = db.insert_run(linked).await.unwrap();
        assert!(db.delete_chat_session(s.id).await.unwrap());
        assert!(!db.delete_chat_session(s.id).await.unwrap());
        assert!(db.list_chat_messages(s.id).await.unwrap().is_empty());
        let lr = db.get_run(lr.id).await.unwrap().unwrap();
        assert_eq!(lr.chat_session_id, None);
        assert!(db.get_run(run.id).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn stale_context_sessions() {
        let db = Db::open_in_memory().await.unwrap();
        let old = db
            .create_chat_session(
                "gh:o/r#1",
                EngineId::ClaudeCode,
                None,
                "h1",
                ts("2026-12-01T00:00:00Z"),
            )
            .await
            .unwrap();
        let new = db
            .create_chat_session(
                "gh:o/r#1",
                EngineId::ClaudeCode,
                None,
                "h1",
                ts("2026-12-09T00:00:00Z"),
            )
            .await
            .unwrap();
        let cleared = db
            .create_chat_session(
                "gh:o/r#1",
                EngineId::ClaudeCode,
                None,
                "h1",
                ts("2026-12-01T00:00:00Z"),
            )
            .await
            .unwrap();
        let t = ts("2026-12-09T00:00:00Z");
        for id in [old.id, new.id] {
            db.set_chat_context_dir(id, Some(format!("/ctx/{id}")), "h1", t)
                .await
                .unwrap();
        }
        // `old` was touched at t by the call above; reset its clock with a message-less edit
        db.write(move |c| {
            c.execute(
                "UPDATE chat_session SET updated_at = '2026-12-01T00:00:00Z' WHERE id = ?1",
                [old.id],
            )
        })
        .await
        .unwrap();
        let stale = db
            .chat_sessions_with_stale_context(ts("2026-12-03T00:00:00Z"))
            .await
            .unwrap();
        assert_eq!(stale.iter().map(|s| s.id).collect::<Vec<_>>(), [old.id]);
        assert!(!stale.iter().any(|s| s.id == cleared.id));
    }

    #[tokio::test]
    async fn update_verified_sets_verdict() {
        let db = Db::open_in_memory().await.unwrap();
        let run = db
            .insert_run(new_run("gh:o/r#1", "h1", RunKind::Review))
            .await
            .unwrap();
        let ids = db
            .insert_findings(vec![new_finding(run.id, "gh:o/r#1")])
            .await
            .unwrap();
        assert_eq!(
            db.get_finding(ids[0]).await.unwrap().unwrap().verified,
            None
        );
        assert!(
            db.update_verified(ids[0], Verdict::Unsure, Some("see line 4".into()))
                .await
                .unwrap()
        );
        let f = db.get_finding(ids[0]).await.unwrap().unwrap();
        assert_eq!(f.verified, Some(Verdict::Unsure));
        assert_eq!(f.verify_note.as_deref(), Some("see line 4"));
        assert!(!db.update_verified(999, Verdict::Valid, None).await.unwrap());
        let v = db
            .insert_run(new_run("gh:o/r#1", "h1", RunKind::Verify))
            .await
            .unwrap();
        assert_eq!(v.kind, RunKind::Verify);
    }
}
