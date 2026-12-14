//! Contract tests: `GitHubAdapter` against `httpmock` and the testkit fixtures.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use httpmock::{HttpMockRequest, HttpMockResponse, Method, MockServer};
use prr_core::model::{
    BudgetLevel, CiState, MyState, PrSummary, ReviewDecision, Section, TokenKind,
};
use prr_forge::{ForgeAdapter, ForgeError, InboxQuery};
use prr_github::{GitHubAdapter, GitHubClient, NoSleepClock};
use prr_testkit::{BAD_TOKEN, CLASSIC_TOKEN, FINE_GRAINED_TOKEN, FakeGitHub, RESET_EPOCH, pr_node};
use serde_json::{Value, json};

fn adapter(base: &str, token: &str) -> (GitHubAdapter, Arc<NoSleepClock>) {
    let clock = Arc::new(NoSleepClock::default());
    let client = GitHubClient::with_clock(Some(base), token, clock.clone()).unwrap();
    (GitHubAdapter::new(client), clock)
}

fn resp(status: u16, headers: &[(&str, &str)], body: Value) -> HttpMockResponse {
    let mut b = HttpMockResponse::builder()
        .status(status)
        .header("content-type", "application/json");
    for (k, v) in headers {
        b = b.header(*k, *v);
    }
    b.body(body.to_string()).build()
}

fn user_json() -> Value {
    json!({"login": "ianwijma", "id": 1234567, "avatar_url": "https://a/x"})
}

fn by_key<'a>(prs: &'a [PrSummary], key: &str) -> &'a PrSummary {
    prs.iter()
        .find(|p| p.pr_key == key)
        .unwrap_or_else(|| panic!("no {key}"))
}

// ---- viewer and token ----

#[tokio::test]
async fn viewer_and_classic_token() {
    let fake = FakeGitHub::start().await;
    let (a, _) = adapter(&fake.base_url(), CLASSIC_TOKEN);
    let v = a.viewer().await.unwrap();
    assert_eq!(v.login, "ianwijma");
    assert_eq!(v.id, "1234567");
    assert!(v.avatar_url.unwrap().contains("avatars"));
    let t = a.test_token().await.unwrap();
    assert_eq!(t.token_kind, TokenKind::Classic);
    assert_eq!(t.scopes_found, vec!["repo", "workflow", "read:org"]);
    assert!(t.missing_scopes.is_empty());
}

#[tokio::test]
async fn classic_token_with_all_scopes_has_none_missing() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(Method::GET).path("/user");
            then.status(200)
                .header("x-oauth-scopes", "repo, workflow, admin:org")
                .json_body(user_json());
        })
        .await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let t = a.test_token().await.unwrap();
    assert!(t.missing_scopes.is_empty());
}

#[tokio::test]
async fn classic_token_without_repo_scope_is_missing_repo() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(Method::GET).path("/user");
            then.status(200)
                .header("x-oauth-scopes", "read:org")
                .json_body(user_json());
        })
        .await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let t = a.test_token().await.unwrap();
    assert_eq!(t.missing_scopes, vec!["repo", "workflow"]);
}

#[tokio::test]
async fn fine_grained_token_is_probed_and_not_listable() {
    let fake = FakeGitHub::start().await;
    let (a, _) = adapter(&fake.base_url(), FINE_GRAINED_TOKEN);
    let t = a.test_token().await.unwrap();
    assert_eq!(t.token_kind, TokenKind::FineGrained);
    assert!(t.scopes_found.is_empty());
    assert!(t.missing_scopes.is_empty());
    assert!(t.warnings.iter().any(|w| w.contains("not listable")));
    assert!(!t.warnings.iter().any(|w| w.contains("probe failed")));
}

// ---- repos ----

#[tokio::test]
async fn repos_are_paged_grouped_and_suggested_first() {
    let fake = FakeGitHub::start().await;
    let (a, _) = adapter(&fake.base_url(), CLASSIC_TOKEN);
    let groups = a.list_repos().await.unwrap();
    let owners: Vec<&str> = groups.iter().map(|g| g.owner.as_str()).collect();
    // Groups with suggested repos first, otherwise in "pushed" order.
    assert_eq!(owners, vec!["ianwijma", "acme", "other-org"]);
    let total: usize = groups.iter().map(|g| g.repos.len()).sum();
    assert_eq!(total, 5, "page 2 was followed");
    let ian = &groups[0];
    assert_eq!(ian.repos[0].name, "prr-sandbox");
    assert!(ian.repos[0].suggested && ian.repos[0].private);
    assert!(!ian.repos[1].suggested);
    let acme = &groups[1];
    assert_eq!(acme.repos[0].name, "widgets");
    assert!(acme.repos[0].suggested);
    assert!(!acme.repos[1].suggested);
}

