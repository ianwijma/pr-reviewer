//! Review screen API (M2 spec 5.5): PR detail, changed files with a small
//! in-memory cache, and the native viewed state.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Json, Router};
use jiff::Timestamp;
use prr_core::model::{
    DiffRange, DiffRangeKind, FileDiff, FilesResponse, Forge, PrDetail, PrRef, PrSummary, Risk,
    ViewedState,
};
use prr_core::noise::is_lockfile;
use prr_core::risk::{self, RiskInput};
use prr_forge::{ForgeAdapter, ForgeError};
use serde::{Deserialize, Serialize};

use crate::api::{ApiError, ApiResult, account_for};
use crate::state::AppState;

/// Files cache entries kept (spec 5.5).
const CACHE_ENTRIES: usize = 32;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/prs/{key}", get(get_pr))
        .route("/api/prs/{key}/files", get(get_files))
        .route("/api/prs/{key}/files/patch", get(get_patch))
        .route("/api/prs/{key}/viewed", put(put_viewed))
}

// ---- cache ----

/// What the last detail call learned; the files and viewed routes need it.
#[derive(Debug, Clone)]
pub(crate) struct PrMeta {
    pub(crate) head_sha: String,
    pub(crate) base_sha: String,
    pub(crate) node_id: String,
    changed_files: u32,
    my_last_review_sha: Option<String>,
}

type FilesKey = (String, String, DiffRangeKind);

/// `(prKey, headSha, path, fromSha)`; `fromSha` is empty for the PR's own base..head patch.
type PatchKey = (String, String, String, String);

/// `(prKey, fromSha, toSha)`.
type ChangedKey = (String, String, String);

/// What the forge answered for one file patch. A refused diff is cached too, so the
/// forge is not asked again for the same head.
#[derive(Debug, Clone)]
enum PatchEntry {
    Patch(Box<FileDiff>),
    TooLarge,
}

/// Lazy patches kept (spec 6.2).
const PATCH_ENTRIES: usize = 64;
/// Changed-path sets kept (spec 6.3).
const CHANGED_ENTRIES: usize = 64;

#[derive(Default)]
struct Inner {
    tick: u64,
    files: HashMap<FilesKey, (u64, FilesResponse)>,
    patches: HashMap<PatchKey, (u64, PatchEntry)>,
    changed: HashMap<ChangedKey, (u64, Arc<HashSet<String>>)>,
    meta: HashMap<String, (u64, PrMeta)>,
    /// The account of each forge that everything above was learned with.
    accounts: HashMap<Forge, i64>,
}

impl Inner {
    fn is_bound(&self, account_id: i64) -> bool {
        self.accounts.values().any(|id| *id == account_id)
    }
}

/// Evict the least recently used entry while `map` holds more than `max`.
fn evict<K: Clone + Eq + std::hash::Hash, V>(map: &mut HashMap<K, (u64, V)>, max: usize) {
    while map.len() > max {
        let Some(oldest) = map
            .iter()
            .min_by_key(|(_, (t, _))| *t)
            .map(|(k, _)| k.clone())
        else {
            break;
        };
        map.remove(&oldest);
    }
}

/// In-memory state of the review routes: a small LRU of file lists keyed by
/// `(prKey, headSha, range)`, the last known head per PR, and the adapter.
#[derive(Default)]
pub struct ReviewCache {
    inner: Mutex<Inner>,
    /// PRs with a sequenced submit running (`crate::submit`).
    submitting: Mutex<HashSet<String>>,
}

