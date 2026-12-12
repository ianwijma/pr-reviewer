//! Large inputs, generated in code (M10 hardening, WP3). No committed blobs.
//!
//! - An inbox of [`INBOX_PRS`] PRs over [`INBOX_REPOS`] repos, answered by the fake GitHub's `Inbox` and
//!   `InboxMore` queries. Opt in with [`mount_inbox`] (Rust tests) or `PRR_FAKE_LARGE_INBOX=1` (e2e), since
//!   it replaces the small standard inbox.
//! - Big PRs of `ianwijma/prr-sandbox` that the standard fake serves by key (they are in no inbox):
//!   [`CAPPED`] (3,001 files), [`NO_PATCH`] (a file GitHub sent without patch), [`BIG_LIST`] (350 files),
//!   [`BIG_FILE`] (one 20,000-line file) and [`THREADS`] (500 review threads).

use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};

use httpmock::{HttpMockRequest, HttpMockResponse, Method, MockServer};
use serde_json::{Map, Value, json};

/// Env var that makes `fake-github` answer the large inbox.
pub const ENV_INBOX: &str = "PRR_FAKE_LARGE_INBOX";
pub const INBOX_PRS: usize = 5000;
pub const INBOX_REPOS: usize = 200;
/// Owner of the generated inbox repos.
pub const INBOX_OWNER: &str = "bulk-org";

pub const CAPPED: &str = "ianwijma/prr-sandbox#3001";
pub const NO_PATCH: &str = "ianwijma/prr-sandbox#3002";
pub const BIG_LIST: &str = "ianwijma/prr-sandbox#3003";
pub const BIG_FILE: &str = "ianwijma/prr-sandbox#20000";
pub const THREADS: &str = "ianwijma/prr-sandbox#500";

/// Files GitHub lists at most (30 pages of 100).
pub const GITHUB_FILE_CAP: usize = 3000;
pub const CAPPED_FILES: usize = 3001;
pub const NO_PATCH_FILES: usize = 40;
/// Index of the file without patch in [`NO_PATCH`].
pub const NO_PATCH_AT: usize = 7;
pub const NO_PATCH_PATH: &str = "modules/file-0007.txt";
pub const BIG_LIST_FILES: usize = 350;
pub const BIG_FILE_LINES: u32 = 20_000;
pub const BIG_FILE_PATH: &str = "modules/big.rs";
pub const THREAD_COUNT: usize = 500;

const RESET_AT: &str = "2099-01-01T00:00:00Z";

/// True when `PRR_FAKE_LARGE_INBOX` is set to anything but `0` or empty.
pub fn inbox_enabled() -> bool {
    std::env::var(ENV_INBOX).is_ok_and(|v| !v.is_empty() && v != "0")
}

static INBOX_REQUESTS: AtomicUsize = AtomicUsize::new(0);

/// GraphQL inbox requests answered so far by [`mount_inbox`] (whole process).
pub fn inbox_requests() -> usize {
    INBOX_REQUESTS.load(Ordering::Relaxed)
}

/// `bulk-org/svc-007` for repo index 7.
pub fn inbox_repo(r: usize) -> String {
    format!("{INBOX_OWNER}/svc-{r:03}")
}

