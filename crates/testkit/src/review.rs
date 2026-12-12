//! Review fixtures (M2 spec 5.7): PR detail answers, REST file lists, compare
//! answers and the stateful viewed mutations of the fake GitHub.
//!
//! Patches are real text from this repository's own history (see
//! `fixtures/review/patches`), except two noted in the file table: the rename
//! with changes and the whitespace-only change are built from real code, since
//! the history holds neither. The large patch of sandbox #2 is generated here.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use httpmock::{HttpMockRequest, HttpMockResponse, Method, MockServer};
use serde_json::{Value, json};

use crate::{RESET_EPOCH, VIEWER_LOGIN, try_pr_node};

/// Head of sandbox #1.
pub const PR1_HEAD: &str = "1111111111111111111111111111111111111111";
/// Commit of the viewer's review on sandbox #1 (the interdiff base).
pub const PR1_REVIEWED_SHA: &str = "1111111111111111111111111111111111111aaa";
/// A commit that left the branch (force push): compare answers `diverged`.
pub const PR1_DIVERGED_SHA: &str = "1111111111111111111111111111111111111ddd";
/// A commit whose compare answer is capped at 300 files, none of them `sync.rs`.
pub const PR1_CAPPED_SHA: &str = "1111111111111111111111111111111111111ccc";
pub const PR1_NODE_ID: &str = "PR_kwDOSandbox0001";
pub const PR2_HEAD: &str = "2222222222222222222222222222222222222bbb";
pub const PR2_REVIEWED_SHA: &str = "2222222222222222222222222222222222222aaa";
pub const PR2_NODE_ID: &str = "PR_kwDOSandbox0002";
/// The generated single-file patch of sandbox #2.
pub const BIG_FILE: &str = "crates/big/src/table.rs";
pub const BIG_FILE_LINES: u32 = 5000;
/// The file of sandbox #2 for which GitHub sends no patch.
pub const TRUNCATED_FILE: &str = "data/huge.json";
/// `changedFiles` of sandbox #2 (only 3 are listed).
pub const PR2_CHANGED_FILES: u32 = 3200;

const DETAIL_1: &str = include_str!("../fixtures/review/sandbox_1_detail.json");
const DETAIL_2: &str = include_str!("../fixtures/review/sandbox_2_detail.json");

const P_CARGO_LOCK: &str = include_str!("../fixtures/review/patches/cargo_lock.patch");
const P_PATHS_WS: &str = include_str!("../fixtures/review/patches/paths_rs_whitespace.patch");
const P_SERVER_LIB: &str = include_str!("../fixtures/review/patches/server_lib_rs.patch");
const P_SYNC: &str = include_str!("../fixtures/review/patches/sync_rs.patch");
const P_SYNC_SINCE: &str = include_str!("../fixtures/review/patches/sync_rs_since.patch");
const P_DECISIONS: &str = include_str!("../fixtures/review/patches/decisions_md.patch");
const P_PNPM_LOCK: &str = include_str!("../fixtures/review/patches/pnpm_lock_yaml.patch");
const P_GENERATED: &str = include_str!("../fixtures/review/patches/generated_settings_ts.patch");
const P_UI: &str = include_str!("../fixtures/review/patches/ui_tsx.patch");
const P_INBOX_PAGE: &str = include_str!("../fixtures/review/patches/inbox_page_tsx.patch");
const P_ROW: &str = include_str!("../fixtures/review/patches/row_tsx.patch");
/// Sandbox #5: one added file with an obviously fake AWS access key (secrets warning).
const P_AWS_ENV: &str = include_str!("../fixtures/review/patches/aws_env.patch");

/// One file of a PR as GitHub's REST list shows it.
struct FileSpec {
    path: &'static str,
    previous: Option<&'static str>,
    status: &'static str,
    patch: Option<String>,
    /// Counts when there is no patch to count in.
    counts: Option<(u32, u32)>,
    /// Initial `viewerViewedState`.
    viewed: &'static str,
}

fn patch(s: &str) -> Option<String> {
    Some(s.trim_end_matches('\n').to_owned())
}

/// `(additions, deletions)` of a patch text.
fn count_changes(patch: &str) -> (u32, u32) {
    let (mut a, mut d) = (0, 0);
    for l in patch.lines() {
        if l.starts_with('+') {
            a += 1;
        } else if l.starts_with('-') {
            d += 1;
        }
    }
    (a, d)
}

impl FileSpec {
    fn new(path: &'static str, status: &'static str, patch_text: Option<&str>) -> Self {
        Self {
            path,
            previous: None,
            status,
            patch: patch_text.and_then(patch),
            counts: None,
            viewed: "UNVIEWED",
        }
    }

    fn counts(&self) -> (u32, u32) {
        match (&self.patch, self.counts) {
            (Some(p), _) => count_changes(p),
            (None, Some(c)) => c,
            (None, None) => (0, 0),
        }
    }