impl ReviewCache {
    /// Mark `key` as being submitted; false when a submit of it is already running.
    pub(crate) fn begin_submit(&self, key: &str) -> bool {
        self.submitting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.to_owned())
    }

    pub(crate) fn end_submit(&self, key: &str) {
        self.submitting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(key);
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Drop everything learned from another account of `forge` (removed or replaced):
    /// viewed state and review shas belong to its user. Other forges keep their entries.
    fn bind_account(&self, forge: Forge, account_id: i64) {
        let mut g = self.lock();
        if g.accounts.get(&forge) != Some(&account_id) {
            let prefix = format!("{forge}:");
            g.files.retain(|(k, _, _), _| !k.starts_with(&prefix));
            g.patches.retain(|(k, _, _, _), _| !k.starts_with(&prefix));
            g.changed.retain(|(k, _, _), _| !k.starts_with(&prefix));
            g.meta.retain(|k, _| !k.starts_with(&prefix));
            g.accounts.insert(forge, account_id);
        }
    }

    fn get_patch(&self, key: &PatchKey) -> Option<PatchEntry> {
        let mut g = self.lock();
        g.tick += 1;
        let tick = g.tick;
        let e = g.patches.get_mut(key)?;
        e.0 = tick;
        Some(e.1.clone())
    }

    fn put_patch(&self, account_id: i64, key: PatchKey, entry: PatchEntry) {
        let mut g = self.lock();
        if !g.is_bound(account_id) {
            return;
        }
        g.tick += 1;
        let tick = g.tick;
        g.patches.insert(key, (tick, entry));
        evict(&mut g.patches, PATCH_ENTRIES);
    }

    fn get_changed(&self, key: &ChangedKey) -> Option<Arc<HashSet<String>>> {
        let mut g = self.lock();
        g.tick += 1;
        let tick = g.tick;
        let e = g.changed.get_mut(key)?;
        e.0 = tick;
        Some(e.1.clone())
    }

    fn put_changed(&self, account_id: i64, key: ChangedKey, paths: Arc<HashSet<String>>) {
        let mut g = self.lock();
        if !g.is_bound(account_id) {
            return;
        }
        g.tick += 1;
        let tick = g.tick;
        g.changed.insert(key, (tick, paths));
        evict(&mut g.changed, CHANGED_ENTRIES);
    }

    fn get_files(&self, key: &FilesKey) -> Option<FilesResponse> {
        let mut g = self.lock();
        g.tick += 1;
        let tick = g.tick;
        let e = g.files.get_mut(key)?;
        e.0 = tick;
        Some(e.1.clone())
    }

    /// Changed paths of the PR at `head_sha` when its full file list is cached (inbox risk).
    /// Does not touch the LRU order: an inbox read must not keep entries alive.
    pub(crate) fn known_paths(&self, pr_key: &str, head_sha: &str) -> Option<Vec<String>> {
        let g = self.lock();
        let key: FilesKey = (pr_key.to_owned(), head_sha.to_owned(), DiffRangeKind::All);
        let (_, resp) = g.files.get(&key)?;
        Some(resp.files.iter().map(|f| f.path.clone()).collect())
    }

    /// Whether the PR was loaded before by the bound account (it may have left the inbox since).
    fn knows(&self, pr_key: &str) -> bool {
        self.lock().meta.contains_key(pr_key)
    }

    /// Writes carry the account the request ran under. A request that finishes after the
    /// account changed must not put its data into the new account's cache.
    fn put_files(&self, account_id: i64, key: FilesKey, resp: FilesResponse) {
        let mut g = self.lock();
        if !g.is_bound(account_id) {
            return;
        }
        g.tick += 1;
        let tick = g.tick;
        g.files.insert(key, (tick, resp));
        evict(&mut g.files, CACHE_ENTRIES);
    }

    /// Reflect a viewed change in every cached list of the PR.
    fn set_viewed(&self, account_id: i64, pr_key: &str, path: &str, state: ViewedState) {
        let mut g = self.lock();
        if !g.is_bound(account_id) {
            return;
        }
        for ((k, _, _), (_, resp)) in &mut g.files {
            if k == pr_key {
                for f in resp.files.iter_mut().filter(|f| f.path == path) {
                    f.viewed = state;
                }
            }
        }
    }

    /// Forget the file lists and head of a PR after a write changed it.
    pub(crate) fn drop_pr(&self, account_id: i64, pr_key: &str) {
        let mut g = self.lock();
        if !g.is_bound(account_id) {
            return;
        }
        g.files.retain(|(k, _, _), _| k != pr_key);
        g.patches.retain(|(k, _, _, _), _| k != pr_key);
        g.meta.remove(pr_key);
    }

    fn get_meta(&self, pr_key: &str) -> Option<PrMeta> {
        let mut g = self.lock();
        g.tick += 1;
        let tick = g.tick;
        let e = g.meta.get_mut(pr_key)?;
        e.0 = tick;
        Some(e.1.clone())
    }

    fn put_meta(&self, account_id: i64, pr_key: &str, meta: PrMeta) {
        let mut g = self.lock();
        if !g.is_bound(account_id) {
            return;
        }
        g.tick += 1;
        let tick = g.tick;
        g.meta.insert(pr_key.to_owned(), (tick, meta));
        evict(&mut g.meta, CACHE_ENTRIES);
    }
}

