//! The one catch-all route of the fake Bitbucket: auth, 429 mode, write gate, then the routes.

use std::sync::Mutex;

use httpmock::{HttpMockRequest, HttpMockResponse};
use serde_json::{Value, json};

use super::state::{
    DEFAULT_COMMIT_DATE, MergeTask, NOW, PrData, State, WriteRecord, expand_hash, patch_fixture,
    repo_known, since_view_diffstat, synthetic_patch, users, viewer, viewer_ref,
};
use super::{HUGE_FILE, READ_ONLY_TOKEN, VALID_TOKEN, VIEWER_ACCOUNT_ID, WORKSPACE, auth_header};

type Resp = HttpMockResponse;

pub(crate) fn handle(shared: &Mutex<State>, req: &HttpMockRequest) -> Resp {
    let mut st = shared.lock().unwrap_or_else(|e| e.into_inner());
    route(&mut st, req)
}

struct Q(Vec<(String, String)>);

impl Q {
    fn get(&self, k: &str) -> Option<&str> {
        self.0.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }
    fn all(&self, k: &str) -> Vec<&str> {
        self.0
            .iter()
            .filter(|(n, _)| n == k)
            .map(|(_, v)| v.as_str())
            .collect()
    }
}

struct Ctx {
    /// `http://host:port` as the client reached us.
    origin: String,
    /// `/2.0` when the request carried it.
    prefix: &'static str,
    /// Path without the prefix.
    path: String,
    raw_query: Option<String>,
    query: Q,
    near: bool,
}

fn out(c: &Ctx, status: u16, ct: &str, extra: &[(&str, String)], body: String) -> Resp {
    let mut b = HttpMockResponse::builder()
        .status(status)
        .header("x-ratelimit-limit", "1000")
        .header("x-ratelimit-resource", "repositories");
    if c.near {
        b = b.header("x-ratelimit-nearlimit", "true");
    }
    if !ct.is_empty() {
        b = b.header("content-type", ct);
    }
    for (k, v) in extra {
        b = b.header(*k, v.clone());
    }
    b.body(body).build()
}

fn json_out(c: &Ctx, status: u16, v: &Value) -> Resp {
    out(c, status, "application/json", &[], v.to_string())
}

fn text_out(c: &Ctx, status: u16, body: &str) -> Resp {
    out(c, status, "text/plain; charset=utf-8", &[], body.to_owned())
}

fn empty(c: &Ctx, status: u16) -> Resp {
    out(c, status, "", &[], String::new())
}

fn err(c: &Ctx, status: u16, msg: &str) -> Resp {
    json_out(
        c,
        status,
        &json!({ "type": "error", "error": { "message": msg } }),
    )
}

fn not_found(c: &Ctx, what: &str) -> Resp {
    err(c, 404, &format!("{what} not found"))
}

enum Who {
    Nobody,
    Full,
    ReadOnly,
}

fn who(req: &HttpMockRequest) -> Who {
    let header = req
        .headers_vec()
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("authorization"))
        .map(|(_, v)| v.as_str());
    match header {
        Some(h) if h == auth_header(VALID_TOKEN) => Who::Full,
        Some(h) if h == auth_header(READ_ONLY_TOKEN) => Who::ReadOnly,
        // INVALID_TOKEN, no header and every other value.
        _ => Who::Nobody,
    }
}

fn pct_encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Some(v) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            o.push(v);
            i += 3;
        } else {
            o.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&o).into_owned()
}