/// `/user/repos` served in pages of 50 for `n` repos `acme/r-1..`, with `Link` headers.
async fn mount_user_repos(server: &MockServer, n: usize) {
    let base = server.base_url();
    let pages = n.div_ceil(50);
    for page in 1..=pages {
        let items: Vec<Value> = ((page - 1) * 50 + 1..=(page * 50).min(n))
            .map(|i| json!({"name": format!("r-{i}"), "private": i % 2 == 0, "owner": {"login": "acme"}}))
            .collect();
        let link = (page < pages).then(|| {
            format!(
                "<{base}/user/repos?per_page=50&page={}>; rel=\"next\"",
                page + 1
            )
        });
        server
            .mock_async(move |when, then| {
                when.method(Method::GET)
                    .path("/user/repos")
                    .query_param("per_page", "50")
                    .query_param("sort", "full_name")
                    .query_param("direction", "asc")
                    .query_param("page", page.to_string());
                let t = then.status(200).header("content-type", "application/json");
                match link {
                    Some(l) => t.header("link", l).json_body(json!(items)),
                    None => t.json_body(json!(items)),
                };
            })
            .await;
    }
}

#[tokio::test]
async fn repo_pages_follow_the_cursor_and_reach_every_repo_once() {
    let server = MockServer::start_async().await;
    mount_user_repos(&server, 120).await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let mut cursor: Option<String> = None;
    let mut names = Vec::new();
    let mut sizes = Vec::new();
    loop {
        let page = a.list_repos_page(cursor.as_deref(), None).await.unwrap();
        assert_eq!(page.forge, prr_core::model::Forge::Github);
        assert!(page.warnings.is_empty());
        sizes.push(page.repos.len());
        names.extend(page.repos.into_iter().map(|r| r.name));
        match page.next_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    assert_eq!(sizes, vec![50, 50, 20]);
    let unique: std::collections::HashSet<_> = names.iter().collect();
    assert_eq!(unique.len(), 120);
}

#[tokio::test]
async fn first_repo_page_has_the_suggested_repos_first_and_later_pages_none() {
    let fake = FakeGitHub::start().await;
    let (a, _) = adapter(&fake.base_url(), CLASSIC_TOKEN);
    let first = a.list_repos_page(None, None).await.unwrap();
    assert!(first.repos[0].suggested);
    assert_eq!(first.repos[0].name, "prr-sandbox");
    let suggested: Vec<&str> = first
        .repos
        .iter()
        .take_while(|r| r.suggested)
        .map(|r| r.name.as_str())
        .collect();
    assert!(first.repos.iter().filter(|r| r.suggested).count() == suggested.len());
    let cursor = first.next_cursor.clone().expect("the fixture has a page 2");
    let second = a.list_repos_page(Some(&cursor), None).await.unwrap();
    assert!(second.repos.iter().all(|r| !r.suggested));
    assert!(second.next_cursor.is_none());
    let all: Vec<String> = first
        .repos
        .iter()
        .chain(&second.repos)
        .map(|r| format!("{}/{}", r.owner, r.name))
        .collect();
    let unique: std::collections::HashSet<_> = all.iter().collect();
    assert_eq!(all.len(), 5);
    assert_eq!(unique.len(), 5, "suggested repos are not repeated");
}

#[tokio::test]
async fn a_suggested_repo_on_page_3_is_first_on_page_1_and_not_repeated() {
    let server = MockServer::start_async().await;
    mount_user_repos(&server, 150).await;
    server
        .mock_async(|when, then| {
            when.method(Method::POST)
                .path("/graphql")
                .body_includes("query Suggested(");
            then.status(200).json_body(json!({
                "data": {
                    "rateLimit": { "cost": 1, "remaining": 4989, "limit": 5000, "resetAt": "2099-01-01T00:00:00Z" },
                    "viewer": { "login": "ianwijma" },
                    "search": { "nodes": [{ "repository": { "nameWithOwner": "acme/r-120", "isPrivate": true, "viewerPermission": "WRITE", "owner": { "login": "acme" } } }] }
                }
            }));
        })
        .await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let first = a.list_repos_page(None, None).await.unwrap();
    assert_eq!(first.repos.len(), 51);
    assert_eq!(first.repos[0].name, "r-120");
    assert!(first.repos[0].suggested && first.repos[0].private);
    assert!(first.repos[1..].iter().all(|r| !r.suggested));
    let mut seen = vec![first.repos[0].name.clone()];
    seen.extend(first.repos[1..].iter().map(|r| r.name.clone()));
    let mut cursor = first.next_cursor;
    while let Some(c) = cursor {
        let page = a.list_repos_page(Some(&c), None).await.unwrap();
        assert!(page.repos.iter().all(|r| !r.suggested));
        seen.extend(page.repos.into_iter().map(|r| r.name));
        cursor = page.next_cursor;
    }
    assert_eq!(seen.len(), 150, "r-120 is not repeated on page 3");
    let unique: std::collections::HashSet<_> = seen.iter().collect();
    assert_eq!(unique.len(), 150);
    // A search does not run the suggestion query and flags nothing.
    let found = a.list_repos_page(None, Some("r-120")).await.unwrap();
    assert_eq!(found.repos.len(), 1);
    assert!(!found.repos[0].suggested);
}

#[tokio::test]
async fn a_first_page_loaded_elsewhere_does_not_change_what_a_listing_leaves_out() {
    let server = MockServer::start_async().await;
    mount_user_repos(&server, 150).await;
    let suggested = |name: &str| {
        suggested_body(
            json!([{ "repository": { "nameWithOwner": format!("acme/{name}"), "isPrivate": true, "viewerPermission": "WRITE", "owner": { "login": "acme" } } }]),
        )
    };
    let first_search = server
        .mock_async(|when, then| {
            when.method(Method::POST)
                .path("/graphql")
                .body_includes("query Suggested(");
            then.status(200).json_body(suggested("r-120"));
        })
        .await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let first = a.list_repos_page(None, None).await.unwrap();
    assert_eq!(first.repos[0].name, "r-120");
    // Another listing (another tab) loads its own first page with a different suggestion.
    first_search.delete_async().await;
    server
        .mock_async(|when, then| {
            when.method(Method::POST)
                .path("/graphql")
                .body_includes("query Suggested(");
            then.status(200).json_body(suggested("r-010"));
        })
        .await;
    let other = a.list_repos_page(None, None).await.unwrap();
    assert_eq!(other.repos[0].name, "r-010");
    // The first listing still leaves out r-120 (not r-010) on its later pages.
    let mut seen: Vec<String> = first.repos.iter().map(|r| r.name.clone()).collect();
    let mut cursor = first.next_cursor;
    while let Some(c) = cursor {
        let page = a.list_repos_page(Some(&c), None).await.unwrap();
        seen.extend(page.repos.into_iter().map(|r| r.name));
        cursor = page.next_cursor;
    }
    let unique: std::collections::HashSet<_> = seen.iter().collect();
    assert_eq!(seen.len(), 150);
    assert_eq!(
        unique.len(),
        150,
        "r-010 is shown on its page, r-120 only once"
    );
}

/// `/user/repos` of 3 repos plus a `Suggested` search answering `body`; returns the search mock.
async fn mount_suggested<'a>(
    server: &'a MockServer,
    status: u16,
    body: Value,
) -> httpmock::Mock<'a> {
    mount_user_repos(server, 3).await;
    server
        .mock_async(|when, then| {
            when.method(Method::POST)
                .path("/graphql")
                .body_includes("query Suggested(");
            then.status(status).json_body(body);
        })
        .await
}

