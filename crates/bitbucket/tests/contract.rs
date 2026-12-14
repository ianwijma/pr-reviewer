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

/// Every page of the picker from the first one: (repos, warnings, pages read).
async fn all_pages(
    a: &BitbucketAdapter,
    q: Option<&str>,
) -> (Vec<(String, String)>, Vec<String>, usize) {
    let mut cursor: Option<String> = None;
    let (mut repos, mut warnings, mut pages) = (Vec::new(), Vec::new(), 0);
    loop {
        let page = a.list_repos_page(cursor.as_deref(), q).await.unwrap();
        assert_eq!(page.forge, Forge::Bitbucket);
        pages += 1;
        assert!(pages < 1000, "cursor never ends");
        repos.extend(page.repos.into_iter().map(|r| (r.owner, r.name)));
        warnings.extend(page.warnings);
        match page.next_cursor {
            Some(c) => cursor = Some(c),
            None => return (repos, warnings, pages),
        }
    }
}

#[tokio::test]
async fn repo_pages_read_one_call_each_and_reach_every_repo_once() {
    let (f, a) = setup().await;
    f.add_workspaces(30, 120);
    let first = a.list_repos_page(None, None).await.unwrap();
    assert_eq!(first.repos.len(), 50);
    assert!(
        first
            .repos
            .iter()
            .all(|r| r.owner == "ws-01" && !r.suggested)
    );
    assert!(first.warnings.is_empty());
    assert_eq!(
        f.repo_list_calls().len(),
        1,
        "one repo call for the first page"
    );
    let call = &f.repo_list_calls()[0];
    assert_eq!(call.0, "ws-01");
    for part in ["role=member", "sort=slug", "pagelen=50", "page=1"] {
        assert!(call.1.contains(part), "{part} in {}", call.1);
    }
    assert!(!call.1.contains("q="));

    let (repos, warnings, pages) = all_pages(&a, None).await;
    assert_eq!(repos.len(), 3600);
    let unique: std::collections::HashSet<_> = repos.iter().collect();
    assert_eq!(unique.len(), 3600, "no duplicates");
    assert!(warnings.is_empty());
    assert_eq!(pages, 90, "30 workspaces x 3 pages of 50, 50 and 20");
}

#[tokio::test]
async fn repo_search_is_filtered_server_side() {
    let (f, a) = setup().await;
    f.add_workspaces(30, 120);
    let (repos, _, _) = all_pages(&a, Some("  repo-11 ")).await;
    // repo-110..repo-119 of every workspace.
    assert_eq!(repos.len(), 30 * 10);
    assert!(repos.iter().all(|(_, n)| n.contains("repo-11")));
    let calls = f.repo_list_calls();
    assert!(!calls.is_empty());
    assert!(
        calls
            .iter()
            .all(|(_, q)| q.contains("q=name%20~%20%22repo-11%22")),
        "{calls:?}"
    );
    // `"` and `\` are escaped inside the BBQL string.
    f.add_workspaces(1, 1);
    let fresh = adapter_for(&f.base_url(), VALID_TOKEN);
    let before = f.repo_list_calls().len();
    fresh.list_repos_page(None, Some("a\"b\\c")).await.unwrap();
    let last = f.repo_list_calls().pop().unwrap();
    assert_eq!(f.repo_list_calls().len(), before + 1);
    assert!(
        last.1.contains("q=name%20~%20%22a%5C%22b%5C%5Cc%22"),
        "{}",
        last.1
    );
}

#[tokio::test]
async fn a_failing_workspace_is_skipped_with_a_warning_in_both_listings() {
    let (f, a) = setup().await;
    f.add_workspaces(3, 60);
    f.fail_workspace("ws-02");
    let (repos, warnings, _) = all_pages(&a, None).await;
    assert_eq!(repos.len(), 120);
    assert!(repos.iter().all(|(o, _)| o != "ws-02"));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with("Bitbucket workspace ws-02 skipped:"),
        "{warnings:?}"
    );
    // The full list skips it too.
    let groups = a.list_repos().await.unwrap();
    let owners: Vec<&str> = groups.iter().map(|g| g.owner.as_str()).collect();
    assert_eq!(owners, vec!["ws-01", "ws-03"]);
}

