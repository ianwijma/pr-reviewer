//! `BitbucketAdapter`: `ForgeAdapter` over the thin client. Reads (M4 step 6)
//! and writes (step 8). `submit_review` and `dismiss_review` stay `Unsupported`:
//! Bitbucket has no atomic review (`caps.atomicReview` false).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::{StreamExt, stream};
use jiff::Timestamp;
use prr_core::model::{
    Caps, CommentKind, FileDiff, Forge, PersonCandidate, PrDetail, PrRef, RateBudget, RepoGroup,
    RepoOption, RepoPage, Task, TokenKind, TokenTestResult, ViewedState,
};
use prr_forge::{
    FileContent, ForgeAdapter, ForgeError, ForgeResult, InboxPage, InboxQuery, MergeOptions,
    MergeOutcome, MergeRequest, NewComment, PostedComment, ReviewVerdict, Viewer,
};

use crate::client::{BitbucketClient, Priority};
use crate::inbox::{self, RepoKey, plan_repos, repo_cap};
use crate::people::{self, PeopleCtx, PeopleState};
use crate::review::{self, Caches, ViewerInfo};
use crate::tasks;
use crate::wire::{WirePr, WireRepo, WireUser, WireWorkspaceAccess};
use crate::write::{self, FileCommentFlags, MergePoll};

/// Scopes the three test calls prove.
const SCOPE_USER: &str = "read:user:bitbucket";
const SCOPE_WORKSPACE: &str = "read:workspace:bitbucket";
const SCOPE_REPOSITORY: &str = "read:repository:bitbucket";
/// Cannot be probed without a write (spec 5.3 step 4).

#[derive(Debug, Clone)]
pub struct BitbucketAdapter {
    client: BitbucketClient,
    /// `GET /user`, read once.
    user: Arc<Mutex<Option<WireUser>>>,
    /// Workspace slugs of the token's user, read once.
    workspaces: Arc<Mutex<Option<Vec<String>>>>,
    caches: Arc<Caches>,
    /// `caps.fileComments`: the token check or a first file comment sets it.
    file_comments: Arc<AtomicBool>,
    /// Inbox cycles so far (round-robin position of the repo cap).
    cycle: Arc<AtomicU64>,
    /// Newest PR update per watched repo, from earlier cycles.
    activity: Arc<Mutex<HashMap<RepoKey, Timestamp>>>,
    /// Last poll per watched person and the members cache (in memory, decision 166).
    people: Arc<Mutex<PeopleState>>,
    /// Path-only `inline` was refused once: file comments go on line 1 (spec 7.2).
    file_fallback: Arc<AtomicBool>,
    /// How the merge task-status is polled.
    merge_poll: MergePoll,
}

impl BitbucketAdapter {
    pub fn new(client: BitbucketClient) -> Self {
        Self {
            file_fallback: Arc::default(),
            merge_poll: MergePoll::default(),
            client,
            user: Arc::default(),
            workspaces: Arc::default(),
            caches: Arc::default(),
            file_comments: Arc::default(),
            cycle: Arc::default(),
            activity: Arc::default(),
            people: Arc::default(),
        }
    }

    pub fn client(&self) -> &BitbucketClient {
        &self.client
    }

    /// Merge poll interval and limit (tests inject short ones).
    #[must_use]
    pub fn with_merge_poll(mut self, poll: MergePoll) -> Self {
        self.merge_poll = poll;
        self
    }

