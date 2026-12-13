//! Engine layer types (M5 spec 5.1). The ones the UI sees derive `TS`.

use std::path::PathBuf;
use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// Which CLI runs a job.
/// The TS type comes from `prr-core` (single source, same serde).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EngineId {
    ClaudeCode,
    Codex,
}

impl EngineId {
    /// Env var that overrides the binary lookup (tests, e2e).
    pub fn bin_env(self) -> &'static str {
        match self {
            EngineId::ClaudeCode => "PRR_CLAUDE_BIN",
            EngineId::Codex => "PRR_CODEX_BIN",
        }
    }

    /// Binary name looked up on `PATH`.
    pub fn bin_name(self) -> &'static str {
        match self {
            EngineId::ClaudeCode => "claude",
            EngineId::Codex => "codex",
        }
    }
}

/// Later: Summary, ClusterSummary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Review,
    Chat,
    Verify,
    /// Review summary text from the reviewer's drafts (M6 spec section 7).
    DraftText,
    /// Pattern summary of a cluster (M7 spec section 8).
    ClusterSummary,
}

/// Why a job failed. Stored as text, checked in Rust (decision 109).
/// The TS type comes from `prr-core` (single source, same serde).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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

/// Token counts of one run. A field is `None` when the engine did not report it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Usage {
    #[ts(type = "number | null")]
    pub input: Option<i64>,
    #[ts(type = "number | null")]
    pub output: Option<i64>,
    #[ts(type = "number | null")]
    pub cache_read: Option<i64>,
    #[ts(type = "number | null")]
    pub cache_write: Option<i64>,
}

/// Result of probing one engine.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Detect {
    pub installed: bool,
    pub version: Option<String>,
    pub logged_in: bool,
    /// The executable in use (settings, env or PATH); `None` when not found.
    #[serde(default)]
    pub binary: Option<String>,
    /// A setup problem, e.g. "Config folder not found".
    #[serde(default)]
    pub error: Option<String>,
}

/// Where an engine's executable and config folder come from (settings, spec 8).
/// Empty = the default lookup. Plain strings as the user typed them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EngineSetup {
    /// Absolute path (a leading `~` is expanded) or a bare name looked up on `PATH`.
    pub binary: Option<String>,
    /// Passed as `CLAUDE_CONFIG_DIR` / `CODEX_HOME`; overrides the inherited var.
    pub config_dir: Option<String>,
}

/// One executable on `PATH` whose name starts with the engine name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PathCandidate {
    pub name: String,
    pub path: String,
}

/// One entry of a model dropdown. `value: None` is "Default" (no `--model`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModelOption {
    pub value: Option<String>,
    pub label: String,
}

/// Everything one engine run needs.
#[derive(Debug, Clone)]
pub struct EngineJob {
    pub kind: JobKind,
    /// Canonical context dir; the process cwd.
    pub workdir: PathBuf,
    /// Run's private dir, outside `workdir` (settings, schema, `-o` file).
    pub private_dir: PathBuf,
    pub prompt: String,
    pub output_schema: Option<Value>,
    pub model: Option<String>,
    pub max_turns: u32,
    pub timeout: Duration,
    /// Claude only: pass `--strict-mcp-config`.
    pub strict_mcp: bool,
    pub resume_session: Option<String>,
}

/// Streamed from `Engine::run`. Ends with exactly one `Result` or `Error`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EngineEvent {
    Text {
        delta: String,
    },
    Tool {
        name: String,
        detail: String,
    },
    Denied {
        tool: String,
        message: String,
    },
    RateInfo {
        status: String,
        resets_at: Option<Timestamp>,
        utilization: Option<f64>,
    },
    Result {
        output: Option<Value>,
        text: String,
        session_id: Option<String>,
        usage: Option<Usage>,
        cost_usd: Option<f64>,
    },
    Error {
        kind: ErrorKind,
        message: String,
        retryable: bool,
        resets_at: Option<Timestamp>,
    },
}
