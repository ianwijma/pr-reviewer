//! Fixtures and the in-memory write state of the fake Bitbucket.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use super::{MANY_FILES, VIEWER_ACCOUNT_ID, VIEWER_NICKNAME, VIEWER_UUID};

const USER: &str = include_str!("../../fixtures/bitbucket/user.json");
const WORKSPACES: &str = include_str!("../../fixtures/bitbucket/workspaces.json");
const REPOS: &str = include_str!("../../fixtures/bitbucket/repos.json");
const PR_API_1: &str = include_str!("../../fixtures/bitbucket/prs/api_1.json");
const PR_API_2: &str = include_str!("../../fixtures/bitbucket/prs/api_2.json");
const PR_API_3: &str = include_str!("../../fixtures/bitbucket/prs/api_3.json");
const PR_API_4: &str = include_str!("../../fixtures/bitbucket/prs/api_4.json");
const PR_WEB_1: &str = include_str!("../../fixtures/bitbucket/prs/web_1.json");
const COMMENTS_API_1: &str = include_str!("../../fixtures/bitbucket/comments/api_1.json");
const TASKS_API_1: &str = include_str!("../../fixtures/bitbucket/tasks/api_1.json");
const STATUSES_API_1: &str = include_str!("../../fixtures/bitbucket/statuses/api_1.json");
const COMMITS_API_1: &str = include_str!("../../fixtures/bitbucket/commits/api_1.json");
const DIFFSTAT_API_1: &str = include_str!("../../fixtures/bitbucket/diffstat/api_1.json");
const DIFFSTAT_WEB_1: &str = include_str!("../../fixtures/bitbucket/diffstat/web_1.json");
const DIFFSTAT_SINCE: &str = include_str!("../../fixtures/bitbucket/diffstat/since_view.json");

/// Per-file patches by path.
const PATCHES: [(&str, &str); 5] = [
    (
        "src/auth/refresh.rs",
        include_str!("../../fixtures/bitbucket/patches/src_auth_refresh_rs.patch"),
    ),
    (
        "src/auth/session.rs",
        include_str!("../../fixtures/bitbucket/patches/src_auth_session_rs.patch"),
    ),
    (
        "README.md",
        include_str!("../../fixtures/bitbucket/patches/README_md.patch"),
    ),
    (
        "src/util/mod.rs",
        include_str!("../../fixtures/bitbucket/patches/src_util_rs.patch"),
    ),
    (
        "docs/old-notes.md",
        include_str!("../../fixtures/bitbucket/patches/docs_old-notes_md.patch"),
    ),
];

/// Fixed clock of every write.
pub(crate) const NOW: &str = "2026-12-09T12:00:00.000000+00:00";
/// Commit date of every commit unless a test sets another one: before every fixture verdict.
pub(crate) const DEFAULT_COMMIT_DATE: &str = "2026-12-01T09:00:00+00:00";

fn parse(s: &str) -> Value {
    serde_json::from_str(s).expect("fixture is valid JSON")
}

fn list(s: &str) -> Vec<Value> {
    match parse(s) {
        Value::Array(v) => v,
        _ => panic!("fixture is a JSON array"),
    }
}

pub(crate) fn viewer() -> Value {
    parse(USER)
}

/// The viewer as the small user object inside comments and participants.
pub(crate) fn viewer_ref() -> Value {
    json!({
        "type": "user",
        "display_name": "Prr Tester",
        "nickname": VIEWER_NICKNAME,
        "uuid": VIEWER_UUID,
        "account_id": VIEWER_ACCOUNT_ID,
    })
}

/// The people of the fixtures: the viewer and the PR authors (`alice`, `bob`, `carol`).
pub(crate) fn users() -> Vec<Value> {
    [
        ("0001", "prr-tester", "Prr Tester"),
        ("0002", "alice-author", "Alice Author"),
        ("0003", "bob-builder", "Bob Builder"),
        ("0004", "carol-checker", "Carol Checker"),
    ]
    .iter()
    .map(|(n, nick, name)| {
        json!({
            "type": "user",
            "uuid": format!("{{11111111-aaaa-4bbb-8ccc-00000000{n}}}"),
            "account_id": format!("712020:11111111-aaaa-4bbb-8ccc-00000000{n}"),
            "nickname": nick,
            "display_name": name,
            "links": { "avatar": { "href": format!("https://avatar.invalid/{nick}.png") } },
        })
    })
    .collect()
}

pub(crate) fn workspaces() -> Vec<Value> {
    list(WORKSPACES)
}

pub(crate) fn repos() -> Vec<Value> {
    list(REPOS)
}

/// The two canned repo slugs.
pub(crate) fn repo_known(slug: &str) -> bool {
    repos().iter().any(|r| r["slug"] == slug)
}

/// The patch of one file, `None` when there is no fixture for the path.
pub(crate) fn patch_fixture(path: &str) -> Option<&'static str> {
    PATCHES.iter().find(|(p, _)| *p == path).map(|(_, s)| *s)
}

