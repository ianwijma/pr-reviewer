//! HTTP API of spec 5.4 (settings and themes live in `themes.rs`).

use std::convert::Infallible;
use std::time::Duration;

use axum::extract::{Path, Query, RawQuery, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use jiff::Timestamp;
use prr_core::db::{Account, DbError};
use prr_core::model::{
    AccountView, AppState as AppStateDto, Forge, InboxResponse, LocalUpdate, PrSummary, RepoGroup,
    RepoPage, SecretStoreKind, ServerEvent, TokenTestResult, WatchedRepoView,
};
use prr_core::secrets::{SecretError, StoreKind};
use prr_forge::{ForgeAdapter, ForgeError, forge_name};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

use crate::accounts::{self, AccountError};
use crate::factory::parse_forge;
use crate::inbox;
use crate::state::AppState;
use crate::tags;
use crate::themes;

const KEEP_ALIVE: Duration = Duration::from_secs(15);

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/state", get(get_state))
        // `{forge}` is `github` or `bitbucket`; the DELETE route reads the same segment as an id.
        .route("/api/accounts/{forge}/test", post(test_account))
        .route(
            "/api/accounts/{forge}",
            post(add_account).delete(remove_account),
        )
        .route("/api/forges/{forge}/repos", get(forge_repos))
        .route("/api/forges/{forge}/repos/page", get(forge_repos_page))
        // Alias of `/api/forges/github/repos`.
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

    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    fn no_account(forge: Forge) -> Self {
        Self::new(
            StatusCode::CONFLICT,
            "noAccount",
            format!("no {} account connected", forge_name(forge)),
        )
    }

    fn unknown_forge() -> Self {
        Self::new(StatusCode::NOT_FOUND, "notFound", "unknown forge")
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
        // Bitbucket names the scope in the message; GitHub's message is its own wording.
        ForgeError::TokenPermission { message } if message.contains(":bitbucket") => {
            accounts::missing_scope_message(message)
        }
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
            ForgeError::DiffTooLarge => Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "diffTooLarge",
                "Diff too large to show here",
            ),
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
            AccountError::BadToken | AccountError::BadEmail => Self::bad_request(e.to_string()),
            AccountError::Rejected(m) => Self::new(StatusCode::BAD_REQUEST, "tokenInvalid", m),
            AccountError::MissingScope(m) => Self::new(StatusCode::FORBIDDEN, "tokenPermission", m),
            AccountError::Forge(f) => f.into(),
            AccountError::Db(d) => d.into(),
            AccountError::Secret(s) => s.into(),
        }
    }
}

pub(crate) type ApiResult<T> = Result<T, ApiError>;

/// The connected account of `forge`, if any (one per forge, decision 95).
pub(crate) async fn find_account(st: &AppState, forge: Forge) -> ApiResult<Option<Account>> {
    Ok(st
        .db
        .list_accounts()
        .await?
        .into_iter()
        .find(|a| a.forge == forge.as_str()))
}

pub(crate) async fn account_for(st: &AppState, forge: Forge) -> ApiResult<Account> {
    find_account(st, forge)
        .await?
        .ok_or_else(|| ApiError::no_account(forge))
}

/// Adapter for the stored secret of `account`.
fn adapter_for(st: &AppState, account: &Account) -> ApiResult<Arc<dyn ForgeAdapter>> {
    Ok(st.adapters.for_account(st.secrets.as_ref(), account)?)
}

