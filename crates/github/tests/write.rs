//! Contract tests of the write side (M3 spec 4): each `ForgeAdapter` write
//! method against a mock GitHub that records every GraphQL request.

use std::sync::{Arc, Mutex};

use httpmock::{HttpMockRequest, HttpMockResponse, Method, MockServer};
use prr_core::model::{CommentKind, DiffSide, Forge, PrRef};
use prr_forge::{
    CommentSubject, ForgeAdapter, ForgeError, MergeBlockerKind, MergeMethod, MergeRequest,
    NewComment, ReviewThreadInput, ReviewVerdict, SubmitReviewInput,
};
use prr_github::{GitHubAdapter, GitHubClient, NoSleepClock};
use prr_testkit::{CLASSIC_TOKEN, FakeGitHub, RESET_EPOCH};
use serde_json::{Value, json};

const PR_ID: &str = "PR_kwDOSandbox0001";
const HEAD: &str = "1111111111111111111111111111111111111111";

type Calls = Arc<Mutex<Vec<(String, Value)>>>;

fn pr() -> PrRef {
    PrRef {
        forge: Forge::Github,
        host: "github.com".into(),
        owner: "ianwijma".into(),
        repo: "prr-sandbox".into(),
        number: 1,
    }
}

fn ok(body: Value) -> HttpMockResponse {
    HttpMockResponse::builder()
        .status(200)
        .header("content-type", "application/json")
        .header("x-ratelimit-limit", "5000")
        .header("x-ratelimit-remaining", "4000")
        .header("x-ratelimit-reset", RESET_EPOCH)
        .body(body.to_string())
        .build()
}

fn status(code: u16, body: Value) -> HttpMockResponse {
    HttpMockResponse::builder()
        .status(code)
        .header("content-type", "application/json")
        .body(body.to_string())
        .build()
}

fn gql_error(message: &str, data: Value) -> HttpMockResponse {
    ok(json!({"data": data, "errors": [{"type": "UNPROCESSABLE", "message": message}]}))
}

