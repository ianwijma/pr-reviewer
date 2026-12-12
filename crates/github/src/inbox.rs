//! Inbox GraphQL: aliased searches, repo chunking, paging, raw node types.

use std::collections::HashMap;
use std::fmt::Write as _;

use jiff::Timestamp;
use prr_core::model::WatchedReason;
use prr_forge::{ForgeError, ForgeResult, WatchedPersonRef};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::client::GitHubClient;
use crate::mapping::SEARCH_PEOPLE_PREFIX;

pub const PAGE_SIZE: usize = 50;
/// GitHub returns at most this many search results.
pub const RESULT_CAP: usize = 1000;
/// Whole query must stay below this many characters.
pub const MAX_QUERY_CHARS: usize = 256;
const FRAGMENTS: &str = include_str!("queries/pr_summary.graphql");
const MAX_ROUNDS: usize = 25;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrNode {
    pub id: String,
    pub number: u32,
    pub url: String,
    pub title: String,
    pub state: String,
    pub is_draft: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub head_ref_oid: String,
    pub base_ref_oid: String,
    pub additions: u32,
    pub deletions: u32,
    pub changed_files: u32,
    #[serde(default)]
    pub total_comments_count: Option<u32>,
    #[serde(default)]
    pub review_decision: Option<String>,
    pub repository: RepoRef,
    #[serde(default)]
    pub author: Option<ActorNode>,
    #[serde(default)]
    pub labels: Option<Nodes<LabelNode>>,
    #[serde(default)]
    pub latest_reviews: Option<Nodes<ReviewNode>>,
    /// The viewer's newest review (`reviews(author: viewer, last: 1)`), reliable
    /// even when more than 10 people reviewed.
    #[serde(default)]
    pub my_reviews: Option<Nodes<ReviewNode>>,
    #[serde(default)]
    pub commits: Option<Nodes<CommitNode>>,
    #[serde(default)]
    pub author_association: Option<String>,
    /// The head branch lives in a fork (decision 203).
    #[serde(default)]
    pub is_cross_repository: Option<bool>,
    /// Changed files: the first 100 paths of the inbox query (decision 141).
    #[serde(default)]
    pub files: Option<FilesConnection>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilesConnection {
    #[serde(default)]
    pub total_count: u32,
    #[serde(default)]
    pub page_info: PageInfo,
    #[serde(default)]
    pub nodes: Vec<Option<PathNode>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PathNode {
    pub path: String,
    /// Added and removed lines of the file (lockfile lines, decision 147).
    #[serde(default)]
    pub additions: u32,
    #[serde(default)]
    pub deletions: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoRef {
    pub name_with_owner: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActorNode {
    pub login: String,
    #[serde(rename = "__typename", default)]
    pub typename: Option<String>,
    #[serde(default)]
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Nodes<T> {
    #[serde(default = "Vec::new")]
    pub nodes: Vec<Option<T>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LabelNode {
    pub name: String,
    pub color: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewNode {
    #[serde(default)]
    pub author: Option<LoginNode>,
    #[serde(default)]
    pub commit: Option<OidNode>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoginNode {
    pub login: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OidNode {
    pub oid: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitNode {
    pub commit: CommitInner,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitInner {
    #[serde(default)]
    pub status_check_rollup: Option<RollupNode>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RollupNode {
    pub state: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    #[serde(default)]
    pub has_next_page: bool,
    #[serde(default)]
    pub end_cursor: Option<String>,
}

/// Most paths stored per PR (decision 141): the first page plus two more.
pub const MAX_PATHS: usize = 300;
const MORE_PATHS_QUERY: &str = "query MorePaths($id: ID!, $after: String) {\n  rateLimit { cost remaining limit resetAt }\n  node(id: $id) { ... on PullRequest { files(first: 100, after: $after) { pageInfo { hasNextPage endCursor } nodes { path additions deletions } } } }\n}";

/// Page the changed files of PRs with more than 100 of them, up to [`MAX_PATHS`] paths.
/// Only PRs not in `skip` (their head is unchanged and the cached row has paths) are paged.
/// A failing page never fails the sync (F2): the pages read so far stay, the path list then
/// stays shorter than `changedFiles` and the risk skips the "No test changes" factor.
pub async fn page_more_paths(
    client: &GitHubClient,
    searches: &mut [SearchOutcome],
    skip: &(dyn Fn(&PrNode) -> bool + Sync),
) -> ForgeResult<()> {
    let mut more: std::collections::HashMap<String, Vec<PathNode>> = Default::default();
    for node in searches.iter().flat_map(|s| s.nodes.iter()) {
        let Some(files) = &node.files else { continue };
        if !files.page_info.has_next_page
            || files.total_count as usize <= files.nodes.len()
            || more.contains_key(&node.id)
            || skip(node)
        {
            continue;
        }
        let mut paths: Vec<PathNode> = Vec::new();
        let mut after = files.page_info.end_cursor.clone();
        let first = files.nodes.len();
        while first + paths.len() < MAX_PATHS {
            let Some(cursor) = after.take() else { break };
            let Ok(resp) = client
                .graphql(MORE_PATHS_QUERY, json!({ "id": node.id, "after": cursor }))
                .await
            else {
                break;
            };
            let Some(page) = resp
                .data
                .as_ref()
                .and_then(|d| d.pointer("/node/files"))
                .filter(|v| !v.is_null())
            else {
                break;
            };
            let Ok(page) = serde_json::from_value::<FilesConnection>(page.clone()) else {
                break;
            };
            paths.extend(page.nodes.into_iter().flatten());
            if page.page_info.has_next_page {
                after = page.page_info.end_cursor;
            }
        }
        more.insert(node.id.clone(), paths);
    }
    for node in searches.iter_mut().flat_map(|s| s.nodes.iter_mut()) {
        if let (Some(extra), Some(files)) = (more.get(&node.id), node.files.as_mut()) {
            files.nodes.extend(extra.iter().cloned().map(Some));
            files.nodes.truncate(MAX_PATHS);
            files.page_info.has_next_page = false;
        }
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchPage {
    #[serde(default)]
    issue_count: u64,
    #[serde(default)]
    page_info: PageInfo,
    #[serde(default)]
    nodes: Vec<Value>,
}

/// One aliased search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Search {
    pub alias: String,
    pub query: String,
}

#[derive(Debug, Clone)]
pub struct SearchOutcome {
    pub alias: String,
    pub issue_count: u64,
    pub nodes: Vec<PrNode>,
    /// The alias errored (null in a partial answer); `nodes` may be incomplete.
    pub failed: bool,
}

#[derive(Debug, Clone)]
pub struct InboxFetch {
    pub viewer_login: String,
    pub searches: Vec<SearchOutcome>,
    pub warnings: Vec<String>,
}

/// `is:pr is:open repo:a/b repo:c/d ...`, one string per chunk, each under
/// [`MAX_QUERY_CHARS`]. A single repo that cannot fit still gets its own chunk.
pub fn chunk_repo_queries(repos: &[(String, String)]) -> Vec<String> {
    const PREFIX: &str = "is:pr is:open";
    let mut out = Vec::new();
    let mut cur = String::from(PREFIX);
    for (owner, name) in repos {
        let term = format!(" repo:{owner}/{name}");
        if cur.len() > PREFIX.len() && cur.len() + term.len() >= MAX_QUERY_CHARS {
            out.push(std::mem::replace(&mut cur, String::from(PREFIX)));
        }
        cur.push_str(&term);
    }
    if cur.len() > PREFIX.len() {
        out.push(cur);
    }
    out
}

/// Search string for the open PRs of one person; archived repos are left out (decision 164).
pub fn people_query(login: &str) -> String {
    format!("is:pr is:open archived:false author:{login}")
}

/// One aliased search per watched person (one per login, however many groups hold them),
/// and the reasons each alias stands for (decision 164: one request with the other searches).
/// Logins that are not plain GitHub logins are skipped: they could change the search.
pub fn people_searches(
    people: &[WatchedPersonRef],
) -> (Vec<Search>, HashMap<String, Vec<WatchedReason>>) {
    let mut searches: Vec<Search> = Vec::new();
    let mut reasons: HashMap<String, Vec<WatchedReason>> = HashMap::new();
    let mut aliases: Vec<(String, String)> = Vec::new();
    for p in people {
        if !valid_login(&p.login) {
            continue;
        }
        let key = p.login.to_ascii_lowercase();
        let alias = match aliases.iter().find(|(k, _)| *k == key) {
            Some((_, a)) => a.clone(),
            None => {
                let alias = format!("{SEARCH_PEOPLE_PREFIX}{}", aliases.len());
                aliases.push((key, alias.clone()));
                searches.push(Search {
                    alias: alias.clone(),
                    query: people_query(&p.login),
                });
                alias
            }
        };
        let list = reasons.entry(alias).or_default();
        let r = p.reason();
        if !list.contains(&r) {
            list.push(r);
        }
    }
    (searches, reasons)
}

/// GitHub logins: letters, digits and single hyphens, at most 39 characters.
pub fn valid_login(login: &str) -> bool {
    !login.is_empty()
        && login.len() <= 39
        && login.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Build the inbox query for the given aliases. `paged` adds `$a<i>` cursors.
pub fn build_query(op: &str, aliases: &[String], paged: bool) -> String {
    let mut vars = String::from("$viewerLogin: String!");
    let mut body = String::new();
    for (i, alias) in aliases.iter().enumerate() {
        vars.push_str(", ");
        let _ = write!(vars, "$q{i}: String!");
        let after = if paged {
            let _ = write!(vars, ", $a{i}: String!");
            format!(", after: $a{i}")
        } else {
            String::new()
        };
        let _ = writeln!(
            body,
            "  {alias}: search(query: $q{i}, type: ISSUE, first: {PAGE_SIZE}{after}) {{ ...SearchPage }}"
        );
    }
    format!(
        "query {op}({vars}) {{\n  viewer {{ login }}\n  rateLimit {{ cost remaining limit resetAt }}\n{body}}}\n{FRAGMENTS}"
    )
}

fn parse_nodes(raw: Vec<Value>) -> ForgeResult<Vec<PrNode>> {
    let mut out = Vec::new();
    for v in raw {
        // `null` and `{}` appear for results that are not pull requests.
        if v.get("id").is_none() {
            continue;
        }
        out.push(serde_json::from_value(v).map_err(|e| ForgeError::Decode(e.to_string()))?);
    }
    Ok(out)
}

/// Run all searches in one request, then follow-up requests for searches that
/// have more pages, until done or [`RESULT_CAP`] nodes.
pub async fn fetch(
    client: &GitHubClient,
    viewer: &str,
    searches: &[Search],
) -> ForgeResult<InboxFetch> {
    let mut outcomes: Vec<SearchOutcome> = searches
        .iter()
        .map(|s| SearchOutcome {
            alias: s.alias.clone(),
            issue_count: 0,
            nodes: Vec::new(),
            failed: false,
        })
        .collect();
    let mut cursors: Vec<Option<String>> = vec![None; searches.len()];
    let mut pending: Vec<usize> = (0..searches.len()).collect();
    let mut viewer_login: Option<String> = None;
    let mut warnings: Vec<String> = Vec::new();

    for round in 0..MAX_ROUNDS {
        if pending.is_empty() {
            break;
        }
        let paged = round > 0;
        let aliases: Vec<String> = pending.iter().map(|&i| searches[i].alias.clone()).collect();
        let mut vars = Map::new();
        vars.insert("viewerLogin".to_owned(), json!(viewer));
        for (k, &i) in pending.iter().enumerate() {
            vars.insert(format!("q{k}"), json!(searches[i].query));
            if paged {
                vars.insert(format!("a{k}"), json!(cursors[i]));
            }
        }
        let op = if paged { "InboxMore" } else { "Inbox" };
        let resp = client
            .graphql(&build_query(op, &aliases, paged), Value::Object(vars))
            .await?;
        for w in resp.warnings() {
            if !warnings.contains(&w) {
                warnings.push(w);
            }
        }
        let data = resp.data.unwrap_or(Value::Null);
        if viewer_login.is_none() {
            viewer_login = data
                .pointer("/viewer/login")
                .and_then(Value::as_str)
                .map(str::to_owned);
        }
        let mut next = Vec::new();
        for &i in &pending {
            let Some(raw) = data.get(&searches[i].alias).filter(|v| !v.is_null()) else {
                // Errored alias: partial result, warning already kept. The
                // caller keeps the previous rows of failed aliases.
                outcomes[i].failed = true;
                continue;
            };
            let page: SearchPage = serde_json::from_value(raw.clone())
                .map_err(|e| ForgeError::Decode(e.to_string()))?;
            let out = &mut outcomes[i];
            out.issue_count = page.issue_count;
            out.nodes.extend(parse_nodes(page.nodes)?);
            if page.page_info.has_next_page
                && out.nodes.len() < RESULT_CAP
                && let Some(c) = page.page_info.end_cursor
            {
                cursors[i] = Some(c);
                next.push(i);
            }
        }
        pending = next;
    }

    Ok(InboxFetch {
        viewer_login: viewer_login
            .ok_or_else(|| ForgeError::Decode("inbox response has no viewer".into()))?,
        searches: outcomes,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_stay_under_limit_and_cover_all() {
        let repos: Vec<(String, String)> = (0..40)
            .map(|i| ("some-org".to_owned(), format!("repository-number-{i}")))
            .collect();
        let chunks = chunk_repo_queries(&repos);
        assert!(chunks.len() > 1);
        for c in &chunks {
            assert!(c.len() < MAX_QUERY_CHARS, "{} chars", c.len());
        }
        for (o, r) in &repos {
            assert_eq!(
                chunks
                    .iter()
                    .filter(|c| c.contains(&format!("repo:{o}/{r} "))
                        || c.ends_with(&format!("repo:{o}/{r}")))
                    .count(),
                1
            );
        }
        assert!(chunk_repo_queries(&[]).is_empty());
    }

    fn person(user: &str, login: &str, group: &str) -> WatchedPersonRef {
        WatchedPersonRef {
            user_id: user.into(),
            login: login.into(),
            group: group.into(),
            person: login.into(),
        }
    }

    #[test]
    fn people_get_one_alias_per_login_and_skip_archived_repos() {
        let people = [
            person("U1", "Octo-Cat", "A"),
            person("U2", "bob", "A"),
            // Same person in a second group: same alias, two reasons.
            person("U1", "octo-cat", "B"),
            // Not a login: left out.
            person("U3", "x author:evil", "A"),
        ];
        let (searches, reasons) = people_searches(&people);
        assert_eq!(searches.len(), 2);
        assert_eq!(searches[0].alias, "people0");
        assert_eq!(
            searches[0].query,
            "is:pr is:open archived:false author:Octo-Cat"
        );
        assert_eq!(searches[1].query, "is:pr is:open archived:false author:bob");
        assert_eq!(reasons["people0"].len(), 2);
        assert_eq!(reasons["people1"].len(), 1);
        // The alias must not look like a watched-repo search.
        assert!(!searches[0].alias.starts_with("watched"));
        assert!(people_searches(&[]).0.is_empty());
    }

    #[test]
    fn query_has_aliases_and_cursors() {
        let q = build_query("InboxMore", &["authored".into(), "watched0".into()], true);
        assert!(q.starts_with(
            "query InboxMore($viewerLogin: String!, $q0: String!, $a0: String!, $q1: String!, $a1: String!)"
        ));
        assert!(q.contains("watched0: search(query: $q1, type: ISSUE, first: 50, after: $a1)"));
        assert!(q.contains("rateLimit { cost remaining limit resetAt }"));
        assert!(q.contains("fragment PrSummary on PullRequest"));
    }
}
