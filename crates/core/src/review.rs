//! Review model (M2 spec 5.1): PR detail, threads, checks, file diffs, metric
//! events. Re-exported from `model`. camelCase JSON, forge ids are strings,
//! timestamps are RFC 3339.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::model::{Author, Caps, PrSummary, ReviewDecision};
use crate::risk::Risk;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Mergeable {
    Mergeable,
    Conflicting,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ReviewerState {
    Requested,
    Approved,
    ChangesRequested,
    Commented,
    Dismissed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Reviewer {
    pub login: String,
    pub is_bot: bool,
    pub state: ReviewerState,
    pub is_me: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CommitInfo {
    pub oid: String,
    pub headline: String,
    pub author: String,
    pub committed_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReviewInfo {
    pub id: String,
    pub author: String,
    pub state: ReviewerState,
    pub body: String,
    #[ts(optional)]
    pub submitted_at: Option<Timestamp>,
    #[ts(optional)]
    pub commit_oid: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DiffSide {
    Left,
    Right,
}

/// Which kind of comment an id names. Edit and delete use different forge
/// mutations for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CommentKind {
    /// Inline or file comment inside a review thread.
    Review,
    /// Comment on the conversation tab.
    Issue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Comment {
    pub id: String,
    pub kind: CommentKind,
    pub author: Author,
    pub body: String,
    pub created_at: Timestamp,
    #[ts(optional)]
    pub edited_at: Option<Timestamp>,
    pub is_mine: bool,
    /// Body contains "Posted with prr".
    pub has_disclosure: bool,
    pub url: String,
    /// Id of the comment this one replies to (Bitbucket PR-level reply
    /// threads, decision 96). `None` on GitHub and for root comments.
    #[serde(default)]
    #[ts(optional)]
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Thread {
    pub id: String,
    pub path: String,
    /// `None` when the thread is outdated.
    #[ts(optional)]
    pub line: Option<u32>,
    #[ts(optional)]
    pub start_line: Option<u32>,
    #[ts(optional)]
    pub original_line: Option<u32>,
    #[ts(optional)]
    pub original_start_line: Option<u32>,
    pub side: DiffSide,
    pub outdated: bool,
    pub resolved: bool,
    pub comments: Vec<Comment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CheckKind {
    CheckRun,
    Status,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CheckState {
    Pass,
    Fail,
    Pending,
    Skipped,
    Neutral,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Check {
    pub name: String,
    pub kind: CheckKind,
    pub state: CheckState,
    pub required: bool,
    #[ts(optional)]
    pub url: Option<String>,
    #[ts(optional)]
    pub started_at: Option<Timestamp>,
    #[ts(optional)]
    pub completed_at: Option<Timestamp>,
    #[ts(optional)]
    pub workflow: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LinkedIssue {
    pub number: u32,
    pub title: String,
    pub url: String,
    pub state: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TaskState {
    Open,
    Resolved,
}

/// A Bitbucket PR task (M4 spec 4.1). Empty on GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Task {
    pub id: String,
    pub body: String,
    pub state: TaskState,
    pub author: Author,
    pub created_at: Timestamp,
    #[ts(optional)]
    pub resolved_by: Option<Author>,
    #[ts(optional)]
    pub resolved_at: Option<Timestamp>,
    /// The comment the task hangs on, when it has one.
    #[ts(optional)]
    pub comment_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PrDetail {
    pub summary: PrSummary,
    pub node_id: String,
    /// Markdown.
    pub body: String,
    pub head_ref: String,
    pub base_ref: String,
    /// `owner/repo` of the repository the head branch lives in. Set on Bitbucket (forks);
    /// empty on GitHub. Not stored; read live for checkout mode.
    #[serde(default)]
    #[ts(optional)]
    pub source_repo: Option<String>,
    pub head_sha: String,
    pub base_sha: String,
    pub mergeable: Mergeable,
    /// GitHub `mergeStateStatus`, lowercased.
    pub merge_state: String,
    #[ts(optional)]
    pub review_decision: Option<ReviewDecision>,
    pub reviewers: Vec<Reviewer>,
    pub commits: Vec<CommitInfo>,
    pub reviews: Vec<ReviewInfo>,
    /// PR-level comments.
    pub comments: Vec<Comment>,
    pub threads: Vec<Thread>,
    pub checks: Vec<Check>,
    pub linked_issues: Vec<LinkedIssue>,
    #[ts(optional)]
    pub my_last_review_sha: Option<String>,
    pub changed_files: u32,
    pub url: String,
    /// Login of the token's user.
    pub viewer: String,
    /// The token's user may dismiss reviews: GitHub requires write access to the repository,
    /// so this is `repository.viewerPermission` in WRITE, MAINTAIN or ADMIN (decision 93).
    pub can_dismiss: bool,
    /// What the forge of this PR supports; the UI hides the rest.
    pub caps: Caps,
    /// Empty on GitHub.
    pub tasks: Vec<Task>,
    pub task_count: u32,
    /// Local tags (table `pr_tag`), filled by the server.
    pub local_tags: Vec<String>,
    /// Risk with the full file list when the server knows it; adapters fill it without paths.
    pub risk: Risk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FileStatus {
    Added,
    Modified,
    Removed,
    Renamed,
    Copied,
    Changed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum NoiseKind {
    Lockfile,
    Vendored,
    Generated,
    Rename,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ViewedState {
    Viewed,
    Unviewed,
    Dismissed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileDiff {
    pub path: String,
    #[ts(optional)]
    pub old_path: Option<String>,
    pub status: FileStatus,
    pub additions: u32,
    pub deletions: u32,
    #[ts(optional)]
    pub patch: Option<String>,
    pub binary: bool,
    /// GitHub omitted the patch of a changed file.
    pub truncated: bool,
    #[ts(optional)]
    pub noise: Option<NoiseKind>,
    pub is_test: bool,
    pub viewed: ViewedState,
    #[ts(optional)]
    pub blob_sha: Option<String>,
    /// The patch must be fetched per file (Bitbucket).
    #[serde(default)]
    pub lazy: bool,
    /// The forge refused the diff as too large (Bitbucket 555).
    #[serde(default)]
    pub too_large: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DiffRangeKind {
    All,
    SinceReview,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DiffRange {
    pub kind: DiffRangeKind,
    #[ts(optional)]
    pub from_sha: Option<String>,
    #[ts(optional)]
    pub compare_status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FilesResponse {
    pub files: Vec<FileDiff>,
    /// Total changed files of the PR.
    pub changed_files: u32,
    /// Count of files returned.
    pub shown: u32,
    pub head_sha: String,
    pub range: DiffRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MetricKind {
    Open,
    Focus,
    FileView,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MetricEventIn {
    pub pr_key: String,
    pub kind: MetricKind,
    #[ts(type = "number", optional)]
    pub visible_ms: Option<u64>,
    #[ts(optional)]
    pub path: Option<String>,
    pub at: Timestamp,
}

// ---- local tags and tasks: request and response shapes (M4 spec 8, 9) ----

/// One tag with the number of PRs that carry it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TagCount {
    pub tag: String,
    pub count: u32,
    /// How many of `count` are GitHub PRs (`pr_key` starts with `github:`).
    pub github: u32,
    /// How many of `count` are Bitbucket PRs (`pr_key` starts with `bitbucket:`).
    pub bitbucket: u32,
}

/// Answer of `GET /api/tags`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TagsReply {
    pub tags: Vec<TagCount>,
}

/// Body of `PUT /api/prs/:key/tags`: the full tag list of the PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SetTagsInput {
    pub tags: Vec<String>,
}

/// Answer of `PUT /api/prs/:key/tags`: the tags as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PrTagsReply {
    pub tags: Vec<String>,
}

/// Body of `PATCH /api/tags/:tag`: the new name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RenameTagInput {
    pub name: String,
}

/// Answer of `PATCH` and `DELETE /api/tags/:tag`: how many PRs were touched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TagTouchedReply {
    pub prs: u32,
}

/// Result of renaming a tag on every PR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameTagOutcome {
    /// No PR carries the tag.
    Unknown,
    /// The new name is another existing tag.
    Exists,
    /// Renamed on this many PRs.
    Done(u32),
}

/// Longest tag, in characters.
pub const MAX_TAG_CHARS: usize = 32;

/// Trim, validate (1-32 characters, no control characters) and drop case-insensitive
/// duplicates, keeping the first spelling and the order. `Err` names the problem.
pub fn normalize_tags(tags: &[String]) -> Result<Vec<String>, String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(tags.len());
    for raw in tags {
        let tag = raw.trim();
        let n = tag.chars().count();
        if n == 0 {
            return Err("a tag cannot be empty".to_owned());
        }
        if n > MAX_TAG_CHARS {
            return Err(format!("a tag is at most {MAX_TAG_CHARS} characters"));
        }
        if tag.chars().any(char::is_control) {
            return Err("a tag cannot contain control characters".to_owned());
        }
        if seen.insert(tag.to_lowercase()) {
            out.push(tag.to_owned());
        }
    }
    Ok(out)
}

/// Body of `POST /api/prs/:key/tasks`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NewTaskInput {
    pub body: String,
    #[serde(default)]
    #[ts(optional)]
    pub comment_id: Option<String>,
}

/// Body of `PATCH /api/prs/:key/tasks/:id`: `state` or `body`, not both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EditTaskInput {
    #[serde(default)]
    #[ts(optional)]
    pub state: Option<TaskState>,
    #[serde(default)]
    #[ts(optional)]
    pub body: Option<String>,
}

// ---- local viewed and tags: tables `file_viewed` and `pr_tag` ----

impl crate::db::Db {
    /// `(path, head_sha_at_view)` of every locally viewed file of the PR.
    pub async fn list_file_viewed(
        &self,
        pr_key: &str,
    ) -> crate::db::DbResult<Vec<(String, String)>> {
        let key = pr_key.to_owned();
        self.read(move |c| {
            let mut st = c.prepare(
                "SELECT path, head_sha_at_view FROM file_viewed WHERE pr_key = ?1 ORDER BY path",
            )?;
            st.query_map([key], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect()
        })
        .await
    }

    /// Mark a file viewed at `head_sha` (replaces an older mark).
    pub async fn set_file_viewed(
        &self,
        pr_key: &str,
        path: &str,
        head_sha: &str,
        at: Timestamp,
    ) -> crate::db::DbResult<()> {
        let (key, path, head, at) = (
            pr_key.to_owned(),
            path.to_owned(),
            head_sha.to_owned(),
            at.to_string(),
        );
        self.write(move |c| {
            c.execute(
                "INSERT INTO file_viewed (pr_key, path, head_sha_at_view, viewed_at) \
                 VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT (pr_key, path) DO UPDATE SET \
                   head_sha_at_view = excluded.head_sha_at_view, viewed_at = excluded.viewed_at",
                rusqlite::params![key, path, head, at],
            )
            .map(|_| ())
        })
        .await
    }

    pub async fn clear_file_viewed(&self, pr_key: &str, path: &str) -> crate::db::DbResult<()> {
        let (key, path) = (pr_key.to_owned(), path.to_owned());
        self.write(move |c| {
            c.execute(
                "DELETE FROM file_viewed WHERE pr_key = ?1 AND path = ?2",
                rusqlite::params![key, path],
            )
            .map(|_| ())
        })
        .await
    }

    /// Tags of one PR, in the order they were set.
    pub async fn list_pr_tags(&self, pr_key: &str) -> crate::db::DbResult<Vec<String>> {
        let key = pr_key.to_owned();
        self.read(move |c| {
            let mut st = c.prepare("SELECT tag FROM pr_tag WHERE pr_key = ?1 ORDER BY rowid")?;
            st.query_map([key], |r| r.get(0))?.collect()
        })
        .await
    }

    /// Tags of every PR, by PR key.
    pub async fn list_all_pr_tags(
        &self,
    ) -> crate::db::DbResult<std::collections::HashMap<String, Vec<String>>> {
        self.read(|c| {
            let mut st = c.prepare("SELECT pr_key, tag FROM pr_tag ORDER BY rowid")?;
            let rows =
                st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            let mut map: std::collections::HashMap<String, Vec<String>> =
                std::collections::HashMap::new();
            for row in rows {
                let (k, t) = row?;
                map.entry(k).or_default().push(t);
            }
            Ok(map)
        })
        .await
    }

    /// Every tag with its PR count, split by forge (from the `pr_key` prefix); tags that differ
    /// only in case count together.
    pub async fn tag_counts(&self) -> crate::db::DbResult<Vec<TagCount>> {
        // Grouped in Rust: SQLite's NOCASE folds ASCII only, the client compares with Unicode
        // lower-casing ("Über" and "über" are one tag).
        self.read(|c| {
            let rows = all_tag_rows(c)?;
            let mut groups: std::collections::BTreeMap<
                String,
                (String, std::collections::HashSet<String>),
            > = std::collections::BTreeMap::new();
            for (pr_key, tag) in rows {
                let g = groups
                    .entry(tag.to_lowercase())
                    .or_insert_with(|| (tag.clone(), std::collections::HashSet::new()));
                if tag < g.0 {
                    g.0 = tag;
                }
                g.1.insert(pr_key);
            }
            let n = |keys: &std::collections::HashSet<String>, prefix: &str| {
                u32::try_from(keys.iter().filter(|k| k.starts_with(prefix)).count())
                    .unwrap_or(u32::MAX)
            };
            Ok(groups
                .into_values()
                .map(|(tag, keys)| TagCount {
                    tag,
                    count: u32::try_from(keys.len()).unwrap_or(u32::MAX),
                    github: n(&keys, "github:"),
                    bitbucket: n(&keys, "bitbucket:"),
                })
                .collect())
        })
        .await
    }

    /// Replace the tags of a PR with `tags` (already normalized). A tag that stays keeps its
    /// creation time.
    pub async fn set_pr_tags(
        &self,
        pr_key: &str,
        tags: Vec<String>,
        now: Timestamp,
    ) -> crate::db::DbResult<()> {
        let key = pr_key.to_owned();
        let now = now.to_string();
        self.write(move |c| {
            let tx = c.transaction()?;
            let old: std::collections::HashMap<String, String> = {
                let mut st = tx.prepare("SELECT tag, created_at FROM pr_tag WHERE pr_key = ?1")?;
                st.query_map([&key], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<_, _>>()?
            };
            tx.execute("DELETE FROM pr_tag WHERE pr_key = ?1", [&key])?;
            for tag in &tags {
                let at = old.get(tag).unwrap_or(&now);
                tx.execute(
                    "INSERT INTO pr_tag (pr_key, tag, created_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![key, tag, at],
                )?;
            }
            tx.commit()
        })
        .await
    }

    /// Rename `old` to `new` (already normalized) on every PR, in one transaction. `old` matches
    /// case-insensitively; a case-only change of the same tag is allowed.
    pub async fn rename_tag(&self, old: &str, new: &str) -> crate::db::DbResult<RenameTagOutcome> {
        let (old, new) = (old.to_owned(), new.to_owned());
        self.write(move |c| {
            let tx = c.transaction()?;
            let rows = matching_rows(&tx, &old)?;
            if rows.is_empty() {
                return Ok(RenameTagOutcome::Unknown);
            }
            if old.to_lowercase() != new.to_lowercase() && !matching_rows(&tx, &new)?.is_empty() {
                return Ok(RenameTagOutcome::Exists);
            }
            for (pr_key, tag) in &rows {
                tx.execute(
                    "UPDATE pr_tag SET tag = ?3 WHERE pr_key = ?1 AND tag = ?2",
                    [pr_key, tag, &new],
                )?;
            }
            tx.commit()?;
            Ok(RenameTagOutcome::Done(
                u32::try_from(rows.len()).unwrap_or(u32::MAX),
            ))
        })
        .await
    }

    /// Remove `tag` (case-insensitive) from every PR; the number of PRs it was on (0: unknown).
    pub async fn delete_tag(&self, tag: &str) -> crate::db::DbResult<u32> {
        let tag = tag.to_owned();
        self.write(move |c| {
            let tx = c.transaction()?;
            let rows = matching_rows(&tx, &tag)?;
            for (pr_key, tag) in &rows {
                tx.execute(
                    "DELETE FROM pr_tag WHERE pr_key = ?1 AND tag = ?2",
                    [pr_key, tag],
                )?;
            }
            tx.commit()?;
            Ok(u32::try_from(rows.len()).unwrap_or(u32::MAX))
        })
        .await
    }
}

/// Every `(pr_key, tag)` row.
fn all_tag_rows(c: &rusqlite::Connection) -> rusqlite::Result<Vec<(String, String)>> {
    let mut st = c.prepare("SELECT pr_key, tag FROM pr_tag ORDER BY rowid")?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

/// The rows whose tag equals `name` ignoring case. Unicode-aware (`to_lowercase`), unlike SQLite's
/// ASCII-only NOCASE, so it agrees with `normalize_tags` and the client.
fn matching_rows(c: &rusqlite::Connection, name: &str) -> rusqlite::Result<Vec<(String, String)>> {
    let want = name.to_lowercase();
    Ok(all_tag_rows(c)?
        .into_iter()
        .filter(|(_, tag)| tag.to_lowercase() == want)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tags_are_trimmed_deduped_and_checked() {
        let v = |xs: &[&str]| xs.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            normalize_tags(&v(&[" Urgent ", "urgent", "Later", "URGENT"])).unwrap(),
            v(&["Urgent", "Later"])
        );
        assert!(normalize_tags(&v(&["  "])).is_err());
        assert!(normalize_tags(&v(&[&"x".repeat(33)])).is_err());
        assert!(normalize_tags(&v(&[&"x".repeat(32)])).is_ok());
        assert!(normalize_tags(&v(&["a\nb"])).is_err());
        assert_eq!(normalize_tags(&[]).unwrap(), Vec::<String>::new());
    }

    #[tokio::test]
    async fn local_viewed_and_tags_round_trip() {
        let db = crate::db::Db::open_in_memory().await.unwrap();
        let now: Timestamp = "2026-12-09T10:00:00Z".parse().unwrap();
        db.set_file_viewed("k", "a.rs", "h1", now).await.unwrap();
        db.set_file_viewed("k", "a.rs", "h2", now).await.unwrap();
        assert_eq!(
            db.list_file_viewed("k").await.unwrap(),
            [("a.rs".to_owned(), "h2".to_owned())]
        );
        db.clear_file_viewed("k", "a.rs").await.unwrap();
        assert!(db.list_file_viewed("k").await.unwrap().is_empty());

        db.set_pr_tags("k1", vec!["Zed".into(), "Alpha".into()], now)
            .await
            .unwrap();
        db.set_pr_tags("k2", vec!["alpha".into()], now)
            .await
            .unwrap();
        assert_eq!(db.list_pr_tags("k1").await.unwrap(), ["Zed", "Alpha"]);
        let counts = db.tag_counts().await.unwrap();
        assert_eq!(counts.len(), 2);
        assert_eq!((counts[0].tag.as_str(), counts[0].count), ("Alpha", 2));
        // Keys without a forge prefix belong to neither split.
        assert_eq!((counts[0].github, counts[0].bitbucket), (0, 0));

        db.set_pr_tags("github:github.com:a:b:1", vec!["Forge".into()], now)
            .await
            .unwrap();
        db.set_pr_tags("github:github.com:a:b:2", vec!["forge".into()], now)
            .await
            .unwrap();
        db.set_pr_tags("bitbucket:bitbucket.org/w/r#3", vec!["FORGE".into()], now)
            .await
            .unwrap();
        let forge = db
            .tag_counts()
            .await
            .unwrap()
            .into_iter()
            .find(|t| t.tag.eq_ignore_ascii_case("forge"))
            .unwrap();
        assert_eq!((forge.count, forge.github, forge.bitbucket), (3, 2, 1));

        // Case-insensitive means Unicode case, not ASCII only (SQLite NOCASE).
        db.set_pr_tags("u1", vec!["Über".into()], now)
            .await
            .unwrap();
        db.set_pr_tags("u2", vec!["über".into()], now)
            .await
            .unwrap();
        let uber: Vec<_> = db
            .tag_counts()
            .await
            .unwrap()
            .into_iter()
            .filter(|t| t.tag.to_lowercase() == "über")
            .collect();
        assert_eq!(uber.len(), 1, "one tag");
        assert_eq!(uber[0].count, 2);
        assert!(matches!(
            db.rename_tag("ÜBER", "Over").await.unwrap(),
            RenameTagOutcome::Done(2)
        ));
        assert!(matches!(
            db.rename_tag("Over", "über").await.unwrap(),
            RenameTagOutcome::Done(2)
        ));
        db.set_pr_tags("u3", vec!["Ärger".into()], now)
            .await
            .unwrap();
        assert!(matches!(
            db.rename_tag("über", "ÄRGER").await.unwrap(),
            RenameTagOutcome::Exists
        ));
        assert_eq!(db.delete_tag("ÜBER").await.unwrap(), 2);
        assert_eq!(db.delete_tag("über").await.unwrap(), 0);
        db.set_pr_tags("k1", vec![], now).await.unwrap();
        assert!(!db.list_all_pr_tags().await.unwrap().contains_key("k1"));
    }

    #[test]
    fn enums_are_camel_case() {
        let s = |v: &dyn erased::Ser| v.to_value();
        assert_eq!(s(&Mergeable::Conflicting), json!("conflicting"));
        assert_eq!(
            s(&ReviewerState::ChangesRequested),
            json!("changesRequested")
        );
        assert_eq!(s(&CheckKind::CheckRun), json!("checkRun"));
        assert_eq!(s(&CheckState::Skipped), json!("skipped"));
        assert_eq!(s(&FileStatus::Renamed), json!("renamed"));
        assert_eq!(s(&NoiseKind::Lockfile), json!("lockfile"));
        assert_eq!(s(&ViewedState::Dismissed), json!("dismissed"));
        assert_eq!(s(&DiffRangeKind::SinceReview), json!("sinceReview"));
        assert_eq!(s(&DiffSide::Left), json!("left"));
        assert_eq!(s(&MetricKind::FileView), json!("fileView"));
    }

    mod erased {
        pub trait Ser {
            fn to_value(&self) -> serde_json::Value;
        }
        impl<T: serde::Serialize> Ser for T {
            fn to_value(&self) -> serde_json::Value {
                serde_json::to_value(self).unwrap()
            }
        }
    }

    fn author() -> Author {
        Author {
            login: "octo".into(),
            is_bot: false,
            avatar_url: None,
            display_name: None,
            id: None,
        }
    }

    #[test]
    fn thread_shape_outdated() {
        let t = Thread {
            id: "PRRT_1".into(),
            path: "src/a.rs".into(),
            line: None,
            start_line: None,
            original_line: Some(7),
            original_start_line: None,
            side: DiffSide::Right,
            outdated: true,
            resolved: false,
            comments: vec![Comment {
                id: "C1".into(),
                kind: CommentKind::Review,
                author: author(),
                body: "hi".into(),
                created_at: "2026-01-02T03:04:05Z".parse().unwrap(),
                edited_at: None,
                is_mine: true,
                has_disclosure: false,
                url: "https://x/c1".into(),
                parent_id: None,
            }],
        };
        let v = serde_json::to_value(&t).unwrap();
        assert!(v["line"].is_null());
        assert_eq!(v["originalLine"], 7);
        assert_eq!(v["comments"][0]["isMine"], true);
        assert_eq!(v["comments"][0]["hasDisclosure"], false);
        assert_eq!(v["comments"][0]["createdAt"], "2026-01-02T03:04:05Z");
        let back: Thread = serde_json::from_value(v).unwrap();
        assert_eq!(back, t);
        // Optional fields may be absent on input.
        let min: Thread = serde_json::from_value(json!({
            "id": "t", "path": "p", "side": "left", "outdated": false,
            "resolved": true, "comments": []
        }))
        .unwrap();
        assert_eq!(min.line, None);
    }

    #[test]
    fn file_and_files_response_shape() {
        let f = FileDiff {
            path: "b.rs".into(),
            old_path: Some("a.rs".into()),
            status: FileStatus::Renamed,
            additions: 0,
            deletions: 0,
            patch: None,
            binary: false,
            truncated: false,
            noise: Some(NoiseKind::Rename),
            is_test: false,
            viewed: ViewedState::Unviewed,
            blob_sha: None,
            lazy: true,
            too_large: false,
        };
        let r = FilesResponse {
            files: vec![f],
            changed_files: 3200,
            shown: 1,
            head_sha: "abc".into(),
            range: DiffRange {
                kind: DiffRangeKind::SinceReview,
                from_sha: Some("def".into()),
                compare_status: None,
            },
        };
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["changedFiles"], 3200);
        assert_eq!(v["headSha"], "abc");
        assert_eq!(v["range"]["kind"], "sinceReview");
        assert_eq!(v["range"]["fromSha"], "def");
        assert_eq!(v["files"][0]["oldPath"], "a.rs");
        assert_eq!(v["files"][0]["isTest"], false);
        assert_eq!(v["files"][0]["noise"], "rename");
        assert_eq!(v["files"][0]["viewed"], "unviewed");
        assert_eq!(v["files"][0]["lazy"], true);
        assert_eq!(v["files"][0]["tooLarge"], false);
        let back: FilesResponse = serde_json::from_value(v).unwrap();
        assert_eq!(back, r);
    }

    #[test]
    fn task_shape() {
        let t = Task {
            id: "7".into(),
            body: "fix".into(),
            state: TaskState::Open,
            author: author(),
            created_at: "2026-01-02T03:04:05Z".parse().unwrap(),
            resolved_by: None,
            resolved_at: None,
            comment_id: Some("12".into()),
        };
        let v = serde_json::to_value(&t).unwrap();
        assert_eq!(v["state"], "open");
        assert_eq!(v["commentId"], "12");
        assert_eq!(v["createdAt"], "2026-01-02T03:04:05Z");
        let back: Task = serde_json::from_value(v).unwrap();
        assert_eq!(back, t);
    }

    #[test]
    fn check_and_metric_shape() {
        let c: Check = serde_json::from_value(json!({
            "name": "ci", "kind": "checkRun", "state": "fail", "required": true
        }))
        .unwrap();
        assert_eq!(c.state, CheckState::Fail);
        assert_eq!(c.workflow, None);
        let e: MetricEventIn = serde_json::from_value(json!({
            "prKey": "github:github.com/o/r#1", "kind": "focus",
            "visibleMs": 1500, "at": "2026-01-02T03:04:05Z"
        }))
        .unwrap();
        assert_eq!(e.visible_ms, Some(1500));
        assert_eq!(e.path, None);
        let v = serde_json::to_value(&e).unwrap();
        assert!(v["visibleMs"].is_number());
        assert_eq!(v["kind"], "focus");
    }
}
