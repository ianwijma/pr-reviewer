//! Local metric events of the review screen (decision 21: nothing leaves the
//! machine). `POST /api/metrics/events` stores a batch in `metric_event`.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use jiff::{SignedDuration, Timestamp};
use prr_core::db::NewMetricEvent;
use prr_core::metrics::{MetricPrSeen, MetricsFilter, MetricsReport, build_report};
use prr_core::model::{MetricEventIn, MetricKind};
use serde::Deserialize;

use crate::api::{ApiError, ApiResult};
use crate::state::AppState;

/// Most events in one request.
const MAX_EVENTS: usize = 100;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/metrics/events", post(post_events))
        .route("/api/metrics", get(get_metrics))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MetricsParams {
    /// 7, 30 or 90; default 30.
    #[serde(default)]
    days: Option<u32>,
    /// `github` or `bitbucket`.
    #[serde(default)]
    forge: Option<String>,
    /// `host/owner/repo`.
    #[serde(default)]
    repo: Option<String>,
}

/// `GET /api/metrics?days=&forge=&repo=` (M9 spec 4.5).
async fn get_metrics(
    State(st): State<AppState>,
    Query(p): Query<MetricsParams>,
) -> ApiResult<Json<MetricsReport>> {
    let days = p.days.unwrap_or(30);
    if !matches!(days, 7 | 30 | 90) {
        return Err(ApiError::bad_request("days must be 7, 30 or 90"));
    }
    let forge = p.forge.filter(|s| !s.is_empty());
    if forge
        .as_deref()
        .is_some_and(|f| !matches!(f, "github" | "bitbucket"))
    {
        return Err(ApiError::bad_request("unknown forge"));
    }
    let filter = MetricsFilter {
        days,
        forge,
        repo: p.repo.filter(|s| !s.is_empty()),
    };
    let now = Timestamp::now();
    // Two periods: this one and the one before it.
    let since = now
        .checked_sub(SignedDuration::from_hours(24 * 2 * i64::from(days)))
        .unwrap_or(now);
    let input = st.db.metrics_input(since).await?;
    Ok(Json(build_report(&input, &filter, now)))
}

/// An `open` event makes sure the PR is known to the metrics and fills in its size from the
/// cached inbox summary (best effort).
async fn note_opened(st: &AppState, keys: &[&str]) {
    for key in keys {
        let row = match st.db.cached_summary(key).await {
            Ok(Some(s)) => Some(MetricPrSeen::from_summary(&s, None)),
            _ => MetricPrSeen::from_key(key),
        };
        if let Some(row) = row
            && let Err(e) = st.db.upsert_metric_prs(vec![row]).await
        {
            tracing::warn!("metrics: cannot note opened PR: {e}");
        }
    }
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
    let mut opened: Vec<&str> = batch
        .events
        .iter()
        .filter(|e| e.kind == MetricKind::Open)
        .map(|e| e.pr_key.as_str())
        .collect();
    opened.sort_unstable();
    opened.dedup();
    note_opened(&st, &opened).await;
    Ok(StatusCode::NO_CONTENT)
}
