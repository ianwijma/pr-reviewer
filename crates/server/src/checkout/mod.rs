//! Checkout mode part A: git runner, remote matching and the worktree manager.

pub mod discover;
pub mod git;
pub mod remote;
pub mod routes;
pub mod wiring;
pub mod worktree;

pub use git::{Git, GitError, Kind};
pub use remote::{
    DetectedCheckout, detect_checkout, find_matching_remote, fork_url, parse_remote_url,
};
pub use worktree::{
    CheckoutLease, CheckoutRequest, FreeSpace, PendingLease, SweepStats, Usage, WorktreeManager,
};

#[cfg(test)]
mod tests;
