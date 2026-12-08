//! Local metric events of the review screen (decision 21: nothing leaves the
//! machine). `POST /api/metrics/events` stores a batch in `metric_event`.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use prr_core::db::NewMetricEvent;
use prr_core::model::MetricEventIn;
use serde::Deserialize;

use crate::api::{ApiError, ApiResult};
use crate::state::AppState;

/// Most events in one request.
const MAX_EVENTS: usize = 100;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/metrics/events", post(post_events))
}

#[derive(Deserialize)]
struct Batch {
    events: Vec<MetricEventIn>,
}

fn kind_name(e: &MetricEventIn) -> String {
    serde_json::to_value(e.kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

async fn post_events(
    State(st): State<AppState>,
    Json(batch): Json<Batch>,
) -> ApiResult<StatusCode> {
    if batch.events.len() > MAX_EVENTS {
        return Err(ApiError::bad_request("at most 100 events per request"));
    }
    if batch.events.iter().any(|e| {
        e.pr_key.is_empty()
            || e.pr_key.len() > 512
            || e.path.as_ref().is_some_and(|p| p.len() > 4096)
    }) {
        return Err(ApiError::bad_request("invalid event"));
    }
    let rows: Vec<NewMetricEvent> = batch
        .events
        .iter()
        .map(|e| NewMetricEvent {
            kind: kind_name(e),
            pr_key: e.pr_key.clone(),
            visible_ms: e.visible_ms.map(|v| i64::try_from(v).unwrap_or(i64::MAX)),
            path: e.path.clone(),
            at: e.at,
        })
        .collect();
    st.db.insert_metric_events(rows).await?;
    Ok(StatusCode::NO_CONTENT)
}
