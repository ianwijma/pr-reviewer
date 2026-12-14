//! M4 step 10: sequenced submit with resume and dedupe, merge head guard, decline and
//! withdraw, through the real server and Bitbucket adapter against `FakeBitbucket`.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use prr_bitbucket::{BitbucketAdapter, BitbucketClient, NoSleepClock};
use prr_core::db::{Db, NewWatchedRepo};
use prr_core::disclosure;
use prr_core::secrets::{MemoryStore, SecretResult, SecretStore, StoreKind};
use prr_core::write::{DraftState, SubmitStepKind, SubmitStepState};
use prr_forge::ReviewVerdict;
use prr_server::factory::{AdapterFactory, BitbucketSecret};
use prr_server::submit::run_id_at;
use prr_server::{Asset, AssetSource, ServerConfig, serve};
use prr_testkit::FakeBitbucket;
use prr_testkit::bitbucket::{VALID_TOKEN, WORKSPACE, auth_header};
use reqwest::Client;
use serde_json::{Value, json};

const SESSION: &str = "session-token-FAKE";
const KEY: &str = "bitbucket:bitbucket.org/prr-sandbox/api#1";
const PATH: &str = "src/auth/refresh.rs";

struct NoAssets;
impl AssetSource for NoAssets {
    fn get(&self, _path: &str) -> Option<Asset> {
        None
    }
}

#[derive(Debug, Clone)]
struct SharedStore(Arc<MemoryStore>);

impl SecretStore for SharedStore {
    fn get(&self, key: &str) -> SecretResult<Option<String>> {
        self.0.get(key)
    }
    fn set(&self, key: &str, value: &str) -> SecretResult<()> {
        self.0.set(key, value)
    }
    fn delete(&self, key: &str) -> SecretResult<()> {
        self.0.delete(key)
    }
    fn kind(&self) -> StoreKind {
        StoreKind::Memory
    }
}

struct Env {
    addr: SocketAddr,
    c: Client,
    fake: FakeBitbucket,
    db: Db,
    _dir: tempfile::TempDir,
}

fn enc(key: &str) -> String {
    key.replace(':', "%3A")
        .replace('/', "%2F")
        .replace('#', "%23")
}

