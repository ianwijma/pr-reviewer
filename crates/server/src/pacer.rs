//! Pacing of the forge writes of a bulk run, per account (M7 spec 9, A8, plan 4.5).
//!
//! GitHub: at least 750 ms between two writes of an account (at most 80 a minute), and a
//! rate-limit answer pushes the next write out by its `retry-after` / reset time. Bitbucket: the
//! run is sequential, there is no gap, but a 429 still pushes the next write out.
//!
//! Times are `tokio::time::Instant`, so a test with a paused clock sees exact gaps.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use prr_core::model::Forge;
use prr_forge::ForgeError;
use tokio::time::Instant;

/// Least time between two writes of one GitHub account.
pub const GITHUB_GAP: Duration = Duration::from_millis(750);
/// Wait used when a rate-limit answer names no time.
pub const DEFAULT_BACKOFF: Duration = Duration::from_secs(60);
/// Longest rate-limit wait the engine sits out; beyond it the step fails and the user retries.
pub const MAX_WAIT: Duration = Duration::from_secs(300);

/// The least gap between two writes of `forge`.
pub fn min_gap(forge: Forge) -> Duration {
    match forge {
        Forge::Github => GITHUB_GAP,
        Forge::Bitbucket => Duration::ZERO,
    }
}

/// How long the forge asked us to wait, when `e` is a rate-limit answer.
pub fn rate_wait(e: &ForgeError) -> Option<Duration> {
    match e {
        ForgeError::SecondaryLimit { retry_after, .. } => {
            Some(retry_after.unwrap_or(DEFAULT_BACKOFF))
        }
        ForgeError::RateLimited { reset_at, .. } => Some(match reset_at {
            Some(t) => {
                let secs = t.as_second() - Timestamp::now().as_second();
                // The reset can already be past by the time the answer is read.
                Duration::from_secs(u64::try_from(secs).unwrap_or(0).max(1))
            }
            None => DEFAULT_BACKOFF,
        }),
        _ => None,
    }
}

/// When each account may write next.
#[derive(Debug, Default)]
pub struct Pacer {
    next: Mutex<HashMap<i64, Instant>>,
}

impl Pacer {
    /// Wait until `account` may write, and reserve the slot: the write after this one waits at
    /// least `min_gap(forge)` more.
    pub async fn wait(&self, account: i64, forge: Forge) {
        let start = {
            let mut next = self.next.lock().unwrap_or_else(PoisonError::into_inner);
            let now = Instant::now();
            let start = next.get(&account).copied().map_or(now, |t| t.max(now));
            next.insert(account, start + min_gap(forge));
            start
        };
        tokio::time::sleep_until(start).await;
    }

    /// The forge refused for now: no write of `account` before `wait` has passed.
    pub fn back_off(&self, account: i64, wait: Duration) {
        let until = Instant::now() + wait;
        let mut next = self.next.lock().unwrap_or_else(PoisonError::into_inner);
        let slot = next.entry(account).or_insert(until);
        *slot = (*slot).max(until);
    }
}