// ---- request context ----

pub(crate) fn not_found(message: &'static str) -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "notFound", message)
}

pub(crate) fn forge_error(e: ForgeError) -> ApiError {
    match e {
        ForgeError::NotFound => not_found("no such pull request"),
        other => other.into(),
    }
}

fn plain(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// `<forge>:<host>/<owner>/<repo>#<n>` back to a `PrRef` (`github` or `bitbucket`).
/// Only the canonical spelling of a key passes.
pub fn parse_pr_key(key: &str) -> Option<PrRef> {
    let (forge, rest) = if let Some(rest) = key.strip_prefix("github:") {
        (Forge::Github, rest)
    } else {
        (Forge::Bitbucket, key.strip_prefix("bitbucket:")?)
    };
    let (path, number) = rest.rsplit_once('#')?;
    let number: u32 = number.parse().ok()?;
    let mut parts = path.split('/');
    let (host, owner, repo) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || !plain(host) || !plain(owner) || !plain(repo) {
        return None;
    }
    let pr = PrRef {
        forge,
        host: host.to_owned(),
        owner: owner.to_owned(),
        repo: repo.to_owned(),
        number,
    };
    (pr.pr_key() == key).then_some(pr)
}

pub(crate) struct Ctx {
    pub(crate) adapter: Arc<dyn ForgeAdapter>,
    pub(crate) pr: PrRef,
    /// The account this request runs under; cache writes are tagged with it.
    pub(crate) account_id: i64,
}

pub(crate) async fn context(st: &AppState, key: &str) -> ApiResult<Ctx> {
    let pr = parse_pr_key(key).ok_or_else(|| not_found("no such pull request"))?;
    // The account of the PR's own forge.
    let account = account_for(st, pr.forge).await?;
    if pr.host != account.host {
        return Err(not_found("no such pull request"));
    }
    st.review.bind_account(pr.forge, account.id);
    // Only repositories the account has connected (watched), PRs its inbox holds, or PRs it
    // already opened here (one may have left the inbox since).
    let watched = st.db.list_watched_repos(account.id).await?;
    let connected = watched.iter().any(|w| {
        w.enabled
            && w.owner.eq_ignore_ascii_case(&pr.owner)
            && w.repo.eq_ignore_ascii_case(&pr.repo)
    });
    if !connected && !st.review.knows(key) {
        let cached = st.db.list_pr_cache(account.id).await?;
        if !cached.iter().any(|r| r.pr_key == key) {
            return Err(not_found("no such pull request"));
        }
    }
    // The adapter of the account is shared with sync: one viewer login and budget per forge.
    let adapter = st.adapters.for_account(st.secrets.as_ref(), &account)?;
    Ok(Ctx {
        adapter,
        pr,
        account_id: account.id,
    })
}

/// Risk of a PR with the full file list: lines of lockfiles do not count toward size
/// (decision 145), `sensitive` is the repo's effective list (decision 142).
pub(crate) fn risk_of(s: &PrSummary, files: &[FileDiff], sensitive: &[String]) -> Risk {
    let (mut additions, mut deletions) = (u64::from(s.additions), u64::from(s.deletions));
    for f in files.iter().filter(|f| is_lockfile(&f.path)) {
        additions = additions.saturating_sub(u64::from(f.additions));
        deletions = deletions.saturating_sub(u64::from(f.deletions));
    }
    let paths: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
    risk::assess(&RiskInput {
        additions,
        deletions,
        files_count: u64::from(s.files_count),
        ci_state: s.ci_state,
        paths: Some(&paths),
        sensitive,
        first_time_author: s.first_time_author,
    })
}

fn meta_of(d: &PrDetail) -> PrMeta {
    PrMeta {
        head_sha: d.head_sha.clone(),
        base_sha: d.summary.base_sha.clone(),
        node_id: d.node_id.clone(),
        changed_files: d.changed_files,
        my_last_review_sha: d.my_last_review_sha.clone(),
    }
}

/// Publish what the review calls cost to the shared budget (status bar, sync pacing; spec 5.3).
pub(crate) fn note_budget(st: &AppState, cx: &Ctx) {
    if let Some(b) = cx.adapter.budget() {
        st.sync.record_budget(b);
    }
}

/// The detail with the B11 fallback: no review of the viewer on GitHub means the head the
/// viewer last reviewed locally.
pub(crate) async fn detail_of(st: &AppState, cx: &Ctx, key: &str) -> ApiResult<PrDetail> {
    let result = cx.adapter.get_pr(&cx.pr).await;
    note_budget(st, cx);
    let mut d = result.map_err(forge_error)?;
    // A new head makes the chat context dirs of this PR obsolete (decision 122).
    crate::ai::chat::drop_outdated_contexts(&st.db, st.ai.runs_root(), key, &d.head_sha).await;
    // The UI gates features on these; the adapter of the PR's forge is the authority.
    d.caps = cx.adapter.caps();
    if d.my_last_review_sha.is_none() {
        d.my_last_review_sha = st
            .db
            .get_pr_local(key)
            .await?
            .and_then(|l| l.last_reviewed_head_sha);
    }
    // Local tags (spec 8), both forges.
    d.local_tags = st.db.list_pr_tags(key).await?;
    d.summary.local_tags.clone_from(&d.local_tags);
    Ok(d)
}

/// Meta of the last detail call, or a fresh detail call when there is none.
pub(crate) async fn meta(st: &AppState, cx: &Ctx, key: &str) -> ApiResult<PrMeta> {
    if let Some(m) = st.review.get_meta(key) {
        return Ok(m);
    }
    let d = detail_of(st, cx, key).await?;
    let m = meta_of(&d);
    st.review.put_meta(cx.account_id, key, m.clone());
    Ok(m)
}

/// Meta from a fresh detail call (never the cache), remembered for the next call.
pub(crate) async fn live_meta(st: &AppState, cx: &Ctx, key: &str) -> ApiResult<PrMeta> {
    let d = detail_of(st, cx, key).await?;
    let m = meta_of(&d);
    st.review.put_meta(cx.account_id, key, m.clone());
    Ok(m)
}

// ---- routes ----

async fn get_pr(State(st): State<AppState>, Path(key): Path<String>) -> ApiResult<Json<PrDetail>> {
    let cx = context(&st, &key).await?;
    let mut detail = detail_of(&st, &cx, &key).await?;
    let m = meta_of(&detail);
    st.review.put_meta(cx.account_id, &key, m.clone());
    st.db.touch_last_opened(&key, Timestamp::now()).await?;
    // Risk with the full file list (cached for the files route that follows). A failed
    // list keeps the adapter's risk without path factors.
    if let Ok(files) = load_files(&st, &cx, &key, &m, DiffRangeKind::All).await {
        let sensitive = prr_core::settings::Settings::load(&st.db)
            .await?
            .risk
            .sensitive_for(&cx.pr.repo_key());
        detail.risk = risk_of(&detail.summary, &files.files, &sensitive);
    }
    Ok(Json(detail))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FilesQuery {
    #[serde(default)]
    range: Option<String>,
}

async fn get_files(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Query(q): Query<FilesQuery>,
) -> ApiResult<Json<FilesResponse>> {
    let kind = match q.range.as_deref() {
        None | Some("all") => DiffRangeKind::All,
        Some("sinceReview") => DiffRangeKind::SinceReview,
        Some(_) => {
            return Err(ApiError::bad_request(
                "range must be `all` or `sinceReview`",
            ));
        }
    };
    let cx = context(&st, &key).await?;
    let m = meta(&st, &cx, &key).await?;
    let mut resp = load_files(&st, &cx, &key, &m, kind).await?;
    if !cx.adapter.caps().viewed_files {
        apply_local_viewed(&st, &cx, &key, &m.head_sha, &mut resp.files).await?;
    }
    Ok(Json(resp))
}

/// File list of a PR at its head: cache first, then the forge.
async fn load_files(
    st: &AppState,
    cx: &Ctx,
    key: &str,
    m: &PrMeta,
    kind: DiffRangeKind,
) -> ApiResult<FilesResponse> {
    let cache_key: FilesKey = (key.to_owned(), m.head_sha.clone(), kind);
    if let Some(hit) = st.review.get_files(&cache_key) {
        return Ok(hit);
    }
    let resp = match kind {
        DiffRangeKind::All => {
            let listed = cx.adapter.list_files(&cx.pr, &m.head_sha).await;
            note_budget(st, cx);
            let files = listed.map_err(forge_error)?;
            FilesResponse {
                shown: u32::try_from(files.len()).unwrap_or(u32::MAX),
                files,
                changed_files: m.changed_files,
                head_sha: m.head_sha.clone(),
                range: DiffRange {
                    kind,
                    from_sha: None,
                    compare_status: None,
                },
            }
        }
        DiffRangeKind::SinceReview => {
            let from = match m.my_last_review_sha.clone() {
                Some(s) => Some(s),
                None => st
                    .db
                    .get_pr_local(key)
                    .await?
                    .and_then(|l| l.last_reviewed_head_sha),
            };
            let Some(from) = from.filter(|f| *f != m.head_sha) else {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "noReviewBase",
                    "no earlier review to compare with",
                ));
            };
            let compared = cx.adapter.compare(&cx.pr, &from, &m.head_sha).await;
            note_budget(st, cx);
            let (files, status) = compared.map_err(|e| match e {
                ForgeError::NotFound => ApiError::new(
                    StatusCode::NOT_FOUND,
                    "reviewCommitGone",
                    "the commit of your last review no longer exists",
                ),
                other => other.into(),
            })?;
            FilesResponse {
                shown: u32::try_from(files.len()).unwrap_or(u32::MAX),
                files,
                changed_files: m.changed_files,
                head_sha: m.head_sha.clone(),
                range: DiffRange {
                    kind,
                    from_sha: Some(from),
                    compare_status: Some(status),
                },
            }
        }
    };
    st.review.put_files(cx.account_id, cache_key, resp.clone());
    Ok(resp)
}

