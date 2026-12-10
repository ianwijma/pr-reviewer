//! Job queue and pause state (M5 spec section 8). Pure data, no I/O: the job
//! service in `jobs.rs` owns the lock around it.
//!
//! Priority: chat 0, open PR 1, preview/next 2, list-started 3. FIFO inside a
//! level. A global cap (settings `maxConcurrent`) and a cap of 2 per engine.

use std::collections::HashMap;

use jiff::Timestamp;
use prr_core::ai::EngineId;

/// Running jobs per engine.
pub const PER_ENGINE_CAP: usize = 2;

pub const PRIORITY_CHAT: i64 = 0;
pub const PRIORITY_OPEN_PR: i64 = 1;
pub const PRIORITY_PREVIEW: i64 = 2;
pub const PRIORITY_LIST: i64 = 3;

/// One queued job. The run row in the database is the truth; this is the order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub run_id: i64,
    pub engine: EngineId,
    pub priority: i64,
    seq: u64,
}

/// Queued entries plus the set of running ones.
#[derive(Debug, Default)]
pub struct Queue {
    queued: Vec<Entry>,
    running: HashMap<i64, EngineId>,
    next_seq: u64,
}

impl Queue {
    pub fn push(&mut self, run_id: i64, engine: EngineId, priority: i64) {
        self.next_seq += 1;
        self.queued.push(Entry {
            run_id,
            engine,
            priority,
            seq: self.next_seq,
        });
    }

    /// Removes a queued entry. False when it was not queued.
    pub fn remove(&mut self, run_id: i64) -> bool {
        let before = self.queued.len();
        self.queued.retain(|e| e.run_id != run_id);
        self.queued.len() != before
    }

    pub fn is_queued(&self, run_id: i64) -> bool {
        self.queued.iter().any(|e| e.run_id == run_id)
    }

    pub fn is_running(&self, run_id: i64) -> bool {
        self.running.contains_key(&run_id)
    }

    pub fn queued_count(&self, engine: EngineId) -> usize {
        self.queued.iter().filter(|e| e.engine == engine).count()
    }

    pub fn running_count(&self, engine: EngineId) -> usize {
        self.running.values().filter(|e| **e == engine).count()
    }

    pub fn running_total(&self) -> usize {
        self.running.len()
    }

    /// Queued run ids of `engine`, in start order.
    pub fn queued_of(&self, engine: EngineId) -> Vec<i64> {
        let mut v: Vec<&Entry> = self.queued.iter().filter(|e| e.engine == engine).collect();
        v.sort_by_key(|e| (e.priority, e.seq));
        v.into_iter().map(|e| e.run_id).collect()
    }

    /// Re-targets a queued entry to another engine (hand-over); the place in line is kept.
    pub fn retarget(&mut self, run_id: i64, engine: EngineId) -> bool {
        match self.queued.iter_mut().find(|e| e.run_id == run_id) {
            Some(e) => {
                e.engine = engine;
                true
            }
            None => false,
        }
    }

    /// A running job ended without finishing (hand-over): forget it as running.
    pub fn finish(&mut self, run_id: i64) {
        self.running.remove(&run_id);
    }

    /// Moves every entry that may start now from queued to running, best first.
    /// `paused` says whether an engine takes no new jobs.
    pub fn start_ready(
        &mut self,
        global_cap: usize,
        paused: impl Fn(EngineId) -> bool,
    ) -> Vec<Entry> {
        let mut started = Vec::new();
        while self.running.len() < global_cap {
            let best = self
                .queued
                .iter()
                .enumerate()
                .filter(|(_, e)| !paused(e.engine) && self.running_count(e.engine) < PER_ENGINE_CAP)
                .min_by_key(|(_, e)| (e.priority, e.seq))
                .map(|(i, _)| i);
            let Some(i) = best else { break };
            let e = self.queued.remove(i);
            self.running.insert(e.run_id, e.engine);
            started.push(e);
        }
        started
    }
}

/// Why an engine takes no new jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PauseReason {
    User,
    Limit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pause {
    /// `None`: until the user resumes.
    pub until: Option<Timestamp>,
    pub reason: PauseReason,
}

/// Whole-queue pause plus a pause per engine.
#[derive(Debug, Default)]
pub struct Pauses {
    all: bool,
    engines: HashMap<EngineId, Pause>,
}

impl Pauses {
    pub fn is_paused(&self, engine: EngineId, now: Timestamp) -> bool {
        self.all || self.of(engine, now).is_some()
    }