fn route(st: &mut State, req: &HttpMockRequest) -> Resp {
    let uri = req.uri();
    let raw_path = uri.path().to_owned();
    let prefix = if raw_path == "/2.0" || raw_path.starts_with("/2.0/") {
        "/2.0"
    } else {
        ""
    };
    let host = req
        .headers_vec()
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("host"))
        .map_or("127.0.0.1", |(_, v)| v.as_str())
        .to_owned();
    let c = Ctx {
        origin: format!("http://{host}"),
        prefix,
        path: raw_path[prefix.len()..].to_owned(),
        raw_query: uri.query().map(str::to_owned),
        query: Q(req.query_params()),
        near: st.near_limit,
    };

    // Control endpoint for out-of-process runs (e2e): `POST /__control/fail-nth-write` with
    // `{"n": 2}` (or `{"n": null}`), the same as `FakeBitbucket::fail_nth_write`. No auth.
    if c.path == "/__control/fail-nth-write" && req.method_str().eq_ignore_ascii_case("POST") {
        let v: Value = serde_json::from_str(&req.body_string()).unwrap_or(Value::Null);
        st.fail_in = v["n"].as_u64().map(|n| n as u32);
        return empty(&c, 204);
    }

    if let Some(retry) = st.rate_limit {
        let extra: Vec<(&str, String)> = retry
            .map(|s| vec![("retry-after", s.to_string())])
            .unwrap_or_default();
        return out(
            &c,
            429,
            "text/plain",
            &extra,
            "Rate limit for this resource has been exceeded".to_owned(),
        );
    }

    let who = who(req);
    if matches!(who, Who::Nobody) {
        return err(&c, 401, "Invalid credentials");
    }
    let method = req.method_str().to_ascii_uppercase();
    let is_write = method != "GET";
    if is_write {
        if matches!(who, Who::ReadOnly) {
            return json_out(
                &c,
                403,
                &json!({ "type": "error", "error": {
                    "message": "Your credentials lack one or more required privilege scopes.",
                    "detail": { "required": ["write:pullrequest:bitbucket"] }
                } }),
            );
        }
        st.attempts += 1;
        if let Some(k) = st.fail_in {
            if k <= 1 {
                st.fail_in = None;
                return err(&c, 500, "Injected write failure");
            }
            st.fail_in = Some(k - 1);
        }
    }

    let body: Value = serde_json::from_str(&req.body_string()).unwrap_or(Value::Null);
    let path = c.path.clone();
    let segs: Vec<&str> = path.trim_matches('/').split('/').collect();
    let mut resp = dispatch(st, &c, &method, &segs, &body);

    let applied = is_write && resp.status.is_some_and(|s| s < 400);
    // The write is applied and logged below; only the answer is replaced.
    let mut lose = false;
    if applied && let Some(k) = st.lose_in {
        if k <= 1 {
            st.lose_in = None;
            lose = true;
        } else {
            st.lose_in = Some(k - 1);
        }
    }
    if applied {
        st.writes.push(WriteRecord {
            method,
            path: match &c.raw_query {
                Some(q) => format!("{}?{q}", c.path),
                None => c.path.clone(),
            },
            body,
        });
    }
    if lose {
        resp = err(&c, 504, "Gateway Timeout");
    }
    resp
}

/// The text of `name ~ "<text>"` with `\"` and `\\` unescaped; the whole value when the
/// shape is another one.
fn bbql_name_needle(q: &str) -> String {
    let Some(inner) = q
        .trim()
        .strip_prefix("name ~ \"")
        .and_then(|r| r.strip_suffix('"'))
    else {
        return q.to_owned();
    };
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            out.extend(chars.next());
        } else {
            out.push(ch);
        }
    }
    out
}

