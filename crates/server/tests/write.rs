//! Write API integration tests (M3 spec 5) against the fake GitHub.
//!
//! The fake serves the read side. Each test mounts the mutations it expects
//! (httpmock, matched by operation name and body) and counts their hits.

use std::net::SocketAddr;
use std::sync::Arc;

use httpmock::{Method, Mock};
use prr_core::db::Db;
use prr_core::disclosure::DISCLOSURE_NOTE;
use prr_core::secrets::{MemoryStore, SecretStore};
use prr_core::write::{AuditQuery, AuditResult};
use prr_server::{Asset, AssetSource, ServerConfig, serve};
use prr_testkit::review::PR1_HEAD;
use prr_testkit::{CLASSIC_TOKEN, FakeGitHub};
use reqwest::Client;
use serde_json::{Value, json};

const SESSION: &str = "session-token-FAKE";
const SANDBOX1: &str = "github:github.com/ianwijma/prr-sandbox#1";
/// Review thread of sandbox #1 (comments by alice, then by the viewer).
const THREAD: &str = "PRRT_kwDOSandbox0001T1";
const ALICE_REVIEW_COMMENT: &str = "PRRC_kwDOSandbox0001T1C1";
const MY_REVIEW_COMMENT: &str = "PRRC_kwDOSandbox0001T1C2";
const MY_ISSUE_COMMENT: &str = "IC_kwDOSandbox0001C2";
const ALICE_ISSUE_COMMENT: &str = "IC_kwDOSandbox0001C1";
/// What the footer looks like inside a JSON string.
const FOOTER_JSON: &str = r"\n\n---\n_Posted with prr · AI-assisted review_";

struct NoAssets;
impl AssetSource for NoAssets {
    fn get(&self, _path: &str) -> Option<Asset> {
        None
    }
}

#[derive(Debug, Clone)]
struct Shared(Arc<MemoryStore>);

impl SecretStore for Shared {
    fn get(&self, key: &str) -> prr_core::secrets::SecretResult<Option<String>> {
        self.0.get(key)
    }
    fn set(&self, key: &str, value: &str) -> prr_core::secrets::SecretResult<()> {
        self.0.set(key, value)
    }
    fn delete(&self, key: &str) -> prr_core::secrets::SecretResult<()> {
        self.0.delete(key)
    }
    fn kind(&self) -> prr_core::secrets::StoreKind {
        prr_core::secrets::StoreKind::Memory
    }
}

struct Env {
    addr: SocketAddr,
    c: Client,
    db: Db,
    _dir: tempfile::TempDir,
}

async fn start(github: &str) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let paths = prr_core::paths::Paths::new(dir.path());
    let db = Db::open_in_memory().await.unwrap();
    let store = Arc::new(MemoryStore::new());
    let mut cfg = ServerConfig::new(0, SESSION.into(), Arc::new(NoAssets), paths, db.clone());
    cfg.secrets = Some(Box::new(Shared(store)));
    cfg.github_api_url = Some(github.to_owned());
    let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();
    Env {
        addr,
        c: Client::new(),
        db,
        _dir: dir,
    }
}

fn enc(key: &str) -> String {
    key.replace(':', "%3A")
        .replace('/', "%2F")
        .replace('#', "%23")
}

fn pr(path: &str) -> String {
    format!("/api/prs/{}{path}", enc(SANDBOX1))
}

impl Env {
    fn req(&self, m: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.c
            .request(m, format!("http://{}{path}", self.addr))
            .header("cookie", format!("prr_session={SESSION}"))
    }

    async fn send(&self, rb: reqwest::RequestBuilder) -> (u16, Value) {
        let r = rb.send().await.unwrap();
        let status = r.status().as_u16();
        let text = r.text().await.unwrap();
        let v = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        (status, v)
    }

    async fn get(&self, path: &str) -> (u16, Value) {
        self.send(self.req(reqwest::Method::GET, path)).await
    }

    async fn post(&self, path: &str, body: &Value) -> (u16, Value) {
        self.send(self.req(reqwest::Method::POST, path).json(body))
            .await
    }

    async fn put(&self, path: &str, body: &Value) -> (u16, Value) {
        self.send(self.req(reqwest::Method::PUT, path).json(body))
            .await
    }

    async fn patch(&self, path: &str, body: &Value) -> (u16, Value) {
        self.send(self.req(reqwest::Method::PATCH, path).json(body))
            .await
    }

    async fn delete(&self, path: &str) -> (u16, Value) {
        self.send(self.req(reqwest::Method::DELETE, path)).await
    }

    async fn connect(&self) {
        let (s, v) = self
            .post("/api/accounts/github", &json!({ "token": CLASSIC_TOKEN }))
            .await;
        assert_eq!(s, 200, "{v}");
        let account = self.db.list_accounts().await.unwrap().remove(0);
        self.db
            .replace_watched_repos(
                account.id,
                vec![prr_core::db::NewWatchedRepo {
                    owner: "ianwijma".into(),
                    repo: "prr-sandbox".into(),
                    enabled: true,
                }],
            )
            .await
            .unwrap();
    }

    async fn audit(&self) -> Vec<prr_core::write::AuditEntry> {
        self.db
            .query_audit(AuditQuery::default())
            .await
            .unwrap()
            .entries
    }

    async fn draft(&self, body: &str, path: &str, line: u32) -> Value {
        let (s, v) = self
            .post(
                &pr("/drafts"),
                &json!({"subject": "line", "path": path, "side": "right", "line": line, "body": body, "expectedHeadSha": PR1_HEAD}),
            )
            .await;
        assert_eq!(s, 200, "{v}");
        v
    }
}

async fn ready() -> (FakeGitHub, Env) {
    let fake = FakeGitHub::start().await;
    let env = start(&fake.base_url()).await;
    env.connect().await;
    (fake, env)
}

fn gql_ok(data: &Value) -> Value {
    json!({ "data": data })
}

fn gql_err(message: &str) -> Value {
    json!({ "data": null, "errors": [{ "message": message }] })
}

/// Mount a GraphQL answer for the operation whose text contains `op`, optionally
/// only when the request body contains `needle`.
async fn mount<'a>(
    fake: &'a FakeGitHub,
    op: &'static str,
    needle: Option<&str>,
    answer: Value,
) -> Mock<'a> {
    let needle = needle.map(str::to_owned);
    fake.server()
        .mock_async(move |when, then| {
            let mut w = when.method(Method::POST).path("/graphql").body_includes(op);
            if let Some(n) = needle {
                w = w.body_includes(n);
            }
            let _ = w;
            then.status(200)
                .header("content-type", "application/json")
                .json_body(answer);
        })
        .await
}

fn posted(id: &str) -> Value {
    json!({ "id": id, "url": format!("https://github.com/ianwijma/prr-sandbox/pull/1#{id}") })
}

fn pr_comment_answer() -> Value {
    gql_ok(&json!({"addComment": {"commentEdge": {"node": posted("IC_new")}}}))
}

