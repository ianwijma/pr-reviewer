//! Write side (M4 spec 7): comments, replies, resolve, edit/delete, verdicts,
//! decline, merge (async with task-status polling) and merge options. Every
//! write is a P0 call: never retried, never waits for the bucket.
//!
//! Every comment body ends with the disclosure note (decision 10). Tasks do not
//! (decision 99, see `tasks.rs`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use prr_core::disclosure;
use prr_core::model::{CheckState, DiffSide, Mergeable, PrDetail, PrRef, PrState};
use prr_forge::{
    BranchOutcome, CommentSubject, ForgeError, ForgeResult, MergeBlocker, MergeBlockerKind,
    MergeMethod, MergeOptions, MergeOutcome, MergeRequest, MergeTexts, NewComment, PostedComment,
    ReviewVerdict,
};
use serde_json::{Value, json};

use crate::client::{BitbucketClient, Priority};
use crate::review::pr_path;
use crate::wire::WirePr;

/// Prefix of a file comment that had to go on line 1 (spec 7.2).
const FILE_PREFIX: &str = "(file) ";

/// How the merge task-status is polled (spec 7: every 2 s, up to 2 min).
/// Tests inject shorter values; time passes on the client's `Clock`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergePoll {
    pub interval: Duration,
    pub timeout: Duration,
}

impl Default for MergePoll {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(2),
            timeout: Duration::from_secs(120),
        }
    }
}

impl MergePoll {
    fn max_polls(self) -> u128 {
        (self.timeout.as_millis() / self.interval.as_millis().max(1)).max(1)
    }
}

fn invalid(message: &str) -> ForgeError {
    ForgeError::Http {
        status: 422,
        message: message.to_owned(),
    }
}

/// Comment and task ids are numbers; anything else cannot name a resource.
pub(crate) fn num_id(id: &str) -> ForgeResult<u64> {
    id.parse::<u64>().map_err(|_| ForgeError::NotFound)
}

// ---- suggestion serializer (spec 7.3) ----

/// Fence language for a file path (`rs` -> `rust`); empty when unknown.
pub fn fence_lang(path: Option<&str>) -> String {
    let ext = path
        .and_then(|p| p.rsplit('/').next())
        .and_then(|f| f.rsplit_once('.'))
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "rs" => "rust",
        "py" => "python",
        "js" | "mjs" | "cjs" => "javascript",
        "ts" | "mts" | "cts" => "typescript",
        "rb" => "ruby",
        "kt" | "kts" => "kotlin",
        "yml" => "yaml",
        "sh" | "bash" => "bash",
        "md" => "markdown",
        "cs" => "csharp",
        "h" => "c",
        "hpp" | "cc" | "cxx" => "cpp",
        other => other,
    }
    .to_owned()
}

/// Bitbucket has no suggestion blocks (`caps.suggestions` false). The editor
/// writes GitHub's "```suggestion" fence; here it becomes `**Suggested change**`
/// and a plain fenced block in the language of the file. Other fenced blocks
/// are left alone.
pub fn serialize_suggestions(body: &str, lang: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut open: Option<(char, usize)> = None;
    for line in body.split('\n') {
        let t = line.trim_start();
        let first = t.chars().next();
        let run = t.chars().take_while(|c| Some(*c) == first).count();
        let fence_char = first.filter(|c| matches!(c, '`' | '~'));
        let is_fence = fence_char.is_some() && run >= 3;
        if let Some((fc, fl)) = open {
            if is_fence && fence_char == Some(fc) && run >= fl && t[run..].trim().is_empty() {
                open = None;
            }
            out.push(line.to_owned());
            continue;
        }
        if let (true, Some(fc)) = (is_fence, fence_char) {
            open = Some((fc, run));
            let info = t[run..].trim();
            if info == "suggestion" || info.starts_with("suggestion:") {
                let keep = line.len() - t.len() + run;
                out.push("**Suggested change**".to_owned());
                out.push(format!("{}{lang}", &line[..keep]));
                continue;
            }
        }
        out.push(line.to_owned());
    }
    out.join("\n")
}

// ---- comments ----

