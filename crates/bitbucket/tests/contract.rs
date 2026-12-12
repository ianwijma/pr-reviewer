//! Contract tests, read side: `BitbucketAdapter` against `prr_testkit::FakeBitbucket`.

use std::sync::Arc;

use httpmock::{Method, MockServer};
use prr_bitbucket::{
    BitbucketAdapter, BitbucketClient, NoSleepClock, apply_last_reviewed, same_sha,
};
use prr_core::model::{
    CheckState, CiState, DiffSide, FileStatus, Forge, Mergeable, MyState, NoiseKind, PrRef,
    PrState, PrSummary, ReviewDecision, ReviewerState, Section, TaskState, TokenKind, ViewedState,
};
use prr_forge::{ForgeAdapter, ForgeError, InboxQuery};
use prr_testkit::FakeBitbucket;
use prr_testkit::bitbucket::{
    EMAIL, HUGE_FILE, INVALID_TOKEN, MANY_FILES, READ_ONLY_TOKEN, VALID_TOKEN, VIEWER_ACCOUNT_ID,
    WORKSPACE,
};

fn adapter_for(base: &str, token: &str) -> BitbucketAdapter {
    let clock = Arc::new(NoSleepClock::default());
    let client = BitbucketClient::with_clock(Some(base), EMAIL, token, clock).unwrap();
    BitbucketAdapter::new(client)
}

async fn setup() -> (FakeBitbucket, BitbucketAdapter) {
    let fake = FakeBitbucket::start().await;
    let a = adapter_for(&fake.base_url(), VALID_TOKEN);
    (fake, a)
}

fn pr(repo: &str, n: u32) -> PrRef {
    PrRef {
        forge: Forge::Bitbucket,
        host: "bitbucket.org".into(),
        owner: WORKSPACE.into(),
        repo: repo.into(),
        number: n,
    }
}

fn watched() -> Vec<(String, String)> {
    vec![
        (WORKSPACE.to_owned(), "api".to_owned()),
        (WORKSPACE.to_owned(), "web".to_owned()),
    ]
}

fn by_key<'a>(prs: &'a [PrSummary], key: &str) -> &'a PrSummary {
    prs.iter()
        .find(|p| p.pr_key == key)
        .unwrap_or_else(|| panic!("no {key}"))
}

// ---- viewer, token, repos, caps ----

#[tokio::test]
async fn a_slow_answer_is_a_timeout_and_a_refused_connection_is_offline() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(Method::GET);
            then.status(200)
                .delay(std::time::Duration::from_millis(1500))
                .body("{}");
        })
        .await;
    let client = BitbucketClient::with_request_timeout(
        Some(&server.base_url()),
        EMAIL,
        VALID_TOKEN,
        Arc::new(NoSleepClock::default()),
        std::time::Duration::from_millis(200),
    )
    .unwrap();
    let a = BitbucketAdapter::new(client);
    assert!(matches!(a.viewer().await, Err(ForgeError::Timeout)));

    let a = adapter_for("http://127.0.0.1:1", VALID_TOKEN);
    assert!(matches!(a.viewer().await, Err(ForgeError::Offline)));
}

#[tokio::test]
async fn viewer_and_token_test() {
    let (_f, a) = setup().await;
    let v = a.viewer().await.unwrap();
    assert_eq!(v.login, "prr-tester");
    assert_eq!(v.id, VIEWER_ACCOUNT_ID);
    assert!(v.avatar_url.is_some());

    let t = a.test_token().await.unwrap();
    assert_eq!(t.login, "prr-tester");
    assert_eq!(t.display_name.as_deref(), Some("Prr Tester"));
    assert_eq!(t.workspaces, vec![WORKSPACE]);
    assert_eq!(t.token_kind, TokenKind::ApiToken);
    assert!(t.missing_scopes.is_empty());
    assert_eq!(t.scopes_found.len(), 3);
    assert!(
        t.optional_scopes
            .iter()
            .any(|s| s.contains("write:pullrequest"))
    );
}

