//! Serve a recorded JSON fixture, assert the request header, read a response
//! header (rate limit) back through reqwest.
const FIXTURE: &str = include_str!("../fixtures/github_pr.json");

#[tokio::test]
async fn wiremock_serves_fixture_and_asserts_header() {
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/o/r/pulls/42"))
        .and(header("authorization", "Bearer dummy-token"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(FIXTURE, "application/json")
                .insert_header("x-ratelimit-remaining", "4999"),
        )
        .expect(1) // verified on drop: exactly one matching request
        .mount(&server)
        .await;

    let client = reqwest::Client::new();
    let url = format!("{}/repos/o/r/pulls/42", server.uri());

    // Without the header: no mock matches, wiremock answers 404.
    let r = client.get(&url).send().await.unwrap();
    assert_eq!(r.status(), 404);

    let r = client.get(&url).bearer_auth("dummy-token").send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["x-ratelimit-remaining"], "4999");
    let body: serde_json::Value = r.json().await.unwrap();
    assert_eq!(body["number"], 42);
    assert_eq!(body["user"]["login"], "octo-fixture");
}

#[tokio::test]
async fn httpmock_serves_fixture_and_asserts_header() {
    use httpmock::prelude::*;

    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(GET)
                .path("/repos/o/r/pulls/42")
                .header("authorization", "Bearer dummy-token");
            then.status(200)
                .header("content-type", "application/json")
                .header("x-ratelimit-remaining", "4999")
                .body(FIXTURE);
        })
        .await;

    let client = reqwest::Client::new();
    let url = server.url("/repos/o/r/pulls/42");

    let r = client.get(&url).send().await.unwrap();
    assert_eq!(r.status(), 404); // unmatched

    let r = client.get(&url).bearer_auth("dummy-token").send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["x-ratelimit-remaining"], "4999");
    let body: serde_json::Value = r.json().await.unwrap();
    assert_eq!(body["number"], 42);
    mock.assert_async().await; // exactly one match
}
