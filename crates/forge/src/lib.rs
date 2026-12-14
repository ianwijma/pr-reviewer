//! prr forge layer: `ForgeAdapter` trait, `Caps`, `ForgeError`.
//! M1 covers the read side needed for the inbox.

use std::time::Duration;

use jiff::Timestamp;
/// `Caps` moved to `prr-core` (M4); re-exported so existing imports keep working.
pub use prr_core::model::{Caps, CommentKind};
use prr_core::model::{
    DiffSide, FileDiff, Forge, PersonCandidate, PrDetail, PrRef, PrState, PrSummary, RateBudget,
    RepoGroup, RepoPage, Section, Task, TokenTestResult, ViewedState,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub mod wire;

#[derive(Debug, thiserror::Error)]
pub enum ForgeError {
    #[error("token invalid or revoked")]
    TokenInvalid,
    #[error("SSO authorization required: {url}")]
    SsoRequired { url: String },
    #[error("{}", rate_limited_message(*forge, *reset_at))]
    RateLimited {
        forge: Forge,
        reset_at: Option<Timestamp>,
    },
    #[error("{}", secondary_message(*forge, *retry_after))]
    SecondaryLimit {
        forge: Forge,
        retry_after: Option<Duration>,
    },
    /// The forge refuses to render this diff (Bitbucket 555).
    #[error("diff too large to show here")]
    DiffTooLarge,
    #[error("offline")]
    Offline,
    /// The host was reached but did not answer in time: the forge is down or stuck, not the
    /// network.
    #[error("the forge did not answer in time")]
    Timeout,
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

/// Display name of a forge for user-facing messages.
pub fn forge_name(forge: Forge) -> &'static str {
    match forge {
        Forge::Github => "GitHub",
        Forge::Bitbucket => "Bitbucket",
    }
}

fn rate_limited_message(forge: Forge, reset_at: Option<Timestamp>) -> String {
    match reset_at {
        Some(t) => format!("{} rate limit, resets at {t}", forge_name(forge)),
        None => format!("{} rate limit, retry later", forge_name(forge)),
    }
}

fn secondary_message(forge: Forge, retry_after: Option<Duration>) -> String {
    match retry_after {
        Some(d) => format!(
            "{} rate limit, retry in {} s",
            forge_name(forge),
            d.as_secs()
        ),
        None => format!("{} rate limit, retry later", forge_name(forge)),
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

/// A person of an enabled watched group, as an adapter needs it (M6b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchedPersonRef {
    /// Bitbucket UUID with braces; GitHub node id.
    pub user_id: String,
    /// Bitbucket `account_id`; GitHub login (used in `author:`).
    pub login: String,
    pub group: String,
    /// Display name (login when there is none).
    pub person: String,
}

impl WatchedPersonRef {
    pub fn reason(&self) -> prr_core::model::WatchedReason {
        prr_core::model::WatchedReason {
            group: self.group.clone(),
            person: self.person.clone(),
            person_id: self.user_id.clone(),
        }
    }
}

/// Inbox query. `watched` is a list of `(owner, repo)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InboxQuery {
    pub watched: Vec<(String, String)>,
    /// People of the enabled groups of the account, one entry per (group, person).
    pub people: Vec<WatchedPersonRef>,
    /// Login of the token's user, when the caller knows it. Saves a lookup.
    pub viewer_login: Option<String>,
    /// `pr_key` to head sha of the PRs whose cached row already holds the changed paths.
    /// The adapter skips extra path calls for them when the head is the same (decision 141).
    pub known_heads: std::collections::HashMap<String, String>,
    /// `pr_key` to the cached reviewed head (the head the viewer's verdict applied to;
    /// Bitbucket, decision 151). Bitbucket reads the activity feed again for a PR whose entry
    /// is missing or differs from the current head.
    pub known_reviewed_heads: std::collections::HashMap<String, String>,
    /// `pr_key` to what the cached reviewed head was read for (head sha and the viewer's
    /// `participated_on`). The feed is read again only when that changed.
    pub known_review_reads: std::collections::HashMap<String, String>,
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
    /// `(workspace, user_id)` of watched people the adapter did not refresh this cycle (not due,
    /// over the budget share, or an error for them). The caller keeps their previous rows in
    /// that workspace (the PR's `repo` starts with `workspace/`).
    pub kept_people: Vec<(String, String)>,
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
    /// Bitbucket strategies; GitHub never returns these.
    FastForward,
    SquashFastForward,
    RebaseFastForward,
    RebaseMerge,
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

/// Where a PR ended up (M9 merge watch). `at` is the forge's merge time for `Merged` and the
/// close time for `Closed`; `None` while open or when the forge does not say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrOutcome {
    pub state: PrState,
    pub at: Option<Timestamp>,
}

/// A PR of a repo as listed for the M9 follow-up scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoPrBrief {
    pub number: u32,
    pub title: String,
    pub body: String,
    pub url: String,
    pub created_at: Timestamp,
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
    /// One page of the repo picker. `cursor` is opaque (from the previous page's
    /// `next_cursor`); `query` filters by name. Default: the full list as one page,
    /// filtered by a case-insensitive substring of `owner/name`.
    async fn list_repos_page(
        &self,
        cursor: Option<&str>,
        query: Option<&str>,
    ) -> ForgeResult<RepoPage> {
        let _ = cursor;
        let needle = query.map(str::to_lowercase).filter(|q| !q.is_empty());
        let repos = self
            .list_repos()
            .await?
            .into_iter()
            .flat_map(|g| g.repos)
            .filter(|r| {
                needle
                    .as_ref()
                    .is_none_or(|n| format!("{}/{}", r.owner, r.name).to_lowercase().contains(n))
            })
            .collect();
        Ok(RepoPage {
            forge: self.forge(),
            repos,
            next_cursor: None,
            warnings: vec![],
        })
    }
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

    /// Members of a workspace whose name matches `q` (Bitbucket; cached for an hour).
    async fn search_people(&self, _workspace: &str, _q: &str) -> ForgeResult<Vec<PersonCandidate>> {
        Err(ForgeError::Unsupported)
    }
    /// The person behind a pasted id or login (Bitbucket UUID or `account_id`, GitHub login).
    /// `NotFound` when the forge does not know them.
    async fn resolve_person(&self, _id_or_login: &str) -> ForgeResult<PersonCandidate> {
        Err(ForgeError::Unsupported)
    }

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
    async fn set_thread_resolved(
        &self,
        _pr: &PrRef,
        _thread_id: &str,
        _resolved: bool,
    ) -> ForgeResult<()> {
        Err(ForgeError::Unsupported)
    }
    async fn edit_comment(
        &self,
        _pr: &PrRef,
        _id: &str,
        _kind: CommentKind,
        _body: &str,
    ) -> ForgeResult<()> {
        Err(ForgeError::Unsupported)
    }
    async fn delete_comment(&self, _pr: &PrRef, _id: &str, _kind: CommentKind) -> ForgeResult<()> {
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
    ///
    /// `set_pr_state(close: false)` stays `Unsupported` where `caps.reopen` is false.
    async fn set_pr_state(&self, _pr: &PrRef, _pr_node_id: &str, _close: bool) -> ForgeResult<()> {
        Err(ForgeError::Unsupported)
    }
    async fn get_file(&self, _pr: &PrRef, _sha: &str, _path: &str) -> ForgeResult<FileContent> {
        Err(ForgeError::Unsupported)
    }

    // ---- M4 additions (Bitbucket); GitHub keeps the defaults ----

    /// Patch of one file, for forges that list files without patches (`FileDiff::lazy`).
    async fn file_patch(
        &self,
        _pr: &PrRef,
        _head_sha: &str,
        _base_sha: &str,
        _path: &str,
    ) -> ForgeResult<FileDiff> {
        Err(ForgeError::Unsupported)
    }
    /// Sets or withdraws a verdict as its own call (approve, request changes).
    async fn set_verdict(
        &self,
        _pr: &PrRef,
        _verdict: ReviewVerdict,
        _on: bool,
    ) -> ForgeResult<()> {
        Err(ForgeError::Unsupported)
    }
    async fn list_tasks(&self, _pr: &PrRef) -> ForgeResult<Vec<Task>> {
        Err(ForgeError::Unsupported)
    }
    async fn create_task(
        &self,
        _pr: &PrRef,
        _body: &str,
        _comment_id: Option<&str>,
    ) -> ForgeResult<Task> {
        Err(ForgeError::Unsupported)
    }
    async fn set_task_state(&self, _pr: &PrRef, _id: &str, _resolved: bool) -> ForgeResult<Task> {
        Err(ForgeError::Unsupported)
    }
    async fn edit_task(&self, _pr: &PrRef, _id: &str, _body: &str) -> ForgeResult<Task> {
        Err(ForgeError::Unsupported)
    }
    async fn delete_task(&self, _pr: &PrRef, _id: &str) -> ForgeResult<()> {
        Err(ForgeError::Unsupported)
    }
    /// Current head sha of the PR; a cheap check before merge and before each sequenced post.
    async fn head_sha(&self, _pr: &PrRef) -> ForgeResult<String> {
        Err(ForgeError::Unsupported)
    }
    /// State of the PR and when it merged or closed (M9 merge watch).
    async fn pr_outcome(&self, _pr: &PrRef) -> ForgeResult<PrOutcome> {
        Err(ForgeError::Unsupported)
    }
    /// PRs of a repo in any state created in `since <= created < until`, newest first, capped
    /// at a few pages (M9 follow-up scan).
    async fn list_prs_created_since(
        &self,
        _owner: &str,
        _repo: &str,
        _since: Timestamp,
        _until: Timestamp,
    ) -> ForgeResult<Vec<RepoPrBrief>> {
        Err(ForgeError::Unsupported)
    }
    /// Paths changed between two commits (local viewed reset, local outdated).
    async fn changed_paths(
        &self,
        _pr: &PrRef,
        _from_sha: &str,
        _to_sha: &str,
    ) -> ForgeResult<Vec<String>> {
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
                kept_people: vec![],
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
            forge: Forge::Github,
            retry_after: Some(Duration::from_secs(120)),
        };
        assert_eq!(e.to_string(), "GitHub rate limit, retry in 120 s");
        let b = ForgeError::SecondaryLimit {
            forge: Forge::Bitbucket,
            retry_after: Some(Duration::from_secs(300)),
        };
        assert_eq!(b.to_string(), "Bitbucket rate limit, retry in 300 s");
        assert!(
            ForgeError::SecondaryLimit {
                forge: Forge::Github,
                retry_after: None
            }
            .to_string()
            .contains("rate limit")
        );
        let r = ForgeError::RateLimited {
            forge: Forge::Bitbucket,
            reset_at: None,
        };
        assert_eq!(r.to_string(), "Bitbucket rate limit, retry later");
    }

    #[test]
    fn caps_json_is_camel_case() {
        let v = serde_json::to_value(Caps::default()).unwrap();
        assert!(v.get("viewedFiles").is_some());
        assert!(v.get("updateBranch").is_some());
        assert!(v.get("prCommentReplies").is_some());
        assert!(v.get("mergeQueue").is_some());
        assert!(v.get("atomicReview").is_some());
    }

    #[tokio::test]
    async fn m4_trait_methods_default_to_unsupported() {
        let a: Arc<dyn ForgeAdapter> = Arc::new(Fake);
        let pr = PrRef {
            forge: Forge::Github,
            host: "github.com".into(),
            owner: "o".into(),
            repo: "r".into(),
            number: 1,
        };
        assert!(matches!(
            a.list_tasks(&pr).await,
            Err(ForgeError::Unsupported)
        ));
        assert!(matches!(
            a.head_sha(&pr).await,
            Err(ForgeError::Unsupported)
        ));
        assert!(matches!(
            a.set_pr_state(&pr, "id", false).await,
            Err(ForgeError::Unsupported)
        ));
    }
}
