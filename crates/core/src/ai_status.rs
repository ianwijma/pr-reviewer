//! Latest AI review state per PR, for the inbox AI column and the PR header chip
//! (M5 fix C4). Read only; one query, no per-PR round trips.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::ai::{EngineId, RunState};
use crate::db::{Db, DbResult};
use crate::write::enum_col;

/// The newest review run of one PR and, when it has findings, how many are still open.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PrAiStatus {
    pub pr_key: String,
    pub state: RunState,
    pub engine: EngineId,
    pub head_sha: String,
    /// Open findings of that run (accepted and dismissed ones are decided already).
    pub open_findings: u32,
}

impl Db {
    /// Newest review run of every PR that has one (by run id), with its open finding count.
    pub async fn pr_ai_status(&self) -> DbResult<Vec<PrAiStatus>> {
        self.read(|c| {
            let mut st = c.prepare(
                "SELECT r.pr_key, r.state, r.engine, r.head_sha, \
                        (SELECT COUNT(*) FROM ai_finding f WHERE f.run_id = r.id AND f.status = 'open') \
                 FROM ai_run r \
                 WHERE r.kind = 'review' \
                   AND r.id = (SELECT MAX(x.id) FROM ai_run x WHERE x.pr_key = r.pr_key AND x.kind = 'review') \
                 ORDER BY r.pr_key",
            )?;
            st.query_map([], |row| {
                Ok(PrAiStatus {
                    pr_key: row.get(0)?,
                    state: enum_col(row, 1)?,
                    engine: enum_col(row, 2)?,
                    head_sha: row.get(3)?,
                    open_findings: row.get::<_, i64>(4)?.max(0) as u32,
                })
            })?
            .collect()
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{Anchor, Category, NewFinding, NewRun, RunDone, RunKind, RunUsage, Severity};
    use crate::review::DiffSide;

    fn ts(s: &str) -> jiff::Timestamp {
        s.parse().unwrap()
    }

    fn run(pr: &str, head: &str, kind: RunKind) -> NewRun {
        NewRun {
            pr_key: pr.into(),
            head_sha: head.into(),
            engine: EngineId::ClaudeCode,
            model: None,
            kind,
            priority: 1,
            chat_session_id: None,
            retry_of: None,
            handed_over_from: None,
            now: ts("2026-12-10T10:00:00Z"),
        }
    }

    fn finding(run_id: i64, pr: &str) -> NewFinding {
        NewFinding {
            run_id,
            pr_key: pr.into(),
            path: "src/a.rs".into(),
            side: DiffSide::Right,
            anchor: Anchor::Line,
            start_line: Some(3),
            end_line: Some(5),
            severity: Severity::High,
            category: Category::ErrorHandling,
            title: "t".into(),
            body: "b".into(),
            evidence: "e".into(),
            confidence: 0.8,
            in_diff: true,
            now: ts("2026-12-10T10:05:00Z"),
        }
    }

    fn done() -> RunDone {
        RunDone {
            usage: RunUsage::default(),
            session_id: None,
            summary: None,
            now: ts("2026-12-10T10:10:00Z"),
        }
    }

    #[tokio::test]
    async fn latest_review_run_per_pr_with_open_findings() {
        let db = Db::open_in_memory().await.unwrap();
        // PR 1: done with two findings, one of them dismissed later.
        let a = db
            .insert_run(run("gh:o/r#1", "h1", RunKind::Review))
            .await
            .unwrap();
        db.set_run_running(a.id, ts("2026-12-10T10:01:00Z"))
            .await
            .unwrap();
        db.set_run_done(a.id, done()).await.unwrap();
        db.insert_findings(vec![finding(a.id, "gh:o/r#1"), finding(a.id, "gh:o/r#1")])
            .await
            .unwrap();
        // PR 2: a done run, then a newer queued one: the newer one is the state.
        let b = db
            .insert_run(run("gh:o/r#2", "h1", RunKind::Review))
            .await
            .unwrap();
        db.set_run_running(b.id, ts("2026-12-10T10:01:00Z"))
            .await
            .unwrap();
        db.set_run_done(b.id, done()).await.unwrap();
        db.insert_run(run("gh:o/r#2", "h2", RunKind::Review))
            .await
            .unwrap();
        // PR 3: only a chat run, no review state.
        db.insert_run(run("gh:o/r#3", "h1", RunKind::Chat))
            .await
            .unwrap();

        let got = db.pr_ai_status().await.unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].pr_key, "gh:o/r#1");
        assert_eq!((got[0].state, got[0].open_findings), (RunState::Done, 2));
        assert_eq!(got[1].pr_key, "gh:o/r#2");
        assert_eq!((got[1].state, got[1].open_findings), (RunState::Queued, 0));
        assert_eq!(got[1].head_sha, "h2");
    }
}
