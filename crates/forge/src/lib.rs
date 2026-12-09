//! prr forge layer: `ForgeAdapter` trait, `Caps`, `ForgeError`.
//! M1 covers the read side needed for the inbox.

use std::time::Duration;

use jiff::Timestamp;
pub use prr_core::model::CommentKind;
use prr_core::model::{
    DiffSide, FileDiff, Forge, PrDetail, PrRef, PrSummary, RateBudget, RepoGroup, Section,
    TokenTestResult, ViewedState,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub mod wire;

/// Capability flags (plan 4.3). The UI reads these and hides missing features.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Caps {
    pub viewed_files: bool,
    pub pending_review: bool,
    pub suggestions: bool,
    pub labels: bool,
    pub reactions: bool,
    pub tasks: bool,
    pub reopen: bool,
    pub file_comments: bool,
    pub cross_repo_search: bool,
    pub auto_merge: bool,
    pub update_branch: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ForgeError {
    #[error("token invalid or revoked")]
    TokenInvalid,
    #[error("SSO authorization required: {url}")]
    SsoRequired { url: String },
    #[error("GitHub rate limit, resets at {reset_at}")]
    RateLimited { reset_at: Timestamp },
    #[error("{}", secondary_message(*retry_after))]
    SecondaryLimit { retry_after: Option<Duration> },
    #[error("offline")]
    Offline,
    #[error("not found")]
    NotFound,
    #[error("http {status}: {message}")]
    Http { status: u16, message: String },
    #[error("decode error: {0}")]
    Decode(String),
    /// The token is valid but lacks a permission, e.g. GitHub's "Resource not
    /// accessible by personal access token" on merge.
    #[error("token lacks permission: {message}")]
    TokenPermission { message: String },
    /// The viewer already has a pending review on the PR.
    #[error(
        "You have a pending review on GitHub for this PR. Open the PR's Files changed page on \
         GitHub, click Review changes, then submit or discard the pending review and try again."
    )]
    PendingReview,
    /// A review was not published. `thread_index` names the draft thread that
    /// failed; nothing was posted.
    #[error("{}", review_failed_message(*thread_index, message))]
    ReviewFailed {
        thread_index: Option<usize>,
        message: String,
    },
    /// The adapter does not implement this write.
    #[error("not supported by this forge")]
    Unsupported,
}

fn review_failed_message(index: Option<usize>, message: &str) -> String {
    match index {
        Some(i) => format!("Comment {} could not be posted: {message}", i + 1),
        None => format!("Review could not be posted: {message}"),
    }
}

fn secondary_message(retry_after: Option<Duration>) -> String {
    match retry_after {
        Some(d) => format!("GitHub rate limit, retry in {} s", d.as_secs()),
        None => "GitHub rate limit, retry later".to_owned(),
    }
}

pub type ForgeResult<T> = Result<T, ForgeError>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Viewer {
    pub login: String,
    /// Opaque forge id.
    pub id: String,
    pub avatar_url: Option<String>,
}

/// Inbox query. `watched` is a list of `(owner, repo)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InboxQuery {
    pub watched: Vec<(String, String)>,
    /// Login of the token's user, when the caller knows it. Saves a lookup.
    pub viewer_login: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InboxPage {
    pub prs: Vec<PrSummary>,
    /// Names of searches cut at the forge's result limit.
    pub truncated: Vec<String>,
    pub budget: Option<RateBudget>,
    /// Non-fatal notes, e.g. partial results (SSO) or GraphQL errors next to data.
    pub warnings: Vec<String>,
    /// Sections whose search errored this cycle (`ChangesSinceReview` stands
    /// for the reviewed-by search). The caller keeps their previous rows.
    pub failed_sections: Vec<Section>,
    /// `(owner, repo)` of watched repos in a failed watched search chunk.
    pub failed_watched: Vec<(String, String)>,
}

// ---- write types (M3) ----

/// Where a new comment attaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CommentSubject {
    Line,
    File,
    Pr,
}

/// A comment to post now. `path`, `side` and `line` are required for `Line`,
/// `path` for `File`; `Pr` needs none of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NewComment {
    pub subject: CommentSubject,
    #[serde(default)]
    #[ts(optional)]
    pub path: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub side: Option<DiffSide>,
    #[serde(default)]
    #[ts(optional)]
    pub line: Option<u32>,
    #[serde(default)]
    #[ts(optional)]
    pub start_line: Option<u32>,
    #[serde(default)]
    #[ts(optional)]
    pub start_side: Option<DiffSide>,
    pub body: String,
}

/// A comment that now exists on the forge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PostedComment {
    pub id: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ReviewVerdict {
    Comment,
    Approve,
    RequestChanges,
}

