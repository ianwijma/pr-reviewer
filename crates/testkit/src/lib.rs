//! prr test helpers: a fake GitHub on `httpmock` with hand-written fixtures.
//!
//! Dev-only for other crates. The `fake-github` binary starts the same mocks
//! for the Playwright e2e run.

use httpmock::{Method, MockServer};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};

pub mod ai;
pub mod bitbucket;
pub mod clusters;
mod comments;
pub mod large;
pub mod review;

pub use bitbucket::FakeBitbucket;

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
    try_pr_node(key).unwrap_or_else(|| panic!("no PR fixture {key}"))
}

/// Like [`pr_node`], `None` for a PR without fixture.
pub fn try_pr_node(key: &str) -> Option<Value> {
    let raw = match key {
        "ianwijma/prr-sandbox#1" => PR_SMALL,
        "ianwijma/prr-sandbox#2" => PR_THREADS,
        "ianwijma/prr-sandbox#3" => PR_MANYFILES,
        "ianwijma/prr-sandbox#4" => PR_BIGLINES,
        "ianwijma/prr-sandbox#5" => PR_DEPENDABOT,
        "acme/widgets#12" => PR_WIDGETS,
        // Look-alike PRs for the bulk screen, only with `PRR_FAKE_CLUSTERS=1`.
        // Big PRs of the WP3 large-input tests (`large.rs`), reachable by key only.
        other => return clusters::node(other).or_else(|| large::node(other)),
    };
    Some(parse(raw))
}

fn search(keys: &[&str]) -> Value {
    let nodes: Vec<Value> = keys.iter().map(|k| pr_node(k)).collect();
    json!({
        "issueCount": nodes.len(),
        "pageInfo": { "hasNextPage": false, "endCursor": null },
        "nodes": nodes,
    })
}

/// The watched login the fake knows (see `query PersonByLogin`).
pub const WATCHED_LOGIN: &str = "ada-l";

/// A PR of the watched person: a copy of fixture `base` under a new number and title.
/// Used only by the `people0` alias, so no other search shows it with another author.
fn watched_pr(base: &str, number: u64, title: &str) -> Value {
    let mut n = pr_node(base);
    let repo = n["repository"]["nameWithOwner"]
        .as_str()
        .unwrap()
        .to_owned();
    n["id"] = json!(format!("PR_kwDOWatched{number:04}"));
    n["number"] = json!(number);
    n["url"] = json!(format!("https://github.com/{repo}/pull/{number}"));
    n["title"] = json!(title);
    n["author"] = json!({ "login": WATCHED_LOGIN, "__typename": "User", "avatarUrl": null });
    n
}

