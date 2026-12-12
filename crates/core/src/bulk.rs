//! M7 bulk and clusters: shared model types and the storage of clusters, bulk runs, items and
//! steps (migration V8, spec 4). The grouping and eligibility logic is in `cluster.rs`.

use std::collections::{BTreeMap, HashMap};

use jiff::Timestamp;
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::cluster::{
    BumpInfo, ClusterCandidate, ClusterKind, ClusterPattern, ExcludeReason, MIN_MEMBERS,
    StoredGroup,
};
use crate::db::{Db, DbResult, ts_col, ts_col_opt, ts_text};
use crate::equivalence::Equivalence;
use crate::model::CiState;
use crate::risk::RiskTier;
use crate::write::{enum_col, enum_text};

// ---- model types ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum BulkAction {
    Approve,
    RequestChanges,
    Comment,
    Done,
    Snooze,
    Tag,
}

impl BulkAction {
    /// Approve, request changes and comment go to the forge; the rest is local.
    pub fn is_forge(self) -> bool {
        matches!(self, Self::Approve | Self::RequestChanges | Self::Comment)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum BulkRunState {
    Running,
    Finished,
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum BulkStepKind {
    Review,
    Verdict,
    Comment,
    Note,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum BulkStepState {
    Pending,
    Posting,
    Posted,
    Failed,
    /// The call may have reached the forge (restart while posting); confirm before a retry.
    Unknown,
}

/// State of an item, derived from its steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum BulkItemState {
    LeftOut,
    Pending,
    Posting,
    Posted,
    Failed,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkStep {
    pub kind: BulkStepKind,
    pub state: BulkStepState,
    #[ts(optional)]
    pub remote_id: Option<String>,
    #[ts(optional)]
    pub error: Option<String>,
    #[ts(optional)]
    pub started_at: Option<Timestamp>,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkItem {
    pub pr_key: String,
    pub position: u32,
    #[ts(optional)]
    pub head_sha: Option<String>,
    /// Why the PR was left out; `None` = a target.
    #[ts(optional)]
    pub left_out: Option<ExcludeReason>,
    pub state: BulkItemState,
    pub steps: Vec<BulkStep>,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkRun {
    #[ts(type = "number")]
    pub id: i64,
    /// `bulk-NNNN`, as in `action_log.bulk_id`.
    pub bulk_id: String,
    pub action: BulkAction,
    #[ts(type = "number", optional)]
    pub cluster_id: Option<i64>,
    #[ts(optional)]
    pub cluster_title: Option<String>,
    #[ts(optional)]
    pub body: Option<String>,
    #[ts(type = "unknown", optional)]
    pub params: Option<serde_json::Value>,
    pub state: BulkRunState,
    pub created_at: Timestamp,
    #[ts(optional)]
    pub finished_at: Option<Timestamp>,
    pub items: Vec<BulkItem>,
}

/// `bulk-0007`: the id shown for a run and written to `action_log.bulk_id`.
pub fn bulk_id(run_id: i64) -> String {
    format!("bulk-{run_id:04}")
}

/// Item state from its steps: left out, else unknown > posting > failed, all posted, else pending.
/// An item without steps (a local action) counts as posted.
pub fn item_state(left_out: bool, steps: &[BulkStep]) -> BulkItemState {
    if left_out {
        return BulkItemState::LeftOut;
    }
    let any = |s| steps.iter().any(|x| x.state == s);
    if any(BulkStepState::Unknown) {
        BulkItemState::Unknown
    } else if any(BulkStepState::Posting) {
        BulkItemState::Posting
    } else if any(BulkStepState::Failed) {
        BulkItemState::Failed
    } else if any(BulkStepState::Pending) {
        BulkItemState::Pending
    } else {
        BulkItemState::Posted
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkTarget {
    pub pr_key: String,
    pub head_sha: String,
    pub forge: String,
    pub repo: String,
    pub title: String,
    pub ci: CiState,
    #[ts(optional)]
    pub risk: Option<RiskTier>,
    /// `Done`, `Snoozed`, `draft`, ... shown in the Note column.
    #[ts(optional)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkExcluded {
    pub pr_key: String,
    pub reason: ExcludeReason,
    /// E.g. the sensitive glob.
    #[ts(optional)]
    pub detail: Option<String>,
}

/// How many PRs a run posts to each forge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkPosting {
    pub github: u32,
    pub bitbucket: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BulkPreview {
    pub targets: Vec<BulkTarget>,
    pub excluded: Vec<BulkExcluded>,
    pub posting: BulkPosting,
    /// Phrase to type above 10 targets.
    #[ts(optional)]
    pub confirm_phrase: Option<String>,
}

/// A cluster a PR is in, shown as an inbox badge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClusterBadge {
    #[ts(type = "number")]
    pub id: i64,
    pub title: String,
    pub kind: ClusterKind,
}

/// Where a cluster stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ClusterStatus {
    NotStarted,
    RepresentativeReviewed,
    Sampled,
    Done,
}

/// A row of the cluster list. The server fills the counts and mixes from live data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClusterSummary {
    #[ts(type = "number")]
    pub id: i64,
    pub kind: ClusterKind,
    pub signature: String,
    pub title: String,
    pub member_count: u32,
    pub eligible_count: u32,
    pub forges: Vec<String>,
    pub risk_mix: BTreeMap<String, u32>,
    pub ci_mix: BTreeMap<String, u32>,
    pub status: ClusterStatus,
}

/// One member of one cluster as stored (equivalence, pick, removal).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClusterMember {
    pub pr_key: String,
    /// Member head the equivalence is for.
    #[ts(optional)]
    pub head_sha: Option<String>,
    /// Representative head it was compared against.
    #[ts(optional)]
    pub rep_head: Option<String>,
    #[ts(optional)]
    pub equivalence: Option<Equivalence>,
    #[ts(optional)]
    pub reason: Option<String>,
    pub sampled: bool,
    pub removed: bool,
}

/// Viewed files of a PR at its current head (GitHub native viewed, Bitbucket `file_viewed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ViewedProgress {
    pub viewed: u32,
    pub total: u32,
}

/// Where a member stands in the sample (spec 6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SampleState {
    /// Picked and every file viewed.
    Viewed,
    /// Picked, not viewed yet.
    ToOpen,
    NotPicked,
}

/// One member of a cluster with its live data (inbox cache, local state, viewed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClusterMemberView {
    pub pr_key: String,
    pub forge: String,
    pub repo: String,
    pub number: u32,
    pub title: String,
    pub author: String,
    pub url: String,
    pub head_sha: String,
    pub ci: CiState,
    #[ts(optional)]
    pub risk: Option<RiskTier>,
    /// Touches a sensitive path, lockfiles included (forced pick).
    pub sensitive: bool,
    pub draft: bool,
    pub mine: bool,
    pub done: bool,
    pub snoozed: bool,
    pub is_representative: bool,
    /// Result of the equivalence check at the current heads; `None` = not checked or stale.
    #[ts(optional)]
    pub equivalence: Option<Equivalence>,
    #[ts(optional)]
    pub reason: Option<String>,
    /// A result exists but a head moved since.
    pub stale: bool,
    pub sampled: bool,
    pub sample: SampleState,
    /// Known for the representative and the picked members only.
    #[ts(optional)]
    pub viewed: Option<ViewedProgress>,
    /// The other clusters this PR is in.
    pub other_clusters: Vec<ClusterBadge>,
    /// Would pass the approve checks in this cluster.
    pub eligible: bool,
    #[ts(optional)]
    pub exclude: Option<ExcludeReason>,
    /// E.g. the sensitive glob.
    #[ts(optional)]
    pub exclude_detail: Option<String>,
}

/// One cluster-wide safety check of the screen (spec 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SafetyCheck {
    /// `equivalence`, `representative`, `sample`, `ci`, `sensitive`.
    pub id: String,
    pub ok: bool,
    #[ts(optional)]
    pub detail: Option<String>,
}