#[tokio::test]
async fn read_only_token_passes_the_read_test() {
    let fake = FakeBitbucket::start().await;
    let a = adapter_for(&fake.base_url(), READ_ONLY_TOKEN);
    assert!(a.test_token().await.is_ok());
}

#[tokio::test]
async fn bad_token_is_token_invalid() {
    let fake = FakeBitbucket::start().await;
    let a = adapter_for(&fake.base_url(), INVALID_TOKEN);
    assert!(matches!(
        a.test_token().await,
        Err(ForgeError::TokenInvalid)
    ));
    assert!(matches!(a.viewer().await, Err(ForgeError::TokenInvalid)));
}

#[tokio::test]
async fn test_token_names_the_failing_call_and_scope() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(Method::GET).path("/user");
            then.status(200)
                .json_body(serde_json::json!({"account_id": "a", "nickname": "n"}));
        })
        .await;
    server
        .mock_async(|when, then| {
            when.method(Method::GET).path("/user/workspaces");
            then.status(403)
                .json_body(serde_json::json!({"type": "error", "error": {"message": "no"}}));
        })
        .await;
    let a = adapter_for(&server.base_url(), "tok");
    let Err(ForgeError::TokenPermission { message }) = a.test_token().await else {
        panic!("expected TokenPermission");
    };
    assert!(message.contains("GET /user/workspaces"), "{message}");
    assert!(message.contains("read:workspace:bitbucket"), "{message}");
}

#[tokio::test]
async fn repos_are_grouped_by_workspace() {
    let (_f, a) = setup().await;
    let groups = a.list_repos().await.unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].forge, Forge::Bitbucket);
    assert_eq!(groups[0].owner, WORKSPACE);
    let names: Vec<&str> = groups[0].repos.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, vec!["api", "web"]);
    assert!(
        groups[0]
            .repos
            .iter()
            .all(|r| r.private && r.owner == WORKSPACE)
    );
}

#[tokio::test]
async fn caps_follow_the_table() {
    let (_f, a) = setup().await;
    let c = a.caps();
    assert!(c.tasks && c.pr_comment_replies);
    assert!(!c.viewed_files && !c.pending_review && !c.suggestions && !c.labels);
    assert!(!c.reopen && !c.cross_repo_search && !c.auto_merge && !c.update_branch);
    assert!(!c.reactions && !c.merge_queue && !c.atomic_review);
    assert!(!c.file_comments);
    a.set_file_comments(true);
    assert!(a.caps().file_comments);
    assert_eq!(a.forge(), Forge::Bitbucket);
}

// ---- inbox ----

