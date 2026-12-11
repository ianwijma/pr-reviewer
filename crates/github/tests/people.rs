//! Watched people on GitHub (M6b): the aliased author searches, their mapping to the People
//! section and the add check (`user(login:)`).

use std::sync::{Arc, Mutex};

use httpmock::{HttpMockRequest, HttpMockResponse, Method, MockServer};
use prr_core::model::Section;
use prr_forge::{ForgeAdapter, ForgeError, InboxQuery, WatchedPersonRef};
use prr_github::{GitHubAdapter, GitHubClient, NoSleepClock};
use prr_testkit::{CLASSIC_TOKEN, pr_node};
use serde_json::{Value, json};

fn adapter(base: &str) -> GitHubAdapter {
    let clock = Arc::new(NoSleepClock::default());
    GitHubAdapter::new(GitHubClient::with_clock(Some(base), CLASSIC_TOKEN, clock).unwrap())
}

fn search(keys: &[&str]) -> Value {
    let nodes: Vec<Value> = keys.iter().map(|k| pr_node(k)).collect();
    json!({
        "issueCount": nodes.len(),
        "pageInfo": { "hasNextPage": false, "endCursor": null },
        "nodes": nodes,
    })
}

fn person(user: &str, login: &str, group: &str) -> WatchedPersonRef {
    WatchedPersonRef {
        user_id: user.into(),
        login: login.into(),
        group: group.into(),
        person: login.into(),
    }
}

fn answer(extra: Value) -> Value {
    let mut data = json!({
        "viewer": { "login": "ianwijma" },
        "rateLimit": { "cost": 1, "remaining": 4000, "limit": 5000, "resetAt": "2099-01-01T00:00:00Z" },
        "reviewRequested": search(&[]),
        "authored": search(&[]),
        "reviewedBy": search(&[]),
    });
    data.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    json!({ "data": data })
}

/// Serves `body` to every inbox query and records the request bodies.
async fn serve(server: &MockServer, body: Value) -> Arc<Mutex<Vec<Value>>> {
    let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
    let s = seen.clone();
    server
        .mock_async(move |when, then| {
            when.method(Method::POST).path("/graphql");
            then.respond_with(move |req: &HttpMockRequest| {
                let b: Value = serde_json::from_str(&req.body_string()).unwrap();
                s.lock().unwrap().push(b);
                HttpMockResponse::builder()
                    .status(200)
                    .header("content-type", "application/json")
                    .body(body.to_string())
                    .build()
            });
        })
        .await;
    seen
}

#[tokio::test]
async fn one_aliased_search_per_person_skips_archived_repos() {
    let server = MockServer::start_async().await;
    let seen = serve(
        &server,
        answer(json!({
            "people0": search(&["ianwijma/prr-sandbox#5"]),
            "people1": search(&[]),
        })),
    )
    .await;
    let a = adapter(&server.base_url());
    let page = a
        .list_inbox(InboxQuery {
            viewer_login: Some("ianwijma".into()),
            people: vec![
                person("U_dep", "dependabot", "Bots"),
                person("U_dep", "dependabot", "Everyone"),
                person("U_bob", "bob", "Everyone"),
            ],
            ..InboxQuery::default()
        })
        .await
        .unwrap();

    // One request, two people aliases (the same login in two groups shares one).
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let vars = &seen[0]["variables"];
    let queries: Vec<&str> = ["q3", "q4"]
        .iter()
        .map(|k| vars[*k].as_str().unwrap())
        .collect();
    assert_eq!(
        queries,
        [
            "is:pr is:open archived:false author:dependabot",
            "is:pr is:open archived:false author:bob"
        ]
    );
    assert!(vars.get("q5").is_none());
    let text = seen[0]["query"].as_str().unwrap();
    assert!(text.contains("people0: search("));
    assert!(text.contains("people1: search("));

    // Mapped to People, not Watched, with both reasons on the one row.
    assert_eq!(page.prs.len(), 1);
    let pr = &page.prs[0];
    assert_eq!(pr.sections, vec![Section::WatchedAuthor]);
    let groups: Vec<&str> = pr.watched_by.iter().map(|r| r.group.as_str()).collect();
    assert_eq!(groups, vec!["Bots", "Everyone"]);
    assert!(page.failed_sections.is_empty());
    assert!(page.failed_watched.is_empty());
}