/// Inbox PR `i` (0-based): repo `i % 200`, number `i / 200 + 1`.
pub fn inbox_node(i: usize) -> Value {
    let repo = inbox_repo(i % INBOX_REPOS);
    let number = i / INBOX_REPOS + 1;
    let minute = i % 60;
    json!({
        "id": format!("PR_kwDOBulk{i:05}"),
        "number": number,
        "url": format!("https://github.com/{repo}/pull/{number}"),
        "title": format!("Change {i}: tune the {} path", ["cache", "queue", "retry", "index"][i % 4]),
        "state": "OPEN",
        "isDraft": i.is_multiple_of(11),
        "createdAt": "2026-12-06T08:00:00Z",
        "updatedAt": format!("2026-12-08T{:02}:{minute:02}:00Z", 8 + (i / 60) % 12),
        "headRefOid": format!("{i:040x}"),
        "baseRefOid": "0000000000000000000000000000000000000000",
        "additions": 3 + i % 40,
        "deletions": i % 9,
        "changedFiles": 1 + i % 5,
        "totalCommentsCount": i % 4,
        "reviewDecision": null,
        "repository": { "nameWithOwner": repo },
        "author": { "login": format!("dev-{}", i % 37), "__typename": "User", "avatarUrl": null },
        "authorAssociation": "MEMBER",
        "isCrossRepository": false,
        "files": { "totalCount": 1, "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": [ { "path": format!("src/part_{}.rs", i % 5), "additions": 3, "deletions": 1 } ] },
        "labels": { "nodes": [] },
        "latestReviews": { "nodes": [] },
        "myReviews": { "nodes": [] },
        "commits": { "nodes": [ { "commit": { "statusCheckRollup": { "state": "SUCCESS" } } } ] }
    })
}

/// `(alias, query variable index, cursor variable index)` of every `alias: search(query: $qK ... after: $aK)`.
fn search_aliases(query: &str) -> Vec<(String, usize, Option<usize>)> {
    const MARK: &str = ": search(query: $q";
    let digits = |s: &str| -> Option<usize> {
        let n: String = s.chars().take_while(char::is_ascii_digit).collect();
        n.parse().ok()
    };
    query
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            let at = line.find(MARK)?;
            let alias = line[..at].to_owned();
            let rest = &line[at + MARK.len()..];
            let q = digits(rest)?;
            let after = rest
                .find("after: $a")
                .and_then(|p| digits(&rest[p + "after: $a".len()..]));
            Some((alias, q, after))
        })
        .collect()
}

/// The inbox answer to one `Inbox` or `InboxMore` request body. Searches with `repo:` terms get the PRs of those
/// repos, 50 per page by cursor; every other search (review requested, authored, ...) is empty.
pub fn inbox_answer(body: &Value) -> Value {
    let query = body["query"].as_str().unwrap_or("");
    let vars = &body["variables"];
    let mut data = Map::new();
    data.insert("viewer".into(), json!({ "login": crate::VIEWER_LOGIN }));
    data.insert(
        "rateLimit".into(),
        json!({ "cost": 1, "remaining": 4900, "limit": 5000, "resetAt": RESET_AT }),
    );
    for (alias, q, a) in search_aliases(query) {
        let text = vars[format!("q{q}")].as_str().unwrap_or("");
        let repos: Vec<usize> = text
            .split_whitespace()
            .filter_map(|t| t.strip_prefix("repo:"))
            .filter_map(|r| {
                r.strip_prefix(INBOX_OWNER)?
                    .strip_prefix("/svc-")?
                    .parse()
                    .ok()
            })
            .collect();
        let hits: Vec<usize> = if repos.is_empty() {
            Vec::new()
        } else {
            (0..INBOX_PRS)
                .filter(|i| repos.contains(&(i % INBOX_REPOS)))
                .collect()
        };
        let start: usize = a
            .and_then(|k| vars[format!("a{k}")].as_str())
            .and_then(|c| c.parse().ok())
            .unwrap_or(0);
        let end = (start + 50).min(hits.len());
        let nodes: Vec<Value> = hits
            .get(start..end)
            .unwrap_or_default()
            .iter()
            .map(|&i| inbox_node(i))
            .collect();
        data.insert(
            alias,
            json!({
                "issueCount": hits.len(),
                "pageInfo": { "hasNextPage": end < hits.len(), "endCursor": end.to_string() },
                "nodes": nodes,
            }),
        );
    }
    json!({ "data": data })
}