#[tokio::test]
async fn a_403_workspace_is_skipped_but_every_workspace_failing_is_one_error() {
    let (f, a) = setup().await;
    f.add_workspaces(3, 10);
    f.fail_workspace_with("ws-02", 403);
    let (repos, warnings, _) = all_pages(&a, None).await;
    assert_eq!(repos.len(), 20);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with("Bitbucket workspace ws-02 skipped:"),
        "{warnings:?}"
    );
    // All three failing: an error for the page and for the full list, never Ok.
    f.fail_workspace("ws-01");
    f.fail_workspace_with("ws-03", 404);
    let e = a.list_repos_page(None, None).await.unwrap_err();
    assert!(
        matches!(
            e,
            ForgeError::Http { .. } | ForgeError::TokenPermission { .. } | ForgeError::NotFound
        ),
        "{e:?}"
    );
    assert!(a.list_repos().await.is_err());
}

#[tokio::test]
async fn a_failing_last_workspace_ends_the_listing_with_a_warning() {
    let (f, a) = setup().await;
    f.add_workspaces(3, 60);
    f.fail_workspace("ws-03");
    let (repos, warnings, _) = all_pages(&a, None).await;
    assert_eq!(repos.len(), 120);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with("Bitbucket workspace ws-03 skipped:"),
        "{warnings:?}"
    );
}

#[tokio::test]
async fn search_lists_a_matching_workspace_whole_and_filters_the_others_by_name() {
    let (f, a) = setup().await;
    f.add_workspaces(3, 120);
    let (repos, _, _) = all_pages(&a, Some("WS-02")).await;
    assert_eq!(repos.len(), 120);
    assert!(repos.iter().all(|(o, _)| o == "ws-02"));
    let unique: std::collections::HashSet<_> = repos.iter().collect();
    assert_eq!(unique.len(), 120, "each repo once");
    for (ws, query) in f.repo_list_calls() {
        assert_eq!(query.contains("q="), ws != "ws-02", "{ws}: {query}");
    }
}

#[tokio::test]
async fn a_workspace_with_a_transient_5xx_is_retried_by_the_client_and_then_listed() {
    let (f, a) = setup().await;
    f.add_workspaces(3, 10);
    f.fail_workspace_times("ws-02", 503, 2);
    let (repos, warnings, _) = all_pages(&a, None).await;
    assert_eq!(repos.len(), 30);
    assert!(warnings.is_empty(), "{warnings:?}");
    let ws2 = f
        .repo_list_calls()
        .iter()
        .filter(|c| c.0 == "ws-02")
        .count();
    assert_eq!(ws2, 3, "two failures and the answer");
}

#[tokio::test]
async fn a_503_workspace_costs_four_calls_and_a_403_workspace_one_then_both_are_skipped() {
    let (f, a) = setup().await;
    f.add_workspaces(2, 5);
    f.fail_workspace_with("ws-01", 503);
    let page = a.list_repos_page(None, None).await.unwrap();
    assert_eq!(page.repos.len(), 5);
    assert_eq!(page.warnings.len(), 1, "{:?}", page.warnings);
    // The client's 5xx policy: the first try and MAX_RETRIES (3) retries.
    assert_eq!(
        f.repo_list_calls()
            .iter()
            .filter(|c| c.0 == "ws-01")
            .count(),
        4
    );

    let (f, a) = setup().await;
    f.add_workspaces(2, 5);
    f.fail_workspace_with("ws-01", 403);
    let page = a.list_repos_page(None, None).await.unwrap();
    assert_eq!(page.repos.len(), 5);
    assert_eq!(page.warnings.len(), 1, "{:?}", page.warnings);
    assert_eq!(
        f.repo_list_calls()
            .iter()
            .filter(|c| c.0 == "ws-01")
            .count(),
        1
    );
}

#[tokio::test]
async fn failing_workspaces_are_skipped_at_once_and_never_repeated() {
    let (f, a) = setup().await;
    f.add_workspaces(14, 5);
    for i in 1..=12 {
        f.fail_workspace_with(&format!("ws-{i:02}"), 403);
    }
    let first = a.list_repos_page(None, None).await.unwrap();
    assert!(first.repos.is_empty());
    assert_eq!(first.warnings.len(), 10, "{:?}", first.warnings);
    assert!(first.warnings[0].contains("ws-01"));
    assert_eq!(f.repo_list_calls().len(), 10, "10 workspaces x 1 call");
    let cursor = first.next_cursor.expect("more workspaces");
    let second = a.list_repos_page(Some(&cursor), None).await.unwrap();
    assert_eq!(second.warnings.len(), 2, "{:?}", second.warnings);
    assert_eq!(second.repos.len(), 5);
    let later: Vec<String> = f.repo_list_calls()[10..]
        .iter()
        .map(|c| c.0.clone())
        .collect();
    assert!(
        later
            .iter()
            .all(|ws| ["ws-11", "ws-12", "ws-13"].contains(&ws.as_str())),
        "{later:?}"
    );
}

