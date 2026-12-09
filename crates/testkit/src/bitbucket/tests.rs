//! Self-tests of the fake Bitbucket: fixtures, routes, write state and switches.

use reqwest::redirect::Policy;
use reqwest::{Client, Method, Response, StatusCode};
use serde_json::{Value, json};

use super::*;

struct T {
    fake: FakeBitbucket,
    http: Client,
}

impl T {
    async fn new() -> Self {
        Self {
            fake: FakeBitbucket::start().await,
            http: Client::builder().redirect(Policy::none()).build().unwrap(),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.fake.base_url())
    }

    async fn send(&self, token: &str, m: Method, path: &str, body: Option<Value>) -> Response {
        let mut r = self
            .http
            .request(m, self.url(path))
            .header("authorization", auth_header(token));
        if let Some(b) = body {
            r = r.json(&b);
        }
        r.send().await.unwrap()
    }

    async fn get(&self, path: &str) -> Response {
        self.send(VALID_TOKEN, Method::GET, path, None).await
    }

    async fn get_json(&self, path: &str) -> Value {
        let r = self.get(path).await;
        assert_eq!(r.status(), 200, "GET {path}");
        r.json().await.unwrap()
    }

    async fn post(&self, path: &str, body: Value) -> Response {
        self.send(VALID_TOKEN, Method::POST, path, Some(body)).await
    }

    async fn call(&self, m: Method, path: &str) -> Response {
        self.send(VALID_TOKEN, m, path, None).await
    }
}

const PR1: &str = "/repositories/prr-sandbox/api/pullrequests/1";