/// A made-up patch for a generated file (`api#3`).
pub(crate) fn synthetic_patch(path: &str) -> String {
    format!(
        "diff --git a/{path} b/{path}\nindex 1111111..2222222 100644\n--- a/{path}\n+++ b/{path}\n@@ -1 +1,2 @@\n-old line\n+new line\n+extra line\n"
    )
}

/// What the commit endpoint answers for a short hash: the short hash padded with zeros.
pub(crate) fn expand_hash(short: &str) -> String {
    if short.len() >= 40 {
        short.to_owned()
    } else {
        format!("{short}{}", "0".repeat(40 - short.len()))
    }
}

/// Diffstat of a path-changing "since last view" request (two arbitrary commits).
pub(crate) fn since_view_diffstat() -> Vec<Value> {
    list(DIFFSTAT_SINCE)
}

pub(crate) fn entry(status: &str, added: u64, removed: u64, path: &str) -> Value {
    let side = json!({ "path": path, "escaped_path": path, "type": "commit_file" });
    json!({
        "type": "diffstat", "status": status, "lines_added": added, "lines_removed": removed,
        "old": side, "new": side,
    })
}

/// `api#3`: `MANY_FILES` entries, the last one a `merge conflict`.
fn many_files() -> Vec<Value> {
    let mut v: Vec<Value> = (0..MANY_FILES - 1)
        .map(|i| entry("modified", 2, 1, &format!("src/handlers/h{i:03}.rs")))
        .collect();
    v.push(entry("merge conflict", 0, 0, "src/handlers/conflict.rs"));
    v
}

pub(crate) struct PrData {
    pub pr: Value,
    pub comments: Vec<Value>,
    pub tasks: Vec<Value>,
    pub statuses: Vec<Value>,
    pub commits: Vec<Value>,
    pub diffstat: Vec<Value>,
    /// Activity feed entries, oldest first (the route serves them newest first).
    pub activity: Vec<Value>,
}

impl PrData {
    fn new(pr: &str) -> Self {
        let pr = parse(pr);
        let mut d = Self {
            pr,
            comments: Vec::new(),
            tasks: Vec::new(),
            statuses: Vec::new(),
            commits: Vec::new(),
            diffstat: Vec::new(),
            activity: Vec::new(),
        };
        // Opening the PR is its first `update` entry.
        let hash = d.pr["source"]["commit"]["hash"].clone();
        d.activity.push(json!({
            "update": {
                "state": "OPEN",
                "source": { "commit": { "type": "commit", "hash": hash } },
                "date": d.pr["created_on"].clone(),
            }
        }));
        d
    }

    /// Append an activity entry dated one second after the one before it (strictly increasing,
    /// within the fake's fixed "now" minute).
    pub fn record_activity(&mut self, kind: &str, mut entry: Value) {
        let n = self.activity.len();
        entry["date"] = json!(format!("2026-12-09T12:00:{:02}.000000+00:00", n % 60));
        self.activity.push(json!({ kind: entry }));
    }

    /// The PR with live counts.
    pub fn view(&self) -> Value {
        let mut pr = self.pr.clone();
        pr["comment_count"] = json!(
            self.comments
                .iter()
                .filter(|c| c["deleted"] != true)
                .count()
        );
        pr["task_count"] = json!(self.tasks.len());
        pr
    }

    pub fn next_comment_id(&self) -> u64 {
        self.comments
            .iter()
            .filter_map(|c| c["id"].as_u64())
            .max()
            .unwrap_or(0)
            + 1
    }

    pub fn next_task_id(&self) -> u64 {
        self.tasks
            .iter()
            .filter_map(|t| t["id"].as_u64())
            .max()
            .unwrap_or(0)
            + 1
    }
}

/// One successful write, for assertions.
#[derive(Clone, Debug)]
pub struct WriteRecord {
    pub method: String,
    /// Path (without `/2.0`) and query.
    pub path: String,
    /// JSON body, `null` when there was none.
    pub body: Value,
}

/// A merge started with `async=true`: repo, PR id, polls left that answer `PENDING`.
pub(crate) struct MergeTask {
    pub repo: String,
    pub id: u64,
    pub pending_left: u32,
    pub strategy: Option<String>,
}