/// Paths changed between two commits of the PR, one forge call per sha pair (spec 6.3).
async fn changed_between(
    st: &AppState,
    cx: &Ctx,
    key: &str,
    from: &str,
    to: &str,
) -> ApiResult<Arc<HashSet<String>>> {
    let ck: ChangedKey = (key.to_owned(), from.to_owned(), to.to_owned());
    if let Some(hit) = st.review.get_changed(&ck) {
        return Ok(hit);
    }
    let listed = cx.adapter.changed_paths(&cx.pr, from, to).await;
    note_budget(st, cx);
    let paths: Arc<HashSet<String>> = Arc::new(listed.map_err(forge_error)?.into_iter().collect());
    st.review.put_changed(cx.account_id, ck, paths.clone());
    Ok(paths)
}

/// Local viewed (spec 6.3), for forges without a native viewed state: a stored mark counts
/// while the file is unchanged since the head it was made at, else it is dismissed.
async fn apply_local_viewed(
    st: &AppState,
    cx: &Ctx,
    key: &str,
    head: &str,
    files: &mut [FileDiff],
) -> ApiResult<()> {
    let marks: HashMap<String, String> = st.db.list_file_viewed(key).await?.into_iter().collect();
    if marks.is_empty() {
        return Ok(());
    }
    // One diffstat call per distinct older head.
    let mut changed: HashMap<&str, Option<Arc<HashSet<String>>>> = HashMap::new();
    for at in marks.values().filter(|h| h.as_str() != head) {
        if !changed.contains_key(at.as_str()) {
            let r = match changed_between(st, cx, key, at, head).await {
                Ok(p) => Some(p),
                Err(_) => {
                    tracing::warn!("could not tell what changed since a viewed mark");
                    None
                }
            };
            changed.insert(at.as_str(), r);
        }
    }
    for f in files {
        let Some(at) = marks.get(&f.path) else {
            continue;
        };
        f.viewed = if at == head {
            ViewedState::Viewed
        } else {
            match changed.get(at.as_str()) {
                Some(Some(paths)) if !paths.contains(&f.path) => ViewedState::Viewed,
                // Changed, or unknown (the diffstat failed): ask for a new look.
                _ => ViewedState::Dismissed,
            }
        };
    }
    Ok(())
}

