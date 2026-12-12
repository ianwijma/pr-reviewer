//! Contract tests of the review read side: `GitHubAdapter` against the fake
//! GitHub and the testkit review fixtures (M2 spec T2).

use std::sync::{Arc, Mutex};

use httpmock::{HttpMockRequest, HttpMockResponse, Method, MockServer};
use prr_core::model::{
    CheckKind, CheckState, DiffSide, FileDiff, FileStatus, Forge, Mergeable, NoiseKind, PrRef,
    ReviewDecision, ReviewerState, ViewedState,
};
use prr_forge::{ForgeAdapter, ForgeError};
use prr_github::{GitHubAdapter, GitHubClient, NoSleepClock};
use prr_testkit::review::{
    BIG_FILE, PR1_DIVERGED_SHA, PR1_HEAD, PR1_NODE_ID, PR1_REVIEWED_SHA, PR2_CHANGED_FILES,
    TRUNCATED_FILE, detail_node,
};
use prr_testkit::{CLASSIC_TOKEN, FakeGitHub, RESET_EPOCH};
use serde_json::{Value, json};

fn adapter(base: &str) -> GitHubAdapter {
    let client =
        GitHubClient::with_clock(Some(base), CLASSIC_TOKEN, Arc::new(NoSleepClock::default()))
            .unwrap();
    GitHubAdapter::new(client)
}

fn pr_ref(owner: &str, repo: &str, number: u32) -> PrRef {
    PrRef {
        forge: Forge::Github,
        host: "github.com".into(),
        owner: owner.into(),
        repo: repo.into(),
        number,
    }
}

fn sandbox(number: u32) -> PrRef {
    pr_ref("ianwijma", "prr-sandbox", number)
}

fn resp(body: Value) -> HttpMockResponse {
    HttpMockResponse::builder()
        .status(200)
        .header("content-type", "application/json")
        .header("x-ratelimit-limit", "5000")
        .header("x-ratelimit-remaining", "4000")
        .header("x-ratelimit-reset", RESET_EPOCH)
        .body(body.to_string())
        .build()
}

fn file<'a>(files: &'a [FileDiff], path: &str) -> &'a FileDiff {
    files
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("no file {path}"))
}

// ---- detail ----

#[tokio::test]
async fn detail_maps_header_reviewers_threads_and_comments() {
    let fake = FakeGitHub::start().await;
    let a = adapter(&fake.base_url());
    let d = a.get_pr(&sandbox(1)).await.unwrap();

    assert_eq!(d.node_id, PR1_NODE_ID);
    assert_eq!(d.viewer, "ianwijma");
    assert_eq!(d.head_sha, PR1_HEAD);
    assert_eq!(d.base_sha, "0".repeat(40));
    assert_eq!(d.head_ref, "m2-review-screen");
    assert_eq!(d.base_ref, "main");
    assert_eq!(d.mergeable, Mergeable::Mergeable);
    assert_eq!(d.merge_state, "blocked");
    assert_eq!(d.review_decision, Some(ReviewDecision::ReviewRequired));
    assert_eq!(d.changed_files, 12);
    assert_eq!(d.url, "https://github.com/ianwijma/prr-sandbox/pull/1");
    assert!(d.body.contains("Closes #7"));
    assert_eq!(d.summary.pr_key, "github:github.com/ianwijma/prr-sandbox#1");
    assert_eq!(d.summary.title, "Small change: two files");
    assert_eq!(d.summary.files_count, 12);
    assert!(d.summary.additions + d.summary.deletions > 100);

    // Reviewers: latest review state, requested only without a review.
    let r: Vec<_> = d
        .reviewers
        .iter()
        .map(|r| (r.login.as_str(), r.state, r.is_me))
        .collect();
    assert_eq!(
        r,
        vec![
            ("ianwijma", ReviewerState::Commented, true),
            ("alice", ReviewerState::Approved, false),
            ("bob", ReviewerState::Requested, false),
            ("core-reviewers", ReviewerState::Requested, false),
        ]
    );

    // Reviews, interdiff base, commits, linked issue.
    assert_eq!(d.reviews.len(), 2);
    assert_eq!(d.reviews[0].author, "ianwijma");
    assert_eq!(d.reviews[0].state, ReviewerState::Commented);
    assert_eq!(d.reviews[1].state, ReviewerState::Approved);
    assert_eq!(d.my_last_review_sha.as_deref(), Some(PR1_REVIEWED_SHA));
    assert_eq!(d.commits.len(), 3);
    assert_eq!(d.commits[2].oid, PR1_HEAD);
    assert_eq!(d.commits[2].author, "Ian", "falls back to the git name");
    assert_eq!(d.commits[0].author, "ianwijma");
    assert_eq!(d.linked_issues.len(), 1);
    assert_eq!(d.linked_issues[0].number, 7);
    assert_eq!(d.linked_issues[0].state, "open");

    // PR comments.
    assert_eq!(d.comments.len(), 3);
    assert!(!d.comments[0].is_mine && !d.comments[0].has_disclosure);
    assert!(d.comments[1].is_mine && d.comments[1].has_disclosure);
    assert!(d.comments[1].edited_at.is_some());
    assert!(d.comments[2].author.is_bot);
    assert!(d.comments[2].url.contains("issuecomment"));

    // Threads: two open (one multi-line), one resolved, one outdated.
    assert_eq!(d.threads.len(), 4);
    let t = |p: &str| d.threads.iter().find(|t| t.path == p).unwrap();
    let t1 = t("crates/server/src/lib.rs");
    assert_eq!(
        (t1.line, t1.start_line, t1.side),
        (Some(32), None, DiffSide::Right)
    );
    assert_eq!(t1.comments.len(), 2);
    assert!(t1.comments[1].is_mine);
    assert!(!t1.resolved && !t1.outdated);
    let t2 = t("crates/server/src/sync.rs");
    assert_eq!((t2.start_line, t2.line), (Some(76), Some(79)));
    let t3 = t("docs/decisions.md");
    assert!(t3.resolved && t3.line == Some(92));
    let t4 = t("web/src/pages/inbox/InboxPage.tsx");
    assert!(t4.outdated && !t4.resolved);
    assert_eq!((t4.line, t4.original_line), (None, Some(64)));
}