pub(crate) struct State {
    /// By `(repo slug, PR id)`.
    pub prs: BTreeMap<(String, u64), PrData>,
    pub writes: Vec<WriteRecord>,
    pub attempts: u32,
    pub fail_in: Option<u32>,
    /// Countdown to the write whose answer is lost (applied, then `504`).
    pub lose_in: Option<u32>,
    /// `Some(None)` = 429 without `Retry-After`.
    pub rate_limit: Option<Option<u64>>,
    pub near_limit: bool,
    pub file_comments: bool,
    pub merge_polls: u32,
    /// Status every merge task-status poll answers (the merge itself is still accepted).
    pub merge_poll_status: Option<u16>,
    pub merge_tasks: HashMap<String, MergeTask>,
    pub next_merge_task: u64,
    /// Answer `GET .../activity` with `500`.
    pub activity_fails: bool,
    /// Requests to `GET .../activity` so far (failed ones count).
    pub activity_calls: u32,
    /// Page size of the activity feed when the request names none (default 10).
    pub activity_pagelen: usize,
    /// Serve the activity feed oldest first (a wrong order, for tests).
    pub activity_oldest_first: bool,
    /// Author ids (UUID or `account_id`) whose `/workspaces/{ws}/pullrequests/{id}` call answers
    /// this status.
    pub author_fails: HashMap<String, u16>,
    /// Author ids whose per-author call answers `429` (with this `Retry-After`, when given).
    pub author_rate_limits: HashMap<String, Option<u64>>,
    /// Ids of the `/workspaces/{ws}/pullrequests/{id}` calls so far (failed ones count).
    pub author_calls: Vec<String>,
    /// Workspace slug of each of those calls, in the same order.
    pub author_call_workspaces: Vec<String>,
    /// Page size forced on the per-author PR calls, whatever `pagelen` asks (for paging tests).
    pub author_page_cap: Option<usize>,
    /// Requests to `GET /workspaces/{ws}/members` so far.
    pub members_calls: u32,
    /// Synthetic workspaces `ws-01..` with `(slug, repo count)`, listed after the fixture one.
    pub extra_workspaces: Vec<(String, usize)>,
    /// Workspaces whose `GET /repositories/{ws}` answers this status; `Some(n)` = the next `n`
    /// calls only, then it works.
    pub failing_workspaces: Vec<(String, u16, Option<u32>)>,
    /// `GET /repositories/{ws}` calls so far: workspace and raw query, failed ones count.
    pub repo_list_calls: Vec<(String, String)>,
}

/// Synthetic repo `repo-001..` of a synthetic workspace.
pub(crate) fn synthetic_repo(ws: &str, i: usize) -> Value {
    let slug = format!("repo-{i:03}");
    json!({
        "type": "repository",
        "slug": slug,
        "name": slug,
        "full_name": format!("{ws}/{slug}"),
        "is_private": i.is_multiple_of(2),
        "workspace": { "slug": ws },
    })
}

impl State {
    /// `/user/workspaces` rows: the fixture one, or the synthetic ones when there are any.
    pub(crate) fn workspace_rows(&self) -> Vec<Value> {
        if self.extra_workspaces.is_empty() {
            return workspaces();
        }
        self.extra_workspaces
            .iter()
            .map(|(slug, _)| {
                json!({ "type": "workspace_access", "workspace": { "type": "workspace", "slug": slug, "name": slug } })
            })
            .collect()
    }

    /// Repos of a workspace, `None` for an unknown one.
    pub(crate) fn workspace_repos(&self, ws: &str) -> Option<Vec<Value>> {
        if ws == super::WORKSPACE {
            return Some(repos());
        }
        let (_, n) = self.extra_workspaces.iter().find(|(s, _)| s == ws)?;
        Some((1..=*n).map(|i| synthetic_repo(ws, i)).collect())
    }

    pub fn seed() -> Self {
        let mut api1 = PrData::new(PR_API_1);
        api1.comments = list(COMMENTS_API_1);
        api1.tasks = list(TASKS_API_1);
        api1.statuses = list(STATUSES_API_1);
        api1.commits = list(COMMITS_API_1);
        api1.diffstat = list(DIFFSTAT_API_1);
        let mut api3 = PrData::new(PR_API_3);
        api3.diffstat = many_files();
        let mut web1 = PrData::new(PR_WEB_1);
        web1.diffstat = list(DIFFSTAT_WEB_1);
        let mut prs = BTreeMap::new();
        prs.insert(("api".to_owned(), 1), api1);
        prs.insert(("api".to_owned(), 2), PrData::new(PR_API_2));
        prs.insert(("api".to_owned(), 3), api3);
        prs.insert(("api".to_owned(), 4), PrData::new(PR_API_4));
        prs.insert(("web".to_owned(), 1), web1);
        Self {
            prs,
            writes: Vec::new(),
            attempts: 0,
            fail_in: None,
            lose_in: None,
            rate_limit: None,
            near_limit: false,
            file_comments: true,
            merge_polls: 1,
            merge_poll_status: None,
            merge_tasks: HashMap::new(),
            next_merge_task: 1,
            activity_fails: false,
            activity_calls: 0,
            activity_pagelen: 10,
            activity_oldest_first: false,
            author_fails: HashMap::new(),
            author_rate_limits: HashMap::new(),
            author_calls: Vec::new(),
            author_call_workspaces: Vec::new(),
            author_page_cap: None,
            members_calls: 0,
            extra_workspaces: Vec::new(),
            failing_workspaces: Vec::new(),
            repo_list_calls: Vec::new(),
        }
    }
}
