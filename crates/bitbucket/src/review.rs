//! Review screen reads: PR detail, files, per-file patch, compare, changed
//! paths, file content, head sha (M4 spec 6).

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use prr_core::model::{Caps, FileDiff, FileStatus, Forge, Mergeable, PrDetail, PrRef, ViewedState};
use prr_core::noise::is_test_path;
use prr_forge::{FileContent, ForgeError, ForgeResult};
use serde_json::Value;

use crate::client::{BitbucketClient, pagelen};
use crate::mapping::{
    Extras, MERGE_CONFLICT, base_hash, build_threads, ci_state, count_lines, diffstat_paths,
    head_hash, map_check, map_commit, map_diffstat, map_reviewers, map_summary, mark_outdated,
    patch_hunks, review_decision, same_sha,
};
use crate::tasks::{map_tasks, open_count};
use crate::wire::{
    Page, WireActivity, WireComment, WireCommit, WireDiffstat, WirePr, WireStatus, WireTask,
};

const MAX_FILE_BYTES: usize = 1_048_576;
const FULL_HASH_LEN: usize = 40;

/// The token's user, as far as mapping needs it.
#[derive(Debug, Clone)]
pub struct ViewerInfo {
    pub login: String,
    pub account_id: Option<String>,
}

/// Per-adapter caches: short to full commit hashes and changed paths per sha pair.
#[derive(Debug, Default)]
pub struct Caches {
    hashes: Mutex<HashMap<String, String>>,
    paths: Mutex<HashMap<(String, String, String), Vec<String>>>,
}