fn dispatch(st: &mut State, c: &Ctx, m: &str, segs: &[&str], body: &Value) -> Resp {
    match (m, segs) {
        ("GET", ["user"]) => json_out(c, 200, &viewer()),
        ("GET", ["user", "workspaces"]) => paged(c, st.workspace_rows(), 10, 100),
        ("GET", ["repositories", ws]) => {
            st.repo_list_calls
                .push(((*ws).to_owned(), c.raw_query.clone().unwrap_or_default()));
            if let Some((_, status, left)) = st
                .failing_workspaces
                .iter_mut()
                .find(|(f, _, left)| f == ws && *left != Some(0))
            {
                if let Some(n) = left {
                    *n -= 1;
                }
                return err(c, *status, "Injected workspace failure");
            }
            let Some(mut list) = st.workspace_repos(ws) else {
                return not_found(c, "Workspace");
            };
            // `q=name ~ "x"`: case-insensitive substring of the name.
            if let Some(q) = c.query.get("q") {
                let needle = bbql_name_needle(q).to_lowercase();
                list.retain(|r| {
                    r["name"]
                        .as_str()
                        .is_some_and(|n| n.to_lowercase().contains(&needle))
                });
            }
            paged(c, list, 10, 100)
        }
        ("GET", ["workspaces", ws, "pullrequests", user]) => {
            let user = pct_decode(user);
            st.author_calls.push(user.clone());
            st.author_call_workspaces.push((*ws).to_owned());
            if let Some(status) = st.author_fails.get(&user) {
                return err(c, *status, "Injected author failure");
            }
            if let Some(retry) = st.author_rate_limits.get(&user) {
                let extra: Vec<(&str, String)> = retry
                    .map(|s| vec![("retry-after", s.to_string())])
                    .unwrap_or_default();
                return out(
                    c,
                    429,
                    "text/plain",
                    &extra,
                    "Rate limit for this resource has been exceeded".to_owned(),
                );
            }
            // Like the real API (spike M6b): an unknown person is a 404, not an empty list.
            if !users()
                .iter()
                .any(|u| u["uuid"] == user.as_str() || u["account_id"] == user.as_str())
            {
                return err(c, 404, &format!("No user with username \"{user}\""));
            }
            if *ws != WORKSPACE {
                // Another workspace: only its call is recorded; it has no PRs here.
                return paged(c, Vec::new(), 10, 50);
            }
            list_prs(st, c, None, Some(user))
        }
        ("GET", ["users", id]) => {
            let id = pct_decode(id);
            match users()
                .into_iter()
                .find(|u| u["uuid"] == id.as_str() || u["account_id"] == id.as_str())
            {
                Some(u) => json_out(c, 200, &u),
                None => not_found(c, "User"),
            }
        }
        ("GET", ["workspaces", ws, "members"]) if *ws == WORKSPACE => {
            st.members_calls += 1;
            let members: Vec<Value> = users().into_iter().map(|u| json!({ "user": u })).collect();
            paged(c, members, 10, 100)
        }
        (_, ["repositories", ws, repo, rest @ ..]) if *ws == WORKSPACE && repo_known(repo) => {
            repo_route(st, c, m, repo, rest, body)
        }
        _ => not_found(c, "Resource"),
    }
}

fn repo_route(st: &mut State, c: &Ctx, m: &str, repo: &str, rest: &[&str], body: &Value) -> Resp {
    let pr_id = |s: &str| s.parse::<u64>().ok();
    match (m, rest) {
        ("GET", ["pullrequests"]) => list_prs(st, c, Some(repo), None),
        ("GET", ["diffstat", spec]) => spec_diffstat(st, c, repo, spec),
        ("GET", ["diff", spec]) => spec_diff(st, c, repo, spec),
        ("GET", ["commit", hash]) => json_out(
            c,
            200,
            &json!({ "type": "commit", "hash": expand_hash(hash), "date": DEFAULT_COMMIT_DATE }),
        ),
        ("GET", ["src", commit, file @ ..]) => {
            text_out(c, 200, &format!("// {} at {commit}\n", file.join("/")))
        }
        (_, ["pullrequests", id, tail @ ..]) => {
            let Some(id) = pr_id(id) else {
                return not_found(c, "Pull request");
            };
            if !st.prs.contains_key(&(repo.to_owned(), id)) {
                return not_found(c, "Pull request");
            }
            pr_route(st, c, m, repo, id, tail, body)
        }
        _ => not_found(c, "Resource"),
    }
}