async fn start() -> Env {
    let fake = FakeBitbucket::start().await;
    let dir = tempfile::tempdir().unwrap();
    let paths = prr_core::paths::Paths::new(dir.path());
    let db = Db::open_in_memory().await.unwrap();
    let base = fake.base_url();
    let factory: AdapterFactory = Arc::new(move |_, raw| {
        let s = BitbucketSecret::parse(raw)?;
        let client = BitbucketClient::with_clock(
            Some(&base),
            s.email,
            s.token,
            Arc::new(NoSleepClock::default()),
        )?;
        Ok(Arc::new(BitbucketAdapter::new(client)) as _)
    });
    let mut cfg = ServerConfig::new(0, SESSION.into(), Arc::new(NoAssets), paths, db.clone());
    cfg.secrets = Some(Box::new(SharedStore(Arc::new(MemoryStore::new()))));
    cfg.adapters = Some(factory);
    cfg.poll_interval = Duration::from_secs(3600);
    let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();
    let env = Env {
        addr,
        c: Client::new(),
        fake,
        db,
        _dir: dir,
    };
    let (s, v) = env
        .post(
            "/api/accounts/bitbucket",
            &json!({"email": prr_testkit::bitbucket::EMAIL, "token": VALID_TOKEN}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    for account in env.db.list_accounts().await.unwrap() {
        env.db
            .replace_watched_repos(
                account.id,
                vec![NewWatchedRepo {
                    owner: WORKSPACE.into(),
                    repo: "api".into(),
                    enabled: true,
                }],
            )
            .await
            .unwrap();
    }
    env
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

    async fn head(&self) -> String {
        let (s, v) = self.get(&format!("/api/prs/{}", enc(KEY))).await;
        assert_eq!(s, 200, "{v}");
        v["headSha"].as_str().unwrap().to_owned()
    }

    /// A line draft on the current head.
    async fn draft(&self, line: u32, body: &str) -> i64 {
        let head = self.head().await;
        let (s, v) = self
            .post(
                &format!("/api/prs/{}/drafts", enc(KEY)),
                &json!({
                    "subject": "line", "path": PATH, "side": "right", "line": line,
                    "body": body, "expectedHeadSha": head,
                }),
            )
            .await;
        assert_eq!(s, 200, "{v}");
        v["id"].as_i64().unwrap()
    }

    async fn submit(&self, verdict: &str, summary: &str, ids: &[i64], head: &str) -> (u16, Value) {
        self.post(
            &format!("/api/prs/{}/review", enc(KEY)),
            &json!({
                "verdict": verdict, "summary": summary, "draftIds": ids,
                "expectedHeadSha": head,
            }),
        )
        .await
    }

    /// `(method, path)` of the writes the fake took, with the base path cut off.
    fn writes(&self) -> Vec<(String, String)> {
        self.fake
            .writes()
            .into_iter()
            .map(|w| {
                let p = w
                    .path
                    .split("/pullrequests/1")
                    .nth(1)
                    .unwrap_or(&w.path)
                    .to_owned();
                (w.method, p)
            })
            .collect()
    }

    /// A comment made behind the server's back, as a crashed attempt would have left it.
    async fn comment_on_forge(&self, raw: &str, inline: Option<Value>) {
        let mut body = json!({"content": {"raw": raw}});
        if let Some(i) = inline {
            body["inline"] = i;
        }
        let r = self
            .c
            .post(format!(
                "{}/repositories/{WORKSPACE}/api/pullrequests/1/comments",
                self.fake.base_url()
            ))
            .header("authorization", auth_header(VALID_TOKEN))
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 201);
    }

    async fn audit(&self) -> Vec<Value> {
        let (s, v) = self.get("/api/audit?limit=200").await;
        assert_eq!(s, 200);
        v["entries"].as_array().unwrap().clone()
    }
}

fn comment_count(env: &Env) -> usize {
    env.fake
        .comments(WORKSPACE_REPO.0, WORKSPACE_REPO.1)
        .iter()
        .filter(|c| c["deleted"] != true)
        .count()
}

const WORKSPACE_REPO: (&str, u64) = ("api", 1);

fn raw_of(c: &Value) -> &str {
    c["content"]["raw"].as_str().unwrap_or_default()
}

#[tokio::test]
async fn approve_posts_in_order_with_audit_and_reviewed_head() {
    let env = start().await;
    let before = env.fake.comments("api", 1).len();
    let d1 = env.draft(3, "First thing").await;
    let d2 = env.draft(4, "Second thing").await;
    let head = env.head().await;
    let (s, v) = env.submit("approve", "Looks fine", &[d1, d2], &head).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["posted"], 5);
    assert_eq!(v["total"], 5);

    // Order of confirm.html: comments, summary, verdict, note.
    let w = env.writes();
    let paths: Vec<_> = w.iter().map(|(_, p)| p.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/comments",
            "/comments",
            "/comments",
            "/approve",
            "/comments"
        ]
    );
    let comments = env.fake.comments("api", 1);
    let new = &comments[before..];
    assert_eq!(new.len(), 4);
    assert!(raw_of(&new[0]).starts_with("First thing"));
    assert_eq!(new[0]["inline"]["to"], 3);
    assert!(raw_of(&new[1]).starts_with("Second thing"));
    assert!(raw_of(&new[2]).starts_with("Looks fine"));
    assert!(disclosure::has(raw_of(&new[3])));
    assert_eq!(disclosure::strip(raw_of(&new[3])), "");

    // Drafts are posted, the run is gone, the reviewed head is stored (decision 87).
    assert!(env.db.list_drafts(KEY).await.unwrap().is_empty());
    assert!(env.db.list_submit_steps(KEY).await.unwrap().is_empty());
    let local = env.db.get_pr_local(KEY).await.unwrap().unwrap();
    assert_eq!(local.last_reviewed_head_sha.as_deref(), Some(head.as_str()));

    // One audit row per step plus the summary row, all on bitbucket, grouped by the run.
    let rows = env.audit().await;
    assert_eq!(rows.len(), 6, "{rows:?}");
    assert!(rows.iter().all(|r| r["forge"] == "bitbucket"));
    assert!(rows.iter().all(|r| r["result"] == "ok"));
    let actions: Vec<_> = rows.iter().map(|r| r["action"].as_str().unwrap()).collect();
    assert_eq!(actions[0], "review.approve");
    assert!(actions.contains(&"comment.line"));
    assert!(actions.contains(&"comment.pr"));
    let bulk: Vec<_> = rows[1..].iter().map(|r| r["bulkId"].clone()).collect();
    assert!(bulk.iter().all(|b| b.is_string() && *b == bulk[0]));
}