/// The cluster screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClusterDetail {
    pub summary: ClusterSummary,
    #[ts(optional)]
    pub representative: Option<String>,
    /// Viewed progress of the representative.
    #[ts(optional)]
    pub representative_progress: Option<ViewedProgress>,
    #[ts(optional)]
    pub sample_size: Option<u32>,
    pub suggested_sample: u32,
    /// Members the sample vouches for (`Same`, not mine, not draft, not the representative).
    pub sample_pool: u32,
    /// Pool members picked because they touch a sensitive path.
    pub sample_forced: u32,
    pub sample_done: bool,
    #[ts(optional)]
    pub bump: Option<BumpInfo>,
    /// What the members share: files, title template, diff shape.
    pub pattern: ClusterPattern,
    #[ts(type = "number", optional)]
    pub summary_run_id: Option<i64>,
    pub safety: Vec<SafetyCheck>,
    pub members: Vec<ClusterMemberView>,
}

// ---- storage types ----

/// A stored cluster with its count of active (not removed) members.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClusterRow {
    pub id: i64,
    pub signature: String,
    pub kind: ClusterKind,
    pub title: String,
    pub representative: Option<String>,
    pub sample_size: Option<i64>,
    pub summary_run_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub active_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBulkItem {
    pub pr_key: String,
    pub head_sha: Option<String>,
    pub left_out: Option<ExcludeReason>,
    /// Steps in the order they run (empty for local actions and left-out items).
    pub steps: Vec<BulkStepKind>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewBulkRun {
    pub action: BulkAction,
    pub cluster_id: Option<i64>,
    pub cluster_title: Option<String>,
    pub body: Option<String>,
    pub params: Option<serde_json::Value>,
    /// Local runs are written `finished`; forge runs start `running`.
    pub finished: bool,
    pub now: Timestamp,
    pub items: Vec<NewBulkItem>,
}

/// Result of a step call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepOutcome {
    Posted {
        remote_id: Option<String>,
    },
    Failed {
        error: String,
    },
    /// The call may have reached the forge (timeout, gateway error): the retry checks first.
    Unknown {
        error: String,
    },
}

/// What the start-up pass changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InterruptCounts {
    pub runs: usize,
    pub steps: usize,
}

const CLUSTER_COLS: &str = "c.id, c.signature, c.kind, c.title, c.representative, c.sample_size, \
     c.summary_run_id, c.created_at, c.updated_at, \
     (SELECT COUNT(*) FROM cluster_member m WHERE m.cluster_id = c.id AND m.removed = 0)";

fn cluster_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ClusterRow> {
    let kind: String = r.get(2)?;
    Ok(ClusterRow {
        id: r.get(0)?,
        signature: r.get(1)?,
        kind: ClusterKind::parse(&kind).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                2,
                rusqlite::types::Type::Text,
                format!("unknown cluster kind {kind}").into(),
            )
        })?,
        title: r.get(3)?,
        representative: r.get(4)?,
        sample_size: r.get(5)?,
        summary_run_id: r.get(6)?,
        created_at: ts_col(r, 7)?,
        updated_at: ts_col(r, 8)?,
        active_count: r.get(9)?,
    })
}

fn member_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ClusterMember> {
    let eq: Option<String> = r.get(3)?;
    Ok(ClusterMember {
        pr_key: r.get(0)?,
        head_sha: r.get(1)?,
        rep_head: r.get(2)?,
        equivalence: eq
            .map(|s| {
                serde_json::from_value(serde_json::Value::String(s)).map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        3,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })
            })
            .transpose()?,
        reason: r.get(4)?,
        sampled: r.get(5)?,
        removed: r.get(6)?,
    })
}