/// `mutation Foo($x: ...)` or `query Foo(...)` -> `Foo`.
fn op_name(query: &str) -> String {
    query
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .split('(')
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// Answers every GraphQL POST with `handler(op, variables)` and records
/// `(op, variables)`.
async fn serve(
    handler: impl Fn(&str, &Value) -> HttpMockResponse + Send + Sync + 'static,
) -> (MockServer, Calls) {
    let server = MockServer::start_async().await;
    let calls: Calls = Arc::default();
    let seen = calls.clone();
    server
        .mock_async(move |when, then| {
            when.method(Method::POST).path("/graphql");
            then.respond_with(move |req: &HttpMockRequest| {
                let body: Value = serde_json::from_str(&req.body_string()).unwrap();
                let op = op_name(body["query"].as_str().unwrap());
                let vars = body["variables"].clone();
                let resp = handler(&op, &vars);
                seen.lock().unwrap().push((op, vars));
                resp
            });
        })
        .await;
    (server, calls)
}

fn adapter(server: &MockServer) -> GitHubAdapter {
    GitHubAdapter::new(
        GitHubClient::with_clock(
            Some(&server.base_url()),
            CLASSIC_TOKEN,
            Arc::new(NoSleepClock::default()),
        )
        .unwrap(),
    )
}

fn ops(calls: &Calls) -> Vec<String> {
    calls.lock().unwrap().iter().map(|c| c.0.clone()).collect()
}

fn vars(calls: &Calls, op: &str) -> Value {
    calls
        .lock()
        .unwrap()
        .iter()
        .find(|c| c.0 == op)
        .unwrap_or_else(|| panic!("{op} was not called"))
        .1
        .clone()
}

fn line_comment(body: &str) -> NewComment {
    NewComment {
        subject: CommentSubject::Line,
        path: Some("src/a.rs".into()),
        side: Some(DiffSide::Right),
        line: Some(12),
        start_line: None,
        start_side: None,
        body: body.into(),
    }
}

fn thread(path: &str, subject: CommentSubject, body: &str) -> ReviewThreadInput {
    ReviewThreadInput {
        path: path.into(),
        subject,
        side: (subject == CommentSubject::Line).then_some(DiffSide::Right),
        line: (subject == CommentSubject::Line).then_some(7),
        start_line: None,
        start_side: None,
        body: body.into(),
    }
}

/// Happy-path answers for every mutation of the review flow.
fn review_flow(op: &str, _v: &Value) -> HttpMockResponse {
    ok(match op {
        "AddPendingReview" => {
            json!({"data": {"addPullRequestReview": {"pullRequestReview": {"id": "PRR_pending"}}}})
        }
        "AddReviewThread" => json!({"data": {"addPullRequestReviewThread": {"thread": {
            "id": "PRRT_1", "comments": {"nodes": [{"id": "PRRC_1", "url": "https://gh/c1"}]}}}}}),
        "SubmitReview" => json!({"data": {"submitPullRequestReview": {"pullRequestReview": {
            "id": "PRR_pending", "url": "https://gh/review/1"}}}}),
        "DeleteReview" => {
            json!({"data": {"deletePullRequestReview": {"pullRequestReview": {"id": "PRR_pending"}}}})
        }
        other => panic!("unexpected op {other}"),
    })
}

// ---- comments ----

#[tokio::test]
async fn pr_comment_uses_add_comment() {
    let (server, calls) = serve(|op, _| {
        assert_eq!(op, "AddPrComment");
        ok(json!({"data": {"addComment": {"commentEdge": {"node": {"id": "IC_1", "url": "https://gh/ic1"}}}}}))
    })
    .await;
    let c = NewComment {
        subject: CommentSubject::Pr,
        path: None,
        side: None,
        line: None,
        start_line: None,
        start_side: None,
        body: "hello\n\n---\n_note_".into(),
    };
    let out = adapter(&server)
        .post_comment(&pr(), PR_ID, HEAD, c)
        .await
        .unwrap();
    assert_eq!(
        (out.id.as_str(), out.url.as_str()),
        ("IC_1", "https://gh/ic1")
    );
    let v = vars(&calls, "AddPrComment");
    assert_eq!(v["pr"], PR_ID);
    assert_eq!(v["body"], "hello\n\n---\n_note_");
}

#[tokio::test]
async fn line_comment_is_one_add_review_with_a_thread() {
    let (server, calls) = serve(|_, _| {
        ok(
            json!({"data": {"addPullRequestReview": {"pullRequestReview": {
            "id": "PRR_1", "url": "https://gh/r1",
            "comments": {"nodes": [{"id": "PRRC_9", "url": "https://gh/c9"}]}}}}}),
        )
    })
    .await;
    let mut c = line_comment("nit");
    c.start_line = Some(10);
    c.start_side = Some(DiffSide::Right);
    let out = adapter(&server)
        .post_comment(&pr(), PR_ID, HEAD, c)
        .await
        .unwrap();
    assert_eq!(
        (out.id.as_str(), out.url.as_str()),
        ("PRRC_9", "https://gh/c9")
    );
    assert_eq!(ops(&calls), vec!["AddLineComment"]);
    let v = vars(&calls, "AddLineComment");
    assert_eq!(v["pr"], PR_ID);
    assert_eq!(v["oid"], HEAD);
    assert_eq!(
        v["threads"],
        json!([{"path": "src/a.rs", "body": "nit", "line": 12, "side": "RIGHT",
                "startLine": 10, "startSide": "RIGHT"}])
    );
}

#[tokio::test]
async fn line_comment_without_a_line_is_rejected_before_any_request() {
    let (server, calls) = serve(|_, _| panic!("no request expected")).await;
    let mut c = line_comment("x");
    c.line = None;
    let err = adapter(&server)
        .post_comment(&pr(), PR_ID, HEAD, c)
        .await
        .unwrap_err();
    assert!(matches!(err, ForgeError::Http { status: 422, .. }));
    assert!(calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn file_comment_is_pending_review_file_thread_then_submit() {
    let (server, calls) = serve(review_flow).await;
    let c = NewComment {
        subject: CommentSubject::File,
        path: Some("src/a.rs".into()),
        side: None,
        line: None,
        start_line: None,
        start_side: None,
        body: "whole file".into(),
    };
    let out = adapter(&server)
        .post_comment(&pr(), PR_ID, HEAD, c)
        .await
        .unwrap();
    assert_eq!(
        (out.id.as_str(), out.url.as_str()),
        ("PRRC_1", "https://gh/c1")
    );
    assert_eq!(
        ops(&calls),
        vec!["AddPendingReview", "AddReviewThread", "SubmitReview"]
    );
    let t = vars(&calls, "AddReviewThread");
    assert_eq!(t["review"], "PRR_pending");
    assert_eq!(t["subject"], "FILE");
    assert_eq!(t["path"], "src/a.rs");
    assert!(t["line"].is_null());
    let s = vars(&calls, "SubmitReview");
    assert_eq!(s["event"], "COMMENT");
    assert!(s["body"].is_null());
}

#[tokio::test]
async fn reply_resolve_unresolve_edit_delete_send_the_right_mutations() {
    let (server, calls) = serve(|op, _| {
        ok(match op {
            "ReplyThread" => json!({"data": {"addPullRequestReviewThreadReply": {"comment": {"id": "PRRC_2", "url": "https://gh/c2"}}}}),
            _ => json!({"data": {"ok": {"clientMutationId": null}}}),
        })
    })
    .await;
    let a = adapter(&server);
    let r = a.reply(&pr(), "PRRT_1", "thanks").await.unwrap();
    assert_eq!(r.id, "PRRC_2");
    a.set_thread_resolved(&pr(), "PRRT_1", true).await.unwrap();
    a.set_thread_resolved(&pr(), "PRRT_1", false).await.unwrap();
    a.edit_comment(&pr(), "PRRC_2", CommentKind::Review, "new")
        .await
        .unwrap();
    a.edit_comment(&pr(), "IC_1", CommentKind::Issue, "new2")
        .await
        .unwrap();
    a.delete_comment(&pr(), "PRRC_2", CommentKind::Review)
        .await
        .unwrap();
    a.delete_comment(&pr(), "IC_1", CommentKind::Issue)
        .await
        .unwrap();
    assert_eq!(
        ops(&calls),
        vec![
            "ReplyThread",
            "ResolveThread",
            "UnresolveThread",
            "EditReviewComment",
            "EditIssueComment",
            "DeleteReviewComment",
            "DeleteIssueComment"
        ]
    );
    assert_eq!(
        vars(&calls, "ReplyThread"),
        json!({"thread": "PRRT_1", "body": "thanks"})
    );
    assert_eq!(vars(&calls, "ResolveThread"), json!({"thread": "PRRT_1"}));
    assert_eq!(
        vars(&calls, "EditReviewComment"),
        json!({"id": "PRRC_2", "body": "new"})
    );
    assert_eq!(
        vars(&calls, "EditIssueComment"),
        json!({"id": "IC_1", "body": "new2"})
    );
    assert_eq!(vars(&calls, "DeleteIssueComment"), json!({"id": "IC_1"}));
}

#[tokio::test]
async fn close_and_reopen() {
    let (server, calls) =
        serve(|_, _| ok(json!({"data": {"x": {"pullRequest": {"id": PR_ID, "state": "CLOSED"}}}})))
            .await;
    let a = adapter(&server);
    a.set_pr_state(&pr(), PR_ID, true).await.unwrap();
    a.set_pr_state(&pr(), PR_ID, false).await.unwrap();
    assert_eq!(ops(&calls), vec!["ClosePr", "ReopenPr"]);
    assert_eq!(vars(&calls, "ClosePr"), json!({"pr": PR_ID}));
}

#[tokio::test]
async fn dismiss_review_sends_the_review_id_and_message() {
    let (server, calls) = serve(|_, _| {
        ok(json!({"data": {"dismissPullRequestReview": {"pullRequestReview": {"id": "PRR_1", "state": "DISMISSED"}}}}))
    })
    .await;
    let a = adapter(&server);
    a.dismiss_review("PRR_1", "Changed my mind").await.unwrap();
    assert_eq!(ops(&calls), vec!["DismissReview"]);
    assert_eq!(
        vars(&calls, "DismissReview"),
        json!({"review": "PRR_1", "message": "Changed my mind"})
    );
}

#[tokio::test]
async fn dismiss_review_error_is_returned_not_retried() {
    let (server, calls) = serve(|_, _| {
        gql_error(
            "Could not resolve to a node with the global id of 'x'",
            json!(null),
        )
    })
    .await;
    let a = adapter(&server);
    assert!(a.dismiss_review("x", "m").await.is_err());
    assert_eq!(ops(&calls), vec!["DismissReview"]);
}

// ---- review ----

#[tokio::test]
async fn submit_review_creates_pending_adds_threads_then_submits() {
    let (server, calls) = serve(review_flow).await;
    let input = SubmitReviewInput {
        commit_sha: HEAD.into(),
        verdict: ReviewVerdict::Approve,
        body: "looks good".into(),
        threads: vec![
            thread("a.rs", CommentSubject::Line, "one"),
            thread("b.rs", CommentSubject::File, "two"),
        ],
    };
    let out = adapter(&server)
        .submit_review(&pr(), PR_ID, input)
        .await
        .unwrap();
    assert_eq!(out.review_url.as_deref(), Some("https://gh/review/1"));
    assert_eq!(
        ops(&calls),
        vec![
            "AddPendingReview",
            "AddReviewThread",
            "AddReviewThread",
            "SubmitReview"
        ]
    );
    let pending = vars(&calls, "AddPendingReview");
    assert_eq!(pending["pr"], PR_ID);
    assert_eq!(pending["oid"], HEAD);
    let all = calls.lock().unwrap().clone();
    assert_eq!(all[1].1["subject"], "LINE");
    assert_eq!(all[1].1["line"], 7);
    assert_eq!(all[1].1["side"], "RIGHT");
    assert_eq!(all[1].1["review"], "PRR_pending");
    assert_eq!(all[2].1["subject"], "FILE");
    let s = vars(&calls, "SubmitReview");
    assert_eq!(s["event"], "APPROVE");
    assert_eq!(s["body"], "looks good");
}

#[tokio::test]
async fn verdicts_map_to_events() {
    for (verdict, event) in [
        (ReviewVerdict::Comment, "COMMENT"),
        (ReviewVerdict::RequestChanges, "REQUEST_CHANGES"),
    ] {
        let (server, calls) = serve(review_flow).await;
        let input = SubmitReviewInput {
            commit_sha: HEAD.into(),
            verdict,
            body: "s".into(),
            threads: vec![],
        };
        adapter(&server)
            .submit_review(&pr(), PR_ID, input)
            .await
            .unwrap();
        assert_eq!(vars(&calls, "SubmitReview")["event"], event);
    }
}

#[tokio::test]
async fn submit_review_rolls_back_when_a_thread_fails() {
    let (server, calls) = serve(|op, v| match op {
        "AddReviewThread" if v["path"] == "bad.rs" => gql_error(
            "Line must be part of the diff",
            json!({"addPullRequestReviewThread": null}),
        ),
        _ => review_flow(op, v),
    })
    .await;
    let input = SubmitReviewInput {
        commit_sha: HEAD.into(),
        verdict: ReviewVerdict::Comment,
        body: "s".into(),
        threads: vec![
            thread("a.rs", CommentSubject::Line, "ok"),
            thread("bad.rs", CommentSubject::Line, "bad"),
            thread("c.rs", CommentSubject::Line, "never sent"),
        ],
    };
    let err = adapter(&server)
        .submit_review(&pr(), PR_ID, input)
        .await
        .unwrap_err();
    match err {
        ForgeError::ReviewFailed {
            thread_index,
            message,
        } => {
            assert_eq!(thread_index, Some(1));
            assert!(message.contains("Line must be part of the diff"));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        ops(&calls),
        vec![
            "AddPendingReview",
            "AddReviewThread",
            "AddReviewThread",
            "DeleteReview"
        ]
    );
    assert_eq!(
        vars(&calls, "DeleteReview"),
        json!({"review": "PRR_pending"})
    );
}

#[tokio::test]
async fn submit_failure_also_deletes_the_pending_review() {
    let (server, calls) = serve(|op, v| match op {
        "SubmitReview" => gql_error(
            "Cannot approve your own pull request",
            json!({"submitPullRequestReview": null}),
        ),
        _ => review_flow(op, v),
    })
    .await;
    let input = SubmitReviewInput {
        commit_sha: HEAD.into(),
        verdict: ReviewVerdict::Approve,
        body: String::new(),
        threads: vec![],
    };
    let err = adapter(&server)
        .submit_review(&pr(), PR_ID, input)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        ForgeError::ReviewFailed {
            thread_index: None,
            ..
        }
    ));
    assert_eq!(ops(&calls).last().map(String::as_str), Some("DeleteReview"));
}

#[tokio::test]
async fn a_failed_rollback_says_a_pending_review_may_remain() {
    for failing_step in ["AddReviewThread", "SubmitReview"] {
        let (server, calls) = serve(move |op, v| match op {
            "DeleteReview" => {
                gql_error("Could not delete", json!({"deletePullRequestReview": null}))
            }
            o if o == failing_step => gql_error("Refused", json!({o: null})),
            _ => review_flow(op, v),
        })
        .await;
        let input = SubmitReviewInput {
            commit_sha: HEAD.into(),
            verdict: ReviewVerdict::Comment,
            body: "s".into(),
            threads: vec![thread("a.rs", CommentSubject::Line, "x")],
        };
        let err = adapter(&server)
            .submit_review(&pr(), PR_ID, input)
            .await
            .unwrap_err();
        let ForgeError::ReviewFailed { message, .. } = &err else {
            panic!("{failing_step}: {err:?}");
        };
        assert!(message.contains("Refused"), "{message}");
        assert!(message.contains("pending review may remain"), "{message}");
        assert!(
            message.contains("https://github.com/ianwijma/prr-sandbox/pull/1/files"),
            "{message}"
        );
        // One delete attempt, never retried.
        assert_eq!(
            ops(&calls).iter().filter(|o| *o == "DeleteReview").count(),
            1,
            "{failing_step}"
        );
    }
}

#[tokio::test]
async fn a_one_line_range_sends_no_start() {
    let (server, calls) = serve(review_flow).await;
    let mut t = thread("a.rs", CommentSubject::Line, "x");
    t.start_line = Some(7);
    t.start_side = Some(DiffSide::Right);
    let input = SubmitReviewInput {
        commit_sha: HEAD.into(),
        verdict: ReviewVerdict::Comment,
        body: String::new(),
        threads: vec![t],
    };
    adapter(&server)
        .submit_review(&pr(), PR_ID, input)
        .await
        .unwrap();
    let sent = vars(&calls, "AddReviewThread");
    assert_eq!(sent["line"], 7);
    assert!(sent["startLine"].is_null(), "{sent}");
    assert!(sent["startSide"].is_null(), "{sent}");
}

#[tokio::test]
async fn existing_pending_review_is_a_clear_error() {
    let (server, calls) = serve(|_, _| {
        ok(json!({"data": null, "errors": [{"type": "UNPROCESSABLE",
            "message": "User can only have one pending review per pull request"}]}))
    })
    .await;
    let input = SubmitReviewInput {
        commit_sha: HEAD.into(),
        verdict: ReviewVerdict::Comment,
        body: "s".into(),
        threads: vec![thread("a.rs", CommentSubject::Line, "x")],
    };
    let err = adapter(&server)
        .submit_review(&pr(), PR_ID, input)
        .await
        .unwrap_err();
    assert!(matches!(err, ForgeError::PendingReview));
    let text = err.to_string();
    assert!(text.contains("pending review on GitHub"), "{text}");
    assert!(text.contains("Files changed"), "{text}");
    assert!(text.contains("discard"), "{text}");
    // Nothing to roll back: only the first mutation ran.
    assert_eq!(ops(&calls), vec!["AddPendingReview"]);
}

// ---- merge ----

fn merge_req(method: MergeMethod, delete_branch: bool) -> MergeRequest {
    MergeRequest {
        method,
        commit_headline: "Add thing (#1)".into(),
        commit_body: "body".into(),
        delete_branch,
        expected_head_sha: HEAD.into(),
    }
}

fn merged(cross: bool) -> Value {
    json!({"data": {"mergePullRequest": {"pullRequest": {
        "id": PR_ID, "state": "MERGED", "url": "https://gh/pr/1",
        "isCrossRepository": cross, "headRef": {"id": "REF_head"}}}}})
}

#[tokio::test]
async fn merge_sends_method_message_and_expected_head_then_deletes_the_branch() {
    let (server, calls) = serve(|op, _| match op {
        "MergePr" => ok(merged(false)),
        _ => ok(json!({"data": {"deleteRef": {"clientMutationId": null}}})),
    })
    .await;
    let out = adapter(&server)
        .merge(&pr(), PR_ID, merge_req(MergeMethod::Squash, true))
        .await
        .unwrap();
    assert_eq!(out.warning, None);
    assert_eq!(ops(&calls), vec!["MergePr", "DeleteRef"]);
    assert_eq!(
        vars(&calls, "MergePr"),
        json!({"pr": PR_ID, "method": "SQUASH", "headline": "Add thing (#1)",
               "body": "body", "oid": HEAD})
    );
    assert_eq!(vars(&calls, "DeleteRef"), json!({"ref": "REF_head"}));
}

#[tokio::test]
async fn merge_keeps_the_branch_for_forks_or_when_not_asked() {
    for (cross, delete) in [(true, true), (false, false)] {
        let (server, calls) = serve(move |_, _| ok(merged(cross))).await;
        adapter(&server)
            .merge(&pr(), PR_ID, merge_req(MergeMethod::Merge, delete))
            .await
            .unwrap();
        assert_eq!(ops(&calls), vec!["MergePr"]);
    }
}

#[tokio::test]
async fn rebase_merge_sends_no_message() {
    let (server, calls) = serve(|_, _| ok(merged(false))).await;
    adapter(&server)
        .merge(&pr(), PR_ID, merge_req(MergeMethod::Rebase, false))
        .await
        .unwrap();
    let v = vars(&calls, "MergePr");
    assert_eq!(v["method"], "REBASE");
    assert!(v["headline"].is_null() && v["body"].is_null());
}

#[tokio::test]
async fn failed_branch_delete_is_a_warning_not_an_error() {
    let (server, _) = serve(|op, _| match op {
        "MergePr" => ok(merged(false)),
        _ => gql_error("Reference does not exist", json!({"deleteRef": null})),
    })
    .await;
    let out = adapter(&server)
        .merge(&pr(), PR_ID, merge_req(MergeMethod::Merge, true))
        .await
        .unwrap();
    let w = out.warning.expect("warning");
    assert!(w.contains("source branch could not be deleted"), "{w}");
}

#[tokio::test]
async fn merge_403_pat_error_is_its_own_variant() {
    // REST-style 403.
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(Method::POST).path("/graphql");
            then.status(403).json_body(json!({
                "message": "Resource not accessible by personal access token"}));
        })
        .await;
    let err = adapter(&server)
        .merge(&pr(), PR_ID, merge_req(MergeMethod::Merge, false))
        .await
        .unwrap_err();
    assert!(matches!(err, ForgeError::TokenPermission { .. }), "{err:?}");

    // GraphQL FORBIDDEN error on HTTP 200.
    let (server, _) = serve(|_, _| {
        ok(
            json!({"data": {"mergePullRequest": null}, "errors": [{"type": "FORBIDDEN",
            "message": "Resource not accessible by personal access token"}]}),
        )
    })
    .await;
    let err = adapter(&server)
        .merge(&pr(), PR_ID, merge_req(MergeMethod::Merge, false))
        .await
        .unwrap_err();
    assert!(matches!(err, ForgeError::TokenPermission { .. }), "{err:?}");
}