    pub fn all(&self) -> bool {
        self.all
    }

    /// The pause of one engine, `None` when none is set or it has ended.
    pub fn of(&self, engine: EngineId, now: Timestamp) -> Option<Pause> {
        self.engines
            .get(&engine)
            .copied()
            .filter(|p| p.until.is_none_or(|u| u > now))
    }

    pub fn pause_all(&mut self) {
        self.all = true;
    }

    pub fn pause(&mut self, engine: EngineId, pause: Pause) {
        self.engines.insert(engine, pause);
    }

    /// Clears one engine; `None` clears the whole-queue pause and every engine. True when something changed.
    pub fn resume(&mut self, engine: Option<EngineId>) -> bool {
        match engine {
            Some(e) => self.engines.remove(&e).is_some(),
            None => {
                let changed = self.all || !self.engines.is_empty();
                self.all = false;
                self.engines.clear();
                changed
            }
        }
    }

    /// Drops pauses that ended before `now`; returns their engines and reasons.
    pub fn expire(&mut self, now: Timestamp) -> Vec<(EngineId, PauseReason)> {
        let gone: Vec<(EngineId, PauseReason)> = self
            .engines
            .iter()
            .filter(|(_, p)| p.until.is_some_and(|u| u <= now))
            .map(|(e, p)| (*e, p.reason))
            .collect();
        for (e, _) in &gone {
            self.engines.remove(e);
        }
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: EngineId = EngineId::ClaudeCode;
    const X: EngineId = EngineId::Codex;

    #[test]
    fn priority_then_fifo() {
        let mut q = Queue::default();
        q.push(1, C, PRIORITY_LIST);
        q.push(2, C, PRIORITY_OPEN_PR);
        q.push(3, C, PRIORITY_OPEN_PR);
        q.push(4, C, PRIORITY_CHAT);
        let ids: Vec<i64> = q
            .start_ready(10, |_| false)
            .iter()
            .map(|e| e.run_id)
            .collect();
        // Per engine cap 2: chat first, then the older open PR job.
        assert_eq!(ids, [4, 2]);
        q.finish(4);
        let next: Vec<i64> = q
            .start_ready(10, |_| false)
            .iter()
            .map(|e| e.run_id)
            .collect();
        assert_eq!(next, [3]);
    }

    #[test]
    fn caps() {
        let mut q = Queue::default();
        for i in 1..=3 {
            q.push(i, C, 1);
        }
        q.push(4, X, 1);
        // Global cap 2: two Claude jobs.
        assert_eq!(q.start_ready(2, |_| false).len(), 2);
        assert_eq!(q.running_count(C), 2);
        q.finish(1);
        // Room for one more; the Claude job 3 comes before Codex job 4 (older).
        let more = q.start_ready(2, |_| false);
        assert_eq!(more.len(), 1);
        assert_eq!(more[0].run_id, 3);
    }

    #[test]
    fn per_engine_cap_does_not_block_the_other_engine() {
        let mut q = Queue::default();
        for i in 1..=3 {
            q.push(i, C, 1);
        }
        q.push(4, X, 3);
        let ids: Vec<i64> = q
            .start_ready(4, |_| false)
            .iter()
            .map(|e| e.run_id)
            .collect();
        assert_eq!(ids, [1, 2, 4]);
    }

    #[test]
    fn paused_engine_keeps_its_jobs() {
        let mut q = Queue::default();
        q.push(1, C, 0);
        q.push(2, X, 3);
        let ids: Vec<i64> = q
            .start_ready(4, |e| e == C)
            .iter()
            .map(|e| e.run_id)
            .collect();
        assert_eq!(ids, [2]);
        assert!(q.is_queued(1));
    }

    #[test]
    fn pauses_expire_and_resume() {
        let now: Timestamp = "2030-01-01T00:00:00Z".parse().unwrap();
        let later: Timestamp = "2030-01-01T01:00:00Z".parse().unwrap();
        let mut p = Pauses::default();
        p.pause(
            C,
            Pause {
                until: Some(later),
                reason: PauseReason::Limit,
            },
        );
        assert!(p.is_paused(C, now));
        assert!(!p.is_paused(X, now));
        assert!(!p.is_paused(C, later));
        assert_eq!(p.expire(later), vec![(C, PauseReason::Limit)]);
        p.pause_all();
        assert!(p.is_paused(X, now));
        assert!(p.resume(None));
        assert!(!p.is_paused(X, now));
    }
}