/// `{id, url}` of a created comment.
fn posted(v: &Value) -> ForgeResult<PostedComment> {
    let id = v
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| ForgeError::Decode("comment without id".into()))?;
    let url = ["/links/html/href", "/links/self/href"]
        .iter()
        .find_map(|p| v.pointer(p).and_then(Value::as_str))
        .unwrap_or_default()
        .to_owned();
    Ok(PostedComment {
        id: id.to_string(),
        url,
    })
}

async fn post_raw(
    client: &BitbucketClient,
    pr: &PrRef,
    raw: &str,
    inline: Option<Value>,
    parent: Option<u64>,
) -> ForgeResult<PostedComment> {
    let mut body = json!({ "content": { "raw": raw } });
    if let Some(i) = inline {
        body["inline"] = i;
    }
    if let Some(p) = parent {
        body["parent"] = json!({ "id": p });
    }
    let v = client
        .post_json(&format!("{}/comments", pr_path(pr)?), &body)
        .await?;
    posted(&v)
}

/// `inline` anchor of a line comment: `{path, to}` on the right side, `{path,
/// from}` on the left; a range adds `start_to` / `start_from` on the same side
/// (the M3 hunk rule: one range stays on one side).
fn line_inline(c: &NewComment) -> ForgeResult<Value> {
    let path = c
        .path
        .as_deref()
        .filter(|p| !p.is_empty())
        .ok_or_else(|| invalid("a line comment needs a path"))?;
    let line = c
        .line
        .ok_or_else(|| invalid("a line comment needs a line"))?;
    let side = c.side.unwrap_or(DiffSide::Right);
    let (key, start_key) = match side {
        DiffSide::Right => ("to", "start_to"),
        DiffSide::Left => ("from", "start_from"),
    };
    let mut inline = json!({ "path": path, key: line });
    if let Some(start) = c.start_line.filter(|s| *s != line) {
        if c.start_side.is_some_and(|s| s != side) {
            return Err(invalid("a range must stay on one side of the diff"));
        }
        if start > line {
            return Err(invalid("the range starts after it ends"));
        }
        inline[start_key] = json!(start);
    }
    Ok(inline)
}

/// Flags of the adapter that file comments use.
pub struct FileCommentFlags<'a> {
    /// `caps.fileComments`.
    pub supported: &'a AtomicBool,
    /// Path-only `inline` was refused once: go straight to the fallback.
    pub fallback: &'a AtomicBool,
}

/// The body of a draft exactly as `post_comment` rewrites it before posting
/// (suggestion fences become `**Suggested change**` plus a plain block in the
/// language of `path`), without the disclosure note. For comparing a draft with
/// what is already on the forge.
pub fn rewritten_body(body: &str, path: Option<&str>) -> String {
    serialize_suggestions(body, &fence_lang(path))
}

/// Posts a PR, line or file comment (spec 7, 7.2, 7.3).
pub async fn post_comment(
    client: &BitbucketClient,
    flags: &FileCommentFlags<'_>,
    pr: &PrRef,
    c: NewComment,
) -> ForgeResult<PostedComment> {
    let body = rewritten_body(&c.body, c.path.as_deref());
    match c.subject {
        CommentSubject::Pr => post_raw(client, pr, &disclosure::append(&body), None, None).await,
        CommentSubject::Line => {
            let inline = line_inline(&c)?;
            post_raw(client, pr, &disclosure::append(&body), Some(inline), None).await
        }
        CommentSubject::File => {
            let path = c
                .path
                .as_deref()
                .filter(|p| !p.is_empty())
                .ok_or_else(|| invalid("a file comment needs a path"))?;
            if !flags.fallback.load(Ordering::Relaxed) {
                let inline = json!({ "path": path });
                match post_raw(client, pr, &disclosure::append(&body), Some(inline), None).await {
                    Ok(p) => {
                        flags.supported.store(true, Ordering::Relaxed);
                        return Ok(p);
                    }
                    Err(ForgeError::Http { status: 400, .. }) => {
                        // Spec 7.2: refused once, so the rest of the session skips the try.
                        flags.fallback.store(true, Ordering::Relaxed);
                        flags.supported.store(false, Ordering::Relaxed);
                    }
                    Err(e) => return Err(e),
                }
            }
            let inline = json!({ "path": path, "to": 1 });
            let raw = disclosure::append(&format!("{FILE_PREFIX}{body}"));
            post_raw(client, pr, &raw, Some(inline), None).await
        }
    }
}