    fn to_rest(&self) -> Value {
        let (additions, deletions) = self.counts();
        let mut v = json!({
            "sha": format!("{:040x}", self.path.bytes().fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(u64::from(b)))),
            "filename": self.path,
            "status": self.status,
            "additions": additions,
            "deletions": deletions,
            "changes": additions + deletions,
            "blob_url": format!("https://github.com/ianwijma/prr-sandbox/blob/head/{}", self.path),
        });
        let o = v.as_object_mut().expect("object");
        if let Some(p) = &self.patch {
            o.insert("patch".into(), json!(p));
        }
        if let Some(prev) = self.previous {
            o.insert("previous_filename".into(), json!(prev));
        }
        v
    }
}

/// `+1` per line: `@@ -0,0 +1,N @@` and N added lines of Rust.
fn big_patch(lines: u32) -> String {
    let mut s = format!("@@ -0,0 +1,{lines} @@");
    for i in 1..=lines {
        let _ = write!(
            s,
            "\n+pub const ROW_{i:04}: [u32; 4] = [{i}, {}, {}, {}];",
            i * 2,
            i * 3,
            i * 5
        );
    }
    s
}

/// Files of sandbox #1, in GitHub's (alphabetical) order.
fn files_pr1() -> Vec<FileSpec> {
    let mut v = vec![
        FileSpec::new("Cargo.lock", "modified", Some(P_CARGO_LOCK)),
        // Whitespace-only: real code re-indented (the history has no such file).
        FileSpec::new("crates/core/src/paths.rs", "modified", Some(P_PATHS_WS)),
        FileSpec::new("crates/server/src/lib.rs", "modified", Some(P_SERVER_LIB)),
        FileSpec::new("crates/server/src/sync.rs", "modified", Some(P_SYNC)),
        FileSpec::new("docs/decisions.md", "modified", Some(P_DECISIONS)),
        // Pure rename: no patch, nothing changed.
        FileSpec::new("docs/spikes/names.md", "renamed", None),
        // Binary: GitHub sends no patch and counts no changes.
        FileSpec::new(
            "spikes/diff-viewer/screenshots/small-annotation.png",
            "added",
            None,
        ),
        FileSpec::new("web/pnpm-lock.yaml", "added", Some(P_PNPM_LOCK)),
        FileSpec::new(
            "web/src/generated/Settings.ts",
            "modified",
            Some(P_GENERATED),
        ),
        // Rename with changes (real patch, the history has no rename).
        FileSpec::new("web/src/keys/ui.tsx", "renamed", Some(P_UI)),
        FileSpec::new(
            "web/src/pages/inbox/InboxPage.tsx",
            "modified",
            Some(P_INBOX_PAGE),
        ),
        FileSpec::new("web/src/pages/inbox/Row.tsx", "modified", Some(P_ROW)),
    ];
    for f in &mut v {
        match f.path {
            "docs/decisions.md" => f.viewed = "VIEWED",
            "crates/server/src/lib.rs" => f.viewed = "DISMISSED",
            "docs/spikes/names.md" => f.previous = Some("docs/research/names.md"),
            "web/src/keys/ui.tsx" => f.previous = Some("web/src/keys/uiStore.tsx"),
            _ => {}
        }
    }
    v
}

/// Files of sandbox #2: the 5,000-line file, a file without patch, a small one.
fn files_pr2() -> Vec<FileSpec> {
    let mut truncated = FileSpec::new(TRUNCATED_FILE, "modified", None);
    truncated.counts = Some((2500, 1500));
    vec![
        FileSpec {
            patch: Some(big_patch(BIG_FILE_LINES)),
            ..FileSpec::new(BIG_FILE, "added", None)
        },
        truncated,
        FileSpec::new("web/src/pages/inbox/Row.tsx", "modified", Some(P_ROW)),
    ]
}

/// Files of sandbox #5: one env file holding a fake AWS key.
fn files_pr5() -> Vec<FileSpec> {
    vec![FileSpec::new("deploy/aws.env", "added", Some(P_AWS_ENV))]
}

fn files_for(key: &str) -> Option<Vec<FileSpec>> {
    match key {
        "ianwijma/prr-sandbox#1" => Some(files_pr1()),
        "ianwijma/prr-sandbox#2" => Some(files_pr2()),
        "ianwijma/prr-sandbox#5" => Some(files_pr5()),
        other => match crate::clusters::files(other) {
            // Look-alike PRs of the bulk screen (`PRR_FAKE_CLUSTERS=1`).
            Some(list) => Some(
                list.into_iter()
                    .map(|(path, p, viewed)| FileSpec {
                        viewed,
                        ..FileSpec::new(path, "modified", Some(p))
                    })
                    .collect(),
            ),
            None => try_pr_node(other).map(|_| Vec::new()),
        },
    }
}

fn node_id_for(key: &str) -> Option<&'static str> {
    match key {
        "ianwijma/prr-sandbox#1" => Some(PR1_NODE_ID),
        "ianwijma/prr-sandbox#2" => Some(PR2_NODE_ID),
        other => crate::clusters::node_id(other),
    }
}

