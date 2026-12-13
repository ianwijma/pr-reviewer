//! AI job service (M5 spec section 8): `AiCtx`, the run pipeline, cancel, retry,
//! pause, limit and hand-over, banners, SSE events and the in-memory log ring.
//!
//! Lifecycle of a review run: `start_reviews` inserts a `queued` row and puts it in
//! the in-memory [`Queue`]; the scheduler starts it when the caps and pauses allow;
//! the pipeline builds the context, streams the engine, validates and stores the
//! findings, and always deletes the context dir. Chat jobs come in through
//! [`AiCtx::enqueue_chat`]; their context dir belongs to the caller (spec 10).
//!
//! Events go out through an [`EventSink`] (in the server: `SyncCtx::emit`).
//! AI banners are emitted as events and also kept in [`AiCtx::banners`], because
//! the sync scheduler owns the single replayed banner slot and clears it every cycle.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures_util::StreamExt;
use jiff::{Timestamp, Zoned};
use prr_ai::claude::ClaudeEngine;
use prr_ai::codex::CodexEngine;
use prr_ai::schema::{
    ClusterSummaryOutput, DraftSummaryOutput, PromptMeta, RawIntentVerdict, RawVerdict,
    ReviewOutput, VerifyOutput, cluster_summary_prompt, cluster_summary_schema,
    draft_summary_prompt, draft_summary_schema, fix_json_message, review_prompt, review_schema,
    verify_prompt, verify_schema,
};
use prr_ai::validate::{self, PrFile, PrFiles};
use prr_ai::{
    Detect, Engine, EngineEvent, EngineJob, EngineSetup, JobKind, ModelOption, PathCandidate, Usage,
};
use prr_core::ai::{
    AiFinding, AiJobSummary, AiRun, Anchor, Category, EngineId, ErrorKind, FindingStatus,
    NewFinding, NewRun, RunDone, RunFailure, RunKind, RunMode, RunState, RunUsage, Severity,
    Verdict,
};
use prr_core::cluster::{ClusterInput, bump_info, choose_representative};
use prr_core::db::Db;
use prr_core::model::{BannerKind, PrDetail, PrRef, PrSummary, ServerEvent};
use prr_core::review::{DiffSide, FileStatus};
use prr_core::secrets::SecretStore;
use prr_core::settings::{AiEngineSetup, AiSettings, Settings};
use prr_forge::ForgeAdapter;
use serde::Serialize;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use ts_rs::TS;

use super::context::{self, ContextPr, ContextPrFiles};
use super::queue::{
    Entry, PRIORITY_CHAT, PRIORITY_LIST, PRIORITY_OPEN_PR, PRIORITY_PREVIEW, Pause, PauseReason,
    Pauses, Queue,
};
use super::secrets;
use crate::checkout::WorktreeManager;
use crate::checkout::wiring::{self, Placed};
use crate::factory::Adapters;
use crate::review::parse_pr_key;

/// Lines kept per run in memory (spec 8).
pub const LOG_RING_LINES: usize = 500;
/// Runs whose log is kept in memory; older ones are evicted.
const LOG_RUNS_KEPT: usize = 200;
/// `AiJobLog` events per second per job.
const LOG_EVENTS_PER_SECOND: u32 = 10;
/// Longest error line stored on a run.
const ERROR_LINE_MAX: usize = 300;

/// Where server events go.
pub type EventSink = Arc<dyn Fn(ServerEvent) + Send + Sync>;

// ---- errors ----

#[derive(Debug)]
pub enum AiError {
    /// No such job or pull request.
    NotFound(String),
    /// The request cannot be done in the current state.
    Invalid(String),
    Internal(String),
}

impl std::fmt::Display for AiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AiError::NotFound(m) | AiError::Invalid(m) | AiError::Internal(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for AiError {}

fn internal(e: impl std::fmt::Display) -> AiError {
    AiError::Internal(e.to_string())
}

// ---- loading a pull request ----

/// A pull request and the adapter to read its files through.
pub struct LoadedPr {
    pub adapter: Arc<dyn ForgeAdapter>,
    pub detail: PrDetail,
}

/// Resolves a PR key to its adapter and current detail. Replaced in tests.
#[async_trait]
pub trait PrLoader: Send + Sync {
    async fn load(&self, pr_key: &str) -> Result<LoadedPr, AiError>;
}

/// The production loader: the account of the PR's forge, its shared adapter, `get_pr`.
pub struct ForgeLoader {
    db: Db,
    secrets: Arc<dyn SecretStore>,
    adapters: Arc<Adapters>,
}

impl ForgeLoader {
    pub fn new(db: Db, secrets: Arc<dyn SecretStore>, adapters: Arc<Adapters>) -> Self {
        Self {
            db,
            secrets,
            adapters,
        }
    }
}

#[async_trait]
impl PrLoader for ForgeLoader {
    async fn load(&self, pr_key: &str) -> Result<LoadedPr, AiError> {
        let pr =
            parse_pr_key(pr_key).ok_or_else(|| AiError::NotFound("no such pull request".into()))?;
        let account = self
            .db
            .list_accounts()
            .await
            .map_err(internal)?
            .into_iter()
            .find(|a| a.forge == pr.forge.as_str() && a.host == pr.host)
            .ok_or_else(|| AiError::NotFound("no account for this pull request".into()))?;
        let adapter = self
            .adapters
            .for_account(self.secrets.as_ref(), &account)
            .map_err(|e| AiError::Invalid(e.to_string()))?;
        let detail = adapter
            .get_pr(&pr)
            .await
            .map_err(|e| AiError::Invalid(e.to_string()))?;
        Ok(LoadedPr { adapter, detail })
    }
}

/// Key of the per-repo rules setting: `<forge>:<owner>/<repo>`, like the connect screen's selection key.
pub fn repo_key(pr: &PrRef) -> String {
    format!("{}:{}/{}", pr.forge, pr.owner, pr.repo)
}

// ---- public request and answer types ----

/// Where a review was started; sets the priority (spec 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Origin {
    /// From the open PR screen: priority 1.
    Pr,
    /// Preview or next PR: priority 2.
    Preview,
    /// Started from the inbox list: priority 3.
    List,
}

