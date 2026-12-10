//! `GET /api/ai/pr-status`: the latest AI review state of every PR, one row per PR
//! (inbox AI column, PR header chip; M5 fix C4).

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use prr_core::ai_status::PrAiStatus;

use crate::api::ApiResult;
use crate::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/ai/pr-status", get(pr_status))
}

async fn pr_status(State(st): State<AppState>) -> ApiResult<Json<Vec<PrAiStatus>>> {
    Ok(Json(st.db.pr_ai_status().await?))
}