#[tokio::test]
async fn detail_maps_check_states_and_required() {
    let fake = FakeGitHub::start().await;
    let a = adapter(&fake.base_url());
    let d = a.get_pr(&sandbox(1)).await.unwrap();
    assert_eq!(d.checks.len(), 7);
    let count = |s: CheckState| d.checks.iter().filter(|c| c.state == s).count();
    assert_eq!(count(CheckState::Fail), 1);
    assert_eq!(count(CheckState::Pending), 1);
    assert_eq!(count(CheckState::Pass), 4, "3 check runs and the status");
    assert_eq!(count(CheckState::Skipped), 1);
    let failing = d
        .checks
        .iter()
        .find(|c| c.state == CheckState::Fail)
        .unwrap();
    assert_eq!(failing.name, "test (ubuntu-latest)");
    assert!(failing.required);
    assert_eq!(failing.kind, CheckKind::CheckRun);
    assert_eq!(failing.workflow.as_deref(), Some("CI"));
    assert!(failing.started_at.is_some() && failing.completed_at.is_some());
    assert!(failing.url.as_deref().unwrap().contains("/actions/runs/"));
    let pending = d
        .checks
        .iter()
        .find(|c| c.state == CheckState::Pending)
        .unwrap();
    assert!(!pending.required && pending.completed_at.is_none());
    let status = d
        .checks
        .iter()
        .find(|c| c.kind == CheckKind::Status)
        .unwrap();
    assert_eq!(status.name, "license/cla");
    assert_eq!(status.state, CheckState::Pass);
    assert!(status.workflow.is_none());
}

#[tokio::test]
async fn detail_updates_the_budget_and_reports_missing_prs() {
    let fake = FakeGitHub::start().await;
    let a = adapter(&fake.base_url());
    assert!(a.budget().is_none());
    a.get_pr(&sandbox(1)).await.unwrap();
    assert_eq!(a.budget().unwrap().remaining, 4980);

    assert!(matches!(
        a.get_pr(&sandbox(99)).await,
        Err(ForgeError::NotFound)
    ));
    // Names that cannot be URL path parts never reach the server.
    assert!(matches!(
        a.list_files(&pr_ref("a/b", "c", 1), "x").await,
        Err(ForgeError::NotFound)
    ));
}