fn plain(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Percent-encodes everything but unreserved characters.
pub fn pct(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn pct_path(s: &str) -> String {
    s.split('/').map(pct).collect::<Vec<_>>().join("/")
}

fn check_forge(pr: &PrRef) -> ForgeResult<()> {
    if pr.forge == Forge::Bitbucket && plain(&pr.owner) && plain(&pr.repo) {
        Ok(())
    } else {
        Err(ForgeError::NotFound)
    }
}

/// `/repositories/{ws}/{repo}`.
pub fn repo_path(pr: &PrRef) -> ForgeResult<String> {
    check_forge(pr)?;
    Ok(format!("/repositories/{}/{}", pr.owner, pr.repo))
}

/// `/repositories/{ws}/{repo}/pullrequests/{id}`.
pub fn pr_path(pr: &PrRef) -> ForgeResult<String> {
    Ok(format!("{}/pullrequests/{}", repo_path(pr)?, pr.number))
}

fn decode<T: serde::de::DeserializeOwned>(v: Value) -> ForgeResult<T> {
    serde_json::from_value(v).map_err(|e| ForgeError::Decode(e.to_string()))
}

/// Full hash of a commit. Short hashes are expanded with one call, cached.
pub async fn expand_hash(
    client: &BitbucketClient,
    caches: &Caches,
    pr: &PrRef,
    short: &str,
) -> ForgeResult<String> {
    if short.len() >= FULL_HASH_LEN || short.is_empty() {
        return Ok(short.to_owned());
    }
    let key = format!("{}/{}/{short}", pr.owner, pr.repo);
    if let Some(full) = caches.hashes.lock().unwrap().get(&key) {
        return Ok(full.clone());
    }
    let url = format!("{}/commit/{}?fields=hash", repo_path(pr)?, pct(short));
    let full = match client.get_json(&url).await {
        Ok(v) => decode::<WireCommit>(v)?
            .hash
            .unwrap_or_else(|| short.to_owned()),
        Err(ForgeError::NotFound) => short.to_owned(),
        Err(e) => return Err(e),
    };
    caches.hashes.lock().unwrap().insert(key, full.clone());
    Ok(full)
}

/// Current head (full hash) of the PR: one cheap call, plus one for a short hash.
pub async fn head_sha(
    client: &BitbucketClient,
    caches: &Caches,
    pr: &PrRef,
) -> ForgeResult<String> {
    let v = client
        .get_json(&format!("{}?fields=source.commit.hash", pr_path(pr)?))
        .await?;
    let wire: WirePr = decode(v)?;
    expand_hash(client, caches, pr, &head_hash(&wire)).await
}

async fn diffstat_range(
    client: &BitbucketClient,
    pr: &PrRef,
    from: &str,
    to: &str,
) -> ForgeResult<Vec<WireDiffstat>> {
    // `{to}..{from}`: what `to` changed relative to `from`.
    let url = format!(
        "{}/diffstat/{}..{}?topic=false",
        repo_path(pr)?,
        pct(to),
        pct(from)
    );
    client.get_all(&url, pagelen::DIFFSTAT).await
}

/// Paths changed between two commits. One diffstat call, cached per sha pair.
pub async fn changed_paths(
    client: &BitbucketClient,
    caches: &Caches,
    pr: &PrRef,
    from: &str,
    to: &str,
) -> ForgeResult<Vec<String>> {
    let key = (
        format!("{}/{}", pr.owner, pr.repo),
        from.to_owned(),
        to.to_owned(),
    );
    if let Some(p) = caches.paths.lock().unwrap().get(&key) {
        return Ok(p.clone());
    }
    let stat = diffstat_range(client, pr, from, to).await?;
    let mut seen = HashSet::new();
    let paths: Vec<String> = stat
        .iter()
        .flat_map(diffstat_paths)
        .filter(|p| seen.insert(p.clone()))
        .collect();
    caches.paths.lock().unwrap().insert(key, paths.clone());
    Ok(paths)
}

/// Pages of the activity feed read at most for one PR.
const MAX_ACTIVITY_PAGES: usize = 20;

/// The head commit the viewer's verdict applied to (decision 151): the viewer's latest
/// `approval` / `changes_requested` entry of `GET .../pullrequests/{id}/activity`, then the
/// latest `update` entry dated at or before it (`update.date <= verdict.date`); its
/// `source.commit.hash`. The feed is expected newest first and paged via `next`; paging stops
/// once both are found. `None` when the feed holds no such pair (a feed in another order
/// finds no qualifying update).
pub async fn reviewed_head(
    client: &BitbucketClient,
    pr: &PrRef,
    viewer_id: &str,
) -> ForgeResult<Option<String>> {
    let mut url = format!("{}/activity?pagelen={}", pr_path(pr)?, pagelen::ACTIVITY);
    // Date of the viewer's latest verdict entry, once seen.
    let mut verdict_date: Option<Option<jiff::Timestamp>> = None;
    for _ in 0..MAX_ACTIVITY_PAGES {
        let page: Page<WireActivity> = client.get_page(&url).await?;
        for entry in page.values {
            let Some(verdict_at) = verdict_date else {
                verdict_date = [&entry.approval, &entry.changes_requested]
                    .into_iter()
                    .flatten()
                    .find(|v| {
                        v.user
                            .as_ref()
                            .and_then(|u| u.account_id.as_deref())
                            .is_some_and(|a| a == viewer_id)
                    })
                    .map(|v| v.date.as_deref().and_then(|d| d.parse().ok()));
                continue;
            };
            let Some(update) = entry.update else {
                continue;
            };
            // An update newer than the verdict (or without a usable date) cannot be the head
            // the verdict applied to: a feed in the wrong order must not give a head.
            let update_at = update
                .date
                .as_deref()
                .and_then(|d| d.parse::<jiff::Timestamp>().ok());
            let older = match (update_at, verdict_at) {
                (Some(u), Some(v)) => u <= v,
                _ => false,
            };
            if !older {
                continue;
            }
            let hash = update
                .source
                .and_then(|s| s.commit)
                .and_then(|c| c.hash)
                .filter(|h| !h.is_empty());
            if hash.is_some() {
                return Ok(hash);
            }
        }
        match page.next {
            Some(next) if client.is_own_url(&next) => url = next,
            Some(_) => return Err(ForgeError::Decode("next link leaves the API host".into())),
            None => break,
        }
    }
    Ok(None)
}

/// Files of the PR (diffstat, paged). Patches are not fetched: `lazy`.
pub async fn list_files(client: &BitbucketClient, pr: &PrRef) -> ForgeResult<Vec<FileDiff>> {
    let stat: Vec<WireDiffstat> = client
        .get_all(&format!("{}/diffstat", pr_path(pr)?), pagelen::DIFFSTAT)
        .await?;
    Ok(stat.iter().filter_map(map_diffstat).collect())
}

/// Files changed between two commits plus a status (`ahead` or `identical`).
pub async fn compare(
    client: &BitbucketClient,
    pr: &PrRef,
    from: &str,
    to: &str,
) -> ForgeResult<(Vec<FileDiff>, String)> {
    let stat = diffstat_range(client, pr, from, to).await?;
    let files: Vec<FileDiff> = stat.iter().filter_map(map_diffstat).collect();
    let status = if files.is_empty() {
        "identical"
    } else {
        "ahead"
    };
    Ok((files, status.to_owned()))
}

/// Patch of one file, as the PR view shows it (`topic=true`). A 555 is
/// `DiffTooLarge`. Binary files come back with `binary` set and no patch.
pub async fn file_patch(
    client: &BitbucketClient,
    pr: &PrRef,
    head_sha: &str,
    base_sha: &str,
    path: &str,
) -> ForgeResult<FileDiff> {
    let url = format!(
        "{}/diff/{}..{}?path={}&topic=true",
        repo_path(pr)?,
        pct(head_sha),
        pct(base_sha),
        pct(path)
    );
    let text = client.get_text(&url).await?;
    let (patch, binary) = patch_hunks(&text);
    let (additions, deletions) = patch.as_deref().map_or((0, 0), count_lines);
    Ok(FileDiff {
        path: path.to_owned(),
        old_path: None,
        status: FileStatus::Modified,
        additions,
        deletions,
        patch,
        binary,
        truncated: false,
        noise: None,
        is_test: is_test_path(path),
        viewed: ViewedState::Unviewed,
        blob_sha: None,
        lazy: false,
        too_large: false,
    })
}

/// Raw content of a file at a commit. A missing file gives no text.
pub async fn get_file(
    client: &BitbucketClient,
    pr: &PrRef,
    sha: &str,
    path: &str,
) -> ForgeResult<FileContent> {
    let url = format!("{}/src/{}/{}", repo_path(pr)?, pct(sha), pct_path(path));
    let mut out = FileContent {
        path: path.to_owned(),
        sha: sha.to_owned(),
        text: None,
        binary: false,
        too_large: false,
    };
    let text = match client.get_text(&url).await {
        Ok(t) => t,
        Err(ForgeError::NotFound) => return Ok(out),
        Err(e) => return Err(e),
    };
    out.binary = text.contains('\0');
    out.too_large = text.len() > MAX_FILE_BYTES;
    if !out.binary && !out.too_large {
        out.text = Some(text);
    }
    Ok(out)
}

/// Full detail of one PR, fresh: PR, diffstat, comments, statuses, tasks and the
/// first page of commits (spec 5.4). Threads whose anchor commit is older than
/// the head are checked against the changed paths (spec 6.4).
pub async fn get_pr(
    client: &BitbucketClient,
    caches: &Caches,
    pr: &PrRef,
    viewer: &ViewerInfo,
    caps: Caps,
) -> ForgeResult<PrDetail> {
    let base = pr_path(pr)?;
    let (u_stat, u_comments, u_statuses, u_tasks, u_commits) = (
        format!("{base}/diffstat"),
        format!("{base}/comments"),
        format!("{base}/statuses"),
        format!("{base}/tasks"),
        format!("{base}/commits?pagelen=50"),
    );
    let (pr_json, stat, comments, statuses, tasks, commits) = tokio::try_join!(
        client.get_json(&base),
        client.get_all::<WireDiffstat>(&u_stat, pagelen::DIFFSTAT),
        client.get_all::<WireComment>(&u_comments, pagelen::COMMENTS),
        client.get_all::<WireStatus>(&u_statuses, pagelen::STATUSES),
        client.get_all::<WireTask>(&u_tasks, pagelen::TASKS),
        client.get_page::<WireCommit>(&u_commits),
    )?;
    let wire: WirePr = decode(pr_json)?;
    let viewer_id = viewer.account_id.as_deref();

    let head_short = head_hash(&wire);
    let head = match commits
        .values
        .iter()
        .filter_map(|c| c.hash.as_deref())
        .find(|h| h.len() >= FULL_HASH_LEN && same_sha(h, &head_short))
    {
        Some(h) => h.to_owned(),
        None => expand_hash(client, caches, pr, &head_short).await?,
    };
    let base_sha = expand_hash(client, caches, pr, &base_hash(&wire)).await?;

    let checks: Vec<_> = statuses.iter().map(map_check).collect();
    let (additions, deletions) = stat.iter().fold((0u32, 0u32), |(a, d), s| {
        (
            a.saturating_add(u32::try_from(s.lines_added.unwrap_or(0)).unwrap_or(u32::MAX)),
            d.saturating_add(u32::try_from(s.lines_removed.unwrap_or(0)).unwrap_or(u32::MAX)),
        )
    });
    let changed_files = u32::try_from(stat.len()).unwrap_or(u32::MAX);
    let conflicting = stat
        .iter()
        .any(|s| s.status.as_deref() == Some(MERGE_CONFLICT));

    let mut summary = map_summary(
        &wire,
        Some((&pr.owner, &pr.repo)),
        viewer_id,
        Vec::new(),
        Extras {
            additions,
            deletions,
            files_count: changed_files,
            ci_state: Some(ci_state(&checks)),
        },
    )
    .ok_or_else(|| ForgeError::Decode("pull request without id".into()))?;
    summary.head_sha.clone_from(&head);
    summary.base_sha.clone_from(&base_sha);

    let (pr_comments, mut threads) = build_threads(&comments, viewer_id, &base_sha);
    let mut anchors: Vec<String> = Vec::new();
    for t in &threads {
        if let Some(a) = &t.anchor
            && t.thread.line.is_some()
            && !same_sha(a, &head)
            && !anchors.contains(a)
        {
            anchors.push(a.clone());
        }
    }
    let mut changed: HashMap<String, Vec<String>> = HashMap::new();
    for a in anchors {
        // Best effort: when the anchor cannot be diffed the thread stays current.
        if let Ok(p) = changed_paths(client, caches, pr, &a, &head).await {
            changed.insert(a, p);
        }
    }
    for t in &mut threads {
        if let Some(p) = t.anchor.as_ref().and_then(|a| changed.get(a)) {
            mark_outdated(&mut t.thread, p);
        }
    }

    let reviewers = map_reviewers(&wire, viewer_id);
    let decision = review_decision(&reviewers);
    let tasks = map_tasks(&tasks);
    let mut commit_list: Vec<_> = commits.values.iter().map(map_commit).collect();
    // The API lists the newest commit first; the screen reads oldest first.
    commit_list.reverse();

    Ok(PrDetail {
        node_id: pr.number.to_string(),
        body: wire.description.clone().unwrap_or_default(),
        head_ref: branch_name(wire.source.as_ref()),
        source_repo: wire
            .source
            .as_ref()
            .and_then(|e| e.repository.as_ref())
            .and_then(|r| r.full_name.clone()),
        base_ref: branch_name(wire.destination.as_ref()),
        head_sha: head,
        base_sha,
        mergeable: if conflicting {
            Mergeable::Conflicting
        } else {
            Mergeable::Unknown
        },
        merge_state: if conflicting {
            "conflicting"
        } else if summary.draft {
            "draft"
        } else {
            "unknown"
        }
        .to_owned(),
        review_decision: Some(decision),
        reviews: Vec::new(),
        reviewers,
        commits: commit_list,
        comments: pr_comments,
        threads: threads.into_iter().map(|t| t.thread).collect(),
        checks,
        linked_issues: Vec::new(),
        my_last_review_sha: None,
        changed_files,
        url: summary.url.clone(),
        viewer: viewer.login.clone(),
        can_dismiss: false,
        caps,
        task_count: open_count(&tasks),
        tasks,
        local_tags: Vec::new(),
        risk: prr_core::risk::assess_summary(&summary),
        summary,
    })
}

fn branch_name(e: Option<&crate::wire::WireEndpoint>) -> String {
    e.and_then(|e| e.branch.as_ref())
        .and_then(|b| b.name.clone())
        .unwrap_or_default()
}