/// Answer `query Inbox(` and `query InboxMore(` with the large inbox. Mount before anything else on the server
/// (the first mock registered wins in `httpmock`).
pub async fn mount_inbox(server: &MockServer) {
    for op in ["query Inbox(", "query InboxMore("] {
        server
            .mock_async(move |when, then| {
                when.method(Method::POST).path("/graphql").body_includes(op);
                then.respond_with(|req: &HttpMockRequest| {
                    INBOX_REQUESTS.fetch_add(1, Ordering::Relaxed);
                    let body: Value =
                        serde_json::from_str(&req.body_string()).unwrap_or(Value::Null);
                    HttpMockResponse::builder()
                        .status(200)
                        .header("content-type", "application/json")
                        .header("x-ratelimit-limit", "5000")
                        .header("x-ratelimit-remaining", "4900")
                        .header("x-ratelimit-reset", crate::RESET_EPOCH)
                        .body(inbox_answer(&body).to_string())
                        .build()
                });
            })
            .await;
    }
}

// ---- big PRs ----

/// A patch that adds `lines` Rust lines (`@@ -0,0 +1,N @@`).
pub fn added_patch(lines: u32) -> String {
    let mut s = format!("@@ -0,0 +1,{lines} @@");
    for i in 1..=lines {
        let _ = write!(
            s,
            "\n+pub const ROW_{i:05}: [u32; 4] = [{i}, {}, {}, {}];",
            i * 2,
            i * 3,
            i * 5
        );
    }
    s
}

fn rest_file(path: &str, status: &str, patch: Option<String>, counts: (u32, u32)) -> Value {
    let mut v = json!({
        "sha": format!("{:040x}", path.bytes().fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(u64::from(b)))),
        "filename": path,
        "status": status,
        "additions": counts.0,
        "deletions": counts.1,
        "changes": counts.0 + counts.1,
        "blob_url": format!("https://github.com/ianwijma/prr-sandbox/blob/head/{path}"),
    });
    if let Some(p) = patch {
        v["patch"] = json!(p);
    }
    v
}

fn small_file(i: usize) -> Value {
    rest_file(
        // Not under `generated/`: the noise rules would hide every file.
        &format!("modules/file-{i:04}.txt"),
        "added",
        Some("@@ -0,0 +1,2 @@\n+generated line one\n+generated line two".to_owned()),
        (2, 0),
    )
}

/// The REST `files` list of a big PR, all of it (the route slices pages), or `None` for another key.
pub fn rest_files(key: &str) -> Option<Vec<Value>> {
    match key {
        CAPPED => Some((0..CAPPED_FILES).map(small_file).collect()),
        BIG_LIST => Some((0..BIG_LIST_FILES).map(small_file).collect()),
        NO_PATCH => Some(
            (0..NO_PATCH_FILES)
                .map(|i| {
                    if i == NO_PATCH_AT {
                        // GitHub sends no patch for a diff that is too large: counts, no `patch`.
                        rest_file(NO_PATCH_PATH, "modified", None, (3000, 500))
                    } else {
                        small_file(i)
                    }
                })
                .collect(),
        ),
        BIG_FILE => Some(vec![rest_file(
            BIG_FILE_PATH,
            "added",
            Some(added_patch(BIG_FILE_LINES)),
            (BIG_FILE_LINES, 0),
        )]),
        THREADS => Some(vec![rest_file(
            "src/lib.rs",
            "added",
            Some(added_patch(THREAD_COUNT as u32 + 20)),
            (THREAD_COUNT as u32 + 20, 0),
        )]),
        _ => None,
    }
}

fn thread(i: usize) -> Value {
    let line = i + 1;
    json!({
        "id": format!("PRRT_kwDOLarge{i:04}"),
        "isResolved": i.is_multiple_of(5),
        "isOutdated": false,
        "path": "src/lib.rs",
        "line": line,
        "startLine": null,
        "originalLine": line,
        "originalStartLine": null,
        "diffSide": "RIGHT",
        "comments": { "nodes": [ {
            "id": format!("PRRC_kwDOLarge{i:04}C1"),
            "body": format!("Thread {i}: is this constant still needed?"),
            "createdAt": "2026-12-07T10:10:00Z",
            "lastEditedAt": null,
            "url": format!("https://github.com/ianwijma/prr-sandbox/pull/500#discussion_r{}", 1000 + i),
            "author": { "login": "alice", "__typename": "User", "avatarUrl": null }
        } ] }
    })
}

