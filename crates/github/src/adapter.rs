//! `GitHubAdapter`: `ForgeAdapter` over the thin client.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jiff::{SignedDuration, Timestamp};
use prr_core::model::{
    CommentKind, FileDiff, Forge, PersonCandidate, PrDetail, PrRef, RateBudget, RepoGroup,
    RepoOption, RepoPage, Section, TokenKind, TokenTestResult, ViewedState,
};
use prr_forge::{
    Caps, FileContent, ForgeAdapter, ForgeError, ForgeResult, InboxPage, InboxQuery, MergeOptions,
    MergeOutcome, MergeRequest, NewComment, PostedComment, SubmitOutcome, SubmitReviewInput,
    Viewer,
};
use serde_json::{Value, json};

use crate::client::GitHubClient;
use crate::inbox::{self, RESULT_CAP, Search, chunk_repo_queries};
use crate::mapping::{
    SEARCH_AUTHORED, SEARCH_PEOPLE_PREFIX, SEARCH_REVIEW_REQUESTED, SEARCH_REVIEWED_BY,
    SEARCH_WATCHED_PREFIX, map_inbox_with_people, node_pr_key, search_name,
};
use crate::{followup, review, write};

const HOST: &str = "github.com";
const MAX_REPO_PAGES: usize = 50;
const REQUIRED_CLASSIC_SCOPE: &str = "repo";
/// Repos per picker page, and GitHub pages one search request reads at most.
const PAGE_LEN: usize = 50;
const MAX_SEARCH_PAGES: usize = 10;

/// Current cursor format version; any other (or missing) `v` is a bad cursor.
const CURSOR_VERSION: u64 = 1;

/// Cursor: base64url of `{"v": 1, "p": next GitHub page, "x": lowercased "owner/name" of the
/// suggested repos the first page showed}`. The listing itself carries what later pages leave
/// out, so pages loaded by other requests cannot change it.
fn encode_cursor(page: u32, suggested: &[String]) -> String {
    URL_SAFE_NO_PAD.encode(json!({ "v": CURSOR_VERSION, "p": page, "x": suggested }).to_string())
}

fn decode_cursor(c: &str) -> ForgeResult<(u32, Vec<String>)> {
    let bad = || ForgeError::Http {
        status: 400,
        message: "bad cursor".to_owned(),
    };
    let bytes = URL_SAFE_NO_PAD.decode(c).map_err(|_| bad())?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| bad())?;
    if v["v"].as_u64() != Some(CURSOR_VERSION) {
        return Err(bad());
    }
    let page = v["p"]
        .as_u64()
        .and_then(|p| u32::try_from(p).ok())
        .filter(|p| *p >= 1)
        .ok_or_else(bad)?;
    let suggested = v["x"]
        .as_array()
        .ok_or_else(bad)?
        .iter()
        .map(|s| s.as_str().map(str::to_owned).ok_or_else(bad))
        .collect::<ForgeResult<Vec<String>>>()?;
    Ok((page, suggested))
}

/// Classic scopes the app uses (decision 211): `repo`, `workflow`, `read:org`. A broader scope
/// that GitHub documents as including a required one counts as having it.
fn missing_classic_scopes(found: &[String]) -> Vec<String> {
    let has = |wanted: &[&str]| found.iter().any(|s| wanted.contains(&s.as_str()));
    let mut missing = Vec::new();
    if !has(&["repo"]) {
        missing.push("repo".to_owned());
    }
    if !has(&["workflow"]) {
        missing.push("workflow".to_owned());
    }
    if !has(&["read:org", "write:org", "admin:org"]) {
        missing.push("read:org".to_owned());
    }
    missing
}

const PROBE_QUERY: &str = "query Probe {\n  viewer { login }\n  rateLimit { cost remaining limit resetAt }\n  search(query: \"is:pr involves:@me\", type: ISSUE, first: 1) { issueCount }\n}";

const VIEWER_QUERY: &str =
    "query ViewerLogin {\n  viewer { login }\n  rateLimit { cost remaining limit resetAt }\n}";

const USER_QUERY: &str = "query PersonByLogin($login: String!) {\n  rateLimit { cost remaining limit resetAt }\n  user(login: $login) { id login name avatarUrl }\n}";