/// One thread inside a submitted review. `subject` is `Line` or `File`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReviewThreadInput {
    pub path: String,
    pub subject: CommentSubject,
    #[serde(default)]
    #[ts(optional)]
    pub side: Option<DiffSide>,
    #[serde(default)]
    #[ts(optional)]
    pub line: Option<u32>,
    #[serde(default)]
    #[ts(optional)]
    pub start_line: Option<u32>,
    #[serde(default)]
    #[ts(optional)]
    pub start_side: Option<DiffSide>,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SubmitReviewInput {
    pub commit_sha: String,
    pub verdict: ReviewVerdict,
    pub body: String,
    pub threads: Vec<ReviewThreadInput>,
}

/// Result of a submitted review. Submission is atomic: a failed thread fails
/// the whole call with `ForgeError::ReviewFailed`, so there is no partial result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SubmitOutcome {
    #[ts(optional)]
    pub review_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

/// One text per merge method.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MergeTexts {
    pub merge: String,
    pub squash: String,
    pub rebase: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MergeBlockerKind {
    Checks,
    Approvals,
    Conflicts,
    Draft,
    Behind,
    Unknown,
    Closed,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MergeBlocker {
    pub kind: MergeBlockerKind,
    pub label: String,
    #[serde(default)]
    #[ts(optional)]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MergeOptions {
    pub allowed: Vec<MergeMethod>,
    pub default_method: MergeMethod,
    pub delete_branch_default: bool,
    /// False when the head branch lives in a fork.
    pub can_delete_branch: bool,
    pub headlines: MergeTexts,
    pub bodies: MergeTexts,
    pub head_sha: String,
    pub blockers: Vec<MergeBlocker>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MergeRequest {
    pub method: MergeMethod,
    pub commit_headline: String,
    pub commit_body: String,
    pub delete_branch: bool,
    /// The head the user looked at; the forge refuses the merge if it moved.
    pub expected_head_sha: String,
}

/// A merge that went through. `warning` is set when a follow-up step failed,
/// e.g. the source branch could not be deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MergeOutcome {
    #[ts(optional)]
    pub warning: Option<String>,
    /// What happened to the source branch.
    pub branch: BranchOutcome,
}

/// What a merge did with the source branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BranchOutcome {
    /// Deleting was not asked for.
    Kept,
    Deleted,
    /// Asked for, but the head branch lives in a fork.
    SkippedCrossRepo,
    /// Asked for, but the delete call failed or the branch was already gone.
    DeleteFailed,
}

/// Content of one file at one commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileContent {
    pub path: String,
    pub sha: String,
    /// `None` when the file is missing, binary or too large.
    #[ts(optional)]
    pub text: Option<String>,
    pub binary: bool,
    pub too_large: bool,
}

/// One interface per forge. Usable as `Arc<dyn ForgeAdapter>`.
///
/// The write methods have a default body that answers `Unsupported`, so a
/// forge (or test double) without writes still compiles.
#[async_trait::async_trait]
pub trait ForgeAdapter: Send + Sync {
    fn forge(&self) -> Forge;
    fn caps(&self) -> Caps;
    async fn viewer(&self) -> ForgeResult<Viewer>;
    async fn test_token(&self) -> ForgeResult<TokenTestResult>;
    async fn list_repos(&self) -> ForgeResult<Vec<RepoGroup>>;
    async fn list_inbox(&self, q: InboxQuery) -> ForgeResult<InboxPage>;
    /// Full PR detail (fresh on each call).
    async fn get_pr(&self, pr: &PrRef) -> ForgeResult<PrDetail>;
    /// Changed files at `head_sha`, with viewed state and noise filled in.
    async fn list_files(&self, pr: &PrRef, head_sha: &str) -> ForgeResult<Vec<FileDiff>>;
    /// Files changed between two commits, plus the compare status.
    async fn compare(
        &self,
        pr: &PrRef,
        from_sha: &str,
        to_sha: &str,
    ) -> ForgeResult<(Vec<FileDiff>, String)>;
    /// Marks a file viewed or unviewed; returns the state read back.
    async fn set_viewed(
        &self,
        pr: &PrRef,
        pr_node_id: &str,
        path: &str,
        viewed: bool,
    ) -> ForgeResult<ViewedState>;
    /// Last known budget, if any request has run.
    fn budget(&self) -> Option<RateBudget>;