#[tokio::test]
async fn inbox_sections() {
    let (_f, a) = setup().await;
    let page = a
        .list_inbox(InboxQuery {
            watched: watched(),
            viewer_login: None,
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    assert!(page.failed_sections.is_empty() && page.failed_watched.is_empty());
    assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    let b = page.budget.unwrap();
    assert!(b.estimated && b.forge == Forge::Bitbucket);

    // Merged api#4 is not open.
    assert!(
        page.prs
            .iter()
            .all(|p| p.pr_key != "bitbucket:bitbucket.org/prr-sandbox/api#4")
    );
    let api1 = by_key(&page.prs, "bitbucket:bitbucket.org/prr-sandbox/api#1");
    assert_eq!(
        api1.sections,
        vec![Section::ReviewRequested, Section::Watched]
    );
    assert_eq!(api1.my_state, MyState::New);
    assert_eq!(api1.repo, "prr-sandbox/api");
    assert_eq!(api1.author.login, "alice-author");
    assert_eq!(api1.head_sha, "a1b2c3d4e5f6");
    assert_eq!(api1.state, PrState::Open);
    assert_eq!(api1.comments_count, 9);
    assert_eq!(api1.review_decision, ReviewDecision::ChangesRequested);

    let api2 = by_key(&page.prs, "bitbucket:bitbucket.org/prr-sandbox/api#2");
    assert!(api2.draft);
    assert_eq!(api2.sections, vec![Section::Watched]);
    // api#2 comes from a fork (source repo != destination repo): external (decision 203).
    assert!(api2.external_contributor);
    assert!(!api1.external_contributor);

    // The viewer's own PR: Mine from the workspace call, Watched from the repo call.
    let web1 = by_key(&page.prs, "bitbucket:bitbucket.org/prr-sandbox/web#1");
    assert_eq!(web1.sections, vec![Section::Mine, Section::Watched]);
    assert_eq!(web1.review_decision, ReviewDecision::Approved);
}

#[tokio::test]
async fn inbox_fetches_paths_only_for_changed_heads() {
    let (_f, a) = setup().await;
    let page = a
        .list_inbox(InboxQuery {
            watched: watched(),
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    let key = "bitbucket:bitbucket.org/prr-sandbox/api#1";
    let api1 = by_key(&page.prs, key);
    let paths = api1.paths.clone().expect("diffstat paths");
    assert!(!paths.is_empty());
    assert_eq!(api1.first_time_author, None);
    assert!(page.prs.iter().all(|p| p.paths.is_some()));

    // A cached row with the same head (short or full) skips the diffstat call.
    let mut known = std::collections::HashMap::new();
    known.insert(key.to_owned(), api1.head_sha.clone());
    let page = a
        .list_inbox(InboxQuery {
            watched: watched(),
            known_heads: known,
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    assert!(by_key(&page.prs, key).paths.is_none());
    let web1 = by_key(&page.prs, "bitbucket:bitbucket.org/prr-sandbox/web#1");
    assert!(web1.paths.is_some());
}

const API1: &str = "bitbucket:bitbucket.org/prr-sandbox/api#1";

fn known_of(p: &PrSummary) -> InboxQuery {
    let mut q = InboxQuery {
        watched: watched(),
        ..InboxQuery::default()
    };
    q.known_heads.insert(p.pr_key.clone(), p.head_sha.clone());
    if let Some(h) = &p.reviewed_head {
        q.known_reviewed_heads.insert(p.pr_key.clone(), h.clone());
    }
    if let Some(s) = &p.reviewed_read_for {
        q.known_review_reads.insert(p.pr_key.clone(), s.clone());
    }
    q
}

async fn first_sync(a: &prr_bitbucket::BitbucketAdapter) -> PrSummary {
    let page = a
        .list_inbox(InboxQuery {
            watched: watched(),
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    by_key(&page.prs, API1).clone()
}

#[tokio::test]
async fn verdict_given_outside_prr_is_reviewable_again_after_a_push() {
    let (f, a) = setup().await;
    // Approved in the Bitbucket UI at the first head.
    assert!(f.approve_as_viewer("api", 1));
    let before = first_sync(&a).await;
    assert_eq!(before.my_state, MyState::Reviewed);
    assert!(same_sha(
        before.reviewed_head.as_deref().expect("reviewed head"),
        &before.head_sha
    ));
    assert!(!before.sections.contains(&Section::ChangesSinceReview));

    // Someone pushes after the approval: the head moves away from the reviewed one.
    assert!(f.push_commit("api", 1, "aabbccddeeff"));
    let page = a.list_inbox(known_of(&before)).await.unwrap();
    let after = by_key(&page.prs, API1).clone();
    assert_eq!(after.my_state, MyState::ChangedSinceReview);
    assert!(after.sections.contains(&Section::ChangesSinceReview));
    assert_eq!(after.reviewed_head, before.reviewed_head);

    // Approving the new head afterwards counts as reviewed again (a new verdict on the same
    // head: the feed is read again because the cached reviewed head is not the current one).
    assert!(f.approve_as_viewer("api", 1));
    let page = a.list_inbox(known_of(&after)).await.unwrap();
    let row = by_key(&page.prs, API1);
    assert_eq!(row.my_state, MyState::Reviewed);
    assert!(same_sha(
        row.reviewed_head.as_deref().unwrap(),
        "aabbccddeeff"
    ));
}

#[tokio::test]
async fn same_head_stays_reviewed_and_the_feed_is_read_once() {
    let (f, a) = setup().await;
    assert!(f.approve_as_viewer("api", 1));
    let first = first_sync(&a).await;
    assert_eq!(first.my_state, MyState::Reviewed);
    assert!(f.activity_calls() >= 1);

    // Same head and a cached reviewed head: no feed call for that PR (a failing feed would
    // warn about it), still reviewed.
    f.fail_activity_calls(true);
    let page = a.list_inbox(known_of(&first)).await.unwrap();
    let row = by_key(&page.prs, API1);
    assert_eq!(row.my_state, MyState::Reviewed);
    assert_eq!(row.reviewed_head, first.reviewed_head);
    assert!(!row.sections.contains(&Section::ChangesSinceReview));
    assert!(!page.warnings.iter().any(|w| w.contains("api#1")));
}

#[tokio::test]
async fn stale_pr_with_unchanged_head_and_verdict_is_not_read_again() {
    let (f, a) = setup().await;
    assert!(f.approve_as_viewer("api", 1));
    assert!(f.push_commit("api", 1, "aabbccddeeff"));
    let first = first_sync(&a).await;
    assert_eq!(first.my_state, MyState::ChangedSinceReview);
    assert!(first.reviewed_read_for.is_some());
    let calls = f.activity_calls();
    assert!(calls >= 1);

    // Same head, same verdict, cached reviewed head is not the head: no feed call.
    f.fail_activity_calls(true);
    let page = a.list_inbox(known_of(&first)).await.unwrap();
    assert_eq!(f.activity_calls(), calls);
    let row = by_key(&page.prs, API1);
    assert_eq!(row.my_state, MyState::ChangedSinceReview);
    assert_eq!(row.reviewed_head, first.reviewed_head);
    assert_eq!(row.reviewed_read_for, first.reviewed_read_for);
    assert!(page.warnings.is_empty());

    // A push moves the head: the feed is read again.
    f.fail_activity_calls(false);
    assert!(f.push_commit("api", 1, "112233445566"));
    a.list_inbox(known_of(&first)).await.unwrap();
    assert_eq!(f.activity_calls(), calls + 1);
}

#[tokio::test]
async fn oldest_first_feed_never_gives_reviewed() {
    let (f, a) = setup().await;
    f.set_activity_oldest_first(true);
    assert!(f.approve_as_viewer("api", 1));
    // Feed oldest first: update (opening), approval, update (push): the push is newer than the
    // approval and must not count as the head it applied to (that would make the stale
    // approval look like a review of the current head). No qualifying entry: unknown.
    assert!(f.push_commit("api", 1, "aabbccddeeff"));
    let row = first_sync(&a).await;
    assert!(row.reviewed_head.is_none());
}

#[tokio::test]
async fn feed_is_paged_until_both_entries_are_found() {
    let (f, a) = setup().await;
    f.set_activity_pagelen(1);
    assert!(f.approve_as_viewer("api", 1));
    // Newest first: update (push), approval, update (opening). Three one-entry pages.
    assert!(f.push_commit("api", 1, "aabbccddeeff"));
    let row = first_sync(&a).await;
    assert_eq!(row.my_state, MyState::ChangedSinceReview);
    assert!(!same_sha(
        row.reviewed_head.as_deref().expect("reviewed head"),
        "aabbccddeeff"
    ));
}

#[tokio::test]
async fn failed_activity_call_keeps_the_sync_ok_and_is_retried() {
    let (f, a) = setup().await;
    assert!(f.approve_as_viewer("api", 1));
    f.fail_activity_calls(true);
    let page = a
        .list_inbox(InboxQuery {
            watched: watched(),
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    let row = by_key(&page.prs, API1).clone();
    assert!(row.reviewed_head.is_none());
    assert_eq!(row.my_state, MyState::Reviewed);
    assert!(row.paths.is_some());
    assert!(page.warnings.iter().any(|w| w.contains("reviewed head")));
    let failed_calls = f.activity_calls();
    assert!(failed_calls >= 1);

    // Next sync with the row as cached (head known, no reviewed head): the feed is read again.
    f.fail_activity_calls(false);
    assert!(f.push_commit("api", 1, "aabbccddeeff"));
    let page = a.list_inbox(known_of(&row)).await.unwrap();
    assert!(f.activity_calls() > failed_calls);
    let row = by_key(&page.prs, API1);
    assert!(row.reviewed_head.is_some());
    assert_eq!(row.my_state, MyState::ChangedSinceReview);
}

#[tokio::test]
async fn unwatched_repos_still_give_mine() {
    let (_f, a) = setup().await;
    let page = a
        .list_inbox(InboxQuery {
            watched: vec![],
            viewer_login: None,
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(page.prs.len(), 1);
    assert_eq!(page.prs[0].sections, vec![Section::Mine]);
}

#[tokio::test]
async fn failed_repo_is_reported_and_others_stay() {
    let (_f, a) = setup().await;
    let mut w = watched();
    w.push((WORKSPACE.to_owned(), "gone".to_owned()));
    let page = a
        .list_inbox(InboxQuery {
            watched: w,
            viewer_login: None,
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(
        page.failed_watched,
        vec![(WORKSPACE.to_owned(), "gone".to_owned())]
    );
    assert!(page.warnings.iter().any(|w| w.contains("gone")));
    assert!(page.prs.iter().any(|p| p.repo == "prr-sandbox/api"));
}

#[tokio::test]
async fn rate_limit_stops_the_cycle() {
    let (f, a) = setup().await;
    f.rate_limit(Some(120));
    let r = a
        .list_inbox(InboxQuery {
            watched: watched(),
            viewer_login: None,
            ..InboxQuery::default()
        })
        .await;
    assert!(matches!(
        r,
        Err(ForgeError::RateLimited {
            forge: Forge::Bitbucket,
            ..
        })
    ));
}

#[tokio::test]
async fn changes_since_my_review_uses_the_local_head() {
    let (_f, a) = setup().await;
    let page = a
        .list_inbox(InboxQuery {
            watched: watched(),
            viewer_login: None,
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    let mut p = by_key(&page.prs, "bitbucket:bitbucket.org/prr-sandbox/api#1").clone();
    // Same head (short vs full hash): nothing changed.
    apply_last_reviewed(&mut p, Some("a1b2c3d4e5f60000000000000000000000000000"));
    assert_eq!(p.my_state, MyState::Reviewed);
    assert!(!p.sections.contains(&Section::ChangesSinceReview));
    // Older head: changed since review.
    apply_last_reviewed(&mut p, Some("deadbeef0000"));
    assert_eq!(p.my_state, MyState::ChangedSinceReview);
    assert_eq!(
        p.sections,
        vec![
            Section::ReviewRequested,
            Section::ChangesSinceReview,
            Section::Watched
        ]
    );
    assert!(same_sha("a1b2c3d4e5f6", &p.head_sha));
}

// ---- PR detail ----

#[tokio::test]
async fn get_pr_maps_the_detail() {
    let (_f, a) = setup().await;
    let d = a.get_pr(&pr("api", 1)).await.unwrap();
    assert_eq!(d.node_id, "1");
    assert_eq!(
        d.summary.pr_key,
        "bitbucket:bitbucket.org/prr-sandbox/api#1"
    );
    assert_eq!(d.summary.state, PrState::Open);
    assert_eq!(d.head_ref, "feature/refresh");
    assert_eq!(d.base_ref, "main");
    assert_eq!(d.head_sha, "a1b2c3d4e5f60000000000000000000000000000");
    assert_eq!(d.base_sha.len(), 40);
    assert!(d.base_sha.starts_with("0f1e2d3c4b5a"));
    assert_eq!(d.summary.head_sha, d.head_sha);
    assert!(d.body.contains("Refreshes the session token"));
    assert_eq!(
        d.url,
        "https://bitbucket.org/prr-sandbox/api/pull-requests/1"
    );
    assert_eq!(d.viewer, "prr-tester");
    assert_eq!(d.mergeable, Mergeable::Unknown);
    assert_eq!(d.review_decision, Some(ReviewDecision::ChangesRequested));
    assert_eq!(d.changed_files, 6);
    assert_eq!(d.summary.additions, 120_034);
    assert_eq!(d.summary.deletions, 11);
    assert_eq!(d.summary.ci_state, CiState::Failure);
    assert!(d.my_last_review_sha.is_none());
    assert!(!d.can_dismiss);
    assert!(d.caps.tasks && d.caps.pr_comment_replies && !d.caps.reopen);

    // Reviewers: three on the list, the drive-by participant is not one.
    let r: Vec<(&str, ReviewerState, bool)> = d
        .reviewers
        .iter()
        .map(|r| (r.login.as_str(), r.state, r.is_me))
        .collect();
    assert_eq!(
        r,
        vec![
            ("prr-tester", ReviewerState::Requested, true),
            ("bob-builder", ReviewerState::Approved, false),
            ("carol-checker", ReviewerState::ChangesRequested, false),
        ]
    );

    // Commits read oldest first.
    assert_eq!(d.commits.len(), 2);
    assert_eq!(d.commits[0].headline, "Add refresh module");

    // Statuses.
    let states: Vec<CheckState> = d.checks.iter().map(|c| c.state).collect();
    assert_eq!(
        states,
        vec![
            CheckState::Pass,
            CheckState::Fail,
            CheckState::Pending,
            CheckState::Neutral
        ]
    );
    assert!(d.checks.iter().all(|c| !c.required));

    // Tasks: open first, badge counts the open ones.
    assert_eq!(d.tasks.len(), 2);
    assert_eq!(d.tasks[0].state, TaskState::Open);
    assert_eq!(d.task_count, 1);
    assert_eq!(d.tasks[1].comment_id.as_deref(), Some("3"));

    // PR-level comments (reply included); the deleted one is hidden.
    let ids: Vec<&str> = d.comments.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, vec!["1", "2"]);
    // Decision 96: the PR-level reply names its parent.
    assert_eq!(d.comments[0].parent_id, None);
    assert_eq!(d.comments[1].parent_id.as_deref(), Some("1"));
    assert!(d.comments.iter().all(|c| !c.is_mine));
}

#[tokio::test]
async fn threads_are_mapped_with_lines_sides_and_resolution() {
    let (_f, a) = setup().await;
    let d = a.get_pr(&pr("api", 1)).await.unwrap();
    let ids: Vec<&str> = d.threads.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, vec!["3", "5", "6", "7", "8", "9"]);
    let t = |id: &str| d.threads.iter().find(|t| t.id == id).unwrap();

    // `to` only: right side, with the reply in the same thread.
    let t3 = t("3");
    assert_eq!(
        (t3.line, t3.side, t3.comments.len()),
        (Some(12), DiffSide::Right, 2)
    );
    assert!(!t3.outdated && !t3.resolved);
    // `to` and `from`: the new side.
    let t6 = t("6");
    assert_eq!((t6.line, t6.side), (Some(9), DiffSide::Right));
    assert!(t6.resolved);
    // `from: null` and `to`.
    assert_eq!(t("7").line, Some(20));
    // Range.
    assert_eq!((t("8").start_line, t("8").line), (Some(18), Some(22)));
    // Path only: file comment.
    let t9 = t("9");
    assert_eq!((t9.line, t9.outdated), (None, false));
    assert_eq!(t9.path, "README.md");
}

#[tokio::test]
async fn outdated_is_computed_locally() {
    let (_f, a) = setup().await;
    let d = a.get_pr(&pr("api", 1)).await.unwrap();
    let t5 = d.threads.iter().find(|t| t.id == "5").unwrap();
    // Anchored at an older commit and its file changed since: outdated, old side.
    assert!(t5.outdated);
    assert_eq!(t5.line, None);
    assert_eq!(t5.original_line, Some(7));
    assert_eq!(t5.side, DiffSide::Left);
    // Anchored at the head: not outdated.
    let t3 = d.threads.iter().find(|t| t.id == "3").unwrap();
    assert!(!t3.outdated && t3.line == Some(12));
    // Without an anchor link the thread stays current.
    let t7 = d.threads.iter().find(|t| t.id == "7").unwrap();
    assert!(!t7.outdated);
}

#[tokio::test]
async fn conflicting_pr_and_many_files() {
    let (_f, a) = setup().await;
    let d = a.get_pr(&pr("api", 3)).await.unwrap();
    assert_eq!(d.mergeable, Mergeable::Conflicting);
    assert_eq!(d.merge_state, "conflicting");
    assert_eq!(d.changed_files as usize, MANY_FILES);
    let draft = a.get_pr(&pr("api", 2)).await.unwrap();
    assert!(draft.summary.draft);
    assert_eq!(draft.merge_state, "draft");
    assert_eq!(draft.review_decision, Some(ReviewDecision::None));
}

#[tokio::test]
async fn unknown_pr_is_not_found() {
    let (_f, a) = setup().await;
    assert!(matches!(
        a.get_pr(&pr("api", 99)).await,
        Err(ForgeError::NotFound)
    ));
    let mut bad = pr("api", 1);
    bad.owner = "a/b".into();
    assert!(matches!(a.get_pr(&bad).await, Err(ForgeError::NotFound)));
}

// ---- files, patches, compare ----

#[tokio::test]
async fn files_are_lazy_and_marked() {
    let (_f, a) = setup().await;
    let files = a.list_files(&pr("api", 1), "ignored").await.unwrap();
    assert_eq!(files.len(), 6);
    assert!(
        files
            .iter()
            .all(|f| f.lazy && f.patch.is_none() && !f.too_large)
    );
    assert!(
        files
            .iter()
            .all(|f| f.viewed == ViewedState::Unviewed && f.blob_sha.is_none())
    );
    let added = files
        .iter()
        .find(|f| f.path == "src/auth/refresh.rs")
        .unwrap();
    assert_eq!(
        (added.status, added.additions, added.deletions),
        (FileStatus::Added, 24, 0)
    );
    let renamed = files.iter().find(|f| f.path == "src/util/mod.rs").unwrap();
    assert_eq!(renamed.status, FileStatus::Renamed);
    assert_eq!(renamed.old_path.as_deref(), Some("src/util.rs"));
    assert_eq!(renamed.noise, Some(NoiseKind::Rename));
    let removed = files
        .iter()
        .find(|f| f.path == "docs/old-notes.md")
        .unwrap();
    assert_eq!(removed.status, FileStatus::Removed);
}

#[tokio::test]
async fn a_push_changes_the_files_the_same_adapter_lists() {
    let (f, a) = setup().await;
    let before = a.list_files(&pr("api", 1), "x").await.unwrap();
    let detail = a.get_pr(&pr("api", 1)).await.unwrap();
    assert_eq!(before.len(), 6);
    assert_eq!(detail.changed_files as usize, before.len());
    assert!(f.push_commit("api", 1, "0123456789ab"));
    // The PR-level diffstat redirect names the new commits: it must not be
    // served from the first answer.
    let after = a.list_files(&pr("api", 1), "x").await.unwrap();
    let paths =
        |v: &[prr_core::model::FileDiff]| v.iter().map(|f| f.path.clone()).collect::<Vec<_>>();
    let mut expected = paths(&before);
    expected.push("pushed/0123456789ab.txt".into());
    assert_eq!(paths(&after), expected);
    let detail = a.get_pr(&pr("api", 1)).await.unwrap();
    assert_eq!(detail.changed_files as usize, after.len());
}

#[tokio::test]
async fn diffstat_pages_are_followed() {
    let (_f, a) = setup().await;
    let files = a.list_files(&pr("api", 3), "x").await.unwrap();
    assert_eq!(files.len(), MANY_FILES);
}

#[tokio::test]
async fn file_patch_returns_hunks_and_maps_555() {
    let (_f, a) = setup().await;
    let d = a.get_pr(&pr("api", 1)).await.unwrap();
    let f = a
        .file_patch(
            &pr("api", 1),
            &d.head_sha,
            &d.base_sha,
            "src/auth/refresh.rs",
        )
        .await
        .unwrap();
    let patch = f.patch.unwrap();
    assert!(patch.starts_with("@@"));
    // Counted from the patch text (the fixture's hunk header says 24, its body has 25).
    assert_eq!(
        f.additions as usize,
        patch.lines().filter(|l| l.starts_with('+')).count()
    );
    assert!(f.additions > 0 && f.deletions == 0);
    assert!(!f.binary);

    let big = a
        .file_patch(&pr("api", 1), &d.head_sha, &d.base_sha, HUGE_FILE)
        .await;
    assert!(matches!(big, Err(ForgeError::DiffTooLarge)));
}

#[tokio::test]
async fn changed_paths_are_cached_per_sha_pair() {
    let (_f, a) = setup().await;
    let head = a.head_sha(&pr("api", 1)).await.unwrap();
    assert_eq!(head, "a1b2c3d4e5f60000000000000000000000000000");
    let first = a
        .changed_paths(&pr("api", 1), "9f8e7d6c5b4a", &head)
        .await
        .unwrap();
    assert_eq!(first, vec!["src/auth/session.rs"]);
    let used = a.budget().unwrap().remaining;
    let second = a
        .changed_paths(&pr("api", 1), "9f8e7d6c5b4a", &head)
        .await
        .unwrap();
    assert_eq!(second, first);
    assert_eq!(a.budget().unwrap().remaining, used, "second call is cached");
}

#[tokio::test]
async fn compare_lists_the_range() {
    let (_f, a) = setup().await;
    let head = a.head_sha(&pr("api", 1)).await.unwrap();
    let (files, status) = a
        .compare(&pr("api", 1), "9f8e7d6c5b4a", &head)
        .await
        .unwrap();
    assert_eq!(status, "ahead");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "src/auth/session.rs");
    assert!(files[0].lazy);
}

#[tokio::test]
async fn get_file_reads_the_source() {
    let (_f, a) = setup().await;
    let f = a
        .get_file(&pr("api", 1), "a1b2c3d4e5f6", "src/auth/refresh.rs")
        .await
        .unwrap();
    assert!(f.text.unwrap().contains("src/auth/refresh.rs"));
    assert!(!f.binary && !f.too_large);
    let missing = a
        .get_file(&pr("nope", 1), "a1b2c3d4e5f6", "x.rs")
        .await
        .unwrap();
    assert!(missing.text.is_none());
}

#[tokio::test]
async fn tasks_are_listed_open_first() {
    let (_f, a) = setup().await;
    let t = a.list_tasks(&pr("api", 1)).await.unwrap();
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].body, "Update the changelog");
    assert_eq!(t[0].state, TaskState::Open);
    assert_eq!(t[1].state, TaskState::Resolved);
    assert_eq!(t[1].resolved_by.as_ref().unwrap().login, "alice-author");
    assert!(t[1].resolved_at.is_some());
}

#[tokio::test]
async fn viewed_is_local_not_native() {
    let (f, a) = setup().await;
    assert!(matches!(
        a.set_viewed(&pr("api", 1), "1", "x", true).await,
        Err(ForgeError::Unsupported)
    ));
    assert!(f.writes().is_empty());
}

#[tokio::test]
async fn follow_up_reads_list_the_window_and_read_the_outcome() {
    let (_f, a) = setup().await;
    let since = "2000-01-01T00:00:00Z".parse().unwrap();
    let until = "2100-01-01T00:00:00Z".parse().unwrap();
    let list = a
        .list_prs_created_since(WORKSPACE, "api", since, until)
        .await
        .unwrap();
    assert!(list.iter().any(|p| p.number == 1 && !p.title.is_empty()));
    // A window before every fixture PR is empty.
    let early = "2001-01-01T00:00:00Z".parse().unwrap();
    let none = a
        .list_prs_created_since(WORKSPACE, "api", since, early)
        .await
        .unwrap();
    assert!(none.is_empty());
    let o = a.pr_outcome(&pr("api", 1)).await.unwrap();
    assert_eq!(o.state, PrState::Open);
    assert!(matches!(
        a.pr_outcome(&pr("api", 999)).await,
        Err(ForgeError::NotFound)
    ));
}
