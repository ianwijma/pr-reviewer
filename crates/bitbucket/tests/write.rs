//! Contract tests, write side: `BitbucketAdapter` against `prr_testkit::FakeBitbucket`.

use std::sync::Arc;
use std::time::Duration;

use prr_bitbucket::{BitbucketAdapter, BitbucketClient, MergePoll, NoSleepClock};
use prr_core::disclosure::DISCLOSURE_NOTE;
use prr_core::model::{CommentKind, DiffSide, Forge, PrRef, PrState, ReviewerState, TaskState};
use prr_forge::{
    CommentSubject, ForgeAdapter, ForgeError, MergeMethod, MergeRequest, NewComment, ReviewVerdict,
};
use prr_testkit::FakeBitbucket;
use prr_testkit::bitbucket::{EMAIL, READ_ONLY_TOKEN, VALID_TOKEN, WORKSPACE};
use serde_json::json;

fn adapter_with(base: &str, token: &str) -> (BitbucketAdapter, Arc<NoSleepClock>) {
    let clock = Arc::new(NoSleepClock::default());
    let client = BitbucketClient::with_clock(Some(base), EMAIL, token, clock.clone()).unwrap();
    (BitbucketAdapter::new(client), clock)
}

async fn setup() -> (FakeBitbucket, BitbucketAdapter) {
    let fake = FakeBitbucket::start().await;
    let (a, _) = adapter_with(&fake.base_url(), VALID_TOKEN);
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

fn comment(subject: CommentSubject, body: &str) -> NewComment {
    NewComment {
        subject,
        path: None,
        side: None,
        line: None,
        start_line: None,
        start_side: None,
        body: body.into(),
    }
}

fn line(path: &str, side: DiffSide, n: u32, body: &str) -> NewComment {
    NewComment {
        path: Some(path.into()),
        side: Some(side),
        line: Some(n),
        ..comment(CommentSubject::Line, body)
    }
}

fn file(path: &str, body: &str) -> NewComment {
    NewComment {
        path: Some(path.into()),
        ..comment(CommentSubject::File, body)
    }
}

async fn post(a: &BitbucketAdapter, c: NewComment) -> prr_forge::PostedComment {
    a.post_comment(&pr("api", 1), "1", "head", c).await.unwrap()
}

fn last_comment(f: &FakeBitbucket) -> serde_json::Value {
    f.comments("api", 1).last().unwrap().clone()
}

// ---- comments ----

#[tokio::test]
async fn pr_comment_carries_the_disclosure_note() {
    let (f, a) = setup().await;
    let p = post(&a, comment(CommentSubject::Pr, "Looks good")).await;
    let c = last_comment(&f);
    assert_eq!(p.id, c["id"].to_string());
    let raw = c["content"]["raw"].as_str().unwrap();
    assert!(raw.starts_with("Looks good"));
    assert!(raw.ends_with(DISCLOSURE_NOTE));
    let w = f.writes();
    assert_eq!(w[0].method, "POST");
    assert!(w[0].path.ends_with("/pullrequests/1/comments"));
    assert!(w[0].body.get("inline").is_none());
    // Already disclosed: no second note.
    let again = prr_core::disclosure::append("x");
    post(&a, comment(CommentSubject::Pr, &again)).await;
    let raw = last_comment(&f)["content"]["raw"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(raw.matches(DISCLOSURE_NOTE).count(), 1);
}

#[tokio::test]
async fn line_comments_on_both_sides_and_ranges() {
    let (f, a) = setup().await;
    post(&a, line("src/a.rs", DiffSide::Right, 12, "right")).await;
    post(&a, line("src/a.rs", DiffSide::Left, 4, "left")).await;
    let range = NewComment {
        start_line: Some(8),
        start_side: Some(DiffSide::Right),
        ..line("src/a.rs", DiffSide::Right, 12, "range")
    };
    post(&a, range).await;
    let left_range = NewComment {
        start_line: Some(2),
        ..line("src/a.rs", DiffSide::Left, 4, "left range")
    };
    post(&a, left_range).await;
    let w = f.writes();
    assert_eq!(w[0].body["inline"], json!({"path": "src/a.rs", "to": 12}));
    assert_eq!(w[1].body["inline"], json!({"path": "src/a.rs", "from": 4}));
    assert_eq!(
        w[2].body["inline"],
        json!({"path": "src/a.rs", "to": 12, "start_to": 8})
    );
    assert_eq!(
        w[3].body["inline"],
        json!({"path": "src/a.rs", "from": 4, "start_from": 2})
    );
}

#[tokio::test]
async fn a_range_across_sides_is_refused_before_any_call() {
    let (f, a) = setup().await;
    let bad = NewComment {
        start_line: Some(2),
        start_side: Some(DiffSide::Left),
        ..line("src/a.rs", DiffSide::Right, 12, "x")
    };
    let e = a
        .post_comment(&pr("api", 1), "1", "h", bad)
        .await
        .unwrap_err();
    assert!(matches!(e, ForgeError::Http { status: 422, .. }));
    assert_eq!(f.write_attempts(), 0);
}

#[tokio::test]
async fn file_comment_uses_path_only_inline_when_accepted() {
    let (f, a) = setup().await;
    assert!(!a.caps().file_comments);
    post(&a, file("src/a.rs", "whole file")).await;
    let w = f.writes();
    assert_eq!(w[0].body["inline"], json!({"path": "src/a.rs"}));
    assert!(
        !w[0].body["content"]["raw"]
            .as_str()
            .unwrap()
            .starts_with("(file)")
    );
    assert!(a.caps().file_comments);
}

#[tokio::test]
async fn file_comment_falls_back_to_line_one_and_remembers() {
    let (f, a) = setup().await;
    f.allow_file_comments(false);
    post(&a, file("src/a.rs", "whole file")).await;
    let c = last_comment(&f);
    assert_eq!(c["inline"], json!({"path": "src/a.rs", "to": 1}));
    assert!(
        c["content"]["raw"]
            .as_str()
            .unwrap()
            .starts_with("(file) whole file")
    );
    assert!(
        c["content"]["raw"]
            .as_str()
            .unwrap()
            .ends_with(DISCLOSURE_NOTE)
    );
    assert!(!a.caps().file_comments);
    // One refused try, one post.
    assert_eq!(f.write_attempts(), 2);

    // Later file comments go straight to the fallback (no second refused try).
    f.allow_file_comments(true);
    post(&a, file("src/b.rs", "again")).await;
    assert_eq!(f.write_attempts(), 3);
    assert_eq!(
        last_comment(&f)["inline"],
        json!({"path": "src/b.rs", "to": 1})
    );
}

#[tokio::test]
async fn suggestion_is_a_labelled_code_block() {
    let (f, a) = setup().await;
    assert!(!a.caps().suggestions);
    let body = "Use this\n\n```suggestion\nlet x = 2;\n```";
    post(&a, line("src/a.rs", DiffSide::Right, 3, body)).await;
    let raw = last_comment(&f)["content"]["raw"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(raw.starts_with("Use this\n\n**Suggested change**\n```rust\nlet x = 2;\n```"));
    assert!(!raw.contains("```suggestion"));
    assert!(raw.ends_with(DISCLOSURE_NOTE));
}

#[tokio::test]
async fn replies_work_on_thread_roots_and_pr_level_comments() {
    let (f, a) = setup().await;
    // Thread root 3 (inline) and PR-level comment 1 (decision 96).
    let inline_reply = a.reply(&pr("api", 1), "3", "inline reply").await.unwrap();
    let pr_reply = a.reply(&pr("api", 1), "1", "pr reply").await.unwrap();
    let w = f.writes();
    assert_eq!(w[0].body["parent"], json!({"id": 3}));
    assert_eq!(w[1].body["parent"], json!({"id": 1}));
    assert!(
        w[1].body["content"]["raw"]
            .as_str()
            .unwrap()
            .ends_with(DISCLOSURE_NOTE)
    );
    assert_ne!(inline_reply.id, pr_reply.id);

    // The read side shows the new PR-level reply with its parent.
    let d = a.get_pr(&pr("api", 1)).await.unwrap();
    let r = d.comments.iter().find(|c| c.id == pr_reply.id).unwrap();
    assert_eq!(r.parent_id.as_deref(), Some("1"));
    assert!(r.is_mine && r.has_disclosure);
}

#[tokio::test]
async fn edit_and_delete_comment() {
    let (f, a) = setup().await;
    let p = post(&a, comment(CommentSubject::Pr, "first")).await;
    a.edit_comment(&pr("api", 1), &p.id, CommentKind::Issue, "second")
        .await
        .unwrap();
    let raw = last_comment(&f)["content"]["raw"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(raw.starts_with("second") && raw.ends_with(DISCLOSURE_NOTE));
    a.delete_comment(&pr("api", 1), &p.id, CommentKind::Issue)
        .await
        .unwrap();
    assert_eq!(last_comment(&f)["deleted"], true);
    let w = f.writes();
    assert_eq!(w[1].method, "PUT");
    assert_eq!(w[2].method, "DELETE");
}

#[tokio::test]
async fn resolve_and_unresolve_a_thread() {
    let (f, a) = setup().await;
    let p = pr("api", 1);
    a.set_thread_resolved(&p, "3", true).await.unwrap();
    let d = a.get_pr(&p).await.unwrap();
    assert!(d.threads.iter().find(|t| t.id == "3").unwrap().resolved);
    a.set_thread_resolved(&p, "3", false).await.unwrap();
    let d = a.get_pr(&p).await.unwrap();
    assert!(!d.threads.iter().find(|t| t.id == "3").unwrap().resolved);
    // Already in the wanted state: still fine.
    a.set_thread_resolved(&p, "3", false).await.unwrap();
    let paths: Vec<String> = f
        .writes()
        .iter()
        .map(|w| format!("{} {}", w.method, w.path))
        .collect();
    assert!(paths[0].ends_with("/comments/3/resolve") && paths[0].starts_with("POST"));
    assert!(paths[1].starts_with("DELETE"));
}

#[tokio::test]
async fn non_numeric_ids_never_reach_the_network() {
    let (f, a) = setup().await;
    let p = pr("api", 1);
    assert!(matches!(
        a.reply(&p, "3/../x", "b").await,
        Err(ForgeError::NotFound)
    ));
    assert!(matches!(
        a.delete_task(&p, "abc").await,
        Err(ForgeError::NotFound)
    ));
    assert_eq!(f.write_attempts(), 0);
}

// ---- verdicts, decline ----

fn my_state(f: &FakeBitbucket) -> Option<String> {
    f.pr("api", 1).unwrap()["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["user"]["nickname"] == "prr-tester")
        .and_then(|p| p["state"].as_str().map(str::to_owned))
}

#[tokio::test]
async fn approve_request_changes_and_withdraw() {
    let (f, a) = setup().await;
    let p = pr("api", 1);
    a.set_verdict(&p, ReviewVerdict::Approve, true)
        .await
        .unwrap();
    assert_eq!(my_state(&f).as_deref(), Some("approved"));
    a.set_verdict(&p, ReviewVerdict::Approve, false)
        .await
        .unwrap();
    assert_eq!(my_state(&f), None);
    a.set_verdict(&p, ReviewVerdict::RequestChanges, true)
        .await
        .unwrap();
    assert_eq!(my_state(&f).as_deref(), Some("changes_requested"));
    let d = a.get_pr(&p).await.unwrap();
    assert!(
        d.reviewers
            .iter()
            .any(|r| r.is_me && r.state == ReviewerState::ChangesRequested)
    );
    a.set_verdict(&p, ReviewVerdict::RequestChanges, false)
        .await
        .unwrap();
    assert_eq!(my_state(&f), None);
    let calls: Vec<String> = f
        .writes()
        .iter()
        .map(|w| format!("{} {}", w.method, w.path))
        .collect();
    assert_eq!(calls.len(), 4);
    assert!(calls[0].starts_with("POST") && calls[0].ends_with("/approve"));
    assert!(calls[1].starts_with("DELETE") && calls[1].ends_with("/approve"));
    assert!(calls[2].ends_with("/request-changes"));
    assert!(calls[3].starts_with("DELETE") && calls[3].ends_with("/request-changes"));
    assert!(matches!(
        a.set_verdict(&p, ReviewVerdict::Comment, true).await,
        Err(ForgeError::Unsupported)
    ));
}

#[tokio::test]
async fn decline_closes_and_reopen_is_unsupported() {
    let (f, a) = setup().await;
    let p = pr("api", 1);
    assert!(matches!(
        a.set_pr_state(&p, "1", false).await,
        Err(ForgeError::Unsupported)
    ));
    a.set_pr_state(&p, "1", true).await.unwrap();
    assert_eq!(f.pr("api", 1).unwrap()["state"], "DECLINED");
    assert_eq!(a.get_pr(&p).await.unwrap().summary.state, PrState::Closed);
    // A second decline is the forge's 400, passed on.
    assert!(matches!(
        a.set_pr_state(&p, "1", true).await,
        Err(ForgeError::Http { status: 400, .. })
    ));
}

// ---- tasks ----

#[tokio::test]
async fn task_lifecycle_without_disclosure_note() {
    let (f, a) = setup().await;
    let p = pr("api", 1);
    let before = a.list_tasks(&p).await.unwrap().len();
    let t = a
        .create_task(&p, "  Add a test  ", Some("3"))
        .await
        .unwrap();
    assert_eq!(t.body, "Add a test");
    assert_eq!(t.state, TaskState::Open);
    assert_eq!(t.comment_id.as_deref(), Some("3"));
    let w = f.writes();
    assert_eq!(w[0].body["content"]["raw"], "Add a test");
    assert_eq!(w[0].body["comment"], json!({"id": 3}));

    let done = a.set_task_state(&p, &t.id, true).await.unwrap();
    assert_eq!(done.state, TaskState::Resolved);
    assert!(done.resolved_at.is_some() && done.resolved_by.is_some());
    let open = a.set_task_state(&p, &t.id, false).await.unwrap();
    assert_eq!(open.state, TaskState::Open);
    assert!(open.resolved_at.is_none());

    let edited = a.edit_task(&p, &t.id, "Add two tests").await.unwrap();
    assert_eq!(edited.body, "Add two tests");

    // No disclosure note anywhere on a task (decision 99).
    assert!(f.tasks("api", 1).iter().all(|x| {
        !x["content"]["raw"]
            .as_str()
            .unwrap()
            .contains("Posted with prr")
    }));

    // Without a comment.
    let free = a.create_task(&p, "Standalone", None).await.unwrap();
    assert!(free.comment_id.is_none());
    assert!(f.writes().last().unwrap().body.get("comment").is_none());

    a.delete_task(&p, &t.id).await.unwrap();
    a.delete_task(&p, &free.id).await.unwrap();
    assert_eq!(a.list_tasks(&p).await.unwrap().len(), before);
    assert!(matches!(
        a.delete_task(&p, &t.id).await,
        Err(ForgeError::NotFound)
    ));
    assert!(matches!(
        a.create_task(&p, "   ", None).await,
        Err(ForgeError::Http { status: 422, .. })
    ));
}

// ---- merge ----

fn merge_req(method: MergeMethod) -> MergeRequest {
    MergeRequest {
        method,
        commit_headline: "Merge it".into(),
        commit_body: "Because.".into(),
        delete_branch: true,
        expected_head_sha: "a1b2c3d4e5f60000000000000000000000000000".into(),
    }
}

#[tokio::test]
async fn merge_polls_the_task_status_until_success() {
    let fake = FakeBitbucket::start().await;
    fake.merge_pending_polls(3);
    let (a, clock) = adapter_with(&fake.base_url(), VALID_TOKEN);
    let out = a
        .merge(&pr("api", 1), "1", merge_req(MergeMethod::Squash))
        .await
        .unwrap();
    assert_eq!(out.branch, prr_forge::BranchOutcome::Deleted);
    assert_eq!(fake.pr("api", 1).unwrap()["state"], "MERGED");
    let w = fake.writes();
    assert!(w[0].path.ends_with("/pullrequests/1/merge?async=true"));
    assert_eq!(w[0].body["merge_strategy"], "squash");
    assert_eq!(w[0].body["close_source_branch"], true);
    assert_eq!(w[0].body["message"], "Merge it\n\nBecause.");
    // 3 PENDING answers and the SUCCESS: four polls, 2 s apart.
    assert_eq!(clock.slept(), vec![Duration::from_secs(2); 4]);
}

#[tokio::test]
async fn merge_times_out_after_two_minutes() {
    let fake = FakeBitbucket::start().await;
    fake.merge_pending_polls(1000);
    let (a, clock) = adapter_with(&fake.base_url(), VALID_TOKEN);
    let e = a
        .merge(&pr("api", 1), "1", merge_req(MergeMethod::Merge))
        .await
        .unwrap_err();
    assert!(matches!(e, ForgeError::Http { status: 408, .. }), "{e:?}");
    assert_eq!(clock.slept().len(), 60);
    assert_eq!(fake.pr("api", 1).unwrap()["state"], "OPEN");
}

#[tokio::test]
async fn a_poll_error_after_the_202_is_still_merging_not_failed() {
    for status in [401, 404, 429, 500] {
        let fake = FakeBitbucket::start().await;
        fake.fail_merge_polls(Some(status));
        let (a, _) = adapter_with(&fake.base_url(), VALID_TOKEN);
        let e = a
            .merge(&pr("api", 1), "1", merge_req(MergeMethod::Merge))
            .await
            .unwrap_err();
        match e {
            ForgeError::Http {
                status: 408,
                message,
            } => assert!(message.contains("still merging"), "{message}"),
            other => panic!("poll status {status}: {other:?}"),
        }
    }
}

#[tokio::test]
async fn merge_poll_is_injectable() {
    let fake = FakeBitbucket::start().await;
    fake.merge_pending_polls(1000);
    let (a, clock) = adapter_with(&fake.base_url(), VALID_TOKEN);
    let a = a.with_merge_poll(MergePoll {
        interval: Duration::from_millis(10),
        timeout: Duration::from_millis(50),
    });
    assert!(
        a.merge(&pr("api", 1), "1", merge_req(MergeMethod::Merge))
            .await
            .is_err()
    );
    assert_eq!(clock.slept(), vec![Duration::from_millis(10); 5]);
}

#[tokio::test]
async fn merge_refuses_a_strategy_the_branch_does_not_allow_and_plain_rebase() {
    let (f, a) = setup().await;
    let e = a
        .merge(&pr("api", 1), "1", merge_req(MergeMethod::Rebase))
        .await
        .unwrap_err();
    assert!(matches!(e, ForgeError::Http { status: 422, .. }));
    assert_eq!(f.write_attempts(), 0);
    // A merged PR cannot merge again: the forge's 400 comes through.
    a.merge(&pr("api", 1), "1", merge_req(MergeMethod::Merge))
        .await
        .unwrap();
    let e = a
        .merge(&pr("api", 1), "1", merge_req(MergeMethod::Merge))
        .await
        .unwrap_err();
    assert!(matches!(e, ForgeError::Http { status: 400, .. }));
}

#[tokio::test]
async fn merge_options_come_from_the_branch_and_the_pr_state() {
    let (_f, a) = setup().await;
    let o = a.merge_options(&pr("api", 1)).await.unwrap();
    assert!(o.allowed.contains(&MergeMethod::Merge));
    assert!(o.allowed.contains(&MergeMethod::Squash));
    assert_eq!(o.default_method, MergeMethod::Merge);
    assert!(o.blockers.is_empty());
    // A failing build status and an open task only warn.
    assert!(o.warnings.iter().any(|w| w.contains("failing")));
    assert!(o.warnings.iter().any(|w| w.contains("open task")));
    assert_eq!(o.head_sha, "a1b2c3d4e5f60000000000000000000000000000");

    // api#3 has a merge conflict entry in its diffstat.
    let c = a.merge_options(&pr("api", 3)).await.unwrap();
    assert!(
        c.blockers
            .iter()
            .any(|b| b.kind == prr_forge::MergeBlockerKind::Conflicts)
    );
}

// ---- failures ----

#[tokio::test]
async fn fail_nth_write_fails_that_write_and_the_retry_succeeds() {
    let (f, a) = setup().await;
    f.fail_nth_write(Some(2));
    post(&a, line("src/a.rs", DiffSide::Right, 1, "one")).await;
    let e = a
        .post_comment(
            &pr("api", 1),
            "1",
            "h",
            line("src/a.rs", DiffSide::Right, 2, "two"),
        )
        .await
        .unwrap_err();
    assert!(matches!(e, ForgeError::Http { status: 500, .. }), "{e:?}");
    // One comment landed, the failed one did not.
    assert_eq!(f.writes().len(), 1);
    assert_eq!(f.write_attempts(), 2);
    post(&a, line("src/a.rs", DiffSide::Right, 2, "two")).await;
    assert_eq!(f.writes().len(), 2);
}

#[tokio::test]
async fn read_only_token_gets_a_permission_error_on_a_write() {
    let fake = FakeBitbucket::start().await;
    let (a, _) = adapter_with(&fake.base_url(), READ_ONLY_TOKEN);
    let e = a
        .post_comment(&pr("api", 1), "1", "h", comment(CommentSubject::Pr, "x"))
        .await
        .unwrap_err();
    match e {
        ForgeError::TokenPermission { message } => assert!(!message.is_empty()),
        other => panic!("{other:?}"),
    }
    assert!(fake.writes().is_empty());
}

#[tokio::test]
async fn unsupported_writes_stay_unsupported() {
    let (_f, a) = setup().await;
    let p = pr("api", 1);
    assert!(matches!(
        a.dismiss_review("1", "m").await,
        Err(ForgeError::Unsupported)
    ));
    assert!(matches!(
        a.submit_review(
            &p,
            "1",
            prr_forge::SubmitReviewInput {
                commit_sha: "h".into(),
                verdict: ReviewVerdict::Comment,
                body: String::new(),
                threads: vec![]
            }
        )
        .await,
        Err(ForgeError::Unsupported)
    ));
}