    /// Posts one comment now (line, file or PR level).
    async fn post_comment(
        &self,
        _pr: &PrRef,
        _pr_node_id: &str,
        _head_sha: &str,
        _comment: NewComment,
    ) -> ForgeResult<PostedComment> {
        Err(ForgeError::Unsupported)
    }
    /// Replies in an existing review thread.
    async fn reply(
        &self,
        _pr: &PrRef,
        _thread_id: &str,
        _body: &str,
    ) -> ForgeResult<PostedComment> {
        Err(ForgeError::Unsupported)
    }
    async fn set_thread_resolved(&self, _thread_id: &str, _resolved: bool) -> ForgeResult<()> {
        Err(ForgeError::Unsupported)
    }
    async fn edit_comment(&self, _id: &str, _kind: CommentKind, _body: &str) -> ForgeResult<()> {
        Err(ForgeError::Unsupported)
    }
    async fn delete_comment(&self, _id: &str, _kind: CommentKind) -> ForgeResult<()> {
        Err(ForgeError::Unsupported)
    }
    /// One review with all its threads, or nothing (`ReviewFailed`).
    async fn submit_review(
        &self,
        _pr: &PrRef,
        _pr_node_id: &str,
        _input: SubmitReviewInput,
    ) -> ForgeResult<SubmitOutcome> {
        Err(ForgeError::Unsupported)
    }
    async fn merge_options(&self, _pr: &PrRef) -> ForgeResult<MergeOptions> {
        Err(ForgeError::Unsupported)
    }
    async fn merge(
        &self,
        _pr: &PrRef,
        _pr_node_id: &str,
        _req: MergeRequest,
    ) -> ForgeResult<MergeOutcome> {
        Err(ForgeError::Unsupported)
    }
    /// Withdraws the viewer's approval or change request by dismissing that review.
    async fn dismiss_review(&self, _review_id: &str, _message: &str) -> ForgeResult<()> {
        Err(ForgeError::Unsupported)
    }
    /// Closes or reopens the PR.
    async fn set_pr_state(&self, _pr_node_id: &str, _close: bool) -> ForgeResult<()> {
        Err(ForgeError::Unsupported)
    }
    async fn get_file(&self, _pr: &PrRef, _sha: &str, _path: &str) -> ForgeResult<FileContent> {
        Err(ForgeError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct Fake;

    #[async_trait::async_trait]
    impl ForgeAdapter for Fake {
        fn forge(&self) -> Forge {
            Forge::Github
        }
        fn caps(&self) -> Caps {
            Caps {
                labels: true,
                ..Caps::default()
            }
        }
        async fn viewer(&self) -> ForgeResult<Viewer> {
            Ok(Viewer {
                login: "me".into(),
                id: "9007199254740993".into(),
                avatar_url: None,
            })
        }
        async fn test_token(&self) -> ForgeResult<TokenTestResult> {
            Err(ForgeError::TokenInvalid)
        }
        async fn list_repos(&self) -> ForgeResult<Vec<RepoGroup>> {
            Ok(vec![])
        }
        async fn list_inbox(&self, _q: InboxQuery) -> ForgeResult<InboxPage> {
            Ok(InboxPage {
                prs: vec![],
                truncated: vec![],
                budget: None,
                warnings: vec![],
                failed_sections: vec![],
                failed_watched: vec![],
            })
        }
        async fn get_pr(&self, _pr: &PrRef) -> ForgeResult<PrDetail> {
            Err(ForgeError::NotFound)
        }
        async fn list_files(&self, _pr: &PrRef, _head_sha: &str) -> ForgeResult<Vec<FileDiff>> {
            Ok(vec![])
        }
        async fn compare(
            &self,
            _pr: &PrRef,
            _from_sha: &str,
            _to_sha: &str,
        ) -> ForgeResult<(Vec<FileDiff>, String)> {
            Err(ForgeError::NotFound)
        }
        async fn set_viewed(
            &self,
            _pr: &PrRef,
            _pr_node_id: &str,
            _path: &str,
            _viewed: bool,
        ) -> ForgeResult<ViewedState> {
            Ok(ViewedState::Viewed)
        }
        fn budget(&self) -> Option<RateBudget> {
            None
        }
    }

    #[tokio::test]
    async fn adapter_is_object_safe() {
        let a: Arc<dyn ForgeAdapter> = Arc::new(Fake);
        assert!(a.caps().labels);
        let v = a.viewer().await.unwrap();
        assert_eq!(serde_json::to_value(&v).unwrap()["id"], "9007199254740993");
        assert!(matches!(
            a.test_token().await,
            Err(ForgeError::TokenInvalid)
        ));
    }

    #[test]
    fn rate_limit_messages_name_the_seconds() {
        let e = ForgeError::SecondaryLimit {
            retry_after: Some(Duration::from_secs(120)),
        };
        assert_eq!(e.to_string(), "GitHub rate limit, retry in 120 s");
        assert!(
            ForgeError::SecondaryLimit { retry_after: None }
                .to_string()
                .contains("rate limit")
        );
    }

    #[test]
    fn caps_json_is_camel_case() {
        let v = serde_json::to_value(Caps::default()).unwrap();
        assert!(v.get("viewedFiles").is_some());
        assert!(v.get("updateBranch").is_some());
    }
}