#[derive(Deserialize)]
struct PatchQuery {
    path: String,
    /// Diff from this commit instead of the PR base: the "since my review" range (C10).
    from: Option<String>,
}

/// Patch of one file of a forge that lists files without patches (spec 6.2). With `from`,
/// the two-commit diff `from..head`.
async fn get_patch(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Query(q): Query<PatchQuery>,
) -> ApiResult<Json<FileDiff>> {
    if q.path.is_empty() || q.path.len() > 4096 {
        return Err(ApiError::bad_request("invalid path"));
    }
    let from = q.from.as_deref().filter(|f| !f.is_empty());
    if from.is_some_and(|f| f.len() > 64 || !f.chars().all(|c| c.is_ascii_alphanumeric())) {
        return Err(ApiError::bad_request("invalid from"));
    }
    let cx = context(&st, &key).await?;
    let m = meta(&st, &cx, &key).await?;
    patch_of(&st, &cx, &key, &m.head_sha, &m.base_sha, &q.path, from)
        .await
        .map(Json)
        .map_err(forge_error)
}

/// Patch of one file at `head_sha`, cache first (`from` = base of a two-commit diff). A refused
/// diff is cached too. Shared with the cluster equivalence check.
pub(crate) async fn patch_of(
    st: &AppState,
    cx: &Ctx,
    key: &str,
    head_sha: &str,
    base_sha: &str,
    path: &str,
    from: Option<&str>,
) -> Result<FileDiff, ForgeError> {
    let ck: PatchKey = (
        key.to_owned(),
        head_sha.to_owned(),
        path.to_owned(),
        from.unwrap_or_default().to_owned(),
    );
    match st.review.get_patch(&ck) {
        Some(PatchEntry::Patch(f)) => return Ok(*f),
        Some(PatchEntry::TooLarge) => return Err(ForgeError::DiffTooLarge),
        None => {}
    }
    let fetched = cx
        .adapter
        .file_patch(&cx.pr, head_sha, from.unwrap_or(base_sha), path)
        .await;
    note_budget(st, cx);
    match fetched {
        Ok(f) if f.too_large => {
            st.review.put_patch(cx.account_id, ck, PatchEntry::TooLarge);
            Err(ForgeError::DiffTooLarge)
        }
        Ok(f) => {
            st.review
                .put_patch(cx.account_id, ck, PatchEntry::Patch(Box::new(f.clone())));
            Ok(f)
        }
        Err(ForgeError::DiffTooLarge) => {
            st.review.put_patch(cx.account_id, ck, PatchEntry::TooLarge);
            Err(ForgeError::DiffTooLarge)
        }
        Err(e) => Err(e),
    }
}

