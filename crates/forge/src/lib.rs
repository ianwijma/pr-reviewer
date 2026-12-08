//! prr forge layer: `ForgeAdapter` trait, `Caps`, `ForgeError`.
//! M1 covers the read side needed for the inbox.

use std::time::Duration;

use jiff::Timestamp;
use prr_core::model::{
    FileDiff, Forge, PrDetail, PrRef, PrSummary, RateBudget, RepoGroup, Section, TokenTestResult,
    ViewedState,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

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

/// One interface per forge. Usable as `Arc<dyn ForgeAdapter>`.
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