#[tokio::test]
async fn drafts_are_stored_edited_and_deleted() {
    let (_fake, env) = ready().await;
    let (s, v) = env.get(&pr("/drafts")).await;
    assert_eq!((s, v), (200, json!([])));

    let d1 = env.draft("first", "src/a.rs", 12).await;
    assert_eq!(d1["headSha"], PR1_HEAD);
    assert_eq!(d1["state"], "draft");
    assert_eq!(d1["origin"], "human");
    assert_eq!(d1["side"], "right");
    let (s, d2) = env
        .post(
            &pr("/drafts"),
            &json!({"subject": "file", "path": "src/b.rs", "side": "left", "line": 3, "body": "file note", "origin": "ai", "expectedHeadSha": PR1_HEAD}),
        )
        .await;
    assert_eq!(s, 200, "{d2}");
    assert_eq!(d2["subject"], "file");
    assert_eq!(d2["origin"], "ai");
    assert!(
        d2.get("line").is_none_or(Value::is_null),
        "file drafts hold no line"
    );

    let (_, list) = env.get(&pr("/drafts")).await;
    assert_eq!(list.as_array().unwrap().len(), 2);

    let id1 = d1["id"].as_i64().unwrap();
    let (s, v) = env
        .patch(
            &pr(&format!("/drafts/{id1}")),
            &json!({"body": "first, edited"}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["body"], "first, edited");

    // A draft of another PR is not reachable through this one.
    let (s, _) = env
        .delete(&format!(
            "/api/prs/{}/drafts/{id1}",
            enc("github:github.com/ianwijma/prr-sandbox#2")
        ))
        .await;
    assert_eq!(s, 404);

    let (s, _) = env.delete(&pr(&format!("/drafts/{id1}"))).await;
    assert_eq!(s, 204);
    let (_, list) = env.get(&pr("/drafts")).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    let (s, _) = env.delete(&pr("/drafts")).await;
    assert_eq!(s, 204);
    let (_, list) = env.get(&pr("/drafts")).await;
    assert_eq!(list, json!([]));
}

#[tokio::test]
async fn invalid_drafts_are_rejected() {
    let (_fake, env) = ready().await;
    for body in [
        json!({"subject": "line", "path": "a", "side": "right", "line": 1, "body": "  ", "expectedHeadSha": PR1_HEAD}),
        json!({"subject": "line", "path": "a", "body": "x", "expectedHeadSha": PR1_HEAD}),
        json!({"subject": "line", "path": "a", "side": "right", "line": 0, "body": "x", "expectedHeadSha": PR1_HEAD}),
        json!({"subject": "line", "path": "a", "side": "right", "line": 3, "startLine": 5, "body": "x", "expectedHeadSha": PR1_HEAD}),
        json!({"subject": "line", "path": "", "side": "right", "line": 1, "body": "x", "expectedHeadSha": PR1_HEAD}),
    ] {
        let (s, v) = env.post(&pr("/drafts"), &body).await;
        assert_eq!(s, 400, "{body}: {v}");
    }
    let (s, _) = env.patch(&pr("/drafts/999"), &json!({"body": "x"})).await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn review_draft_round_trips() {
    let (_fake, env) = ready().await;
    let (s, v) = env.get(&pr("/review-draft")).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["summary"], "");
    assert!(v.get("verdict").is_none_or(Value::is_null));
    let (s, v) = env
        .put(
            &pr("/review-draft"),
            &json!({"verdict": "requestChanges", "summary": "Needs work"}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let (_, v) = env.get(&pr("/review-draft")).await;
    assert_eq!(v["verdict"], "requestChanges");
    assert_eq!(v["summary"], "Needs work");
    let (s, _) = env
        .put(
            &pr("/review-draft"),
            &json!({"verdict": "nope", "summary": ""}),
        )
        .await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn pr_comment_carries_the_disclosure_and_is_audited() {
    let (fake, env) = ready().await;
    let exact = format!(r#""body":"Looks good{FOOTER_JSON}""#);
    let m = mount(
        &fake,
        "mutation AddPrComment",
        Some(&exact),
        pr_comment_answer(),
    )
    .await;
    let (s, v) = env
        .post(
            &pr("/comments"),
            &json!({"subject": "pr", "body": "Looks good  \n"}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["ok"], true);
    assert!(v["url"].as_str().unwrap().contains("IC_new"));
    m.assert_calls_async(1).await;

    let rows = env.audit().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].summary, "Comment posted on the PR");
    assert_eq!(rows[0].result, AuditResult::Ok);
    assert_eq!(rows[0].pr_key.as_deref(), Some(SANDBOX1));
    assert_eq!(rows[0].repo.as_deref(), Some("ianwijma/prr-sandbox"));
    assert_eq!(rows[0].number, Some(1));
    // The audit row never holds the body.
    assert!(!rows[0].summary.contains("Looks good"));
}

#[tokio::test]
async fn line_and_file_comments_post_with_the_disclosure() {
    let (fake, env) = ready().await;
    let line_answer = gql_ok(&json!({"addPullRequestReview": {"pullRequestReview": {
        "id": "PRR_1", "url": "https://github.com/x/pull/1#r1",
        "comments": {"nodes": [posted("PRRC_new")]}
    }}}));
    let line = mount(
        &fake,
        "mutation AddLineComment",
        Some(&format!(r#""body":"Nit{FOOTER_JSON}""#)),
        line_answer,
    )
    .await;
    let (s, v) = env
        .post(
            &pr("/comments"),
            &json!({"subject": "line", "path": "src/a.rs", "side": "right", "line": 12, "body": "Nit", "expectedHeadSha": PR1_HEAD}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    line.assert_calls_async(1).await;

    let pending = mount(
        &fake,
        "mutation AddPendingReview",
        None,
        gql_ok(&json!({"addPullRequestReview": {"pullRequestReview": {"id": "PRR_2"}}})),
    )
    .await;
    let thread = mount(
        &fake,
        "mutation AddReviewThread",
        Some(&format!(r#""body":"File note{FOOTER_JSON}""#)),
        gql_ok(&json!({"addPullRequestReviewThread": {"thread": {
            "id": "T", "comments": {"nodes": [posted("PRRC_file")]}
        }}})),
    )
    .await;
    let submit = mount(
        &fake,
        "mutation SubmitReview",
        None,
        gql_ok(&json!({"submitPullRequestReview": {"pullRequestReview": {
            "id": "PRR_2", "url": "https://github.com/x/pull/1#r2", "comments": {"nodes": []}
        }}})),
    )
    .await;
    let (s, v) = env
        .post(
            &pr("/comments"),
            &json!({"subject": "file", "path": "src/b.rs", "body": "File note", "expectedHeadSha": PR1_HEAD}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    pending.assert_calls_async(1).await;
    thread.assert_calls_async(1).await;
    submit.assert_calls_async(1).await;

    let summaries: Vec<String> = env.audit().await.into_iter().map(|r| r.summary).collect();
    assert_eq!(
        summaries,
        vec![
            "File comment posted (src/b.rs)".to_owned(),
            "Line comment posted (src/a.rs:12)".to_owned(),
        ]
    );

    // A line comment without a line never reaches the forge.
    let (s, _) = env
        .post(
            &pr("/comments"),
            &json!({"subject": "line", "path": "src/a.rs", "body": "x"}),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = env
        .post(&pr("/comments"), &json!({"subject": "pr", "body": " "}))
        .await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn reply_and_resolve_are_written_and_audited() {
    let (fake, env) = ready().await;
    let reply = mount(
        &fake,
        "mutation ReplyThread",
        Some(&format!(r#""body":"Agreed{FOOTER_JSON}""#)),
        gql_ok(&json!({"addPullRequestReviewThreadReply": {"comment": posted("PRRC_reply")}})),
    )
    .await;
    let resolve = mount(
        &fake,
        "mutation ResolveThread",
        Some(THREAD),
        gql_ok(&json!({"resolveReviewThread": {"thread": {"id": THREAD, "isResolved": true}}})),
    )
    .await;
    let unresolve = mount(
        &fake,
        "mutation UnresolveThread",
        Some(THREAD),
        gql_ok(&json!({"unresolveReviewThread": {"thread": {"id": THREAD, "isResolved": false}}})),
    )
    .await;
    let (s, v) = env
        .post(
            &pr(&format!("/threads/{THREAD}/replies")),
            &json!({"body": "Agreed"}),
        )
        .await;
    assert_eq!((s, &v["ok"]), (200, &json!(true)), "{v}");
    let (s, _) = env
        .put(
            &pr(&format!("/threads/{THREAD}/resolved")),
            &json!({"resolved": true}),
        )
        .await;
    assert_eq!(s, 200);
    let (s, _) = env
        .put(
            &pr(&format!("/threads/{THREAD}/resolved")),
            &json!({"resolved": false}),
        )
        .await;
    assert_eq!(s, 200);
    reply.assert_calls_async(1).await;
    resolve.assert_calls_async(1).await;
    unresolve.assert_calls_async(1).await;

    let actions: Vec<String> = env
        .audit()
        .await
        .into_iter()
        .map(|r| {
            serde_json::to_value(r.action)
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(
        actions,
        ["thread.unresolve", "thread.resolve", "comment.reply"]
    );
}

#[tokio::test]
async fn only_own_comments_can_be_edited_or_deleted() {
    let (fake, env) = ready().await;
    // The edit gets the new text with one footer, whether or not the UI sent one.
    let edit = mount(
        &fake,
        "mutation EditReviewComment",
        Some(&format!(r#""body":"Better{FOOTER_JSON}""#)),
        gql_ok(&json!({"updatePullRequestReviewComment": {"pullRequestReviewComment": {"id": MY_REVIEW_COMMENT}}})),
    )
    .await;
    let edit_issue = mount(
        &fake,
        "mutation EditIssueComment",
        None,
        gql_ok(&json!({"updateIssueComment": {"issueComment": {"id": MY_ISSUE_COMMENT}}})),
    )
    .await;
    let del = mount(
        &fake,
        "mutation DeleteReviewComment",
        Some(MY_REVIEW_COMMENT),
        gql_ok(&json!({"deletePullRequestReviewComment": {"clientMutationId": null}})),
    )
    .await;
    let del_issue = mount(
        &fake,
        "mutation DeleteIssueComment",
        Some(MY_ISSUE_COMMENT),
        gql_ok(&json!({"deleteIssueComment": {"clientMutationId": null}})),
    )
    .await;

    // Someone else's comments: 403 and nothing is sent.
    let (s, v) = env
        .patch(
            &pr(&format!("/comments/{ALICE_REVIEW_COMMENT}")),
            &json!({"kind": "review", "body": "hijack"}),
        )
        .await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["code"], "notYours");
    let (s, _) = env
        .delete(&pr(&format!("/comments/{ALICE_ISSUE_COMMENT}?kind=issue")))
        .await;
    assert_eq!(s, 403);
    let (s, _) = env.delete(&pr("/comments/PRRC_nope?kind=review")).await;
    assert_eq!(s, 404);
    // Wrong kind for the comment.
    let (s, _) = env
        .patch(
            &pr(&format!("/comments/{MY_REVIEW_COMMENT}")),
            &json!({"kind": "issue", "body": "x"}),
        )
        .await;
    assert_eq!(s, 400);
    edit.assert_calls_async(0).await;
    del.assert_calls_async(0).await;
    assert!(
        env.audit().await.is_empty(),
        "rejected requests are not actions"
    );

    let with_footer = format!("Better\n\n---\n{DISCLOSURE_NOTE}");
    for body in ["Better", with_footer.as_str()] {
        let (s, v) = env
            .patch(
                &pr(&format!("/comments/{MY_REVIEW_COMMENT}")),
                &json!({"kind": "review", "body": body}),
            )
            .await;
        assert_eq!(s, 200, "{v}");
    }
    edit.assert_calls_async(2).await;
    let (s, _) = env
        .patch(
            &pr(&format!("/comments/{MY_ISSUE_COMMENT}")),
            &json!({"kind": "issue", "body": "PR note"}),
        )
        .await;
    assert_eq!(s, 200);
    edit_issue.assert_calls_async(1).await;

    let (s, _) = env
        .delete(&pr(&format!("/comments/{MY_REVIEW_COMMENT}?kind=review")))
        .await;
    assert_eq!(s, 204);
    let (s, _) = env
        .delete(&pr(&format!("/comments/{MY_ISSUE_COMMENT}?kind=issue")))
        .await;
    assert_eq!(s, 204);
    del.assert_calls_async(1).await;
    del_issue.assert_calls_async(1).await;

    let summaries: Vec<String> = env.audit().await.into_iter().map(|r| r.summary).collect();
    assert_eq!(summaries[0], "Comment deleted on the PR");
    assert_eq!(
        summaries[1],
        "Comment deleted (crates/server/src/lib.rs:32)"
    );
    assert_eq!(summaries[2], "Comment edited on the PR");
    assert_eq!(summaries[3], "Comment edited (crates/server/src/lib.rs:32)");
}

#[tokio::test]
async fn a_refused_write_is_audited_as_failed_with_the_reason() {
    let (fake, env) = ready().await;
    mount(
        &fake,
        "mutation AddPrComment",
        None,
        gql_err("Body is too weird"),
    )
    .await;
    let (s, v) = env
        .post(
            &pr("/comments"),
            &json!({"subject": "pr", "body": "secret text"}),
        )
        .await;
    assert_eq!(s, 502, "{v}");
    assert!(v["error"].as_str().unwrap().contains("Body is too weird"));
    let rows = env.audit().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].result, AuditResult::Failed);
    assert!(
        rows[0]
            .detail
            .as_deref()
            .unwrap()
            .contains("Body is too weird")
    );
    assert!(!format!("{rows:?}").contains("secret text"));
    assert!(!format!("{rows:?}").contains(CLASSIC_TOKEN));
}

#[tokio::test]
async fn submit_posts_one_review_and_marks_everything_posted() {
    let (fake, env) = ready().await;
    let pending = mount(
        &fake,
        "mutation AddPendingReview",
        Some(PR1_HEAD),
        gql_ok(&json!({"addPullRequestReview": {"pullRequestReview": {"id": "PRR_9"}}})),
    )
    .await;
    let t1 = mount(
        &fake,
        "mutation AddReviewThread",
        Some(&format!(r#""body":"first{FOOTER_JSON}""#)),
        gql_ok(&json!({"addPullRequestReviewThread": {"thread": {"id": "T1", "comments": {"nodes": [posted("C1")]}}}})),
    )
    .await;
    let t2 = mount(
        &fake,
        "mutation AddReviewThread",
        Some(&format!(r#""body":"second{FOOTER_JSON}""#)),
        gql_ok(&json!({"addPullRequestReviewThread": {"thread": {"id": "T2", "comments": {"nodes": [posted("C2")]}}}})),
    )
    .await;
    let submit = mount(
        &fake,
        "mutation SubmitReview",
        Some(&format!(r#""body":"Ship it{FOOTER_JSON}""#)),
        gql_ok(&json!({"submitPullRequestReview": {"pullRequestReview": {
            "id": "PRR_9", "url": "https://github.com/x/pull/1#pullrequestreview-9", "comments": {"nodes": []}
        }}})),
    )
    .await;
    let d1 = env.draft("first", "src/a.rs", 1).await["id"]
        .as_i64()
        .unwrap();
    let d2 = env.draft("second", "src/b.rs", 2).await["id"]
        .as_i64()
        .unwrap();
    let kept = env.draft("left out", "src/c.rs", 3).await["id"]
        .as_i64()
        .unwrap();
    env.put(
        &pr("/review-draft"),
        &json!({"verdict": "approve", "summary": "Ship it"}),
    )
    .await;

    let (s, v) = env
        .post(
            &pr("/review"),
            &json!({"verdict": "approve", "summary": "Ship it", "draftIds": [d1, d2], "expectedHeadSha": PR1_HEAD}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["ok"], true);
    assert!(
        v["reviewUrl"]
            .as_str()
            .unwrap()
            .contains("pullrequestreview-9")
    );
    assert_eq!(
        v["items"],
        json!([{"draftId": d1, "ok": true}, {"draftId": d2, "ok": true}])
    );
    pending.assert_calls_async(1).await;
    t1.assert_calls_async(1).await;
    t2.assert_calls_async(1).await;
    submit.assert_calls_async(1).await;

    // Posted drafts are hidden, the unselected one stays; the review draft is gone.
    let (_, list) = env.get(&pr("/drafts")).await;
    let ids: Vec<i64> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, vec![kept]);
    let (_, rd) = env.get(&pr("/review-draft")).await;
    assert_eq!(rd["summary"], "");
    let local = env.db.get_pr_local(SANDBOX1).await.unwrap().unwrap();
    assert_eq!(local.last_reviewed_head_sha.as_deref(), Some(PR1_HEAD));

    let rows = env.audit().await;
    assert_eq!(rows[0].summary, "Approved with 2 comments");
    assert_eq!(rows[0].result, AuditResult::Ok);
    assert!(
        rows[0]
            .url
            .as_deref()
            .unwrap()
            .contains("pullrequestreview-9")
    );
}

#[tokio::test]
async fn a_failed_thread_rolls_back_the_whole_review() {
    let (fake, env) = ready().await;
    mount(
        &fake,
        "mutation AddPendingReview",
        None,
        gql_ok(&json!({"addPullRequestReview": {"pullRequestReview": {"id": "PRR_9"}}})),
    )
    .await;
    mount(
        &fake,
        "mutation AddReviewThread",
        Some(&format!(r#""body":"first{FOOTER_JSON}""#)),
        gql_ok(&json!({"addPullRequestReviewThread": {"thread": {"id": "T1", "comments": {"nodes": [posted("C1")]}}}})),
    )
    .await;
    mount(
        &fake,
        "mutation AddReviewThread",
        Some(&format!(r#""body":"second{FOOTER_JSON}""#)),
        gql_err("Line must be part of the diff"),
    )
    .await;
    let submit = mount(
        &fake,
        "mutation SubmitReview",
        None,
        gql_err("must not run"),
    )
    .await;
    let discard = mount(
        &fake,
        "mutation DeleteReview",
        Some("PRR_9"),
        gql_ok(&json!({"deletePullRequestReview": {"pullRequestReview": {"id": "PRR_9"}}})),
    )
    .await;
    let d1 = env.draft("first", "src/a.rs", 1).await["id"]
        .as_i64()
        .unwrap();
    let d2 = env.draft("second", "src/b.rs", 2).await["id"]
        .as_i64()
        .unwrap();
    env.put(
        &pr("/review-draft"),
        &json!({"verdict": "comment", "summary": "keep me"}),
    )
    .await;

    let (s, v) = env
        .post(
            &pr("/review"),
            &json!({"verdict": "comment", "summary": "keep me", "draftIds": [d1, d2], "expectedHeadSha": PR1_HEAD}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["ok"], false);
    assert!(v["error"].as_str().unwrap().contains("Comment 2"));
    assert_eq!(v["items"][0], json!({"draftId": d1, "ok": false}));
    assert_eq!(v["items"][1]["draftId"], d2);
    assert!(
        v["items"][1]["error"]
            .as_str()
            .unwrap()
            .contains("Line must be part of the diff")
    );
    discard.assert_calls_async(1).await;
    submit.assert_calls_async(0).await;

    // Nothing posted: the first draft is a plain draft again, only the second failed.
    let (_, list) = env.get(&pr("/drafts")).await;
    assert_eq!(list[0]["state"], "draft");
    assert!(list[0].get("error").is_none_or(Value::is_null));
    assert_eq!(list[1]["state"], "failed");
    assert!(
        list[1]["error"]
            .as_str()
            .unwrap()
            .contains("Line must be part of the diff")
    );
    let (_, rd) = env.get(&pr("/review-draft")).await;
    assert_eq!(rd["summary"], "keep me");
    let local = env.db.get_pr_local(SANDBOX1).await.unwrap();
    assert!(local.is_none_or(|l| l.last_reviewed_head_sha.is_none()));
    let rows = env.audit().await;
    assert_eq!(rows[0].result, AuditResult::Failed);
    assert_eq!(rows[0].summary, "Review posted with 2 comments");

    // Editing the failed draft makes it a draft again.
    let (s, v) = env
        .patch(
            &pr(&format!("/drafts/{d2}")),
            &json!({"body": "second, fixed"}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["state"], "draft");
}

#[tokio::test]
async fn empty_and_unknown_submits_are_rejected() {
    let (fake, env) = ready().await;
    let pending = mount(&fake, "mutation AddPendingReview", None, gql_err("no")).await;
    for verdict in ["comment", "requestChanges"] {
        let (s, v) = env
            .post(
                &pr("/review"),
                &json!({"verdict": verdict, "summary": "  ", "draftIds": [], "expectedHeadSha": PR1_HEAD}),
            )
            .await;
        assert_eq!(s, 400, "{verdict}: {v}");
    }
    let (s, _) = env
        .post(
            &pr("/review"),
            &json!({"verdict": "approve", "summary": "", "draftIds": [4242], "expectedHeadSha": PR1_HEAD}),
        )
        .await;
    assert_eq!(s, 400);
    pending.assert_calls_async(0).await;
    assert!(env.audit().await.is_empty());
}

fn merge_options_answer() -> Value {
    gql_ok(&json!({"repository": {
        "mergeCommitAllowed": true, "squashMergeAllowed": true, "rebaseMergeAllowed": false,
        "deleteBranchOnMerge": false, "viewerDefaultMergeMethod": "SQUASH",
        "pullRequest": {
            "state": "OPEN", "isDraft": false, "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN",
            "reviewDecision": null, "headRefOid": PR1_HEAD, "isCrossRepository": false,
            "headRef": {"id": "REF_1"},
            "mergeHeadline": "Merge pull request #1", "squashHeadline": "Title (#1)",
            "rebaseHeadline": "", "mergeBody": "", "squashBody": "body", "rebaseBody": "",
            "commits": {"nodes": []}
        }
    }}))
}

fn merge_answer() -> Value {
    gql_ok(&json!({"mergePullRequest": {"pullRequest": {
        "id": "PR_kwDOSandbox0001", "state": "MERGED", "url": "u",
        "isCrossRepository": false, "headRef": {"id": "REF_1"}
    }}}))
}

fn merge_request(method: &str) -> Value {
    json!({
        "method": method, "commitHeadline": "Title (#1)", "commitBody": "body",
        "deleteBranch": true, "expectedHeadSha": PR1_HEAD,
    })
}

#[tokio::test]
async fn merge_options_and_merge() {
    let (fake, env) = ready().await;
    mount(&fake, "query MergeOptions", None, merge_options_answer()).await;
    let (s, v) = env.get(&pr("/merge-options")).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["allowed"], json!(["merge", "squash"]));
    assert_eq!(v["defaultMethod"], "squash");
    assert_eq!(v["headSha"], PR1_HEAD);
    assert_eq!(v["contentsWrite"], "unknown");
    assert_eq!(v["blockers"], json!([]));

    let merge = mount(&fake, "mutation MergePr", Some(PR1_HEAD), merge_answer()).await;
    let delete_ref = mount(
        &fake,
        "mutation DeleteRef",
        Some("REF_1"),
        gql_ok(&json!({"deleteRef": {"clientMutationId": null}})),
    )
    .await;
    let (s, v) = env.post(&pr("/merge"), &merge_request("squash")).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["ok"], true);
    assert!(v.get("warning").is_none_or(Value::is_null));
    merge.assert_calls_async(1).await;
    delete_ref.assert_calls_async(1).await;
    let rows = env.audit().await;
    assert_eq!(rows[0].summary, "Merged with squash, source branch deleted");
    assert_eq!(rows[0].result, AuditResult::Ok);

    let (s, _) = env
        .post(&pr("/merge"), &json!({"method": "squash", "commitHeadline": "", "commitBody": "", "deleteBranch": false, "expectedHeadSha": ""}))
        .await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn a_merge_on_a_moved_head_is_a_409_with_the_reload_message() {
    let (fake, env) = ready().await;
    mount(
        &fake,
        "mutation MergePr",
        None,
        gql_err("Head branch was modified. Review and try the merge again."),
    )
    .await;
    let (s, v) = env.post(&pr("/merge"), &merge_request("squash")).await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["code"], "headChanged");
    assert_eq!(
        v["error"],
        "New commits were pushed since you loaded this PR. Reload to see them."
    );
    let rows = env.audit().await;
    assert_eq!(rows[0].result, AuditResult::Failed);
}

#[tokio::test]
async fn a_merge_denied_by_the_token_sets_the_flag_until_the_token_is_replaced() {
    let (fake, env) = ready().await;
    mount(&fake, "query MergeOptions", None, merge_options_answer()).await;
    mount(
        &fake,
        "mutation MergePr",
        None,
        gql_err("Resource not accessible by personal access token"),
    )
    .await;
    let account = env.db.list_accounts().await.unwrap().remove(0);
    let (s, v) = env.post(&pr("/merge"), &merge_request("merge")).await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["code"], "tokenPermission");
    assert!(v["error"].as_str().unwrap().contains("Contents: write"));
    assert!(env.db.contents_write_denied(account.id).await.unwrap());
    let rows = env.audit().await;
    assert_eq!(rows[0].result, AuditResult::Failed);
    assert_eq!(rows[0].summary, "Merge failed");

    let (_, v) = env.get(&pr("/merge-options")).await;
    assert_eq!(v["contentsWrite"], "no");

    // A replaced token starts clean.
    let (s, v) = env
        .post("/api/accounts/github", &json!({ "token": CLASSIC_TOKEN }))
        .await;
    assert_eq!(s, 200, "{v}");
    let now = env.db.list_accounts().await.unwrap().remove(0);
    assert!(!env.db.contents_write_denied(now.id).await.unwrap());
    assert!(!env.db.contents_write_denied(account.id).await.unwrap());
    env.db
        .replace_watched_repos(
            now.id,
            vec![prr_core::db::NewWatchedRepo {
                owner: "ianwijma".into(),
                repo: "prr-sandbox".into(),
                enabled: true,
            }],
        )
        .await
        .unwrap();
    let (_, v) = env.get(&pr("/merge-options")).await;
    assert_eq!(v["contentsWrite"], "unknown");

    // Removing the account clears a flag too.
    env.db.set_contents_write_denied(now.id).await.unwrap();
    let (s, _) = env.delete(&format!("/api/accounts/{}", now.id)).await;
    assert_eq!(s, 204);
    assert!(!env.db.contents_write_denied(now.id).await.unwrap());
}

#[tokio::test]
async fn close_and_reopen() {
    let (fake, env) = ready().await;
    let close = mount(
        &fake,
        "mutation ClosePr",
        Some("PR_kwDOSandbox0001"),
        gql_ok(&json!({"closePullRequest": {"pullRequest": {"id": "x", "state": "CLOSED"}}})),
    )
    .await;
    let reopen = mount(
        &fake,
        "mutation ReopenPr",
        None,
        gql_ok(&json!({"reopenPullRequest": {"pullRequest": {"id": "x", "state": "OPEN"}}})),
    )
    .await;
    let (s, _) = env.post(&pr("/state"), &json!({"action": "close"})).await;
    assert_eq!(s, 200);
    let (s, _) = env.post(&pr("/state"), &json!({"action": "reopen"})).await;
    assert_eq!(s, 200);
    let (s, _) = env.post(&pr("/state"), &json!({"action": "nuke"})).await;
    assert!(s == 400 || s == 422, "{s}");
    close.assert_calls_async(1).await;
    reopen.assert_calls_async(1).await;
    let summaries: Vec<String> = env.audit().await.into_iter().map(|r| r.summary).collect();
    assert_eq!(summaries, ["Pull request reopened", "Pull request closed"]);
}

#[tokio::test]
async fn file_content_is_read_only_and_validated() {
    let (fake, env) = ready().await;
    let m = mount(
        &fake,
        "query FileContent",
        Some("src/a.rs"),
        gql_ok(&json!({"repository": {"object": {
            "text": "fn main() {}\n", "isBinary": false, "isTruncated": false, "byteSize": 13
        }}})),
    )
    .await;
    let (s, v) = env
        .get(&pr(&format!("/file?path=src/a.rs&sha={PR1_HEAD}")))
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["text"], "fn main() {}\n");
    assert_eq!(v["binary"], false);
    m.assert_calls_async(1).await;
    assert!(env.audit().await.is_empty(), "reads are not audited");
    let (s, _) = env.get(&pr("/file?path=src/a.rs&sha=zz")).await;
    assert_eq!(s, 400);
    let (s, _) = env.get(&pr(&format!("/file?path=&sha={PR1_HEAD}"))).await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn audit_route_filters_and_pages() {
    let (fake, env) = ready().await;
    mount(
        &fake,
        "mutation AddPrComment",
        Some(r#""body":"good"#),
        pr_comment_answer(),
    )
    .await;
    mount(
        &fake,
        "mutation AddPrComment",
        Some(r#""body":"bad"#),
        gql_err("nope"),
    )
    .await;
    for body in ["good 1", "good 2", "bad"] {
        env.post(&pr("/comments"), &json!({"subject": "pr", "body": body}))
            .await;
    }
    let (s, v) = env.get("/api/audit").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["total"], 3);
    assert_eq!(v["entries"].as_array().unwrap().len(), 3);
    assert_eq!(v["entries"][0]["result"], "failed", "newest first");
    assert_eq!(v["entries"][0]["action"], "comment.pr");

    let (_, v) = env.get("/api/audit?result=ok").await;
    assert_eq!(v["total"], 2);
    let (_, v) = env.get("/api/audit?action=comment.pr&result=failed").await;
    assert_eq!(v["total"], 1);
    let (_, v) = env.get("/api/audit?action=pr.merge").await;
    assert_eq!(v["total"], 0);
    let (_, page1) = env.get("/api/audit?limit=2").await;
    assert_eq!(page1["entries"].as_array().unwrap().len(), 2);
    assert_eq!(page1["total"], 3);
    let before = page1["entries"][1]["id"].as_i64().unwrap();
    let (_, page2) = env
        .get(&format!("/api/audit?limit=2&before={before}"))
        .await;
    assert_eq!(page2["entries"].as_array().unwrap().len(), 1);
    let (s, _) = env.get("/api/audit?action=bogus").await;
    assert_eq!(s, 400);
    let (s, _) = env.get("/api/audit?result=bogus").await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn reads_never_write_to_the_forge() {
    let (fake, env) = ready().await;
    // Counts every mutation the server sends (nothing else is mounted for them).
    let any_mutation = mount(&fake, "mutation ", None, gql_err("a write happened")).await;
    mount(&fake, "query MergeOptions", None, merge_options_answer()).await;
    mount(
        &fake,
        "query FileContent",
        None,
        gql_ok(&json!({"repository": {"object": null}})),
    )
    .await;
    env.get(&pr("")).await;
    env.get(&pr("/files?range=all")).await;
    env.get(&pr("/drafts")).await;
    env.get(&pr("/review-draft")).await;
    env.get(&pr("/merge-options")).await;
    env.get(&pr(&format!("/file?path=a&sha={PR1_HEAD}"))).await;
    env.get("/api/audit").await;
    env.get("/api/state").await;
    env.get("/api/inbox").await;
    env.draft("local only", "src/a.rs", 1).await;
    env.put(&pr("/review-draft"), &json!({"summary": "local"}))
        .await;
    // Give the background sync time to run its cycle.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    any_mutation.assert_calls_async(0).await;
    assert!(env.audit().await.is_empty());
}

#[tokio::test]
async fn a_write_drops_the_cached_files_and_tells_the_ui() {
    let (fake, env) = ready().await;
    mount(&fake, "mutation AddPrComment", None, pr_comment_answer()).await;
    let viewed = |files: &Value| {
        files["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["path"] == "Cargo.lock")
            .unwrap()["viewed"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let (_, first) = env.get(&pr("/files?range=all")).await;
    assert_eq!(viewed(&first), "unviewed");
    // The forge changes behind the server's back; the cache hides it.
    let r = reqwest::Client::new()
        .post(format!("{}/graphql", fake.base_url()))
        .json(&json!({
            "query": "mutation MarkViewed($pr: ID!, $path: String!) { x }",
            "variables": {"pr": "PR_kwDOSandbox0001", "path": "Cargo.lock"}
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let (_, cached) = env.get(&pr("/files?range=all")).await;
    assert_eq!(viewed(&cached), "unviewed");

    let mut events = env
        .req(reqwest::Method::GET, "/api/events")
        .send()
        .await
        .unwrap();
    let (s, _) = env
        .post(&pr("/comments"), &json!({"subject": "pr", "body": "hi"}))
        .await;
    assert_eq!(s, 200);
    let (_, fresh) = env.get(&pr("/files?range=all")).await;
    assert_eq!(viewed(&fresh), "viewed", "the write dropped the cache");

    let mut seen = String::new();
    let found = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while let Ok(Some(chunk)) = events.chunk().await {
            seen.push_str(&String::from_utf8_lossy(&chunk));
            if seen.contains("prChanged") {
                return true;
            }
        }
        false
    })
    .await;
    assert_eq!(found, Ok(true), "{seen}");
    assert!(seen.contains(&format!(r#""key":"{SANDBOX1}""#)), "{seen}");
}

const OLD_HEAD: &str = "0123456789abcdef0123456789abcdef01234567";

#[tokio::test]
async fn a_moved_head_is_refused_with_409_and_nothing_is_written() {
    let (fake, env) = ready().await;
    let pending = mount(&fake, "mutation AddPendingReview", None, gql_err("no")).await;
    let line = mount(&fake, "mutation AddLineComment", None, gql_err("no")).await;
    let d = env.draft("first", "src/a.rs", 1).await["id"]
        .as_i64()
        .unwrap();

    // The UI shows an older head than the live one: submit, comment and draft all refuse.
    let (s, v) = env
        .post(
            &pr("/review"),
            &json!({"verdict": "comment", "summary": "s", "draftIds": [d], "expectedHeadSha": OLD_HEAD}),
        )
        .await;
    assert_eq!((s, &v["code"]), (409, &json!("headChanged")), "{v}");
    assert_eq!(
        v["error"],
        "The PR changed since you loaded it (new commits). Reload to review the latest changes."
    );
    let (s, v) = env
        .post(
            &pr("/comments"),
            &json!({"subject": "line", "path": "src/a.rs", "side": "right", "line": 1, "body": "x", "expectedHeadSha": OLD_HEAD}),
        )
        .await;
    assert_eq!((s, &v["code"]), (409, &json!("headChanged")), "{v}");
    let (s, v) = env
        .post(
            &pr("/drafts"),
            &json!({"subject": "file", "path": "src/a.rs", "body": "x", "expectedHeadSha": OLD_HEAD}),
        )
        .await;
    assert_eq!((s, &v["code"]), (409, &json!("headChanged")), "{v}");
    // Line and file comments and submits must say which head they saw.
    let (s, _) = env
        .post(
            &pr("/comments"),
            &json!({"subject": "file", "path": "src/a.rs", "body": "x"}),
        )
        .await;
    assert_eq!(s, 400);
    pending.assert_calls_async(0).await;
    line.assert_calls_async(0).await;
    assert!(env.audit().await.is_empty());
    // The draft is kept as it was.
    let (_, list) = env.get(&pr("/drafts")).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["state"], "draft");
}

#[tokio::test]
async fn drafts_made_on_another_head_are_not_submitted() {
    let (fake, env) = ready().await;
    let pending = mount(&fake, "mutation AddPendingReview", None, gql_err("no")).await;
    let old = env
        .db
        .insert_draft(prr_core::write::NewDraft {
            pr_key: SANDBOX1.into(),
            subject: prr_core::write::DraftSubject::File,
            path: "src/a.rs".into(),
            side: None,
            line: None,
            start_line: None,
            start_side: None,
            body: "made before the push".into(),
            origin: prr_core::write::DraftOrigin::Human,
            finding_id: None,
            head_sha: OLD_HEAD.into(),
            now: jiff::Timestamp::now(),
        })
        .await
        .unwrap();
    let (s, v) = env
        .post(
            &pr("/review"),
            &json!({"verdict": "comment", "summary": "", "draftIds": [old.id], "expectedHeadSha": PR1_HEAD}),
        )
        .await;
    assert_eq!((s, &v["code"]), (409, &json!("staleDrafts")), "{v}");
    assert_eq!(
        v["error"],
        "Some drafts were written on an older commit. Move them to the new head or discard them first."
    );
    pending.assert_calls_async(0).await;
    let d = env.db.get_draft(old.id).await.unwrap().unwrap();
    assert_eq!(d.state, prr_core::write::DraftState::Draft);
}

#[tokio::test]
async fn a_second_submit_of_posting_drafts_is_a_409() {
    let (fake, env) = ready().await;
    let pending = mount(&fake, "mutation AddPendingReview", None, gql_err("no")).await;
    let d = env.draft("first", "src/a.rs", 1).await["id"]
        .as_i64()
        .unwrap();
    // Another submit already claimed it.
    env.db
        .set_draft_state(
            d,
            prr_core::write::DraftState::Posting,
            None,
            None,
            jiff::Timestamp::now(),
        )
        .await
        .unwrap();
    let (s, v) = env
        .post(
            &pr("/review"),
            &json!({"verdict": "comment", "summary": "", "draftIds": [d], "expectedHeadSha": PR1_HEAD}),
        )
        .await;
    assert_eq!((s, &v["code"]), (409, &json!("draftBusy")), "{v}");
    pending.assert_calls_async(0).await;
    // Still `posting`: the loser did not reset the winner's claim.
    let now = env.db.get_draft(d).await.unwrap().unwrap();
    assert_eq!(now.state, prr_core::write::DraftState::Posting);
}

#[tokio::test]
async fn a_rollback_that_fails_says_a_pending_review_may_remain() {
    let (fake, env) = ready().await;
    mount(
        &fake,
        "mutation AddPendingReview",
        None,
        gql_ok(&json!({"addPullRequestReview": {"pullRequestReview": {"id": "PRR_9"}}})),
    )
    .await;
    mount(
        &fake,
        "mutation AddReviewThread",
        None,
        gql_err("Line must be part of the diff"),
    )
    .await;
    mount(&fake, "mutation DeleteReview", None, gql_err("boom")).await;
    let d = env.draft("first", "src/a.rs", 1).await["id"]
        .as_i64()
        .unwrap();
    let (s, v) = env
        .post(
            &pr("/review"),
            &json!({"verdict": "comment", "summary": "", "draftIds": [d], "expectedHeadSha": PR1_HEAD}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["ok"], false);
    let msg = v["error"].as_str().unwrap();
    assert!(msg.contains("pending review may remain"), "{msg}");
    assert!(
        msg.contains("github.com/ianwijma/prr-sandbox/pull/1/files"),
        "{msg}"
    );
}

#[tokio::test]
async fn a_one_line_range_is_stored_without_a_start() {
    let (_fake, env) = ready().await;
    let (s, v) = env
        .post(
            &pr("/drafts"),
            &json!({"subject": "line", "path": "src/a.rs", "side": "right", "line": 7,
                "startLine": 7, "startSide": "right", "body": "x", "expectedHeadSha": PR1_HEAD}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert!(v.get("startLine").is_none_or(Value::is_null), "{v}");
    assert!(v.get("startSide").is_none_or(Value::is_null), "{v}");
    let (s, v) = env
        .post(
            &pr("/drafts"),
            &json!({"subject": "line", "path": "src/a.rs", "side": "right", "line": 7,
                "startLine": 5, "body": "x", "expectedHeadSha": PR1_HEAD}),
        )
        .await;
    assert_eq!((s, &v["startLine"]), (200, &json!(5)), "{v}");
}

#[tokio::test]
async fn the_audit_says_what_happened_to_the_source_branch() {
    let (fake, env) = ready().await;
    let merge = mount(
        &fake,
        "mutation MergePr",
        None,
        gql_ok(&json!({"mergePullRequest": {"pullRequest": {
            "id": "PR_kwDOSandbox0001", "state": "MERGED", "url": "u",
            "isCrossRepository": true, "headRef": {"id": "REF_1"}
        }}})),
    )
    .await;
    let delete_ref = mount(&fake, "mutation DeleteRef", None, gql_err("no")).await;
    let (s, v) = env.post(&pr("/merge"), &merge_request("merge")).await;
    assert_eq!(s, 200, "{v}");
    merge.assert_calls_async(1).await;
    delete_ref.assert_calls_async(0).await;
    let rows = env.audit().await;
    assert_eq!(
        rows[0].summary,
        "Merged with a merge commit, source branch not deleted (it lives in a fork)"
    );
}

#[tokio::test]
async fn a_failed_branch_delete_is_audited_as_failed() {
    let (fake, env) = ready().await;
    mount(&fake, "mutation MergePr", None, merge_answer()).await;
    mount(&fake, "mutation DeleteRef", None, gql_err("protected")).await;
    let (s, v) = env.post(&pr("/merge"), &merge_request("squash")).await;
    assert_eq!(s, 200, "{v}");
    assert!(
        v["warning"]
            .as_str()
            .unwrap()
            .contains("could not be deleted")
    );
    let rows = env.audit().await;
    assert_eq!(
        rows[0].summary,
        "Merged with squash, source branch could not be deleted"
    );
}

#[tokio::test]
async fn reply_and_resolve_need_a_thread_of_this_pr() {
    let (fake, env) = ready().await;
    let reply = mount(&fake, "mutation ReplyThread", None, gql_err("no")).await;
    let resolve = mount(&fake, "mutation ResolveThread", None, gql_err("no")).await;
    let (s, _) = env
        .post(
            &pr("/threads/PRRT_somewhere_else/replies"),
            &json!({"body": "hi"}),
        )
        .await;
    assert_eq!(s, 404);
    let (s, _) = env
        .put(
            &pr("/threads/PRRT_somewhere_else/resolved"),
            &json!({"resolved": true}),
        )
        .await;
    assert_eq!(s, 404);
    reply.assert_calls_async(0).await;
    resolve.assert_calls_async(0).await;
    assert!(env.audit().await.is_empty());
}

// ---- stale drafts (decision 92) ----

const SYNC_RS: &str = "crates/server/src/sync.rs";

/// A draft written on `head` (an older commit than the live head).
async fn draft_on(
    env: &Env,
    head: &str,
    subject: prr_core::write::DraftSubject,
    path: &str,
    side: Option<prr_core::model::DiffSide>,
    line: Option<i64>,
    start_line: Option<i64>,
) -> i64 {
    env.db
        .insert_draft(prr_core::write::NewDraft {
            pr_key: SANDBOX1.into(),
            subject,
            path: path.into(),
            side,
            line,
            start_line,
            start_side: start_line.and(side),
            body: format!("note on {path}"),
            origin: prr_core::write::DraftOrigin::Human,
            finding_id: None,
            head_sha: head.into(),
            now: jiff::Timestamp::now(),
        })
        .await
        .unwrap()
        .id
}

#[tokio::test]
async fn drafts_are_flagged_stale_when_written_on_another_head() {
    let (_fake, env) = ready().await;
    let fresh = env.draft("fresh", "src/a.rs", 3).await["id"]
        .as_i64()
        .unwrap();
    let old = draft_on(
        &env,
        OLD_HEAD,
        prr_core::write::DraftSubject::File,
        "src/a.rs",
        None,
        None,
        None,
    )
    .await;
    let (s, v) = env.get(&pr("/drafts")).await;
    assert_eq!(s, 200, "{v}");
    let stale_of = |id: i64| {
        v.as_array()
            .unwrap()
            .iter()
            .find(|d| d["id"] == id)
            .unwrap()["stale"]
            .clone()
    };
    assert_eq!(stale_of(fresh), json!(false));
    assert_eq!(stale_of(old), json!(true));
}

#[tokio::test]
async fn stale_drafts_move_only_where_the_line_is_unchanged_and_in_the_diff() {
    use prr_core::model::DiffSide::{Left, Right};
    use prr_core::write::DraftSubject::{File, Line};
    let (_fake, env) = ready().await;
    let from = prr_testkit::review::PR1_REVIEWED_SHA;
    // Since `from`, sync.rs got 6 lines at 243 (old 234 is its first context line, old 237 was
    // rewritten); the PR diff shows new lines 243-255 and old lines 234-240 of that hunk.
    let ctx_line = draft_on(&env, from, Line, SYNC_RS, Some(Right), Some(234), None).await;
    let range = draft_on(&env, from, Line, SYNC_RS, Some(Right), Some(236), Some(234)).await;
    let left = draft_on(&env, from, Line, SYNC_RS, Some(Left), Some(236), None).await;
    let file = draft_on(&env, from, File, SYNC_RS, None, None, None).await;
    let rewritten = draft_on(&env, from, Line, SYNC_RS, Some(Right), Some(237), None).await;
    let range_over_rewrite =
        draft_on(&env, from, Line, SYNC_RS, Some(Right), Some(238), Some(236)).await;
    let outside_diff = draft_on(&env, from, Line, SYNC_RS, Some(Right), Some(100), None).await;
    let gone_file = draft_on(&env, from, File, "src/a.rs", None, None, None).await;

    let (s, v) = env
        .post(&pr("/drafts/move"), &json!({"expectedHeadSha": PR1_HEAD}))
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v, json!({"moved": 3, "kept": 5}));

    let get = |id: i64| {
        let db = env.db.clone();
        async move { db.get_draft(id).await.unwrap().unwrap() }
    };
    let d = get(ctx_line).await;
    assert_eq!(
        (d.head_sha.as_str(), d.line, d.start_line),
        (PR1_HEAD, Some(243), None)
    );
    let d = get(range).await;
    assert_eq!(
        (d.head_sha.as_str(), d.line, d.start_line),
        (PR1_HEAD, Some(245), Some(243))
    );
    let d = get(file).await;
    assert_eq!(d.head_sha, PR1_HEAD);
    // A base-side draft does not store the base sha it was made on: it stays stale.
    for id in [left, rewritten, range_over_rewrite, outside_diff, gone_file] {
        let d = get(id).await;
        assert_eq!(d.head_sha, from, "draft {id} stays stale");
        assert_eq!(d.state, prr_core::write::DraftState::Draft);
    }
    let d = get(outside_diff).await;
    assert_eq!(d.line, Some(100), "a kept draft keeps its numbers");

    // The list now flags exactly the kept ones.
    let (_, list) = env.get(&pr("/drafts")).await;
    let stale: Vec<i64> = list
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["stale"] == true)
        .map(|d| d["id"].as_i64().unwrap())
        .collect();
    assert_eq!(
        stale,
        vec![left, rewritten, range_over_rewrite, outside_diff, gone_file]
    );
    // Moving writes nothing to GitHub and nothing to the audit log.
    assert!(env.audit().await.is_empty());
}

#[tokio::test]
async fn a_capped_compare_never_counts_a_missing_file_as_untouched() {
    use prr_core::model::DiffSide::Right;
    use prr_core::write::DraftSubject::{File, Line};
    let (_fake, env) = ready().await;
    // The compare lists 300 files (the cap) and sync.rs is not among them: it may still have changed.
    let from = prr_testkit::review::PR1_CAPPED_SHA;
    let line = draft_on(&env, from, Line, SYNC_RS, Some(Right), Some(234), None).await;
    // A file comment needs no comparison and still moves.
    let file = draft_on(&env, from, File, SYNC_RS, None, None, None).await;
    let (s, v) = env
        .post(&pr("/drafts/move"), &json!({"expectedHeadSha": PR1_HEAD}))
        .await;
    assert_eq!((s, v), (200, json!({"moved": 1, "kept": 1})));
    assert_eq!(
        env.db.get_draft(line).await.unwrap().unwrap().head_sha,
        from
    );
    assert_eq!(
        env.db.get_draft(file).await.unwrap().unwrap().head_sha,
        PR1_HEAD
    );
}

#[tokio::test]
async fn nothing_moves_when_the_old_commit_cannot_be_compared() {
    use prr_core::model::DiffSide::Right;
    use prr_core::write::DraftSubject::Line;
    let (_fake, env) = ready().await;
    // The fake has no comparison for this commit (as after a force push).
    let id = draft_on(&env, OLD_HEAD, Line, SYNC_RS, Some(Right), Some(234), None).await;
    let (s, v) = env
        .post(&pr("/drafts/move"), &json!({"expectedHeadSha": PR1_HEAD}))
        .await;
    assert_eq!((s, v), (200, json!({"moved": 0, "kept": 1})));
    assert_eq!(
        env.db.get_draft(id).await.unwrap().unwrap().head_sha,
        OLD_HEAD
    );
}

#[tokio::test]
async fn move_refuses_when_the_ui_shows_another_head() {
    let (_fake, env) = ready().await;
    let (s, v) = env
        .post(&pr("/drafts/move"), &json!({"expectedHeadSha": OLD_HEAD}))
        .await;
    assert_eq!((s, &v["code"]), (409, &json!("headChanged")), "{v}");
}

#[tokio::test]
async fn discard_stale_removes_only_stale_drafts_that_are_not_posting() {
    use prr_core::write::DraftState::Posting;
    use prr_core::write::DraftSubject::File;
    let (_fake, env) = ready().await;
    let fresh = env.draft("fresh", "src/a.rs", 3).await["id"]
        .as_i64()
        .unwrap();
    let stale1 = draft_on(&env, OLD_HEAD, File, "a", None, None, None).await;
    let stale2 = draft_on(&env, OLD_HEAD, File, "b", None, None, None).await;
    let busy = draft_on(&env, OLD_HEAD, File, "c", None, None, None).await;
    env.db
        .set_draft_state(busy, Posting, None, None, jiff::Timestamp::now())
        .await
        .unwrap();
    // The UI shows another head: refused, nothing deleted.
    let (s, v) = env
        .post(
            &pr("/drafts/discard-stale"),
            &json!({"expectedHeadSha": OLD_HEAD}),
        )
        .await;
    assert_eq!((s, &v["code"]), (409, &json!("headChanged")), "{v}");
    assert!(env.db.get_draft(stale1).await.unwrap().is_some());
    let (s, _) = env
        .post(
            &pr("/drafts/discard-stale"),
            &json!({"expectedHeadSha": PR1_HEAD}),
        )
        .await;
    assert_eq!(s, 204);
    assert!(env.db.get_draft(stale1).await.unwrap().is_none());
    assert!(env.db.get_draft(stale2).await.unwrap().is_none());
    assert!(env.db.get_draft(fresh).await.unwrap().is_some());
    assert!(env.db.get_draft(busy).await.unwrap().is_some());
}

#[tokio::test]
async fn a_draft_that_is_posting_cannot_be_edited_or_deleted() {
    use prr_core::write::DraftState::{Failed, Posting};
    let (_fake, env) = ready().await;
    let id = env.draft("original", "src/a.rs", 3).await["id"]
        .as_i64()
        .unwrap();
    env.db
        .set_draft_state(id, Posting, None, None, jiff::Timestamp::now())
        .await
        .unwrap();
    let (s, v) = env
        .patch(&pr(&format!("/drafts/{id}")), &json!({"body": "changed"}))
        .await;
    assert_eq!((s, &v["code"]), (409, &json!("draftBusy")), "{v}");
    let (s, v) = env.delete(&pr(&format!("/drafts/{id}"))).await;
    assert_eq!((s, &v["code"]), (409, &json!("draftBusy")), "{v}");
    let d = env.db.get_draft(id).await.unwrap().unwrap();
    assert_eq!((d.body.as_str(), d.state), ("original", Posting));

    // A failed draft is editable, and editing resets it to a plain draft.
    env.db
        .set_draft_state(id, Failed, Some("422".into()), None, jiff::Timestamp::now())
        .await
        .unwrap();
    let (s, v) = env
        .patch(&pr(&format!("/drafts/{id}")), &json!({"body": "fixed"}))
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        (v["body"].as_str(), v["state"].as_str()),
        (Some("fixed"), Some("draft"))
    );
    assert!(v.get("error").is_none_or(Value::is_null));
}

// ---- withdraw (decision 93) ----

const SANDBOX4: &str = "github:github.com/ianwijma/prr-sandbox#4";
/// The viewer's approval on sandbox #4.
const MY_APPROVAL: &str = "PRR_kwDOSandbox0004R1";
/// alice's approval on sandbox #1; the viewer's comment review there.
const ALICE_APPROVAL: &str = "PRR_kwDOSandbox0001R2";
const MY_COMMENT_REVIEW: &str = "PRR_kwDOSandbox0001R1";

fn dismiss_path(key: &str, review: &str) -> String {
    format!("/api/prs/{}/reviews/{review}/dismiss", enc(key))
}

#[tokio::test]
async fn withdrawing_your_approval_dismisses_the_review_with_the_disclosure() {
    let (fake, env) = ready().await;
    let exact = format!(r#""message":"Changed my mind{FOOTER_JSON}""#);
    let m = mount(
        &fake,
        "mutation DismissReview",
        Some(&exact),
        gql_ok(&json!({"dismissPullRequestReview": {"pullRequestReview": {"id": MY_APPROVAL, "state": "DISMISSED"}}})),
    )
    .await;
    let (s, v) = env
        .post(
            &dismiss_path(SANDBOX4, MY_APPROVAL),
            &json!({"message": "Changed my mind"}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    m.assert_calls_async(1).await;
    let rows = env.audit().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].action, prr_core::write::AuditAction::ReviewWithdraw);
    assert_eq!(rows[0].summary, "Approval withdrawn");
    assert_eq!(rows[0].result, AuditResult::Ok);
}

#[tokio::test]
async fn withdraw_refuses_other_peoples_reviews_unknown_ids_and_plain_comments() {
    let (fake, env) = ready().await;
    let m = mount(
        &fake,
        "mutation DismissReview",
        None,
        gql_ok(&json!({"dismissPullRequestReview": {"pullRequestReview": {"id": "x", "state": "DISMISSED"}}})),
    )
    .await;
    let body = json!({"message": "no longer applies"});
    // alice's approval
    let (s, v) = env
        .post(&dismiss_path(SANDBOX1, ALICE_APPROVAL), &body)
        .await;
    assert_eq!((s, &v["code"]), (403, &json!("notYours")), "{v}");
    // not a review of this PR
    let (s, _) = env.post(&dismiss_path(SANDBOX1, "PRR_nope"), &body).await;
    assert_eq!(s, 404);
    // the viewer's own review, but only a comment
    let (s, v) = env
        .post(&dismiss_path(SANDBOX1, MY_COMMENT_REVIEW), &body)
        .await;
    assert_eq!((s, &v["code"]), (409, &json!("notWithdrawable")), "{v}");
    // a message is required
    let (s, _) = env
        .post(
            &dismiss_path(SANDBOX4, MY_APPROVAL),
            &json!({"message": "  "}),
        )
        .await;
    assert_eq!(s, 400);
    m.assert_calls_async(0).await;
    assert!(env.audit().await.is_empty());
}

#[tokio::test]
async fn a_refused_dismissal_is_audited_as_failed() {
    let (fake, env) = ready().await;
    mount(
        &fake,
        "mutation DismissReview",
        None,
        gql_err("Resource not accessible by personal access token"),
    )
    .await;
    let (s, _) = env
        .post(
            &dismiss_path(SANDBOX4, MY_APPROVAL),
            &json!({"message": "withdrawn"}),
        )
        .await;
    assert!(s >= 400, "status {s}");
    let rows = env.audit().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].result, AuditResult::Failed);
    assert_eq!(rows[0].action, prr_core::write::AuditAction::ReviewWithdraw);
}

#[tokio::test]
async fn the_detail_says_whether_the_viewer_may_dismiss() {
    let (_fake, env) = ready().await;
    let (s, v) = env.get(&format!("/api/prs/{}", enc(SANDBOX4))).await;
    assert_eq!(s, 200, "{v}");
    // The fake answers ADMIN for the viewer's own repository.
    assert_eq!(v["canDismiss"], json!(true));
}

#[tokio::test]
async fn state_carries_the_disclosure_note() {
    let (_fake, env) = ready().await;
    let (s, v) = env.get("/api/state").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["disclosureNote"], DISCLOSURE_NOTE);
}

#[tokio::test]
async fn write_routes_need_a_connected_pr() {
    let (_fake, env) = ready().await;
    let other = format!(
        "/api/prs/{}",
        enc("github:github.com/ianwijma/no-such-repo#1")
    );
    let (s, _) = env.get(&format!("{other}/drafts")).await;
    assert_eq!(s, 404);
    let (s, _) = env
        .post(
            &format!("{other}/comments"),
            &json!({"subject": "pr", "body": "x"}),
        )
        .await;
    assert_eq!(s, 404);
    let (s, _) = env
        .post(&format!("{other}/merge"), &merge_request("merge"))
        .await;
    assert_eq!(s, 404);
    assert!(env.audit().await.is_empty());
}