/// The `pullRequest` node of the `PrDetail` answer for `repo#number`, or `None`
/// for a PR that does not exist. Sandbox #1 and #2 have full fixtures; the
/// other inbox PRs get an empty detail (no files, threads or checks).
pub fn detail_node(key: &str) -> Option<Value> {
    let mut node: Value = match key {
        "ianwijma/prr-sandbox#1" => serde_json::from_str(DETAIL_1).expect("fixture JSON"),
        "ianwijma/prr-sandbox#2" => serde_json::from_str(DETAIL_2).expect("fixture JSON"),
        other => {
            let mut n = try_pr_node(other)?;
            let o = n.as_object_mut().expect("object");
            for (k, v) in [
                ("body", json!("")),
                ("mergeable", json!("UNKNOWN")),
                ("mergeStateStatus", json!("UNKNOWN")),
                ("headRefName", json!("feature")),
                ("baseRefName", json!("main")),
                ("closingIssuesReferences", json!({"nodes": []})),
                ("reviewRequests", json!({"nodes": []})),
                ("reviews", json!({"nodes": []})),
                ("comments", json!({"nodes": []})),
                ("commitList", json!({"nodes": []})),
                (
                    "reviewThreads",
                    json!({"pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": []}),
                ),
            ] {
                o.entry(k).or_insert(v);
            }
            if key == "ianwijma/prr-sandbox#4" {
                // The viewer approved this PR: the "withdraw approval" case.
                o.insert(
                    "reviews".into(),
                    json!({"nodes": [{
                        "id": "PRR_kwDOSandbox0004R1",
                        "state": "APPROVED",
                        "body": "Fine by me.",
                        "submittedAt": "2026-12-08T10:00:00Z",
                        "author": { "login": VIEWER_LOGIN },
                    }]}),
                );
            }
            return Some(n);
        }
    };
    let specs = files_for(key).unwrap_or_default();
    let (additions, deletions) = specs.iter().fold((0, 0), |(a, d), f| {
        let (fa, fd) = f.counts();
        (a + fa, d + fd)
    });
    let o = node.as_object_mut().expect("object");
    o.insert("additions".into(), json!(additions));
    o.insert("deletions".into(), json!(deletions));
    let changed = if key.ends_with("#2") {
        PR2_CHANGED_FILES
    } else {
        u32::try_from(specs.len()).unwrap_or(u32::MAX)
    };
    o.insert("changedFiles".into(), json!(changed));
    Some(node)
}

/// Compare answer for `from...to`: `(status, files)`, or `None` (404).
fn compare_answer(from: &str, to: &str) -> Option<(&'static str, Vec<FileSpec>)> {
    let row = || FileSpec::new("web/src/pages/inbox/Row.tsx", "modified", Some(P_ROW));
    match (from, to) {
        (PR1_REVIEWED_SHA, PR1_HEAD) => Some((
            "ahead",
            vec![
                FileSpec::new("crates/server/src/sync.rs", "modified", Some(P_SYNC_SINCE)),
                row(),
            ],
        )),
        (PR1_DIVERGED_SHA, PR1_HEAD) => Some(("diverged", vec![row()])),
        // GitHub stops listing at 300 files: the list may miss files that changed.
        (PR1_CAPPED_SHA, PR1_HEAD) => Some((
            "ahead",
            (0..300)
                .map(|i| {
                    let path: &'static str = Box::leak(format!("filler/f{i}.txt").into_boxed_str());
                    FileSpec::new(path, "modified", None)
                })
                .collect(),
        )),
        (PR2_REVIEWED_SHA, PR2_HEAD) => Some(("ahead", vec![row()])),
        _ => None,
    }
}

// ---- file contents ----

/// Full text of a file at a commit, for the paths that have a fixture. The text is built from the file's
/// patch: hunk lines sit at their real line numbers and the gaps between hunks hold `unchanged line N`
/// (N = the old line number, so both sides agree on every unchanged line).
fn file_content(sha: &str, path: &str) -> Option<String> {
    let old = match sha {
        "0000000000000000000000000000000000000000" => true,
        PR1_HEAD => false,
        _ => return None,
    };
    (path == "crates/server/src/lib.rs").then(|| file_from_patch(P_SERVER_LIB, old))
}