/// `{forge}` path segment: `github` or `bitbucket`.
fn forge_from_path(s: &str) -> ApiResult<Forge> {
    parse_forge(s).ok_or_else(ApiError::unknown_forge)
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

/// GitHub: `{token}`. Bitbucket: `{email, token}` (Atlassian email and API token).
#[derive(Deserialize)]
struct CredentialsBody {
    token: String,
    #[serde(default)]
    email: Option<String>,
}

/// The secret the adapter of `forge` is built from, checked.
fn secret_from(forge: Forge, body: &CredentialsBody) -> ApiResult<String> {
    Ok(match forge {
        Forge::Github => accounts::clean_token(&body.token)?,
        Forge::Bitbucket => {
            accounts::clean_bitbucket(body.email.as_deref().unwrap_or_default(), &body.token)?
                .to_json()
        }
    })
}

async fn test_account(
    State(st): State<AppState>,
    Path(forge): Path<String>,
    Json(body): Json<CredentialsBody>,
) -> ApiResult<Json<TokenTestResult>> {
    let forge = forge_from_path(&forge)?;
    let secret = secret_from(forge, &body)?;
    let adapter = st.adapters.build(forge, &secret)?;
    Ok(Json(match forge {
        Forge::Github => adapter.test_token().await?,
        Forge::Bitbucket => accounts::test_bitbucket(adapter.as_ref()).await?,
    }))
}

async fn add_account(
    State(st): State<AppState>,
    Path(forge): Path<String>,
    Json(body): Json<CredentialsBody>,
) -> ApiResult<Json<AccountView>> {
    let forge = forge_from_path(&forge)?;
    let secret = secret_from(forge, &body)?;
    let adapter = st.adapters.build(forge, &secret)?;
    let (view, _) = match forge {
        Forge::Github => {
            accounts::connect_github(&st.db, st.secrets.as_ref(), adapter.as_ref(), &secret).await?
        }
        Forge::Bitbucket => {
            let creds =
                accounts::clean_bitbucket(body.email.as_deref().unwrap_or_default(), &body.token)?;
            accounts::connect_bitbucket(&st.db, st.secrets.as_ref(), adapter.as_ref(), &creds)
                .await?
        }
    };
    st.adapters.forget(forge);
    st.sync.reset();
    st.sync.trigger();
    Ok(Json(view))
}

async fn remove_account(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let not_found = || ApiError::new(StatusCode::NOT_FOUND, "notFound", "no such account");
    let id: i64 = id.parse().map_err(|_| not_found())?;
    if !accounts::remove_account(&st.db, st.secrets.as_ref(), id).await? {
        return Err(not_found());
    }
    st.adapters.forget_all();
    // Also clears `last_error`, so no stale sync error replays on the next SSE connect.
    st.sync.reset();
    Ok(StatusCode::NO_CONTENT)
}

// ---- repos ----

async fn forge_repos(
    State(st): State<AppState>,
    Path(forge): Path<String>,
) -> ApiResult<Json<Vec<RepoGroup>>> {
    let forge = forge_from_path(&forge)?;
    let account = account_for(&st, forge).await?;
    let adapter = adapter_for(&st, &account)?;
    Ok(Json(adapter.list_repos().await?))
}

#[derive(Deserialize)]
struct RepoPageQuery {
    cursor: Option<String>,
    q: Option<String>,
}

const MAX_REPO_QUERY: usize = 100;

/// `GET /api/forges/{forge}/repos/page?cursor=&q=`: one page of the picker (decision 215).
async fn forge_repos_page(
    State(st): State<AppState>,
    Path(forge): Path<String>,
    Query(params): Query<RepoPageQuery>,
) -> ApiResult<Json<RepoPage>> {
    let forge = forge_from_path(&forge)?;
    let q = params.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    if q.is_some_and(|q| q.chars().count() > MAX_REPO_QUERY) {
        return Err(ApiError::bad_request(format!(
            "q is longer than {MAX_REPO_QUERY} characters"
        )));
    }
    let cursor = params.cursor.as_deref().filter(|c| !c.is_empty());
    let account = account_for(&st, forge).await?;
    let adapter = adapter_for(&st, &account)?;
    match adapter.list_repos_page(cursor, q).await {
        Ok(page) => Ok(Json(page)),
        Err(ForgeError::Http {
            status: 400,
            message,
        }) if message == "bad cursor" => Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "badCursor",
            "bad cursor",
        )),
        Err(e) => Err(e.into()),
    }
}

async fn github_repos(State(st): State<AppState>) -> ApiResult<Json<Vec<RepoGroup>>> {
    forge_repos(State(st), Path("github".to_owned())).await
}

/// Two shapes. With `forge` (or items without `forge`), the set of that forge (default
/// GitHub) is replaced: the old GitHub-only body. When items carry their own `forge`, the
/// sets of every connected forge are replaced, so a forge with no item ends up empty.
#[derive(Deserialize)]
struct WatchedBody {
    #[serde(default)]
    forge: Option<Forge>,
    repos: Vec<WatchedRepoBody>,
}

