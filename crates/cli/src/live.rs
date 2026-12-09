//! Live fine-grained token checks (spec A20, `docs/spikes/github-api.md` G3 items 1-6).
//!
//! Only runs with `PRR_LIVE_GITHUB_TOKEN`. Read-only: nothing is written to
//! any repository. The token is used for requests and never printed.

use prr_bitbucket::BitbucketClient;
use prr_forge::ForgeError;
use prr_github::GitHubClient;
use serde_json::{Value, json};

use crate::doctor::{Check, Level};

const MUTATIONS: [&str; 8] = [
    "resolveReviewThread",
    "markFileAsViewed",
    "unmarkFileAsViewed",
    "enqueuePullRequest",
    "markPullRequestReadyForReview",
    "convertPullRequestToDraft",
    "addPullRequestReview",
    "enablePullRequestAutoMerge",
];

const Q_SEARCH: &str = "query LiveSearch($q: String!) {\n  rateLimit { cost remaining limit resetAt }\n  viewer { login }\n  search(query: $q, type: ISSUE, first: 1) { issueCount }\n}";
const Q_SCHEMA: &str = "query LiveSchema {\n  __type(name: \"Mutation\") { fields { name } }\n}";
const Q_ROLLUP: &str = "query LiveRollup($o: String!, $n: String!) {\n  rateLimit { cost remaining limit resetAt }\n  repository(owner: $o, name: $n) {\n    isPrivate\n    pullRequests(first: 1, states: OPEN, orderBy: {field: UPDATED_AT, direction: DESC}) {\n      nodes { number commits(last: 1) { nodes { commit { oid statusCheckRollup { state contexts(first: 10) { totalCount nodes { __typename } } } } } } }\n    }\n  }\n}";
const Q_REQUIRED: &str = "query LiveRequired($o: String!, $n: String!, $pr: Int!) {\n  rateLimit { cost remaining limit resetAt }\n  repository(owner: $o, name: $n) {\n    autoMergeAllowed\n    mergeQueue { id }\n    pullRequest(number: $pr) { commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 10) { nodes { __typename ... on CheckRun { name isRequired(pullRequestNumber: $pr) } ... on StatusContext { context isRequired(pullRequestNumber: $pr) } } } } } } } }\n  }\n}";

fn fail(name: &str, e: &ForgeError) -> Check {
    Check::new(name, Level::Fail, e.to_string())
}

/// Read-only Bitbucket probes (spec 10, Live row). `repo` is `workspace/slug`. Only GETs;
/// the write checks of the spike's re-check list run by hand. The token is never printed.
pub async fn run_bitbucket(email: &str, token: &str, base: Option<&str>, repo: &str) -> Vec<Check> {
    let client = match BitbucketClient::new(base, email, token) {
        Ok(c) => c,
        Err(e) => return vec![fail("bb live: client", &e)],
    };
    let Some((ws, slug)) = repo
        .split_once('/')
        .filter(|(o, n)| !o.is_empty() && !n.is_empty() && !n.contains('/'))
    else {
        return vec![Check::new(
            "bb live: repo",
            Level::Fail,
            format!("PRR_LIVE_BITBUCKET_REPO must look like workspace/slug, got {repo:?}"),
        )];
    };
    let mut out = vec![Check::new(
        "bb live: target",
        Level::Info,
        format!("{repo} (read-only probes; credentials from PRR_LIVE_BITBUCKET_*)"),
    )];
    let str_at = |v: &Value, p: &str| v.pointer(p).and_then(Value::as_str).map(str::to_owned);
    let count = |v: &Value| {
        v.get("values")
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    };

    match client.get_user().await {
        Ok(u) => out.push(Check::new(
            "bb live 1: user",
            Level::Ok,
            format!(
                "{} ({})",
                u.display_name.as_deref().unwrap_or("?"),
                u.nickname.as_deref().unwrap_or("?")
            ),
        )),
        Err(e) => out.push(fail("bb live 1: user", &e)),
    }

    match client.get_json("/user/workspaces?pagelen=100").await {
        Ok(v) => out.push(Check::new(
            "bb live 2: workspaces",
            Level::Ok,
            format!("{} visible", count(&v)),
        )),
        Err(e) => out.push(fail("bb live 2: workspaces", &e)),
    }

    let base_path = format!("/repositories/{ws}/{slug}");
    match client.get_json(&base_path).await {
        Ok(v) => out.push(Check::new(
            "bb live 3: repo access",
            Level::Ok,
            format!(
                "visible, private={}, main branch {}",
                v.get("is_private")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                str_at(&v, "/mainbranch/name").unwrap_or_else(|| "?".into())
            ),
        )),
        Err(ForgeError::NotFound) => out.push(Check::new(
            "bb live 3: repo access",
            Level::Warn,
            "404: no access, or the repo does not exist",
        )),
        Err(e) => out.push(fail("bb live 3: repo access", &e)),
    }

    let pr_id = match client
        .get_json(&format!(
            "{base_path}/pullrequests?state=OPEN&sort=-updated_on&pagelen=1"
        ))
        .await
    {
        Ok(v) => {
            let id = v.pointer("/values/0/id").and_then(Value::as_u64);
            out.push(Check::new(
                "bb live 4: open PRs",
                if id.is_some() { Level::Ok } else { Level::Warn },
                id.map_or_else(
                    || "none open; open one and rerun".to_owned(),
                    |i| format!("newest is #{i}"),
                ),
            ));
            id
        }
        Err(e) => {
            out.push(fail("bb live 4: open PRs", &e));
            None
        }
    };

    if let Some(id) = pr_id {
        let pr = format!("{base_path}/pullrequests/{id}");
        for (name, suffix) in [
            ("bb live 5: diffstat", "/diffstat?pagelen=1"),
            ("bb live 6: comments", "/comments?pagelen=1"),
            ("bb live 7: tasks", "/tasks?pagelen=1"),
            ("bb live 8: statuses", "/statuses?pagelen=1"),
        ] {
            match client.get_json(&format!("{pr}{suffix}")).await {
                Ok(v) => out.push(Check::new(
                    name,
                    Level::Ok,
                    format!("answered, {} rows on the first page", count(&v)),
                )),
                Err(e) => out.push(fail(name, &e)),
            }
        }
    } else {
        out.push(Check::new(
            "bb live 5-8: PR reads",
            Level::Warn,
            "needs an open PR to probe",
        ));
    }

    let b = client.budget();
    out.push(Check::new(
        "bb live: budget",
        Level::Info,
        format!("{}/{} left (own count)", b.remaining, b.limit),
    ));
    out
}

