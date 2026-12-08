//! prr test helpers: a fake GitHub on `httpmock` with hand-written fixtures.
//!
//! Dev-only for other crates. The `fake-github` binary starts the same mocks
//! for the Playwright e2e run.

use std::time::Duration;

use httpmock::server::HttpMockServerBuilder;
use httpmock::{Method, MockServer};
use serde_json::{Value, json};

pub const VIEWER_LOGIN: &str = "ianwijma";
/// Classic token: `/user` answers with `X-OAuth-Scopes`.
pub const CLASSIC_TOKEN: &str = "ghp_FAKEclassic000000000000000000000000";
/// Fine-grained token: `/user` answers without a scopes header.
pub const FINE_GRAINED_TOKEN: &str = "github_pat_FAKEfinegrained0000000000";
/// Token that gets `401 Bad credentials`.
pub const BAD_TOKEN: &str = "ghp_FAKEinvalid0000000000000000000000000";

/// Far-future reset so the budget window never rolls during a test.
pub const RESET_EPOCH: &str = "4070908800";

const USER_CLASSIC: &str = include_str!("../fixtures/user_classic.json");
const USER_FINE_GRAINED: &str = include_str!("../fixtures/user_fine_grained.json");
const REPOS_PAGE1: &str = include_str!("../fixtures/repos_page1.json");
const REPOS_PAGE2: &str = include_str!("../fixtures/repos_page2.json");
const SUGGESTED: &str = include_str!("../fixtures/suggested.json");
const PROBE: &str = include_str!("../fixtures/probe.json");
const PR_SMALL: &str = include_str!("../fixtures/prs/sandbox_1_small.json");
const PR_THREADS: &str = include_str!("../fixtures/prs/sandbox_2_threads.json");
const PR_MANYFILES: &str = include_str!("../fixtures/prs/sandbox_3_manyfiles.json");
const PR_BIGLINES: &str = include_str!("../fixtures/prs/sandbox_4_biglines.json");
const PR_DEPENDABOT: &str = include_str!("../fixtures/prs/sandbox_5_dependabot.json");
const PR_WIDGETS: &str = include_str!("../fixtures/prs/widgets_12.json");

fn parse(s: &str) -> Value {
    serde_json::from_str(s).expect("fixture is valid JSON")
}

/// The six pull request nodes, by `repo#number`.
pub fn pr_node(key: &str) -> Value {
    let raw = match key {
        "ianwijma/prr-sandbox#1" => PR_SMALL,
        "ianwijma/prr-sandbox#2" => PR_THREADS,
        "ianwijma/prr-sandbox#3" => PR_MANYFILES,
        "ianwijma/prr-sandbox#4" => PR_BIGLINES,
        "ianwijma/prr-sandbox#5" => PR_DEPENDABOT,
        "acme/widgets#12" => PR_WIDGETS,
        other => panic!("no PR fixture {other}"),
    };
    parse(raw)
}

fn search(keys: &[&str]) -> Value {
    let nodes: Vec<Value> = keys.iter().map(|k| pr_node(k)).collect();
    json!({
        "issueCount": nodes.len(),
        "pageInfo": { "hasNextPage": false, "endCursor": null },
        "nodes": nodes,
    })
}

/// Full GraphQL answer to the first inbox query (`query Inbox(`).
///
/// - reviewRequested: sandbox #2 (viewer reviewed at an older commit), widgets #12
/// - authored: sandbox #1, #3
/// - reviewedBy: sandbox #2, #4 (#4 reviewed at the current head)
/// - watched0: sandbox #1 to #5
///
/// Aliases the request did not ask for are simply ignored by the client.
pub fn inbox_response() -> Value {
    json!({
        "data": {
            "viewer": { "login": VIEWER_LOGIN },
            "rateLimit": { "cost": 5, "remaining": 4985, "limit": 5000, "resetAt": "2099-01-01T00:00:00Z" },
            "reviewRequested": search(&["ianwijma/prr-sandbox#2", "acme/widgets#12"]),
            "authored": search(&["ianwijma/prr-sandbox#1", "ianwijma/prr-sandbox#3"]),
            "reviewedBy": search(&["ianwijma/prr-sandbox#2", "ianwijma/prr-sandbox#4"]),
            "watched0": search(&[
                "ianwijma/prr-sandbox#1",
                "ianwijma/prr-sandbox#2",
                "ianwijma/prr-sandbox#3",
                "ianwijma/prr-sandbox#4",
                "ianwijma/prr-sandbox#5",
            ]),
        }
    })
}

/// Answer to the lightweight `query ViewerLogin` the adapter runs before the inbox.
pub fn viewer_login_response() -> Value {
    json!({
        "data": {
            "viewer": { "login": VIEWER_LOGIN },
            "rateLimit": { "cost": 1, "remaining": 4986, "limit": 5000, "resetAt": "2099-01-01T00:00:00Z" },
        }
    })
}