#[tokio::test]
async fn one_failed_person_search_skips_only_that_person() {
    let server = MockServer::start_async().await;
    let mut body = answer(json!({
        "people0": Value::Null,
        "people1": search(&["ianwijma/prr-sandbox#5"]),
    }));
    body["errors"] = json!([{"type": "NOT_FOUND", "message": "gone", "path": ["people0"]}]);
    serve(&server, body).await;
    let a = adapter(&server.base_url());
    let page = a
        .list_inbox(InboxQuery {
            viewer_login: Some("ianwijma".into()),
            people: vec![
                person("U_old", "renamed-away", "Team"),
                person("U_bob", "bob", "Team"),
            ],
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    // The section is not failed (stale rows of the others go away); bob's row arrives.
    assert!(page.failed_sections.is_empty());
    assert_eq!(page.prs.len(), 1);
    assert_eq!(page.prs[0].sections, vec![Section::WatchedAuthor]);
    assert!(page.warnings.iter().any(|w| w.contains("people0")));
}

#[tokio::test]
async fn a_person_pr_that_is_also_review_requested_is_one_row_in_both_sections() {
    let server = MockServer::start_async().await;
    serve(
        &server,
        answer(json!({
            "reviewRequested": search(&["ianwijma/prr-sandbox#5"]),
            "people0": search(&["ianwijma/prr-sandbox#5"]),
        })),
    )
    .await;
    let a = adapter(&server.base_url());
    let page = a
        .list_inbox(InboxQuery {
            viewer_login: Some("ianwijma".into()),
            people: vec![person("U_dep", "dependabot", "Bots")],
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(page.prs.len(), 1);
    assert_eq!(
        page.prs[0].sections,
        vec![Section::ReviewRequested, Section::WatchedAuthor]
    );
    assert_eq!(page.prs[0].watched_by.len(), 1);
}

#[tokio::test]
async fn a_failed_person_search_is_not_a_section_or_watched_failure() {
    let server = MockServer::start_async().await;
    let mut body = answer(json!({ "people0": Value::Null }));
    body["errors"] = json!([{"type": "FORBIDDEN", "message": "nope"}]);
    serve(&server, body).await;
    let a = adapter(&server.base_url());
    let page = a
        .list_inbox(InboxQuery {
            viewer_login: Some("ianwijma".into()),
            people: vec![person("U_bob", "bob", "G")],
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    assert!(page.failed_sections.is_empty());
    assert!(page.failed_watched.is_empty());
}

#[tokio::test]
async fn add_check_reads_the_user_and_rejects_unknown_logins() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(Method::POST)
                .path("/graphql")
                .body_includes("PersonByLogin")
                .body_includes("\"login\":\"octocat\"");
            then.status(200).json_body(json!({"data": {
                "rateLimit": {"cost": 1, "remaining": 4000, "limit": 5000, "resetAt": "2099-01-01T00:00:00Z"},
                "user": {"id": "MDQ6VXNlcjE=", "login": "octocat", "name": "The Octocat", "avatarUrl": "https://a/o.png"}
            }}));
        })
        .await;
    server
        .mock_async(|when, then| {
            when.method(Method::POST)
                .path("/graphql")
                .body_includes("PersonByLogin")
                .body_includes("\"login\":\"nobody-here\"");
            then.status(200).json_body(json!({
                "data": {"rateLimit": {"cost": 1, "remaining": 4000, "limit": 5000, "resetAt": "2099-01-01T00:00:00Z"}, "user": null},
                "errors": [{"type": "NOT_FOUND", "message": "Could not resolve to a User"}]
            }));
        })
        .await;
    let a = adapter(&server.base_url());
    let p = a.resolve_person(" @octocat ").await.unwrap();
    assert_eq!(p.user_id, "MDQ6VXNlcjE=");
    assert_eq!(p.login, "octocat");
    assert_eq!(p.display_name.as_deref(), Some("The Octocat"));
    assert!(matches!(
        a.resolve_person("nobody-here").await,
        Err(ForgeError::NotFound)
    ));
    // Not a login at all: no request.
    assert!(matches!(
        a.resolve_person("a b").await,
        Err(ForgeError::NotFound)
    ));
}