/// File list of a cached inbox PR at its head with the viewed state of the review screen
/// (GitHub native, Bitbucket local marks). For the cluster screens.
pub(crate) async fn files_of_summary(
    st: &AppState,
    cx: &Ctx,
    s: &PrSummary,
) -> ApiResult<FilesResponse> {
    let m = PrMeta {
        head_sha: s.head_sha.clone(),
        base_sha: s.base_sha.clone(),
        node_id: s.id.clone(),
        changed_files: s.files_count,
        my_last_review_sha: None,
    };
    let mut resp = load_files(st, cx, &s.pr_key, &m, DiffRangeKind::All).await?;
    if !cx.adapter.caps().viewed_files {
        apply_local_viewed(st, cx, &s.pr_key, &m.head_sha, &mut resp.files).await?;
    }
    Ok(resp)
}

/// Changed paths of an inbox PR at its head straight from the forge. The list is not put into
/// the 32-entry cache, so a big cluster cannot push out the lists other screens still need.
pub(crate) async fn fetch_paths(st: &AppState, s: &PrSummary) -> Option<Vec<String>> {
    let cx = context(st, &s.pr_key).await.ok()?;
    let listed = cx.adapter.list_files(&cx.pr, &s.head_sha).await;
    note_budget(st, &cx);
    Some(listed.ok()?.into_iter().map(|f| f.path).collect())
}