#[derive(Deserialize)]
struct WatchedRepoBody {
    #[serde(default)]
    forge: Option<Forge>,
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
    let all_forges = body.repos.iter().any(|r| r.forge.is_some());
    let default_forge = body.forge.unwrap_or(Forge::Github);
    // (forge, repos) in first-seen order.
    let mut sets: Vec<(Forge, Vec<prr_core::db::NewWatchedRepo>)> = Vec::new();
    for r in body.repos {
        if !valid_part(&r.owner) || !valid_part(&r.name) {
            return Err(ApiError::bad_request("invalid repository name"));
        }
        let forge = r.forge.unwrap_or(default_forge);
        let idx = match sets.iter().position(|(f, _)| *f == forge) {
            Some(i) => i,
            None => {
                sets.push((forge, Vec::new()));
                sets.len() - 1
            }
        };
        let repos = &mut sets[idx].1;
        if !repos.iter().any(|n| n.owner == r.owner && n.repo == r.name) {
            repos.push(prr_core::db::NewWatchedRepo {
                owner: r.owner,
                repo: r.name,
                enabled: true,
            });
        }
    }
    if all_forges {
        // Replace every connected forge's set; forges without an item are emptied.
        let mut targets = Vec::new();
        for account in st.db.list_accounts().await? {
            if let Some(f) = parse_forge(&account.forge) {
                targets.push((f, account));
            }
        }
        for (f, _) in &sets {
            if !targets.iter().any(|(t, _)| t == f) {
                return Err(ApiError::no_account(*f));
            }
        }
        for (f, account) in targets {
            let repos = sets
                .iter()
                .position(|(sf, _)| *sf == f)
                .map(|i| std::mem::take(&mut sets[i].1))
                .unwrap_or_default();
            st.db.replace_watched_repos(account.id, repos).await?;
        }
    } else {
        let account = account_for(&st, default_forge).await?;
        let repos = sets.pop().map(|(_, r)| r).unwrap_or_default();
        st.db.replace_watched_repos(account.id, repos).await?;
    }
    st.sync.trigger();
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct WatchedQuery {
    /// Only this forge's repos. Without it, every connected forge's.
    #[serde(default)]
    forge: Option<Forge>,
}

async fn get_watched(
    State(st): State<AppState>,
    Query(q): Query<WatchedQuery>,
) -> ApiResult<Json<Vec<WatchedRepoView>>> {
    let mut out = Vec::new();
    for account in st.db.list_accounts().await? {
        let Some(forge) = parse_forge(&account.forge) else {
            continue;
        };
        if q.forge.is_some_and(|f| f != forge) {
            continue;
        }
        for w in st.db.list_watched_repos(account.id).await? {
            out.push(WatchedRepoView {
                forge,
                owner: w.owner,
                name: w.repo,
                enabled: w.enabled,
                checkout_path: w.checkout_path,
            });
        }
    }
    Ok(Json(out))
}

// ---- inbox ----

async fn get_inbox(
    State(st): State<AppState>,
    RawQuery(query): RawQuery,
) -> ApiResult<Json<InboxResponse>> {
    // Rows of every connected forge in one inbox (decision 54: newest activity first).
    let mut rows = Vec::new();
    for account in st.db.list_accounts().await? {
        rows.extend(st.db.list_pr_cache(account.id).await?);
    }
    // Local tags (spec 8): `tag` is repeatable, any match keeps the PR.
    let tags_by_pr = tags::load(&st).await?;
    let wanted = tags::wanted_tags(query.as_deref());
    if !wanted.is_empty() {
        rows = tags::filter_rows(rows, &tags_by_pr, &wanted);
    }
    let locals = st.db.list_pr_local().await?;
    let status = st.sync.status();
    if !status.truncated.is_empty() {
        tracing::warn!(queries = ?status.truncated, "inbox search results were truncated at 1000");
    }
    let risk_settings = prr_core::settings::Settings::load(&st.db).await?.risk;
    let mut out = inbox::build_with_paths(
        &rows,
        &locals,
        &status,
        Timestamp::now(),
        &|key, head| st.review.known_paths(key, head),
        &risk_settings,
    );
    tags::fill(&mut out, &tags_by_pr);
    inbox::fill_clusters(&mut out, &st.db.cluster_badges().await?);
    Ok(Json(out))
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
    let mut found = None;
    for account in st.db.list_accounts().await? {
        found = st
            .db
            .list_pr_cache(account.id)
            .await?
            .into_iter()
            .find(|r| r.pr_key == key);
        if found.is_some() {
            break;
        }
    }
    let row = found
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
    if let Some(message) = status.last_error {
        initial.push(ServerEvent::SyncError { message });
    }
    if let Some(b) = status.banner {
        initial.push(ServerEvent::Banner {
            kind: b.kind,
            message: b.message,
            url: b.url,
            forge: Some(b.forge),
        });
    }
    // AI banners are kept by the AI service: the sync loop owns the one banner slot above.
    for (kind, message) in st.ai.banners() {
        initial.push(ServerEvent::Banner {
            kind,
            message,
            url: None,
            forge: None,
        });
    }
    for budget in status.budgets {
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
