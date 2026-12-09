//! HTTP API of spec 5.4 (settings and themes live in `themes.rs`).

use std::convert::Infallible;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use jiff::Timestamp;
use prr_core::db::{Account, DbError};
use prr_core::model::{
    AccountView, AppState as AppStateDto, Forge, InboxResponse, LocalUpdate, PrSummary, RepoGroup,
    SecretStoreKind, ServerEvent, TokenTestResult, WatchedRepoView,
};
use prr_core::secrets::{SecretError, StoreKind};
use prr_forge::{ForgeAdapter, ForgeError};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

use crate::accounts::{self, AccountError};
use crate::inbox;
use crate::state::AppState;
use crate::themes;

const KEEP_ALIVE: Duration = Duration::from_secs(15);

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/state", get(get_state))
        .route("/api/accounts/github/test", post(test_account))
        .route("/api/accounts/github", post(add_account))
        .route("/api/accounts/{id}", delete(remove_account))
        .route("/api/github/repos", get(github_repos))
        .route("/api/watched-repos", get(get_watched).put(put_watched))
        .route("/api/inbox", get(get_inbox))
        .route("/api/sync", post(sync_now))
        .route("/api/prs/{key}/local", put(put_local))
        .route("/api/events", get(events))
}

// ---- errors ----

/// JSON error `{error, code}`. Messages never hold a token.
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl ApiError {
    pub(crate) fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    pub(crate) fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "badRequest", message)
    }

    fn no_account() -> Self {
        Self::new(
            StatusCode::CONFLICT,
            "noAccount",
            "no GitHub account connected",
        )
    }

    fn internal(e: impl std::fmt::Display) -> Self {
        tracing::error!("{e}");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "internal error",
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({ "error": self.message, "code": self.code })),
        )
            .into_response()
    }
}

impl From<DbError> for ApiError {
    fn from(e: DbError) -> Self {
        Self::internal(e)
    }
}

impl From<SecretError> for ApiError {
    fn from(e: SecretError) -> Self {
        Self::internal(e)
    }
}

/// What the user reads for a forge error (the response message, and the error of a failed draft).
pub(crate) fn forge_message(e: &ForgeError) -> String {
    match e {
        ForgeError::TokenPermission { .. } => "Your token lacks a permission this action needs. \
             Add it to the token on GitHub, then replace the token in Settings > Accounts."
            .to_owned(),
        ForgeError::Unsupported => "This forge does not support that action yet.".to_owned(),
        other => other.to_string(),
    }
}

impl From<ForgeError> for ApiError {
    fn from(e: ForgeError) -> Self {
        match &e {
            ForgeError::TokenInvalid => {
                Self::new(StatusCode::BAD_REQUEST, "tokenInvalid", e.to_string())
            }
            ForgeError::SsoRequired { .. } => {
                Self::new(StatusCode::FORBIDDEN, "ssoRequired", e.to_string())
            }
            ForgeError::RateLimited { .. } | ForgeError::SecondaryLimit { .. } => {
                Self::new(StatusCode::TOO_MANY_REQUESTS, "rateLimited", e.to_string())
            }
            ForgeError::Offline => Self::new(StatusCode::BAD_GATEWAY, "offline", e.to_string()),
            ForgeError::TokenPermission { .. } => {
                Self::new(StatusCode::FORBIDDEN, "tokenPermission", forge_message(&e))
            }
            ForgeError::PendingReview => {
                Self::new(StatusCode::CONFLICT, "pendingReview", e.to_string())
            }
            ForgeError::ReviewFailed { .. } => {
                Self::new(StatusCode::BAD_GATEWAY, "reviewFailed", e.to_string())
            }
            ForgeError::Unsupported => Self::new(
                StatusCode::NOT_IMPLEMENTED,
                "unsupported",
                forge_message(&e),
            ),
            _ => Self::new(StatusCode::BAD_GATEWAY, "forge", e.to_string()),
        }
    }
}

impl From<AccountError> for ApiError {
    fn from(e: AccountError) -> Self {
        match e {
            AccountError::BadToken => Self::bad_request(e.to_string()),
            AccountError::Forge(f) => f.into(),
            AccountError::Db(d) => d.into(),
            AccountError::Secret(s) => s.into(),
        }
    }
}

pub(crate) type ApiResult<T> = Result<T, ApiError>;