#[tokio::test]
async fn every_workspace_failing_is_one_error_even_across_requests() {
    let (f, a) = setup().await;
    f.add_workspaces(12, 5);
    for i in 1..=12 {
        f.fail_workspace_with(&format!("ws-{i:02}"), 500);
    }
    let first = a.list_repos_page(None, None).await.unwrap();
    let cursor = first.next_cursor.expect("two workspaces left");
    let e = a.list_repos_page(Some(&cursor), None).await.unwrap_err();
    assert!(matches!(e, ForgeError::Http { status: 500, .. }), "{e:?}");
}

#[tokio::test]
async fn a_dead_network_is_one_error_for_the_page_and_the_full_list() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(Method::GET).path("/user/workspaces");
            then.status(200).json_body(
                serde_json::json!({"values": [{"workspace": {"slug": "a"}}, {"workspace": {"slug": "b"}}]}),
            );
        })
        .await;
    server
        .mock_async(|when, then| {
            when.method(Method::GET).path_includes("/repositories/");
            then.status(200)
                .json_body(serde_json::json!({"values": [{"slug": "r", "is_private": true}]}));
        })
        .await;
    // A forwarder in front of the mock that can be killed (a dropped MockServer may linger).
    let target = format!("{}:{}", server.host(), server.port());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let forwarder = tokio::spawn(async move {
        let mut conns = tokio::task::JoinSet::new();
        while let Ok((mut inbound, _)) = listener.accept().await {
            let target = target.clone();
            conns.spawn(async move {
                if let Ok(mut out) = tokio::net::TcpStream::connect(target).await {
                    let _ = tokio::io::copy_bidirectional(&mut inbound, &mut out).await;
                }
            });
        }
    });
    let a = adapter_for(&base, VALID_TOKEN);
    // Workspaces are cached now; then the network goes away.
    assert_eq!(a.list_repos().await.unwrap().len(), 2);
    forwarder.abort();
    let _ = forwarder.await;
    let e = a.list_repos_page(None, None).await.unwrap_err();
    assert!(matches!(e, ForgeError::Offline), "{e:?}");
    let e = a.list_repos().await.unwrap_err();
    assert!(matches!(e, ForgeError::Offline), "{e:?}");
}

#[tokio::test]
async fn the_full_list_sorts_by_slug_too() {
    let (f, a) = setup().await;
    a.list_repos().await.unwrap();
    let calls = f.repo_list_calls();
    assert!(!calls.is_empty());
    assert!(
        calls.iter().all(|(_, q)| q.contains("sort=slug")),
        "{calls:?}"
    );
}

#[tokio::test]
async fn empty_workspaces_are_skipped_within_ten_calls_per_request() {
    let (f, a) = setup().await;
    f.add_workspaces(12, 0);
    let first = a.list_repos_page(None, None).await.unwrap();
    assert!(first.repos.is_empty());
    assert_eq!(f.repo_list_calls().len(), 10);
    let cursor = first.next_cursor.expect("two workspaces left");
    let second = a.list_repos_page(Some(&cursor), None).await.unwrap();
    assert!(second.repos.is_empty() && second.next_cursor.is_none());
    assert_eq!(f.repo_list_calls().len(), 12);
}

#[tokio::test]
async fn a_bad_repo_cursor_is_a_400() {
    let (_f, a) = setup().await;
    // Also old/unknown shapes: no version ({"w":1,"p":1}, {"w":1,"p":1,"s":true}), a future
    // version ({"v":2,...}) and the current version without `s` ({"v":1,"w":1,"p":1}).
    for c in [
        "!!!",
        "e30",
        "eyJ3Ijo5OTksInAiOjF9",
        "eyJ3IjoxLCJwIjoxfQ",
        "eyJ3IjoxLCJwIjoxLCJzIjp0cnVlfQ",
        "eyJ2IjoyLCJ3IjoxLCJwIjoxLCJzIjp0cnVlfQ",
        "eyJ2IjoxLCJ3IjoxLCJwIjoxfQ",
    ] {
        let e = a.list_repos_page(Some(c), None).await.unwrap_err();
        assert!(
            matches!(e, ForgeError::Http { status: 400, .. }),
            "{c}: {e:?}"
        );
    }
}