/// Reply to any comment: a thread root, a reply, or a PR-level comment
/// (decision 96).
pub async fn reply(
    client: &BitbucketClient,
    pr: &PrRef,
    parent_id: &str,
    body: &str,
) -> ForgeResult<PostedComment> {
    let parent = num_id(parent_id)?;
    let raw = disclosure::append(&serialize_suggestions(body, ""));
    post_raw(client, pr, &raw, None, Some(parent)).await
}

pub async fn edit_comment(
    client: &BitbucketClient,
    pr: &PrRef,
    id: &str,
    body: &str,
) -> ForgeResult<()> {
    let id = num_id(id)?;
    let raw = disclosure::append(&serialize_suggestions(body, ""));
    client
        .put_json(
            &format!("{}/comments/{id}", pr_path(pr)?),
            &json!({ "content": { "raw": raw } }),
        )
        .await
        .map(drop)
}

pub async fn delete_comment(client: &BitbucketClient, pr: &PrRef, id: &str) -> ForgeResult<()> {
    let id = num_id(id)?;
    client
        .delete_path(&format!("{}/comments/{id}", pr_path(pr)?))
        .await
        .map(drop)
}

/// Resolve or reopen a thread; the thread id is its root comment id. A thread
/// already in the wanted state (409) counts as done.
pub async fn set_thread_resolved(
    client: &BitbucketClient,
    pr: &PrRef,
    thread_id: &str,
    resolved: bool,
) -> ForgeResult<()> {
    let id = num_id(thread_id)?;
    let path = format!("{}/comments/{id}/resolve", pr_path(pr)?);
    let r = if resolved {
        client.post_json(&path, &json!({})).await
    } else {
        client.delete_path(&path).await
    };
    match r {
        Ok(_) | Err(ForgeError::Http { status: 409, .. }) => Ok(()),
        Err(e) => Err(e),
    }
}

// ---- verdict, decline ----

/// Approve / request changes, or withdraw either (spec 7).
pub async fn set_verdict(
    client: &BitbucketClient,
    pr: &PrRef,
    verdict: ReviewVerdict,
    on: bool,
) -> ForgeResult<()> {
    let leaf = match verdict {
        ReviewVerdict::Approve => "approve",
        ReviewVerdict::RequestChanges => "request-changes",
        ReviewVerdict::Comment => return Err(ForgeError::Unsupported),
    };
    let path = format!("{}/{leaf}", pr_path(pr)?);
    if on {
        client.post_json(&path, &json!({})).await.map(drop)
    } else {
        client.delete_path(&path).await.map(drop)
    }
}

/// Decline (close). Reopen has no API (`caps.reopen` false).
pub async fn set_pr_state(client: &BitbucketClient, pr: &PrRef, close: bool) -> ForgeResult<()> {
    if !close {
        return Err(ForgeError::Unsupported);
    }
    client
        .post_json(&format!("{}/decline", pr_path(pr)?), &json!({}))
        .await
        .map(drop)
}

// ---- merge ----

/// Bitbucket strategy name of a merge method. `Rebase` is GitHub's.
pub fn strategy_name(m: MergeMethod) -> ForgeResult<&'static str> {
    Ok(match m {
        MergeMethod::Merge => "merge_commit",
        MergeMethod::Squash => "squash",
        MergeMethod::FastForward => "fast_forward",
        MergeMethod::SquashFastForward => "squash_fast_forward",
        MergeMethod::RebaseFastForward => "rebase_fast_forward",
        MergeMethod::RebaseMerge => "rebase_merge",
        MergeMethod::Rebase => return Err(invalid("Bitbucket has no plain rebase strategy")),
    })
}

pub fn strategy_method(s: &str) -> Option<MergeMethod> {
    Some(match s {
        "merge_commit" => MergeMethod::Merge,
        "squash" => MergeMethod::Squash,
        "fast_forward" => MergeMethod::FastForward,
        "squash_fast_forward" => MergeMethod::SquashFastForward,
        "rebase_fast_forward" => MergeMethod::RebaseFastForward,
        "rebase_merge" => MergeMethod::RebaseMerge,
        _ => return None,
    })
}

