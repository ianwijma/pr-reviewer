//! Clusters of look-alike PRs (M7 spec 5 to 7 and 9): recompute after sync, the cluster routes,
//! the equivalence check (patches through the review cache) and the eligibility facts that the
//! bulk runs (WP3) read through [`cluster_eligibility`] and [`pr_checks`].
//!
//! No bulk merge exists anywhere (decision 12).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use jiff::Timestamp;
use prr_core::bulk::ClusterRow;
use prr_core::cluster::fresh_equivalence;
use prr_core::cluster::{
    ClusterFacts, ClusterInput, ClusterKind, Excluded, MemberFacts, SampleCandidate, bump_info,
    changelog_link, choose_representative, cluster_pattern, compute_clusters, eligibility,
    forced_by_sensitive, pick_sample, sample_done, sample_pool, sensitive_hold,
    suggested_sample_size,
};
use prr_core::db::{Db, DbError};
use prr_core::equivalence::{
    Equivalence, FilePatch, MAX_CHANGED_LINES, MAX_FILES, compare_patches, load_error,
};
use prr_core::model::{
    CiState, ClusterBadge, ClusterDetail, ClusterMember, ClusterMemberView, ClusterStatus,
    ClusterSummary, PrState, PrSummary, SafetyCheck, SampleState, Section, ServerEvent,
    ViewedProgress, ViewedState,
};
use prr_core::risk::RiskTier;
use prr_core::settings::{RiskSettings, Settings};
use serde::{Deserialize, Serialize};

use crate::api::{ApiError, ApiResult};
use crate::inbox;
use crate::review;
use crate::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/clusters", get(list))
        .route("/api/clusters/{id}", get(get_one).put(update))
        .route("/api/clusters/{id}/check", post(check))
        .route("/api/clusters/{id}/repick", post(repick))
        .route("/api/clusters/{id}/members/{pr_key}", delete(remove_member))
}

fn no_cluster() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "notFound", "no such cluster")
}