pub(crate) async fn current_account(st: &AppState) -> ApiResult<Account> {
    st.db
        .list_accounts()
        .await?
        .into_iter()
        .find(|a| a.forge == "github")
        .ok_or_else(ApiError::no_account)
}

/// Adapter for the stored token of `account`.
fn adapter_for(st: &AppState, account: &Account) -> ApiResult<Arc<dyn ForgeAdapter>> {
    let token = st
        .secrets
        .get(&account.keychain_ref)?
        .ok_or(ForgeError::TokenInvalid)?;
    Ok((st.adapters)(&token)?)
}

// ---- state ----

async fn get_state(State(st): State<AppState>) -> ApiResult<Json<AppStateDto>> {
    let accounts = st.db.list_accounts().await?;
    let mut watched: u32 = 0;
    for a in &accounts {
        let n = st
            .db
            .list_watched_repos(a.id)
            .await?
            .iter()
            .filter(|w| w.enabled)
            .count();
        watched = watched.saturating_add(u32::try_from(n).unwrap_or(u32::MAX));
    }
    let settings = prr_core::settings::Settings::load(&st.db).await?;
    Ok(Json(AppStateDto {
        accounts: accounts.iter().map(accounts::account_view).collect(),
        watched_repo_count: watched,
        settings: themes::to_wire(settings),
        secret_store: match st.secrets.kind() {
            StoreKind::File => SecretStoreKind::File,
            StoreKind::Keyring | StoreKind::Memory => SecretStoreKind::Keychain,
        },
        secret_warning: st.secret_warning.as_deref().map(str::to_owned),
        disclosure_note: prr_core::disclosure::DISCLOSURE_NOTE.to_owned(),
    }))
}

// ---- accounts ----

#[derive(Deserialize)]
struct TokenBody {
    token: String,
}

async fn test_account(
    State(st): State<AppState>,
    Json(body): Json<TokenBody>,
) -> ApiResult<Json<TokenTestResult>> {
    let token = accounts::clean_token(&body.token)?;
    let adapter = (st.adapters)(&token)?;
    Ok(Json(adapter.test_token().await?))
}

async fn add_account(
    State(st): State<AppState>,
    Json(body): Json<TokenBody>,
) -> ApiResult<Json<AccountView>> {
    let token = accounts::clean_token(&body.token)?;
    let adapter = (st.adapters)(&token)?;
    let (view, _) =
        accounts::connect_github(&st.db, st.secrets.as_ref(), adapter.as_ref(), &token).await?;
    st.sync.reset();
    st.sync.trigger();
    Ok(Json(view))
}

async fn remove_account(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    if !accounts::remove_account(&st.db, st.secrets.as_ref(), id).await? {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "notFound",
            "no such account",
        ));
    }
    st.sync.reset();
    Ok(StatusCode::NO_CONTENT)
}

// ---- repos ----

async fn github_repos(State(st): State<AppState>) -> ApiResult<Json<Vec<RepoGroup>>> {
    let account = current_account(&st).await?;
    let adapter = adapter_for(&st, &account)?;
    Ok(Json(adapter.list_repos().await?))
}

#[derive(Deserialize)]
struct WatchedBody {
    repos: Vec<WatchedRepoBody>,
}

#[derive(Deserialize)]
struct WatchedRepoBody {
    owner: String,
    name: String,
}

