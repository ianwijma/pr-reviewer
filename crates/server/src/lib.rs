//! prr server: axum app, security guard, health and shutdown routes, static UI.

pub mod accounts;
pub mod ai;
pub mod api;
pub mod assets;
pub mod audit;
pub mod bulk;
pub mod checkout;
pub mod clusters;
pub mod factory;
mod hunks;
pub mod inbox;
pub mod metrics;
pub mod metrics_watch;
pub mod notify;
pub mod pacer;
pub mod people;
pub mod review;
pub mod security;
pub mod state;
pub mod submit;
pub mod sync;
pub mod tags;
pub mod themes;
pub mod update;
pub mod write;

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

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

/// How long a graceful shutdown may take before open connections are dropped.
const SHUTDOWN_DEADLINE: Duration = Duration::from_secs(3);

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
    /// Secret store. `None` selects one from `PRR_SECRETS` and the keychain status.
    pub secrets: Option<Box<dyn prr_core::secrets::SecretStore>>,
    /// GitHub API base URL. `None` reads env `PRR_GITHUB_API_URL`, else api.github.com.
    pub github_api_url: Option<String>,
    /// Bitbucket API base URL. `None` reads env `PRR_BITBUCKET_API_URL`, else api.bitbucket.org.
    pub bitbucket_api_url: Option<String>,
    /// Replaces the adapter factory of every forge (tests).
    pub adapters: Option<factory::AdapterFactory>,
    /// Inbox poll interval.
    pub poll_interval: Duration,
    /// User cache dir for AI run contexts (`<cache>/prr/ai/runs`). `None` uses
    /// `$XDG_CACHE_HOME`, else `$HOME/.cache`, else `<config dir>/cache`.
    pub cache_dir: Option<std::path::PathBuf>,
    /// The clone `prr start` was run in, when it is a git work tree (M8 spec 4.7).
    pub detected_checkout: Option<checkout::DetectedCheckout>,
    /// Replaces the worktree manager (tests: other timeouts, thresholds, free space).
    pub worktrees: Option<checkout::WorktreeManager>,
    /// Looks for, installs and restarts into a new release. `None`: no update routes work, no check runs.
    pub updater: Option<Arc<dyn update::Updater>>,
}

/// The cache dir when the config names none.
fn default_cache_dir(paths: &prr_core::paths::Paths) -> std::path::PathBuf {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    env("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| env("HOME").map(|h| std::path::PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|| paths.dir().join("cache"))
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
            secrets: None,
            github_api_url: None,
            bitbucket_api_url: None,
            adapters: None,
            poll_interval: sync::DEFAULT_POLL_INTERVAL,
            cache_dir: None,
            detected_checkout: None,
            worktrees: None,
            updater: None,
        }
    }
}

/// Build the full app for `state`.
pub fn build_router(state: AppState, extra: Router<AppState>) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/shutdown", post(shutdown))
        .merge(themes::routes())
        .merge(api::routes())
        .merge(review::routes())
        .merge(write::routes())
        .merge(tags::routes())
        .merge(people::routes())
        .merge(audit::routes())
        .merge(clusters::routes())
        .merge(bulk::routes())
        .merge(metrics::routes())
        .merge(ai::routes::routes())
        .merge(ai::status::routes())
        .merge(checkout::routes::routes())
        .merge(update::routes())
        .merge(extra)
        .fallback(themes::fallback)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security::guard,
        ))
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

/// What to tell the user when the port cannot be bound.
fn bind_message(port: u16, e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::AddrInUse {
        format!(
            "port {port} on 127.0.0.1 is already in use by another program. \
             Stop that program, or leave the port unset so prr picks a free one"
        )
    } else {
        format!("cannot listen on 127.0.0.1:{port}: {e}")
    }
}

