//! prr server: axum app, security guard, health and shutdown routes, static UI.

pub mod assets;
pub mod security;
pub mod state;
pub mod themes;

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

pub use assets::{Asset, AssetSource, static_router};
pub use state::{AppState, Extensions};

/// Startup hook that fills [`AppState::ext`].
pub type InitFn = Box<dyn FnOnce(&AppState) + Send>;

/// Everything `serve` needs.
pub struct ServerConfig {
    /// 0 picks a random free port.
    pub port: u16,
    /// Session token (32 random bytes, base64url).
    pub token: String,
    pub assets: Arc<dyn AssetSource>,
    pub paths: prr_core::paths::Paths,
    pub db: prr_core::db::Db,
    /// Called once with the state before serving, to fill [`AppState::ext`].
    pub init: Option<InitFn>,
    /// Extra routes from later tasks. They sit behind the same guard.
    pub routes: Router<AppState>,
}

impl ServerConfig {
    pub fn new(
        port: u16,
        token: String,
        assets: Arc<dyn AssetSource>,
        paths: prr_core::paths::Paths,
        db: prr_core::db::Db,
    ) -> Self {
        Self {
            port,
            token,
            assets,
            paths,
            db,
            init: None,
            routes: Router::new(),
        }
    }
}

/// Build the full app for `state`.
pub fn build_router(state: AppState, extra: Router<AppState>) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/shutdown", post(shutdown))
        .merge(themes::routes())
        .merge(extra)
        .fallback(themes::fallback)
        .layer(middleware::from_fn_with_state(state.clone(), security::guard))
        .with_state(state)
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "ok": true }))
}

async fn shutdown(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if !(security::has_valid_cookie(&headers, &st.token)
        || security::has_valid_header(&headers, &st.token))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    st.shutdown.notify_one();
    Json(serde_json::json!({ "ok": true })).into_response()
}

/// Bind 127.0.0.1 and serve until `shutdown` resolves or `POST /api/shutdown` is called.
/// Returns the bound address and the server task.
pub async fn serve(
    cfg: ServerConfig,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(SocketAddr, JoinHandle<Result<()>>)> {
    let listener = TcpListener::bind(("127.0.0.1", cfg.port))
        .await
        .context("bind 127.0.0.1")?;
    let addr = listener.local_addr()?;
    let stop = Arc::new(Notify::new());
    let state = AppState {
        port: addr.port(),
        token: cfg.token.into(),
        assets: cfg.assets,
        db: cfg.db,
        paths: Arc::new(cfg.paths),
        shutdown: stop.clone(),
        ext: Arc::new(Extensions::default()),
    };
    if let Some(init) = cfg.init {
        init(&state);
    }
    let app = build_router(state, cfg.routes);
    let handle = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                tokio::select! {
                    () = shutdown => {}
                    () = stop.notified() => {}
                }
            })
            .await
            .context("server")
    });
    tracing::info!(port = addr.port(), "listening on 127.0.0.1");
    Ok((addr, handle))
}