#[tokio::test]
async fn request_changes_note_only_without_summary() {
    let env = start().await;
    let head = env.head().await;
    let (s, v) = env.submit("requestChanges", "Needs work", &[], &head).await;
    assert_eq!((s, v["ok"].clone()), (200, json!(true)), "{v}");
    let paths: Vec<_> = env.writes().into_iter().map(|(_, p)| p).collect();
    assert_eq!(paths, ["/comments", "/request-changes"]);

    let (s, v) = env.submit("requestChanges", "", &[], &head).await;
    assert_eq!((s, v["ok"].clone()), (200, json!(true)), "{v}");
    let paths: Vec<_> = env.writes().into_iter().map(|(_, p)| p).collect();
    assert_eq!(
        paths[2..],
        ["/request-changes", "/comments"],
        "decision 24: the note comes with a verdict that has no text"
    );
}

#[tokio::test]
async fn approve_without_text_posts_only_the_disclosure_note() {
    let env = start().await;
    let before = comment_count(&env);
    let head = env.head().await;
    let (s, v) = env.submit("approve", "", &[], &head).await;
    assert_eq!((s, v["ok"].clone()), (200, json!(true)), "{v}");
    let paths: Vec<_> = env.writes().into_iter().map(|(_, p)| p).collect();
    assert_eq!(
        paths,
        ["/approve", "/comments"],
        "decisions 11 and 24: the note comes with a verdict that has no text"
    );
    let comments = env.fake.comments("api", 1);
    let new: Vec<_> = comments.iter().filter(|c| c["deleted"] != true).collect();
    assert_eq!(new.len(), before + 1);
    let note = raw_of(new[new.len() - 1]);
    assert!(disclosure::has(note));
    assert_eq!(disclosure::strip(note), "");
}

#[tokio::test]
async fn withdrawing_a_change_request_deletes_it_and_is_audited() {
    let env = start().await;
    let head = env.head().await;
    let (s, v) = env.submit("requestChanges", "", &[], &head).await;
    assert_eq!((s, v["ok"].clone()), (200, json!(true)), "{v}");
    let url = format!("/api/prs/{}/withdraw", enc(KEY));
    let (s, v) = env.post(&url, &json!({"verdict": "requestChanges"})).await;
    assert_eq!(s, 200, "{v}");
    assert!(
        env.writes()
            .iter()
            .any(|w| w.0 == "DELETE" && w.1 == "/request-changes")
    );
    // Nothing left to withdraw.
    let (s, v) = env.post(&url, &json!({"verdict": "requestChanges"})).await;
    assert_eq!(
        (s, v["code"].clone()),
        (409, json!("notWithdrawable")),
        "{v}"
    );
    let rows = env.audit().await;
    assert!(
        rows.iter()
            .any(|r| r["action"] == "review.withdraw" && r["forge"] == "bitbucket"),
        "{rows:?}"
    );
}