#[tokio::test]
async fn other_403_stays_http() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(Method::POST).path("/graphql");
            then.status(403).json_body(json!({"message": "Forbidden"}));
        })
        .await;
    let err = adapter(&server)
        .set_pr_state(&pr(), PR_ID, true)
        .await
        .unwrap_err();
    assert!(
        matches!(err, ForgeError::Http { status: 403, .. }),
        "{err:?}"
    );
}

// ---- no retry ----

#[tokio::test]
async fn mutations_are_not_retried_on_5xx() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(Method::POST).path("/graphql");
            then.status(502)
                .json_body(json!({"message": "Bad gateway"}));
        })
        .await;
    let clock = Arc::new(NoSleepClock::default());
    let a = GitHubAdapter::new(
        GitHubClient::with_clock(Some(&server.base_url()), CLASSIC_TOKEN, clock.clone()).unwrap(),
    );
    let err = a.reply(&pr(), "PRRT_1", "x").await.unwrap_err();
    assert!(
        matches!(err, ForgeError::Http { status: 502, .. }),
        "{err:?}"
    );
    assert_eq!(mock.calls_async().await, 1);
    assert!(clock.slept().is_empty());
}

#[tokio::test]
async fn mutations_do_not_sleep_on_a_secondary_limit() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(Method::POST).path("/graphql");
            then.status(403)
                .header("retry-after", "30")
                .json_body(json!({"message": "You have exceeded a secondary rate limit"}));
        })
        .await;
    let clock = Arc::new(NoSleepClock::default());
    let a = GitHubAdapter::new(
        GitHubClient::with_clock(Some(&server.base_url()), CLASSIC_TOKEN, clock.clone()).unwrap(),
    );
    let err = a
        .set_thread_resolved(&pr(), "PRRT_1", true)
        .await
        .unwrap_err();
    assert!(matches!(err, ForgeError::SecondaryLimit { .. }), "{err:?}");
    assert_eq!(mock.calls_async().await, 1);
    assert!(clock.slept().is_empty());
}

