//! prr Bitbucket Cloud client (REST 2.0). Adapter modules follow in later steps.

mod client;
pub mod wire;

pub use client::{
    BITBUCKET_BUDGET_CAPACITY, BitbucketClient, Clock, DEFAULT_BASE_URL, NoSleepClock, Priority,
    TokioClock, pagelen,
};
