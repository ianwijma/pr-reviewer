//! Audit log (M3 spec 5): one `action_log` row per write attempt, and the
//! read route behind the audit screen. Rows hold short human text, never
//! tokens or full comment bodies.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use jiff::Timestamp;
use prr_core::model::PrRef;
use prr_core::write::{AuditAction, AuditQuery, AuditResult, NewAuditEntry};
use prr_forge::wire::AuditPageReply;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::api::{ApiError, ApiResult};
use crate::state::AppState;

const DEFAULT_LIMIT: u32 = 50;
const MAX_LIMIT: u32 = 200;
/// Longest error text kept in `detail`.
const MAX_DETAIL: usize = 300;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/audit", get(get_audit))
}

/// Cut `s` to at most `max` characters.
fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Write one row. A failing log write never fails the request: the forge call already ran.
pub(crate) async fn record(
    st: &AppState,
    pr: &PrRef,
    action: AuditAction,
    summary: String,
    result: AuditResult,
    detail: Option<&str>,
    url: Option<String>,
) {
    record_in(st, pr, action, summary, result, detail, url, None).await;
}

/// [`record`] with a `bulk_id`: the rows of one sequenced submit share its run id, so the
/// audit screen can list the steps of one review (M4 spec 7.1). The `forge` column comes
/// from the PR, so Bitbucket steps are logged with `forge = bitbucket`.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn record_in(
    st: &AppState,
    pr: &PrRef,
    action: AuditAction,
    summary: String,
    result: AuditResult,
    detail: Option<&str>,
    url: Option<String>,
    bulk_id: Option<String>,
) {
    let entry = NewAuditEntry {
        at: Timestamp::now(),
        forge: pr.forge.as_str().to_owned(),
        pr_key: Some(pr.pr_key()),
        repo: Some(format!("{}/{}", pr.owner, pr.repo)),
        number: Some(i64::from(pr.number)),
        action,
        summary,
        bulk_id,
        result,
        detail: detail.map(|d| clip(d, MAX_DETAIL)),
        url: url.filter(|u| !u.is_empty()),
    };
    if let Err(e) = st.db.insert_audit(entry).await {
        tracing::warn!("could not write the audit log: {e}");
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuditParams {
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    bulk_id: Option<String>,
    #[serde(default)]
    limit: Option<u32>,
    #[serde(default)]
    before: Option<i64>,
}

fn parse_enum<T: DeserializeOwned>(what: &str, raw: Option<String>) -> ApiResult<Option<T>> {
    match raw.filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => serde_json::from_value(serde_json::Value::String(s))
            .map(Some)
            .map_err(|_| ApiError::bad_request(format!("unknown {what}"))),
    }
}

async fn get_audit(
    State(st): State<AppState>,
    Query(p): Query<AuditParams>,
) -> ApiResult<Json<AuditPageReply>> {
    let q = AuditQuery {
        action: parse_enum("action", p.action)?,
        result: parse_enum("result", p.result)?,
        bulk_id: p.bulk_id.filter(|s| !s.is_empty()),
        limit: Some(p.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)),
        before: p.before,
    };
    let page = st.db.query_audit(q).await?;
    Ok(Json(AuditPageReply {
        entries: page.entries,
        total: page.total,
    }))
}