fn text_of<T: Serialize>(v: &T) -> String {
    match serde_json::to_value(v) {
        Ok(serde_json::Value::String(s)) => s,
        _ => String::new(),
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// A seed for the random picks (the pure code takes it as an argument, so tests stay stable).
fn seed() -> u64 {
    let n = Timestamp::now().as_nanosecond();
    u64::try_from(n % i128::from(u64::MAX)).unwrap_or(0)
}

// ---- recompute after sync ----

fn input_of(pr: &PrSummary) -> ClusterInput {
    ClusterInput {
        pr_key: pr.pr_key.clone(),
        forge: pr.pr_ref.forge.to_string(),
        repo: pr.repo.clone(),
        title: pr.title.clone(),
        author_login: pr.author.login.clone(),
        author_name: pr.author.display_name.clone(),
        is_bot: pr.author.is_bot,
        paths: pr.paths.clone(),
        additions: pr.additions,
        deletions: pr.deletions,
        created_at: pr.created_at,
        head_sha: pr.head_sha.clone(),
        // The inbox cache holds no head branch and a new forge call per PR is not made here:
        // author batches fall back to the title template within 72 h (decision 178).
        head_branch: None,
    }
}

/// Cluster every open row of the inbox cache (all accounts, drafts, mine, Done and Snoozed
/// included; decision 175) and store the result. Called after each sync.
pub(crate) async fn recompute(db: &Db) -> Result<(), DbError> {
    let mut inputs = Vec::new();
    for account in db.list_accounts().await? {
        for row in db.list_pr_cache(account.id).await? {
            if let Ok(pr) = serde_json::from_str::<PrSummary>(&row.summary_json)
                && pr.state == PrState::Open
            {
                inputs.push(input_of(&pr));
            }
        }
    }
    let stored = db.stored_cluster_groups().await?;
    let candidates = compute_clusters(&inputs, &stored);
    db.recompute_clusters(candidates, Timestamp::now()).await?;
    Ok(())
}

// ---- live data ----

/// The inbox as the clusters see it: summaries after local state and risk, the known paths and
/// which PRs are mine.
struct Live {
    prs: HashMap<String, PrSummary>,
    paths: HashMap<String, Vec<String>>,
    mine: HashSet<String>,
    risk: RiskSettings,
}

impl Live {
    fn sensitive_globs(&self, pr: &PrSummary) -> Vec<String> {
        self.risk.sensitive_for(&pr.pr_ref.repo_key())
    }
}

async fn load_live(st: &AppState) -> ApiResult<Live> {
    let mut rows = Vec::new();
    for account in st.db.list_accounts().await? {
        rows.extend(st.db.list_pr_cache(account.id).await?);
    }
    let locals = st.db.list_pr_local().await?;
    let risk = Settings::load(&st.db).await?.risk;
    let mut paths = HashMap::new();
    let mut mine = HashSet::new();
    for r in &rows {
        let Ok(raw) = serde_json::from_str::<PrSummary>(&r.summary_json) else {
            continue;
        };
        if raw.sections.contains(&Section::Mine) {
            mine.insert(raw.pr_key.clone());
        }
        if let Some(p) = raw
            .paths
            .clone()
            .or_else(|| st.review.known_paths(&raw.pr_key, &raw.head_sha))
        {
            paths.insert(raw.pr_key, p);
        }
    }
    let built = inbox::build_with_paths(
        &rows,
        &locals,
        &st.sync.status(),
        Timestamp::now(),
        &|key, head| st.review.known_paths(key, head),
        &risk,
    );
    let prs = built
        .prs
        .into_iter()
        .filter(|p| p.state == PrState::Open)
        .map(|p| (p.pr_key.clone(), p))
        .collect();
    Ok(Live {
        prs,
        paths,
        mine,
        risk,
    })
}

/// The open PRs of the inbox after local state (Done / Snoozed sections, risk), by `pr_key`;
/// the bulk preview reads title, CI, risk and notes from them.
pub(crate) async fn open_prs(st: &AppState) -> ApiResult<HashMap<String, PrSummary>> {
    Ok(load_live(st).await?.prs)
}

/// Viewed files of a PR at its head. `fetch` asks the forge when the file list is not cached;
/// without it only the cache is read.
async fn viewed_of(st: &AppState, pr: &PrSummary, fetch: bool) -> Option<ViewedProgress> {
    let files = if fetch {
        let cx = review::context(st, &pr.pr_key).await.ok()?;
        review::files_of_summary(st, &cx, pr).await.ok()?.files
    } else {
        review::cached_files(st, &pr.pr_key, &pr.head_sha)?.files
    };
    Some(ViewedProgress {
        viewed: count(
            files
                .iter()
                .filter(|f| f.viewed == ViewedState::Viewed)
                .count(),
        ),
        total: count(files.len()),
    })
}

fn all_viewed(p: Option<ViewedProgress>) -> bool {
    p.is_some_and(|p| p.total > 0 && p.viewed == p.total)
}

// ---- one cluster, evaluated ----

struct MemEval {
    key: String,
    stored: ClusterMember,
    /// The result for the current heads.
    fresh: Option<Equivalence>,
    reason: Option<String>,
    stale: bool,
    viewed: Option<ViewedProgress>,
    sensitive: bool,
    is_rep: bool,
}

struct Eval {
    row: ClusterRow,
    rep: Option<String>,
    members: Vec<MemEval>,
    cands: Vec<SampleCandidate>,
    rep_progress: Option<ViewedProgress>,
    rep_reviewed: bool,
    sample_done: bool,
}

/// Work out one cluster from the live inbox. Viewed is read for the representative and the
/// picked members only (`fetch`: from the forge when the file list is not cached).
async fn evaluate(st: &AppState, live: &Live, row: ClusterRow, fetch: bool) -> ApiResult<Eval> {
    let stored: Vec<ClusterMember> = st
        .db
        .list_cluster_members(row.id)
        .await?
        .into_iter()
        .filter(|m| !m.removed && live.prs.contains_key(&m.pr_key))
        .collect();
    let inputs: Vec<ClusterInput> = stored
        .iter()
        .filter_map(|m| live.prs.get(&m.pr_key))
        .map(input_of)
        .collect();
    let refs: Vec<&ClusterInput> = inputs.iter().collect();
    let rep = choose_representative(row.representative.as_deref(), &refs);
    let rep_head = rep
        .as_ref()
        .and_then(|r| live.prs.get(r))
        .map(|p| p.head_sha.clone())
        .unwrap_or_default();

    let mut members = Vec::with_capacity(stored.len());
    let mut cands = Vec::with_capacity(stored.len());
    let mut rep_progress = None;
    for m in stored {
        let Some(pr) = live.prs.get(&m.pr_key) else {
            continue;
        };
        let is_rep = rep.as_deref() == Some(m.pr_key.as_str());
        // Paths the review cache dropped (more than 32 members, a restart) are fetched again;
        // unknown paths stay unknown and keep the sample open (decision 185).
        let known = match live.paths.get(&m.pr_key) {
            Some(p) => Some(p.clone()),
            None => learned_paths(st, pr, fetch).await,
        };
        let sensitive = known
            .as_deref()
            .is_some_and(|p| forced_by_sensitive(p, &live.sensitive_globs(pr)));
        // A sensitive member has to be viewed whether or not it is stored as picked.
        let viewed = if is_rep || m.sampled || sensitive {
            viewed_of(st, pr, fetch).await
        } else {
            None
        };
        if is_rep {
            rep_progress = viewed;
        }
        let fresh = if is_rep {
            None
        } else {
            fresh_equivalence(
                m.equivalence,
                m.head_sha.as_deref(),
                m.rep_head.as_deref(),
                &pr.head_sha,
                &rep_head,
            )
        };
        cands.push(SampleCandidate {
            pr_key: m.pr_key.clone(),
            same: fresh == Some(Equivalence::Same),
            is_representative: is_rep,
            mine: live.mine.contains(&m.pr_key),
            draft: pr.draft,
            forced: sensitive,
            paths_known: known.is_some(),
            sampled: m.sampled,
            viewed: all_viewed(viewed),
        });
        members.push(MemEval {
            key: m.pr_key.clone(),
            reason: if fresh == Some(Equivalence::Deviates) {
                m.reason.clone()
            } else {
                None
            },
            stale: !is_rep && m.equivalence.is_some() && fresh.is_none(),
            fresh,
            viewed,
            sensitive,
            is_rep,
            stored: m,
        });
    }
    let rep_reviewed = all_viewed(rep_progress);
    let sample_done = sample_done(&cands, row.sample_size.is_some());
    Ok(Eval {
        row,
        rep,
        members,
        cands,
        rep_progress,
        rep_reviewed,
        sample_done,
    })
}

impl Eval {
    fn facts_for(&self, key: &str) -> ClusterFacts {
        let m = self.members.iter().find(|m| m.key == key);
        ClusterFacts {
            is_representative: m.is_some_and(|m| m.is_rep),
            equivalence: m.and_then(|m| m.fresh),
            representative_reviewed: self.rep_reviewed,
            sample_done: self.sample_done,
        }
    }

    fn check_in(&self, live: &Live, key: &str) -> Result<(), Excluded> {
        let facts = owned_facts(live, key);
        eligibility(&facts.facts(None), &[self.facts_for(key)])
    }
}

// ---- eligibility facts for the bulk runs ----

/// What eligibility needs of a PR, owned so a caller can keep it across awaits.
#[derive(Debug, Clone)]
pub(crate) struct OwnedFacts {
    pub(crate) open: bool,
    pub(crate) mine: bool,
    pub(crate) draft: bool,
    pub(crate) head_sha: String,
    pub(crate) ci: CiState,
    pub(crate) paths: Option<Vec<String>>,
    pub(crate) sensitive: Vec<String>,
}

impl OwnedFacts {
    /// `preview_head` is the head the preview checked; `None` skips the changed-head check.
    pub(crate) fn facts<'a>(&'a self, preview_head: Option<&'a str>) -> MemberFacts<'a> {
        MemberFacts {
            open: self.open,
            mine: self.mine,
            draft: self.draft,
            head_sha: &self.head_sha,
            preview_head,
            ci: self.ci,
            paths: self.paths.as_deref(),
            sensitive: &self.sensitive,
        }
    }
}

fn owned_facts(live: &Live, key: &str) -> OwnedFacts {
    match live.prs.get(key) {
        Some(pr) => OwnedFacts {
            open: true,
            mine: live.mine.contains(key),
            draft: pr.draft,
            head_sha: pr.head_sha.clone(),
            ci: pr.ci_state,
            paths: live.paths.get(key).cloned(),
            sensitive: live.sensitive_globs(pr),
        },
        None => OwnedFacts {
            open: false,
            mine: false,
            draft: false,
            head_sha: String::new(),
            ci: CiState::None,
            paths: None,
            sensitive: Vec::new(),
        },
    }
}

/// A PR's facts and the clusters it is judged in.
#[derive(Debug, Clone)]
pub(crate) struct PrChecks {
    pub(crate) facts: OwnedFacts,
    /// Empty = not in a cluster.
    pub(crate) clusters: Vec<ClusterFacts>,
}

/// The facts for [`prr_core::cluster::check_action`] of every PR in `pr_keys`: its own facts and
/// one [`ClusterFacts`] per cluster it is in (only `cluster_id` when given). Reads viewed state
/// from the forge for the representatives and picks of the clusters involved.
pub(crate) async fn pr_checks(
    st: &AppState,
    pr_keys: &[String],
    cluster_id: Option<i64>,
) -> ApiResult<HashMap<String, PrChecks>> {
    let live = load_live(st).await?;
    let mut out: HashMap<String, PrChecks> = pr_keys
        .iter()
        .map(|k| {
            (
                k.clone(),
                PrChecks {
                    facts: owned_facts(&live, k),
                    clusters: Vec::new(),
                },
            )
        })
        .collect();
    for row in st.db.list_clusters().await? {
        if cluster_id.is_some_and(|id| id != row.id) {
            continue;
        }
        let members: HashSet<String> = st
            .db
            .list_cluster_members(row.id)
            .await?
            .into_iter()
            .filter(|m| !m.removed)
            .map(|m| m.pr_key)
            .collect();
        if !pr_keys.iter().any(|k| members.contains(k)) {
            continue;
        }
        let ev = evaluate(st, &live, row, true).await?;
        for key in pr_keys.iter().filter(|k| members.contains(*k)) {
            if let Some(c) = out.get_mut(key)
                && ev.members.iter().any(|m| m.key == *key)
            {
                c.clusters.push(ev.facts_for(key));
            }
        }
    }
    Ok(out)
}

/// Bulk approve eligibility of each PR (spec 7), in the order of `pr_keys`. With `cluster_id`
/// the PR is judged in that cluster only (cluster screen); without it, it is eligible when any
/// of its clusters passes (decision 184) and `not in a cluster` otherwise (decision 172).
/// The head-at-preview check is the caller's: use [`pr_checks`] with a preview head for it.
///
/// `pub` (not `pub(crate)`) so the integration tests can call it with the app state.
pub async fn cluster_eligibility(
    st: &AppState,
    pr_keys: &[String],
    cluster_id: Option<i64>,
) -> ApiResult<Vec<(String, Result<(), Excluded>)>> {
    let checks = pr_checks(st, pr_keys, cluster_id).await?;
    Ok(pr_keys
        .iter()
        .map(|k| {
            let result = match checks.get(k) {
                Some(c) => eligibility(&c.facts.facts(None), &c.clusters),
                None => Err(Excluded {
                    reason: prr_core::cluster::ExcludeReason::NotOpen,
                    detail: None,
                }),
            };
            (k.clone(), result)
        })
        .collect())
}

// ---- views ----

fn summary_of(live: &Live, ev: &Eval) -> ClusterSummary {
    let mut forges = BTreeSet::new();
    let mut risk_mix: BTreeMap<String, u32> = BTreeMap::new();
    let mut ci_mix: BTreeMap<String, u32> = BTreeMap::new();
    let mut eligible = 0;
    let mut all_done = !ev.members.is_empty();
    for m in &ev.members {
        let Some(pr) = live.prs.get(&m.key) else {
            continue;
        };
        forges.insert(pr.pr_ref.forge.to_string());
        if let Some(r) = &pr.risk {
            *risk_mix.entry(text_of::<RiskTier>(&r.tier)).or_insert(0) += 1;
        }
        *ci_mix.entry(text_of(&pr.ci_state)).or_insert(0) += 1;
        if ev.check_in(live, &m.key).is_ok() {
            eligible += 1;
        }
        all_done &= pr.sections.contains(&Section::Done);
    }
    let status = if all_done {
        ClusterStatus::Done
    } else if ev.rep_reviewed && ev.sample_done {
        ClusterStatus::Sampled
    } else if ev.rep_reviewed {
        ClusterStatus::RepresentativeReviewed
    } else {
        ClusterStatus::NotStarted
    };
    ClusterSummary {
        id: ev.row.id,
        kind: ev.row.kind,
        signature: ev.row.signature.clone(),
        title: ev.row.title.clone(),
        member_count: count(ev.members.len()),
        eligible_count: eligible,
        forges: forges.into_iter().collect(),
        risk_mix,
        ci_mix,
        status,
    }
}

fn safety_checks(live: &Live, ev: &Eval) -> Vec<SafetyCheck> {
    // The PRs a bulk approve can reach: not mine, not a draft.
    let targets: Vec<&MemEval> = ev
        .members
        .iter()
        .filter(|m| !live.mine.contains(&m.key) && live.prs.get(&m.key).is_some_and(|p| !p.draft))
        .collect();
    let others = targets.iter().filter(|m| !m.is_rep);
    let deviates = others
        .clone()
        .filter(|m| m.fresh == Some(Equivalence::Deviates))
        .count();
    let unchecked = others.filter(|m| m.fresh.is_none()).count();
    let mut equivalence = Vec::new();
    if deviates > 0 {
        equivalence.push(format!("{deviates} deviate"));
    }
    if unchecked > 0 {
        equivalence.push(format!("{unchecked} not checked"));
    }

    let pool = sample_pool(&ev.cands);
    let picked = pool.iter().filter(|c| c.sampled).count();
    let picked_viewed = pool.iter().filter(|c| c.sampled && c.viewed).count();
    let paths_unknown = pool.iter().filter(|c| !c.paths_known).count();
    let sample_detail = if ev.row.sample_size.is_none() && !pool.is_empty() {
        "sample size not set".to_owned()
    } else if paths_unknown > 0 {
        format!("paths unknown for {paths_unknown} members")
    } else {
        format!("{picked_viewed} of {picked} viewed")
    };

    let count_ci = |states: &[CiState]| {
        targets
            .iter()
            .filter(|m| {
                live.prs
                    .get(&m.key)
                    .is_some_and(|p| states.contains(&p.ci_state))
            })
            .count()
    };
    let failing = count_ci(&[CiState::Failure, CiState::Error]);
    let pending = count_ci(&[CiState::Pending]);
    let none = count_ci(&[CiState::None]);
    let mut ci = Vec::new();
    for (n, what) in [(failing, "failing"), (pending, "pending"), (none, "no CI")] {
        if n > 0 {
            ci.push(format!("{n} {what}"));
        }
    }

    let mut hold = None;
    for m in &targets {
        let Some(pr) = live.prs.get(&m.key) else {
            continue;
        };
        match live.paths.get(&m.key) {
            None => hold = hold.or_else(|| Some("paths not known yet".to_owned())),
            Some(p) => {
                if let Some(glob) = sensitive_hold(p, &live.sensitive_globs(pr)) {
                    hold = Some(format!("sensitive path: {glob}"));
                    break;
                }
            }
        }
    }

    let detail = |parts: Vec<String>| (!parts.is_empty()).then(|| parts.join(", "));
    vec![
        SafetyCheck {
            id: "equivalence".into(),
            ok: equivalence.is_empty(),
            detail: detail(equivalence),
        },
        SafetyCheck {
            id: "representative".into(),
            ok: ev.rep_reviewed,
            detail: ev
                .rep_progress
                .map(|p| format!("{} of {} files viewed", p.viewed, p.total)),
        },
        SafetyCheck {
            id: "sample".into(),
            ok: ev.sample_done,
            detail: Some(sample_detail),
        },
        SafetyCheck {
            id: "ci".into(),
            ok: ci.is_empty(),
            detail: detail(ci),
        },
        SafetyCheck {
            id: "sensitive".into(),
            ok: hold.is_none(),
            detail: hold,
        },
    ]
}

/// Memory shared by the cluster routes: running checks and changelog links per head.
#[derive(Default)]
struct ClusterMem {
    checking: Mutex<HashSet<i64>>,
    changelogs: Mutex<HashMap<(String, String), Option<String>>>,
    /// Changed paths per PR head, fetched for members the review cache no longer holds.
    paths: Mutex<HashMap<(String, String), Vec<String>>>,
}

/// Most path lists kept beside the review cache.
const PATHS_KEPT: usize = 2048;

/// Paths of a member the live inbox does not know: from this memory, else (with `fetch`) from
/// the forge. `None` when they cannot be told; callers must not read that as "no sensitive path".
async fn learned_paths(st: &AppState, pr: &PrSummary, fetch: bool) -> Option<Vec<String>> {
    let m = mem(st);
    let ck = (pr.pr_key.clone(), pr.head_sha.clone());
    if let Some(hit) = m
        .paths
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&ck)
    {
        return Some(hit.clone());
    }
    if !fetch {
        return None;
    }
    let got = review::fetch_paths(st, pr).await?;
    let mut g = m.paths.lock().unwrap_or_else(PoisonError::into_inner);
    if g.len() >= PATHS_KEPT {
        g.clear();
    }
    g.insert(ck, got.clone());
    Some(got)
}

fn mem(st: &AppState) -> Arc<ClusterMem> {
    if let Some(m) = st.ext.get::<ClusterMem>() {
        return m;
    }
    st.ext.insert(ClusterMem::default());
    st.ext.get::<ClusterMem>().unwrap_or_default()
}

/// The changelog link of the representative's PR body, one detail call per head.
async fn changelog_of(st: &AppState, rep: &PrSummary) -> Option<String> {
    let m = mem(st);
    let ck = (rep.pr_key.clone(), rep.head_sha.clone());
    if let Some(hit) = m
        .changelogs
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&ck)
    {
        return hit.clone();
    }
    let cx = review::context(st, &rep.pr_key).await.ok()?;
    let detail = review::detail_of(st, &cx, &rep.pr_key).await.ok()?;
    let link = changelog_link(&detail.body);
    m.changelogs
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(ck, link.clone());
    link
}