fn pr_route(
    st: &mut State,
    c: &Ctx,
    m: &str,
    repo: &str,
    id: u64,
    tail: &[&str],
    body: &Value,
) -> Resp {
    let key = (repo.to_owned(), id);
    let merge_polls = st.merge_polls;
    let file_comments = st.file_comments;
    match (m, tail) {
        ("GET", []) => json_out(c, 200, &st.prs[&key].view()),
        ("GET", [kind @ ("diffstat" | "diff")]) => {
            let d = &st.prs[&key];
            let src = d.pr["source"]["commit"]["hash"].as_str().unwrap_or("");
            let dst = d.pr["destination"]["commit"]["hash"].as_str().unwrap_or("");
            let mut loc = format!(
                "{}{}/repositories/{WORKSPACE}/{repo}/{kind}/{src}%0D{dst}?from_pullrequest_id={id}&topic=true",
                c.origin, c.prefix
            );
            if let Some(q) = &c.raw_query {
                loc.push('&');
                loc.push_str(q);
            }
            out(c, 302, "", &[("location", loc)], String::new())
        }
        ("GET", ["comments"]) => paged(c, st.prs[&key].comments.clone(), 10, 100),
        ("POST", ["comments"]) => {
            let d = st.prs.get_mut(&key).expect("checked");
            post_comment(d, c, id, body, file_comments)
        }
        ("PUT", ["comments", cid]) => {
            let d = st.prs.get_mut(&key).expect("checked");
            let Some(raw) = body["content"]["raw"].as_str().filter(|s| !s.is_empty()) else {
                return err(c, 400, "content.raw is required");
            };
            let Some(cm) = find_mut(&mut d.comments, cid) else {
                return not_found(c, "Comment");
            };
            cm["content"]["raw"] = json!(raw);
            cm["content"]["html"] = json!(format!("<p>{raw}</p>"));
            cm["updated_on"] = json!(NOW);
            json_out(c, 200, cm)
        }
        ("DELETE", ["comments", cid]) => {
            let d = st.prs.get_mut(&key).expect("checked");
            let Some(cm) = find_mut(&mut d.comments, cid) else {
                return not_found(c, "Comment");
            };
            cm["deleted"] = json!(true);
            cm["content"]["raw"] = json!("");
            cm["content"]["html"] = json!("");
            cm["updated_on"] = json!(NOW);
            empty(c, 204)
        }
        ("POST", ["comments", cid, "resolve"]) => {
            let d = st.prs.get_mut(&key).expect("checked");
            let Some(cm) = find_mut(&mut d.comments, cid) else {
                return not_found(c, "Comment");
            };
            if cm.get("parent").is_some_and(|p| !p.is_null()) {
                return err(c, 400, "Only top-level comments can be resolved");
            }
            if cm.get("resolution").is_some_and(|r| !r.is_null()) {
                return err(c, 409, "Comment is already resolved");
            }
            let resolution = json!({
                "type": "comment_resolution", "user": viewer_ref(), "created_on": NOW
            });
            cm["resolution"] = resolution.clone();
            json_out(c, 200, &resolution)
        }
        ("DELETE", ["comments", cid, "resolve"]) => {
            let d = st.prs.get_mut(&key).expect("checked");
            let Some(cm) = find_mut(&mut d.comments, cid) else {
                return not_found(c, "Comment");
            };
            if cm.get("resolution").is_none_or(Value::is_null) {
                return err(c, 409, "Comment is not resolved");
            }
            if let Some(o) = cm.as_object_mut() {
                o.remove("resolution");
            }
            empty(c, 204)
        }
        ("GET", ["tasks"]) => paged(c, st.prs[&key].tasks.clone(), 10, 100),
        ("GET", ["tasks", tid]) => match st.prs[&key].tasks.iter().find(|t| id_is(t, tid)) {
            Some(t) => json_out(c, 200, t),
            None => not_found(c, "Task"),
        },
        ("POST", ["tasks"]) => {
            let d = st.prs.get_mut(&key).expect("checked");
            let Some(raw) = body["content"]["raw"].as_str().filter(|s| !s.is_empty()) else {
                return err(c, 400, "content.raw is required");
            };
            let comment = match body["comment"]["id"].as_u64() {
                Some(cid) if d.comments.iter().any(|x| x["id"] == cid) => {
                    Some(json!({ "id": cid, "links": { "self": { "href": format!(
                        "https://api.bitbucket.org/2.0/repositories/{WORKSPACE}/{repo}/pullrequests/{id}/comments/{cid}"
                    ) } } }))
                }
                Some(_) => return err(c, 400, "Comment does not exist"),
                None => None,
            };
            let tid = d.next_task_id();
            let mut t = json!({
                "type": "pullrequest_task", "id": tid, "state": "UNRESOLVED", "pending": false,
                "content": { "type": "rendered", "raw": raw, "markup": "markdown", "html": format!("<p>{raw}</p>") },
                "creator": viewer_ref(), "created_on": NOW, "updated_on": NOW,
                "resolved_on": null, "resolved_by": null,
                "links": { "self": { "href": format!(
                    "https://api.bitbucket.org/2.0/repositories/{WORKSPACE}/{repo}/pullrequests/{id}/tasks/{tid}"
                ) } },
            });
            if let Some(cm) = comment {
                t["comment"] = cm;
            }
            d.tasks.push(t.clone());
            json_out(c, 201, &t)
        }
        ("PUT", ["tasks", tid]) => {
            let d = st.prs.get_mut(&key).expect("checked");
            let Some(t) = find_mut(&mut d.tasks, tid) else {
                return not_found(c, "Task");
            };
            if let Some(s) = body["state"].as_str() {
                match s {
                    "RESOLVED" => {
                        t["state"] = json!("RESOLVED");
                        t["resolved_on"] = json!(NOW);
                        t["resolved_by"] = viewer_ref();
                    }
                    "UNRESOLVED" => {
                        t["state"] = json!("UNRESOLVED");
                        t["resolved_on"] = Value::Null;
                        t["resolved_by"] = Value::Null;
                    }
                    _ => return err(c, 400, "Invalid task state"),
                }
            }
            if let Some(raw) = body["content"]["raw"].as_str() {
                t["content"]["raw"] = json!(raw);
                t["content"]["html"] = json!(format!("<p>{raw}</p>"));
            }
            t["updated_on"] = json!(NOW);
            json_out(c, 200, t)
        }
        ("DELETE", ["tasks", tid]) => {
            let d = st.prs.get_mut(&key).expect("checked");
            let before = d.tasks.len();
            d.tasks.retain(|t| !id_is(t, tid));
            if d.tasks.len() == before {
                return not_found(c, "Task");
            }
            empty(c, 204)
        }
        ("GET", ["statuses"]) => paged(c, st.prs[&key].statuses.clone(), 10, 100),
        ("GET", ["commits"]) => paged(c, st.prs[&key].commits.clone(), 10, 100),
        ("GET", ["activity"]) => {
            st.activity_calls += 1;
            if st.activity_fails {
                return err(c, 500, "Internal Server Error");
            }
            // Newest first, like Bitbucket (unless a test asks for the wrong order).
            let mut feed: Vec<Value> = st.prs[&key].activity.clone();
            if !st.activity_oldest_first {
                feed.reverse();
            }
            paged(c, feed, st.activity_pagelen, 100)
        }
        ("POST", ["approve"]) => {
            let p = set_my_state(
                st.prs.get_mut(&key).expect("checked"),
                true,
                Some("approved"),
            );
            json_out(c, 200, &p)
        }
        ("DELETE", ["approve"]) => {
            set_my_state(st.prs.get_mut(&key).expect("checked"), false, None);
            empty(c, 204)
        }
        ("POST", ["request-changes"]) => {
            let p = set_my_state(
                st.prs.get_mut(&key).expect("checked"),
                false,
                Some("changes_requested"),
            );
            json_out(c, 200, &p)
        }
        ("DELETE", ["request-changes"]) => {
            set_my_state(st.prs.get_mut(&key).expect("checked"), false, None);
            empty(c, 204)
        }
        ("POST", ["decline"]) => {
            let d = st.prs.get_mut(&key).expect("checked");
            if d.pr["state"] != "OPEN" {
                return err(c, 400, "Only open pull requests can be declined");
            }
            d.pr["state"] = json!("DECLINED");
            d.pr["updated_on"] = json!(NOW);
            json_out(c, 200, &d.view())
        }
        ("POST", ["merge"]) => {
            let (strategy, open) = {
                let d = &st.prs[&key];
                let strategy = body["merge_strategy"].as_str().map(str::to_owned);
                if let Some(s) = &strategy
                    && !d.pr["destination"]["branch"]["merge_strategies"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|x| x == s.as_str()))
                {
                    return err(c, 400, "merge_strategy is not allowed on this branch");
                }
                (strategy, d.pr["state"] == "OPEN")
            };
            if !open {
                return err(c, 400, "Only open pull requests can be merged");
            }
            if c.query.get("async") == Some("true") {
                let tid = st.next_merge_task.to_string();
                st.next_merge_task += 1;
                st.merge_tasks.insert(
                    tid.clone(),
                    MergeTask {
                        repo: repo.to_owned(),
                        id,
                        pending_left: merge_polls,
                        strategy,
                    },
                );
                let loc = format!(
                    "{}{}/repositories/{WORKSPACE}/{repo}/pullrequests/{id}/merge/task-status/{tid}",
                    c.origin, c.prefix
                );
                let b = json!({ "task_status": "PENDING", "links": { "self": { "href": loc } } });
                out(
                    c,
                    202,
                    "application/json",
                    &[("location", loc.clone())],
                    b.to_string(),
                )
            } else {
                let d = st.prs.get_mut(&key).expect("checked");
                do_merge(d, strategy.as_deref());
                json_out(c, 200, &d.view())
            }
        }
        ("GET", ["merge", "task-status", tid]) => {
            if let Some(status) = st.merge_poll_status {
                return err(c, status, "Injected poll failure");
            }
            let Some(task) = st.merge_tasks.get_mut(*tid) else {
                return not_found(c, "Merge task");
            };
            if task.repo != repo || task.id != id {
                return not_found(c, "Merge task");
            }
            if task.pending_left > 0 {
                task.pending_left -= 1;
                return json_out(c, 200, &json!({ "task_status": "PENDING" }));
            }
            let strategy = task.strategy.clone();
            let d = st.prs.get_mut(&key).expect("checked");
            do_merge(d, strategy.as_deref());
            json_out(
                c,
                200,
                &json!({ "task_status": "SUCCESS", "merge_result": d.view() }),
            )
        }
        _ => not_found(c, "Resource"),
    }
}