/// Bind 127.0.0.1 and serve until `shutdown` resolves or `POST /api/shutdown` is called.
/// Returns the bound address and the server task.
pub async fn serve(
    cfg: ServerConfig,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(SocketAddr, JoinHandle<Result<()>>)> {
    let listener = TcpListener::bind(("127.0.0.1", cfg.port))
        .await
        .map_err(|e| anyhow::anyhow!(bind_message(cfg.port, &e)))?;
    let addr = listener.local_addr()?;
    let stop = Arc::new(Notify::new());
    let (stopping_tx, stopping_rx) = tokio::sync::watch::channel(false);
    let (secrets, secret_warning): (Arc<dyn prr_core::secrets::SecretStore>, _) = match cfg.secrets
    {
        Some(s) => (Arc::from(s), None),
        None => {
            let sel = prr_core::secrets::select_store(&cfg.paths.tokens());
            (Arc::from(sel.store), sel.warning.map(Arc::<str>::from))
        }
    };
    if let Some(w) = &secret_warning {
        // The same text the app shows in its notice (stderr: stdout carries only the URL).
        tracing::warn!("no system keychain, tokens are kept in a 0600 file: {w}");
    }
    let factory = cfg.adapters.unwrap_or_else(|| {
        factory::default_factory(
            cfg.github_api_url.or_else(factory::github_api_url_from_env),
            cfg.bitbucket_api_url
                .or_else(factory::bitbucket_api_url_from_env),
        )
    });
    let adapters = factory::Adapters::new(factory);
    let sync_ctx = sync::SyncCtx::new(cfg.poll_interval);
    let scheduler = sync::spawn(
        sync_ctx.clone(),
        cfg.db.clone(),
        secrets.clone(),
        adapters.clone(),
        Arc::new(notify::OsNotifier),
        format!("http://127.0.0.1:{}", addr.port()),
    );
    let cache_dir = cfg
        .cache_dir
        .clone()
        .unwrap_or_else(|| default_cache_dir(&cfg.paths));
    let worktrees = cfg
        .worktrees
        .unwrap_or_else(|| checkout::WorktreeManager::in_cache_dir(&cache_dir));
    let ai = ai::AiCtx::with_worktrees(
        cfg.db.clone(),
        &cache_dir,
        worktrees.clone(),
        Arc::new(ai::ForgeLoader::new(
            cfg.db.clone(),
            secrets.clone(),
            adapters.clone(),
        )),
        {
            let sync = sync_ctx.clone();
            Arc::new(move |ev| sync.emit(ev))
        },
    );
    // Queued and running AI jobs of the last run become cancelled (decision 124).
    if let Err(e) = ai.start().await {
        tracing::warn!("ai restart sweep failed: {e}");
    }
    // Bulk runs of the last run stop here: `running` becomes `interrupted` and a step that was
    // `posting` becomes `unknown` (spec 4.2). Nothing runs by itself; the user checks and retries.
    match cfg.db.interrupt_bulk_runs(jiff::Timestamp::now()).await {
        Ok(n) if n.runs > 0 => {
            tracing::info!(runs = n.runs, steps = n.steps, "interrupted bulk runs");
        }
        Ok(_) => {}
        Err(e) => tracing::warn!("bulk restart sweep failed: {e}"),
    }
    // Chat context dirs idle for 7 days are deleted, now and hourly (decision 122).
    let chat_sweeper = ai::chat::spawn_sweeper(cfg.db.clone(), ai.runs_root().to_path_buf());
    // Worktrees of closed PRs and idle ones are removed: at start, hourly, after each sync cycle.
    let worktree_sweeper =
        checkout::wiring::spawn_sweeper(cfg.db.clone(), worktrees, sync_ctx.clone());
    if let Some(d) = &cfg.detected_checkout {
        tracing::info!(path = %d.toplevel.display(), "started inside a git clone; offering it for checkout mode");
    }
    let state = AppState {
        detected_checkout: cfg.detected_checkout.map(Arc::new),
        port: addr.port(),
        token: cfg.token.into(),
        assets: cfg.assets,
        db: cfg.db,
        paths: Arc::new(cfg.paths),
        shutdown: stop.clone(),
        stopping: stopping_rx.clone(),
        ext: Arc::new(Extensions::default()),
        secrets,
        secret_warning,
        adapters,
        sync: sync_ctx,
        review: Arc::default(),
        ai,
        update: Arc::new(update::UpdateCtx::new(cfg.updater)),
    };
    if let Some(init) = cfg.init {
        init(&state);
    }
    let update_check = update::spawn_startup_check(&state);
    let app = build_router(state, cfg.routes);
    let handle = tokio::spawn(async move {
        let serving = axum::serve(listener, app).with_graceful_shutdown(async move {
            tokio::select! {
                () = shutdown => {}
                () = stop.notified() => {}
            }
            // Ends the event streams, which would otherwise keep the drain waiting.
            let _ = stopping_tx.send(true);
        });
        // Graceful shutdown waits for every connection. Do not wait forever.
        let deadline = async move {
            let mut rx = stopping_rx;
            {
                let _ = rx.wait_for(|v| *v).await;
            }
            tokio::time::sleep(SHUTDOWN_DEADLINE).await;
        };
        let res = tokio::select! {
            r = serving.into_future() => r.context("server"),
            () = deadline => {
                tracing::warn!("shutdown deadline reached; dropping open connections");
                Ok(())
            }
        };
        scheduler.abort();
        chat_sweeper.abort();
        worktree_sweeper.abort();
        if let Some(c) = update_check {
            c.abort();
        }
        res
    });
    tracing::info!(port = addr.port(), "listening on 127.0.0.1");
    Ok((addr, handle))
}

#[cfg(test)]
mod bind_tests {
    use super::bind_message;

    #[tokio::test]
    async fn a_busy_port_gets_a_plain_message() {
        let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap().port();
        let err = tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .unwrap_err();
        let m = bind_message(port, &err);
        assert!(
            m.contains(&port.to_string()) && m.contains("already in use"),
            "{m}"
        );
        let other = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert!(bind_message(80, &other).starts_with("cannot listen on 127.0.0.1:80"));
    }
}
