//! prr GitHub client and `GitHubAdapter`.

mod adapter;
mod client;
mod followup;
mod inbox;
mod mapping;
mod meta;
mod review;
mod write;

pub use adapter::GitHubAdapter;
pub use client::{
    BudgetTracker, Clock, DEFAULT_BASE_URL, GitHubClient, GraphqlError, GraphqlResponse,
    NoSleepClock, TokioClock,
};
pub use inbox::{MAX_QUERY_CHARS, RESULT_CAP, chunk_repo_queries};
pub use meta::{RateInfo, ResponseMeta, Sso};
pub use write::merge_blockers;