fn id_is(v: &Value, id: &str) -> bool {
    id.parse::<u64>().ok() == v["id"].as_u64()
}

fn find_mut<'a>(items: &'a mut [Value], id: &str) -> Option<&'a mut Value> {
    items.iter_mut().find(|v| id_is(v, id))
}

fn do_merge(d: &mut PrData, strategy: Option<&str>) {
    d.pr["state"] = json!("MERGED");
    d.pr["merge_commit"] = json!({ "hash": expand_hash("e5f607182930") });
    d.pr["updated_on"] = json!(NOW);
    if let Some(s) = strategy {
        d.pr["merge_strategy"] = json!(s);
    }
}

/// Set the viewer's participant row (added as `PARTICIPANT` when missing) and return it.
pub(crate) fn set_my_state(d: &mut PrData, approved: bool, state: Option<&str>) -> Value {
    let list = d.pr["participants"]
        .as_array_mut()
        .expect("participants is an array");
    let idx = match list
        .iter()
        .position(|p| p["user"]["account_id"] == VIEWER_ACCOUNT_ID)
    {
        Some(i) => i,
        None => {
            list.push(json!({
                "type": "participant", "role": "PARTICIPANT", "user": viewer_ref(),
                "approved": false, "state": null, "participated_on": null
            }));
            list.len() - 1
        }
    };
    let p = &mut list[idx];
    p["approved"] = json!(approved);
    p["state"] = state.map_or(Value::Null, |s| json!(s));
    p["participated_on"] = json!(NOW);
    match state {
        Some("approved") => d.record_activity("approval", json!({ "user": viewer_ref() })),
        Some(other) => d.record_activity(other, json!({ "user": viewer_ref() })),
        None => {}
    }
    // A new verdict moves `participated_on` to the time of its activity entry, as on Bitbucket.
    if state.is_some()
        && let Some(date) = d
            .activity
            .last()
            .and_then(|e| e.as_object()?.values().next()?.get("date").cloned())
    {
        d.pr["participants"][idx]["participated_on"] = date;
    }
    d.pr["participants"][idx].clone()
}