fn ids(page: &Value) -> Vec<u64> {
    page["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["id"].as_u64().unwrap())
        .collect()
}

fn comment(all: &[Value], id: u64) -> &Value {
    all.iter().find(|c| c["id"] == id).unwrap()
}

#[tokio::test]
async fn tokens_and_user() {
    let t = T::new().await;
    let me = t.get_json("/user").await;
    assert_eq!(me["nickname"], VIEWER_NICKNAME);
    assert_eq!(me["account_id"], VIEWER_ACCOUNT_ID);
    assert_eq!(
        t.send(INVALID_TOKEN, Method::GET, "/user", None)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let none = t.http.get(t.url("/user")).send().await.unwrap();
    assert_eq!(none.status(), 401);
    // Read-only token reads, but cannot write; the refused write is not counted.
    assert_eq!(
        t.send(READ_ONLY_TOKEN, Method::GET, PR1, None)
            .await
            .status(),
        200
    );
    let denied = t
        .send(
            READ_ONLY_TOKEN,
            Method::POST,
            &format!("{PR1}/comments"),
            Some(json!({"content": {"raw": "x"}})),
        )
        .await;
    assert_eq!(denied.status(), 403);
    assert_eq!(t.fake.write_attempts(), 0);
    // The `/2.0` prefix is optional.
    let bare = t
        .http
        .get(format!("{}/user", t.fake.root_url()))
        .header("authorization", auth_header(VALID_TOKEN))
        .send()
        .await
        .unwrap();
    assert_eq!(bare.status(), 200);
}

#[tokio::test]
async fn workspaces_repos_and_pagelen() {
    let t = T::new().await;
    let ws = t.get_json("/user/workspaces").await;
    assert_eq!(ws["values"][0]["workspace"]["slug"], WORKSPACE);
    let repos = t
        .get_json("/repositories/prr-sandbox?pagelen=1&role=member")
        .await;
    assert_eq!(repos["size"], 2);
    assert_eq!(repos["values"].as_array().unwrap().len(), 1);
    let next = repos["next"].as_str().unwrap().to_owned();
    let page2: Value = t
        .http
        .get(&next)
        .header("authorization", auth_header(VALID_TOKEN))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(page2["values"][0]["slug"], "web");
    assert!(page2.get("next").is_none());
    assert_eq!(
        t.get("/repositories/prr-sandbox/api/pullrequests?pagelen=51")
            .await
            .status(),
        400
    );
    assert_eq!(
        t.get("/repositories/other/api/pullrequests").await.status(),
        404
    );
}

#[tokio::test]
async fn pr_lists_filter_and_trim() {
    let t = T::new().await;
    let open = t
        .get_json("/repositories/prr-sandbox/api/pullrequests?state=OPEN&pagelen=50")
        .await;
    assert_eq!(ids(&open), [1, 2, 3]);
    // Drafts are listed (api#2) and `reviewers` is not in the list by default.
    assert_eq!(open["values"][1]["draft"], true);
    assert!(open["values"][0].get("reviewers").is_none());
    let with = t
        .get_json("/repositories/prr-sandbox/api/pullrequests?fields=values.reviewers.account_id,values.participants.state")
        .await;
    assert_eq!(with["values"][0]["reviewers"].as_array().unwrap().len(), 3);
    assert_eq!(with["values"][0]["participants"][1]["state"], "approved");
    // Reviewer filter.
    let q = format!(
        "/repositories/prr-sandbox/api/pullrequests?q=reviewers.account_id%3D%22{VIEWER_ACCOUNT_ID}%22"
    );
    assert_eq!(ids(&t.get_json(&q).await), [1, 3]);
    let none = "/repositories/prr-sandbox/api/pullrequests?q=reviewers.account_id%3D%22nobody%22";
    assert_eq!(ids(&t.get_json(none).await), Vec::<u64>::new());
    // Merged PRs only when asked for.
    let merged = t
        .get_json("/repositories/prr-sandbox/api/pullrequests?state=MERGED")
        .await;
    assert_eq!(ids(&merged), [4]);
    // `updated_on >` cursor and sort.
    let after = "/repositories/prr-sandbox/api/pullrequests?sort=-updated_on&q=updated_on%3E%222026-12-03T00:00:00Z%22";
    assert_eq!(ids(&t.get_json(after).await), [1, 2]);
    // Mine: authored by the viewer, across repos, user id as uuid with braces (encoded).
    let mine = t
        .get_json("/workspaces/prr-sandbox/pullrequests/%7B11111111-aaaa-4bbb-8ccc-000000000001%7D?state=OPEN")
        .await;
    assert_eq!(
        mine["values"][0]["source"]["repository"]["full_name"],
        "prr-sandbox/web"
    );
    assert_eq!(mine["size"], 1);
}

#[tokio::test]
async fn pr_detail_shapes() {
    let t = T::new().await;
    let pr = t.get_json(PR1).await;
    assert_eq!(pr["source"]["commit"]["hash"].as_str().unwrap().len(), 12);
    assert_eq!(
        pr["destination"]["branch"]["default_merge_strategy"],
        "merge_commit"
    );
    assert_eq!(pr["task_count"], 2);
    assert_eq!(pr["comment_count"], 9, "the deleted comment is not counted");
    let states: Vec<_> = pr["participants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["role"].as_str().unwrap(), p["state"].clone()))
        .collect();
    assert_eq!(
        states,
        [
            ("REVIEWER", Value::Null),
            ("REVIEWER", json!("approved")),
            ("REVIEWER", json!("changes_requested")),
            ("PARTICIPANT", Value::Null),
        ]
    );
    let c = t
        .get_json("/repositories/prr-sandbox/api/commit/a1b2c3d4e5f6")
        .await;
    assert_eq!(c["hash"], "a1b2c3d4e5f60000000000000000000000000000");
    assert_eq!(
        t.get("/repositories/prr-sandbox/api/pullrequests/99")
            .await
            .status(),
        404
    );
}

#[tokio::test]
async fn comment_fixture_shapes() {
    let t = T::new().await;
    let page = t.get_json(&format!("{PR1}/comments?pagelen=100")).await;
    let all = page["values"].as_array().unwrap();
    // {to}, {from}, {from,to}, from: null, range, path only.
    assert_eq!(
        comment(all, 3)["inline"],
        json!({"path": "src/auth/refresh.rs", "to": 12})
    );
    assert_eq!(comment(all, 5)["inline"]["from"], 7);
    assert!(comment(all, 5)["inline"].get("to").is_none());
    assert_eq!(comment(all, 6)["inline"]["from"], 8);
    assert_eq!(comment(all, 6)["inline"]["to"], 9);
    assert!(comment(all, 7)["inline"]["from"].is_null());
    assert_eq!(comment(all, 7)["inline"]["to"], 20);
    assert_eq!(comment(all, 8)["inline"]["start_to"], 18);
    assert_eq!(comment(all, 9)["inline"], json!({"path": "README.md"}));
    // PR-level comment with a reply.
    assert!(comment(all, 1).get("inline").is_none());
    assert_eq!(comment(all, 2)["parent"]["id"], 1);
    // Resolution: absent, null, present.
    assert!(comment(all, 3).get("resolution").is_none());
    assert!(comment(all, 5)["resolution"].is_null());
    assert_eq!(comment(all, 6)["resolution"]["type"], "comment_resolution");
    assert_eq!(comment(all, 10)["deleted"], true);
    // Anchor commit link on an older commit.
    assert!(
        comment(all, 3)["links"]["code"]["href"]
            .as_str()
            .unwrap()
            .contains("9f8e7d6c5b4a")
    );
    // Default page length is 10, over 100 is refused.
    assert_eq!(
        t.get(&format!("{PR1}/comments?pagelen=101")).await.status(),
        400
    );
}

#[tokio::test]
async fn tasks_statuses_commits() {
    let t = T::new().await;
    let tasks = t.get_json(&format!("{PR1}/tasks?pagelen=100")).await;
    assert_eq!(tasks["values"][0]["state"], "UNRESOLVED");
    assert!(tasks["values"][0].get("comment").is_none());
    assert_eq!(tasks["values"][1]["state"], "RESOLVED");
    assert_eq!(tasks["values"][1]["comment"]["id"], 3);
    assert_eq!(
        tasks["values"][1]["resolved_by"]["nickname"],
        "alice-author"
    );
    let st = t.get_json(&format!("{PR1}/statuses")).await;
    let states: Vec<_> = st["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["state"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(states, ["SUCCESSFUL", "FAILED", "INPROGRESS", "STOPPED"]);
    let commits = t.get_json(&format!("{PR1}/commits")).await;
    assert_eq!(commits["size"], 2);
}

async fn follow(t: &T, r: Response) -> Response {
    assert_eq!(r.status(), 302);
    let loc = r.headers()["location"].to_str().unwrap().to_owned();
    assert!(loc.contains("%0D"), "{loc}");
    t.http
        .get(loc)
        .header("authorization", auth_header(VALID_TOKEN))
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn diffstat_pages_and_redirect() {
    let t = T::new().await;
    // PR-level diffstat answers 302 to the repo-level URL.
    let r = follow(
        &t,
        t.get("/repositories/prr-sandbox/api/pullrequests/3/diffstat?pagelen=500")
            .await,
    )
    .await;
    assert_eq!(r.status(), 200);
    let p1: Value = r.json().await.unwrap();
    assert_eq!(p1["size"], MANY_FILES);
    assert_eq!(p1["values"].as_array().unwrap().len(), 500);
    let next = p1["next"].as_str().unwrap().to_owned();
    let p2: Value = t
        .http
        .get(next)
        .header("authorization", auth_header(VALID_TOKEN))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(p2["values"].as_array().unwrap().len(), MANY_FILES - 500);
    assert!(p2.get("next").is_none());
    assert_eq!(p2["values"][MANY_FILES - 501]["status"], "merge conflict");
    assert_eq!(
        t.get("/repositories/prr-sandbox/api/pullrequests/3/diffstat?pagelen=501")
            .await
            .status(),
        302,
        "the redirect comes first"
    );
}

#[tokio::test]
async fn diffstat_small_and_since_view() {
    let t = T::new().await;
    let r = follow(&t, t.get(&format!("{PR1}/diffstat")).await).await;
    let p: Value = r.json().await.unwrap();
    assert_eq!(p["size"], 6);
    let statuses: Vec<_> = p["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["status"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        statuses,
        [
            "added", "modified", "modified", "modified", "renamed", "removed"
        ]
    );
    // Two commits that are not the PR's range: the since-viewed answer, one path.
    let since = t
        .get_json("/repositories/prr-sandbox/api/diffstat/a1b2c3d4e5f60000000000000000000000000000..9f8e7d6c5b4a0000000000000000000000000000?topic=false")
        .await;
    assert_eq!(since["size"], 1);
    assert_eq!(since["values"][0]["new"]["path"], "src/auth/session.rs");
}

#[tokio::test]
async fn per_file_diff_and_555() {
    let t = T::new().await;
    let spec = "a1b2c3d4e5f6..0f1e2d3c4b5a";
    let ok = t
        .get(&format!(
            "/repositories/prr-sandbox/api/diff/{spec}?path=src/auth/session.rs&topic=true"
        ))
        .await;
    assert_eq!(ok.status(), 200);
    let text = ok.text().await.unwrap();
    assert!(text.starts_with("diff --git a/src/auth/session.rs"));
    assert!(text.contains("@@ -5,6 +5,8 @@"));
    let huge = t
        .get(&format!(
            "/repositories/prr-sandbox/api/diff/{spec}?path={HUGE_FILE}"
        ))
        .await;
    assert_eq!(huge.status(), 555);
    // Whole diff of api#1 includes the huge file, so it times out too.
    assert_eq!(
        t.get(&format!("/repositories/prr-sandbox/api/diff/{spec}"))
            .await
            .status(),
        555
    );
    // Whole diff of api#3 is made of generated patches.
    let all = t
        .get("/repositories/prr-sandbox/api/diff/c3d4e5f60718..0f1e2d3c4b5a")
        .await;
    assert_eq!(all.status(), 200);
    assert!(all.text().await.unwrap().contains("src/handlers/h000.rs"));
    assert_eq!(
        t.get(&format!(
            "/repositories/prr-sandbox/api/diff/{spec}?path=nope.rs"
        ))
        .await
        .status(),
        404
    );
    // PR-level `/diff` redirects with the query kept.
    let r = t.get(&format!("{PR1}/diff?path=README.md")).await;
    assert_eq!(r.status(), 302);
    assert!(
        r.headers()["location"]
            .to_str()
            .unwrap()
            .ends_with("&path=README.md")
    );
}

#[tokio::test]
async fn comment_writes_resolve_and_log() {
    let t = T::new().await;
    // Line comment (right), left, range, file, reply to a PR-level comment.
    let base = format!("{PR1}/comments");
    let line = t
        .post(
            &base,
            json!({"content": {"raw": "line"}, "inline": {"path": "src/auth/refresh.rs", "to": 5}}),
        )
        .await;
    assert_eq!(line.status(), 201);
    let line: Value = line.json().await.unwrap();
    assert_eq!(line["id"], 11);
    assert_eq!(line["user"]["nickname"], VIEWER_NICKNAME);
    let file = t
        .post(
            &base,
            json!({"content": {"raw": "file"}, "inline": {"path": "README.md"}}),
        )
        .await;
    assert_eq!(file.status(), 201);
    let reply = t
        .post(
            &base,
            json!({"content": {"raw": "re"}, "parent": {"id": 1}}),
        )
        .await;
    assert_eq!(reply.status(), 201);
    let reply: Value = reply.json().await.unwrap();
    assert_eq!(reply["parent"]["id"], 1);
    let bad = t
        .post(
            &base,
            json!({"content": {"raw": "re"}, "parent": {"id": 999}}),
        )
        .await;
    assert_eq!(bad.status(), 400);
    // Edit and delete.
    let edit = t
        .send(
            VALID_TOKEN,
            Method::PUT,
            &format!("{base}/11"),
            Some(json!({"content": {"raw": "edited"}})),
        )
        .await;
    assert_eq!(edit.status(), 200);
    assert_eq!(
        t.call(Method::DELETE, &format!("{base}/12")).await.status(),
        204
    );
    let all = t.fake.comments("api", 1);
    assert_eq!(comment(&all, 11)["content"]["raw"], "edited");
    assert_eq!(comment(&all, 12)["deleted"], true);
    // Resolve thread 3, again (409), unresolve.
    let res = t.post(&format!("{base}/3/resolve"), json!({})).await;
    assert_eq!(res.status(), 200);
    assert_eq!(
        t.post(&format!("{base}/3/resolve"), json!({}))
            .await
            .status(),
        409
    );
    assert_eq!(
        t.post(&format!("{base}/4/resolve"), json!({}))
            .await
            .status(),
        400,
        "replies cannot"
    );
    assert!(
        comment(&t.fake.comments("api", 1), 3)["resolution"]["user"]["nickname"] == VIEWER_NICKNAME
    );
    assert_eq!(
        t.call(Method::DELETE, &format!("{base}/3/resolve"))
            .await
            .status(),
        204
    );
    assert!(
        comment(&t.fake.comments("api", 1), 3)
            .get("resolution")
            .is_none()
    );
    // The log holds the successful writes in order.
    let log = t.fake.writes();
    assert_eq!(log.len(), 7);
    assert_eq!(log[0].method, "POST");
    assert!(log[0].path.ends_with("/pullrequests/1/comments"));
    assert_eq!(log[0].body["inline"]["to"], 5);
    assert_eq!(
        t.fake.write_attempts(),
        10,
        "refused writes count as attempts"
    );
}

#[tokio::test]
async fn file_comment_refusal_switch() {
    let t = T::new().await;
    t.fake.allow_file_comments(false);
    let base = format!("{PR1}/comments");
    let refused = t
        .post(
            &base,
            json!({"content": {"raw": "f"}, "inline": {"path": "README.md"}}),
        )
        .await;
    assert_eq!(refused.status(), 400);
    let line = t
        .post(
            &base,
            json!({"content": {"raw": "(file) f"}, "inline": {"path": "README.md", "to": 1}}),
        )
        .await;
    assert_eq!(line.status(), 201);
}

#[tokio::test]
async fn approve_request_changes_withdraw_decline() {
    let t = T::new().await;
    let mine = |t: &T| {
        let pr = t.fake.pr("api", 1).unwrap();
        pr["participants"][0].clone()
    };
    assert_eq!(
        t.post(&format!("{PR1}/approve"), json!({})).await.status(),
        200
    );
    assert_eq!(mine(&t)["state"], "approved");
    assert_eq!(mine(&t)["approved"], true);
    assert_eq!(
        t.post(&format!("{PR1}/request-changes"), json!({}))
            .await
            .status(),
        200
    );
    assert_eq!(mine(&t)["state"], "changes_requested");
    assert_eq!(mine(&t)["approved"], false);
    assert_eq!(
        t.call(Method::DELETE, &format!("{PR1}/request-changes"))
            .await
            .status(),
        204
    );
    assert!(mine(&t)["state"].is_null());
    // A viewer who is no participant yet gets a row.
    let web = "/repositories/prr-sandbox/api/pullrequests/2";
    assert_eq!(
        t.post(&format!("{web}/approve"), json!({})).await.status(),
        200
    );
    assert_eq!(
        t.fake.pr("api", 2).unwrap()["participants"][0]["role"],
        "PARTICIPANT"
    );
    // Decline once, then it is closed.
    let d = t.post(&format!("{web}/decline"), json!({})).await;
    assert_eq!(d.status(), 200);
    assert_eq!(d.json::<Value>().await.unwrap()["state"], "DECLINED");
    assert_eq!(
        t.post(&format!("{web}/decline"), json!({})).await.status(),
        400
    );
}

#[tokio::test]
async fn task_writes() {
    let t = T::new().await;
    let base = format!("{PR1}/tasks");
    let created = t
        .post(
            &base,
            json!({"content": {"raw": "tied"}, "comment": {"id": 5}}),
        )
        .await;
    assert_eq!(created.status(), 201);
    let created: Value = created.json().await.unwrap();
    assert_eq!(created["id"], 3);
    assert_eq!(created["comment"]["id"], 5);
    assert_eq!(
        t.post(
            &base,
            json!({"content": {"raw": "x"}, "comment": {"id": 99}})
        )
        .await
        .status(),
        400
    );
    let url = format!("{base}/3");
    let put = |body: Value| t.send(VALID_TOKEN, Method::PUT, &url, Some(body));
    assert_eq!(put(json!({"state": "RESOLVED"})).await.status(), 200);
    assert_eq!(t.fake.tasks("api", 1)[2]["state"], "RESOLVED");
    assert_eq!(put(json!({"state": "UNRESOLVED"})).await.status(), 200);
    assert!(t.fake.tasks("api", 1)[2]["resolved_by"].is_null());
    assert_eq!(
        put(json!({"content": {"raw": "new text"}})).await.status(),
        200
    );
    assert_eq!(t.fake.tasks("api", 1)[2]["content"]["raw"], "new text");
    assert_eq!(put(json!({"state": "WHAT"})).await.status(), 400);
    assert_eq!(
        t.call(Method::DELETE, &format!("{base}/3")).await.status(),
        204
    );
    assert_eq!(t.fake.tasks("api", 1).len(), 2);
    assert_eq!(
        t.call(Method::DELETE, &format!("{base}/3")).await.status(),
        404
    );
    assert_eq!(t.get_json(PR1).await["task_count"], 2);
}

#[tokio::test]
async fn fail_nth_write_switch() {
    let t = T::new().await;
    t.fake.fail_nth_write(Some(2));
    let base = format!("{PR1}/comments");
    let body = || json!({"content": {"raw": "c"}});
    assert_eq!(t.post(&base, body()).await.status(), 201);
    assert_eq!(t.post(&base, body()).await.status(), 500);
    assert_eq!(t.post(&base, body()).await.status(), 201, "one shot");
    assert_eq!(t.fake.write_attempts(), 3);
    assert_eq!(t.fake.writes().len(), 2);
    assert_eq!(t.fake.comments("api", 1).len(), 12);
    // Reads never count.
    t.fake.fail_nth_write(Some(1));
    assert_eq!(t.get(PR1).await.status(), 200);
    assert_eq!(t.post(&base, body()).await.status(), 500);
    t.fake.reset();
    assert_eq!(t.fake.writes().len(), 0);
    assert_eq!(t.fake.comments("api", 1).len(), 10);
}

#[tokio::test]
async fn lose_response_applies_the_write_and_answers_504() {
    let t = T::new().await;
    t.fake.lose_response_of_nth_write(Some(1));
    let base = format!("{PR1}/comments");
    let body = || json!({"content": {"raw": "c"}});
    assert_eq!(t.post(&base, body()).await.status(), 504);
    assert_eq!(t.fake.writes().len(), 1, "the write was applied");
    assert_eq!(t.fake.comments("api", 1).len(), 11);
    assert_eq!(t.post(&base, body()).await.status(), 201, "one shot");
}

#[tokio::test]
async fn rate_limit_and_near_limit() {
    let t = T::new().await;
    t.fake.near_limit(true);
    let r = t.get("/user").await;
    assert_eq!(r.headers()["x-ratelimit-nearlimit"], "true");
    assert_eq!(r.headers()["x-ratelimit-limit"], "1000");
    t.fake.near_limit(false);
    t.fake.rate_limit(Some(120));
    let r = t.get("/user").await;
    assert_eq!(r.status(), 429);
    assert_eq!(r.headers()["retry-after"], "120");
    assert_eq!(
        r.text().await.unwrap(),
        "Rate limit for this resource has been exceeded"
    );
    t.fake.rate_limit(None);
    let r = t.get("/user").await;
    assert_eq!(r.status(), 429);
    assert!(r.headers().get("retry-after").is_none());
    t.fake.clear_rate_limit();
    assert_eq!(t.get("/user").await.status(), 200);
}

#[tokio::test]
async fn merge_async_task_status() {
    let t = T::new().await;
    let bad = t
        .post(
            &format!("{PR1}/merge?async=true"),
            json!({"merge_strategy": "rebase"}),
        )
        .await;
    assert_eq!(bad.status(), 400);
    let r = t
        .post(
            &format!("{PR1}/merge?async=true"),
            json!({"merge_strategy": "squash", "close_source_branch": true, "message": "m"}),
        )
        .await;
    assert_eq!(r.status(), 202);
    let loc = r.headers()["location"].to_str().unwrap().to_owned();
    assert!(
        loc.ends_with("/pullrequests/1/merge/task-status/1"),
        "{loc}"
    );
    let poll = || async {
        let r = t
            .http
            .get(&loc)
            .header("authorization", auth_header(VALID_TOKEN))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        r.json::<Value>().await.unwrap()
    };
    assert_eq!(poll().await["task_status"], "PENDING");
    assert_eq!(t.fake.pr("api", 1).unwrap()["state"], "OPEN");
    let done = poll().await;
    assert_eq!(done["task_status"], "SUCCESS");
    assert_eq!(done["merge_result"]["state"], "MERGED");
    assert_eq!(t.fake.pr("api", 1).unwrap()["state"], "MERGED");
    // Merged PRs refuse a second merge; the poll is not a write.
    assert_eq!(
        t.post(&format!("{PR1}/merge"), json!({})).await.status(),
        400
    );
    assert_eq!(t.fake.writes().len(), 1);
    // Sync merge on another PR, and zero pending polls.
    t.fake.merge_pending_polls(0);
    let r = t
        .post(
            "/repositories/prr-sandbox/web/pullrequests/1/merge?async=true",
            json!({}),
        )
        .await;
    let loc = r.headers()["location"].to_str().unwrap().to_owned();
    let r = t
        .http
        .get(&loc)
        .header("authorization", auth_header(VALID_TOKEN))
        .send()
        .await
        .unwrap();
    assert_eq!(r.json::<Value>().await.unwrap()["task_status"], "SUCCESS");
    let r = t
        .post(
            "/repositories/prr-sandbox/api/pullrequests/2/merge",
            json!({}),
        )
        .await;
    assert_eq!(r.json::<Value>().await.unwrap()["state"], "MERGED");
}

#[tokio::test]
async fn start_on_fixed_port() {
    let free = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let fake = FakeBitbucket::start_on(free).await.unwrap();
    assert_eq!(fake.base_url(), format!("http://127.0.0.1:{free}/2.0"));
    let http = Client::builder().redirect(Policy::none()).build().unwrap();
    let r = http
        .get(format!("{}{PR1}/diffstat", fake.base_url()))
        .header("authorization", auth_header(VALID_TOKEN))
        .send()
        .await
        .unwrap();
    // The redirect points at the forwarder port, taken from the Host header.
    let loc = r.headers()["location"].to_str().unwrap().to_owned();
    assert!(
        loc.starts_with(&format!("http://127.0.0.1:{free}/2.0/repositories/")),
        "{loc}"
    );
}