/// Fake of GitHub's `author:LOGIN` search: only PRs whose author login is `login`.
fn author_search(login: &str, candidates: Vec<Value>) -> Value {
    let nodes: Vec<Value> = candidates
        .into_iter()
        .filter(|n| n["author"]["login"] == login)
        .collect();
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
    let mut review_requested = search(&["ianwijma/prr-sandbox#2", "acme/widgets#12"]);
    // `PRR_FAKE_CLUSTERS=1`: the look-alike bumps arrive as review requests.
    let extra = clusters::nodes();
    if !extra.is_empty() {
        let nodes = review_requested["nodes"].as_array_mut().expect("nodes");
        nodes.extend(extra);
        review_requested["issueCount"] = json!(nodes.len());
    }
    json!({
        "data": {
            "viewer": { "login": VIEWER_LOGIN },
            "rateLimit": { "cost": 5, "remaining": 4985, "limit": 5000, "resetAt": "2099-01-01T00:00:00Z" },
            "reviewRequested": review_requested,
            "authored": search(&["ianwijma/prr-sandbox#1", "ianwijma/prr-sandbox#3"]),
            "reviewedBy": search(&["ianwijma/prr-sandbox#2", "ianwijma/prr-sandbox#4"]),
            // Watched people (M6b): the first watched login's `author:` search.
            // Only PRs authored by the watched person (`author:` filter).
            "people0": author_search(
                WATCHED_LOGIN,
                vec![
                    watched_pr("ianwijma/prr-sandbox#4", 6, "Tune the diff cache"),
                    watched_pr("acme/widgets#12", 13, "Add widget tooltips"),
                    pr_node("ianwijma/prr-sandbox#1"),
                ],
            ),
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
    base: String,
}

/// Forward every connection on `listener` to `target` (`host:port`).
pub(crate) async fn forward(listener: TcpListener, target: String) {
    while let Ok((mut inbound, _)) = listener.accept().await {
        let target = target.clone();
        tokio::spawn(async move {
            if let Ok(mut outbound) = TcpStream::connect(&target).await {
                let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
            }
        });
    }
}

impl FakeGitHub {
    /// Start on a free port (pooled by `httpmock`).
    pub async fn start() -> Self {
        let server = MockServer::start_async().await;
        Self::mount(&server, false).await;
        let base = server.base_url();
        Self { server, base }
    }

    /// Like `start`, with canned answers for file content, the write mutations and merge
    /// options (the browser fake). Rust tests use `start` and mount their own, since the
    /// first mock registered wins in `httpmock`.
    pub async fn start_canned() -> Self {
        let server = MockServer::start_async().await;
        Self::mount(&server, true).await;
        let base = server.base_url();
        Self { server, base }
    }

    /// Like `start`, but the inbox is the generated large one (5,000 PRs over 200 repos, see `large`).
    pub async fn start_large_inbox() -> Self {
        let server = MockServer::start_async().await;
        large::mount_inbox(&server).await;
        Self::mount(&server, false).await;
        let base = server.base_url();
        Self { server, base }
    }

    /// Start reachable on a fixed port. Runs until the process exits. A local
    /// mock server (it needs closures for the stateful viewed mutations) sits
    /// behind a plain TCP forwarder, since a remote one cannot run closures.
    pub async fn start_on(port: u16) -> Result<Self, String> {
        let server = MockServer::start_async().await;
        Self::mount(&server, true).await;
        let listener = TcpListener::bind(("127.0.0.1", port))
            .await
            .map_err(|e| format!("cannot bind 127.0.0.1:{port}: {e}"))?;
        let bound = listener.local_addr().map_err(|e| e.to_string())?.port();
        tokio::spawn(forward(
            listener,
            format!("{}:{}", server.host(), server.port()),
        ));
        Ok(Self {
            server,
            base: format!("http://127.0.0.1:{bound}"),
        })
    }

    /// `http://127.0.0.1:<port>`, no trailing slash.
    pub fn base_url(&self) -> String {
        self.base.clone()
    }

    /// The underlying server, for extra mocks in a test.
    pub fn server(&self) -> &MockServer {
        &self.server
    }

    async fn mount(server: &MockServer, with_writes: bool) {
        let base = server.base_url();

        // `PRR_FAKE_LARGE_INBOX=1`: the generated 5,000 PR inbox (first mock wins, so it goes first).
        if large::inbox_enabled() {
            large::mount_inbox(server).await;
        }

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
                    .header("x-oauth-scopes", "repo, workflow, read:org");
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
            // Add check for a typed login (M6b): every login exists and is "Ada Lovelace".
            (
                "query PersonByLogin",
                json!({
                    "data": {
                        "rateLimit": { "cost": 1, "remaining": 4984, "limit": 5000, "resetAt": "2099-01-01T00:00:00Z" },
                        "user": { "id": "U_kgDOada", "login": "ada-l", "name": "Ada Lovelace", "avatarUrl": null }
                    }
                }),
            ),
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

        // Review read side (PrDetail, files, compare, viewed).
        review::mount(server, with_writes).await;
        if with_writes {
            comments::mount(server).await;
        }
    }
}