pub async fn run(token: &str, base: Option<&str>, repo: &str) -> Vec<Check> {
    let mut out = Vec::new();
    let client = match GitHubClient::new(base, token) {
        Ok(c) => c,
        Err(e) => return vec![fail("live: client", &e)],
    };
    let Some((owner, name)) = repo
        .split_once('/')
        .filter(|(o, n)| !o.is_empty() && !n.is_empty())
    else {
        return vec![Check::new(
            "live: repo",
            Level::Fail,
            format!("PRR_LIVE_REPO must look like owner/name, got {repo:?}"),
        )];
    };
    out.push(Check::new(
        "live: target",
        Level::Info,
        format!("{repo} (read-only probes; token from PRR_LIVE_GITHUB_TOKEN)"),
    ));

    // 1. GraphQL search.
    match client
        .graphql(Q_SEARCH, json!({ "q": format!("is:pr repo:{repo}") }))
        .await
    {
        Ok(r) => {
            let count = r
                .data
                .as_ref()
                .and_then(|d| d.pointer("/search/issueCount"))
                .and_then(Value::as_u64);
            let login = r
                .data
                .as_ref()
                .and_then(|d| d.pointer("/viewer/login"))
                .and_then(Value::as_str);
            out.push(Check::new(
                "live 1: graphql search",
                Level::Ok,
                format!(
                    "{} PRs in {repo} visible; viewer {}",
                    count.map_or_else(|| "?".to_owned(), |c| c.to_string()),
                    login.unwrap_or("?")
                ),
            ));
        }
        Err(e) => out.push(fail("live 1: graphql search", &e)),
    }

    // 2. Mutations: only the schema is read; permission needs a write.
    match client.graphql(Q_SCHEMA, json!({})).await {
        Ok(r) => {
            let fields: Vec<&str> = r
                .data
                .as_ref()
                .and_then(|d| d.pointer("/__type/fields"))
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|f| f.get("name").and_then(Value::as_str))
                        .collect()
                })
                .unwrap_or_default();
            let missing: Vec<&str> = MUTATIONS
                .iter()
                .copied()
                .filter(|m| !fields.contains(m))
                .collect();
            if fields.is_empty() {
                out.push(Check::new(
                    "live 2: mutations",
                    Level::Warn,
                    "schema not readable; needs manual check",
                ));
            } else if missing.is_empty() {
                out.push(Check::new(
                    "live 2: mutations",
                    Level::Warn,
                    "in schema; token permission needs manual check (no writes are made)",
                ));
            } else {
                out.push(Check::new(
                    "live 2: mutations",
                    Level::Warn,
                    format!(
                        "not in schema: {}; permission needs manual check",
                        missing.join(", ")
                    ),
                ));
            }
        }
        Err(e) => out.push(Check::new(
            "live 2: mutations",
            Level::Warn,
            format!("needs manual check ({e})"),
        )),
    }

    // 3. statusCheckRollup, then REST check-runs on that commit.
    let mut pr_number: Option<u64> = None;
    match client
        .graphql(Q_ROLLUP, json!({ "o": owner, "n": name }))
        .await
    {
        Ok(r) => {
            let node = r
                .data
                .as_ref()
                .and_then(|d| d.pointer("/repository/pullRequests/nodes/0"))
                .cloned();
            match node {
                Some(n) => {
                    pr_number = n.get("number").and_then(Value::as_u64);
                    let commit = n.pointer("/commits/nodes/0/commit");
                    let state = commit
                        .and_then(|c| c.pointer("/statusCheckRollup/state"))
                        .and_then(Value::as_str)
                        .unwrap_or("none");
                    let total = commit
                        .and_then(|c| c.pointer("/statusCheckRollup/contexts/totalCount"))
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    out.push(Check::new(
                        "live 3: statusCheckRollup",
                        Level::Ok,
                        format!(
                            "PR #{} rollup {state}, {total} contexts",
                            pr_number.unwrap_or(0)
                        ),
                    ));
                    if let Some(sha) = commit.and_then(|c| c.get("oid")).and_then(Value::as_str) {
                        match client
                            .get_path(&format!(
                                "/repos/{repo}/commits/{sha}/check-runs?per_page=1"
                            ))
                            .await
                        {
                            Ok((v, _)) => out.push(Check::new(
                                "live 3: REST check-runs",
                                Level::Ok,
                                format!(
                                    "{} check runs",
                                    v.get("total_count").and_then(Value::as_u64).unwrap_or(0)
                                ),
                            )),
                            Err(e) => out.push(fail("live 3: REST check-runs", &e)),
                        }
                    }
                }
                None => out.push(Check::new(
                    "live 3: statusCheckRollup",
                    Level::Warn,
                    "no open PR in the repo to probe; open one and rerun",
                )),
            }
        }
        Err(e) => out.push(fail("live 3: statusCheckRollup", &e)),
    }

    // 4. isRequired, auto-merge and merge queue.
    match pr_number {
        Some(pr) => {
            match client
                .graphql(Q_REQUIRED, json!({ "o": owner, "n": name, "pr": pr }))
                .await
            {
                Ok(r) => {
                    let repo_v = r.data.as_ref().and_then(|d| d.get("repository"));
                    let auto = repo_v
                        .and_then(|v| v.get("autoMergeAllowed"))
                        .and_then(Value::as_bool);
                    let queue =
                        repo_v.is_some_and(|v| v.get("mergeQueue").is_some_and(|q| !q.is_null()));
                    let nodes = repo_v
                    .and_then(|v| v.pointer("/pullRequest/commits/nodes/0/commit/statusCheckRollup/contexts/nodes"))
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                    out.push(Check::new(
                        "live 4: isRequired",
                        if r.errors.is_empty() {
                            Level::Ok
                        } else {
                            Level::Warn
                        },
                        format!(
                            "queried on {nodes} contexts{}",
                            r.errors.first().map_or_else(String::new, |e| format!(
                                "; GitHub said: {}",
                                e.message
                            ))
                        ),
                    ));
                    out.push(Check::new(
                    "live 4: auto-merge, merge queue",
                    Level::Info,
                    format!(
                        "autoMergeAllowed={}, merge queue {}; enablePullRequestAutoMerge needs manual check",
                        auto.map_or_else(|| "?".to_owned(), |a| a.to_string()),
                        if queue { "on" } else { "off" }
                    ),
                ));
                }
                Err(e) => out.push(fail("live 4: isRequired", &e)),
            }
        }
        None => out.push(Check::new(
            "live 4: isRequired",
            Level::Warn,
            "needs an open PR to probe",
        )),
    }

    // 5. Pending-approval behaviour: what a repo read returns.
    match client.get_path(&format!("/repos/{repo}")).await {
        Ok((v, _)) => out.push(Check::new(
            "live 5: repo access",
            Level::Ok,
            format!(
                "visible, private={}",
                v.get("private").and_then(Value::as_bool).unwrap_or(false)
            ),
        )),
        Err(ForgeError::NotFound) => out.push(Check::new(
            "live 5: repo access",
            Level::Warn,
            "404: no access, or the token is pending approval (reads public repos only)",
        )),
        Err(ForgeError::Http { status, message }) => out.push(Check::new(
            "live 5: repo access",
            Level::Warn,
            format!("status {status}: {message}"),
        )),
        Err(e) => out.push(fail("live 5: repo access", &e)),
    }

    // 6. X-Accepted-GitHub-Permissions.
    match client
        .get_path(&format!("/repos/{repo}/pulls?per_page=1"))
        .await
    {
        Ok((_, meta)) => out.push(match meta.accepted_permissions {
            Some(p) => Check::new(
                "live 6: accepted-permissions",
                Level::Ok,
                format!("header present: {p}"),
            ),
            None => Check::new(
                "live 6: accepted-permissions",
                Level::Warn,
                "X-Accepted-GitHub-Permissions header absent",
            ),
        }),
        Err(e) => out.push(fail("live 6: accepted-permissions", &e)),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn bitbucket_probe_rejects_a_bad_repo_without_a_request() {
        let rows = run_bitbucket("me@x.com", "SECRET-TOKEN", None, "noslash").await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].level, Level::Fail);
        assert!(!crate::doctor::render(&rows).contains("SECRET-TOKEN"));
    }
}
