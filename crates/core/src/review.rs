//! Review model (M2 spec 5.1): PR detail, threads, checks, file diffs, metric
//! events. Re-exported from `model`. camelCase JSON, forge ids are strings,
//! timestamps are RFC 3339.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::model::{Author, Caps, PrSummary, ReviewDecision};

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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