#[derive(Debug, Clone)]
pub struct GitHubAdapter {
    client: GitHubClient,
    /// Viewer login, needed as a variable of the inbox query.
    login: Arc<Mutex<Option<String>>>,
}

impl GitHubAdapter {
    pub fn new(client: GitHubClient) -> Self {
        Self {
            client,
            login: Arc::default(),
        }
    }

    pub fn client(&self) -> &GitHubClient {
        &self.client
    }

    async fn viewer_login(&self) -> ForgeResult<String> {
        if let Some(l) = self.login.lock().unwrap().clone() {
            return Ok(l);
        }
        let resp = self.client.graphql(VIEWER_QUERY, json!({})).await?;
        let login = resp
            .data
            .as_ref()
            .and_then(|d| d.pointer("/viewer/login"))
            .and_then(Value::as_str)
            .ok_or_else(|| ForgeError::Decode("no viewer login".into()))?
            .to_owned();
        *self.login.lock().unwrap() = Some(login.clone());
        Ok(login)
    }

    /// A failed suggestion search never fails a listing: log it and go on without suggestions.
    async fn suggested_or_none(&self, client: &GitHubClient) -> Vec<RepoOption> {
        match self.suggested_repos(client).await {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(error = %e, "github repo suggestions skipped");
                vec![]
            }
        }
    }

    /// Repos of the viewer's PRs and review requests from the last 30 days, read from the
    /// search itself (no REST call per repo). `involves:@me` also finds repos the viewer only
    /// reads, so a repo is kept only when the viewer owns it or holds ADMIN, MAINTAIN, WRITE or
    /// TRIAGE: an approximation of membership in `/user/repos`.
    async fn suggested_repos(&self, client: &GitHubClient) -> ForgeResult<Vec<RepoOption>> {
        let since = client
            .clock()
            .now()
            .checked_sub(SignedDuration::from_hours(30 * 24))
            .unwrap_or(Timestamp::UNIX_EPOCH)
            .strftime("%Y-%m-%d")
            .to_string();
        let query = "query Suggested($q: String!) {\n  rateLimit { cost remaining limit resetAt }\n  viewer { login }\n  search(query: $q, type: ISSUE, first: 100) { nodes { ... on PullRequest { repository { nameWithOwner isPrivate viewerPermission owner { login } } } } }\n}";
        let resp = client
            .graphql(
                query,
                json!({ "q": format!("is:pr involves:@me updated:>{since}") }),
            )
            .await?;
        let viewer = resp
            .data
            .as_ref()
            .and_then(|d| d.pointer("/viewer/login"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let mut out: Vec<RepoOption> = Vec::new();
        if let Some(nodes) = resp
            .data
            .as_ref()
            .and_then(|d| d.pointer("/search/nodes"))
            .and_then(Value::as_array)
        {
            for n in nodes {
                let Some(repo) = n.get("repository") else {
                    continue;
                };
                let Some((owner, name)) = repo
                    .get("nameWithOwner")
                    .and_then(Value::as_str)
                    .and_then(|f| f.split_once('/'))
                else {
                    continue;
                };
                let owns = viewer
                    .as_deref()
                    .zip(repo.pointer("/owner/login").and_then(Value::as_str))
                    .is_some_and(|(v, o)| v.eq_ignore_ascii_case(o));
                let writes = matches!(
                    repo.get("viewerPermission").and_then(Value::as_str),
                    Some("ADMIN" | "MAINTAIN" | "WRITE" | "TRIAGE")
                );
                if !(owns || writes)
                    || out.iter().any(|o| {
                        o.owner.eq_ignore_ascii_case(owner) && o.name.eq_ignore_ascii_case(name)
                    })
                {
                    continue;
                }
                out.push(RepoOption {
                    owner: owner.to_owned(),
                    name: name.to_owned(),
                    private: repo
                        .get("isPrivate")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                    suggested: true,
                });
            }
        }
        Ok(out)
    }
}

#[async_trait::async_trait]
impl ForgeAdapter for GitHubAdapter {
    fn forge(&self) -> Forge {
        Forge::Github
    }

    fn caps(&self) -> Caps {
        Caps {
            viewed_files: true,
            pending_review: true,
            suggestions: true,
            labels: true,
            reactions: false,
            tasks: false,
            reopen: true,
            file_comments: true,
            cross_repo_search: true,
            auto_merge: false,
            update_branch: false,
            // Decision 90: no replies on PR-level comments.
            pr_comment_replies: false,
            merge_queue: true,
            atomic_review: true,
        }
    }

    async fn viewer(&self) -> ForgeResult<Viewer> {
        Ok(self.client.get_user().await?.0)
    }

    async fn test_token(&self) -> ForgeResult<TokenTestResult> {
        // Interactive: a rate limit must answer at once, not sleep.
        let client = self.client.no_wait();
        let (viewer, meta) = client.get_user().await?;
        let mut warnings = Vec::new();
        match meta.oauth_scopes {
            Some(scopes) => {
                let missing = missing_classic_scopes(&scopes);
                Ok(TokenTestResult {
                    login: viewer.login,
                    token_kind: TokenKind::Classic,
                    scopes_found: scopes,
                    missing_scopes: missing,
                    warnings,
                    display_name: None,
                    workspaces: vec![],
                })
            }
            None => {
                let fine = client.token_is_fine_grained();
                if !fine {
                    warnings.push("No scopes header; treating the token as classic".to_owned());
                } else {
                    warnings.push(
                        "Fine-grained token: scopes not listable; access checked by probe"
                            .to_owned(),
                    );
                    match client.graphql(PROBE_QUERY, json!({})).await {
                        Ok(r) => warnings.extend(r.warnings()),
                        Err(
                            e @ (ForgeError::Http { .. }
                            | ForgeError::NotFound
                            | ForgeError::Decode(_)),
                        ) => {
                            warnings.push(format!("Access probe failed: {e}"));
                        }
                        Err(e) => return Err(e),
                    }
                }
                Ok(TokenTestResult {
                    login: viewer.login,
                    token_kind: if fine {
                        TokenKind::FineGrained
                    } else {
                        TokenKind::Classic
                    },
                    scopes_found: vec![],
                    missing_scopes: if fine {
                        vec![]
                    } else {
                        vec![REQUIRED_CLASSIC_SCOPE.to_owned()]
                    },
                    warnings,
                    display_name: None,
                    workspaces: vec![],
                })
            }
        }
    }

    async fn list_repos(&self) -> ForgeResult<Vec<RepoGroup>> {
        let client = self.client.no_wait();
        let mut url = format!("{}/user/repos?per_page=100&sort=pushed", client.base_url());
        let mut all: Vec<(String, String, bool)> = Vec::new();
        for _ in 0..MAX_REPO_PAGES {
            let (v, meta) = client.get_json(&url).await?;
            let items = v
                .as_array()
                .ok_or_else(|| ForgeError::Decode("repos: expected array".into()))?;
            for r in items {
                let owner = r.pointer("/owner/login").and_then(Value::as_str);
                let name = r.get("name").and_then(Value::as_str);
                if let (Some(owner), Some(name)) = (owner, name) {
                    let private = r.get("private").and_then(Value::as_bool).unwrap_or(false);
                    all.push((owner.to_owned(), name.to_owned(), private));
                }
            }
            match meta.link_next {
                Some(next) if client.is_own_url(&next) => url = next,
                _ => break,
            }
        }
        // A failed suggestion search must not hide the repo list.
        let suggested: Vec<String> = self
            .suggested_or_none(&client)
            .await
            .into_iter()
            .map(|r| format!("{}/{}", r.owner, r.name))
            .collect();
        let mut groups: Vec<RepoGroup> = Vec::new();
        let mut pos: HashMap<String, usize> = HashMap::new();
        for (owner, name, private) in all {
            let is_suggested = suggested.iter().any(|s| *s == format!("{owner}/{name}"));
            let i = *pos.entry(owner.clone()).or_insert_with(|| {
                groups.push(RepoGroup {
                    forge: Forge::Github,
                    owner: owner.clone(),
                    repos: vec![],
                });
                groups.len() - 1
            });
            groups[i].repos.push(RepoOption {
                owner,
                name,
                private,
                suggested: is_suggested,
            });
        }
        for g in &mut groups {
            g.repos.sort_by_key(|r| !r.suggested);
        }
        groups.sort_by_key(|g| !g.repos.iter().any(|r| r.suggested));
        Ok(groups)
    }

    /// One `GET /user/repos?per_page=50&sort=full_name&direction=asc&page=n`. With a query: walk pages from
    /// the cursor, keep matches of `owner/name`, stop at 50 matches or after 10 GitHub pages
    /// (GitHub has no name search over the repos a token can reach).
    async fn list_repos_page(
        &self,
        cursor: Option<&str>,
        query: Option<&str>,
    ) -> ForgeResult<RepoPage> {
        let client = self.client.no_wait();
        let (mut page_no, mut shown_suggested) = match cursor {
            None => (1, Vec::new()),
            Some(c) => decode_cursor(c)?,
        };
        let needle = query
            .map(|q| q.trim().to_lowercase())
            .filter(|q| !q.is_empty());
        let first_plain = cursor.is_none() && needle.is_none();
        let mut repos: Vec<RepoOption> = Vec::new();
        let mut next_page = None;
        let mut fetched = 0;
        loop {
            // Stable sort: a repo pushed between two page calls is neither skipped nor repeated.
            let url = format!(
                "{}/user/repos?per_page={PAGE_LEN}&sort=full_name&direction=asc&page={page_no}",
                client.base_url()
            );
            let (v, meta) = client.get_json(&url).await?;
            fetched += 1;
            let items = v
                .as_array()
                .ok_or_else(|| ForgeError::Decode("repos: expected array".into()))?;
            for r in items {
                let owner = r.pointer("/owner/login").and_then(Value::as_str);
                let name = r.get("name").and_then(Value::as_str);
                if let (Some(owner), Some(name)) = (owner, name) {
                    if let Some(n) = &needle
                        && !format!("{owner}/{name}").to_lowercase().contains(n)
                    {
                        continue;
                    }
                    repos.push(RepoOption {
                        owner: owner.to_owned(),
                        name: name.to_owned(),
                        private: r.get("private").and_then(Value::as_bool).unwrap_or(false),
                        suggested: false,
                    });
                }
            }
            let has_next = meta.link_next.is_some();
            if has_next {
                page_no += 1;
                next_page = Some(page_no);
            }
            let done = needle.is_none() || repos.len() >= PAGE_LEN || fetched >= MAX_SEARCH_PAGES;
            if !has_next || done {
                if !has_next {
                    next_page = None;
                }
                break;
            }
        }
        // Suggestions run once, on the first plain page (no cursor, no query); a failed search
        // never hides the repo list. Later pages and searches do not flag anything, and later
        // pages leave the suggested repos out: the first page already showed them.
        if first_plain {
            let suggested = self.suggested_or_none(&client).await;
            let same = |a: &RepoOption, b: &RepoOption| {
                a.owner.eq_ignore_ascii_case(&b.owner) && a.name.eq_ignore_ascii_case(&b.name)
            };
            for r in &mut repos {
                r.suggested = suggested.iter().any(|s| same(s, r));
            }
            // Suggested repos all sit on this page, whatever `/user/repos` page they live on.
            for s in suggested {
                if !repos.iter().any(|r| same(r, &s)) {
                    repos.push(s);
                }
            }
            repos.sort_by_key(|r| !r.suggested);
            shown_suggested = repos
                .iter()
                .filter(|r| r.suggested)
                .map(|r| format!("{}/{}", r.owner, r.name).to_lowercase())
                .collect();
        } else if needle.is_none() {
            repos.retain(|r| {
                !shown_suggested.contains(&format!("{}/{}", r.owner, r.name).to_lowercase())
            });
        }
        Ok(RepoPage {
            forge: Forge::Github,
            repos,
            next_cursor: next_page.map(|p| encode_cursor(p, &shown_suggested)),
            warnings: vec![],
        })
    }

    async fn list_inbox(&self, q: InboxQuery) -> ForgeResult<InboxPage> {
        let mut searches = vec![
            Search {
                alias: SEARCH_REVIEW_REQUESTED.into(),
                query: "is:pr is:open review-requested:@me".into(),
            },
            Search {
                alias: SEARCH_AUTHORED.into(),
                query: "is:pr is:open author:@me".into(),
            },
            Search {
                alias: SEARCH_REVIEWED_BY.into(),
                query: "is:pr is:open reviewed-by:@me".into(),
            },
        ];
        for (i, query) in chunk_repo_queries(&q.watched).into_iter().enumerate() {
            searches.push(Search {
                alias: format!("{SEARCH_WATCHED_PREFIX}{i}"),
                query,
            });
        }
        let (people_searches, people_reasons) = inbox::people_searches(&q.people);
        searches.extend(people_searches);
        let login = match q.viewer_login.clone() {
            Some(l) => l,
            None => self.viewer_login().await?,
        };
        let mut fetched = inbox::fetch(&self.client, &login, &searches).await?;
        // More than 100 changed files: page the rest, only for heads not cached with paths.
        let host = HOST;
        inbox::page_more_paths(&self.client, &mut fetched.searches, &|node| {
            let key = node_pr_key(node, host);
            q.known_heads.get(&key) == Some(&node.head_ref_oid)
        })
        .await?;
        let prs = map_inbox_with_people(
            &fetched.viewer_login,
            HOST,
            &fetched.searches,
            &people_reasons,
        )?;
        let mut failed_sections: Vec<Section> = Vec::new();
        let mut failed_watched: Vec<(String, String)> = Vec::new();
        for s in fetched.searches.iter().filter(|s| s.failed) {
            // Every alias is named here; an unknown one is a bug, not "watched".
            let section = match search_name(&s.alias) {
                SEARCH_REVIEW_REQUESTED => Section::ReviewRequested,
                SEARCH_AUTHORED => Section::Mine,
                SEARCH_REVIEWED_BY => Section::ChangesSinceReview,
                SEARCH_WATCHED_PREFIX => Section::Watched,
                SEARCH_PEOPLE_PREFIX => {
                    // One person's search (e.g. a renamed or deleted login) only skips that
                    // person; the People section as a whole still syncs.
                    fetched.warnings.push(format!(
                        "Search {} failed; person skipped this round",
                        s.alias
                    ));
                    continue;
                }
                other => {
                    tracing::warn!(alias = other, "failed search with an unknown alias");
                    continue;
                }
            };
            if !failed_sections.contains(&section) {
                failed_sections.push(section);
            }
            if let Some(search) = searches.iter().find(|x| x.alias == s.alias)
                && section == Section::Watched
            {
                for term in search.query.split(' ') {
                    if let Some((o, r)) = term.strip_prefix("repo:").and_then(|t| t.split_once('/'))
                    {
                        failed_watched.push((o.to_owned(), r.to_owned()));
                    }
                }
            }
            fetched.warnings.push(format!(
                "Search {} failed; keeping its last synced results",
                search_name(&s.alias)
            ));
        }
        let mut truncated: Vec<String> = Vec::new();
        for s in &fetched.searches {
            let name = search_name(&s.alias).to_owned();
            if s.issue_count > RESULT_CAP as u64 && !truncated.contains(&name) {
                truncated.push(name);
            }
        }
        Ok(InboxPage {
            prs,
            truncated,
            budget: self.client.budget(),
            warnings: fetched.warnings,
            failed_sections,
            failed_watched,
            kept_people: Vec::new(),
        })
    }

    /// Add check for a typed login: `user(login:)`. An unknown login is `NotFound`.
    async fn resolve_person(&self, id_or_login: &str) -> ForgeResult<PersonCandidate> {
        let login = id_or_login.trim().trim_start_matches('@');
        if !inbox::valid_login(login) {
            return Err(ForgeError::NotFound);
        }
        let resp = self
            .client
            .graphql(USER_QUERY, json!({ "login": login }))
            .await?;
        let user = resp
            .data
            .as_ref()
            .and_then(|d| d.get("user"))
            .filter(|u| !u.is_null())
            .ok_or(ForgeError::NotFound)?;
        let text = |k: &str| {
            user.get(k)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        Ok(PersonCandidate {
            user_id: text("id").ok_or_else(|| ForgeError::Decode("user without id".into()))?,
            login: text("login").unwrap_or_else(|| login.to_owned()),
            display_name: text("name"),
            avatar_url: text("avatarUrl"),
        })
    }

    async fn get_pr(&self, pr: &PrRef) -> ForgeResult<PrDetail> {
        let login = self.viewer_login().await?;
        // Interactive: a rate limit answers at once, not after a sleep.
        let mut detail = review::get_pr(&self.client.no_wait(), pr, &login).await?;
        detail.caps = self.caps();
        Ok(detail)
    }

    async fn list_files(&self, pr: &PrRef, _head_sha: &str) -> ForgeResult<Vec<FileDiff>> {
        // GitHub lists the files of the current head; the sha is the caller's cache key.
        review::list_files(&self.client.no_wait(), pr).await
    }

    async fn compare(
        &self,
        pr: &PrRef,
        from_sha: &str,
        to_sha: &str,
    ) -> ForgeResult<(Vec<FileDiff>, String)> {
        review::compare(&self.client.no_wait(), pr, from_sha, to_sha).await
    }

    async fn set_viewed(
        &self,
        _pr: &PrRef,
        pr_node_id: &str,
        path: &str,
        viewed: bool,
    ) -> ForgeResult<ViewedState> {
        review::set_viewed(&self.client.no_wait(), pr_node_id, path, viewed).await
    }

    fn budget(&self) -> Option<RateBudget> {
        self.client.budget()
    }

    async fn post_comment(
        &self,
        pr: &PrRef,
        pr_node_id: &str,
        head_sha: &str,
        comment: NewComment,
    ) -> ForgeResult<PostedComment> {
        write::post_comment(&self.client, pr, pr_node_id, head_sha, comment).await
    }

    async fn reply(&self, _pr: &PrRef, thread_id: &str, body: &str) -> ForgeResult<PostedComment> {
        write::reply(&self.client, thread_id, body).await
    }

    async fn set_thread_resolved(
        &self,
        _pr: &PrRef,
        thread_id: &str,
        resolved: bool,
    ) -> ForgeResult<()> {
        write::set_thread_resolved(&self.client, thread_id, resolved).await
    }

    async fn edit_comment(
        &self,
        _pr: &PrRef,
        id: &str,
        kind: CommentKind,
        body: &str,
    ) -> ForgeResult<()> {
        write::edit_comment(&self.client, id, kind, body).await
    }

    async fn delete_comment(&self, _pr: &PrRef, id: &str, kind: CommentKind) -> ForgeResult<()> {
        write::delete_comment(&self.client, id, kind).await
    }

    async fn submit_review(
        &self,
        pr: &PrRef,
        pr_node_id: &str,
        input: SubmitReviewInput,
    ) -> ForgeResult<SubmitOutcome> {
        write::submit_review(&self.client, pr, pr_node_id, input).await
    }

    async fn merge_options(&self, pr: &PrRef) -> ForgeResult<MergeOptions> {
        write::merge_options(&self.client.no_wait(), pr).await
    }

    async fn merge(
        &self,
        _pr: &PrRef,
        pr_node_id: &str,
        req: MergeRequest,
    ) -> ForgeResult<MergeOutcome> {
        write::merge(&self.client, pr_node_id, req).await
    }

    async fn dismiss_review(&self, review_id: &str, message: &str) -> ForgeResult<()> {
        write::dismiss_review(&self.client, review_id, message).await
    }

    async fn set_pr_state(&self, _pr: &PrRef, pr_node_id: &str, close: bool) -> ForgeResult<()> {
        write::set_pr_state(&self.client, pr_node_id, close).await
    }

    async fn get_file(&self, pr: &PrRef, sha: &str, path: &str) -> ForgeResult<FileContent> {
        write::get_file(&self.client.no_wait(), pr, sha, path).await
    }

    async fn pr_outcome(&self, pr: &PrRef) -> ForgeResult<prr_forge::PrOutcome> {
        followup::pr_outcome(&self.client, pr).await
    }

    async fn list_prs_created_since(
        &self,
        owner: &str,
        repo: &str,
        since: jiff::Timestamp,
        until: jiff::Timestamp,
    ) -> ForgeResult<Vec<prr_forge::RepoPrBrief>> {
        followup::list_prs_created_since(&self.client, owner, repo, since, until).await
    }
}