impl Origin {
    pub fn priority(self) -> i64 {
        match self {
            Origin::Pr => PRIORITY_OPEN_PR,
            Origin::Preview => PRIORITY_PREVIEW,
            Origin::List => PRIORITY_LIST,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum SkipReason {
    /// A review is queued or running at this head.
    Queued,
    /// A finished review exists at this head and the PR is not in `rerun`.
    AlreadyReviewed,
    /// The PR could not be loaded; see `message`.
    LoadFailed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Skipped {
    pub pr_key: String,
    pub reason: SkipReason,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QueuedJob {
    pub pr_key: String,
    #[ts(type = "number")]
    pub id: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StartResult {
    pub queued: Vec<QueuedJob>,
    pub skipped: Vec<Skipped>,
}

/// One chat turn to run (spec 10). The caller built the context with
/// [`context::build`] and keeps its lifetime; the job service never deletes it.
#[derive(Debug, Clone)]
pub struct ChatJobSpec {
    pub pr_key: String,
    /// Head the context was built from.
    pub head_sha: String,
    pub engine: EngineId,
    pub model: Option<String>,
    pub chat_session_id: i64,
    /// Full prompt (`prr_ai::schema::chat_prompt` for the first turn, the question after).
    pub prompt: String,
    /// Canonical context dir (`ContextReport::ctx_dir`).
    pub workdir: PathBuf,
    /// The context's private dir (`ContextReport::private_dir`).
    pub private_dir: PathBuf,
    /// Engine session id of the earlier turns, to resume.
    pub resume_session: Option<String>,
    /// Claude's running total of the session so far; the turn's cost is the difference.
    pub cost_baseline: Option<f64>,
    /// The worktree this turn reads (`workdir` is then the worktree). The lease is taken when the
    /// turn starts and held until it ends: a queued turn must not block other runs.
    pub checkout: Option<wiring::PendingRun>,
    /// Checkout log lines of this turn, written to the run's log when it starts.
    pub checkout_log: Vec<String>,
    /// What the full prompt is made of. With it a turn whose worktree vanished while it was queued
    /// can rebuild its context and prompt when it starts; without it such a turn fails.
    pub question: Option<ChatQuestion>,
}

/// The parts of a chat prompt (`prr_ai::schema::chat_prompt`).
#[derive(Debug, Clone)]
pub struct ChatQuestion {
    pub text: String,
    pub selection: Option<prr_ai::schema::ChatSelection>,
    pub finding: Option<prr_ai::schema::ChatFinding>,
}

/// How a chat turn ended. Sent once on the handle's channel.
#[derive(Debug, Clone)]
pub enum ChatOutcome {
    Done {
        text: String,
        /// Store it on the chat session; the next turn resumes it.
        session_id: Option<String>,
        /// Claude's running total after this turn: the new `cost_baseline`.
        total_cost_usd: Option<f64>,
        /// Cost of this turn alone (stored on the run).
        turn_cost_usd: Option<f64>,
        usage: RunUsage,
    },
    Failed {
        kind: ErrorKind,
        message: String,
    },
    Cancelled,
}

/// Returned by [`AiCtx::enqueue_chat`]. `done` yields the outcome once; a dropped
/// sender (prr restarted) shows as a receive error and counts as failed.
pub struct ChatHandle {
    pub run_id: i64,
    pub done: oneshot::Receiver<ChatOutcome>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EngineStatus {
    pub engine: EngineId,
    pub detect: Detect,
    pub models: Vec<ModelOption>,
    /// No new jobs start (own pause or the whole queue paused).
    pub paused: bool,
    pub paused_until: Option<Timestamp>,
    /// `user` or `limit`.
    pub pause_reason: Option<PauseReason>,
    pub running: u32,
    pub queued: u32,
    /// Executables on PATH named like the engine (`claude`, `claude2`), for the dropdown.
    pub path_candidates: Vec<PathCandidate>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EnginesStatus {
    pub engines: Vec<EngineStatus>,
    pub paused_all: bool,
    /// Runs queued since local midnight (decision 111).
    #[ts(type = "number")]
    pub runs_today: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JobDetail {
    /// The row, with `contextFiles`.
    pub run: AiRun,
    /// Secrets masked in the context (from the files list, so it survives a restart).
    #[ts(type = "number")]
    pub masked_secrets: i64,
    /// Findings dropped by validation; `None` after a restart (not stored).
    #[ts(type = "number | null")]
    pub dropped_findings: Option<i64>,
    /// Live log ring, empty after a restart (decision 125).
    pub log: Vec<String>,
}

// ---- internals ----

#[derive(Default)]
struct RunLog {
    lines: VecDeque<String>,
    masked: i64,
    dropped: Option<i64>,
    window: Option<Instant>,
    in_window: u32,
}

impl RunLog {
    /// Adds a line; returns whether an SSE event may go out (10 per second).
    fn push(&mut self, line: String) -> bool {
        if self.lines.len() >= LOG_RING_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
        let now = Instant::now();
        if self
            .window
            .is_none_or(|w| now.duration_since(w) >= Duration::from_secs(1))
        {
            self.window = Some(now);
            self.in_window = 0;
        }
        if self.in_window < LOG_EVENTS_PER_SECOND {
            self.in_window += 1;
            true
        } else {
            false
        }
    }
}

struct ChatEntry {
    spec: ChatJobSpec,
    done: Option<oneshot::Sender<ChatOutcome>>,
}

struct AiBanner {
    kind: BannerKind,
    engine: EngineId,
    message: String,
}

#[derive(Default)]
struct State {
    queue: Queue,
    pauses: Pauses,
    tokens: HashMap<i64, CancellationToken>,
    chats: HashMap<i64, ChatEntry>,
    /// Verdict a queued or running draft-text run writes for (not stored in the row).
    draft_verdicts: HashMap<i64, String>,
    /// Review run a queued or running verify run checks (not stored in the row).
    /// Removed when the run reaches a final state.
    verify_sources: HashMap<i64, i64>,
    logs: HashMap<i64, RunLog>,
    log_order: VecDeque<i64>,
    banners: Vec<AiBanner>,
}

impl State {
    fn log_mut(&mut self, id: i64) -> &mut RunLog {
        if !self.logs.contains_key(&id) {
            self.log_order.push_back(id);
            while self.log_order.len() > LOG_RUNS_KEPT {
                if let Some(old) = self.log_order.pop_front() {
                    self.logs.remove(&old);
                }
            }
            self.logs.insert(id, RunLog::default());
        }
        self.logs.entry(id).or_default()
    }
}

/// How the pipeline of one run ended, before it is written to the row.
enum Outcome {
    Done {
        usage: RunUsage,
        session_id: Option<String>,
        summary: Option<String>,
        chat: Option<ChatOutcome>,
    },
    Failed(Failure),
    Cancelled,
    /// The job goes back to the queue on this engine; `finalize` requeues it after the
    /// old run's cleanup, so the cleanup cannot touch the new run's token or slot.
    HandedOver(EngineId),
}

struct Failure {
    kind: ErrorKind,
    message: String,
    usage: RunUsage,
    session_id: Option<String>,
    resets_at: Option<Timestamp>,
}

impl Failure {
    fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            usage: RunUsage::default(),
            session_id: None,
            resets_at: None,
        }
    }
}

/// End of one engine stream.
enum StreamEnd {
    Result {
        output: Option<serde_json::Value>,
        text: String,
        session_id: Option<String>,
        usage: Option<Usage>,
        cost_usd: Option<f64>,
    },
    Error {
        kind: prr_ai::ErrorKind,
        message: String,
        resets_at: Option<Timestamp>,
    },
}

fn core_kind(k: prr_ai::ErrorKind) -> ErrorKind {
    match k {
        prr_ai::ErrorKind::Limit => ErrorKind::Limit,
        prr_ai::ErrorKind::Auth => ErrorKind::Auth,
        prr_ai::ErrorKind::Missing => ErrorKind::Missing,
        prr_ai::ErrorKind::Timeout => ErrorKind::Timeout,
        prr_ai::ErrorKind::InvalidOutput => ErrorKind::InvalidOutput,
        prr_ai::ErrorKind::Process => ErrorKind::Process,
        prr_ai::ErrorKind::Cancelled => ErrorKind::Cancelled,
        prr_ai::ErrorKind::Restarted => ErrorKind::Restarted,
    }
}

fn engine_label(e: EngineId) -> &'static str {
    match e {
        EngineId::ClaudeCode => "Claude Code",
        EngineId::Codex => "Codex",
    }
}

fn other_engine(e: EngineId) -> EngineId {
    match e {
        EngineId::ClaudeCode => EngineId::Codex,
        EngineId::Codex => EngineId::ClaudeCode,
    }
}

fn default_model(ai: &AiSettings, e: EngineId) -> Option<String> {
    match e {
        EngineId::ClaudeCode => ai.models.claude_code.clone(),
        EngineId::Codex => ai.models.codex.clone(),
    }
}

fn run_usage(u: Option<&Usage>, cost: Option<f64>) -> RunUsage {
    RunUsage {
        input_tokens: u.and_then(|u| u.input),
        output_tokens: u.and_then(|u| u.output),
        cache_read_tokens: u.and_then(|u| u.cache_read),
        cache_write_tokens: u.and_then(|u| u.cache_write),
        cost_usd: cost,
    }
}

fn add_opt(a: &mut Option<i64>, b: Option<i64>) {
    if let Some(b) = b {
        *a = Some(a.unwrap_or(0) + b);
    }
}

/// Adds the token counts of a second call (the schema retry) to the first.
fn add_usage(total: &mut RunUsage, more: &RunUsage) {
    add_opt(&mut total.input_tokens, more.input_tokens);
    add_opt(&mut total.output_tokens, more.output_tokens);
    add_opt(&mut total.cache_read_tokens, more.cache_read_tokens);
    add_opt(&mut total.cache_write_tokens, more.cache_write_tokens);
    // Claude's cost on a resumed session is the conversation total: keep the latest.
    if more.cost_usd.is_some() {
        total.cost_usd = more.cost_usd;
    }
}

/// One redacted line for the run row: secrets masked, first line, cut.
fn one_line(text: &str) -> String {
    let (masked, _) = secrets::mask(text);
    let line = masked
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_owned();
    line.chars().take(ERROR_LINE_MAX).collect()
}

/// PR text for a review or verify prompt, secrets masked.
/// The newest summary run of a cluster, with its parsed output once it is done.
#[derive(Debug, Clone)]
pub struct ClusterSummaryView {
    pub run: AiRun,
    pub output: Option<ClusterSummaryOutput>,
}

/// The serde string of a plain enum value (`success`, `same`, ...).
fn enum_str<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// What choosing the representative needs of a cached PR (decision 177).
fn cluster_input(s: &PrSummary) -> ClusterInput {
    ClusterInput {
        pr_key: s.pr_key.clone(),
        forge: enum_str(&s.pr_ref.forge),
        repo: s.repo.clone(),
        title: s.title.clone(),
        author_login: s.author.login.clone(),
        author_name: s.author.display_name.clone(),
        is_bot: s.author.is_bot,
        paths: None,
        additions: s.additions,
        deletions: s.deletions,
        created_at: s.created_at,
        head_sha: s.head_sha.clone(),
        head_branch: None,
    }
}

/// Name of a review run's context dir inside the worktree.
fn review_ctx_key(run_id: i64) -> String {
    format!("r{run_id}")
}

fn prompt_meta(pr: &ContextPr, rules_changed: bool) -> PromptMeta {
    PromptMeta {
        title: secrets::mask(&pr.title).0,
        author: secrets::mask(&pr.author).0,
        base_branch: pr.base_ref.clone(),
        head_branch: pr.head_ref.clone(),
        description: secrets::mask(&pr.body).0,
        labels: pr.labels.clone(),
        rules_changed,
        checkout: None,
    }
}

fn clip(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let cut: String = line.chars().take(200).collect();
    if cut.len() < line.len() {
        format!("{cut}...")
    } else {
        cut
    }
}

/// What the validator needs from the context builder's file facts.
fn pr_files(report: &ContextPrFiles) -> PrFiles {
    // Unknown line counts (file skipped or not fetched) must not turn a finding into a file finding.
    const UNKNOWN: i64 = i64::MAX;
    let ranges = |v: &[(u32, u32)]| -> Vec<(i64, i64)> {
        v.iter()
            .map(|&(s, e)| (i64::from(s), i64::from(e)))
            .collect()
    };
    let files = report
        .0
        .iter()
        .map(|(path, f)| {
            let status = match f.status {
                FileStatus::Added => validate::FileStatus::Added,
                FileStatus::Removed => validate::FileStatus::Deleted,
                _ => validate::FileStatus::Modified,
            };
            let head_lines = match (f.head_lines, status) {
                (Some(n), _) => i64::from(n),
                (None, validate::FileStatus::Deleted) => 0,
                (None, _) => UNKNOWN,
            };
            let base_lines = match (f.base_lines, status) {
                (Some(n), _) => i64::from(n),
                (None, validate::FileStatus::Added) => 0,
                (None, _) => UNKNOWN,
            };
            (
                path.clone(),
                PrFile {
                    status,
                    head_lines,
                    base_lines,
                    right_hunks: ranges(&f.right_hunks),
                    left_hunks: ranges(&f.left_hunks),
                },
            )
        })
        .collect();
    PrFiles { files }
}

fn new_findings(run: &AiRun, v: &validate::Validated, now: Timestamp) -> Vec<NewFinding> {
    use prr_ai::schema::{RawCategory, RawSeverity, RawSide};
    v.findings
        .iter()
        .map(|f| NewFinding {
            run_id: run.id,
            pr_key: run.pr_key.clone(),
            path: f.finding.path.clone(),
            side: match f.finding.side {
                RawSide::Right => DiffSide::Right,
                RawSide::Left => DiffSide::Left,
            },
            anchor: match f.anchor {
                validate::Anchor::Line => Anchor::Line,
                validate::Anchor::File => Anchor::File,
            },
            start_line: f.start_line,
            end_line: f.end_line,
            severity: match f.finding.severity {
                RawSeverity::High => Severity::High,
                RawSeverity::Medium => Severity::Medium,
                RawSeverity::Low => Severity::Low,
            },
            category: match f.finding.category {
                RawCategory::Security => Category::Security,
                RawCategory::Correctness => Category::Correctness,
                RawCategory::Concurrency => Category::Concurrency,
                RawCategory::Performance => Category::Performance,
                RawCategory::ErrorHandling => Category::ErrorHandling,
                RawCategory::Tests => Category::Tests,
                RawCategory::Maintainability => Category::Maintainability,
                RawCategory::Docs => Category::Docs,
            },
            title: f.finding.title.clone(),
            body: f.finding.body.clone(),
            evidence: f.finding.evidence.clone(),
            confidence: f.finding.confidence.clamp(0.0, 1.0),
            in_diff: f.in_diff,
            now,
        })
        .collect()
}

/// The engine id of the CLI layer for a core engine id.
fn wire_engine(e: EngineId) -> prr_ai::EngineId {
    match e {
        EngineId::ClaudeCode => prr_ai::EngineId::ClaudeCode,
        EngineId::Codex => prr_ai::EngineId::Codex,
    }
}

/// The binary path and config folder of both engines, from the settings (empty = default).
type Setups = (EngineSetup, EngineSetup);

fn setups_of(ai: &AiSettings) -> Setups {
    let one = |s: &AiEngineSetup| EngineSetup {
        binary: s.binary_path.clone(),
        config_dir: s.config_dir.clone(),
    };
    (one(&ai.claude), one(&ai.codex))
}

fn make_engines(setups: &Setups) -> HashMap<EngineId, Arc<dyn Engine>> {
    let mut m: HashMap<EngineId, Arc<dyn Engine>> = HashMap::new();
    m.insert(
        EngineId::ClaudeCode,
        Arc::new(ClaudeEngine::with_setup(setups.0.clone())),
    );
    m.insert(
        EngineId::Codex,
        Arc::new(CodexEngine::with_setup(setups.1.clone())),
    );
    m
}

// ---- AiCtx ----

/// The AI job service. Lives in `AppState::ai`.
pub struct AiCtx {
    db: Db,
    runs_root: PathBuf,
    worktrees: WorktreeManager,
    loader: Arc<dyn PrLoader>,
    events: EventSink,
    engines: Mutex<HashMap<EngineId, Arc<dyn Engine>>>,
    /// The setups the current engines were built with.
    setups: Mutex<Setups>,
    /// Serializes rebuilds, so the settings are read inside the lock (an async one: the read
    /// awaits) and the newest save always wins.
    rebuild_gate: tokio::sync::Mutex<()>,
    state: Mutex<State>,
}

impl AiCtx {
    /// `cache_dir` is the user cache dir; runs live under `<cache>/prr/ai/runs`, worktrees
    /// under `<cache>/prr/worktrees`.
    pub fn new(
        db: Db,
        cache_dir: &Path,
        loader: Arc<dyn PrLoader>,
        events: EventSink,
    ) -> Arc<Self> {
        Self::with_worktrees(
            db,
            cache_dir,
            WorktreeManager::in_cache_dir(cache_dir),
            loader,
            events,
        )
    }

    /// Like [`AiCtx::new`] with a given worktree manager (tests, and the server so that the
    /// routes and the runs share one).
    pub fn with_worktrees(
        db: Db,
        cache_dir: &Path,
        worktrees: WorktreeManager,
        loader: Arc<dyn PrLoader>,
        events: EventSink,
    ) -> Arc<Self> {
        Arc::new(Self {
            db,
            runs_root: context::runs_root(cache_dir),
            worktrees,
            loader,
            events,
            engines: Mutex::new(make_engines(&Setups::default())),
            setups: Mutex::new(Setups::default()),
            rebuild_gate: tokio::sync::Mutex::new(()),
            state: Mutex::new(State::default()),
        })
    }

    /// The worktree manager of checkout mode.
    pub fn worktrees(&self) -> &WorktreeManager {
        &self.worktrees
    }

    /// Call once at server start: queued and running rows from the last run become
    /// `cancelled` with `error_kind = restarted` (decision 124), and leftover review run
    /// dirs are deleted. Returns how many runs were cancelled.
    pub async fn start(&self) -> Result<usize, AiError> {
        // Run dirs a crash left behind; nothing is running yet.
        context::sweep_leftover(&self.runs_root);
        self.rebuild_engines(true).await;
        self.db
            .sweep_restarted_runs(Timestamp::now())
            .await
            .map_err(internal)
    }

    /// `<cache>/prr/ai/runs`, for callers that build a chat context.
    pub fn runs_root(&self) -> &Path {
        &self.runs_root
    }

    /// Emits a server event.
    pub fn emit(&self, ev: ServerEvent) {
        (self.events)(ev);
    }

    /// AI banners that are active now (kind and message), for a client that connects late.
    pub fn banners(&self) -> Vec<(BannerKind, String)> {
        self.st()
            .banners
            .iter()
            .map(|b| (b.kind, b.message.clone()))
            .collect()
    }

    /// How many verify runs still hold a remembered source review (for tests).
    pub fn verify_source_count(&self) -> usize {
        self.st().verify_sources.len()
    }

    fn st(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn engine(&self, id: EngineId) -> Arc<dyn Engine> {
        let g = self.engines.lock().unwrap_or_else(PoisonError::into_inner);
        g.get(&id).cloned().unwrap_or_else(|| {
            // `make_engines` fills both ids; this is unreachable.
            Arc::new(ClaudeEngine::new())
        })
    }

    /// Builds the engines from the saved binary and config settings. Without `force` it does
    /// nothing when they did not change (keeps the 60 s detect caches).
    async fn rebuild_engines(&self, force: bool) -> bool {
        let _gate = self.rebuild_gate.lock().await;
        let wanted = setups_of(&self.settings().await);
        // The setups lock is held across the swap, so a concurrent rebuild cannot interleave.
        let mut cur = self.setups.lock().unwrap_or_else(PoisonError::into_inner);
        if !force && *cur == wanted {
            return false;
        }
        *cur = wanted.clone();
        *self.engines.lock().unwrap_or_else(PoisonError::into_inner) = make_engines(&wanted);
        drop(cur);
        true
    }

    /// Call after the AI settings were saved: new binary or config folder settings rebuild the
    /// engines and tell the clients.
    pub async fn settings_saved(&self) {
        if self.rebuild_engines(false).await {
            self.emit(ServerEvent::AiEngines);
        }
    }

    async fn settings(&self) -> AiSettings {
        Settings::load(&self.db)
            .await
            .map(|s| s.ai)
            .unwrap_or_default()
    }

    // ---- log and events ----

    fn log(&self, run_id: i64, line: impl Into<String>) {
        let line = line.into();
        let emit = self.st().log_mut(run_id).push(line.clone());
        if emit {
            self.emit(ServerEvent::AiJobLog { id: run_id, line });
        }
    }

    async fn emit_job(&self, run_id: i64) {
        if let Ok(Some(run)) = self.db.get_run(run_id).await {
            self.emit(ServerEvent::AiJob {
                job: Box::new(AiJobSummary::from(&run)),
            });
        }
    }

    // ---- banners ----

    fn set_banner(&self, kind: BannerKind, engine: EngineId, message: String) {
        let changed = {
            let mut s = self.st();
            match s
                .banners
                .iter_mut()
                .find(|b| b.kind == kind && b.engine == engine)
            {
                Some(b) if b.message == message => false,
                Some(b) => {
                    b.message.clone_from(&message);
                    true
                }
                None => {
                    s.banners.push(AiBanner {
                        kind,
                        engine,
                        message: message.clone(),
                    });
                    true
                }
            }
        };
        if changed {
            self.emit(ServerEvent::Banner {
                kind,
                message,
                url: None,
                forge: None,
            });
        }
    }

    fn clear_banner(&self, kind: BannerKind, engine: EngineId) {
        let next = {
            let mut s = self.st();
            let before = s.banners.len();
            s.banners
                .retain(|b| !(b.kind == kind && b.engine == engine));
            if s.banners.len() == before {
                return;
            }
            s.banners.last().map(|b| (b.kind, b.message.clone()))
        };
        match next {
            Some((kind, message)) => self.emit(ServerEvent::Banner {
                kind,
                message,
                url: None,
                forge: None,
            }),
            None => self.emit(ServerEvent::BannerCleared),
        }
    }

    // ---- scheduling ----

    /// Starts whatever may start now, in the background.
    fn kick(self: &Arc<Self>) {
        let ai = self.clone();
        tokio::spawn(async move { ai.schedule().await });
    }

    async fn schedule(self: &Arc<Self>) {
        let cap = self.settings().await.max_concurrent.max(1) as usize;
        let now = Timestamp::now();
        let (started, expired) = {
            let mut s = self.st();
            let State {
                queue,
                pauses,
                tokens,
                ..
            } = &mut *s;
            let expired = pauses.expire(now);
            let started: Vec<(Entry, CancellationToken)> = queue
                .start_ready(cap, |e| pauses.is_paused(e, now))
                .into_iter()
                .map(|e| {
                    let t = CancellationToken::new();
                    tokens.insert(e.run_id, t.clone());
                    (e, t)
                })
                .collect();
            (started, expired)
        };
        for (engine, reason) in &expired {
            if *reason == PauseReason::Limit {
                self.clear_banner(BannerKind::AiLimit, *engine);
            }
        }
        if !expired.is_empty() || !started.is_empty() {
            self.emit(ServerEvent::AiEngines);
        }
        for (entry, token) in started {
            let ai = self.clone();
            tokio::spawn(async move { ai.execute(entry, token).await });
        }
    }

    // ---- API: start, cancel, retry, pause ----

    /// Queues one review per PR (spec 8). Per PR: skipped `queued` when a review is
    /// queued or running at the head, skipped `already-reviewed` when a finished one exists
    /// and the PR is not in `rerun`, else one `queued` run.
    pub async fn start_reviews(
        self: &Arc<Self>,
        pr_keys: Vec<String>,
        engine: EngineId,
        model: Option<String>,
        origin: Origin,
        rerun: Vec<String>,
    ) -> Result<StartResult, AiError> {
        let mut out = StartResult::default();
        let mut seen = HashSet::new();
        for key in pr_keys {
            if !seen.insert(key.clone()) {
                continue;
            }
            let head = match self.loader.load(&key).await {
                Ok(l) => l.detail.head_sha,
                Err(e) => {
                    out.skipped.push(Skipped {
                        pr_key: key,
                        reason: SkipReason::LoadFailed,
                        message: Some(e.to_string()),
                    });
                    continue;
                }
            };
            let skip = |reason| Skipped {
                pr_key: key.clone(),
                reason,
                message: None,
            };
            if self
                .db
                .active_review_exists(&key, &head)
                .await
                .map_err(internal)?
            {
                out.skipped.push(skip(SkipReason::Queued));
                continue;
            }
            if !rerun.contains(&key)
                && self
                    .db
                    .latest_done_review(&key, &head)
                    .await
                    .map_err(internal)?
                    .is_some()
            {
                out.skipped.push(skip(SkipReason::AlreadyReviewed));
                continue;
            }
            let new = NewRun {
                pr_key: key.clone(),
                head_sha: head.clone(),
                engine,
                model: model.clone(),
                kind: RunKind::Review,
                priority: origin.priority(),
                chat_session_id: None,
                retry_of: None,
                handed_over_from: None,
                now: Timestamp::now(),
            };
            match self.db.insert_run(new).await {
                Ok(run) => {
                    self.admit(&run);
                    out.queued.push(QueuedJob {
                        pr_key: key,
                        id: run.id,
                    });
                }
                // The unique index lost a race with another start: the same as "queued".
                Err(e) => {
                    if self
                        .db
                        .active_review_exists(&key, &head)
                        .await
                        .map_err(internal)?
                    {
                        out.skipped.push(skip(SkipReason::Queued));
                    } else {
                        return Err(internal(e));
                    }
                }
            }
        }
        if !out.queued.is_empty() {
            self.emit(ServerEvent::AiEngines);
            self.kick();
        }
        Ok(out)
    }

    /// Puts a fresh `queued` row in the line and tells the UI.
    fn admit(&self, run: &AiRun) {
        self.st().queue.push(run.id, run.engine, run.priority);
        self.emit(ServerEvent::AiJob {
            job: Box::new(AiJobSummary::from(run)),
        });
    }

    /// Cancels a queued or running job. A running one is killed (process group) and
    /// becomes `cancelled` when the engine has stopped.
    pub async fn cancel(self: &Arc<Self>, id: i64) -> Result<(), AiError> {
        let run = self
            .db
            .get_run(id)
            .await
            .map_err(internal)?
            .ok_or_else(|| AiError::NotFound("no such job".into()))?;
        match run.state {
            RunState::Queued => {
                let chat = {
                    let mut s = self.st();
                    s.queue.remove(id);
                    s.draft_verdicts.remove(&id);
                    s.chats.remove(&id)
                };
                self.db
                    .set_run_cancelled(
                        id,
                        Some(ErrorKind::Cancelled),
                        Some("cancelled".into()),
                        Timestamp::now(),
                    )
                    .await
                    .map_err(internal)?;
                if let Some(ChatEntry { done: Some(tx), .. }) = chat {
                    let _ = tx.send(ChatOutcome::Cancelled);
                }
                self.emit_job(id).await;
                self.emit(ServerEvent::AiEngines);
                Ok(())
            }
            RunState::Running => {
                let token = self.st().tokens.get(&id).cloned();
                match token {
                    Some(t) => t.cancel(),
                    None => {
                        self.db
                            .set_run_cancelled(
                                id,
                                Some(ErrorKind::Cancelled),
                                Some("cancelled".into()),
                                Timestamp::now(),
                            )
                            .await
                            .map_err(internal)?;
                        self.emit_job(id).await;
                    }
                }
                Ok(())
            }
            _ => Err(AiError::Invalid("the job has already finished".into())),
        }
    }

    /// Retries a failed or cancelled review: a new run with the same PR, engine and
    /// model, `retry_of` set, at the PR's current head.
    pub async fn retry(self: &Arc<Self>, id: i64) -> Result<AiRun, AiError> {
        let old = self
            .db
            .get_run(id)
            .await
            .map_err(internal)?
            .ok_or_else(|| AiError::NotFound("no such job".into()))?;
        if !matches!(old.state, RunState::Failed | RunState::Cancelled) {
            return Err(AiError::Invalid(
                "only failed or cancelled jobs can be retried".into(),
            ));
        }
        if old.kind == RunKind::DraftText {
            return Err(AiError::Invalid(
                "a drafted summary is retried with the Draft with AI button".into(),
            ));
        }
        if old.kind == RunKind::ClusterSummary {
            return Err(AiError::Invalid(
                "a cluster summary is run again with the Summarize with AI button".into(),
            ));
        }
        if old.kind == RunKind::Chat {
            return Err(AiError::Invalid(
                "a chat turn is retried by sending the message again".into(),
            ));
        }
        let head = match self.loader.load(&old.pr_key).await {
            Ok(l) => l.detail.head_sha,
            Err(_) => old.head_sha.clone(),
        };
        let new = NewRun {
            pr_key: old.pr_key.clone(),
            head_sha: head.clone(),
            engine: old.engine,
            model: old.model.clone(),
            kind: old.kind,
            priority: old.priority,
            chat_session_id: None,
            retry_of: Some(old.id),
            handed_over_from: None,
            now: Timestamp::now(),
        };
        let inserted = if old.kind == RunKind::Verify {
            // Check and insert in one write: two concurrent retries create one run.
            match self.db.insert_run_unless_active(new).await {
                Ok(Some(run)) => Ok(run),
                Ok(None) => {
                    return Err(AiError::Invalid(
                        "a verify run of this pull request is already queued or running".into(),
                    ));
                }
                Err(e) => Err(e),
            }
        } else {
            self.db.insert_run(new).await
        };
        match inserted {
            Ok(run) => {
                if old.kind == RunKind::Verify {
                    // The retried run takes over the source (same head only); the old run's
                    // entry is spent either way.
                    let mut s = self.st();
                    if let Some(src) = s.verify_sources.remove(&old.id)
                        && head == old.head_sha
                    {
                        s.verify_sources.insert(run.id, src);
                    }
                }
                self.admit(&run);
                self.emit(ServerEvent::AiEngines);
                self.kick();
                Ok(run)
            }
            Err(e) => {
                if self
                    .db
                    .active_review_exists(&old.pr_key, &head)
                    .await
                    .map_err(internal)?
                {
                    Err(AiError::Invalid(
                        "a review of this pull request is already queued or running".into(),
                    ))
                } else {
                    Err(internal(e))
                }
            }
        }
    }

    /// Pauses one engine, or the whole queue with `None`. Running jobs finish.
    pub fn pause(self: &Arc<Self>, engine: Option<EngineId>) {
        {
            let mut s = self.st();
            match engine {
                Some(e) => s.pauses.pause(
                    e,
                    Pause {
                        until: None,
                        reason: PauseReason::User,
                    },
                ),
                None => s.pauses.pause_all(),
            }
        }
        self.emit(ServerEvent::AiEngines);
    }

    /// Resumes one engine, or everything with `None` (also ends limit pauses).
    pub fn resume(self: &Arc<Self>, engine: Option<EngineId>) {
        let engines: Vec<EngineId> = match engine {
            Some(e) => vec![e],
            None => vec![EngineId::ClaudeCode, EngineId::Codex],
        };
        self.st().pauses.resume(engine);
        for e in engines {
            self.clear_banner(BannerKind::AiLimit, e);
        }
        self.emit(ServerEvent::AiEngines);
        self.kick();
    }

    // ---- API: status and detail ----

    pub async fn engines_status(&self) -> EnginesStatus {
        let now = Timestamp::now();
        let mut engines = Vec::new();
        for id in [EngineId::ClaudeCode, EngineId::Codex] {
            let engine = self.engine(id);
            // Reads every PATH folder: off the async runtime.
            let path_candidates =
                tokio::task::spawn_blocking(move || prr_ai::detect::list_on_path(wire_engine(id)))
                    .await
                    .unwrap_or_default();
            let (detect, models) = (engine.detect().await, engine.models().await);
            let (paused, pause, running, queued) = {
                let s = self.st();
                (
                    s.pauses.is_paused(id, now),
                    s.pauses.of(id, now),
                    s.queue.running_count(id),
                    s.queue.queued_count(id),
                )
            };
            engines.push(EngineStatus {
                engine: id,
                detect,
                models,
                paused,
                paused_until: pause.and_then(|p| p.until),
                pause_reason: pause.map(|p| p.reason),
                running: u32::try_from(running).unwrap_or(u32::MAX),
                queued: u32::try_from(queued).unwrap_or(u32::MAX),
                path_candidates,
            });
        }
        let runs_today = self.runs_today().await;
        let paused_all = self.st().pauses.all();
        EnginesStatus {
            engines,
            paused_all,
            runs_today,
        }
    }

    /// Re-detects both engines now (drops the 60 s caches) and clears the
    /// "engine missing" banner of an engine that works again.
    pub async fn refresh_engines(&self) -> EnginesStatus {
        self.rebuild_engines(true).await;
        let status = self.engines_status().await;
        for e in &status.engines {
            if e.detect.installed && e.detect.logged_in {
                self.clear_banner(BannerKind::AiEngineMissing, e.engine);
            }
        }
        self.emit(ServerEvent::AiEngines);
        status
    }

    async fn runs_today(&self) -> i64 {
        let since = Zoned::now()
            .start_of_day()
            .map_or_else(|_| Timestamp::now(), |z| z.timestamp());
        self.db.count_runs_since(since).await.unwrap_or(0)
    }

    /// The row, context files, counts and the live log ring. `None` for an unknown id.
    pub async fn job_detail(&self, id: i64) -> Result<Option<JobDetail>, AiError> {
        let Some(run) = self.db.get_run(id).await.map_err(internal)? else {
            return Ok(None);
        };
        let (log, masked, dropped) = {
            let s = self.st();
            match s.logs.get(&id) {
                Some(l) => (l.lines.iter().cloned().collect(), l.masked, l.dropped),
                None => (Vec::new(), 0, None),
            }
        };
        let from_files: i64 = run
            .context_files
            .as_ref()
            .map_or(0, |f| f.iter().map(|c| c.masked).sum());
        Ok(Some(JobDetail {
            masked_secrets: masked.max(from_files),
            dropped_findings: dropped,
            log,
            run,
        }))
    }

    // ---- API: chat ----

    /// Queues a chat turn at priority 0 and returns at once. The run row is created
    /// here; when the turn ends the outcome arrives on `ChatHandle::done` and the
    /// caller stores the message, the engine session id and the cost baseline.
    /// Text and tool lines stream to the UI as `AiChatDelta` meanwhile.
    pub async fn enqueue_chat(self: &Arc<Self>, spec: ChatJobSpec) -> Result<ChatHandle, AiError> {
        let run = self
            .db
            .insert_run(NewRun {
                pr_key: spec.pr_key.clone(),
                head_sha: spec.head_sha.clone(),
                engine: spec.engine,
                model: spec.model.clone(),
                kind: RunKind::Chat,
                priority: PRIORITY_CHAT,
                chat_session_id: Some(spec.chat_session_id),
                retry_of: None,
                handed_over_from: None,
                now: Timestamp::now(),
            })
            .await
            .map_err(internal)?;
        let (tx, rx) = oneshot::channel();
        self.st().chats.insert(
            run.id,
            ChatEntry {
                spec,
                done: Some(tx),
            },
        );
        self.admit(&run);
        self.emit(ServerEvent::AiEngines);
        self.kick();
        Ok(ChatHandle {
            run_id: run.id,
            done: rx,
        })
    }

    /// Queues a run that drafts the review summary for `verdict` (M6 spec section 7):
    /// the saved engine and model, the "open PR" priority. The text arrives in the
    /// run's `summary`.
    pub async fn start_draft_text(
        self: &Arc<Self>,
        pr_key: &str,
        verdict: &str,
    ) -> Result<AiRun, AiError> {
        let head = self.loader.load(pr_key).await?.detail.head_sha;
        let settings = self.settings().await;
        let run = self
            .db
            .insert_run_unless_active(NewRun {
                pr_key: pr_key.to_owned(),
                head_sha: head,
                engine: settings.engine,
                model: default_model(&settings, settings.engine),
                kind: RunKind::DraftText,
                priority: Origin::Pr.priority(),
                chat_session_id: None,
                retry_of: None,
                handed_over_from: None,
                now: Timestamp::now(),
            })
            .await
            .map_err(internal)?
            .ok_or_else(|| {
                AiError::Invalid(
                    "a summary draft of this pull request is already queued or running".into(),
                )
            })?;
        self.st().draft_verdicts.insert(run.id, verdict.to_owned());
        self.admit(&run);
        self.emit(ServerEvent::AiEngines);
        self.kick();
        Ok(run)
    }

    /// Queues the AI pattern summary of a cluster (M7 spec section 8): the saved engine and
    /// model, the "open PR" priority. The run row carries the representative's key and head;
    /// `cluster.summary_run_id` points at it. Never called by sync or bulk code (decision 14).
    /// One queued or running summary per cluster.
    pub async fn start_cluster_summary(
        self: &Arc<Self>,
        cluster_id: i64,
    ) -> Result<AiRun, AiError> {
        let cluster = self
            .db
            .get_cluster(cluster_id)
            .await
            .map_err(internal)?
            .ok_or_else(|| AiError::NotFound("no such cluster".into()))?;
        let busy = "a summary of this cluster is already queued or running";
        if let Some(prev) = cluster.summary_run_id
            && let Some(r) = self.db.get_run(prev).await.map_err(internal)?
            && matches!(r.state, RunState::Queued | RunState::Running)
        {
            return Err(AiError::Invalid(busy.into()));
        }
        let summaries = self
            .db
            .cluster_member_summaries(cluster_id)
            .await
            .map_err(internal)?;
        let inputs: Vec<ClusterInput> = summaries.iter().map(cluster_input).collect();
        let refs: Vec<&ClusterInput> = inputs.iter().collect();
        let rep = choose_representative(cluster.representative.as_deref(), &refs)
            .ok_or_else(|| AiError::Invalid("this cluster has no open members".into()))?;
        let head = self.loader.load(&rep).await?.detail.head_sha;
        let settings = self.settings().await;
        let run = self
            .db
            .insert_run_unless_active(NewRun {
                pr_key: rep,
                head_sha: head,
                engine: settings.engine,
                model: default_model(&settings, settings.engine),
                kind: RunKind::ClusterSummary,
                priority: Origin::Pr.priority(),
                chat_session_id: None,
                retry_of: None,
                handed_over_from: None,
                now: Timestamp::now(),
            })
            .await
            .map_err(internal)?
            .ok_or_else(|| AiError::Invalid(busy.into()))?;
        self.db
            .set_cluster_summary_run(cluster_id, Some(run.id))
            .await
            .map_err(internal)?;
        self.admit(&run);
        self.emit(ServerEvent::AiEngines);
        self.kick();
        Ok(run)
    }

    /// The newest summary run of a cluster and, when it is done, its parsed output.
    pub async fn cluster_summary(
        &self,
        cluster_id: i64,
    ) -> Result<Option<ClusterSummaryView>, AiError> {
        let cluster = self
            .db
            .get_cluster(cluster_id)
            .await
            .map_err(internal)?
            .ok_or_else(|| AiError::NotFound("no such cluster".into()))?;
        let Some(run_id) = cluster.summary_run_id else {
            return Ok(None);
        };
        let Some(run) = self.db.get_run(run_id).await.map_err(internal)? else {
            return Ok(None);
        };
        let output = (run.state == RunState::Done)
            .then_some(run.summary.as_deref())
            .flatten()
            .and_then(|s| serde_json::from_str(s).ok());
        Ok(Some(ClusterSummaryView { run, output }))
    }

    // ---- pipeline ----

    async fn execute(self: Arc<Self>, entry: Entry, token: CancellationToken) {
        let id = entry.run_id;
        let run = match self.db.get_run(id).await {
            Ok(Some(r)) if r.state == RunState::Queued => r,
            _ => {
                self.release(id);
                self.kick();
                return;
            }
        };
        if !matches!(
            self.db.set_run_running(id, Timestamp::now()).await,
            Ok(true)
        ) {
            self.release(id);
            self.kick();
            return;
        }
        self.log(
            id,
            format!(
                "started on {}{}",
                engine_label(run.engine),
                run.model
                    .as_deref()
                    .map(|m| format!(" ({m})"))
                    .unwrap_or_default()
            ),
        );
        self.emit_job(id).await;
        let outcome = match run.kind {
            RunKind::Review => self.run_review(&run, &token).await,
            RunKind::Chat => self.run_chat(&run, &token).await,
            RunKind::Verify => self.run_verify(&run, &token).await,
            RunKind::DraftText => self.run_draft_text(&run, &token).await,
            RunKind::ClusterSummary => self.run_cluster_summary(&run, &token).await,
        };
        if matches!(
            run.kind,
            RunKind::Review | RunKind::Verify | RunKind::DraftText | RunKind::ClusterSummary
        ) {
            // The context is for this run only (spec 6).
            let _ = context::delete(&context::run_dir(&self.runs_root, id));
        }
        if run.kind == RunKind::Review
            && let Some(dir) = self.worktrees.dir_of(&run.pr_key)
        {
            // The review's context in the worktree is for this run only.
            context::delete_worktree_context(&dir, &review_ctx_key(id));
        }
        self.finalize(&run, outcome).await;
    }

    /// Forget a job that is no longer running.
    fn release(&self, id: i64) {
        let mut s = self.st();
        s.queue.finish(id);
        s.tokens.remove(&id);
    }

    async fn finalize(self: &Arc<Self>, run: &AiRun, outcome: Outcome) {
        let id = run.id;
        let now = Timestamp::now();
        let chat_tx = if run.kind == RunKind::Chat && !matches!(outcome, Outcome::HandedOver(_)) {
            self.st().chats.remove(&id).and_then(|c| c.done)
        } else {
            None
        };
        let handed_to = match &outcome {
            Outcome::HandedOver(e) => Some(*e),
            _ => None,
        };
        let finished_ok = matches!(outcome, Outcome::Done { .. });
        match outcome {
            Outcome::Done {
                usage,
                session_id,
                summary,
                chat,
            } => {
                let _ = self
                    .db
                    .set_run_done(
                        id,
                        RunDone {
                            usage,
                            session_id,
                            summary,
                            now,
                        },
                    )
                    .await;
                self.clear_banner(BannerKind::AiEngineMissing, run.engine);
                if let (Some(tx), Some(c)) = (chat_tx, chat) {
                    let _ = tx.send(c);
                }
                self.log(id, "done");
                if run.kind == RunKind::Review {
                    self.chain_verify(run).await;
                }
            }
            Outcome::Failed(f) => {
                if matches!(f.kind, ErrorKind::Auth | ErrorKind::Missing) {
                    let why = if f.kind == ErrorKind::Missing {
                        "is not installed"
                    } else {
                        "is not logged in"
                    };
                    self.set_banner(
                        BannerKind::AiEngineMissing,
                        run.engine,
                        format!("{} {why}", engine_label(run.engine)),
                    );
                }
                let line = one_line(&f.message);
                self.log(id, format!("failed ({:?}): {line}", f.kind));
                let _ = self
                    .db
                    .set_run_failed(
                        id,
                        RunFailure {
                            kind: f.kind,
                            error: line.clone(),
                            usage: f.usage,
                            session_id: f.session_id,
                            now,
                        },
                    )
                    .await;
                if let Some(tx) = chat_tx {
                    let _ = tx.send(ChatOutcome::Failed {
                        kind: f.kind,
                        message: line,
                    });
                }
            }
            Outcome::Cancelled => {
                let _ = self
                    .db
                    .set_run_cancelled(
                        id,
                        Some(ErrorKind::Cancelled),
                        Some("cancelled".into()),
                        now,
                    )
                    .await;
                self.log(id, "cancelled");
                if let Some(tx) = chat_tx {
                    let _ = tx.send(ChatOutcome::Cancelled);
                }
            }
            Outcome::HandedOver(_) => {}
        }
        {
            // The old run is over: drop its token and slot, then (only now) put a
            // handed-over job back in line on the other engine.
            let mut s = self.st();
            s.tokens.remove(&id);
            if handed_to.is_none() {
                s.draft_verdicts.remove(&id);
            }
            // Done: the source is not needed any more. A failed or cancelled run keeps it
            // so a retry verifies the review that queued it, not the newest one at the head.
            if finished_ok {
                s.verify_sources.remove(&id);
            }
            if let Some(other) = handed_to {
                s.queue.finish(id);
                s.queue.push(id, other, run.priority);
            } else if !s.queue.is_queued(id) {
                s.queue.finish(id);
            }
        }
        self.emit_job(id).await;
        if matches!(run.kind, RunKind::Review | RunKind::Verify) {
            self.emit(ServerEvent::AiFindings {
                pr_key: run.pr_key.clone(),
            });
        }
        self.emit(ServerEvent::AiEngines);
        self.kick();
    }

    /// Runs one engine job and returns how it ended. Logs and streams on the way.
    async fn stream(
        &self,
        run_id: i64,
        engine: &Arc<dyn Engine>,
        job: EngineJob,
        token: &CancellationToken,
        chat_session: Option<i64>,
    ) -> StreamEnd {
        let mut stream = engine.run(job, token.clone());
        let mut limit_reset: Option<Timestamp> = None;
        while let Some(ev) = stream.next().await {
            match ev {
                EngineEvent::Text { delta } => {
                    self.log(run_id, format!("text: {}", clip(&delta)));
                    if let Some(session_id) = chat_session {
                        self.emit(ServerEvent::AiChatDelta {
                            session_id,
                            delta,
                            tool: None,
                        });
                    }
                }
                EngineEvent::Tool { name, detail } => {
                    let line = format!("{name} {detail}");
                    self.log(run_id, format!("tool: {line}"));
                    if let Some(session_id) = chat_session {
                        self.emit(ServerEvent::AiChatDelta {
                            session_id,
                            delta: String::new(),
                            tool: Some(line),
                        });
                    }
                }
                EngineEvent::Denied { tool, message } => {
                    self.log(run_id, format!("denied: {tool}: {}", clip(&message)));
                }
                EngineEvent::RateInfo {
                    status,
                    resets_at,
                    utilization,
                } => {
                    if status != "allowed" {
                        limit_reset = resets_at.or(limit_reset);
                    }
                    self.log(
                        run_id,
                        format!(
                            "rate limit: {status}{}",
                            utilization
                                .map(|u| format!(", {:.0}% used", u * 100.0))
                                .unwrap_or_default()
                        ),
                    );
                }
                EngineEvent::Result {
                    output,
                    text,
                    session_id,
                    usage,
                    cost_usd,
                } => {
                    return StreamEnd::Result {
                        output,
                        text,
                        session_id,
                        usage,
                        cost_usd,
                    };
                }
                EngineEvent::Error {
                    kind,
                    message,
                    resets_at,
                    ..
                } => {
                    return StreamEnd::Error {
                        kind,
                        message,
                        resets_at: resets_at.or(limit_reset),
                    };
                }
            }
        }
        StreamEnd::Error {
            kind: if token.is_cancelled() {
                prr_ai::ErrorKind::Cancelled
            } else {
                prr_ai::ErrorKind::Process
            },
            message: "the engine ended without a result".into(),
            resets_at: None,
        }
    }

    /// An engine error as the pipeline's outcome. A limit may hand the job over.
    async fn engine_error(
        self: &Arc<Self>,
        run: &AiRun,
        kind: prr_ai::ErrorKind,
        message: String,
        resets_at: Option<Timestamp>,
        usage: RunUsage,
        session_id: Option<String>,
    ) -> Outcome {
        if kind == prr_ai::ErrorKind::Cancelled {
            return Outcome::Cancelled;
        }
        let failure = Failure {
            kind: core_kind(kind),
            message,
            usage,
            session_id,
            resets_at,
        };
        if failure.kind == ErrorKind::Limit
            && let Some(other) = self.on_limit(run, &failure).await
        {
            return Outcome::HandedOver(other);
        }
        Outcome::Failed(failure)
    }

    /// A usage limit: pause the engine, raise the banner, and hand over when the switch
    /// is on and the other engine is usable. Returns the new engine when the job was
    /// handed over; the caller requeues it after cleanup (`finalize`).
    async fn on_limit(self: &Arc<Self>, run: &AiRun, f: &Failure) -> Option<EngineId> {
        let engine = run.engine;
        let now = Timestamp::now();
        // A reset time that has already passed still pauses for a minute, so the same limit is not hit at once.
        let until = f.resets_at.map(|u| {
            if u > now {
                u
            } else {
                Timestamp::from_second(now.as_second() + 60).unwrap_or(now)
            }
        });
        self.st().pauses.pause(
            engine,
            Pause {
                until,
                reason: PauseReason::Limit,
            },
        );
        let when = until.map_or_else(
            || "until you resume it".to_owned(),
            |u| {
                format!(
                    "until {}",
                    u.to_zoned(jiff::tz::TimeZone::system()).strftime("%H:%M")
                )
            },
        );
        self.set_banner(
            BannerKind::AiLimit,
            engine,
            format!(
                "{} reached its usage limit, paused {when}",
                engine_label(engine)
            ),
        );
        if let Some(u) = until {
            // At most a day: a far reset time is re-checked then, the pause stays.
            let secs =
                (u64::try_from(u.as_second() - now.as_second()).unwrap_or(0) + 1).min(86_400);
            let ai = self.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(secs)).await;
                ai.kick();
            });
        }
        self.emit(ServerEvent::AiEngines);

        let settings = self.settings().await;
        if !settings.hand_over || run.kind == RunKind::Chat {
            return None;
        }
        let other = other_engine(engine);
        let usable = {
            let d = self.engine(other).detect().await;
            d.installed && d.logged_in && !self.st().pauses.is_paused(other, Timestamp::now())
        };
        if !usable {
            self.log(
                run.id,
                format!("hand-over: {} is not usable", engine_label(other)),
            );
            return None;
        }
        let model = default_model(&settings, other);
        // Queued reviews of the limited engine move too; chat sessions stay on theirs.
        let queued: Vec<i64> = {
            let s = self.st();
            s.queue
                .queued_of(engine)
                .into_iter()
                .filter(|id| !s.chats.contains_key(id))
                .collect()
        };
        if !matches!(
            self.db
                .hand_over_run(run.id, other, engine, model.clone())
                .await,
            Ok(true)
        ) {
            return None;
        }
        self.log(
            run.id,
            format!(
                "handed over from {} to {}",
                engine_label(engine),
                engine_label(other)
            ),
        );
        for id in queued {
            if matches!(
                self.db
                    .hand_over_run(id, other, engine, model.clone())
                    .await,
                Ok(true)
            ) {
                self.st().queue.retarget(id, other);
                self.log(
                    id,
                    format!(
                        "handed over from {} to {}",
                        engine_label(engine),
                        engine_label(other)
                    ),
                );
                self.emit_job(id).await;
            }
        }
        Some(other)
    }

    // ---- review ----

    /// Loads the PR and builds the context dir of a review or verify run.
    /// The `Err` is the run's final outcome, returned as is.
    #[allow(clippy::result_large_err)]
    async fn prepare_context(
        &self,
        run: &AiRun,
        settings: &AiSettings,
    ) -> Result<(ContextPr, context::ContextReport), Outcome> {
        let id = run.id;
        let loaded = match self.loader.load(&run.pr_key).await {
            Ok(l) => l,
            Err(e) => {
                return Err(Outcome::Failed(Failure::new(
                    ErrorKind::Process,
                    format!("could not load the pull request: {e}"),
                )));
            }
        };
        if loaded.detail.head_sha != run.head_sha {
            return Err(Outcome::Failed(Failure::new(
                ErrorKind::Process,
                "the pull request head changed since this job was queued; run it again",
            )));
        }
        let pr = ContextPr::from(&loaded.detail);
        let rules = settings
            .rules
            .get(&repo_key(&pr.pr))
            .cloned()
            .unwrap_or_default();
        self.log(id, "building context");
        let report =
            match context::build(loaded.adapter.as_ref(), &self.runs_root, id, &pr, &rules).await {
                Ok(r) => r,
                Err(e) => {
                    return Err(Outcome::Failed(Failure::new(
                        ErrorKind::Process,
                        format!("could not build the context: {e:#}"),
                    )));
                }
            };
        for note in &report.notes {
            self.log(id, note.clone());
        }
        self.log(
            id,
            format!(
                "context: {} files, {} secret(s) masked, {} forge call(s)",
                report.files.len(),
                report.masked_total,
                report.forge_calls
            ),
        );
        self.st().log_mut(id).masked = report.masked_total;
        let _ = self
            .db
            .set_run_context_files(id, report.files.clone())
            .await;
        Ok((pr, report))
    }

    /// Runs an engine job whose output must parse as `T`, with one "fix your JSON"
    /// retry on the same session. Returns the value with the usage and session id.
    /// The `Err` is the run's final outcome, returned as is.
    #[allow(clippy::result_large_err)]
    async fn structured<T: serde::de::DeserializeOwned>(
        self: &Arc<Self>,
        run: &AiRun,
        engine: &Arc<dyn Engine>,
        job: EngineJob,
        token: &CancellationToken,
    ) -> Result<(T, RunUsage, Option<String>), Outcome> {
        let id = run.id;
        let mut usage = RunUsage::default();
        let mut session: Option<String> = None;
        let mut retried = false;
        let mut next = job.clone();
        loop {
            match self.stream(id, engine, next.clone(), token, None).await {
                StreamEnd::Error {
                    kind,
                    message,
                    resets_at,
                } => {
                    return Err(self
                        .engine_error(run, kind, message, resets_at, usage, session)
                        .await);
                }
                StreamEnd::Result {
                    output,
                    session_id,
                    usage: u,
                    cost_usd,
                    ..
                } => {
                    add_usage(&mut usage, &run_usage(u.as_ref(), cost_usd));
                    session = session_id.or(session);
                    let parsed = match output {
                        Some(v) => serde_json::from_value::<T>(v).map_err(|e| e.to_string()),
                        None => Err("no structured output".to_owned()),
                    };
                    match parsed {
                        Ok(o) => return Ok((o, usage, session)),
                        Err(err) => {
                            if retried || session.is_none() {
                                return Err(Outcome::Failed(Failure {
                                    kind: ErrorKind::InvalidOutput,
                                    message: format!("output did not match the schema: {err}"),
                                    usage,
                                    session_id: session,
                                    resets_at: None,
                                }));
                            }
                            retried = true;
                            self.log(id, format!("invalid output ({err}); asking once to fix it"));
                            next = EngineJob {
                                prompt: fix_json_message(&err),
                                resume_session: session.clone(),
                                ..job.clone()
                            };
                        }
                    }
                }
            }
        }
    }

    /// Records that a run reads a worktree. API-only is the default and needs no write.
    async fn set_mode(&self, run_id: i64, checkout: bool) {
        if checkout
            && matches!(
                self.db.update_run_mode(run_id, RunMode::Checkout).await,
                Ok(true)
            )
        {
            self.emit_job(run_id).await;
        }
    }

    async fn run_review(self: &Arc<Self>, run: &AiRun, token: &CancellationToken) -> Outcome {
        let id = run.id;
        let settings = self.settings().await;
        let (pr, report) = match self.prepare_context(run, &settings).await {
            Ok(p) => p,
            Err(o) => return o,
        };
        if token.is_cancelled() {
            return Outcome::Cancelled;
        }

        // Checkout mode: the engine works in a worktree of the PR head; the context moves in.
        let mut log = Vec::new();
        let placed = wiring::place(
            &self.db,
            &self.worktrees,
            &run.pr_key,
            &pr,
            &report.ctx_dir,
            &review_ctx_key(id),
            &mut log,
        )
        .await;
        for line in log {
            self.log(id, line);
        }
        // Kept until the run ends: dropping it frees the worktree.
        let (checkout, workdir) = match placed {
            Placed::Checkout(c) => {
                let dir = c.lease.dir.clone();
                (Some(c), dir)
            }
            Placed::Api => (None, report.ctx_dir.clone()),
        };
        self.set_mode(id, checkout.is_some()).await;
        let mut meta = prompt_meta(&pr, report.rules_changed);
        meta.checkout = checkout.as_ref().map(|c| c.prompt.clone());
        let prompt = review_prompt(&meta);
        let job = EngineJob {
            kind: JobKind::Review,
            workdir,
            private_dir: report.private_dir.clone(),
            prompt,
            output_schema: Some(review_schema()),
            model: run.model.clone(),
            max_turns: settings.limits.review_turns,
            timeout: Duration::from_secs(u64::from(settings.limits.review_minutes) * 60),
            strict_mcp: settings.claude_strict_mcp,
            resume_session: None,
        };
        let engine = self.engine(run.engine);
        let (output, usage, session) = match self
            .structured::<ReviewOutput>(run, &engine, job, token)
            .await
        {
            Ok(r) => r,
            Err(o) => return o,
        };
        if token.is_cancelled() {
            return Outcome::Cancelled;
        }

        let validated = validate::validate(output, &pr_files(&report.pr_files));
        let dropped =
            validated.dropped_unrelated + validated.dropped_unknown_path + validated.capped;
        self.st().log_mut(id).dropped = Some(i64::try_from(dropped).unwrap_or(i64::MAX));
        self.log(
            id,
            format!(
                "{} finding(s) kept; dropped {} unrelated, {} unknown path, {} over the cap",
                validated.findings.len(),
                validated.dropped_unrelated,
                validated.dropped_unknown_path,
                validated.capped
            ),
        );
        let findings = new_findings(run, &validated, Timestamp::now());
        if !findings.is_empty()
            && let Err(e) = self.db.insert_findings(findings).await
        {
            return Outcome::Failed(Failure {
                kind: ErrorKind::Process,
                message: format!("could not store the findings: {e}"),
                usage,
                session_id: session,
                resets_at: None,
            });
        }
        Outcome::Done {
            usage,
            session_id: session,
            summary: Some(prr_core::ai::StoredSummary::encode(
                &validated.summary,
                &validated.concerns,
                &validated.concern_files,
                validated
                    .intent
                    .as_ref()
                    .map(|i| prr_core::ai::Intent {
                        verdict: match i.verdict {
                            RawIntentVerdict::Matches => prr_core::ai::IntentVerdict::Matches,
                            RawIntentVerdict::More => prr_core::ai::IntentVerdict::More,
                            RawIntentVerdict::Unclear => prr_core::ai::IntentVerdict::Unclear,
                        },
                        note: i.note.clone(),
                    })
                    .as_ref(),
            )),
            chat: None,
        }
    }

    // ---- verify ----

    /// Second pass over the findings of the newest finished review at this head.
    /// Verdicts go to `ai_finding.verified`, masked evidence to `verify_note` and the job log.
    async fn run_verify(self: &Arc<Self>, run: &AiRun, token: &CancellationToken) -> Outcome {
        let id = run.id;
        let settings = self.settings().await;
        let fail = |m: String| Outcome::Failed(Failure::new(ErrorKind::Process, m));
        // The review that queued this run; only a run lost across a restart falls back to
        // the newest finished review at the head.
        let source = self.st().verify_sources.get(&id).copied();
        let review_id = match source {
            Some(s) => s,
            None => match self.db.latest_done_review(&run.pr_key, &run.head_sha).await {
                Ok(Some(r)) => r.id,
                Ok(None) => return fail("no finished review at this head to verify".into()),
                Err(e) => return fail(format!("could not read the review: {e}")),
            },
        };
        let findings: Vec<AiFinding> = match self.db.list_findings(&run.pr_key).await {
            Ok(all) => all.into_iter().filter(|f| f.run_id == review_id).collect(),
            Err(e) => return fail(format!("could not read the findings: {e}")),
        };
        if findings.is_empty() {
            self.log(id, "no findings to verify");
            return Outcome::Done {
                usage: RunUsage::default(),
                session_id: None,
                summary: None,
                chat: None,
            };
        }
        let (pr, report) = match self.prepare_context(run, &settings).await {
            Ok(p) => p,
            Err(o) => return o,
        };
        let mut files = report.files.clone();
        match context::write_findings(&report.ctx_dir, &findings) {
            Ok(f) => {
                self.st().log_mut(id).masked += f.masked;
                files.push(f);
                let _ = self.db.set_run_context_files(id, files).await;
            }
            Err(e) => return fail(format!("could not write findings.json: {e:#}")),
        }
        if token.is_cancelled() {
            return Outcome::Cancelled;
        }

        let job = EngineJob {
            kind: JobKind::Verify,
            workdir: report.ctx_dir.clone(),
            private_dir: report.private_dir.clone(),
            prompt: verify_prompt(&prompt_meta(&pr, report.rules_changed)),
            output_schema: Some(verify_schema()),
            model: run.model.clone(),
            max_turns: settings.limits.review_turns,
            timeout: Duration::from_secs(u64::from(settings.limits.review_minutes) * 60),
            strict_mcp: settings.claude_strict_mcp,
            resume_session: None,
        };
        let engine = self.engine(run.engine);
        let (output, usage, session) = match self
            .structured::<VerifyOutput>(run, &engine, job, token)
            .await
        {
            Ok(r) => r,
            Err(o) => return o,
        };
        if token.is_cancelled() {
            return Outcome::Cancelled;
        }

        let known: HashSet<i64> = findings.iter().map(|f| f.id).collect();
        let mut seen = HashSet::new();
        let mut counts = [0_usize; 3];
        for r in output.results {
            if !known.contains(&r.id) || !seen.insert(r.id) {
                self.log(id, format!("ignored result for unknown finding {}", r.id));
                continue;
            }
            let (verdict, slot) = match r.verdict {
                RawVerdict::Valid => (Verdict::Valid, 0),
                RawVerdict::Invalid => (Verdict::Invalid, 1),
                RawVerdict::Unsure => (Verdict::Unsure, 2),
            };
            let note = secrets::mask(r.evidence.trim()).0;
            let note = (!note.is_empty()).then_some(note);
            if let Err(e) = self.db.update_verified(r.id, verdict, note).await {
                return Outcome::Failed(Failure {
                    kind: ErrorKind::Process,
                    message: format!("could not store the verdicts: {e}"),
                    usage,
                    session_id: session,
                    resets_at: None,
                });
            }
            counts[slot] += 1;
            self.log(
                id,
                format!(
                    "finding {}: {:?}: {}",
                    r.id,
                    verdict,
                    clip(&secrets::mask(&r.evidence).0)
                ),
            );
        }
        self.log(
            id,
            format!(
                "verdicts: {} valid, {} invalid, {} unsure, {} without result",
                counts[0],
                counts[1],
                counts[2],
                findings.len() - seen.len().min(findings.len())
            ),
        );
        Outcome::Done {
            usage,
            session_id: session,
            summary: None,
            chat: None,
        }
    }

    // ---- draft text ----

    /// Writes the review summary text from the reviewer's drafts and accepted findings.
    /// The text is stored as is in `ai_run.summary`.
    async fn run_draft_text(self: &Arc<Self>, run: &AiRun, token: &CancellationToken) -> Outcome {
        let id = run.id;
        let settings = self.settings().await;
        let fail = |m: String| Outcome::Failed(Failure::new(ErrorKind::Process, m));
        let Some(verdict) = self.st().draft_verdicts.get(&id).cloned() else {
            return fail("the verdict of this job is lost; start it again".into());
        };
        let loaded = match self.loader.load(&run.pr_key).await {
            Ok(l) => l,
            Err(e) => return fail(format!("could not load the pull request: {e}")),
        };
        let drafts = match self.db.list_drafts(&run.pr_key).await {
            Ok(d) => d,
            Err(e) => return fail(format!("could not read the drafts: {e}")),
        };
        let accepted: Vec<AiFinding> = match self.db.list_findings(&run.pr_key).await {
            Ok(all) => all
                .into_iter()
                .filter(|f| f.status == FindingStatus::Accepted)
                .collect(),
            Err(e) => return fail(format!("could not read the findings: {e}")),
        };
        let pr = ContextPr::from(&loaded.detail);
        let report = match context::build_draft(&self.runs_root, id, &pr, &drafts, &accepted) {
            Ok(r) => r,
            Err(e) => return fail(format!("could not build the context: {e:#}")),
        };
        self.st().log_mut(id).masked += report.masked_total;
        for note in &report.notes {
            self.log(id, note.clone());
        }
        let _ = self
            .db
            .set_run_context_files(id, report.files.clone())
            .await;
        if token.is_cancelled() {
            return Outcome::Cancelled;
        }

        let job = EngineJob {
            kind: JobKind::DraftText,
            workdir: report.ctx_dir.clone(),
            private_dir: report.private_dir.clone(),
            prompt: draft_summary_prompt(&prompt_meta(&pr, false), &verdict),
            output_schema: Some(draft_summary_schema()),
            model: run.model.clone(),
            max_turns: settings.limits.review_turns,
            timeout: Duration::from_secs(u64::from(settings.limits.review_minutes) * 60),
            strict_mcp: settings.claude_strict_mcp,
            resume_session: None,
        };
        let engine = self.engine(run.engine);
        let (output, usage, session) = match self
            .structured::<DraftSummaryOutput>(run, &engine, job, token)
            .await
        {
            Ok(r) => r,
            Err(o) => return o,
        };
        if token.is_cancelled() {
            return Outcome::Cancelled;
        }
        let text = output.summary.trim();
        if text.is_empty() {
            return Outcome::Failed(Failure {
                kind: ErrorKind::InvalidOutput,
                message: "the engine returned an empty summary".into(),
                usage,
                session_id: session,
                resets_at: None,
            });
        }
        Outcome::Done {
            usage,
            session_id: session,
            summary: Some(text.to_owned()),
            chat: None,
        }
    }

    // ---- cluster summary ----

    /// Describes the shared change of a cluster from `cluster.json` and the representative's
    /// diff. The output is stored as JSON in `ai_run.summary`.
    async fn run_cluster_summary(
        self: &Arc<Self>,
        run: &AiRun,
        token: &CancellationToken,
    ) -> Outcome {
        let id = run.id;
        let settings = self.settings().await;
        let fail = |m: String| Outcome::Failed(Failure::new(ErrorKind::Process, m));
        let cluster_id = match self.db.cluster_of_summary_run(id).await {
            Ok(Some(c)) => c,
            Ok(None) => {
                return fail("the cluster of this job is gone or has a newer summary".into());
            }
            Err(e) => return fail(format!("could not read the cluster: {e}")),
        };
        let (cluster, members, summaries) = match tokio::join!(
            self.db.get_cluster(cluster_id),
            self.db.list_cluster_members(cluster_id),
            self.db.cluster_member_summaries(cluster_id),
        ) {
            (Ok(Some(c)), Ok(m), Ok(s)) => (c, m, s),
            _ => return fail("could not read the cluster".into()),
        };
        let (pr, mut report) = match self.prepare_context(run, &settings).await {
            Ok(p) => p,
            Err(o) => return o,
        };
        let titles: Vec<&str> = summaries.iter().map(|s| s.title.as_str()).collect();
        let ctx = context::ClusterContext {
            kind: cluster.kind.as_str().to_owned(),
            signature: cluster.signature.clone(),
            title: cluster.title.clone(),
            bump: bump_info(&titles).and_then(|b| serde_json::to_value(b).ok()),
            members: summaries
                .iter()
                .map(|s| {
                    let stored = members.iter().find(|m| m.pr_key == s.pr_key);
                    context::ClusterContextMember {
                        repo: s.repo.clone(),
                        number: s.pr_ref.number,
                        title: s.title.clone(),
                        author: s.author.login.clone(),
                        ci: enum_str(&s.ci_state),
                        equivalence: stored.and_then(|m| m.equivalence.as_ref()).map(enum_str),
                        reason: stored.and_then(|m| m.reason.clone()),
                        representative: s.pr_key == run.pr_key,
                    }
                })
                .collect(),
        };
        match context::write_cluster(&report.ctx_dir, &ctx) {
            Ok(file) => {
                self.st().log_mut(id).masked += file.masked;
                report.files.push(file);
            }
            Err(e) => return fail(format!("could not build the context: {e:#}")),
        }
        let _ = self
            .db
            .set_run_context_files(id, report.files.clone())
            .await;
        if token.is_cancelled() {
            return Outcome::Cancelled;
        }

        let job = EngineJob {
            kind: JobKind::ClusterSummary,
            workdir: report.ctx_dir.clone(),
            private_dir: report.private_dir.clone(),
            prompt: cluster_summary_prompt(&prompt_meta(&pr, false)),
            output_schema: Some(cluster_summary_schema()),
            model: run.model.clone(),
            max_turns: settings.limits.review_turns,
            timeout: Duration::from_secs(u64::from(settings.limits.review_minutes) * 60),
            strict_mcp: settings.claude_strict_mcp,
            resume_session: None,
        };
        let engine = self.engine(run.engine);
        let (mut output, usage, session) = match self
            .structured::<ClusterSummaryOutput>(run, &engine, job, token)
            .await
        {
            Ok(r) => r,
            Err(o) => return o,
        };
        if token.is_cancelled() {
            return Outcome::Cancelled;
        }
        output.summary = output.summary.trim().to_owned();
        output.differences.retain(|d| !d.note.trim().is_empty());
        let stored = if output.summary.is_empty() {
            None
        } else {
            serde_json::to_string(&output).ok()
        };
        let Some(stored) = stored else {
            return Outcome::Failed(Failure {
                kind: ErrorKind::InvalidOutput,
                message: "the engine returned an empty summary".into(),
                usage,
                session_id: session,
                resets_at: None,
            });
        };
        Outcome::Done {
            usage,
            session_id: session,
            summary: Some(stored),
            chat: None,
        }
    }

    /// Queues the verify run after a review that stored findings (M6 spec section 6).
    async fn chain_verify(self: &Arc<Self>, review: &AiRun) {
        if !self.settings().await.verify {
            return;
        }
        let stored = match self.db.list_findings(&review.pr_key).await {
            Ok(all) => all.iter().any(|f| f.run_id == review.id),
            Err(_) => false,
        };
        if !stored {
            return;
        }
        let new = NewRun {
            pr_key: review.pr_key.clone(),
            head_sha: review.head_sha.clone(),
            engine: review.engine,
            model: review.model.clone(),
            kind: RunKind::Verify,
            priority: review.priority,
            chat_session_id: None,
            retry_of: None,
            handed_over_from: None,
            now: Timestamp::now(),
        };
        match self.db.insert_run(new).await {
            Ok(run) => {
                self.st().verify_sources.insert(run.id, review.id);
                // A run that is already done found no entry to drop: do not keep one for
                // it. Failed and cancelled runs keep theirs, for a retry.
                if matches!(
                    self.db.get_run(run.id).await,
                    Ok(Some(r)) if r.state == RunState::Done
                ) {
                    self.st().verify_sources.remove(&run.id);
                }
                self.log(review.id, format!("verify queued as job {}", run.id));
                self.admit(&run);
            }
            Err(e) => self.log(review.id, format!("could not queue the verify run: {e}")),
        }
    }

    // ---- chat ----

    /// A queued chat turn lost its worktree (rebuilt for a new head, swept, removed). Prepares the
    /// context again the way a new turn would: a worktree for the current head, else API-only
    /// (`API only: <reason>` in the log). When the working dir changes, the engine session starts
    /// fresh with the full prompt.
    #[allow(clippy::result_large_err)]
    async fn recover_chat(
        &self,
        spec: &ChatJobSpec,
        settings: &AiSettings,
    ) -> Result<(ChatJobSpec, Option<crate::checkout::CheckoutLease>), Failure> {
        let fail = |m: String| Failure::new(ErrorKind::Process, m);
        let Some(q) = spec.question.clone() else {
            return Err(fail(
                "the worktree changed while the turn was queued; ask again".to_owned(),
            ));
        };
        let loaded = self
            .loader
            .load(&spec.pr_key)
            .await
            .map_err(|e| fail(format!("could not load the pull request: {e}")))?;
        if loaded.detail.head_sha != spec.head_sha {
            return Err(fail(
                "the pull request head changed since this turn was queued; ask again".to_owned(),
            ));
        }
        let sid = spec.chat_session_id;
        let session = self
            .db
            .get_chat_session(sid)
            .await
            .ok()
            .flatten()
            .ok_or_else(|| fail("the chat was cleared".to_owned()))?;
        if let Some(old) = &session.context_dir {
            super::chat::remove_context(&self.runs_root, old);
        }
        let pr = ContextPr::from(&loaded.detail);
        let rules = settings
            .rules
            .get(&repo_key(&pr.pr))
            .cloned()
            .unwrap_or_default();
        let report = context::build(
            loaded.adapter.as_ref(),
            &self.runs_root,
            super::chat::ctx_key(sid),
            &pr,
            &rules,
        )
        .await
        .map_err(|e| fail(format!("could not build the context: {e:#}")))?;
        let mut log = vec![
            "Chat: the worktree changed while the turn was queued; preparing the context again"
                .to_owned(),
        ];
        let mut ctx_dir = report.ctx_dir.clone();
        let mut lease = None;
        let mut checkout_prompt = None;
        if let Placed::Checkout(c) = wiring::place(
            &self.db,
            &self.worktrees,
            &spec.pr_key,
            &pr,
            &report.ctx_dir,
            &super::chat::worktree_key(sid),
            &mut log,
        )
        .await
        {
            let c = *c;
            ctx_dir = c.ctx_dir;
            checkout_prompt = Some(c.prompt);
            lease = Some(c.lease);
        }
        let _ = self
            .db
            .set_chat_context_dir(
                sid,
                Some(ctx_dir.to_string_lossy().into_owned()),
                &spec.head_sha,
                Timestamp::now(),
            )
            .await;
        let workdir = lease
            .as_ref()
            .map_or_else(|| ctx_dir.clone(), |l| l.dir.clone());
        let private_dir = super::chat::private_dir_of(&self.runs_root, &ctx_dir);
        let mut new = spec.clone();
        new.private_dir = private_dir.clone();
        // The old pending claim is useless; this turn holds the new lease itself.
        new.checkout = None;
        if !super::chat::same_dir(&spec.workdir, &workdir) {
            // Another working dir: the engine session cannot be resumed from here, and the old
            // prompt told the AI where the code was.
            log.push(
                "Chat: working directory changed since the last turn; starting a new engine session"
                    .to_owned(),
            );
            let _ = self
                .db
                .set_chat_engine_session(sid, "", Timestamp::now())
                .await;
            let full = prr_ai::schema::chat_prompt(
                &q.text,
                q.selection.as_ref(),
                q.finding.as_ref(),
                context::rules_changed_in_private(&private_dir),
                checkout_prompt.as_ref(),
            );
            new.prompt = format!(
                "Note: this chat continues in a new session; earlier messages are not visible to you.\n\n{full}"
            );
            new.resume_session = None;
            new.cost_baseline = None;
        }
        new.workdir = workdir;
        new.checkout_log.extend(log);
        Ok((new, lease))
    }

    async fn run_chat(self: &Arc<Self>, run: &AiRun, token: &CancellationToken) -> Outcome {
        let id = run.id;
        let Some(spec) = self.st().chats.get(&id).map(|c| c.spec.clone()) else {
            return Outcome::Failed(Failure::new(ErrorKind::Process, "the chat turn was lost"));
        };
        let settings = self.settings().await;
        // The worktree is held from here until the turn ends (dropped on every return). When it
        // was rebuilt or removed while the turn waited, the context is prepared again.
        let (spec, lease) = match &spec.checkout {
            Some(p) => match self.worktrees.retake(&p.lease).await {
                Some(l) if p.ctx_dir.is_dir() => (spec, Some(l)),
                _ => match self.recover_chat(&spec, &settings).await {
                    Ok(r) => r,
                    Err(f) => return Outcome::Failed(f),
                },
            },
            None => (spec, None),
        };
        for line in &spec.checkout_log {
            self.log(id, line.clone());
        }
        self.set_mode(id, lease.is_some()).await;
        let job = EngineJob {
            kind: JobKind::Chat,
            workdir: spec.workdir.clone(),
            private_dir: spec.private_dir.clone(),
            prompt: spec.prompt.clone(),
            output_schema: None,
            model: spec.model.clone(),
            max_turns: settings.limits.chat_turns,
            timeout: Duration::from_secs(u64::from(settings.limits.chat_minutes) * 60),
            strict_mcp: settings.claude_strict_mcp,
            resume_session: spec.resume_session.clone(),
        };
        let engine = self.engine(run.engine);
        match self
            .stream(id, &engine, job, token, Some(spec.chat_session_id))
            .await
        {
            StreamEnd::Error {
                kind,
                message,
                resets_at,
            } => {
                self.engine_error(
                    run,
                    kind,
                    message,
                    resets_at,
                    RunUsage::default(),
                    spec.resume_session,
                )
                .await
            }
            StreamEnd::Result {
                text,
                session_id,
                usage,
                cost_usd,
                ..
            } => {
                let turn = cost_usd.map(|t| (t - spec.cost_baseline.unwrap_or(0.0)).max(0.0));
                let usage = run_usage(usage.as_ref(), turn);
                Outcome::Done {
                    usage: usage.clone(),
                    session_id: session_id.clone(),
                    summary: None,
                    chat: Some(ChatOutcome::Done {
                        text,
                        session_id,
                        total_cost_usd: cost_usd,
                        turn_cost_usd: turn,
                        usage,
                    }),
                }
            }
        }
    }
}
