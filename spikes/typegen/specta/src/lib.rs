use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use specta::{Type, Types};
use specta_typescript::Typescript;

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReviewState {
    Pending,
    Approved,
    ChangesRequested { reason: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Label {
    pub name: String,
    pub color_hex: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub number: u32,
    pub title: String,
    pub review_state: ReviewState,
    pub merged_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
    pub labels: Vec<Label>,
    #[serde(rename = "authorLogin")]
    pub author: String,
}

/// Render the TypeScript for all registered types (one file).
pub fn render() -> String {
    let types = Types::default().register::<PullRequest>();
    Typescript::default()
        .export(&types, specta_serde::Format)
        .expect("export")
}

/// Write the same output to `path` (used by the generate binary).
pub fn export_to(path: &str) {
    let types = Types::default().register::<PullRequest>();
    Typescript::default()
        .export_to(path, &types, specta_serde::Format)
        .expect("export_to");
}