#[tokio::test]
async fn detail_of_a_pr_without_fixture_threads_is_empty_but_valid() {
    let fake = FakeGitHub::start().await;
    let a = adapter(&fake.base_url());
    let d = a.get_pr(&sandbox(3)).await.unwrap();
    assert!(d.threads.is_empty() && d.checks.is_empty() && d.reviewers.is_empty());
    assert_eq!(d.my_last_review_sha, None);
    assert_eq!(d.mergeable, Mergeable::Unknown);
    assert_eq!(a.list_files(&sandbox(3), "x").await.unwrap().len(), 0);
}

#[tokio::test]
async fn detail_pages_review_threads() {
    let server = MockServer::start_async().await;
    let mut node = detail_node("ianwijma/prr-sandbox#1").unwrap();
    node["reviewThreads"]["pageInfo"] = json!({"hasNextPage": true, "endCursor": "cur1"});
    let extra = node["reviewThreads"]["nodes"][0].clone();
    let mut extra = extra;
    extra["id"] = json!("PRRT_extra");
    extra["path"] = json!("extra.rs");
    let cursors = Arc::new(Mutex::new(Vec::<Value>::new()));
    let seen = cursors.clone();
    server
        .mock_async(move |when, then| {
            when.method(Method::POST).path("/graphql");
            then.respond_with(move |req: &HttpMockRequest| {
                let body: Value = serde_json::from_str(&req.body_string()).unwrap();
                let q = body["query"].as_str().unwrap();
                if q.contains("query ViewerLogin") {
                    resp(json!({"data": {"viewer": {"login": "ianwijma"}}}))
                } else if q.contains("query PrThreadsPage(") {
                    seen.lock()
                        .unwrap()
                        .push(body["variables"]["after"].clone());
                    resp(
                        json!({"data": {"repository": {"pullRequest": {"reviewThreads": {
                            "pageInfo": {"hasNextPage": false, "endCursor": null},
                            "nodes": [extra.clone()]
                        }}}}}),
                    )
                } else {
                    resp(json!({"data": {
                        "viewer": {"login": "ianwijma"},
                        "repository": {"pullRequest": node.clone()}
                    }}))
                }
            });
        })
        .await;
    let d = adapter(&server.base_url())
        .get_pr(&sandbox(1))
        .await
        .unwrap();
    assert_eq!(d.threads.len(), 5);
    assert_eq!(d.threads[4].path, "extra.rs");
    assert_eq!(*cursors.lock().unwrap(), vec![json!("cur1")]);
}

// ---- files ----

#[tokio::test]
async fn files_carry_noise_binary_truncated_and_viewed() {
    let fake = FakeGitHub::start().await;
    let a = adapter(&fake.base_url());
    let files = a.list_files(&sandbox(1), PR1_HEAD).await.unwrap();
    assert_eq!(files.len(), 12);

    let by = |p: &str| file(&files, p);
    assert_eq!(by("Cargo.lock").noise, Some(NoiseKind::Lockfile));
    assert_eq!(by("web/pnpm-lock.yaml").noise, Some(NoiseKind::Lockfile));
    assert_eq!(
        by("web/src/generated/Settings.ts").noise,
        Some(NoiseKind::Generated)
    );
    let rename = by("docs/spikes/names.md");
    assert_eq!(rename.status, FileStatus::Renamed);
    assert_eq!(rename.noise, Some(NoiseKind::Rename));
    assert_eq!(rename.old_path.as_deref(), Some("docs/research/names.md"));
    assert!(rename.patch.is_none() && !rename.binary && !rename.truncated);
    let moved = by("web/src/keys/ui.tsx");
    assert_eq!(moved.status, FileStatus::Renamed);
    assert_eq!(moved.noise, None, "a rename with changes is not noise");
    assert!(moved.patch.is_some() && moved.additions + moved.deletions > 0);
    let png = by("spikes/diff-viewer/screenshots/small-annotation.png");
    assert!(png.binary && !png.truncated && png.patch.is_none());
    assert_eq!(png.status, FileStatus::Added);

    // Whitespace-only is not noise on the server (the client decides).
    let ws = by("crates/core/src/paths.rs");
    assert_eq!((ws.additions, ws.deletions), (3, 3));
    assert_eq!(ws.noise, None);
    let md = by("docs/decisions.md");
    assert_eq!((md.additions, md.deletions), (1, 0));
    assert!(
        md.patch
            .as_deref()
            .unwrap()
            .starts_with("@@ -89,3 +89,4 @@")
    );
    assert!(md.blob_sha.is_some());
    assert!(files.iter().all(|f| !f.is_test));

    // Viewed state from GraphQL by path.
    assert_eq!(by("docs/decisions.md").viewed, ViewedState::Viewed);
    assert_eq!(
        by("crates/server/src/lib.rs").viewed,
        ViewedState::Dismissed
    );
    assert_eq!(by("Cargo.lock").viewed, ViewedState::Unviewed);
}