#[tokio::test]
async fn failed_draft_stops_and_retry_posts_only_the_rest() {
    let env = start().await;
    let before = comment_count(&env);
    let d1 = env.draft(3, "One").await;
    let d2 = env.draft(4, "Two").await;
    let head = env.head().await;

    env.fake.fail_nth_write(Some(2));
    let (s, v) = env.submit("approve", "Summary", &[d1, d2], &head).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["ok"], false);
    assert_eq!(v["failedAt"], "comment");
    assert_eq!(v["posted"], 1);
    assert_eq!(v["total"], 5);
    assert!(v["error"].is_string());
    assert_eq!(v["items"][0]["ok"], true);
    assert_eq!(v["items"][1]["ok"], false);
    assert!(v["items"][1]["error"].is_string());
    assert_eq!(env.writes().len(), 1);
    let drafts = env.db.list_drafts(KEY).await.unwrap();
    assert_eq!(drafts.len(), 1);
    assert_eq!((drafts[0].id, drafts[0].state), (d2, DraftState::Failed));

    // Retry: the same request. Draft one is not posted again.
    let (s, v) = env.submit("approve", "Summary", &[d1, d2], &head).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["posted"], 5);
    let paths: Vec<_> = env.writes().into_iter().map(|(_, p)| p).collect();
    assert_eq!(
        paths,
        [
            "/comments",
            "/comments",
            "/comments",
            "/approve",
            "/comments"
        ]
    );
    assert_eq!(comment_count(&env) - before, 4, "no duplicate comment");
    // The audit log has the failed attempt as well.
    let rows = env.audit().await;
    assert!(rows.iter().any(|r| r["result"] == "failed"));
}

#[tokio::test]
async fn failed_verdict_resumes_at_the_verdict() {
    let env = start().await;
    let before = comment_count(&env);
    let d1 = env.draft(3, "One").await;
    let head = env.head().await;

    // Writes: comment (1), summary (2), approve (3, fails).
    env.fake.fail_nth_write(Some(3));
    let (_, v) = env.submit("approve", "Summary", &[d1], &head).await;
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["failedAt"], "verdict");
    assert_eq!(v["posted"], 2);
    let steps = env.db.list_submit_steps(KEY).await.unwrap();
    let state = |k| steps.iter().find(|s| s.kind == k).map(|s| s.state);
    assert_eq!(
        state(SubmitStepKind::Summary),
        Some(SubmitStepState::Posted)
    );
    assert_eq!(
        state(SubmitStepKind::Verdict),
        Some(SubmitStepState::Failed)
    );
    assert_eq!(state(SubmitStepKind::Note), Some(SubmitStepState::Pending));

    let (_, v) = env.submit("approve", "Summary", &[d1], &head).await;
    assert_eq!(v["ok"], true, "{v}");
    let paths: Vec<_> = env.writes().into_iter().map(|(_, p)| p).collect();
    assert_eq!(
        paths,
        ["/comments", "/comments", "/approve", "/comments"],
        "only the verdict and the note were posted on the retry"
    );
    assert_eq!(comment_count(&env) - before, 3);
    assert!(env.db.list_submit_steps(KEY).await.unwrap().is_empty());
}

/// Suggestion drafts are rewritten before posting and `lose_response_of_nth_write` leaves the
/// draft `posting`, so the retry finds it only when the dedupe compares the rewritten text.
#[tokio::test]
async fn lost_answer_for_a_suggestion_draft_is_found_not_posted_twice() {
    let env = start().await;
    let before = comment_count(&env);
    let id = env
        .draft(3, "Use this\n```suggestion\nlet x = 1;\n```")
        .await;
    let head = env.head().await;

    env.fake.lose_response_of_nth_write(Some(1));
    let (s, v) = env.submit("comment", "", &[id], &head).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(comment_count(&env) - before, 1, "the forge has it");
    let draft = env.db.get_draft(id).await.unwrap().unwrap();
    assert_eq!(draft.state, DraftState::Posting, "outcome unknown");

    let (s, v) = env.submit("comment", "", &[id], &head).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(comment_count(&env) - before, 1, "posted nothing new");
    assert_eq!(env.fake.writes().len(), 1);
    let draft = env.db.get_draft(id).await.unwrap().unwrap();
    assert_eq!(draft.state, DraftState::Posted);
}

