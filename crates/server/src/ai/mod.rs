//! M5 AI job service: context builder, secrets scanner (spec section 6), job
//! queue and run pipeline (spec section 8).

pub mod chat;
pub mod context;
pub mod jobs;
pub mod queue;
pub mod routes;
pub mod secrets;
pub mod status;

pub use jobs::{
    AiCtx, AiError, ChatHandle, ChatJobSpec, ChatOutcome, EngineStatus, EnginesStatus, EventSink,
    ForgeLoader, JobDetail, LoadedPr, Origin, PrLoader, QueuedJob, SkipReason, Skipped,
    StartResult, repo_key,
};