#[tokio::test]
async fn files_of_the_large_pr_flag_the_missing_patch() {
    let fake = FakeGitHub::start().await;
    let a = adapter(&fake.base_url());
    let files = a.list_files(&sandbox(2), "x").await.unwrap();
    assert_eq!(files.len(), 3);
    let big = file(&files, BIG_FILE);
    assert_eq!((big.additions, big.deletions), (5000, 0));
    let patch = big.patch.as_deref().unwrap();
    assert_eq!(patch.lines().count(), 5001);
    assert!(!big.truncated && !big.binary);
    let trunc = file(&files, TRUNCATED_FILE);
    assert!(trunc.truncated && trunc.patch.is_none() && !trunc.binary);
    assert_eq!(trunc.additions + trunc.deletions, 4000);

    let d = a.get_pr(&sandbox(2)).await.unwrap();
    assert_eq!(d.changed_files, PR2_CHANGED_FILES);
    assert_eq!(d.threads.len(), 1);
    assert_eq!(d.threads[0].line, Some(4000));
}

/// A GitHub with `n` files on the REST list (100 per page, `page` honoured)
/// and a viewed-files answer taken from `viewed` (page by cursor).
async fn paged_files_server(n: usize, viewed_pages: Vec<Value>) -> (MockServer, Arc<Mutex<usize>>) {
    let server = MockServer::start_async().await;
    let rest_calls = Arc::new(Mutex::new(0usize));
    let c = rest_calls.clone();
    server
        .mock_async(move |when, then| {
            when.method(Method::GET).path("/repos/o/r/pulls/5/files");
            then.respond_with(move |req: &HttpMockRequest| {
                *c.lock().unwrap() += 1;
                let page: usize = req
                    .query_params()
                    .iter()
                    .find(|(k, _)| k == "page")
                    .and_then(|(_, v)| v.parse().ok())
                    .unwrap();
                let from = (page - 1) * 100;
                let items: Vec<Value> = (from..n.min(from + 100))
                    .map(|i| {
                        json!({"filename": format!("src/f{i:04}.rs"), "status": "modified",
                           "additions": 1, "deletions": 0, "changes": 1,
                           "patch": "@@ -1 +1 @@\n-a\n+b"})
                    })
                    .collect();
                resp(Value::Array(items))
            });
        })
        .await;
    server
        .mock_async(move |when, then| {
            when.method(Method::POST).path("/graphql");
            then.respond_with(move |req: &HttpMockRequest| {
                let body: Value = serde_json::from_str(&req.body_string()).unwrap();
                let after = body["variables"]["after"].as_str();
                let page = match after {
                    None => 0,
                    Some(c) => c.trim_start_matches('c').parse::<usize>().unwrap(),
                };
                resp(json!({"data": {"repository": {"pullRequest": {"files":
                    viewed_pages.get(page).cloned().unwrap_or(json!({
                        "pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": []}))
                }}}}))
            });
        })
        .await;
    (server, rest_calls)
}

#[tokio::test]
async fn files_stop_on_a_short_page() {
    let (server, calls) = paged_files_server(150, vec![]).await;
    let files = adapter(&server.base_url())
        .list_files(&pr_ref("o", "r", 5), "x")
        .await
        .unwrap();
    assert_eq!(files.len(), 150);
    assert_eq!(*calls.lock().unwrap(), 2);
}

#[tokio::test]
async fn files_are_capped_at_3000_in_30_pages() {
    let (server, calls) = paged_files_server(5000, vec![]).await;
    let files = adapter(&server.base_url())
        .list_files(&pr_ref("o", "r", 5), "x")
        .await
        .unwrap();
    assert_eq!(files.len(), 3000);
    assert_eq!(*calls.lock().unwrap(), 30);
}