fn file_from_patch(patch: &str, old_side: bool) -> String {
    // Hunks as (old start, new start, old lines, new lines).
    let mut hunks: Vec<(usize, usize, Vec<&str>, Vec<&str>)> = Vec::new();
    for line in patch.lines() {
        if let Some(h) = line.strip_prefix("@@ -") {
            let h = h.split(" @@").next().unwrap_or(h);
            let nums: Vec<usize> = h
                .split(|c: char| !c.is_ascii_digit())
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse().ok())
                .collect();
            // "a,b +c,d" or "a +c": the starts are the first number and the one after the old count.
            let has_old_count = h.split(' ').next().is_some_and(|s| s.contains(','));
            let new_start = if has_old_count { nums[2] } else { nums[1] };
            hunks.push((nums[0], new_start, Vec::new(), Vec::new()));
        } else if let Some(h) = hunks.last_mut() {
            match line.as_bytes().first() {
                // A blank context line may have lost its leading space in the fixture.
                None => {
                    h.2.push("");
                    h.3.push("");
                }
                Some(b' ') => {
                    h.2.push(&line[1..]);
                    h.3.push(&line[1..]);
                }
                Some(b'-') => h.2.push(&line[1..]),
                Some(b'+') => h.3.push(&line[1..]),
                _ => {}
            }
        }
    }
    let mut out = String::new();
    let mut cur = 1usize;
    let mut delta = 0isize;
    let gap = |out: &mut String, cur: usize, delta: isize| {
        let n = cur.cast_signed() - delta;
        let _ = writeln!(out, "// unchanged line {n}");
    };
    for (os, ns, old, new) in &hunks {
        let start = if old_side { *os } else { *ns };
        while cur < start {
            gap(&mut out, cur, if old_side { 0 } else { delta });
            cur += 1;
        }
        let lines = if old_side { old } else { new };
        for l in lines {
            out.push_str(l);
            out.push('\n');
        }
        cur += lines.len();
        delta = (ns + new.len()).cast_signed() - (os + old.len()).cast_signed();
    }
    for _ in 0..12 {
        gap(&mut out, cur, if old_side { 0 } else { delta });
        cur += 1;
    }
    out
}

// ---- HTTP plumbing ----

fn respond(status: u16, body: &Value, remaining: u32) -> HttpMockResponse {
    HttpMockResponse::builder()
        .status(status)
        .header("content-type", "application/json")
        .header("x-ratelimit-limit", "5000")
        .header("x-ratelimit-remaining", remaining.to_string())
        .header("x-ratelimit-reset", RESET_EPOCH)
        .body(body.to_string())
        .build()
}

fn rate_limit(remaining: u32) -> Value {
    json!({ "cost": 1, "remaining": remaining, "limit": 5000, "resetAt": "2099-01-01T00:00:00Z" })
}

fn not_found_graphql(remaining: u32) -> HttpMockResponse {
    respond(
        200,
        &json!({
            "data": null,
            "errors": [{ "type": "NOT_FOUND", "message": "Could not resolve to a PullRequest" }]
        }),
        remaining,
    )
}

fn body_json(req: &HttpMockRequest) -> Value {
    serde_json::from_str(&req.body_string()).unwrap_or(Value::Null)
}

fn key_from_vars(vars: &Value) -> String {
    format!(
        "{}/{}#{}",
        vars["owner"].as_str().unwrap_or(""),
        vars["name"].as_str().unwrap_or(""),
        vars["number"].as_u64().unwrap_or(0)
    )
}

fn viewed_nodes(files: &[(String, String)]) -> Value {
    Value::Array(
        files
            .iter()
            .map(|(p, s)| json!({ "path": p, "viewerViewedState": s }))
            .collect(),
    )
}

/// Viewed state by pull request node id, shared by the viewed query and the
/// two mutations so a second call sees the first one's effect.
type ViewedStore = Arc<Mutex<HashMap<String, Vec<(String, String)>>>>;

fn seed_viewed() -> ViewedStore {
    let mut m = HashMap::new();
    let mut keys = vec!["ianwijma/prr-sandbox#1", "ianwijma/prr-sandbox#2"];
    if crate::clusters::enabled() {
        keys.extend(crate::clusters::keys());
    }
    for key in keys {
        if let (Some(id), Some(files)) = (node_id_for(key), files_for(key)) {
            m.insert(
                id.to_owned(),
                files
                    .iter()
                    .map(|f| (f.path.to_owned(), f.viewed.to_owned()))
                    .collect(),
            );
        }
    }
    Arc::new(Mutex::new(m))
}

