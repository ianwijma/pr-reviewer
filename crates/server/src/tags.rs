//! Local tags (M4 spec 8), both forges: the `pr_tag` table, its routes, and the helpers the
//! inbox route uses to fill `localTags` and to filter by tag.

use std::collections::{HashMap, HashSet};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, put};
use axum::{Json, Router};
use jiff::Timestamp;
use prr_core::db::PrCacheRow;
use prr_core::model::{
    InboxResponse, PrTagsReply, RenameTagInput, RenameTagOutcome, SetTagsInput, TagTouchedReply,
    TagsReply, normalize_tags,
};

use crate::api::{ApiError, ApiResult};
use crate::review::context;
use crate::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/tags", get(get_tags))
        .route("/api/tags/{tag}", patch(rename_tag).delete(delete_tag))
        .route("/api/prs/{key}/tags", put(put_tags))
}

async fn get_tags(State(st): State<AppState>) -> ApiResult<Json<TagsReply>> {
    Ok(Json(TagsReply {
        tags: st.db.tag_counts().await?,
    }))
}

fn unknown_tag() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "notFound", "no such tag")
}

/// `PATCH /api/tags/:tag`: rename on every PR (decision 106).
async fn rename_tag(
    State(st): State<AppState>,
    Path(tag): Path<String>,
    Json(input): Json<RenameTagInput>,
) -> ApiResult<Json<TagTouchedReply>> {
    let name = normalize_tags(std::slice::from_ref(&input.name))
        .map_err(ApiError::bad_request)?
        .remove(0);
    match st.db.rename_tag(tag.trim(), &name).await? {
        RenameTagOutcome::Unknown => Err(unknown_tag()),
        RenameTagOutcome::Exists => Err(ApiError::new(
            StatusCode::CONFLICT,
            "tag_exists",
            "another tag already has this name",
        )),
        RenameTagOutcome::Done(prs) => Ok(Json(TagTouchedReply { prs })),
    }
}

/// `DELETE /api/tags/:tag`: remove from every PR.
async fn delete_tag(
    State(st): State<AppState>,
    Path(tag): Path<String>,
) -> ApiResult<Json<TagTouchedReply>> {
    match st.db.delete_tag(tag.trim()).await? {
        0 => Err(unknown_tag()),
        prs => Ok(Json(TagTouchedReply { prs })),
    }
}

async fn put_tags(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(input): Json<SetTagsInput>,
) -> ApiResult<Json<PrTagsReply>> {
    let tags = normalize_tags(&input.tags).map_err(ApiError::bad_request)?;
    // Same reach as every PR route: only PRs of a connected account.
    context(&st, &key).await?;
    st.db
        .set_pr_tags(&key, tags.clone(), Timestamp::now())
        .await?;
    Ok(Json(PrTagsReply { tags }))
}

// ---- inbox helpers ----

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if b.get(i + 1..i + 3).is_some() => {
                let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok();
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(v) => {
                        out.push(v);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Values of the repeatable `tag` query parameter, trimmed, lowercased, empty ones dropped.
pub fn wanted_tags(raw_query: Option<&str>) -> HashSet<String> {
    raw_query
        .unwrap_or_default()
        .split('&')
        .filter_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            (percent_decode(k) == "tag").then(|| percent_decode(v).trim().to_lowercase())
        })
        .filter(|t| !t.is_empty())
        .collect()
}

/// Everything the inbox needs: tags by PR key.
pub async fn load(st: &AppState) -> ApiResult<HashMap<String, Vec<String>>> {
    Ok(st.db.list_all_pr_tags().await?)
}

/// Keep the rows whose PR carries at least one of `wanted` (any-match, case-insensitive).
pub fn filter_rows(
    rows: Vec<PrCacheRow>,
    by_pr: &HashMap<String, Vec<String>>,
    wanted: &HashSet<String>,
) -> Vec<PrCacheRow> {
    rows.into_iter()
        .filter(|r| {
            by_pr
                .get(&r.pr_key)
                .is_some_and(|tags| tags.iter().any(|t| wanted.contains(&t.to_lowercase())))
        })
        .collect()
}

/// Fill `localTags` of every PR of the response.
pub fn fill(inbox: &mut InboxResponse, by_pr: &HashMap<String, Vec<String>>) {
    for pr in &mut inbox.prs {
        pr.local_tags = by_pr.get(&pr.pr_key).cloned().unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wanted_tags_reads_repeated_params() {
        let w = wanted_tags(Some("tag=Urgent&x=1&tag=needs%20review&tag=&tag=a+b"));
        assert_eq!(w.len(), 3);
        assert!(w.contains("urgent") && w.contains("needs review") && w.contains("a b"));
        assert!(wanted_tags(None).is_empty());
    }

    #[test]
    fn percent_decode_survives_bad_input() {
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("%C3%A9"), "é");
    }
}