fn upsert_cluster_tx(
    tx: &Transaction<'_>,
    c: &ClusterCandidate,
    now: &str,
) -> rusqlite::Result<i64> {
    let id: i64 = tx.query_row(
        "INSERT INTO cluster (signature, kind, title, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?4) \
         ON CONFLICT(signature) DO UPDATE SET title = excluded.title, updated_at = excluded.updated_at \
         RETURNING id",
        params![c.signature, c.kind.as_str(), c.title, now],
        |r| r.get(0),
    )?;
    // A member I removed keeps its row, so INSERT OR IGNORE never brings it back.
    for pr in &c.members {
        tx.execute(
            "INSERT OR IGNORE INTO cluster_member (cluster_id, pr_key) VALUES (?1, ?2)",
            params![id, pr],
        )?;
    }
    let existing: Vec<String> = tx
        .prepare("SELECT pr_key FROM cluster_member WHERE cluster_id = ?1 AND removed = 0")?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for pr in existing.iter().filter(|k| !c.members.contains(k)) {
        tx.execute(
            "DELETE FROM cluster_member WHERE cluster_id = ?1 AND pr_key = ?2",
            params![id, pr],
        )?;
    }
    Ok(id)
}

fn step_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(String, BulkStep)> {
    Ok((
        r.get(0)?,
        BulkStep {
            kind: enum_col(r, 1)?,
            state: enum_col(r, 2)?,
            remote_id: r.get(3)?,
            error: r.get(4)?,
            started_at: ts_col_opt(r, 5)?,
            updated_at: ts_col(r, 6)?,
        },
    ))
}

