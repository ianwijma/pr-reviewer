//! prr Bitbucket Cloud client (REST 2.0) and the `ForgeAdapter` read side.
//! Writes live in `write` and `tasks`.

mod adapter;
mod client;
pub mod followup;
pub mod inbox;
pub mod mapping;
pub mod people;
pub mod review;
pub mod tasks;
pub mod wire;
pub mod write;

pub use adapter::BitbucketAdapter;
pub use client::{
    BITBUCKET_BUDGET_CAPACITY, BitbucketClient, Clock, DEFAULT_BASE_URL, NoSleepClock, Priority,
    TokioClock, pagelen,
};
pub use inbox::{
    MAX_REPOS_PER_CYCLE, RepoKey, RepoPlan, apply_last_reviewed, plan_repos, repo_cap,
};
pub use mapping::same_sha;
pub use people::{PeopleCtx, PeopleState, people_cap};
pub use write::MergePoll;