fn post_comment(d: &mut PrData, c: &Ctx, pr_id: u64, body: &Value, file_comments: bool) -> Resp {
    let Some(raw) = body["content"]["raw"].as_str().filter(|s| !s.is_empty()) else {
        return err(c, 400, "content.raw is required");
    };
    let mut inline = body.get("inline").filter(|v| !v.is_null()).cloned();
    if let Some(i) = &inline {
        let Some(obj) = i
            .as_object()
            .filter(|o| o.get("path").is_some_and(Value::is_string))
        else {
            return err(c, 400, "inline.path is required");
        };
        let path_only = ["from", "to", "start_from", "start_to"]
            .iter()
            .all(|k| obj.get(*k).is_none_or(Value::is_null));
        if path_only && !file_comments {
            return err(c, 400, "inline needs a line");
        }
    }
    let parent = match body["parent"]["id"].as_u64() {
        Some(pid) => {
            let Some(p) = d.comments.iter().find(|x| x["id"] == pid) else {
                return err(c, 400, "Parent comment does not exist");
            };
            if inline.is_none() {
                inline = p.get("inline").filter(|v| !v.is_null()).cloned();
            }
            Some(pid)
        }
        None => None,
    };
    let id = d.next_comment_id();
    let base = format!(
        "https://api.bitbucket.org/2.0/repositories/{WORKSPACE}/{}/pullrequests/{pr_id}/comments",
        d.pr["destination"]["repository"]["name"]
            .as_str()
            .unwrap_or("api")
    );
    // A new comment is stamped with the real time (the fixtures use `NOW`), so "made since
    // this run began" lookups behave as on Bitbucket.
    let made = jiff::Timestamp::now().to_string();
    let mut cm = json!({
        "type": "pullrequest_comment", "id": id, "deleted": false, "pending": false,
        "created_on": made, "updated_on": made,
        "content": { "type": "rendered", "raw": raw, "markup": "markdown", "html": format!("<p>{raw}</p>") },
        "user": viewer_ref(),
        "pullrequest": { "type": "pullrequest", "id": pr_id },
        "links": { "self": { "href": format!("{base}/{id}") } },
    });
    if let Some(i) = inline {
        cm["inline"] = i;
    }
    if let Some(pid) = parent {
        cm["parent"] =
            json!({ "id": pid, "links": { "self": { "href": format!("{base}/{pid}") } } });
    }
    d.comments.push(cm.clone());
    json_out(c, 201, &cm)
}