fn load_runs(
    c: &rusqlite::Connection,
    run_id: Option<i64>,
    limit: i64,
) -> rusqlite::Result<Vec<BulkRun>> {
    let mut st = c.prepare(
        "SELECT id, action, cluster_id, cluster_title, body, params, state, created_at, finished_at \
         FROM bulk_run WHERE (?1 IS NULL OR id = ?1) ORDER BY id DESC LIMIT ?2",
    )?;
    let mut runs: Vec<BulkRun> = st
        .query_map(params![run_id, limit], |r| {
            let params_text: Option<String> = r.get(5)?;
            let id: i64 = r.get(0)?;
            Ok(BulkRun {
                id,
                bulk_id: bulk_id(id),
                action: enum_col(r, 1)?,
                cluster_id: r.get(2)?,
                cluster_title: r.get(3)?,
                body: r.get(4)?,
                params: params_text.and_then(|t| serde_json::from_str(&t).ok()),
                state: enum_col(r, 6)?,
                created_at: ts_col(r, 7)?,
                finished_at: ts_col_opt(r, 8)?,
                items: Vec::new(),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    for run in &mut runs {
        let mut steps: HashMap<String, Vec<BulkStep>> = HashMap::new();
        let mut st = c.prepare(
            "SELECT pr_key, kind, state, remote_id, error, started_at, updated_at \
             FROM bulk_step WHERE run_id = ?1 ORDER BY rowid",
        )?;
        for s in st.query_map([run.id], step_row)? {
            let (pr, step) = s?;
            steps.entry(pr).or_default().push(step);
        }
        let mut st = c.prepare(
            "SELECT pr_key, position, head_sha, left_out, updated_at FROM bulk_item \
             WHERE run_id = ?1 ORDER BY position, pr_key",
        )?;
        let items: Vec<BulkItem> = st
            .query_map([run.id], |r| {
                let pr_key: String = r.get(0)?;
                let left: Option<String> = r.get(3)?;
                let left_out = left.as_deref().and_then(ExcludeReason::from_code);
                let steps = steps.remove(&pr_key).unwrap_or_default();
                Ok(BulkItem {
                    state: item_state(left.is_some(), &steps),
                    pr_key,
                    position: r.get(1)?,
                    head_sha: r.get(2)?,
                    left_out,
                    steps,
                    updated_at: ts_col(r, 4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        run.items = items;
    }
    Ok(runs)
}

impl Db {
    // ---- clusters ----

    /// The stored groups the pure recompute needs (members and removed members per signature).
    pub async fn stored_cluster_groups(&self) -> DbResult<Vec<StoredGroup>> {
        self.read(|c| {
            let mut map: BTreeMap<String, StoredGroup> = BTreeMap::new();
            let mut st = c.prepare(
                "SELECT c.signature, m.pr_key, m.removed FROM cluster c \
                 JOIN cluster_member m ON m.cluster_id = c.id ORDER BY c.signature, m.pr_key",
            )?;
            for row in st.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            })? {
                let (sig, pr, removed) = row?;
                let g = map.entry(sig.clone()).or_insert_with(|| StoredGroup {
                    signature: sig,
                    ..StoredGroup::default()
                });
                g.members.push(pr.clone());
                if removed {
                    g.removed.push(pr);
                }
            }
            Ok(map.into_values().collect())
        })
        .await
    }

    /// Store a recompute: upsert every candidate by signature (title and members follow, my
    /// representative, sample size, picks, equivalence and removals stay, a removed member is
    /// never re-added), drop members that left a group, and empty clusters that no longer exist.
    /// Returns the ids in candidate order.
    pub async fn recompute_clusters(
        &self,
        candidates: Vec<ClusterCandidate>,
        now: Timestamp,
    ) -> DbResult<Vec<i64>> {
        self.write(move |c| {
            let tx = c.transaction()?;
            let now = ts_text(&now);
            let mut ids = Vec::with_capacity(candidates.len());
            for cand in &candidates {
                ids.push(upsert_cluster_tx(&tx, cand, &now)?);
            }
            let all: Vec<i64> = tx
                .prepare("SELECT id FROM cluster")?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in all.into_iter().filter(|id| !ids.contains(id)) {
                tx.execute(
                    "DELETE FROM cluster_member WHERE cluster_id = ?1 AND removed = 0",
                    [id],
                )?;
            }
            tx.commit()?;
            Ok(ids)
        })
        .await
    }

    /// Clusters with at least two active members (smaller ones are hidden, not deleted),
    /// by kind precedence, then size (largest first), then id.
    pub async fn list_clusters(&self) -> DbResult<Vec<ClusterRow>> {
        self.read(|c| {
            let mut st = c.prepare(&format!("SELECT {CLUSTER_COLS} FROM cluster c"))?;
            let mut rows: Vec<ClusterRow> = st
                .query_map([], cluster_row)?
                .collect::<rusqlite::Result<_>>()?;
            rows.retain(|r| r.active_count >= MIN_MEMBERS as i64);
            rows.sort_by(|a, b| {
                (a.kind, std::cmp::Reverse(a.active_count), a.id).cmp(&(
                    b.kind,
                    std::cmp::Reverse(b.active_count),
                    b.id,
                ))
            });
            Ok(rows)
        })
        .await
    }

    pub async fn get_cluster(&self, id: i64) -> DbResult<Option<ClusterRow>> {
        self.read(move |c| {
            c.query_row(
                &format!("SELECT {CLUSTER_COLS} FROM cluster c WHERE c.id = ?1"),
                [id],
                cluster_row,
            )
            .optional()
        })
        .await
    }

    /// All members of a cluster, removed ones included (`removed` is set), by pr key.
    pub async fn list_cluster_members(&self, cluster_id: i64) -> DbResult<Vec<ClusterMember>> {
        self.read(move |c| {
            let mut st = c.prepare(
                "SELECT pr_key, head_sha, rep_head, equivalence, reason, sampled, removed \
                 FROM cluster_member WHERE cluster_id = ?1 ORDER BY pr_key",
            )?;
            st.query_map([cluster_id], member_row)?
                .collect::<rusqlite::Result<_>>()
        })
        .await
    }

    /// Inbox badges: the visible clusters of every PR, ordered by kind precedence, then size.
    pub async fn cluster_badges(&self) -> DbResult<HashMap<String, Vec<ClusterBadge>>> {
        let rows = self.list_clusters().await?;
        self.read(move |c| {
            let mut map: HashMap<String, Vec<ClusterBadge>> = HashMap::new();
            let mut st = c.prepare(
                "SELECT pr_key FROM cluster_member WHERE cluster_id = ?1 AND removed = 0",
            )?;
            for row in &rows {
                for pr in st.query_map([row.id], |r| r.get::<_, String>(0))? {
                    map.entry(pr?).or_default().push(ClusterBadge {
                        id: row.id,
                        title: row.title.clone(),
                        kind: row.kind,
                    });
                }
            }
            Ok(map)
        })
        .await
    }

    /// Set (or clear, for automatic) the representative. Clears this cluster's equivalence
    /// results and picks. `false` when the cluster does not exist.
    pub async fn set_cluster_representative(
        &self,
        id: i64,
        representative: Option<String>,
        now: Timestamp,
    ) -> DbResult<bool> {
        self.write(move |c| {
            let tx = c.transaction()?;
            let n = tx.execute(
                "UPDATE cluster SET representative = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, representative, ts_text(&now)],
            )?;
            tx.execute(
                "UPDATE cluster_member SET head_sha = NULL, rep_head = NULL, equivalence = NULL, \
                 reason = NULL, sampled = 0 WHERE cluster_id = ?1",
                [id],
            )?;
            tx.commit()?;
            Ok(n > 0)
        })
        .await
    }

    pub async fn set_cluster_sample_size(
        &self,
        id: i64,
        size: Option<i64>,
        now: Timestamp,
    ) -> DbResult<bool> {
        self.write(move |c| {
            Ok(c.execute(
                "UPDATE cluster SET sample_size = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, size, ts_text(&now)],
            )? > 0)
        })
        .await
    }

    /// Make exactly `picks` the sampled members of the cluster.
    pub async fn set_cluster_picks(&self, id: i64, picks: Vec<String>) -> DbResult<()> {
        self.write(move |c| {
            let tx = c.transaction()?;
            tx.execute(
                "UPDATE cluster_member SET sampled = 0 WHERE cluster_id = ?1",
                [id],
            )?;
            for pr in &picks {
                tx.execute(
                    "UPDATE cluster_member SET sampled = 1 WHERE cluster_id = ?1 AND pr_key = ?2 \
                     AND removed = 0",
                    params![id, pr],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
        .await
    }

    /// Remove a member from this cluster only. The row stays with `removed = 1`.
    pub async fn remove_cluster_member(&self, id: i64, pr_key: &str) -> DbResult<bool> {
        let pr_key = pr_key.to_owned();
        self.write(move |c| {
            Ok(c.execute(
                "UPDATE cluster_member SET removed = 1, sampled = 0, head_sha = NULL, \
                 rep_head = NULL, equivalence = NULL, reason = NULL \
                 WHERE cluster_id = ?1 AND pr_key = ?2",
                params![id, pr_key],
            )? > 0)
        })
        .await
    }

    /// Store an equivalence result with the heads it is for.
    pub async fn save_equivalence(
        &self,
        id: i64,
        pr_key: &str,
        head_sha: &str,
        rep_head: &str,
        equivalence: Equivalence,
        reason: Option<String>,
    ) -> DbResult<bool> {
        let (pr_key, head_sha, rep_head) =
            (pr_key.to_owned(), head_sha.to_owned(), rep_head.to_owned());
        let eq = enum_text(&equivalence);
        self.write(move |c| {
            Ok(c.execute(
                "UPDATE cluster_member SET head_sha = ?3, rep_head = ?4, equivalence = ?5, reason = ?6 \
                 WHERE cluster_id = ?1 AND pr_key = ?2",
                params![id, pr_key, head_sha, rep_head, eq, reason],
            )? > 0)
        })
        .await
    }

    pub async fn clear_cluster_equivalence(&self, id: i64) -> DbResult<()> {
        self.write(move |c| {
            c.execute(
                "UPDATE cluster_member SET head_sha = NULL, rep_head = NULL, equivalence = NULL, \
                 reason = NULL WHERE cluster_id = ?1",
                [id],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn set_cluster_summary_run(&self, id: i64, run_id: Option<i64>) -> DbResult<bool> {
        self.write(move |c| {
            Ok(c.execute(
                "UPDATE cluster SET summary_run_id = ?2 WHERE id = ?1",
                params![id, run_id],
            )? > 0)
        })
        .await
    }

    // ---- bulk runs ----

    /// Write a run with its items and steps in one transaction. Returns the run id.
    pub async fn create_bulk_run(&self, run: NewBulkRun) -> DbResult<i64> {
        self.write(move |c| {
            let tx = c.transaction()?;
            let now = ts_text(&run.now);
            let params_text = run.params.as_ref().map(serde_json::Value::to_string);
            tx.execute(
                "INSERT INTO bulk_run (action, cluster_id, cluster_title, body, params, state, \
                 created_at, finished_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    enum_text(&run.action),
                    run.cluster_id,
                    run.cluster_title,
                    run.body,
                    params_text,
                    enum_text(&if run.finished {
                        BulkRunState::Finished
                    } else {
                        BulkRunState::Running
                    }),
                    now,
                    run.finished.then(|| now.clone()),
                ],
            )?;
            let id = tx.last_insert_rowid();
            for (pos, item) in run.items.iter().enumerate() {
                tx.execute(
                    "INSERT INTO bulk_item (run_id, pr_key, position, head_sha, left_out, updated_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        id,
                        item.pr_key,
                        pos as i64,
                        item.head_sha,
                        item.left_out.map(ExcludeReason::code),
                        now
                    ],
                )?;
                for kind in &item.steps {
                    tx.execute(
                        "INSERT INTO bulk_step (run_id, pr_key, kind, updated_at) \
                         VALUES (?1, ?2, ?3, ?4)",
                        params![id, item.pr_key, enum_text(kind), now],
                    )?;
                }
            }
            tx.commit()?;
            Ok(id)
        })
        .await
    }

    pub async fn get_bulk_run(&self, id: i64) -> DbResult<Option<BulkRun>> {
        self.read(move |c| Ok(load_runs(c, Some(id), 1)?.pop()))
            .await
    }

    /// Newest runs first, with their items and steps.
    pub async fn list_bulk_runs(&self, limit: u32) -> DbResult<Vec<BulkRun>> {
        self.read(move |c| load_runs(c, None, i64::from(limit)))
            .await
    }

    /// Move a run to a state. `finished` and `interrupted` set `finished_at`; `running` clears it.
    pub async fn set_bulk_run_state(
        &self,
        id: i64,
        state: BulkRunState,
        now: Timestamp,
    ) -> DbResult<bool> {
        self.write(move |c| {
            let at = (state != BulkRunState::Running).then(|| ts_text(&now));
            Ok(c.execute(
                "UPDATE bulk_run SET state = ?2, finished_at = ?3 WHERE id = ?1",
                params![id, enum_text(&state), at],
            )? > 0)
        })
        .await
    }

    /// `pending` or `failed` to `posting`, with `started_at` (written before the forge call).
    /// `false` when the step is in any other state, so a step is posted at most once.
    pub async fn begin_bulk_step(
        &self,
        run_id: i64,
        pr_key: &str,
        kind: BulkStepKind,
        now: Timestamp,
    ) -> DbResult<bool> {
        let pr_key = pr_key.to_owned();
        self.write(move |c| {
            let at = ts_text(&now);
            let tx = c.transaction()?;
            let n = tx.execute(
                "UPDATE bulk_step SET state = 'posting', started_at = ?4, updated_at = ?4, error = NULL \
                 WHERE run_id = ?1 AND pr_key = ?2 AND kind = ?3 AND state IN ('pending', 'failed')",
                params![run_id, pr_key, enum_text(&kind), at],
            )?;
            if n > 0 {
                tx.execute(
                    "UPDATE bulk_item SET updated_at = ?3 WHERE run_id = ?1 AND pr_key = ?2",
                    params![run_id, pr_key, at],
                )?;
            }
            tx.commit()?;
            Ok(n > 0)
        })
        .await
    }

    /// `posting` or `unknown` to `posted` / `failed`. `false` when the step is in another state.
    pub async fn finish_bulk_step(
        &self,
        run_id: i64,
        pr_key: &str,
        kind: BulkStepKind,
        outcome: StepOutcome,
        now: Timestamp,
    ) -> DbResult<bool> {
        let pr_key = pr_key.to_owned();
        self.write(move |c| {
            let at = ts_text(&now);
            let (state, remote, error) = match outcome {
                StepOutcome::Posted { remote_id } => ("posted", remote_id, None),
                StepOutcome::Failed { error } => ("failed", None, Some(error)),
                StepOutcome::Unknown { error } => ("unknown", None, Some(error)),
            };
            let tx = c.transaction()?;
            let n = tx.execute(
                "UPDATE bulk_step SET state = ?4, remote_id = ?5, error = ?6, updated_at = ?7 \
                 WHERE run_id = ?1 AND pr_key = ?2 AND kind = ?3 AND state IN ('posting', 'unknown')",
                params![run_id, pr_key, enum_text(&kind), state, remote, error, at],
            )?;
            if n > 0 {
                tx.execute(
                    "UPDATE bulk_item SET updated_at = ?3 WHERE run_id = ?1 AND pr_key = ?2",
                    params![run_id, pr_key, at],
                )?;
            }
            tx.commit()?;
            Ok(n > 0)
        })
        .await
    }

    /// An item turned out ineligible on retry (head moved): mark it left out and drop its unsent
    /// steps (`pending`, `failed`). Posted steps stay.
    pub async fn leave_out_bulk_item(
        &self,
        run_id: i64,
        pr_key: &str,
        reason: ExcludeReason,
        now: Timestamp,
    ) -> DbResult<bool> {
        let pr_key = pr_key.to_owned();
        self.write(move |c| {
            let tx = c.transaction()?;
            tx.execute(
                "DELETE FROM bulk_step WHERE run_id = ?1 AND pr_key = ?2 \
                 AND state IN ('pending', 'failed')",
                params![run_id, pr_key],
            )?;
            let n = tx.execute(
                "UPDATE bulk_item SET left_out = ?3, updated_at = ?4 WHERE run_id = ?1 AND pr_key = ?2",
                params![run_id, pr_key, reason.code(), ts_text(&now)],
            )?;
            tx.commit()?;
            Ok(n > 0)
        })
        .await
    }

    /// Start-up pass (nothing runs by itself, decision 124): `running` runs become
    /// `interrupted`, `posting` steps become `unknown` (the call may have reached the forge).
    pub async fn interrupt_bulk_runs(&self, now: Timestamp) -> DbResult<InterruptCounts> {
        self.write(move |c| {
            let at = ts_text(&now);
            let tx = c.transaction()?;
            let steps = tx.execute(
                "UPDATE bulk_step SET state = 'unknown', updated_at = ?1 WHERE state = 'posting'",
                [&at],
            )?;
            let runs = tx.execute(
                "UPDATE bulk_run SET state = 'interrupted', finished_at = ?1 WHERE state = 'running'",
                [&at],
            )?;
            tx.commit()?;
            Ok(InterruptCounts { runs, steps })
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Timestamp {
        "2026-12-12T10:00:00Z".parse().unwrap()
    }

    fn later() -> Timestamp {
        "2026-12-12T11:00:00Z".parse().unwrap()
    }

    fn cand(sig: &str, members: &[&str]) -> ClusterCandidate {
        ClusterCandidate {
            kind: ClusterKind::BotBump,
            signature: sig.into(),
            title: format!("title of {sig}"),
            members: members.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    fn item(pr: &str, steps: &[BulkStepKind]) -> NewBulkItem {
        NewBulkItem {
            pr_key: pr.into(),
            head_sha: Some("h1".into()),
            left_out: None,
            steps: steps.to_vec(),
        }
    }

    fn forge_run(items: Vec<NewBulkItem>) -> NewBulkRun {
        NewBulkRun {
            action: BulkAction::Approve,
            cluster_id: None,
            cluster_title: Some("Bump x".into()),
            body: Some("lgtm".into()),
            params: None,
            finished: false,
            now: now(),
            items,
        }
    }

    #[tokio::test]
    async fn v8_creates_the_five_tables() {
        let db = Db::open_in_memory().await.unwrap();
        let tables: Vec<String> = db
            .read(|c| {
                let mut st = c.prepare(
                    "SELECT name FROM sqlite_master WHERE type = 'table' \
                     AND (name LIKE 'cluster%' OR name LIKE 'bulk_%') ORDER BY name",
                )?;
                st.query_map([], |r| r.get(0))?.collect()
            })
            .await
            .unwrap();
        assert_eq!(
            tables,
            [
                "bulk_item",
                "bulk_run",
                "bulk_step",
                "cluster",
                "cluster_member"
            ]
        );
    }

    #[tokio::test]
    async fn recompute_keeps_choices_and_never_readds_removed() {
        let db = Db::open_in_memory().await.unwrap();
        let ids = db
            .recompute_clusters(vec![cand("s1", &["a", "b", "c"])], now())
            .await
            .unwrap();
        let id = ids[0];
        db.set_cluster_representative(id, Some("a".into()), now())
            .await
            .unwrap();
        db.set_cluster_sample_size(id, Some(1), now())
            .await
            .unwrap();
        db.set_cluster_picks(id, vec!["b".into()]).await.unwrap();
        db.save_equivalence(id, "b", "hb", "ha", Equivalence::Same, None)
            .await
            .unwrap();
        db.remove_cluster_member(id, "c").await.unwrap();

        // Next recompute: same signature, c comes back from the pure function by mistake,
        // d is new, b stays.
        let again = db
            .recompute_clusters(vec![cand("s1", &["a", "b", "c", "d"])], later())
            .await
            .unwrap();
        assert_eq!(again, ids, "same signature, same id");
        let row = db.get_cluster(id).await.unwrap().unwrap();
        assert_eq!(row.representative.as_deref(), Some("a"));
        assert_eq!(row.sample_size, Some(1));
        let members = db.list_cluster_members(id).await.unwrap();
        let by = |k: &str| members.iter().find(|m| m.pr_key == k).unwrap().clone();
        assert!(by("c").removed, "removed stays removed");
        assert!(by("b").sampled);
        assert_eq!(by("b").equivalence, Some(Equivalence::Same));
        assert_eq!(by("b").head_sha.as_deref(), Some("hb"));
        assert!(!by("d").removed);
        assert_eq!(row.active_count, 3);

        // A member that left the group is dropped; the removed row stays.
        db.recompute_clusters(vec![cand("s1", &["a", "d"])], later())
            .await
            .unwrap();
        let keys: Vec<_> = db
            .list_cluster_members(id)
            .await
            .unwrap()
            .into_iter()
            .map(|m| m.pr_key)
            .collect();
        assert_eq!(keys, ["a", "c", "d"]);

        // The stored groups feed the pure recompute.
        let groups = db.stored_cluster_groups().await.unwrap();
        assert_eq!(groups[0].removed, ["c"]);
    }

    #[tokio::test]
    async fn small_and_vanished_clusters_are_hidden_not_deleted() {
        let db = Db::open_in_memory().await.unwrap();
        let ids = db
            .recompute_clusters(
                vec![cand("s1", &["a", "b"]), cand("s2", &["c", "d", "e"])],
                now(),
            )
            .await
            .unwrap();
        assert_eq!(db.list_clusters().await.unwrap().len(), 2);
        // Remove one of s1: one active member, hidden.
        db.remove_cluster_member(ids[0], "a").await.unwrap();
        let listed = db.list_clusters().await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, ids[1]);
        assert!(db.get_cluster(ids[0]).await.unwrap().is_some(), "row kept");
        // s2 vanishes from the recompute: its members go, the row stays with its id.
        db.recompute_clusters(vec![], later()).await.unwrap();
        assert!(db.list_clusters().await.unwrap().is_empty());
        let back = db
            .recompute_clusters(vec![cand("s2", &["c", "d"])], later())
            .await
            .unwrap();
        assert_eq!(back, [ids[1]]);
    }

    #[tokio::test]
    async fn changing_the_representative_clears_equivalence_and_picks() {
        let db = Db::open_in_memory().await.unwrap();
        let id = db
            .recompute_clusters(vec![cand("s", &["a", "b", "c"])], now())
            .await
            .unwrap()[0];
        db.save_equivalence(
            id,
            "b",
            "hb",
            "ha",
            Equivalence::Deviates,
            Some("misses x".into()),
        )
        .await
        .unwrap();
        db.set_cluster_picks(id, vec!["b".into(), "c".into()])
            .await
            .unwrap();
        db.set_cluster_representative(id, Some("b".into()), later())
            .await
            .unwrap();
        for m in db.list_cluster_members(id).await.unwrap() {
            assert_eq!(m.equivalence, None);
            assert_eq!(m.reason, None);
            assert!(!m.sampled);
        }
        db.set_cluster_summary_run(id, None).await.unwrap();
    }

    #[tokio::test]
    async fn badges_order_by_kind_then_size() {
        let db = Db::open_in_memory().await.unwrap();
        let mut title = cand("same_title:x", &["a", "b", "c"]);
        title.kind = ClusterKind::SameTitle;
        let mut batch = cand("author_batch:y", &["a", "b"]);
        batch.kind = ClusterKind::AuthorBatch;
        let mut big = cand("bot_bump:z", &["a", "b"]);
        big.kind = ClusterKind::BotBump;
        let mut small_title = cand("same_title:w", &["a", "c"]);
        small_title.kind = ClusterKind::SameTitle;
        db.recompute_clusters(vec![small_title, title, batch, big], now())
            .await
            .unwrap();
        let badges = db.cluster_badges().await.unwrap();
        let kinds: Vec<_> = badges["a"].iter().map(|b| b.kind).collect();
        assert_eq!(
            kinds,
            [
                ClusterKind::BotBump,
                ClusterKind::AuthorBatch,
                ClusterKind::SameTitle,
                ClusterKind::SameTitle
            ]
        );
        assert_eq!(
            badges["a"][2].title, "title of same_title:x",
            "bigger first"
        );
        assert_eq!(badges["c"].len(), 2);
    }

    #[tokio::test]
    async fn run_items_and_step_transitions() {
        let db = Db::open_in_memory().await.unwrap();
        let mut left = item("left", &[]);
        left.left_out = Some(ExcludeReason::Draft);
        left.head_sha = None;
        let id = db
            .create_bulk_run(forge_run(vec![
                item("a", &[BulkStepKind::Review]),
                item("b", &[BulkStepKind::Verdict, BulkStepKind::Note]),
                left,
            ]))
            .await
            .unwrap();
        let run = db.get_bulk_run(id).await.unwrap().unwrap();
        assert_eq!(run.bulk_id, "bulk-0001");
        assert_eq!(run.state, BulkRunState::Running);
        assert_eq!(
            run.items.iter().map(|i| i.position).collect::<Vec<_>>(),
            [0, 1, 2]
        );
        assert_eq!(run.items[0].state, BulkItemState::Pending);
        assert_eq!(run.items[2].state, BulkItemState::LeftOut);
        assert_eq!(run.items[2].left_out, Some(ExcludeReason::Draft));
        assert_eq!(run.items[1].steps[0].kind, BulkStepKind::Verdict);

        // pending -> posting -> posted; a posted step is never begun again.
        assert!(
            db.begin_bulk_step(id, "a", BulkStepKind::Review, now())
                .await
                .unwrap()
        );
        let r = db.get_bulk_run(id).await.unwrap().unwrap();
        assert_eq!(r.items[0].state, BulkItemState::Posting);
        assert_eq!(r.items[0].steps[0].started_at, Some(now()));
        assert!(
            !db.begin_bulk_step(id, "a", BulkStepKind::Review, now())
                .await
                .unwrap(),
            "already posting"
        );
        assert!(
            db.finish_bulk_step(
                id,
                "a",
                BulkStepKind::Review,
                StepOutcome::Posted {
                    remote_id: Some("r1".into())
                },
                later()
            )
            .await
            .unwrap()
        );
        assert!(
            !db.begin_bulk_step(id, "a", BulkStepKind::Review, now())
                .await
                .unwrap()
        );
        let r = db.get_bulk_run(id).await.unwrap().unwrap();
        assert_eq!(r.items[0].state, BulkItemState::Posted);
        assert_eq!(r.items[0].steps[0].remote_id.as_deref(), Some("r1"));

        // failed -> retry (posting) -> failed again keeps the error.
        db.begin_bulk_step(id, "b", BulkStepKind::Verdict, now())
            .await
            .unwrap();
        db.finish_bulk_step(
            id,
            "b",
            BulkStepKind::Verdict,
            StepOutcome::Failed {
                error: "429".into(),
            },
            now(),
        )
        .await
        .unwrap();
        let r = db.get_bulk_run(id).await.unwrap().unwrap();
        assert_eq!(r.items[1].state, BulkItemState::Failed);
        assert_eq!(r.items[1].steps[0].error.as_deref(), Some("429"));
        assert!(
            db.begin_bulk_step(id, "b", BulkStepKind::Verdict, later())
                .await
                .unwrap()
        );
        // Finish on a pending step is refused.
        assert!(
            !db.finish_bulk_step(
                id,
                "b",
                BulkStepKind::Note,
                StepOutcome::Posted { remote_id: None },
                now()
            )
            .await
            .unwrap()
        );

        // Head moved on retry: unsent steps dropped, item left out, posted step stays.
        assert!(
            db.leave_out_bulk_item(id, "b", ExcludeReason::ChangedSinceCheck, later())
                .await
                .unwrap()
        );
        let r = db.get_bulk_run(id).await.unwrap().unwrap();
        assert_eq!(r.items[1].state, BulkItemState::LeftOut);
        assert_eq!(r.items[1].steps.len(), 1, "the posting step is not unsent");

        db.set_bulk_run_state(id, BulkRunState::Finished, later())
            .await
            .unwrap();
        let r = db.get_bulk_run(id).await.unwrap().unwrap();
        assert_eq!(r.state, BulkRunState::Finished);
        assert_eq!(r.finished_at, Some(later()));
        db.set_bulk_run_state(id, BulkRunState::Running, later())
            .await
            .unwrap();
        assert_eq!(
            db.get_bulk_run(id).await.unwrap().unwrap().finished_at,
            None
        );
    }

    #[tokio::test]
    async fn local_run_is_finished_with_params_and_ids_are_not_reused() {
        let db = Db::open_in_memory().await.unwrap();
        let mut run = forge_run(vec![item("a", &[]), item("b", &[])]);
        run.action = BulkAction::Snooze;
        run.finished = true;
        run.params = Some(serde_json::json!({ "until": "2026-12-20T00:00:00Z" }));
        let id = db.create_bulk_run(run.clone()).await.unwrap();
        let r = db.get_bulk_run(id).await.unwrap().unwrap();
        assert_eq!(r.state, BulkRunState::Finished);
        assert_eq!(r.finished_at, Some(now()));
        assert_eq!(r.params.unwrap()["until"], "2026-12-20T00:00:00Z");
        assert_eq!(r.items[0].state, BulkItemState::Posted, "no steps: done");
        let second = db.create_bulk_run(run).await.unwrap();
        assert_eq!(second, id + 1);
        let listed = db.list_bulk_runs(10).await.unwrap();
        assert_eq!(
            listed.iter().map(|r| r.id).collect::<Vec<_>>(),
            [second, id]
        );
        assert_eq!(db.list_bulk_runs(1).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn startup_interrupts_running_runs_and_marks_posting_unknown() {
        let db = Db::open_in_memory().await.unwrap();
        let running = db
            .create_bulk_run(forge_run(vec![item(
                "a",
                &[BulkStepKind::Review, BulkStepKind::Note],
            )]))
            .await
            .unwrap();
        db.begin_bulk_step(running, "a", BulkStepKind::Review, now())
            .await
            .unwrap();
        let mut done = forge_run(vec![item("z", &[])]);
        done.finished = true;
        let finished = db.create_bulk_run(done).await.unwrap();

        let counts = db.interrupt_bulk_runs(later()).await.unwrap();
        assert_eq!(counts, InterruptCounts { runs: 1, steps: 1 });
        let r = db.get_bulk_run(running).await.unwrap().unwrap();
        assert_eq!(r.state, BulkRunState::Interrupted);
        assert_eq!(r.finished_at, Some(later()));
        assert_eq!(r.items[0].steps[0].state, BulkStepState::Unknown);
        assert_eq!(r.items[0].steps[1].state, BulkStepState::Pending);
        assert_eq!(r.items[0].state, BulkItemState::Unknown);
        assert_eq!(
            db.get_bulk_run(finished).await.unwrap().unwrap().state,
            BulkRunState::Finished
        );
        // An unknown step is not begun blind; confirming it settles it.
        assert!(
            !db.begin_bulk_step(running, "a", BulkStepKind::Review, later())
                .await
                .unwrap()
        );
        assert!(
            db.finish_bulk_step(
                running,
                "a",
                BulkStepKind::Review,
                StepOutcome::Failed {
                    error: "not found".into()
                },
                later()
            )
            .await
            .unwrap()
        );
        // Second pass changes nothing.
        assert_eq!(
            db.interrupt_bulk_runs(later()).await.unwrap(),
            InterruptCounts::default()
        );
    }

    #[test]
    fn item_state_precedence() {
        let step = |state| BulkStep {
            kind: BulkStepKind::Review,
            state,
            remote_id: None,
            error: None,
            started_at: None,
            updated_at: now(),
        };
        use BulkStepState::*;
        assert_eq!(item_state(true, &[step(Posted)]), BulkItemState::LeftOut);
        assert_eq!(
            item_state(false, &[step(Posted), step(Unknown)]),
            BulkItemState::Unknown
        );
        assert_eq!(
            item_state(false, &[step(Failed), step(Posting)]),
            BulkItemState::Posting
        );
        assert_eq!(
            item_state(false, &[step(Posted), step(Failed)]),
            BulkItemState::Failed
        );
        assert_eq!(
            item_state(false, &[step(Posted), step(Pending)]),
            BulkItemState::Pending
        );
        assert_eq!(item_state(false, &[step(Posted)]), BulkItemState::Posted);
        assert_eq!(item_state(false, &[]), BulkItemState::Posted);
    }
}