fn suggested_body(nodes: Value) -> Value {
    json!({ "data": {
        "rateLimit": { "cost": 1, "remaining": 4989, "limit": 5000, "resetAt": "2099-01-01T00:00:00Z" },
        "viewer": { "login": "ianwijma" },
        "search": { "nodes": nodes }
    } })
}

#[tokio::test]
async fn a_suggested_repo_the_viewer_only_reads_is_not_added() {
    let server = MockServer::start_async().await;
    let search = mount_suggested(
        &server,
        200,
        suggested_body(json!([
            { "repository": { "nameWithOwner": "rust-lang/rust", "isPrivate": false, "viewerPermission": "READ", "owner": { "login": "rust-lang" } } },
            { "repository": { "nameWithOwner": "ianwijma/mine", "isPrivate": true, "viewerPermission": "READ", "owner": { "login": "ianwijma" } } },
            { "repository": { "nameWithOwner": "acme/triaged", "isPrivate": false, "viewerPermission": "TRIAGE", "owner": { "login": "acme" } } }
        ])),
    )
    .await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let first = a.list_repos_page(None, None).await.unwrap();
    let names: Vec<String> = first
        .repos
        .iter()
        .map(|r| format!("{}/{}", r.owner, r.name))
        .collect();
    assert!(!names.contains(&"rust-lang/rust".to_owned()), "{names:?}");
    // Owned and TRIAGE repos are kept, owned first-class even with READ.
    assert_eq!(first.repos[0].name, "mine");
    assert!(first.repos[0].suggested && first.repos[0].private);
    assert!(first.repos[1].suggested && first.repos[1].name == "triaged");
    assert_eq!(first.repos.len(), 5);
    // Later pages / searches never run the search again.
    a.list_repos_page(None, Some("r-")).await.unwrap();
    assert_eq!(search.calls(), 1, "the search runs once, on the first page");
}

#[tokio::test]
async fn a_failing_suggestion_search_still_returns_the_page() {
    for status in [500, 403] {
        let server = MockServer::start_async().await;
        mount_suggested(&server, status, json!({"message": "nope"})).await;
        let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
        let first = a.list_repos_page(None, None).await.unwrap();
        assert_eq!(first.repos.len(), 3, "{status}");
        assert!(first.repos.iter().all(|r| !r.suggested));
    }
}

#[tokio::test]
async fn offline_is_one_error_for_the_page_and_the_full_list() {
    // Nothing listens on port 1: connection refused.
    let (a, _) = adapter("http://127.0.0.1:1", CLASSIC_TOKEN);
    let e = a.list_repos_page(None, None).await.unwrap_err();
    assert!(matches!(e, ForgeError::Offline), "{e:?}");
    let e = a.list_repos().await.unwrap_err();
    assert!(matches!(e, ForgeError::Offline), "{e:?}");
}

#[tokio::test]
async fn repo_search_walks_pages_and_filters_case_insensitively() {
    let server = MockServer::start_async().await;
    mount_user_repos(&server, 120).await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    // r-11, r-110..r-119 sit on pages 1 and 3; no suggestion call is made (no graphql mock).
    let page = a.list_repos_page(None, Some(" ACME/R-11 ")).await.unwrap();
    assert_eq!(page.repos.len(), 11);
    assert!(
        page.repos
            .iter()
            .all(|r| r.name.starts_with("r-11") && !r.suggested)
    );
    assert!(page.next_cursor.is_none());
}