/// Rate limit headers every GitHub answer carries.
pub fn rate_headers(remaining: u32) -> Vec<(&'static str, String)> {
    vec![
        ("x-ratelimit-limit", "5000".to_owned()),
        ("x-ratelimit-remaining", remaining.to_string()),
        ("x-ratelimit-reset", RESET_EPOCH.to_owned()),
        ("x-ratelimit-resource", "core".to_owned()),
    ]
}

/// A mock GitHub with the standard fixtures mounted.
pub struct FakeGitHub {
    server: MockServer,
}

impl FakeGitHub {
    /// Start on a free port (pooled by `httpmock`).
    pub async fn start() -> Self {
        let server = MockServer::start_async().await;
        Self::mount(&server).await;
        Self { server }
    }

    /// Start on a fixed port. Runs until the process exits.
    pub async fn start_on(port: u16) -> Result<Self, String> {
        let srv = HttpMockServerBuilder::new()
            .port(port)
            .build()
            .map_err(|e| e.to_string())?;
        tokio::spawn(async move {
            let _ = srv.start().await;
        });
        let addr = format!("127.0.0.1:{port}");
        let mut up = false;
        for _ in 0..100 {
            if tokio::net::TcpStream::connect(&addr).await.is_ok() {
                up = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        if !up {
            return Err(format!("mock server did not come up on {addr}"));
        }
        let server = MockServer::connect_async(&addr).await;
        Self::mount(&server).await;
        Ok(Self { server })
    }

    /// `http://127.0.0.1:<port>`, no trailing slash.
    pub fn base_url(&self) -> String {
        self.server.base_url()
    }

    /// The underlying server, for extra mocks in a test.
    pub fn server(&self) -> &MockServer {
        &self.server
    }

    async fn mount(server: &MockServer) {
        let base = server.base_url();

        // /user: bad token, fine-grained token, then any other token (classic).
        server
            .mock_async(|when, then| {
                when.method(Method::GET)
                    .path("/user")
                    .header("authorization", format!("Bearer {BAD_TOKEN}"));
                then.status(401)
                    .header("content-type", "application/json")
                    .json_body(json!({ "message": "Bad credentials" }));
            })
            .await;
        server
            .mock_async(|when, then| {
                when.method(Method::GET)
                    .path("/user")
                    .header("authorization", format!("Bearer {FINE_GRAINED_TOKEN}"));
                let mut t = then.status(200).header("content-type", "application/json");
                for (k, v) in rate_headers(4990) {
                    t = t.header(k, v);
                }
                t.json_body(parse(USER_FINE_GRAINED));
            })
            .await;
        server
            .mock_async(|when, then| {
                when.method(Method::GET).path("/user");
                let mut t = then
                    .status(200)
                    .header("content-type", "application/json")
                    .header("x-oauth-scopes", "repo, read:org");
                for (k, v) in rate_headers(4990) {
                    t = t.header(k, v);
                }
                t.json_body(parse(USER_CLASSIC));
            })
            .await;

        // /user/repos: two pages linked by the `Link` header.
        let next = format!("{base}/user/repos?per_page=100&sort=pushed&page=2");
        server
            .mock_async(|when, then| {
                when.method(Method::GET)
                    .path("/user/repos")
                    .query_param("page", "2");
                then.status(200)
                    .header("content-type", "application/json")
                    .header("x-ratelimit-limit", "5000")
                    .header("x-ratelimit-remaining", "4988")
                    .header("x-ratelimit-reset", RESET_EPOCH)
                    .json_body(parse(REPOS_PAGE2));
            })
            .await;
        server
            .mock_async(|when, then| {
                when.method(Method::GET).path("/user/repos");
                then.status(200)
                    .header("content-type", "application/json")
                    .header(
                        "link",
                        format!("<{next}>; rel=\"next\", <{next}>; rel=\"last\""),
                    )
                    .header("x-ratelimit-limit", "5000")
                    .header("x-ratelimit-remaining", "4989")
                    .header("x-ratelimit-reset", RESET_EPOCH)
                    .json_body(parse(REPOS_PAGE1));
            })
            .await;

        // GraphQL, told apart by operation name.
        for (op, body) in [
            ("query Inbox(", inbox_response()),
            ("query Suggested(", parse(SUGGESTED)),
            ("query Probe", parse(PROBE)),
            ("query ViewerLogin", viewer_login_response()),
        ] {
            server
                .mock_async(|when, then| {
                    when.method(Method::POST).path("/graphql").body_includes(op);
                    then.status(200)
                        .header("content-type", "application/json")
                        .header("x-ratelimit-limit", "5000")
                        .header("x-ratelimit-remaining", "4985")
                        .header("x-ratelimit-reset", RESET_EPOCH)
                        .json_body(body);
                })
                .await;
        }
    }
}