/// Mount the review mocks: GraphQL `PrDetail`, `PrThreadsPage`, `PrViewedFiles`,
/// `MarkViewed`, `UnmarkViewed`; REST files and compare. With `with_writes`, also canned answers
/// for file content, the write mutations and merge options (the browser fake needs them; Rust
/// tests mount their own, and the first mock registered wins in `httpmock`).
pub(crate) async fn mount(server: &MockServer, with_writes: bool) {
    // PrDetail
    server
        .mock_async(|when, then| {
            when.method(Method::POST)
                .path("/graphql")
                .body_includes("query PrDetail(");
            then.respond_with(|req: &HttpMockRequest| {
                let vars = body_json(req)["variables"].clone();
                let key = key_from_vars(&vars);
                let Some(node) = detail_node(&key) else {
                    return respond(
                        200,
                        &json!({
                            "data": {
                                "viewer": { "login": VIEWER_LOGIN },
                                "rateLimit": rate_limit(4980),
                                "repository": { "pullRequest": null }
                            },
                            "errors": [{ "type": "NOT_FOUND", "message": "Could not resolve to a PullRequest" }]
                        }),
                        4980,
                    );
                };
                // The viewer owns the sandbox repository; elsewhere the token only reads.
                let permission = if key.starts_with("ianwijma/") {
                    "ADMIN"
                } else {
                    "READ"
                };
                respond(
                    200,
                    &json!({
                        "data": {
                            "viewer": { "login": VIEWER_LOGIN },
                            "rateLimit": rate_limit(4980),
                            "repository": { "viewerPermission": permission, "pullRequest": node }
                        }
                    }),
                    4980,
                )
            });
        })
        .await;

    // PrThreadsPage: the fixtures hold all threads on the first page.
    server
        .mock_async(|when, then| {
            when.method(Method::POST)
                .path("/graphql")
                .body_includes("query PrThreadsPage(");
            then.respond_with(|_req: &HttpMockRequest| {
                respond(
                    200,
                    &json!({
                        "data": {
                            "rateLimit": rate_limit(4979),
                            "repository": { "pullRequest": { "reviewThreads": {
                                "pageInfo": { "hasNextPage": false, "endCursor": null },
                                "nodes": []
                            } } }
                        }
                    }),
                    4979,
                )
            });
        })
        .await;

    let store = seed_viewed();

    // PrViewedFiles
    let s = store.clone();
    server
        .mock_async(move |when, then| {
            when.method(Method::POST)
                .path("/graphql")
                .body_includes("query PrViewedFiles(");
            then.respond_with(move |req: &HttpMockRequest| {
                let key = key_from_vars(&body_json(req)["variables"]);
                let files = node_id_for(&key).and_then(|id| s.lock().unwrap().get(id).cloned());
                let Some(files) = files else {
                    // Known PR without fixture files: an empty list; else not found.
                    if files_for(&key).is_some() {
                        return respond(
                            200,
                            &json!({"data": {"rateLimit": rate_limit(4978), "repository": {"pullRequest": {"files": {
                                "pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": []
                            }}}}}),
                            4978,
                        );
                    }
                    return not_found_graphql(4978);
                };
                respond(
                    200,
                    &json!({"data": {"rateLimit": rate_limit(4978), "repository": {"pullRequest": {"files": {
                        "pageInfo": {"hasNextPage": false, "endCursor": null},
                        "nodes": viewed_nodes(&files)
                    }}}}}),
                    4978,
                )
            });
        })
        .await;

    // MarkViewed / UnmarkViewed
    for (op, field, state) in [
        ("mutation MarkViewed(", "markFileAsViewed", "VIEWED"),
        ("mutation UnmarkViewed(", "unmarkFileAsViewed", "UNVIEWED"),
    ] {
        let s = store.clone();
        server
            .mock_async(move |when, then| {
                when.method(Method::POST)
                    .path("/graphql")
                    .body_includes(op);
                then.respond_with(move |req: &HttpMockRequest| {
                    let vars = body_json(req)["variables"].clone();
                    let id = vars["pr"].as_str().unwrap_or("");
                    let path = vars["path"].as_str().unwrap_or("");
                    let mut guard = s.lock().unwrap();
                    let Some(files) = guard.get_mut(id) else {
                        return not_found_graphql(4977);
                    };
                    let Some(entry) = files.iter_mut().find(|(p, _)| p == path) else {
                        return not_found_graphql(4977);
                    };
                    entry.1 = state.to_owned();
                    respond(
                        200,
                        &json!({"data": {field: {"pullRequest": {"files": {"nodes": viewed_nodes(files)}}}}}),
                        4977,
                    )
                });
            })
            .await;
    }

    // REST: files of a PR, one page of up to 100, empty after that.
    let mut rest_keys = vec![
        "ianwijma/prr-sandbox#1",
        "ianwijma/prr-sandbox#2",
        "ianwijma/prr-sandbox#5",
    ];
    // `PRR_FAKE_CLUSTERS=1`: the look-alike bumps list their files too.
    if crate::clusters::enabled() {
        rest_keys.extend(crate::clusters::keys());
    }
    let rest: HashMap<String, Arc<Vec<Value>>> = rest_keys
        .into_iter()
        .filter_map(|k| {
            files_for(k).map(|f| {
                (
                    k.to_owned(),
                    Arc::new(f.iter().map(FileSpec::to_rest).collect()),
                )
            })
        })
        .collect();
    let rest = Arc::new(rest);
    server
        .mock_async(move |when, then| {
            when.method(Method::GET)
                .path_matches(r"^/repos/[^/]+/[^/]+/pulls/\d+/files$");
            then.respond_with(move |req: &HttpMockRequest| {
                // /repos/{owner}/{repo}/pulls/{n}/files
                let uri = req.uri();
                let seg: Vec<&str> = uri.path().split('/').collect();
                let key = format!("{}/{}#{}", seg[2], seg[3], seg[5]);
                let page: usize = req
                    .query_params()
                    .iter()
                    .find(|(k, _)| k == "page")
                    .and_then(|(_, v)| v.parse().ok())
                    .unwrap_or(1);
                // Big generated PRs (`large.rs`) page like GitHub: `per_page` items, 30 pages at most
                // are asked for by the client, the fake just slices.
                if let Some(all) = crate::large::rest_files(&key) {
                    let per_page: usize = req
                        .query_params()
                        .iter()
                        .find(|(k, _)| k == "per_page")
                        .and_then(|(_, v)| v.parse().ok())
                        .unwrap_or(30);
                    let from = (page - 1) * per_page;
                    let chunk: Vec<Value> = all.into_iter().skip(from).take(per_page).collect();
                    return respond(200, &Value::Array(chunk), 4900);
                }
                let files: Vec<Value> = match rest.get(&key) {
                    Some(f) if page == 1 => f.as_ref().clone(),
                    Some(_) => Vec::new(),
                    None if files_for(&key).is_some() => Vec::new(),
                    None => {
                        return respond(404, &json!({"message": "Not Found"}), 4900);
                    }
                };
                respond(200, &Value::Array(files), 4900)
            });
        })
        .await;

    if with_writes {
        mount_file_content(server).await;
        mount_write(server).await;
    }

    // REST: compare
    server
        .mock_async(|when, then| {
            when.method(Method::GET)
                .path_matches(r"^/repos/[^/]+/[^/]+/compare/[^/]+$");
            then.respond_with(|req: &HttpMockRequest| {
                let uri = req.uri();
                let range = uri.path().rsplit('/').next().unwrap_or("");
                let answer = range
                    .split_once("...")
                    .and_then(|(from, to)| compare_answer(from, to));
                match answer {
                    Some((status, files)) => respond(
                        200,
                        &json!({
                            "status": status,
                            "ahead_by": 2,
                            "behind_by": 0,
                            "total_commits": 2,
                            "files": files.iter().map(FileSpec::to_rest).collect::<Vec<_>>(),
                        }),
                        4899,
                    ),
                    None => respond(404, &json!({"message": "No commit found for SHA"}), 4899),
                }
            });
        })
        .await;

    // M9 metrics. REST: one PR (merge watch). The sandbox PRs are open here; the inbox lists
    // them as open too, so the merge watch leaves them alone.
    server
        .mock_async(|when, then| {
            when.method(Method::GET)
                .path_matches(r"^/repos/[^/]+/[^/]+/pulls/\d+$");
            then.respond_with(|req: &HttpMockRequest| {
                let uri = req.uri();
                let seg: Vec<&str> = uri.path().split('/').collect();
                let key = format!("{}/{}#{}", seg[2], seg[3], seg[5]);
                if files_for(&key).is_none() {
                    return respond(404, &json!({"message": "Not Found"}), 4898);
                }
                respond(
                    200,
                    &json!({"number": seg[5].parse::<u64>().unwrap_or(0), "state": "open",
                            "merged_at": null, "closed_at": null}),
                    4898,
                )
            });
        })
        .await;
    // Search: PRs of a repo created in a window (follow-up scan), as `/search/issues`. The
    // sandbox repo has two recent ones that point back at its PR #1: a revert and a fix-up.
    // Times are relative to now, so they fall inside the 14-day window of a merge made during
    // the run. Search has its own small rate bucket, so the headers say so.
    server
        .mock_async(|when, then| {
            when.method(Method::GET).path("/search/issues");
            then.respond_with(|req: &HttpMockRequest| {
                let q = req
                    .query_params()
                    .iter()
                    .find(|(k, _)| k == "q")
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default();
                let page: usize = req
                    .query_params()
                    .iter()
                    .find(|(k, _)| k == "page")
                    .and_then(|(_, v)| v.parse().ok())
                    .unwrap_or(1);
                let search = |items: &Value| {
                    HttpMockResponse::builder()
                        .status(200)
                        .header("content-type", "application/json")
                        .header("x-ratelimit-limit", "30")
                        .header("x-ratelimit-remaining", "29")
                        .header("x-ratelimit-reset", RESET_EPOCH)
                        .header("x-ratelimit-resource", "search")
                        .body(json!({"total_count": 0, "items": items}).to_string())
                        .build()
                };
                if !q.contains("repo:ianwijma/prr-sandbox") || page > 1 {
                    return search(&json!([]));
                }
                let ago = |hours: i64| {
                    jiff::Timestamp::now()
                        .checked_sub(jiff::SignedDuration::from_hours(hours))
                        .map_or_else(|_| String::new(), |t| t.to_string())
                };
                search(&json!([
                    {
                        "number": 41, "title": "Fix flaky test from #1", "body": "Follow-up to #1.",
                        "html_url": "https://github.com/ianwijma/prr-sandbox/pull/41",
                        "created_at": ago(0), "state": "open",
                    },
                    {
                        "number": 40, "title": "Revert #1", "body": "",
                        "html_url": "https://github.com/ianwijma/prr-sandbox/pull/40",
                        "created_at": ago(0), "state": "closed",
                    },
                ]))
            });
        })
        .await;
}