#[tokio::test]
async fn a_failed_review_step_is_not_retried_either() {
    // A 5xx on the pending-review step ends the call: no second attempt.
    let (server, calls) = serve(|_, _| status(502, json!({"message": "Bad gateway"}))).await;
    let input = SubmitReviewInput {
        commit_sha: HEAD.into(),
        verdict: ReviewVerdict::Comment,
        body: "s".into(),
        threads: vec![],
    };
    let err = adapter(&server)
        .submit_review(&pr(), PR_ID, input)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        ForgeError::ReviewFailed { .. } | ForgeError::Http { .. }
    ));
    assert_eq!(ops(&calls), vec!["AddPendingReview"]);
}

// ---- merge options ----

fn options_response(pr_node: Value, repo_extra: Value) -> Value {
    let mut repo = json!({
        "mergeCommitAllowed": true, "squashMergeAllowed": true, "rebaseMergeAllowed": false,
        "deleteBranchOnMerge": true, "viewerDefaultMergeMethod": "SQUASH",
        "pullRequest": pr_node,
    });
    if let (Some(r), Some(e)) = (repo.as_object_mut(), repo_extra.as_object()) {
        r.extend(e.clone());
    }
    json!({"data": {"repository": repo}})
}

fn pr_node(state: &str, merge_state: &str, cross: bool) -> Value {
    json!({
        "state": state, "isDraft": false, "mergeable": "MERGEABLE",
        "mergeStateStatus": merge_state, "reviewDecision": "REVIEW_REQUIRED",
        "headRefOid": HEAD, "isCrossRepository": cross, "headRef": {"id": "REF_head"},
        "mergeHeadline": "Merge pull request #1", "squashHeadline": "Add thing (#1)",
        "rebaseHeadline": "", "mergeBody": "from branch", "squashBody": "* a\n* b",
        "rebaseBody": "",
        "commits": {"nodes": [{"commit": {"statusCheckRollup": {"contexts": {"nodes": [
            {"__typename": "CheckRun", "name": "build", "status": "COMPLETED",
             "conclusion": "FAILURE", "detailsUrl": null, "isRequired": true},
            {"__typename": "CheckRun", "name": "docs", "status": "COMPLETED",
             "conclusion": "FAILURE", "detailsUrl": null, "isRequired": false},
            {"__typename": "StatusContext", "context": "ci/legacy", "state": "PENDING",
             "targetUrl": null, "isRequired": true}
        ]}}}}]}
    })
}

