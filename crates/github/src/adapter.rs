//! `GitHubAdapter`: `ForgeAdapter` over the thin client.

use std::collections::HashMap;

use jiff::{SignedDuration, Timestamp};
use prr_core::model::{Forge, RateBudget, RepoGroup, RepoOption, TokenKind, TokenTestResult};
use prr_forge::{Caps, ForgeAdapter, ForgeError, ForgeResult, InboxPage, InboxQuery, Viewer};
use serde_json::{Value, json};

use crate::client::GitHubClient;
use crate::inbox::{self, RESULT_CAP, Search, chunk_repo_queries};
use crate::mapping::{
    SEARCH_AUTHORED, SEARCH_REVIEW_REQUESTED, SEARCH_REVIEWED_BY, SEARCH_WATCHED_PREFIX, map_inbox,
    search_name,
};

const HOST: &str = "github.com";
const MAX_REPO_PAGES: usize = 50;
const OPTIONAL_CONTENTS_WRITE: &str = "Contents: write (for merging)";
const REQUIRED_CLASSIC_SCOPE: &str = "repo";

const PROBE_QUERY: &str = "query Probe {\n  viewer { login }\n  rateLimit { cost remaining limit resetAt }\n  search(query: \"is:pr involves:@me\", type: ISSUE, first: 1) { issueCount }\n}";

#[derive(Debug, Clone)]
pub struct GitHubAdapter {
    client: GitHubClient,
}

impl GitHubAdapter {
    pub fn new(client: GitHubClient) -> Self {
        Self { client }
    }

    pub fn client(&self) -> &GitHubClient {
        &self.client
    }

    /// Repos of the viewer's PRs and review requests from the last 30 days.
    async fn suggested_repos(&self) -> ForgeResult<Vec<String>> {
        let since = self
            .client
            .clock()
            .now()
            .checked_sub(SignedDuration::from_hours(30 * 24))
            .unwrap_or(Timestamp::UNIX_EPOCH)
            .strftime("%Y-%m-%d")
            .to_string();
        let query = "query Suggested($q: String!) {\n  rateLimit { cost remaining limit resetAt }\n  search(query: $q, type: ISSUE, first: 100) { nodes { ... on PullRequest { repository { nameWithOwner } } } }\n}";
        let resp = self
            .client
            .graphql(
                query,
                json!({ "q": format!("is:pr involves:@me updated:>{since}") }),
            )
            .await?;
        let mut out = Vec::new();
        if let Some(nodes) = resp
            .data
            .as_ref()
            .and_then(|d| d.pointer("/search/nodes"))
            .and_then(Value::as_array)
        {
            for n in nodes {
                if let Some(name) = n
                    .pointer("/repository/nameWithOwner")
                    .and_then(Value::as_str)
                    && !out.iter().any(|o| o == name)
                {
                    out.push(name.to_owned());
                }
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
            reactions: true,
            tasks: true,
            reopen: true,
            file_comments: true,
            cross_repo_search: true,
            auto_merge: true,
            update_branch: true,
        }
    }

    async fn viewer(&self) -> ForgeResult<Viewer> {
        Ok(self.client.get_user().await?.0)
    }

    async fn test_token(&self) -> ForgeResult<TokenTestResult> {
        let (viewer, meta) = self.client.get_user().await?;
        let mut warnings = Vec::new();
        let optional_scopes = vec![OPTIONAL_CONTENTS_WRITE.to_owned()];
        match meta.oauth_scopes {
            Some(scopes) => {
                let missing = if scopes.iter().any(|s| s == REQUIRED_CLASSIC_SCOPE) {
                    vec![]
                } else {
                    vec![REQUIRED_CLASSIC_SCOPE.to_owned()]
                };
                Ok(TokenTestResult {
                    login: viewer.login,
                    token_kind: TokenKind::Classic,
                    scopes_found: scopes,
                    missing_scopes: missing,
                    optional_scopes,
                    warnings,
                })
            }
            None => {
                let fine = self.client.token_is_fine_grained();
                if !fine {
                    warnings.push("No scopes header; treating the token as classic".to_owned());
                } else {
                    warnings.push(
                        "Fine-grained token: scopes not listable; access checked by probe"
                            .to_owned(),
                    );
                    match self.client.graphql(PROBE_QUERY, json!({})).await {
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
                    optional_scopes,
                    warnings,
                })
            }
        }
    }

    async fn list_repos(&self) -> ForgeResult<Vec<RepoGroup>> {
        let mut url = format!(
            "{}/user/repos?per_page=100&sort=pushed",
            self.client.base_url()
        );
        let mut all: Vec<(String, String, bool)> = Vec::new();
        for _ in 0..MAX_REPO_PAGES {
            let (v, meta) = self.client.get_json(&url).await?;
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
                Some(next) if self.client.is_own_url(&next) => url = next,
                _ => break,
            }
        }
        // A failed suggestion search must not hide the repo list.
        let suggested = match self.suggested_repos().await {
            Ok(s) => s,
            Err(ForgeError::Http { .. } | ForgeError::Decode(_) | ForgeError::NotFound) => vec![],
            Err(e) => return Err(e),
        };
        let mut groups: Vec<RepoGroup> = Vec::new();
        let mut pos: HashMap<String, usize> = HashMap::new();
        for (owner, name, private) in all {
            let is_suggested = suggested.iter().any(|s| *s == format!("{owner}/{name}"));
            let i = *pos.entry(owner.clone()).or_insert_with(|| {
                groups.push(RepoGroup {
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
        let fetched = inbox::fetch(&self.client, &searches).await?;
        let prs = map_inbox(&fetched.viewer_login, HOST, &fetched.searches)?;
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
        })
    }

    fn budget(&self) -> Option<RateBudget> {
        self.client.budget()
    }
}