#[tokio::test]
async fn repo_search_stops_after_ten_github_pages_with_a_cursor() {
    let server = MockServer::start_async().await;
    mount_user_repos(&server, 600).await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let first = a.list_repos_page(None, Some("zzz")).await.unwrap();
    assert!(first.repos.is_empty());
    let cursor = first.next_cursor.expect("pages 11 and 12 remain");
    let second = a.list_repos_page(Some(&cursor), Some("zzz")).await.unwrap();
    assert!(second.repos.is_empty());
    assert!(second.next_cursor.is_none());
    // 50 matches end the walk early, with a cursor to the next page.
    let all = a.list_repos_page(None, Some("r-")).await.unwrap();
    assert_eq!(all.repos.len(), 50);
    assert!(all.next_cursor.is_some());
}

#[tokio::test]
async fn a_bad_repo_cursor_is_a_400() {
    let fake = FakeGitHub::start().await;
    let (a, _) = adapter(&fake.base_url(), CLASSIC_TOKEN);
    // Also old/unknown shapes: no version ({"p":2}, {"p":2,"x":[]}), a future version
    // ({"v":2,"p":2,"x":[]}) and a current one without `x` ({"v":1,"p":2}).
    for c in [
        "!!!",
        "e30",
        "eyJwIjowfQ",
        "eyJwIjoyfQ",
        "eyJwIjoyLCJ4IjpbXX0",
        "eyJ2IjoyLCJwIjoyLCJ4IjpbXX0",
        "eyJ2IjoxLCJwIjoyfQ",
    ] {
        let e = a.list_repos_page(Some(c), None).await.unwrap_err();
        assert!(
            matches!(e, ForgeError::Http { status: 400, .. }),
            "{c}: {e:?}"
        );
    }
}

// ---- inbox ----