#[tokio::test]
async fn merge_options_maps_methods_texts_and_blockers() {
    let (server, calls) = serve(|_, _| {
        ok(options_response(
            pr_node("OPEN", "BLOCKED", false),
            json!({}),
        ))
    })
    .await;
    let o = adapter(&server).merge_options(&pr()).await.unwrap();
    assert_eq!(o.allowed, vec![MergeMethod::Merge, MergeMethod::Squash]);
    assert_eq!(o.default_method, MergeMethod::Squash);
    assert!(o.delete_branch_default && o.can_delete_branch);
    assert_eq!(o.head_sha, HEAD);
    assert_eq!(o.headlines.merge, "Merge pull request #1");
    assert_eq!(o.headlines.squash, "Add thing (#1)");
    assert_eq!(o.bodies.squash, "* a\n* b");
    let kinds: Vec<_> = o
        .blockers
        .iter()
        .map(|b| (b.kind, b.label.as_str()))
        .collect();
    assert_eq!(
        kinds,
        vec![
            (MergeBlockerKind::Approvals, "Review required"),
            (MergeBlockerKind::Checks, "build"),
            (MergeBlockerKind::Checks, "ci/legacy"),
        ]
    );
    assert!(o.warnings.is_empty());
    let v = vars(&calls, "MergeOptions");
    assert_eq!(
        v,
        json!({"owner": "ianwijma", "name": "prr-sandbox", "number": 1})
    );
}

