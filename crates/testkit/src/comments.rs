//! Success-shaped answers of the fake GitHub for the comment mutations (M3): line, file and PR
//! comments, replies, resolve / unresolve, edit and delete. The fake keeps no state for them, so
//! the next `PrDetail` looks the same as before.

use httpmock::{HttpMockResponse, Method, MockServer};
use serde_json::{Value, json};

use crate::RESET_EPOCH;

const PR_URL: &str = "https://github.com/ianwijma/prr-sandbox/pull/1";

fn respond(data: &Value) -> HttpMockResponse {
    HttpMockResponse::builder()
        .status(200)
        .header("content-type", "application/json")
        .header("x-ratelimit-limit", "5000")
        .header("x-ratelimit-remaining", "4972")
        .header("x-ratelimit-reset", RESET_EPOCH)
        .body(json!({ "data": data }).to_string())
        .build()
}

pub(crate) async fn mount(server: &MockServer) {
    let node = |n: u32| json!({"id": format!("PRRC_fake{n}"), "url": format!("{PR_URL}#discussion_r{n}")});
    let mutations: Vec<(&'static str, Value)> = vec![
        (
            "mutation AddLineComment(",
            json!({"addPullRequestReview": {"pullRequestReview": {
                "id": "PRR_fake2", "url": format!("{PR_URL}#pullrequestreview-2"),
                "comments": {"nodes": [node(2)]}
            }}}),
        ),
        (
            "mutation AddPrComment(",
            json!({"addComment": {"commentEdge": {"node": {"id": "IC_fake1", "url": format!("{PR_URL}#issuecomment-1")}}}}),
        ),
        (
            "mutation ReplyThread(",
            json!({"addPullRequestReviewThreadReply": {"comment": node(3)}}),
        ),
        (
            "mutation ResolveThread(",
            json!({"resolveReviewThread": {"thread": {"id": "PRT_fake1", "isResolved": true}}}),
        ),
        (
            "mutation UnresolveThread(",
            json!({"unresolveReviewThread": {"thread": {"id": "PRT_fake1", "isResolved": false}}}),
        ),
        (
            "mutation EditReviewComment(",
            json!({"updatePullRequestReviewComment": {"pullRequestReviewComment": {"id": "PRRC_fake1"}}}),
        ),
        (
            "mutation EditIssueComment(",
            json!({"updateIssueComment": {"issueComment": {"id": "IC_fake1"}}}),
        ),
        (
            "mutation DeleteReviewComment(",
            json!({"deletePullRequestReviewComment": {"clientMutationId": null}}),
        ),
        (
            "mutation DeleteIssueComment(",
            json!({"deleteIssueComment": {"clientMutationId": null}}),
        ),
    ];
    for (op, data) in mutations {
        server
            .mock_async(move |when, then| {
                when.method(Method::POST)
                    .path("/graphql")
                    .body_includes(op);
                then.respond_with(move |_req: &httpmock::HttpMockRequest| respond(&data));
            })
            .await;
    }
}