/// One page of `values`, `next` built from the request URL.
fn paged(c: &Ctx, values: Vec<Value>, default_len: usize, max_len: usize) -> Resp {
    let len = match c.query.get("pagelen") {
        None => default_len,
        Some(s) => match s.parse::<usize>() {
            Ok(n) if (1..=max_len).contains(&n) => n,
            _ => return err(c, 400, "Invalid pagelen"),
        },
    };
    paged_len(c, values, len)
}

/// One page of `values` with a fixed page size `len`.
fn paged_len(c: &Ctx, values: Vec<Value>, len: usize) -> Resp {
    let page = c
        .query
        .get("page")
        .and_then(|p| p.parse::<usize>().ok())
        .unwrap_or(1)
        .max(1);
    let total = values.len();
    let start = (page - 1) * len;
    let slice: Vec<Value> = values.into_iter().skip(start).take(len).collect();
    let mut body = json!({ "pagelen": len, "page": page, "size": total, "values": slice });
    if start + len < total {
        let mut params: Vec<String> = c
            .query
            .0
            .iter()
            .filter(|(k, _)| k != "page")
            .map(|(k, v)| format!("{}={}", pct_encode(k), pct_encode(v)))
            .collect();
        params.push(format!("page={}", page + 1));
        body["next"] = json!(format!(
            "{}{}{}?{}",
            c.origin,
            c.prefix,
            c.path,
            params.join("&")
        ));
    }
    json_out(c, 200, &body)
}

/// Value of `key="..."` in a `q` filter.
fn q_value(q: &str, key: &str) -> Option<String> {
    let i = q.find(key)?;
    let rest = q[i + key.len()..]
        .trim_start()
        .strip_prefix('=')?
        .trim_start();
    let rest = rest.strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_owned())
}

/// Cursor of `updated_on > "..."` in a `q` filter.
fn q_after(q: &str) -> Option<String> {
    let i = q.find("updated_on")?;
    let rest = q[i + "updated_on".len()..].trim_start().strip_prefix('>')?;
    let rest = rest.trim_start_matches(['=', ' ', '"']);
    let end = rest.find(['"', ' ', ')']).unwrap_or(rest.len());
    Some(rest[..end].to_owned())
}