#[tokio::test]
async fn merge_options_default_falls_back_to_an_allowed_method_and_forks_cannot_delete() {
    let (server, _) = serve(|_, _| {
        ok(options_response(
            pr_node("OPEN", "CLEAN", true),
            json!({"mergeCommitAllowed": false, "squashMergeAllowed": false,
                   "rebaseMergeAllowed": true, "deleteBranchOnMerge": false}),
        ))
    })
    .await;
    let o = adapter(&server).merge_options(&pr()).await.unwrap();
    assert_eq!(o.allowed, vec![MergeMethod::Rebase]);
    assert_eq!(o.default_method, MergeMethod::Rebase);
    assert!(!o.can_delete_branch && !o.delete_branch_default);
    assert!(o.blockers.is_empty());
}

#[tokio::test]
async fn merge_options_of_an_unknown_pr_is_not_found() {
    let (server, _) =
        serve(|_, _| ok(json!({"data": {"repository": {"pullRequest": null}}}))).await;
    assert!(matches!(
        adapter(&server).merge_options(&pr()).await,
        Err(ForgeError::NotFound)
    ));
}

// ---- file content ----

fn blob(v: Value) -> HttpMockResponse {
    ok(json!({"data": {"repository": {"object": v}}}))
}

#[tokio::test]
async fn get_file_reads_text_and_flags_binary_truncated_missing() {
    let (server, calls) = serve(|_, v| {
        let expr = v["expr"].as_str().unwrap();
        if expr.ends_with(":a.rs") {
            blob(json!({"text": "fn main() {}\n", "isBinary": false, "isTruncated": false, "byteSize": 13}))
        } else if expr.ends_with(":img.png") {
            blob(json!({"text": null, "isBinary": true, "isTruncated": false, "byteSize": 900}))
        } else if expr.ends_with(":big.json") {
            blob(json!({"text": "{", "isBinary": false, "isTruncated": true, "byteSize": 5_000_000}))
        } else if expr.ends_with(":over.txt") {
            blob(json!({"text": "x", "isBinary": false, "isTruncated": false, "byteSize": 1_048_577}))
        } else {
            blob(Value::Null)
        }
    })
    .await;
    let a = adapter(&server);

    let f = a.get_file(&pr(), HEAD, "a.rs").await.unwrap();
    assert_eq!(f.text.as_deref(), Some("fn main() {}\n"));
    assert!(!f.binary && !f.too_large);
    assert_eq!((f.path.as_str(), f.sha.as_str()), ("a.rs", HEAD));
    assert_eq!(vars(&calls, "FileContent")["expr"], format!("{HEAD}:a.rs"));

    let f = a.get_file(&pr(), HEAD, "img.png").await.unwrap();
    assert!(f.binary && f.text.is_none());
    for p in ["big.json", "over.txt"] {
        let f = a.get_file(&pr(), HEAD, p).await.unwrap();
        assert!(f.too_large && f.text.is_none(), "{p}");
    }
    let f = a.get_file(&pr(), HEAD, "missing.rs").await.unwrap();
    assert!(f.text.is_none() && !f.binary && !f.too_large);
}