#[tokio::test]
async fn viewed_state_is_paged_by_cursor_and_merged_by_path() {
    let pages = vec![
        json!({"pageInfo": {"hasNextPage": true, "endCursor": "c1"},
               "nodes": [{"path": "src/f0000.rs", "viewerViewedState": "VIEWED"}]}),
        json!({"pageInfo": {"hasNextPage": false, "endCursor": null},
               "nodes": [{"path": "src/f0001.rs", "viewerViewedState": "DISMISSED"}]}),
    ];
    let (server, _) = paged_files_server(3, pages).await;
    let files = adapter(&server.base_url())
        .list_files(&pr_ref("o", "r", 5), "x")
        .await
        .unwrap();
    assert_eq!(files[0].viewed, ViewedState::Viewed);
    assert_eq!(files[1].viewed, ViewedState::Dismissed);
    assert_eq!(files[2].viewed, ViewedState::Unviewed);
}

// ---- compare ----

#[tokio::test]
async fn compare_lists_the_files_since_a_commit() {
    let fake = FakeGitHub::start().await;
    let a = adapter(&fake.base_url());
    let (files, status) = a
        .compare(&sandbox(1), PR1_REVIEWED_SHA, PR1_HEAD)
        .await
        .unwrap();
    assert_eq!(status, "ahead");
    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        vec!["crates/server/src/sync.rs", "web/src/pages/inbox/Row.tsx"]
    );
    assert!(files.iter().all(|f| f.viewed == ViewedState::Unviewed));
    assert!(files.iter().all(|f| f.patch.is_some()));
    // A smaller patch than the one of the whole PR.
    let all = a.list_files(&sandbox(1), PR1_HEAD).await.unwrap();
    assert!(
        file(&files, "crates/server/src/sync.rs").additions
            < file(&all, "crates/server/src/sync.rs").additions
    );

    let (_, status) = a
        .compare(&sandbox(1), PR1_DIVERGED_SHA, PR1_HEAD)
        .await
        .unwrap();
    assert_eq!(status, "diverged");
}

#[tokio::test]
async fn compare_with_an_unknown_commit_is_not_found() {
    let fake = FakeGitHub::start().await;
    let a = adapter(&fake.base_url());
    let gone = "f".repeat(40);
    assert!(matches!(
        a.compare(&sandbox(1), &gone, PR1_HEAD).await,
        Err(ForgeError::NotFound)
    ));
    // Anything that is not a plain sha never reaches the server.
    assert!(matches!(
        a.compare(&sandbox(1), "../etc", PR1_HEAD).await,
        Err(ForgeError::NotFound)
    ));
}

// ---- viewed write ----

#[tokio::test]
async fn viewed_round_trip_is_stateful_across_calls() {
    let fake = FakeGitHub::start().await;
    let a = adapter(&fake.base_url());
    let pr = sandbox(1);
    let state = |files: &[FileDiff], p: &str| file(files, p).viewed;

    assert_eq!(
        a.set_viewed(&pr, PR1_NODE_ID, "Cargo.lock", true)
            .await
            .unwrap(),
        ViewedState::Viewed
    );
    let files = a.list_files(&pr, PR1_HEAD).await.unwrap();
    assert_eq!(state(&files, "Cargo.lock"), ViewedState::Viewed);
    assert_eq!(state(&files, "docs/decisions.md"), ViewedState::Viewed);

    // A dismissed file marked again is viewed; unmark clears it.
    assert_eq!(
        a.set_viewed(&pr, PR1_NODE_ID, "crates/server/src/lib.rs", true)
            .await
            .unwrap(),
        ViewedState::Viewed
    );
    assert_eq!(
        a.set_viewed(&pr, PR1_NODE_ID, "docs/decisions.md", false)
            .await
            .unwrap(),
        ViewedState::Unviewed
    );
    let files = a.list_files(&pr, PR1_HEAD).await.unwrap();
    assert_eq!(
        state(&files, "crates/server/src/lib.rs"),
        ViewedState::Viewed
    );
    assert_eq!(state(&files, "docs/decisions.md"), ViewedState::Unviewed);
    assert_eq!(state(&files, "Cargo.lock"), ViewedState::Viewed);

    // A fresh fake starts from the seed again.
    let other = FakeGitHub::start().await;
    let files = adapter(&other.base_url())
        .list_files(&pr, PR1_HEAD)
        .await
        .unwrap();
    assert_eq!(state(&files, "Cargo.lock"), ViewedState::Unviewed);
}