async fn detail_view(
    st: &AppState,
    live: &Live,
    ev: &Eval,
    fetch: bool,
) -> ApiResult<ClusterDetail> {
    let badges = st.db.cluster_badges().await?;
    let pool = sample_pool(&ev.cands);
    let mut members: Vec<ClusterMemberView> = Vec::with_capacity(ev.members.len());
    for m in &ev.members {
        let Some(pr) = live.prs.get(&m.key) else {
            continue;
        };
        let checked = ev.check_in(live, &m.key);
        let sample = if !m.stored.sampled || m.is_rep {
            SampleState::NotPicked
        } else if all_viewed(m.viewed) {
            SampleState::Viewed
        } else {
            SampleState::ToOpen
        };
        members.push(ClusterMemberView {
            pr_key: m.key.clone(),
            forge: pr.pr_ref.forge.to_string(),
            repo: pr.repo.clone(),
            number: pr.pr_ref.number,
            title: pr.title.clone(),
            author: pr.author.login.clone(),
            url: pr.url.clone(),
            head_sha: pr.head_sha.clone(),
            ci: pr.ci_state,
            risk: pr.risk.as_ref().map(|r| r.tier),
            sensitive: m.sensitive,
            draft: pr.draft,
            mine: live.mine.contains(&m.key),
            done: pr.sections.contains(&Section::Done),
            snoozed: pr.sections.contains(&Section::Snoozed),
            is_representative: m.is_rep,
            equivalence: m.fresh,
            reason: m.reason.clone(),
            stale: m.stale,
            sampled: m.stored.sampled,
            sample,
            viewed: m.viewed,
            other_clusters: badges
                .get(&m.key)
                .map(|b| {
                    b.iter()
                        .filter(|b| b.id != ev.row.id)
                        .cloned()
                        .collect::<Vec<ClusterBadge>>()
                })
                .unwrap_or_default(),
            eligible: checked.is_ok(),
            exclude: checked.as_ref().err().map(|e| e.reason),
            exclude_detail: checked.err().and_then(|e| e.detail),
        });
    }
    members.sort_by(|a, b| {
        (!a.is_representative, &a.repo, a.number).cmp(&(!b.is_representative, &b.repo, b.number))
    });

    let bump = if ev.row.kind == ClusterKind::BotBump {
        let titles: Vec<&str> = ev
            .members
            .iter()
            .filter_map(|m| live.prs.get(&m.key))
            .map(|p| p.title.as_str())
            .collect();
        match bump_info(&titles) {
            Some(mut b) => {
                if fetch && let Some(rep) = ev.rep.as_ref().and_then(|r| live.prs.get(r)) {
                    b.changelog_url = changelog_of(st, rep).await;
                }
                Some(b)
            }
            None => None,
        }
    } else {
        None
    };

    let inputs: Vec<ClusterInput> = ev
        .members
        .iter()
        .filter_map(|m| live.prs.get(&m.key))
        .map(|p| ClusterInput {
            paths: live
                .paths
                .get(&p.pr_key)
                .cloned()
                .or_else(|| p.paths.clone()),
            ..input_of(p)
        })
        .collect();
    let refs: Vec<&ClusterInput> = inputs.iter().collect();

    Ok(ClusterDetail {
        pattern: cluster_pattern(&refs),
        summary: summary_of(live, ev),
        representative: ev.rep.clone(),
        representative_progress: ev.rep_progress,
        sample_size: ev.row.sample_size.and_then(|s| u32::try_from(s).ok()),
        suggested_sample: count(suggested_sample_size(pool.len())),
        sample_pool: count(pool.len()),
        sample_forced: count(pool.iter().filter(|c| c.forced).count()),
        sample_done: ev.sample_done,
        bump,
        summary_run_id: ev.row.summary_run_id,
        safety: safety_checks(live, ev),
        members,
    })
}