fn valid_part(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

async fn put_watched(
    State(st): State<AppState>,
    Json(body): Json<WatchedBody>,
) -> ApiResult<StatusCode> {
    let account = current_account(&st).await?;
    let mut repos: Vec<prr_core::db::NewWatchedRepo> = Vec::with_capacity(body.repos.len());
    for r in body.repos {
        if !valid_part(&r.owner) || !valid_part(&r.name) {
            return Err(ApiError::bad_request("invalid repository name"));
        }
        if !repos.iter().any(|n| n.owner == r.owner && n.repo == r.name) {
            repos.push(prr_core::db::NewWatchedRepo {
                owner: r.owner,
                repo: r.name,
                enabled: true,
            });
        }
    }
    st.db.replace_watched_repos(account.id, repos).await?;
    st.sync.trigger();
    Ok(StatusCode::NO_CONTENT)
}

async fn get_watched(State(st): State<AppState>) -> ApiResult<Json<Vec<WatchedRepoView>>> {
    let Some(account) = st
        .db
        .list_accounts()
        .await?
        .into_iter()
        .find(|a| a.forge == "github")
    else {
        return Ok(Json(Vec::new()));
    };
    let repos = st.db.list_watched_repos(account.id).await?;
    Ok(Json(
        repos
            .into_iter()
            .map(|w| WatchedRepoView {
                forge: Forge::Github,
                owner: w.owner,
                name: w.repo,
                enabled: w.enabled,
            })
            .collect(),
    ))
}

// ---- inbox ----

async fn get_inbox(State(st): State<AppState>) -> ApiResult<Json<InboxResponse>> {
    let Some(account) = st
        .db
        .list_accounts()
        .await?
        .into_iter()
        .find(|a| a.forge == "github")
    else {
        return Ok(Json(inbox::build(
            &[],
            &[],
            &st.sync.status(),
            Timestamp::now(),
        )));
    };
    let rows = st.db.list_pr_cache(account.id).await?;
    let locals = st.db.list_pr_local().await?;
    let status = st.sync.status();
    if !status.truncated.is_empty() {
        tracing::warn!(queries = ?status.truncated, "inbox search results were truncated at 1000");
    }
    Ok(Json(inbox::build(
        &rows,
        &locals,
        &status,
        Timestamp::now(),
    )))
}

async fn sync_now(State(st): State<AppState>) -> StatusCode {
    st.sync.trigger();
    StatusCode::ACCEPTED
}

// ---- local state ----

async fn put_local(
    State(st): State<AppState>,
    Path(key): Path<String>,
    Json(body): Json<LocalUpdate>,
) -> ApiResult<StatusCode> {
    let account = current_account(&st).await?;
    let row = st
        .db
        .list_pr_cache(account.id)
        .await?
        .into_iter()
        .find(|r| r.pr_key == key)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "notFound", "no such pull request"))?;
    let pr: PrSummary = serde_json::from_str(&row.summary_json).map_err(ApiError::internal)?;

    if let Some(done) = body.done {
        let sha = done.then(|| pr.head_sha.clone());
        st.db.set_done_until_sha(&key, sha).await?;
    }
    match body.snooze {
        None => {}
        Some(None) => st.db.set_snooze(&key, None, None).await?,
        Some(Some(req)) => {
            let until_update = req.until_update.unwrap_or(false);
            if req.until.is_none() && !until_update {
                return Err(ApiError::bad_request(
                    "snooze needs `until` or `untilUpdate`",
                ));
            }
            st.db
                .set_snooze(&key, req.until, until_update.then_some(pr.updated_at))
                .await?;
        }
    }
    st.sync.emit(ServerEvent::InboxChanged);
    Ok(StatusCode::NO_CONTENT)
}

// ---- events ----

/// `stream` until `stopping` turns true, the stream ends, or the client goes away.
fn until_stopping<S>(
    stream: S,
    mut stopping: tokio::sync::watch::Receiver<bool>,
) -> impl tokio_stream::Stream<Item = ServerEvent>
where
    S: tokio_stream::Stream<Item = ServerEvent> + Send + 'static,
{
    let (tx, rx) = tokio::sync::mpsc::channel(16);
    tokio::spawn(async move {
        let mut stream = Box::pin(stream);
        loop {
            tokio::select! {
                () = async { let _ = stopping.wait_for(|v| *v).await; } => break,
                () = tx.closed() => break,
                ev = stream.next() => match ev {
                    Some(ev) => {
                        if tx.send(ev).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                },
            }
        }
    });
    tokio_stream::wrappers::ReceiverStream::new(rx)
}

async fn events(
    State(st): State<AppState>,
) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    // Subscribe first so nothing between the snapshot and the stream is lost.
    let rx = st.sync.subscribe();
    let status = st.sync.status();
    let mut initial = Vec::new();
    if let Some(b) = status.banner {
        initial.push(ServerEvent::Banner {
            kind: b.kind,
            message: b.message,
            url: b.url,
        });
    }
    if let Some(budget) = status.budget {
        initial.push(ServerEvent::Budget { budget });
    }
    let live = BroadcastStream::new(rx).map(|r| match r {
        Ok(ev) => ev,
        // Missed events: tell the client to reload.
        Err(_) => ServerEvent::InboxChanged,
    });
    let events = tokio_stream::iter(initial).chain(live);
    // End the stream when shutdown starts, or the graceful drain never finishes.
    let stream = until_stopping(events, st.stopping.clone()).map(|ev| {
        let data = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".to_owned());
        Ok(Event::default().data(data))
    });
    Sse::new(stream).keep_alive(KeepAlive::new().interval(KEEP_ALIVE))
}