/// The cached file list of a PR at `head_sha`, without a forge call (and without touching
/// the viewed marks of forges that keep them locally).
pub(crate) fn cached_files(st: &AppState, key: &str, head_sha: &str) -> Option<FilesResponse> {
    st.review
        .get_files(&(key.to_owned(), head_sha.to_owned(), DiffRangeKind::All))
}

#[derive(Deserialize)]
struct ViewedBody {
    path: String,
    viewed: bool,
}

#[derive(Serialize)]
struct ViewedReply {
    path: String,
    viewed: ViewedState,
}

async fn put_viewed(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(body): Json<ViewedBody>,
) -> ApiResult<Json<ViewedReply>> {
    if body.path.is_empty() || body.path.len() > 4096 {
        return Err(ApiError::bad_request("invalid path"));
    }
    let cx = context(&st, &key).await?;
    let m = meta(&st, &cx, &key).await?;
    if !cx.adapter.caps().viewed_files {
        // No native viewed state: keep the mark here, at the head being viewed (spec 6.3).
        let state = if body.viewed {
            st.db
                .set_file_viewed(&key, &body.path, &m.head_sha, Timestamp::now())
                .await?;
            ViewedState::Viewed
        } else {
            st.db.clear_file_viewed(&key, &body.path).await?;
            ViewedState::Unviewed
        };
        return Ok(Json(ViewedReply {
            path: body.path,
            viewed: state,
        }));
    }
    let result = cx
        .adapter
        .set_viewed(&cx.pr, &m.node_id, &body.path, body.viewed)
        .await;
    note_budget(&st, &cx);
    let state = result.map_err(forge_error)?;
    st.review.set_viewed(cx.account_id, &key, &body.path, state);
    Ok(Json(ViewedReply {
        path: body.path,
        viewed: state,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use prr_core::model::FileDiff;

    #[test]
    fn keys_parse_only_in_canonical_form() {
        let pr = parse_pr_key("github:github.com/ianwijma/prr-sandbox#1").unwrap();
        assert_eq!(
            (pr.owner.as_str(), pr.repo.as_str(), pr.number),
            ("ianwijma", "prr-sandbox", 1)
        );
        assert_eq!(pr.host, "github.com");
        for bad in [
            "",
            "github:",
            "github:github.com/o/r",
            "github:github.com/o/r#x",
            "github:github.com/o/r#01",
            "github:github.com/o#1",
            "github:github.com/o/r/x#1",
            "github:github.com/../r#1",
            "bitbucket:bitbucket.org/o/r",
            "gitlab:gitlab.com/o/r#1",
            "github:github.com/o r/r#1",
        ] {
            assert!(parse_pr_key(bad).is_none(), "{bad}");
        }
        let bb = parse_pr_key("bitbucket:bitbucket.org/prr-sandbox/widgets#7").unwrap();
        assert_eq!(bb.forge, Forge::Bitbucket);
        assert_eq!(
            (
                bb.host.as_str(),
                bb.owner.as_str(),
                bb.repo.as_str(),
                bb.number
            ),
            ("bitbucket.org", "prr-sandbox", "widgets", 7)
        );
    }

    fn resp(sha: &str) -> FilesResponse {
        FilesResponse {
            files: vec![FileDiff {
                path: "a".into(),
                old_path: None,
                status: prr_core::model::FileStatus::Modified,
                additions: 1,
                deletions: 0,
                patch: None,
                binary: false,
                truncated: false,
                noise: None,
                is_test: false,
                viewed: ViewedState::Unviewed,
                blob_sha: None,
                lazy: false,
                too_large: false,
            }],
            changed_files: 1,
            shown: 1,
            head_sha: sha.into(),
            range: DiffRange {
                kind: DiffRangeKind::All,
                from_sha: None,
                compare_status: None,
            },
        }
    }

    #[test]
    fn lru_keeps_32_most_recently_used() {
        let c = ReviewCache::default();
        c.bind_account(Forge::Github, 1);
        let k = |i: usize| ("k".to_owned(), format!("sha{i}"), DiffRangeKind::All);
        for i in 0..32 {
            c.put_files(1, k(i), resp("x"));
        }
        // Touch the oldest so the next one evicted is sha1.
        assert!(c.get_files(&k(0)).is_some());
        c.put_files(1, k(32), resp("x"));
        assert!(c.get_files(&k(0)).is_some());
        assert!(c.get_files(&k(1)).is_none());
        assert!(c.get_files(&k(32)).is_some());
        assert_eq!(c.lock().files.len(), 32);
    }

    #[test]
    fn another_account_starts_with_empty_caches() {
        let c = ReviewCache::default();
        let k = "github:github.com/o/r#1";
        let key: FilesKey = (k.to_owned(), "h".to_owned(), DiffRangeKind::All);
        let meta = || PrMeta {
            head_sha: "h".into(),
            base_sha: "b".into(),
            node_id: "n".into(),
            changed_files: 1,
            my_last_review_sha: Some("old".into()),
        };
        c.bind_account(Forge::Github, 1);
        c.put_files(1, key.clone(), resp("h"));
        c.put_meta(1, k, meta());
        c.bind_account(Forge::Github, 1);
        assert!(c.get_files(&key).is_some() && c.get_meta(k).is_some());
        assert!(c.knows(k));
        c.bind_account(Forge::Github, 2);
        assert!(c.get_files(&key).is_none());
        assert!(c.get_meta(k).is_none());
        assert!(!c.knows(k));
        // A request of account 1 that finishes now must not fill account 2's cache.
        c.put_files(1, key.clone(), resp("h"));
        c.put_meta(1, k, meta());
        c.set_viewed(1, k, "a", ViewedState::Viewed);
        assert!(c.get_files(&key).is_none());
        assert!(c.get_meta(k).is_none());
    }

    #[test]
    fn binding_another_forge_keeps_the_first_forges_entries() {
        let c = ReviewCache::default();
        let gh: FilesKey = (
            "github:h/o/r#1".to_owned(),
            "h".to_owned(),
            DiffRangeKind::All,
        );
        let bb: FilesKey = (
            "bitbucket:b/w/r#1".to_owned(),
            "h".to_owned(),
            DiffRangeKind::All,
        );
        c.bind_account(Forge::Github, 1);
        c.bind_account(Forge::Bitbucket, 2);
        c.put_files(1, gh.clone(), resp("h"));
        c.put_files(2, bb.clone(), resp("h"));
        assert!(c.get_files(&gh).is_some() && c.get_files(&bb).is_some());
        // A new Bitbucket account drops only Bitbucket entries.
        c.bind_account(Forge::Bitbucket, 3);
        assert!(c.get_files(&gh).is_some());
        assert!(c.get_files(&bb).is_none());
    }

    #[test]
    fn viewed_updates_every_range_of_the_pr_only() {
        let c = ReviewCache::default();
        c.bind_account(Forge::Github, 1);
        let all = ("k".to_owned(), "h".to_owned(), DiffRangeKind::All);
        let since = ("k".to_owned(), "h".to_owned(), DiffRangeKind::SinceReview);
        let other = ("other".to_owned(), "h".to_owned(), DiffRangeKind::All);
        for key in [&all, &since, &other] {
            c.put_files(1, key.clone(), resp("h"));
        }
        c.set_viewed(1, "k", "a", ViewedState::Viewed);
        assert_eq!(
            c.get_files(&all).unwrap().files[0].viewed,
            ViewedState::Viewed
        );
        assert_eq!(
            c.get_files(&since).unwrap().files[0].viewed,
            ViewedState::Viewed
        );
        assert_eq!(
            c.get_files(&other).unwrap().files[0].viewed,
            ViewedState::Unviewed
        );
    }
}