#[tokio::test]
async fn get_file_rejects_a_bad_sha() {
    let (server, calls) = serve(|_, _| panic!("no request expected")).await;
    assert!(
        adapter(&server)
            .get_file(&pr(), "HEAD:../x", "a.rs")
            .await
            .is_err()
    );
    assert!(calls.lock().unwrap().is_empty());
}

// ---- caps and comment kind ----

#[test]
fn caps_list_only_what_is_implemented() {
    let a = GitHubAdapter::new(GitHubClient::new(None, CLASSIC_TOKEN).unwrap());
    let c = a.caps();
    assert!(c.pending_review && c.suggestions && c.file_comments && c.reopen);
    assert!(!c.auto_merge && !c.update_branch && !c.reactions);
    // M4 caps: decision 90 (no PR-level replies), queue and atomic review on GitHub.
    assert!(!c.pr_comment_replies && !c.tasks);
    assert!(c.merge_queue && c.atomic_review);
}

#[tokio::test]
async fn comments_carry_their_kind() {
    let fake = FakeGitHub::start().await;
    let a = GitHubAdapter::new(
        GitHubClient::with_clock(
            Some(&fake.base_url()),
            CLASSIC_TOKEN,
            Arc::new(NoSleepClock::default()),
        )
        .unwrap(),
    );
    let d = a.get_pr(&pr()).await.unwrap();
    assert!(!d.comments.is_empty() && !d.threads.is_empty());
    assert!(d.comments.iter().all(|c| c.kind == CommentKind::Issue));
    assert!(
        d.threads
            .iter()
            .flat_map(|t| &t.comments)
            .all(|c| c.kind == CommentKind::Review)
    );
}