/// The search/detail node of a big PR, or `None` for another key.
pub fn node(key: &str) -> Option<Value> {
    let (number, title, files, (add, del)): (u32, &str, usize, (u32, u32)) = match key {
        CAPPED => (3001, "Generated code: 3,001 files", CAPPED_FILES, (6002, 0)),
        NO_PATCH => (3002, "A file without patch", NO_PATCH_FILES, (3078, 500)),
        BIG_LIST => (3003, "350 files", BIG_LIST_FILES, (700, 0)),
        BIG_FILE => (20000, "One 20,000-line file", 1, (BIG_FILE_LINES, 0)),
        THREADS => (500, "500 review threads", 1, (THREAD_COUNT as u32 + 20, 0)),
        _ => return None,
    };
    let mut n = json!({
        "id": format!("PR_kwDOLarge{number:05}"),
        "number": number,
        "url": format!("https://github.com/ianwijma/prr-sandbox/pull/{number}"),
        "title": title,
        "state": "OPEN",
        "isDraft": false,
        "createdAt": "2026-12-05T08:00:00Z",
        "updatedAt": "2026-12-07T16:00:00Z",
        "headRefOid": format!("{number:040x}"),
        "baseRefOid": "0000000000000000000000000000000000000000",
        "additions": add,
        "deletions": del,
        "changedFiles": files,
        "totalCommentsCount": 0,
        "reviewDecision": null,
        "repository": { "nameWithOwner": "ianwijma/prr-sandbox" },
        "author": { "login": "ianwijma", "__typename": "User", "avatarUrl": null },
        "authorAssociation": "OWNER",
        "files": { "totalCount": files, "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": [ { "path": "modules/file-0000.txt" } ] },
        "labels": { "nodes": [] },
        "latestReviews": { "nodes": [] },
        "commits": { "nodes": [ { "commit": { "statusCheckRollup": { "state": "SUCCESS" } } } ] }
    });
    if key == THREADS {
        n["reviewThreads"] = json!({
            "pageInfo": { "hasNextPage": false, "endCursor": null },
            "nodes": (0..THREAD_COUNT).map(thread).collect::<Vec<_>>(),
        });
    }
    Some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inbox_pages_by_cursor_over_the_chunk_repos() {
        let q = "query Inbox($viewerLogin: String!, $q0: String!) {\n  watched0: search(query: $q0, type: ISSUE, first: 50) { ...SearchPage }\n}";
        let body = json!({"query": q, "variables": {"q0": "is:pr is:open repo:bulk-org/svc-000 repo:bulk-org/svc-001"}});
        let a = inbox_answer(&body);
        assert_eq!(a["data"]["watched0"]["issueCount"], 50);
        assert_eq!(a["data"]["watched0"]["nodes"].as_array().unwrap().len(), 50);
        // 5,000 PRs over 200 repos: 25 per repo, so two repos fit one page.
        let q = "query InboxMore($viewerLogin: String!, $q0: String!, $a0: String) {\n  watched0: search(query: $q0, type: ISSUE, first: 10, after: $a0) { ...SearchPage }\n}";
        let body = json!({"query": q, "variables": {"q0": "is:pr is:open repo:bulk-org/svc-000", "a0": "20"}});
        let a = inbox_answer(&body);
        assert_eq!(a["data"]["watched0"]["nodes"].as_array().unwrap().len(), 5);
        assert_eq!(a["data"]["watched0"]["pageInfo"]["hasNextPage"], false);
    }

    #[test]
    fn big_prs_have_their_sizes() {
        assert_eq!(rest_files(CAPPED).unwrap().len(), CAPPED_FILES);
        assert!(
            rest_files(NO_PATCH).unwrap()[NO_PATCH_AT]
                .get("patch")
                .is_none()
        );
        assert_eq!(
            node(THREADS).unwrap()["reviewThreads"]["nodes"]
                .as_array()
                .unwrap()
                .len(),
            THREAD_COUNT
        );
        assert!(added_patch(BIG_FILE_LINES).lines().count() == BIG_FILE_LINES as usize + 1);
    }
}