#[tokio::test]
async fn lost_answer_for_a_draft_then_retry_leaves_one_comment() {
    let env = start().await;
    let before = comment_count(&env);
    let id = env.draft(3, "Plain remark").await;
    let head = env.head().await;

    env.fake.lose_response_of_nth_write(Some(1));
    let (_, v) = env.submit("approve", "Summary", &[id], &head).await;
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["failedAt"], "comment");
    assert_eq!(
        env.db.get_draft(id).await.unwrap().unwrap().state,
        DraftState::Posting
    );

    let (_, v) = env.submit("approve", "Summary", &[id], &head).await;
    assert_eq!(v["ok"], true, "{v}");
    let comments = env.fake.comments("api", 1);
    let live: Vec<_> = comments.iter().filter(|c| c["deleted"] != true).collect();
    let texts: Vec<_> = live[before..].iter().map(|c| raw_of(c)).collect();
    let n = |p: &str| texts.iter().filter(|t| t.starts_with(p)).count();
    assert_eq!(n("Plain remark"), 1, "{texts:?}");
    assert_eq!(n("Summary"), 1, "{texts:?}");
}

#[tokio::test]
async fn lost_answer_for_the_summary_then_retry_leaves_one_summary() {
    let env = start().await;
    let before = comment_count(&env);
    let head = env.head().await;

    // Writes: summary (1, answer lost), approve, note.
    env.fake.lose_response_of_nth_write(Some(1));
    let (_, v) = env.submit("approve", "Only once", &[], &head).await;
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["failedAt"], "summary");
    let steps = env.db.list_submit_steps(KEY).await.unwrap();
    let s = steps.iter().find(|s| s.kind == SubmitStepKind::Summary);
    assert_eq!(s.map(|s| s.state), Some(SubmitStepState::Posting));

    let (_, v) = env.submit("approve", "Only once", &[], &head).await;
    assert_eq!(v["ok"], true, "{v}");
    let comments = env.fake.comments("api", 1);
    let live: Vec<_> = comments.iter().filter(|c| c["deleted"] != true).collect();
    let texts: Vec<_> = live[before..].iter().map(|c| raw_of(c)).collect();
    let once = texts.iter().filter(|t| t.starts_with("Only once")).count();
    assert_eq!(once, 1, "{texts:?}");
    assert_eq!(texts.len(), 2, "the summary and the note: {texts:?}");
}

#[tokio::test]
async fn lost_answer_for_the_note_then_retry_leaves_one_note() {
    let env = start().await;
    let before = comment_count(&env);
    let head = env.head().await;

    // Writes: approve (1), note (2, answer lost).
    env.fake.lose_response_of_nth_write(Some(2));
    let (_, v) = env.submit("approve", "", &[], &head).await;
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["failedAt"], "note");

    let (_, v) = env.submit("approve", "", &[], &head).await;
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(comment_count(&env) - before, 1, "one note");
}

/// Only the process died: the row is `posting` with no error and old, the comment is on the
/// forge. A path of its own (the claim takes a stale `posting` row), not the lost answer.
#[tokio::test]
async fn restart_after_a_crash_finds_a_stale_posting_draft_on_the_forge() {
    let env = start().await;
    let id = env.draft(3, "Dedupe me").await;
    let head = env.head().await;
    // The crashed attempt got the comment onto the forge but never marked the draft.
    env.comment_on_forge(
        &disclosure::append("Dedupe me"),
        Some(json!({"path": PATH, "to": 3})),
    )
    .await;
    let old = Timestamp::now()
        .checked_sub(jiff::SignedDuration::from_secs(600))
        .unwrap();
    env.db
        .set_draft_state(id, DraftState::Posting, None, None, old)
        .await
        .unwrap();
    let writes_before = env.fake.writes().len();
    let comments_before = comment_count(&env);

    let (s, v) = env.submit("comment", "", &[id], &head).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(
        env.fake.writes().len(),
        writes_before,
        "nothing was posted again"
    );
    assert_eq!(comment_count(&env), comments_before);
    let draft = env.db.get_draft(id).await.unwrap().unwrap();
    assert_eq!(draft.state, DraftState::Posted);
    assert!(draft.remote_id.is_some());
}