/// PR list of one repo (`repo`) or the viewer-chosen user's PRs across the workspace (`author`).
/// `q` is matched loosely: `reviewers.account_id`, `reviewers.uuid`, `author.account_id`, and
/// `updated_on >` (to the second). `state` defaults to `OPEN`. `reviewers` and `participants` are
/// left out unless `fields` names them, as on the real list.
fn list_prs(st: &State, c: &Ctx, repo: Option<&str>, author: Option<String>) -> Resp {
    let states = c.query.all("state");
    let q = c.query.get("q").unwrap_or("");
    let fields = c.query.get("fields");
    let reviewer = q_value(q, "reviewers.account_id").or_else(|| q_value(q, "reviewers.uuid"));
    let q_author = q_value(q, "author.account_id");
    let after = q_after(q);
    let mut rows: Vec<Value> = st
        .prs
        .iter()
        .filter(|((r, _), _)| repo.is_none_or(|x| x == r))
        .map(|(_, d)| d.view())
        .filter(|pr| {
            let state = pr["state"].as_str().unwrap_or("");
            if states.is_empty() {
                state == "OPEN"
            } else {
                states.contains(&state)
            }
        })
        .filter(|pr| {
            author.as_ref().is_none_or(|a| {
                pr["author"]["account_id"] == a.as_str() || pr["author"]["uuid"] == a.as_str()
            })
        })
        .filter(|pr| {
            q_author
                .as_ref()
                .is_none_or(|a| pr["author"]["account_id"] == a.as_str())
        })
        .filter(|pr| {
            reviewer.as_ref().is_none_or(|a| {
                pr["reviewers"].as_array().is_some_and(|rs| {
                    rs.iter()
                        .any(|r| r["account_id"] == a.as_str() || r["uuid"] == a.as_str())
                })
            })
        })
        .filter(|pr| {
            after.as_ref().is_none_or(|cur| {
                let upd = pr["updated_on"].as_str().and_then(|s| s.get(..19));
                upd > cur.get(..19)
            })
        })
        .collect();
    if c.query.get("sort") == Some("-updated_on") {
        rows.sort_by(|a, b| b["updated_on"].as_str().cmp(&a["updated_on"].as_str()));
    }
    for pr in &mut rows {
        if let Some(o) = pr.as_object_mut() {
            for k in ["reviewers", "participants"] {
                if !fields.is_some_and(|f| f.contains(k)) {
                    o.remove(k);
                }
            }
        }
    }
    match (author.is_some(), st.author_page_cap) {
        (true, Some(n)) => paged_len(c, rows, n),
        _ => paged(c, rows, 10, 50),
    }
}

/// The PR whose source commit appears in `spec`, and whether its destination does too.
fn resolve(st: &State, repo: &str, spec: &str) -> Option<(u64, bool)> {
    st.prs.iter().find_map(|((r, id), d)| {
        let src = d.pr["source"]["commit"]["hash"].as_str()?;
        let dst = d.pr["destination"]["commit"]["hash"].as_str()?;
        (r == repo && spec.contains(src)).then(|| (*id, spec.contains(dst)))
    })
}

fn spec_diffstat(st: &State, c: &Ctx, repo: &str, spec: &str) -> Resp {
    let values = match resolve(st, repo, spec) {
        Some((id, true)) => st.prs[&(repo.to_owned(), id)].diffstat.clone(),
        // Two commits that are not the PR's own range: the "changed since viewed" answer.
        _ => since_view_diffstat(),
    };
    paged(c, values, 500, 500)
}

fn entry_path(e: &Value) -> Option<&str> {
    e["new"]["path"]
        .as_str()
        .or_else(|| e["old"]["path"].as_str())
}

fn patch_for(path: &str) -> String {
    patch_fixture(path).map_or_else(|| synthetic_patch(path), str::to_owned)
}

fn too_large(c: &Ctx) -> Resp {
    text_out(c, 555, "Diff generation timed out")
}

fn spec_diff(st: &State, c: &Ctx, repo: &str, spec: &str) -> Resp {
    let resolved = resolve(st, repo, spec).map(|(id, _)| &st.prs[&(repo.to_owned(), id)]);
    match c.query.get("path") {
        Some(HUGE_FILE) => too_large(c),
        Some(p) => {
            let known = patch_fixture(p).is_some()
                || resolved.is_some_and(|d| d.diffstat.iter().any(|e| entry_path(e) == Some(p)));
            if known {
                text_out(c, 200, &patch_for(p))
            } else {
                not_found(c, "Path")
            }
        }
        None => {
            let Some(d) = resolved else {
                return not_found(c, "Diff");
            };
            let paths: Vec<&str> = d.diffstat.iter().filter_map(entry_path).collect();
            if paths.contains(&HUGE_FILE) {
                return too_large(c);
            }
            let all: String = paths.iter().map(|p| patch_for(p)).collect();
            text_out(c, 200, &all)
        }
    }
}