    fn file_flags(&self) -> FileCommentFlags<'_> {
        FileCommentFlags {
            supported: &self.file_comments,
            fallback: &self.file_fallback,
        }
    }

    /// Sets `caps.fileComments` (path-only inline comments accepted).
    pub fn set_file_comments(&self, on: bool) {
        self.file_comments.store(on, Ordering::Relaxed);
    }

    async fn user(&self, client: &BitbucketClient) -> ForgeResult<WireUser> {
        if let Some(u) = self.user.lock().unwrap().clone() {
            return Ok(u);
        }
        let u = client.get_user().await?;
        *self.user.lock().unwrap() = Some(u.clone());
        Ok(u)
    }

    async fn viewer_info(&self) -> ForgeResult<ViewerInfo> {
        let u = self.user(&self.client).await?;
        Ok(ViewerInfo {
            login: u.nickname.or(u.display_name).unwrap_or_default(),
            account_id: u.account_id,
        })
    }

    async fn workspace_slugs(&self, client: &BitbucketClient) -> ForgeResult<Vec<String>> {
        if let Some(w) = self.workspaces.lock().unwrap().clone() {
            return Ok(w);
        }
        let rows: Vec<WireWorkspaceAccess> = client.get_all("/user/workspaces", 100).await?;
        let slugs: Vec<String> = rows
            .into_iter()
            .filter_map(|r| r.workspace.and_then(|w| w.slug))
            .collect();
        *self.workspaces.lock().unwrap() = Some(slugs.clone());
        Ok(slugs)
    }
}

/// A test call failed: name the call, and the scope when the token lacks it.
fn step_error(call: &str, scope: &str, e: ForgeError) -> ForgeError {
    match e {
        ForgeError::TokenPermission { message } => ForgeError::TokenPermission {
            message: format!("{call} refused: token is missing the scope {scope} ({message})"),
        },
        ForgeError::Http { status, message } => ForgeError::Http {
            status,
            message: format!("{call} failed: {message}"),
        },
        ForgeError::NotFound => ForgeError::Http {
            status: 404,
            message: format!("{call} failed: not found"),
        },
        other => other,
    }
}

/// Repos per picker page and the most workspace calls one picker request makes.
const PAGE_LEN: u32 = 50;
const MAX_CALLS_PER_PAGE: usize = 10;

/// Network, token and rate-limit errors fail the whole repo listing as one error; only a
/// genuine per-workspace answer (403, 404, 5xx...) skips the workspace (decision 216).
fn fails_request(e: &ForgeError) -> bool {
    matches!(
        e,
        ForgeError::Offline
            | ForgeError::Timeout
            | ForgeError::TokenInvalid
            | ForgeError::RateLimited { .. }
    )
}

fn bad_cursor() -> ForgeError {
    ForgeError::Http {
        status: 400,
        message: "bad cursor".to_owned(),
    }
}

/// Current cursor format version; any other (or missing) `v` is a bad cursor.
const CURSOR_VERSION: u64 = 1;

/// Cursor: base64url of `{"v": 1, "w": workspace index, "p": page, "s": a workspace answered
/// so far}`.
fn encode_cursor(w: usize, p: u32, any_ok: bool) -> String {
    URL_SAFE_NO_PAD
        .encode(serde_json::json!({ "v": CURSOR_VERSION, "w": w, "p": p, "s": any_ok }).to_string())
}

fn decode_cursor(c: &str) -> ForgeResult<(usize, u32, bool)> {
    let bytes = URL_SAFE_NO_PAD.decode(c).map_err(|_| bad_cursor())?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| bad_cursor())?;
    if v["v"].as_u64() != Some(CURSOR_VERSION) {
        return Err(bad_cursor());
    }
    let w = v["w"].as_u64().and_then(|w| usize::try_from(w).ok());
    let p = v["p"].as_u64().and_then(|p| u32::try_from(p).ok());
    let s = v["s"].as_bool();
    match (w, p, s) {
        (Some(w), Some(p), Some(s)) if p >= 1 => Ok((w, p, s)),
        _ => Err(bad_cursor()),
    }
}