#[tokio::test]
async fn inbox_maps_sections_my_state_and_fields() {
    let fake = FakeGitHub::start().await;
    let (a, _) = adapter(&fake.base_url(), CLASSIC_TOKEN);
    let page = a
        .list_inbox(InboxQuery {
            watched: vec![("ianwijma".into(), "prr-sandbox".into())],
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    assert!(page.truncated.is_empty());
    assert_eq!(page.prs.len(), 6);

    let p1 = by_key(&page.prs, "github:github.com/ianwijma/prr-sandbox#1");
    assert_eq!(p1.sections, vec![Section::Mine, Section::Watched]);
    assert_eq!(p1.ci_state, CiState::Success);
    assert_eq!(p1.my_state, MyState::New);
    assert_eq!(p1.repo, "ianwijma/prr-sandbox");
    assert_eq!(p1.url, "https://github.com/ianwijma/prr-sandbox/pull/1");

    // Union of three searches; viewer reviewed at an older commit.
    let p2 = by_key(&page.prs, "github:github.com/ianwijma/prr-sandbox#2");
    assert_eq!(
        p2.sections,
        vec![
            Section::ReviewRequested,
            Section::ChangesSinceReview,
            Section::Watched
        ]
    );
    assert_eq!(p2.my_state, MyState::ChangedSinceReview);
    assert_eq!(p2.ci_state, CiState::None);
    assert_eq!(p2.comments_count, 3);
    assert_eq!(p2.review_decision, ReviewDecision::ReviewRequired);

    let p3 = by_key(&page.prs, "github:github.com/ianwijma/prr-sandbox#3");
    assert!(p3.draft);
    assert_eq!(p3.ci_state, CiState::Pending);
    assert_eq!(p3.files_count, 3100);

    // Reviewed at the current head: reviewed, no changes-since-review.
    let p4 = by_key(&page.prs, "github:github.com/ianwijma/prr-sandbox#4");
    assert_eq!(p4.my_state, MyState::Reviewed);
    assert_eq!(p4.sections, vec![Section::Watched]);
    assert_eq!(p4.ci_state, CiState::Failure);
    assert_eq!(p4.additions, 30000);

    let p5 = by_key(&page.prs, "github:github.com/ianwijma/prr-sandbox#5");
    assert!(p5.author.is_bot);
    assert_eq!(p5.labels[0].name, "dependencies");

    let p12 = by_key(&page.prs, "github:github.com/acme/widgets#12");
    assert_eq!(p12.sections, vec![Section::ReviewRequested]);
    assert!(!p12.author.is_bot);

    // External contributor (decision 203), from `authorAssociation` in the fixtures. p5 is a bot: never external (decision 207).
    let external: Vec<bool> = [p1, p2, p3, p4, p5, p12]
        .iter()
        .map(|p| p.external_contributor)
        .collect();
    assert_eq!(external, [false, false, false, true, false, true]);

    let b = page.budget.expect("budget from rateLimit");
    assert!(b.remaining <= 4990);
    assert_eq!(b.level, BudgetLevel::Green);
}

/// Mock `/graphql` that records every `q*` variable and answers with `answer`.
async fn recording_graphql(
    server: &MockServer,
    answer: Value,
) -> Arc<Mutex<Vec<(String, String)>>> {
    let seen: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let s = seen.clone();
    server
        .mock_async(move |when, then| {
            when.method(Method::POST).path("/graphql");
            then.respond_with(move |req: &HttpMockRequest| {
                let body: Value = serde_json::from_str(&req.body_string()).unwrap();
                if let Some(vars) = body["variables"].as_object() {
                    for (k, v) in vars {
                        if k.starts_with('q') {
                            s.lock()
                                .unwrap()
                                .push((k.clone(), v.as_str().unwrap().to_owned()));
                        }
                    }
                }
                resp(200, &[], answer.clone())
            });
        })
        .await;
    seen
}

fn empty_answer() -> Value {
    json!({"data": {
        "viewer": {"login": "ianwijma"},
        "rateLimit": {"cost": 1, "remaining": 4000, "limit": 5000, "resetAt": "2099-01-01T00:00:00Z"}
    }})
}

#[tokio::test]
async fn watched_repos_are_chunked_under_256_chars() {
    let server = MockServer::start_async().await;
    let seen = recording_graphql(&server, empty_answer()).await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let watched: Vec<(String, String)> = (0..40)
        .map(|i| ("some-org".to_owned(), format!("repository-number-{i}")))
        .collect();
    a.list_inbox(InboxQuery {
        watched: watched.clone(),
        ..InboxQuery::default()
    })
    .await
    .unwrap();
    let seen = seen.lock().unwrap();
    let queries: Vec<&String> = seen.iter().map(|(_, q)| q).collect();
    // 3 fixed searches plus several watched chunks, all in one request.
    assert!(queries.len() > 4);
    assert!(queries.iter().all(|q| q.len() < 256), "{queries:?}");
    for (o, r) in &watched {
        let needle = format!("repo:{o}/{r}");
        let hits = queries
            .iter()
            .filter(|q| q.split(' ').any(|t| t == needle))
            .count();
        assert_eq!(hits, 1, "{needle}");
    }
}

#[tokio::test]
async fn more_than_1000_results_flags_truncation() {
    let server = MockServer::start_async().await;
    let answer = json!({"data": {
        "viewer": {"login": "ianwijma"},
        "rateLimit": {"cost": 1, "remaining": 4000, "limit": 5000, "resetAt": "2099-01-01T00:00:00Z"},
        "reviewRequested": {"issueCount": 1500, "pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": []},
        "watched0": {"issueCount": 1001, "pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": []},
        "watched1": {"issueCount": 1200, "pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": []},
        "authored": {"issueCount": 3, "pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": []}
    }});
    recording_graphql(&server, answer).await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let watched: Vec<(String, String)> = (0..40)
        .map(|i| ("some-org".to_owned(), format!("repository-number-{i}")))
        .collect();
    let page = a
        .list_inbox(InboxQuery {
            watched,
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(page.truncated, vec!["reviewRequested", "watched"]);
}

#[tokio::test]
async fn searches_are_paged_with_follow_up_queries() {
    let server = MockServer::start_async().await;
    let follow_ups = Arc::new(Mutex::new(Vec::<Value>::new()));
    let f = follow_ups.clone();
    let rate =
        json!({"cost": 1, "remaining": 4000, "limit": 5000, "resetAt": "2099-01-01T00:00:00Z"});
    server
        .mock_async(move |when, then| {
            when.method(Method::POST).path("/graphql");
            then.respond_with(move |req: &HttpMockRequest| {
                let body: Value = serde_json::from_str(&req.body_string()).unwrap();
                let query = body["query"].as_str().unwrap();
                if query.contains("query InboxMore(") {
                    f.lock().unwrap().push(body["variables"].clone());
                    resp(200, &[], json!({"data": {
                        "viewer": {"login": "ianwijma"}, "rateLimit": rate,
                        "authored": {"issueCount": 2, "pageInfo": {"hasNextPage": false, "endCursor": null},
                                     "nodes": [pr_node("ianwijma/prr-sandbox#3")]}
                    }}))
                } else {
                    resp(200, &[], json!({"data": {
                        "viewer": {"login": "ianwijma"}, "rateLimit": rate,
                        "authored": {"issueCount": 2, "pageInfo": {"hasNextPage": true, "endCursor": "CUR1"},
                                     "nodes": [pr_node("ianwijma/prr-sandbox#1")]},
                        "reviewRequested": {"issueCount": 0, "pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": []}
                    }}))
                }
            });
        })
        .await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let page = a.list_inbox(InboxQuery::default()).await.unwrap();
    assert_eq!(page.prs.len(), 2);
    assert!(page.prs.iter().all(|p| p.sections == vec![Section::Mine]));
    let f = follow_ups.lock().unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!(f[0]["a0"], "CUR1");
    assert_eq!(f[0]["q0"], "is:pr is:open author:@me");
    assert!(page.truncated.is_empty());
}

#[tokio::test]
async fn partial_graphql_data_is_kept_with_a_warning() {
    let server = MockServer::start_async().await;
    let mut answer = empty_answer();
    answer["data"]["authored"] = json!({"issueCount": 1, "pageInfo": {"hasNextPage": false, "endCursor": null},
                                        "nodes": [pr_node("ianwijma/prr-sandbox#1")]});
    answer["data"]["reviewRequested"] = Value::Null;
    answer["errors"] = json!([{"type": "FORBIDDEN", "message": "Resource not accessible by personal access token"}]);
    server
        .mock_async(move |when, then| {
            when.method(Method::POST).path("/graphql");
            then.status(200)
                .header("x-github-sso", "partial-results; organizations=12,34")
                .json_body(answer);
        })
        .await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let page = a.list_inbox(InboxQuery::default()).await.unwrap();
    assert_eq!(page.prs.len(), 1);
    assert!(
        page.warnings
            .iter()
            .any(|w| w.contains("Resource not accessible"))
    );
    assert!(page.warnings.iter().any(|w| w.contains("12, 34")));
}

/// F2: the second page of changed files fails: the sync still works and keeps the first page,
/// which is shorter than the file count (the risk then skips "No test changes").
#[tokio::test]
async fn failing_second_files_page_keeps_the_first_page() {
    let server = MockServer::start_async().await;
    let mut node = pr_node("ianwijma/prr-sandbox#1");
    node["changedFiles"] = json!(150);
    node["files"] = json!({
        "totalCount": 150,
        "pageInfo": {"hasNextPage": true, "endCursor": "c1"},
        "nodes": [{"path": "src/a.rs", "additions": 1, "deletions": 0}]
    });
    let mut answer = empty_answer();
    answer["data"]["authored"] = json!({"issueCount": 1, "pageInfo": {"hasNextPage": false, "endCursor": null},
                                        "nodes": [node]});
    server
        .mock_async(move |when, then| {
            when.method(Method::POST).path("/graphql");
            then.respond_with(move |req: &HttpMockRequest| {
                if req.body_string().contains("MorePaths") {
                    resp(502, &[], json!({"message": "bad gateway"}))
                } else {
                    resp(200, &[], answer.clone())
                }
            });
        })
        .await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let page = a.list_inbox(InboxQuery::default()).await.unwrap();
    let pr = by_key(&page.prs, "github:github.com/ianwijma/prr-sandbox#1");
    assert_eq!(pr.paths.as_deref(), Some(&["src/a.rs".to_owned()][..]));
    assert!(u32::try_from(pr.paths.as_ref().unwrap().len()).unwrap() < pr.files_count);
}

#[tokio::test]
async fn failed_aliases_are_reported() {
    let server = MockServer::start_async().await;
    let mut answer = empty_answer();
    let ok = json!({"issueCount": 0, "pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": []});
    answer["data"]["authored"] = ok.clone();
    answer["data"]["reviewedBy"] = ok.clone();
    answer["data"]["reviewRequested"] = Value::Null;
    answer["data"]["watched0"] = ok;
    answer["data"]["watched1"] = Value::Null;
    answer["errors"] = json!([{"type": "FORBIDDEN", "message": "nope"}]);
    server
        .mock_async(move |when, then| {
            when.method(Method::POST).path("/graphql");
            then.status(200).json_body(answer);
        })
        .await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let watched: Vec<(String, String)> = (0..40)
        .map(|i| ("some-org".to_owned(), format!("repository-number-{i}")))
        .collect();
    let page = a
        .list_inbox(InboxQuery {
            watched: watched.clone(),
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(
        page.failed_sections,
        vec![Section::ReviewRequested, Section::Watched]
    );
    assert!(!page.failed_watched.is_empty());
    assert!(page.failed_watched.len() < watched.len());
    assert!(page.failed_watched.iter().all(|w| watched.contains(w)));
    assert!(page.warnings.iter().any(|w| w.contains("reviewRequested")));
}

#[tokio::test]
async fn inbox_query_sends_viewer_login_and_my_reviews() {
    let server = MockServer::start_async().await;
    let bodies: Arc<Mutex<Vec<Value>>> = Arc::default();
    let b = bodies.clone();
    server
        .mock_async(move |when, then| {
            when.method(Method::POST).path("/graphql");
            then.respond_with(move |req: &HttpMockRequest| {
                let body: Value = serde_json::from_str(&req.body_string()).unwrap();
                b.lock().unwrap().push(body);
                resp(200, &[], empty_answer())
            });
        })
        .await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    a.list_inbox(InboxQuery::default()).await.unwrap();
    a.list_inbox(InboxQuery::default()).await.unwrap();
    // A caller that knows the login saves the lookup.
    let (known, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    known
        .list_inbox(InboxQuery {
            watched: vec![],
            viewer_login: Some("known-login".into()),
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    let bodies = bodies.lock().unwrap();
    let inbox: Vec<&Value> = bodies
        .iter()
        .filter(|b| b["query"].as_str().unwrap().contains("query Inbox("))
        .collect();
    assert_eq!(inbox.len(), 3);
    assert_eq!(inbox[2]["variables"]["viewerLogin"], "known-login");
    assert_eq!(inbox[0]["variables"]["viewerLogin"], "ianwijma");
    let q = inbox[0]["query"].as_str().unwrap();
    assert!(q.contains("myReviews: reviews(author: $viewerLogin"));
    // The login is looked up once per adapter.
    let lookups = bodies
        .iter()
        .filter(|b| b["query"].as_str().unwrap().contains("query ViewerLogin"))
        .count();
    assert_eq!(lookups, 1);
}

// ---- errors ----

#[tokio::test]
async fn interactive_calls_do_not_wait_on_secondary_limit() {
    let server = MockServer::start_async().await;
    let calls = flaky_user(
        &server,
        100,
        403,
        vec![("retry-after", "120")],
        "You have exceeded a secondary rate limit.",
    )
    .await;
    let (a, clock) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let t0 = std::time::Instant::now();
    let err = a.test_token().await.unwrap_err();
    assert!(t0.elapsed() < Duration::from_secs(1));
    assert!(matches!(
        err,
        ForgeError::SecondaryLimit { retry_after: Some(d), .. } if d == Duration::from_secs(120)
    ));
    assert_eq!(err.to_string(), "GitHub rate limit, retry in 120 s");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(clock.slept().is_empty());

    server
        .mock_async(|when, then| {
            when.method(Method::GET).path("/user/repos");
            then.status(403)
                .header("retry-after", "90")
                .json_body(json!({"message": "secondary rate limit"}));
        })
        .await;
    let err = a.list_repos().await.unwrap_err();
    assert!(matches!(
        err,
        ForgeError::SecondaryLimit { retry_after: Some(d), .. } if d == Duration::from_secs(90)
    ));
    assert!(clock.slept().is_empty());
    // Background calls still wait.
    assert!(a.viewer().await.is_err());
    assert_eq!(clock.slept().len(), 3);
}

#[tokio::test]
async fn bad_token_is_token_invalid() {
    let fake = FakeGitHub::start().await;
    let (a, _) = adapter(&fake.base_url(), BAD_TOKEN);
    assert!(matches!(a.viewer().await, Err(ForgeError::TokenInvalid)));
    assert!(matches!(
        a.test_token().await,
        Err(ForgeError::TokenInvalid)
    ));
}

#[tokio::test]
async fn graphql_401_is_token_invalid() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(Method::POST).path("/graphql");
            then.status(401)
                .json_body(json!({"message": "Bad credentials"}));
        })
        .await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    assert!(matches!(
        a.list_inbox(InboxQuery::default()).await,
        Err(ForgeError::TokenInvalid)
    ));
}

/// Answers `fails` times with `fail`, then 200 with the user.
async fn flaky_user(
    server: &MockServer,
    fails: usize,
    status: u16,
    headers: Vec<(&'static str, &'static str)>,
    message: &'static str,
) -> Arc<AtomicUsize> {
    let n = Arc::new(AtomicUsize::new(0));
    let c = n.clone();
    server
        .mock_async(move |when, then| {
            when.method(Method::GET).path("/user");
            then.respond_with(move |_req: &HttpMockRequest| {
                if c.fetch_add(1, Ordering::SeqCst) < fails {
                    resp(status, &headers, json!({ "message": message }))
                } else {
                    resp(200, &[], user_json())
                }
            });
        })
        .await;
    n
}

#[tokio::test]
async fn secondary_limit_waits_retry_after_then_succeeds() {
    let server = MockServer::start_async().await;
    let calls = flaky_user(
        &server,
        1,
        403,
        vec![("retry-after", "7")],
        "You have exceeded a secondary rate limit.",
    )
    .await;
    let (a, clock) = adapter(&server.base_url(), CLASSIC_TOKEN);
    assert_eq!(a.viewer().await.unwrap().login, "ianwijma");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let slept = clock.slept();
    assert_eq!(slept.len(), 1);
    assert!(slept[0] >= Duration::from_secs(7) && slept[0] < Duration::from_secs(8));
}

#[tokio::test]
async fn secondary_limit_without_retry_after_waits_60s_and_gives_up_after_3() {
    let server = MockServer::start_async().await;
    let calls = flaky_user(
        &server,
        100,
        403,
        vec![],
        "You have exceeded a secondary rate limit.",
    )
    .await;
    let (a, clock) = adapter(&server.base_url(), CLASSIC_TOKEN);
    let err = a.viewer().await.unwrap_err();
    assert!(matches!(
        err,
        ForgeError::SecondaryLimit { retry_after: Some(d), .. } if d == Duration::from_secs(60)
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 4, "1 try + 3 retries");
    assert_eq!(clock.slept().len(), 3);
    assert!(clock.slept().iter().all(|d| *d >= Duration::from_secs(60)));
}

#[tokio::test]
async fn exhausted_primary_limit_is_rate_limited_until_reset() {
    let server = MockServer::start_async().await;
    flaky_user(
        &server,
        100,
        403,
        vec![
            ("x-ratelimit-limit", "5000"),
            ("x-ratelimit-remaining", "0"),
            ("x-ratelimit-reset", RESET_EPOCH),
        ],
        "API rate limit exceeded",
    )
    .await;
    let (a, clock) = adapter(&server.base_url(), CLASSIC_TOKEN);
    match a.viewer().await.unwrap_err() {
        ForgeError::RateLimited { reset_at, .. } => {
            assert_eq!(reset_at.unwrap().as_second().to_string(), RESET_EPOCH);
        }
        e => panic!("{e:?}"),
    }
    assert!(clock.slept().is_empty());
    assert_eq!(a.budget().unwrap().level, BudgetLevel::Red);
}

#[tokio::test]
async fn server_errors_retry_with_jitter_then_fail() {
    let server = MockServer::start_async().await;
    let calls = flaky_user(&server, 2, 502, vec![], "Bad gateway").await;
    let (a, clock) = adapter(&server.base_url(), CLASSIC_TOKEN);
    assert!(a.viewer().await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(clock.slept().len(), 2);

    let server = MockServer::start_async().await;
    let calls = flaky_user(&server, 100, 500, vec![], "boom").await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    assert!(matches!(
        a.viewer().await,
        Err(ForgeError::Http { status: 500, .. })
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 4);
}

#[tokio::test]
async fn sso_required_header_gives_sso_required_with_url() {
    let server = MockServer::start_async().await;
    let url = "https://github.com/orgs/acme/sso?authorization_request=abc";
    server
        .mock_async(move |when, then| {
            when.method(Method::GET).path("/user");
            then.status(403)
                .header("x-github-sso", format!("required; url={url}"))
                .json_body(
                    json!({"message": "Resource protected by organization SAML enforcement."}),
                );
        })
        .await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    match a.viewer().await.unwrap_err() {
        ForgeError::SsoRequired { url: u } => assert_eq!(u, url),
        e => panic!("{e:?}"),
    }
}

#[tokio::test]
async fn unreachable_host_is_offline() {
    let (a, _) = adapter("http://127.0.0.1:1", CLASSIC_TOKEN);
    assert!(matches!(a.viewer().await, Err(ForgeError::Offline)));
}

#[tokio::test]
async fn a_slow_answer_is_a_timeout_not_offline() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(Method::GET).path("/user");
            then.status(200)
                .delay(Duration::from_millis(1500))
                .json_body(user_json());
        })
        .await;
    let client = GitHubClient::with_request_timeout(
        Some(&server.base_url()),
        CLASSIC_TOKEN,
        Arc::new(NoSleepClock::default()),
        Duration::from_millis(200),
    )
    .unwrap();
    let a = GitHubAdapter::new(client);
    assert!(matches!(a.viewer().await, Err(ForgeError::Timeout)));
}

#[tokio::test]
async fn lowest_remaining_is_kept() {
    let server = MockServer::start_async().await;
    let n = Arc::new(AtomicUsize::new(0));
    let c = n.clone();
    server
        .mock_async(move |when, then| {
            when.method(Method::GET).path("/user");
            then.respond_with(move |_req: &HttpMockRequest| {
                let remaining = ["4500", "1200", "4800"][c.fetch_add(1, Ordering::SeqCst) % 3];
                resp(
                    200,
                    &[
                        ("x-ratelimit-limit", "5000"),
                        ("x-ratelimit-remaining", remaining),
                        ("x-ratelimit-reset", RESET_EPOCH),
                    ],
                    user_json(),
                )
            });
        })
        .await;
    let (a, _) = adapter(&server.base_url(), CLASSIC_TOKEN);
    assert!(a.budget().is_none());
    a.viewer().await.unwrap();
    assert_eq!(a.budget().unwrap().remaining, 4500);
    a.viewer().await.unwrap();
    assert_eq!(a.budget().unwrap().remaining, 1200);
    assert_eq!(a.budget().unwrap().level, BudgetLevel::Amber);
    a.viewer().await.unwrap();
    assert_eq!(a.budget().unwrap().remaining, 1200, "higher value ignored");
}

#[tokio::test]
async fn token_never_appears_in_errors_or_debug() {
    let token = "ghp_FAKEsecretSECRET1234567890";
    let mut messages: Vec<String> = Vec::new();

    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(Method::GET).path("/user");
            then.status(401)
                .json_body(json!({"message": "Bad credentials"}));
        })
        .await;
    let (a, _) = adapter(&server.base_url(), token);
    messages.push(format!("{:?}", a));
    messages.push(format!("{:?}", a.client()));
    let e = a.viewer().await.unwrap_err();
    messages.push(format!("{e} {e:?}"));

    let (a, _) = adapter("http://127.0.0.1:1", token);
    let e = a.viewer().await.unwrap_err();
    messages.push(format!("{e} {e:?}"));

    let server = MockServer::start_async().await;
    flaky_user(&server, 100, 500, vec![], "boom").await;
    let (a, _) = adapter(&server.base_url(), token);
    let e = a.viewer().await.unwrap_err();
    messages.push(format!("{e} {e:?}"));

    let server = MockServer::start_async().await;
    flaky_user(
        &server,
        100,
        403,
        vec![("retry-after", "1")],
        "secondary rate limit",
    )
    .await;
    let (a, _) = adapter(&server.base_url(), token);
    let e = a.viewer().await.unwrap_err();
    messages.push(format!("{e} {e:?}"));

    for m in messages {
        assert!(!m.contains(token), "token leaked: {m}");
        assert!(!m.contains("SECRET"), "token leaked: {m}");
    }
}
