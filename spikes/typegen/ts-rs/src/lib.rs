use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum ReviewState {
    Pending,
    Approved,
    ChangesRequested { reason: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Label {
    pub name: String,
    pub color_hex: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PullRequest {
    /// Forge id (GitHub database id, GraphQL node id, Bitbucket uuid): opaque
    /// string on the wire. Numeric ids are stringified at the adapter edge.
    pub id: String,
    /// Local counter (e.g. SQLite rowid), guaranteed < 2^53: i64 sent as a JSON
    /// number, so the TS type must be `number`, not ts-rs's default `bigint`.
    #[ts(type = "number")]
    pub local_seq: i64,
    pub number: u32,
    pub title: String,
    pub review_state: ReviewState,
    pub merged_at: Option<Timestamp>,
    pub updated_at: Timestamp,
    pub labels: Vec<Label>,
    #[serde(rename = "authorLogin")]
    pub author: String,
}