fn pct_encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn plain_slug(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

#[async_trait::async_trait]
impl ForgeAdapter for BitbucketAdapter {
    fn forge(&self) -> Forge {
        Forge::Bitbucket
    }

    fn caps(&self) -> Caps {
        Caps {
            viewed_files: false,
            pending_review: false,
            suggestions: false,
            labels: false,
            reactions: false,
            tasks: true,
            reopen: false,
            file_comments: self.file_comments.load(Ordering::Relaxed),
            cross_repo_search: false,
            auto_merge: false,
            update_branch: false,
            // Decision 96: native reply threads on PR-level comments.
            pr_comment_replies: true,
            merge_queue: false,
            atomic_review: false,
        }
    }

    async fn viewer(&self) -> ForgeResult<Viewer> {
        let u = self.user(&self.client).await?;
        let id = u
            .account_id
            .clone()
            .ok_or_else(|| ForgeError::Decode("no account_id".into()))?;
        Ok(Viewer {
            login: u
                .nickname
                .clone()
                .or(u.display_name.clone())
                .unwrap_or_else(|| id.clone()),
            id,
            avatar_url: u.links.and_then(|l| l.avatar).and_then(|a| a.href),
        })
    }

    /// Spec 5.3: `GET /user`, `GET /user/workspaces`, one repo listing. A failure
    /// names the call, and the scope when the answer is a 403.
    async fn test_token(&self) -> ForgeResult<TokenTestResult> {
        let user = self
            .client
            .get_user()
            .await
            .map_err(|e| step_error("GET /user", SCOPE_USER, e))?;
        *self.user.lock().unwrap() = Some(user.clone());
        let rows: Vec<WireWorkspaceAccess> = self
            .client
            .get_all("/user/workspaces", 100)
            .await
            .map_err(|e| step_error("GET /user/workspaces", SCOPE_WORKSPACE, e))?;
        let slugs: Vec<String> = rows
            .into_iter()
            .filter_map(|r| r.workspace.and_then(|w| w.slug))
            .collect();
        *self.workspaces.lock().unwrap() = Some(slugs.clone());
        let mut warnings = Vec::new();
        match slugs.first() {
            Some(first) if plain_slug(first) => {
                let path = format!("/repositories/{first}?pagelen=1&role=member");
                self.client.get_json(&path).await.map_err(|e| {
                    step_error("GET /repositories/{workspace}", SCOPE_REPOSITORY, e)
                })?;
            }
            _ => warnings.push("No workspaces found for this account".to_owned()),
        }
        warnings.push(
            "Write access cannot be tested without a write; it is checked on the first write"
                .to_owned(),
        );
        Ok(TokenTestResult {
            login: user
                .nickname
                .clone()
                .or_else(|| user.display_name.clone())
                .unwrap_or_default(),
            display_name: user.display_name,
            workspaces: slugs,
            token_kind: TokenKind::ApiToken,
            scopes_found: vec![
                SCOPE_USER.to_owned(),
                SCOPE_WORKSPACE.to_owned(),
                SCOPE_REPOSITORY.to_owned(),
            ],
            missing_scopes: vec![],
            warnings,
        })
    }

    async fn list_repos(&self) -> ForgeResult<Vec<RepoGroup>> {
        let slugs = self.workspace_slugs(&self.client).await?;
        let started = std::time::Instant::now();
        let client = &self.client;
        // At most 4 workspaces in flight; `buffered` keeps the workspace order.
        let results: Vec<(String, ForgeResult<RepoGroup>)> =
            stream::iter(slugs.into_iter().filter(|s| plain_slug(s)))
                .map(|ws: String| async move {
                    let res = async {
                        let path = format!(
                            "/repositories/{ws}?role=member&sort=slug&fields=next,values.slug,values.is_private"
                        );
                        let repos: Vec<WireRepo> = client.get_all(&path, 100).await?;
                        let options: Vec<RepoOption> = repos
                            .into_iter()
                            .filter_map(|r| {
                                Some(RepoOption {
                                    owner: ws.clone(),
                                    name: r.slug?,
                                    private: r.is_private.unwrap_or(true),
                                    suggested: false,
                                })
                            })
                            .collect();
                        Ok(RepoGroup {
                            forge: Forge::Bitbucket,
                            owner: ws.clone(),
                            repos: options,
                        })
                    }
                    .await;
                    (ws, res)
                })
                .buffered(4)
                .collect()
                .await;
        // A failing workspace is skipped (decision 216); network, token and rate-limit errors
        // fail the listing, and so does every workspace failing. `RepoGroup` cannot carry
        // warnings, so skipped workspaces are logged only (the paged listing returns them).
        let mut groups = Vec::new();
        let mut last_err = None;
        for (ws, res) in results {
            match res {
                Ok(g) => groups.push(g),
                Err(e) if fails_request(&e) => return Err(e),
                Err(e) => {
                    tracing::warn!(workspace = %ws, error = %e, "bitbucket workspace skipped");
                    last_err = Some(e);
                }
            }
        }
        if groups.is_empty()
            && let Some(e) = last_err
        {
            return Err(e);
        }
        tracing::info!(
            workspaces = groups.len(),
            repos = groups.iter().map(|g| g.repos.len()).sum::<usize>(),
            elapsed_ms = started.elapsed().as_millis() as u64,
            "bitbucket repos listed"
        );
        Ok(groups)
    }

    /// One call per workspace page (spec: paged repo picker). Cursor = (workspace index, page).
    async fn list_repos_page(
        &self,
        cursor: Option<&str>,
        query: Option<&str>,
    ) -> ForgeResult<RepoPage> {
        let slugs: Vec<String> = self
            .workspace_slugs(&self.client)
            .await?
            .into_iter()
            .filter(|s| plain_slug(s))
            .collect();
        let (mut w, mut p, mut any_ok) = match cursor {
            None => (0, 1, false),
            Some(c) => decode_cursor(c)?,
        };
        if w > slugs.len() {
            return Err(bad_cursor());
        }
        let q = query.map(str::trim).filter(|q| !q.is_empty());
        let mut repos = Vec::new();
        let mut warnings = Vec::new();
        let mut calls = 0;
        let mut last_err = None;
        while w < slugs.len() && calls < MAX_CALLS_PER_PAGE && repos.is_empty() {
            calls += 1;
            let ws = &slugs[w];
            let mut path = format!(
                "/repositories/{ws}?role=member&sort=slug&fields=next,values.slug,values.is_private&pagelen={PAGE_LEN}&page={p}"
            );
            // A workspace whose slug matches lists all its repos (decision 220); the others
            // filter by repo name.
            if let Some(q) = q
                && !ws.to_lowercase().contains(&q.to_lowercase())
            {
                let bbql = format!(
                    "name ~ \"{}\"",
                    q.replace('\\', "\\\\").replace('"', "\\\"")
                );
                path.push_str("&q=");
                path.push_str(&pct_encode(&bbql));
            }
            match self.client.get_page::<WireRepo>(&path).await {
                Ok(page) => {
                    any_ok = true;
                    repos.extend(page.values.into_iter().filter_map(|r| {
                        Some(RepoOption {
                            owner: ws.clone(),
                            name: r.slug?,
                            private: r.is_private.unwrap_or(true),
                            suggested: false,
                        })
                    }));
                    if page.next.is_some() {
                        p += 1;
                    } else {
                        w += 1;
                        p = 1;
                    }
                }
                Err(e) if fails_request(&e) => return Err(e),
                Err(e) => {
                    warnings.push(format!("Bitbucket workspace {ws} skipped: {e}"));
                    last_err = Some(e);
                    w += 1;
                    p = 1;
                }
            }
        }
        // The listing reached its end and no workspace of the account ever answered: one error.
        // Earlier in the listing, failing workspaces only add warnings (the cursor tracks it).
        if w >= slugs.len()
            && !any_ok
            && let Some(e) = last_err
        {
            return Err(e);
        }
        Ok(RepoPage {
            forge: Forge::Bitbucket,
            repos,
            next_cursor: (w < slugs.len()).then(|| encode_cursor(w, p, any_ok)),
            warnings,
        })
    }

    async fn list_inbox(&self, q: InboxQuery) -> ForgeResult<InboxPage> {
        let p3 = self.client.with_priority(Priority::P3);
        let user = self.user(&p3).await?;
        let viewer_id = user
            .account_id
            .ok_or_else(|| ForgeError::Decode("no account_id".into()))?;
        let workspaces = self.workspace_slugs(&p3).await?;
        let cap = repo_cap(self.client.budget().remaining);
        let cycle = self.cycle.fetch_add(1, Ordering::Relaxed) + 1;
        let activity = self.activity.lock().unwrap().clone();
        let plan = plan_repos(&q.watched, &activity, self.client.clock().now(), cycle, cap);
        // People are polled in every workspace that holds a watched repo (decision 167).
        let mut people_workspaces: Vec<String> = Vec::new();
        for (ws, _) in &q.watched {
            if !people_workspaces.contains(ws) {
                people_workspaces.push(ws.clone());
            }
        }
        let people = PeopleCtx {
            people: q.people.clone(),
            workspaces: people_workspaces,
            state: self.people.clone(),
        };
        let fetched = inbox::fetch(
            &p3,
            &viewer_id,
            &workspaces,
            &plan.polled,
            &q.known_heads,
            &q.known_reviewed_heads,
            &q.known_review_reads,
            &people,
        )
        .await?;
        self.activity
            .lock()
            .unwrap()
            .extend(fetched.activity.iter().map(|(k, v)| (k.clone(), *v)));

        let mut warnings = fetched.warnings;
        // Only the budget cap is worth a warning; quiet repos waiting for their turn are normal.
        if cap < plan.candidates {
            warnings.push(format!(
                "Bitbucket: {} of {} repos per cycle",
                plan.polled.len(),
                q.watched.len()
            ));
        }
        // Repos left out or failed keep their previous rows.
        let mut failed_watched = plan.skipped;
        failed_watched.extend(fetched.failed_repos);
        Ok(InboxPage {
            prs: fetched.prs,
            truncated: vec![],
            budget: Some(self.client.budget()),
            warnings,
            failed_sections: fetched.failed_sections,
            failed_watched,
            kept_people: fetched.kept_people,
        })
    }

    async fn search_people(&self, workspace: &str, q: &str) -> ForgeResult<Vec<PersonCandidate>> {
        people::members(
            &self.client.with_priority(Priority::P1),
            &self.people,
            workspace,
            q,
        )
        .await
    }

    async fn resolve_person(&self, id_or_login: &str) -> ForgeResult<PersonCandidate> {
        people::resolve(&self.client.with_priority(Priority::P1), id_or_login).await
    }

    async fn get_pr(&self, pr: &PrRef) -> ForgeResult<PrDetail> {
        let viewer = self.viewer_info().await?;
        review::get_pr(&self.client, &self.caches, pr, &viewer, self.caps()).await
    }

    async fn list_files(&self, pr: &PrRef, _head_sha: &str) -> ForgeResult<Vec<FileDiff>> {
        review::list_files(&self.client, pr).await
    }

    async fn compare(
        &self,
        pr: &PrRef,
        from_sha: &str,
        to_sha: &str,
    ) -> ForgeResult<(Vec<FileDiff>, String)> {
        review::compare(&self.client, pr, from_sha, to_sha).await
    }

    /// Viewed state is local on Bitbucket (`caps.viewedFiles` false).
    async fn set_viewed(
        &self,
        _pr: &PrRef,
        _pr_node_id: &str,
        _path: &str,
        _viewed: bool,
    ) -> ForgeResult<ViewedState> {
        Err(ForgeError::Unsupported)
    }

    fn budget(&self) -> Option<RateBudget> {
        Some(self.client.budget())
    }

    async fn get_file(&self, pr: &PrRef, sha: &str, path: &str) -> ForgeResult<FileContent> {
        review::get_file(&self.client, pr, sha, path).await
    }

    async fn file_patch(
        &self,
        pr: &PrRef,
        head_sha: &str,
        base_sha: &str,
        path: &str,
    ) -> ForgeResult<FileDiff> {
        review::file_patch(&self.client, pr, head_sha, base_sha, path).await
    }

    async fn list_tasks(&self, pr: &PrRef) -> ForgeResult<Vec<Task>> {
        tasks::list_tasks(&self.client, pr).await
    }

    // ---- writes (M4 step 8) ----

    async fn post_comment(
        &self,
        pr: &PrRef,
        _pr_node_id: &str,
        _head_sha: &str,
        comment: NewComment,
    ) -> ForgeResult<PostedComment> {
        write::post_comment(&self.client, &self.file_flags(), pr, comment).await
    }

    async fn reply(&self, pr: &PrRef, thread_id: &str, body: &str) -> ForgeResult<PostedComment> {
        write::reply(&self.client, pr, thread_id, body).await
    }

    async fn set_thread_resolved(
        &self,
        pr: &PrRef,
        thread_id: &str,
        resolved: bool,
    ) -> ForgeResult<()> {
        write::set_thread_resolved(&self.client, pr, thread_id, resolved).await
    }

    async fn edit_comment(
        &self,
        pr: &PrRef,
        id: &str,
        _kind: CommentKind,
        body: &str,
    ) -> ForgeResult<()> {
        write::edit_comment(&self.client, pr, id, body).await
    }

    async fn delete_comment(&self, pr: &PrRef, id: &str, _kind: CommentKind) -> ForgeResult<()> {
        write::delete_comment(&self.client, pr, id).await
    }

    async fn set_verdict(&self, pr: &PrRef, verdict: ReviewVerdict, on: bool) -> ForgeResult<()> {
        write::set_verdict(&self.client, pr, verdict, on).await
    }

    async fn set_pr_state(&self, pr: &PrRef, _pr_node_id: &str, close: bool) -> ForgeResult<()> {
        write::set_pr_state(&self.client, pr, close).await
    }

    async fn merge_options(&self, pr: &PrRef) -> ForgeResult<MergeOptions> {
        let detail = self.get_pr(pr).await?;
        let raw = self
            .client
            .get_json(&format!(
                "{}?fields=close_source_branch,destination.branch.merge_strategies,destination.branch.default_merge_strategy",
                review::pr_path(pr)?
            ))
            .await?;
        let raw: WirePr =
            serde_json::from_value(raw).map_err(|e| ForgeError::Decode(e.to_string()))?;
        Ok(write::merge_options(&detail, &raw))
    }

    async fn merge(
        &self,
        pr: &PrRef,
        _pr_node_id: &str,
        req: MergeRequest,
    ) -> ForgeResult<MergeOutcome> {
        write::merge(&self.client, pr, &req, self.merge_poll).await
    }

    async fn create_task(
        &self,
        pr: &PrRef,
        body: &str,
        comment_id: Option<&str>,
    ) -> ForgeResult<Task> {
        tasks::create_task(&self.client, pr, body, comment_id).await
    }

    async fn set_task_state(&self, pr: &PrRef, id: &str, resolved: bool) -> ForgeResult<Task> {
        tasks::set_task_state(&self.client, pr, id, resolved).await
    }

    async fn edit_task(&self, pr: &PrRef, id: &str, body: &str) -> ForgeResult<Task> {
        tasks::edit_task(&self.client, pr, id, body).await
    }

    async fn delete_task(&self, pr: &PrRef, id: &str) -> ForgeResult<()> {
        tasks::delete_task(&self.client, pr, id).await
    }

    async fn head_sha(&self, pr: &PrRef) -> ForgeResult<String> {
        review::head_sha(&self.client, &self.caches, pr).await
    }

    async fn pr_outcome(&self, pr: &PrRef) -> ForgeResult<prr_forge::PrOutcome> {
        crate::followup::pr_outcome(&self.client, pr).await
    }

    async fn list_prs_created_since(
        &self,
        owner: &str,
        repo: &str,
        since: jiff::Timestamp,
        until: jiff::Timestamp,
    ) -> ForgeResult<Vec<prr_forge::RepoPrBrief>> {
        crate::followup::list_prs_created_since(&self.client, owner, repo, since, until).await
    }

    async fn changed_paths(
        &self,
        pr: &PrRef,
        from_sha: &str,
        to_sha: &str,
    ) -> ForgeResult<Vec<String>> {
        review::changed_paths(&self.client, &self.caches, pr, from_sha, to_sha).await
    }
}