/// FileContent (expand context, full-file view): only `crates/server/src/lib.rs` of sandbox #1 has content;
/// every other path answers `object: null` (missing), so the UI falls back to the patch.
async fn mount_file_content(server: &MockServer) {
    server
        .mock_async(|when, then| {
            when.method(Method::POST)
                .path("/graphql")
                .body_includes("query FileContent(");
            then.respond_with(|req: &HttpMockRequest| {
                let expr = body_json(req)["variables"]["expr"]
                    .as_str()
                    .unwrap_or("")
                    .to_owned();
                let object = expr
                    .split_once(':')
                    .and_then(|(sha, path)| file_content(sha, path));
                let blob = object.map_or(Value::Null, |text| {
                    json!({"text": text, "isBinary": false, "isTruncated": false, "byteSize": text.len()})
                });
                respond(
                    200,
                    &json!({"data": {"rateLimit": rate_limit(4976), "repository": {"object": blob}}}),
                    4976,
                )
            });
        })
        .await;
}

type FailOnce = Arc<Mutex<Option<(String, u16)>>>;

/// `repo#number:status`, e.g. `acme/web#7:502`.
fn parse_fail_once(s: &str) -> Option<(String, u16)> {
    let (pr, status) = s.trim().rsplit_once(':')?;
    Some((pr.to_owned(), status.parse().ok()?))
}