/// Same for a summary step left `posting` by a dead process (hand-seeded run).
#[tokio::test]
async fn restart_after_a_crash_finds_a_posting_summary_on_the_forge() {
    let env = start().await;
    let head = env.head().await;
    let started = Timestamp::now()
        .checked_sub(jiff::SignedDuration::from_secs(600))
        .unwrap();
    let run = run_id_at(ReviewVerdict::Approve, "Crash summary", started);
    env.db
        .put_submit_step(
            KEY,
            &run,
            SubmitStepKind::Summary,
            SubmitStepState::Posting,
            None,
            None,
        )
        .await
        .unwrap();
    env.comment_on_forge(&disclosure::append("Crash summary"), None)
        .await;
    let writes_before = env.fake.writes().len();

    let (s, v) = env.submit("approve", "Crash summary", &[], &head).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["ok"], true, "{v}");
    let paths: Vec<_> = env.writes().into_iter().map(|(_, p)| p).collect();
    assert_eq!(
        paths[writes_before..],
        ["/approve", "/comments"],
        "the summary was found, the verdict and the note were posted"
    );
}

#[tokio::test]
async fn a_changed_summary_is_a_new_review_not_a_resume() {
    let env = start().await;
    let head = env.head().await;
    env.fake.fail_nth_write(Some(2));
    let (_, v) = env.submit("approve", "First text", &[], &head).await;
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["failedAt"], "verdict");
    // A different summary: the posted "First text" step does not stand in for it.
    let (_, v) = env.submit("approve", "Second text", &[], &head).await;
    assert_eq!(v["ok"], true, "{v}");
    let comments = env.fake.comments("api", 1);
    let texts: Vec<_> = comments.iter().map(raw_of).collect();
    assert!(texts.iter().any(|t| t.starts_with("First text")));
    assert!(texts.iter().any(|t| t.starts_with("Second text")));
}

#[tokio::test]
async fn moved_head_stops_the_submit_and_retry() {
    let env = start().await;
    let d1 = env.draft(3, "One").await;
    let d2 = env.draft(4, "Two").await;
    let head = env.head().await;

    // First attempt fails after draft one; then someone pushes.
    env.fake.fail_nth_write(Some(2));
    let (_, v) = env.submit("approve", "", &[d1, d2], &head).await;
    assert_eq!(v["ok"], false, "{v}");
    assert!(env.fake.push_commit("api", 1, "ffeeddccbbaa"));
    let writes = env.fake.writes().len();

    let (s, v) = env.submit("approve", "", &[d1, d2], &head).await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["code"], "headChanged");
    assert_eq!(
        env.fake.writes().len(),
        writes,
        "nothing posted after the push"
    );

    // On the new head the left-over draft is stale until it is moved or discarded.
    let new_head = env.head().await;
    assert_ne!(new_head, head);
    let (s, v) = env.submit("approve", "", &[d1, d2], &new_head).await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["code"], "staleDrafts");
    assert_eq!(env.fake.writes().len(), writes);
}

#[tokio::test]
async fn empty_submit_is_refused_and_nothing_is_posted() {
    let env = start().await;
    let head = env.head().await;
    let (s, _) = env.submit("comment", "", &[], &head).await;
    assert_eq!(s, 400);
    assert!(env.fake.writes().is_empty());
}