/// A cluster that is shown: it exists and has at least two active members.
async fn visible(st: &AppState, id: i64) -> ApiResult<ClusterRow> {
    st.db
        .get_cluster(id)
        .await?
        .filter(|r| r.active_count >= prr_core::cluster::MIN_MEMBERS as i64)
        .ok_or_else(no_cluster)
}

async fn detail(st: &AppState, id: i64, fetch: bool) -> ApiResult<ClusterDetail> {
    let row = visible(st, id).await?;
    let live = load_live(st).await?;
    let ev = evaluate(st, &live, row, fetch).await?;
    detail_view(st, &live, &ev, fetch).await
}

// ---- routes ----

/// `GET /api/clusters`: the cluster list. Viewed state comes from the cached file lists only, so
/// the list never asks a forge.
async fn list(State(st): State<AppState>) -> ApiResult<Json<Vec<ClusterSummary>>> {
    let live = load_live(&st).await?;
    let mut out = Vec::new();
    for row in st.db.list_clusters().await? {
        let ev = evaluate(&st, &live, row, false).await?;
        out.push(summary_of(&live, &ev));
    }
    Ok(Json(out))
}

/// `GET /api/clusters/{id}`
async fn get_one(
    State(st): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<ClusterDetail>> {
    Ok(Json(detail(&st, id, true).await?))
}

/// Present = set, `null` = clear.
fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateBody {
    #[serde(default, deserialize_with = "double_option")]
    representative: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    sample_size: Option<Option<u32>>,
}

/// Draw the picks again from the current state: forced members always, `sample_size` others.
async fn apply_picks(st: &AppState, live: &Live, id: i64, redraw: bool) -> ApiResult<()> {
    let row = visible(st, id).await?;
    let size = usize::try_from(row.sample_size.unwrap_or(0)).unwrap_or(0);
    let ev = evaluate(st, live, row, true).await?;
    let picks = pick_sample(&ev.cands, size, seed(), redraw);
    st.db.set_cluster_picks(id, picks).await?;
    Ok(())
}

/// `PUT /api/clusters/{id}` `{ representative?, sampleSize? }`. A new representative clears the
/// equivalence results and picks; a new size draws the picks again.
async fn update(
    State(st): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<UpdateBody>,
) -> ApiResult<Json<ClusterDetail>> {
    visible(&st, id).await?;
    let live = load_live(&st).await?;
    let now = Timestamp::now();
    if let Some(rep) = body.representative {
        if let Some(key) = &rep {
            let members = st.db.list_cluster_members(id).await?;
            if !members
                .iter()
                .any(|m| !m.removed && m.pr_key == *key && live.prs.contains_key(key))
            {
                return Err(ApiError::bad_request("not an open member of this cluster"));
            }
        }
        st.db.set_cluster_representative(id, rep, now).await?;
    }
    if let Some(size) = body.sample_size {
        // 0..pool: the pool is what the check found equivalent.
        let ev = evaluate(&st, &live, visible(&st, id).await?, false).await?;
        let max = sample_pool(&ev.cands).len();
        let size =
            size.map(|s| i64::try_from(usize::try_from(s).unwrap_or(max).min(max)).unwrap_or(0));
        st.db.set_cluster_sample_size(id, size, now).await?;
        apply_picks(&st, &live, id, false).await?;
    }
    Ok(Json(detail(&st, id, true).await?))
}

/// `POST /api/clusters/{id}/repick`: redraw the unviewed picks.
async fn repick(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<ClusterDetail>> {
    visible(&st, id).await?;
    let live = load_live(&st).await?;
    apply_picks(&st, &live, id, true).await?;
    Ok(Json(detail(&st, id, true).await?))
}

/// `DELETE /api/clusters/{id}/members/{prKey}`: out of this cluster only. A recompute does not
/// bring the PR back.
async fn remove_member(
    State(st): State<AppState>,
    Path((id, pr_key)): Path<(i64, String)>,
) -> ApiResult<StatusCode> {
    let row = st.db.get_cluster(id).await?.ok_or_else(no_cluster)?;
    let active = st
        .db
        .list_cluster_members(id)
        .await?
        .iter()
        .any(|m| m.pr_key == pr_key && !m.removed);
    if !active || !st.db.remove_cluster_member(id, &pr_key).await? {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "notFound",
            "no such member",
        ));
    }
    if row.representative.as_deref() == Some(pr_key.as_str()) {
        st.db
            .set_cluster_representative(id, None, Timestamp::now())
            .await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

// ---- equivalence check ----

/// Releases the running mark of a check when the request ends, however it ends.
struct CheckGuard {
    mem: Arc<ClusterMem>,
    id: i64,
}

impl Drop for CheckGuard {
    fn drop(&mut self) {
        self.mem
            .checking
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.id);
    }
}

/// Patches of a PR at its head, one `list_files` and one `file_patch` per lazy file, all through
/// the review cache. Over the caps no patches are fetched: the marker makes the compare answer
/// "too large to compare".
async fn fetch_patches(st: &AppState, pr: &PrSummary) -> Result<Vec<FilePatch>, String> {
    let too_large = || {
        Ok(vec![
            FilePatch::text(String::new(), String::new());
            MAX_FILES + 1
        ])
    };
    let cx = review::context(st, &pr.pr_key)
        .await
        .map_err(|e| e.message().to_owned())?;
    let resp = review::files_of_summary(st, &cx, pr)
        .await
        .map_err(|e| e.message().to_owned())?;
    let changed: u64 = resp
        .files
        .iter()
        .map(|f| u64::from(f.additions) + u64::from(f.deletions))
        .sum();
    if resp.files.len() > MAX_FILES || changed > MAX_CHANGED_LINES as u64 {
        return too_large();
    }
    let mut out = Vec::with_capacity(resp.files.len());
    for f in &resp.files {
        let mut binary = f.binary;
        let patch = match &f.patch {
            Some(p) => Some(p.clone()),
            None if f.lazy => {
                match review::patch_of(
                    st,
                    &cx,
                    &pr.pr_key,
                    &pr.head_sha,
                    &pr.base_sha,
                    &f.path,
                    None,
                )
                .await
                {
                    Ok(d) => {
                        binary |= d.binary;
                        d.patch
                    }
                    Err(prr_forge::ForgeError::DiffTooLarge) => return too_large(),
                    Err(e) => return Err(e.to_string()),
                }
            }
            None => None,
        };
        // No patch text for a file with changes (binary, truncated, too large): the file is
        // compared by its blob sha instead of passing as empty text (decision 180).
        let changed = f.additions > 0 || f.deletions > 0;
        let no_patch = patch.is_none() && (changed || binary || f.truncated || f.lazy);
        out.push(FilePatch {
            path: f.path.clone(),
            patch: patch.unwrap_or_default(),
            no_patch,
            binary,
            sha: f.blob_sha.clone(),
        });
    }
    Ok(out)
}

/// `POST /api/clusters/{id}/check`: compare every member with the representative and store the
/// results with the heads they are for. Progress goes out as `clusterCheck` events.
async fn check(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<ClusterDetail>> {
    let row = visible(&st, id).await?;
    let m = mem(&st);
    if !m
        .checking
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(id)
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "checkRunning",
            "this cluster is being checked",
        ));
    }
    let _guard = CheckGuard { mem: m, id };

    let live = load_live(&st).await?;
    let ev = evaluate(&st, &live, row, false).await?;
    let rep = ev
        .rep
        .as_ref()
        .and_then(|r| live.prs.get(r))
        .ok_or_else(|| ApiError::bad_request("the cluster has no representative"))?;
    let others: Vec<&PrSummary> = ev
        .members
        .iter()
        .filter(|m| !m.is_rep)
        .filter_map(|m| live.prs.get(&m.key))
        .collect();
    let total = count(others.len());
    st.sync.emit(ServerEvent::ClusterCheck {
        cluster_id: id,
        done: 0,
        total,
    });
    let rep_patches = fetch_patches(&st, rep).await;
    for (i, pr) in others.iter().enumerate() {
        let result = match &rep_patches {
            Err(e) => load_error(e),
            Ok(rp) => match fetch_patches(&st, pr).await {
                Ok(mp) => compare_patches(rp, &mp),
                Err(e) => load_error(&e),
            },
        };
        st.db
            .save_equivalence(
                id,
                &pr.pr_key,
                &pr.head_sha,
                &rep.head_sha,
                result.equivalence,
                result.reason,
            )
            .await?;
        if i + 1 < others.len() {
            st.sync.emit(ServerEvent::ClusterCheck {
                cluster_id: id,
                done: count(i + 1),
                total,
            });
        }
    }
    // The fetches above learned every member's file list (Bitbucket has no paths before): reload
    // the paths so forced picks (lockfiles, decision 185) see them, then follow the new pool.
    let live = load_live(&st).await?;
    apply_picks(&st, &live, id, false).await?;
    st.sync.emit(ServerEvent::ClusterCheck {
        cluster_id: id,
        done: total,
        total,
    });
    Ok(Json(detail(&st, id, true).await?))
}
