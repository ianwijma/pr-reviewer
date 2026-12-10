//! Wire structs of the Bitbucket REST 2.0 API. Everything is optional and
//! `#[serde(default)]`: strict types break on real data (plan section 6).

use serde::Deserialize;

/// One page of a paged collection. Follow `next` only; never build page URLs.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Page<T> {
    pub values: Vec<T>,
    pub next: Option<String>,
    pub size: Option<u64>,
    pub page: Option<u64>,
    pub pagelen: Option<u64>,
}

impl<T> Default for Page<T> {
    fn default() -> Self {
        Self {
            values: Vec::new(),
            next: None,
            size: None,
            page: None,
            pagelen: None,
        }
    }
}

/// `GET /user`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireUser {
    pub uuid: Option<String>,
    pub account_id: Option<String>,
    pub nickname: Option<String>,
    pub display_name: Option<String>,
    pub links: Option<WireLinks>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireLinks {
    pub avatar: Option<WireLink>,
    pub html: Option<WireLink>,
    /// Diff of the commit range a comment was made on.
    pub code: Option<WireLink>,
    #[serde(rename = "self")]
    pub self_link: Option<WireLink>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireLink {
    pub href: Option<String>,
}

/// `{ "id": 3 }` reference (comment parent, task comment).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireIdRef {
    pub id: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireContent {
    pub raw: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireWorkspace {
    pub slug: Option<String>,
    pub name: Option<String>,
    pub uuid: Option<String>,
}

/// `GET /user/workspaces` row.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireWorkspaceAccess {
    pub workspace: Option<WireWorkspace>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireRepo {
    pub slug: Option<String>,
    pub name: Option<String>,
    pub full_name: Option<String>,
    pub is_private: Option<bool>,
    pub updated_on: Option<String>,
    pub workspace: Option<WireWorkspace>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireBranch {
    pub name: Option<String>,
    pub merge_strategies: Vec<String>,
    pub default_merge_strategy: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireCommitRef {
    pub hash: Option<String>,
}

/// `source` or `destination` of a PR.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireEndpoint {
    pub branch: Option<WireBranch>,
    pub commit: Option<WireCommitRef>,
    pub repository: Option<WireRepo>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireParticipant {
    pub role: Option<String>,
    pub approved: Option<bool>,
    pub state: Option<String>,
    pub participated_on: Option<String>,
    pub user: Option<WireUser>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WirePr {
    pub id: Option<u64>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub state: Option<String>,
    pub draft: Option<bool>,
    pub author: Option<WireUser>,
    pub source: Option<WireEndpoint>,
    pub destination: Option<WireEndpoint>,
    pub close_source_branch: Option<bool>,
    pub comment_count: Option<u64>,
    pub task_count: Option<u64>,
    pub created_on: Option<String>,
    pub updated_on: Option<String>,
    pub reviewers: Vec<WireUser>,
    pub participants: Vec<WireParticipant>,
    pub links: Option<WireLinks>,
}

/// Anchor of an inline comment. `from`/`to` are `null` for the side that has no line.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireInline {
    pub path: Option<String>,
    pub from: Option<u32>,
    pub to: Option<u32>,
    pub start_from: Option<u32>,
    pub start_to: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireComment {
    pub id: Option<u64>,
    pub deleted: Option<bool>,
    pub pending: Option<bool>,
    pub created_on: Option<String>,
    pub updated_on: Option<String>,
    pub content: Option<WireContent>,
    pub user: Option<WireUser>,
    pub parent: Option<WireIdRef>,
    pub inline: Option<WireInline>,
    /// Present (non-null) when the thread is resolved.
    pub resolution: Option<serde_json::Value>,
    pub links: Option<WireLinks>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireTask {
    pub id: Option<u64>,
    pub state: Option<String>,
    pub content: Option<WireContent>,
    pub creator: Option<WireUser>,
    pub created_on: Option<String>,
    pub resolved_on: Option<String>,
    pub resolved_by: Option<WireUser>,
    pub comment: Option<WireIdRef>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireStatus {
    pub key: Option<String>,
    pub name: Option<String>,
    pub state: Option<String>,
    pub url: Option<String>,
    pub created_on: Option<String>,
    pub updated_on: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WirePath {
    pub path: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireDiffstat {
    pub status: Option<String>,
    pub lines_added: Option<u64>,
    pub lines_removed: Option<u64>,
    pub old: Option<WirePath>,
    pub new: Option<WirePath>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireCommitAuthor {
    pub raw: Option<String>,
    pub user: Option<WireUser>,
}

/// `GET .../commits` row and `GET .../commit/{hash}`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireCommit {
    pub hash: Option<String>,
    pub message: Option<String>,
    pub date: Option<String>,
    pub author: Option<WireCommitAuthor>,
}

/// One entry of `GET .../pullrequests/{id}/activity`: exactly one of the keys is set
/// (`comment` and others are ignored).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireActivity {
    pub update: Option<WireActivityUpdate>,
    pub approval: Option<WireActivityVerdict>,
    pub changes_requested: Option<WireActivityVerdict>,
}

/// `update` entry: the PR as it was after the update (`source.commit.hash` is the head).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireActivityUpdate {
    pub source: Option<WireEndpoint>,
    pub date: Option<String>,
}

/// `approval` or `changes_requested` entry.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireActivityVerdict {
    pub user: Option<WireUser>,
    pub date: Option<String>,
}

/// Error body: `{"type":"error","error":{"message":"..."}}`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireError {
    pub error: Option<WireErrorDetail>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireErrorDetail {
    pub message: Option<String>,
    pub detail: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_tolerates_missing_keys() {
        let p: Page<serde_json::Value> = serde_json::from_str("{}").unwrap();
        assert!(p.values.is_empty() && p.next.is_none());
        let p: Page<WireUser> =
            serde_json::from_str(r#"{"values":[{"nickname":"a","extra":1}],"next":"https://x/2"}"#)
                .unwrap();
        assert_eq!(p.values[0].nickname.as_deref(), Some("a"));
        assert_eq!(p.next.as_deref(), Some("https://x/2"));
    }
}
