//! prr AI engine layer (M5 spec 5): runs Claude Code and Codex CLIs read-only.
//! Pure library: no axum, no DB. The server owns the queue and the context.

use async_trait::async_trait;
use futures_util::stream::BoxStream;
use tokio_util::sync::CancellationToken;

pub mod claude;
pub mod codex;
pub mod detect;
pub mod models;
pub mod process;
pub mod schema;
pub mod types;
pub mod validate;

// Engine slots, filled by later work packages:
// pub mod claude; // WP2
// pub mod codex;  // WP4

pub use types::{
    Detect, EngineEvent, EngineId, EngineJob, EngineSetup, ErrorKind, JobKind, ModelOption,
    PathCandidate, Usage,
};

/// One AI CLI. `run` streams events and ends with one `Result` or `Error`.
/// Cancelling the token kills the process group.
#[async_trait]
pub trait Engine: Send + Sync {
    fn id(&self) -> EngineId;
    /// Installed, version, logged in (cached 60 s).
    async fn detect(&self) -> Detect;
    /// Model dropdown entries, "Default" first (cached 60 s).
    async fn models(&self) -> Vec<ModelOption>;
    fn run(&self, job: EngineJob, cancel: CancellationToken) -> BoxStream<'static, EngineEvent>;
}