#[tokio::test]
async fn an_invalid_token_fails_the_repo_page() {
    let fake = FakeBitbucket::start().await;
    let a = adapter_for(&fake.base_url(), INVALID_TOKEN);
    assert!(matches!(
        a.list_repos_page(None, None).await,
        Err(ForgeError::TokenInvalid)
    ));
}

#[tokio::test]
async fn list_repos_asks_for_slim_fields_and_keeps_workspace_order() {
    let server = MockServer::start_async().await;
    let base = server.base_url();
    server
        .mock_async(|when, then| {
            when.method(Method::GET).path("/user/workspaces");
            then.status(200).json_body(serde_json::json!({"values": [
                {"workspace": {"slug": "zeta"}},
                {"workspace": {"slug": "alpha"}}
            ]}));
        })
        .await;
    // zeta is slower, so alpha would finish first without ordered buffering.
    let zeta_p1 = server
        .mock_async(|when, then| {
            when.method(Method::GET)
                .path("/repositories/zeta")
                .query_param("role", "member")
                .query_param("fields", "next,values.slug,values.is_private")
                .query_param_missing("page");
            then.status(200)
                .delay(std::time::Duration::from_millis(150))
                .json_body(serde_json::json!({
                    "values": [{"slug": "z1", "is_private": false}],
                    "next": format!("{base}/repositories/zeta?page=2")
                }));
        })
        .await;
    let zeta_p2 = server
        .mock_async(|when, then| {
            when.method(Method::GET)
                .path("/repositories/zeta")
                .query_param("page", "2");
            then.status(200)
                .json_body(serde_json::json!({"values": [{"slug": "z2"}]}));
        })
        .await;
    let alpha = server
        .mock_async(|when, then| {
            when.method(Method::GET)
                .path("/repositories/alpha")
                .query_param("role", "member")
                .query_param("fields", "next,values.slug,values.is_private");
            then.status(200)
                .json_body(serde_json::json!({"values": [{"slug": "a1", "is_private": true}]}));
        })
        .await;
    let a = adapter_for(&base, "tok");
    let groups = a.list_repos().await.unwrap();
    let owners: Vec<&str> = groups.iter().map(|g| g.owner.as_str()).collect();
    assert_eq!(owners, vec!["zeta", "alpha"]);
    let zeta: Vec<(&str, bool)> = groups[0]
        .repos
        .iter()
        .map(|r| (r.name.as_str(), r.private))
        .collect();
    assert_eq!(zeta, vec![("z1", false), ("z2", true)]);
    assert_eq!(groups[1].repos[0].name, "a1");
    zeta_p1.assert_async().await;
    zeta_p2.assert_async().await;
    alpha.assert_async().await;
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

/// Quiet repos skipped until their turn are normal, not a budget warning (live run, 2026-12-14).
#[tokio::test]
async fn quiet_repos_waiting_for_their_turn_give_no_cycle_warning() {
    let fake = FakeBitbucket::start().await;
    let clock = Arc::new(NoSleepClock::default());
    let client =
        BitbucketClient::with_clock(Some(&fake.base_url()), EMAIL, VALID_TOKEN, clock.clone())
            .unwrap();
    let a = BitbucketAdapter::new(client);
    let q = || InboxQuery {
        watched: watched(),
        viewer_login: None,
        ..InboxQuery::default()
    };
    a.list_inbox(q()).await.unwrap();
    // Every repo's last activity is now older than 7 days: cycle 2 skips them all.
    clock.advance(std::time::Duration::from_secs(60 * 24 * 3600));
    let page = a.list_inbox(q()).await.unwrap();
    assert_eq!(
        page.failed_watched.len(),
        2,
        "both repos wait for their turn"
    );
    assert!(
        !page.warnings.iter().any(|w| w.contains("repos per cycle")),
        "{:?}",
        page.warnings
    );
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