#[tokio::test]
async fn reply_to_a_pr_level_comment_reaches_the_adapter() {
    let env = start().await;
    env.comment_on_forge("Top level question", None).await;
    let (s, detail) = env.get(&format!("/api/prs/{}", enc(KEY))).await;
    assert_eq!(s, 200, "{detail}");
    let parent = detail["comments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["body"].as_str() == Some("Top level question"))
        .unwrap_or_else(|| panic!("{detail}"))["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let before = comment_count(&env);

    let url = |id: &str| format!("/api/prs/{}/threads/{id}/replies", enc(KEY));
    let (s, v) = env.post(&url(&parent), &json!({"body": "An answer"})).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(comment_count(&env) - before, 1);
    let comments = env.fake.comments("api", 1);
    let last = comments.last().unwrap();
    assert!(raw_of(last).starts_with("An answer"));
    assert_eq!(last["parent"]["id"].to_string(), parent);

    // An id that is on the PR neither as a thread nor as a comment is still a 404.
    let (s, v) = env.post(&url("999999"), &json!({"body": "Nope"})).await;
    assert_eq!(s, 404, "{v}");
    assert_eq!(comment_count(&env) - before, 1);
}

fn merge_body(head: &str) -> Value {
    json!({
        "method": "merge", "commitHeadline": "Merge it", "commitBody": "",
        "deleteBranch": false, "expectedHeadSha": head,
    })
}

#[tokio::test]
async fn merge_refuses_a_moved_head_and_merges_the_expected_one() {
    let env = start().await;
    let head = env.head().await;
    assert!(env.fake.push_commit("api", 1, "ffeeddccbbaa"));
    let (s, v) = env
        .post(&format!("/api/prs/{}/merge", enc(KEY)), &merge_body(&head))
        .await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["code"], "headChanged");
    assert!(
        env.fake.writes().is_empty(),
        "the merge call was never made"
    );
    assert_eq!(env.fake.pr("api", 1).unwrap()["state"], "OPEN");

    let live = env.head().await;
    let (s, v) = env
        .post(&format!("/api/prs/{}/merge", enc(KEY)), &merge_body(&live))
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(env.fake.pr("api", 1).unwrap()["state"], "MERGED");
    let rows = env.audit().await;
    assert!(rows.iter().any(|r| r["action"] == "pr.merge"
        && r["result"] == "failed"
        && r["forge"] == "bitbucket"));
    assert!(
        rows.iter()
            .any(|r| r["action"] == "pr.merge" && r["result"] == "ok" && r["forge"] == "bitbucket")
    );
}

#[tokio::test]
async fn decline_and_withdraw_are_audited_on_bitbucket() {
    let env = start().await;
    let head = env.head().await;
    let (_, v) = env.submit("approve", "", &[], &head).await;
    assert_eq!(v["ok"], true, "{v}");

    // Withdraw only what I hold.
    let url = format!("/api/prs/{}/withdraw", enc(KEY));
    let (s, v) = env.post(&url, &json!({"verdict": "requestChanges"})).await;
    assert_eq!(
        (s, v["code"].clone()),
        (409, json!("notWithdrawable")),
        "{v}"
    );
    let (s, v) = env.post(&url, &json!({"verdict": "approve"})).await;
    assert_eq!(s, 200, "{v}");
    let (s, v) = env.post(&url, &json!({"verdict": "approve"})).await;
    assert_eq!(s, 409, "{v}");
    let (s, _) = env.post(&url, &json!({"verdict": "comment"})).await;
    assert_eq!(s, 400);
    assert!(
        env.writes()
            .iter()
            .any(|w| w.0 == "DELETE" && w.1 == "/approve")
    );

    // Decline closes; reopen does not exist on Bitbucket.
    let state = format!("/api/prs/{}/state", enc(KEY));
    let (s, v) = env.post(&state, &json!({"action": "reopen"})).await;
    assert_eq!(s, 404, "{v}");
    let (s, v) = env.post(&state, &json!({"action": "close"})).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(env.fake.pr("api", 1).unwrap()["state"], "DECLINED");

    let rows = env.audit().await;
    for action in ["review.withdraw", "pr.close", "review.approve"] {
        assert!(
            rows.iter()
                .any(|r| r["action"] == action && r["forge"] == "bitbucket"),
            "{action}: {rows:?}"
        );
    }
}