/// The fault status when `node_id` (the mutation's `pr` variable) is the armed PR; disarms it.
fn take_fault(fault: &FailOnce, node_id: Option<&str>) -> Option<u16> {
    let mut f = fault.lock().unwrap();
    let (key, status) = f.as_ref()?;
    let id = try_pr_node(key)?["id"].as_str()?.to_owned();
    if node_id != Some(id.as_str()) {
        return None;
    }
    let status = *status;
    *f = None;
    Some(status)
}

/// Success-shaped answers for the write mutations and the merge-options query (M3). The fake keeps no
/// state for them: a merged or closed PR is still open in the next `PrDetail`. Sandbox #2 answers the
/// merge options as blocked (approval required), every other known PR as ready.
async fn mount_write(server: &MockServer) {
    let url = "https://github.com/ianwijma/prr-sandbox/pull/1#pullrequestreview-1";
    let mutations: Vec<(&'static str, Value)> = vec![
        (
            "mutation AddPendingReview(",
            json!({"addPullRequestReview": {"pullRequestReview": {"id": "PRR_fake1"}}}),
        ),
        (
            "mutation AddReviewThread(",
            json!({"addPullRequestReviewThread": {"thread": {"id": "PRT_fake1", "comments": {"nodes": [
                {"id": "PRRC_fake1", "url": "https://github.com/ianwijma/prr-sandbox/pull/1#discussion_r1"}
            ]}}}}),
        ),
        (
            "mutation SubmitReview(",
            json!({"submitPullRequestReview": {"pullRequestReview": {"id": "PRR_fake1", "url": url, "comments": {"nodes": []}}}}),
        ),
        (
            "mutation DeleteReview(",
            json!({"deletePullRequestReview": {"pullRequestReview": {"id": "PRR_fake1"}}}),
        ),
        (
            "mutation DismissReview(",
            json!({"dismissPullRequestReview": {"pullRequestReview": {"id": "PRR_kwDOSandbox0004R1", "state": "DISMISSED"}}}),
        ),
        (
            "mutation MergePr(",
            json!({"mergePullRequest": {"pullRequest": {
                "id": PR1_NODE_ID, "state": "MERGED", "url": "https://github.com/ianwijma/prr-sandbox/pull/1",
                "isCrossRepository": false, "headRef": {"id": "REF_fake1"}
            }}}),
        ),
        (
            "mutation DeleteRef(",
            json!({"deleteRef": {"clientMutationId": null}}),
        ),
        (
            "mutation ClosePr(",
            json!({"closePullRequest": {"pullRequest": {"id": PR1_NODE_ID, "state": "CLOSED"}}}),
        ),
        (
            "mutation ReopenPr(",
            json!({"reopenPullRequest": {"pullRequest": {"id": PR1_NODE_ID, "state": "OPEN"}}}),
        ),
    ];
    // Opt-in fault (bulk screenshots): the next write to one PR answers with a status, once.
    // Armed by `PRR_FAKE_FAIL_ONCE=<repo#number>:<status>` or `POST /__control/fail-once` with
    // `{"pr": "<repo#number>", "status": 502}` (`{"pr": null}` disarms). 500 shows as failed, 502 as unknown.
    let fault: FailOnce = Arc::new(Mutex::new(
        std::env::var("PRR_FAKE_FAIL_ONCE")
            .ok()
            .and_then(|s| parse_fail_once(&s)),
    ));
    {
        let fault = fault.clone();
        server
            .mock_async(move |when, then| {
                when.method(Method::POST).path("/__control/fail-once");
                then.respond_with(move |req: &HttpMockRequest| {
                    let b = body_json(req);
                    let armed = match (b["pr"].as_str(), b["status"].as_u64()) {
                        (Some(pr), Some(s)) => Some((pr.to_owned(), s as u16)),
                        _ => None,
                    };
                    *fault.lock().unwrap() = armed;
                    HttpMockResponse::builder().status(204).build()
                });
            })
            .await;
    }
    for (op, data) in mutations {
        let fault = fault.clone();
        server
            .mock_async(move |when, then| {
                when.method(Method::POST).path("/graphql").body_includes(op);
                then.respond_with(move |req: &HttpMockRequest| {
                    let pr = body_json(req)["variables"]["pr"].clone();
                    if let Some(status) = take_fault(&fault, pr.as_str()) {
                        return respond(status, &json!({"message": "fake forge fault"}), 4975);
                    }
                    respond(200, &json!({"data": data}), 4975)
                });
            })
            .await;
    }

    server
        .mock_async(|when, then| {
            when.method(Method::POST)
                .path("/graphql")
                .body_includes("query MergeOptions(");
            then.respond_with(|req: &HttpMockRequest| {
                let vars = body_json(req)["variables"].clone();
                let number = vars["number"].as_i64().unwrap_or(0);
                let (head, state, decision) = match number {
                    1 => (PR1_HEAD, "CLEAN", "APPROVED"),
                    2 => (PR2_HEAD, "BLOCKED", "REVIEW_REQUIRED"),
                    _ => {
                        return respond(
                            200,
                            &json!({"data": {"rateLimit": rate_limit(4974), "repository": {"mergeCommitAllowed": true, "pullRequest": null}}}),
                            4974,
                        );
                    }
                };
                // The squash headline is the PR's own title, like GitHub's viewerMergeHeadlineText.
                let (title, squash_body) = if number == 2 {
                    (
                        "Threads: inline review conversation",
                        "* Start an inline review thread\n* Answer it",
                    )
                } else {
                    (
                        "Small change: two files",
                        "* Add the first file\n* Add the second file",
                    )
                };
                let pr = json!({
                    "state": "OPEN", "isDraft": false,
                    "mergeable": "MERGEABLE", "mergeStateStatus": state, "reviewDecision": decision,
                    "headRefOid": head, "isCrossRepository": false, "headRef": {"id": "REF_fake1"},
                    "mergeHeadline": format!("Merge pull request #{number} from ianwijma/sandbox"),
                    "squashHeadline": format!("{title} (#{number})"),
                    "rebaseHeadline": "",
                    "mergeBody": "ianwijma/sandbox",
                    "squashBody": squash_body,
                    "rebaseBody": "",
                    "commits": {"nodes": []}
                });
                respond(
                    200,
                    &json!({"data": {"rateLimit": rate_limit(4974), "repository": {
                        "mergeCommitAllowed": true, "squashMergeAllowed": true, "rebaseMergeAllowed": false,
                        "deleteBranchOnMerge": false, "viewerDefaultMergeMethod": "SQUASH",
                        "pullRequest": pr
                    }}}),
                    4974,
                )
            });
        })
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_sizes_are_modest_and_counted() {
        let f1 = files_pr1();
        assert_eq!(f1.len(), 12);
        let lines: usize = f1
            .iter()
            .filter_map(|f| f.patch.as_deref())
            .map(|p| p.lines().count())
            .sum();
        assert!(lines < 1000, "{lines} patch lines");
        let (a, d) = count_changes("@@ -1 +1 @@\n-a\n+b\n+c");
        assert_eq!((a, d), (2, 1));
    }

    #[test]
    fn file_sides_agree_outside_the_hunks() {
        let old = file_content(
            "0000000000000000000000000000000000000000",
            "crates/server/src/lib.rs",
        )
        .unwrap();
        let new = file_content(PR1_HEAD, "crates/server/src/lib.rs").unwrap();
        let (o, n): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
        // Hunk 2 of the patch: `-119,6 +122,7`; its first context line sits at those lines.
        assert_eq!(o[118], n[121]);
        // Hunk 1: the blank context line 30, then the added doc comment on line 31.
        assert_eq!(n[29], "");
        assert!(n[30].starts_with("/// How long"));
        assert_eq!(n.len() - o.len(), 3 + 1 + 1 + 14);
        assert!(file_content(PR1_HEAD, "nope.rs").is_none());
    }

    #[test]
    fn fail_once_fires_once_for_its_pr() {
        assert_eq!(
            parse_fail_once("ianwijma/prr-sandbox#1:502"),
            Some(("ianwijma/prr-sandbox#1".to_owned(), 502))
        );
        assert_eq!(parse_fail_once("nope"), None);
        let fault: FailOnce = Arc::new(Mutex::new(parse_fail_once("ianwijma/prr-sandbox#1:500")));
        assert_eq!(take_fault(&fault, Some(PR2_NODE_ID)), None);
        assert_eq!(take_fault(&fault, Some(PR1_NODE_ID)), Some(500));
        assert_eq!(take_fault(&fault, Some(PR1_NODE_ID)), None);
    }

    #[test]
    fn big_patch_has_line_4000() {
        let p = big_patch(5000);
        assert!(p.starts_with("@@ -0,0 +1,5000 @@\n+pub const ROW_0001"));
        assert_eq!(p.lines().count(), 5001);
        assert!(p.contains("ROW_4000"));
    }

    #[test]
    fn detail_counts_follow_the_files() {
        let d = detail_node("ianwijma/prr-sandbox#1").unwrap();
        assert_eq!(d["changedFiles"], 12);
        assert!(d["additions"].as_u64().unwrap() > 100);
        let d2 = detail_node("ianwijma/prr-sandbox#2").unwrap();
        assert_eq!(d2["changedFiles"], 3200);
        assert!(detail_node("nope/nope#1").is_none());
        assert!(detail_node("ianwijma/prr-sandbox#3").is_some());
    }
}