fn failure_message(v: &Value) -> String {
    let status = v["task_status"].as_str().unwrap_or("unknown");
    let detail = ["/error/message", "/message", "/merge_result/message"]
        .iter()
        .find_map(|p| v.pointer(p).and_then(Value::as_str));
    match detail {
        Some(d) => format!("merge {}: {d}", status.to_ascii_lowercase()),
        None => format!("merge {}", status.to_ascii_lowercase()),
    }
}

/// `POST /merge?async=true`; a 202 is followed by polling its task-status
/// link every `poll.interval` until `SUCCESS`, a failure, or `poll.timeout`.
///
/// The head check (spec 7.4) belongs to the server, right before this call.
/// Bitbucket has no expected-head parameter, so a push in the few
/// milliseconds between that check and this POST still merges the new head.
/// The window is small and accepted.
pub async fn merge(
    client: &BitbucketClient,
    pr: &PrRef,
    req: &MergeRequest,
    poll: MergePoll,
) -> ForgeResult<MergeOutcome> {
    let mut body = json!({
        "type": "pullrequest_merge_parameters",
        "merge_strategy": strategy_name(req.method)?,
        "close_source_branch": req.delete_branch,
    });
    let message = [req.commit_headline.trim(), req.commit_body.trim()]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join("\n\n");
    if !message.is_empty() {
        body["message"] = json!(message);
    }
    let (first, location) = client
        .post_json_located(&format!("{}/merge?async=true", pr_path(pr)?), &body)
        .await?;
    let outcome = MergeOutcome {
        warning: None,
        branch: if req.delete_branch {
            BranchOutcome::Deleted
        } else {
            BranchOutcome::Kept
        },
    };
    // A forge that merged synchronously answers with the PR itself.
    if first["state"] == "MERGED" || first["task_status"] == "SUCCESS" {
        return Ok(outcome);
    }
    // The 202 names its task-status URL in `Location`; the body's `links.self.href`
    // is the fallback.
    let link = location
        .filter(|l| !l.is_empty())
        .or_else(|| {
            first
                .pointer("/links/self/href")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .ok_or_else(|| ForgeError::Decode("merge answer has no task-status link".into()))?;
    // Polls are part of the write: they never wait for the bucket.
    let p0 = client.with_priority(Priority::P0);
    let still_merging = || ForgeError::Http {
        status: 408,
        message: format!(
            "Bitbucket is still merging after {} s; check the pull request",
            poll.timeout.as_secs()
        ),
    };
    for _ in 0..poll.max_polls() {
        client.clock().sleep(poll.interval).await;
        // The 202 is in: the merge runs on the forge whatever the poll says. A
        // failed poll (429, 401, offline, 404) is "unknown", never "failed".
        let Ok(v) = p0.get_json(&link).await else {
            return Err(still_merging());
        };
        match v["task_status"].as_str() {
            Some("SUCCESS") => return Ok(outcome),
            Some("PENDING") | None => {}
            Some(_) => {
                return Err(ForgeError::Http {
                    status: 409,
                    message: failure_message(&v),
                });
            }
        }
    }
    Err(still_merging())
}

/// Merge options from the PR's own strategy list (`raw`) and the full detail
/// (state, draft, conflicts; failing checks and open tasks only warn).
pub fn merge_options(detail: &PrDetail, raw: &WirePr) -> MergeOptions {
    let branch = raw
        .destination
        .as_ref()
        .and_then(|d| d.branch.as_ref())
        .cloned()
        .unwrap_or_default();
    let mut allowed: Vec<MergeMethod> = branch
        .merge_strategies
        .iter()
        .filter_map(|s| strategy_method(s))
        .collect();
    if allowed.is_empty() {
        allowed.push(MergeMethod::Merge);
    }
    let default_method = branch
        .default_merge_strategy
        .as_deref()
        .and_then(strategy_method)
        .filter(|m| allowed.contains(m))
        .unwrap_or(allowed[0]);

    let mut blockers = Vec::new();
    if detail.summary.state != PrState::Open {
        blockers.push(MergeBlocker {
            kind: MergeBlockerKind::Closed,
            label: "Pull request is not open".into(),
            detail: None,
        });
    }
    if detail.summary.draft {
        blockers.push(MergeBlocker {
            kind: MergeBlockerKind::Draft,
            label: "Draft pull request".into(),
            detail: None,
        });
    }
    if detail.mergeable == Mergeable::Conflicting {
        blockers.push(MergeBlocker {
            kind: MergeBlockerKind::Conflicts,
            label: "Merge conflicts".into(),
            detail: None,
        });
    }
    let mut warnings = Vec::new();
    let failing = detail
        .checks
        .iter()
        .filter(|c| c.state == CheckState::Fail)
        .count();
    if failing > 0 {
        warnings.push(format!(
            "{failing} build status{} failing",
            if failing == 1 { " is" } else { "es are" }
        ));
    }
    if detail.task_count > 0 {
        warnings.push(format!(
            "{} open task{}",
            detail.task_count,
            if detail.task_count == 1 { "" } else { "s" }
        ));
    }

    let title = detail.summary.title.clone();
    let n = detail.summary.id.clone();
    MergeOptions {
        allowed,
        default_method,
        delete_branch_default: raw.close_source_branch.unwrap_or(false),
        can_delete_branch: true,
        headlines: MergeTexts {
            merge: format!("Merged in {} (pull request #{n})", detail.head_ref),
            squash: format!("{title} (#{n})"),
            rebase: format!("{title} (#{n})"),
        },
        bodies: MergeTexts::default(),
        head_sha: detail.head_sha.clone(),
        blockers,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestion_becomes_labelled_code_block() {
        let body = "Please change\n\n```suggestion\nlet x = 1;\n```\nthanks";
        assert_eq!(
            serialize_suggestions(body, "rust"),
            "Please change\n\n**Suggested change**\n```rust\nlet x = 1;\n```\nthanks"
        );
        assert_eq!(
            serialize_suggestions("```suggestion\nx\n```", ""),
            "**Suggested change**\n```\nx\n```"
        );
    }

    #[test]
    fn other_fences_and_nested_text_are_left_alone() {
        let body = "```js\nconst a = 1;\n```\n\n````md\n```suggestion\nx\n```\n````";
        assert_eq!(serialize_suggestions(body, "rust"), body);
        assert_eq!(serialize_suggestions("plain", "rust"), "plain");
    }

    #[test]
    fn rewritten_body_uses_the_language_of_the_path() {
        assert_eq!(
            rewritten_body("```suggestion\nx\n```", Some("src/a.rs")),
            "**Suggested change**\n```rust\nx\n```"
        );
        assert_eq!(rewritten_body("plain", None), "plain");
    }

    #[test]
    fn fence_language_from_extension() {
        assert_eq!(fence_lang(Some("src/main.rs")), "rust");
        assert_eq!(fence_lang(Some("a/b/App.TSX")), "tsx");
        assert_eq!(fence_lang(Some("Makefile")), "");
        assert_eq!(fence_lang(None), "");
    }

    #[test]
    fn inline_anchors() {
        let base = NewComment {
            subject: CommentSubject::Line,
            path: Some("a.rs".into()),
            side: Some(DiffSide::Right),
            line: Some(7),
            start_line: None,
            start_side: None,
            body: "x".into(),
        };
        assert_eq!(
            line_inline(&base).unwrap(),
            json!({"path": "a.rs", "to": 7})
        );
        let left = NewComment {
            side: Some(DiffSide::Left),
            start_line: Some(5),
            ..base.clone()
        };
        assert_eq!(
            line_inline(&left).unwrap(),
            json!({"path": "a.rs", "from": 7, "start_from": 5})
        );
        let mixed = NewComment {
            start_line: Some(5),
            start_side: Some(DiffSide::Left),
            ..base
        };
        assert!(line_inline(&mixed).is_err());
    }

    #[test]
    fn strategy_names_round_trip() {
        for m in [
            MergeMethod::Merge,
            MergeMethod::Squash,
            MergeMethod::FastForward,
            MergeMethod::SquashFastForward,
            MergeMethod::RebaseFastForward,
            MergeMethod::RebaseMerge,
        ] {
            assert_eq!(strategy_method(strategy_name(m).unwrap()), Some(m));
        }
        assert!(strategy_name(MergeMethod::Rebase).is_err());
    }

    #[test]
    fn poll_count() {
        assert_eq!(MergePoll::default().max_polls(), 60);
    }
}