#[tokio::test]
async fn viewed_on_an_unknown_file_or_pr_errors() {
    let fake = FakeGitHub::start().await;
    let a = adapter(&fake.base_url());
    assert!(matches!(
        a.set_viewed(&sandbox(1), PR1_NODE_ID, "nope.rs", true)
            .await,
        Err(ForgeError::NotFound)
    ));
    assert!(matches!(
        a.set_viewed(&sandbox(1), "PR_missing", "Cargo.lock", true)
            .await,
        Err(ForgeError::NotFound)
    ));
}

#[tokio::test]
async fn bad_token_on_detail_is_token_invalid() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(Method::POST).path("/graphql");
            then.status(401)
                .json_body(json!({"message": "Bad credentials"}));
        })
        .await;
    assert!(matches!(
        adapter(&server.base_url()).get_pr(&sandbox(1)).await,
        Err(ForgeError::TokenInvalid)
    ));
}

#[tokio::test]
async fn search_answers_leave_the_shared_budget_alone() {
    let fake = FakeGitHub::start().await;
    let a = adapter(&fake.base_url());
    a.get_pr(&sandbox(1)).await.unwrap();
    let before = a.budget().unwrap();
    assert_eq!(before.remaining, 4980);
    // The fake serves the follow-up scan from `/search/issues` with the search bucket's
    // headers (limit 30, remaining 29).
    let now = jiff::Timestamp::now();
    let day = jiff::SignedDuration::from_hours(24);
    let got = a
        .list_prs_created_since(
            "ianwijma",
            "prr-sandbox",
            now.checked_sub(day).unwrap(),
            now.checked_add(day).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(got.len(), 2);
    assert_eq!(a.budget().unwrap(), before);
    // Without the resource header the path still tells search apart.
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(Method::GET).path("/search/issues");
            then.status(200)
                .header("x-ratelimit-limit", "30")
                .header("x-ratelimit-remaining", "3")
                .header("x-ratelimit-reset", RESET_EPOCH)
                .json_body(json!({"total_count": 0, "items": []}));
        })
        .await;
    let b = adapter(&server.base_url());
    b.list_prs_created_since("o", "r", now, now).await.unwrap();
    assert!(b.budget().is_none());
}

#[tokio::test]
async fn follow_up_listing_searches_the_closed_window_not_the_newest_prs() {
    let queries = Arc::new(Mutex::new(Vec::<String>::new()));
    let q = queries.clone();
    let server = MockServer::start_async().await;
    server
        .mock_async(move |when, then| {
            when.method(Method::GET).path("/search/issues");
            then.respond_with(move |req: &HttpMockRequest| {
                let query = req
                    .query_params()
                    .iter()
                    .find(|(k, _)| k == "q")
                    .map(|(_, v)| v.clone())
                    .unwrap();
                q.lock().unwrap().push(query);
                resp(json!({"total_count": 3, "items": [
                    {"number": 12, "title": "Fix #7", "body": "b",
                     "html_url": "https://github.com/o/r/pull/12",
                     "created_at": "2026-11-03T08:00:00Z"},
                    // The range is inclusive at the end: the upper bound itself is out.
                    {"number": 13, "title": "Fix #7 again", "body": "",
                     "html_url": "https://github.com/o/r/pull/13",
                     "created_at": "2026-11-15T09:00:00Z"},
                ]}))
            });
        })
        .await;
    let since = "2026-11-01T09:00:00Z".parse().unwrap();
    let until = "2026-11-15T09:00:00Z".parse().unwrap();
    let got = adapter(&server.base_url())
        .list_prs_created_since("o", "r", since, until)
        .await
        .unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].number, 12);
    let queries = queries.lock().unwrap();
    assert_eq!(queries.len(), 1, "fewer than a full page: one call");
    assert_eq!(
        queries[0],
        "repo:o/r is:pr created:2026-11-01T09:00:00Z..2026-11-15T09:00:00Z"
    );
}
