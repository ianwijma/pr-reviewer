//! Update notice routes (decisions 196, 197, 198).
//!
//! The server holds no HTTP client: it cannot fetch URLs. Looking for a release, downloading,
//! verifying, replacing the binary and restarting belong to an [`Updater`] that the program
//! gives to [`crate::ServerConfig`]. This module decides what the page shows:
//!
//! - nothing when the check is switched off, the version was skipped, or the user chose "Later"
//!   (kept in memory only, so the next start asks again),
//! - the offer with Install, Skip this version and Later,
//! - after an install, the restart prompt (Restart now, Later).

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use prr_core::settings::{Settings, UpdateSettings};
use serde::Serialize;
use ts_rs::TS;

use crate::api::{ApiError, ApiResult};
use crate::state::AppState;

/// A newer release this build can install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub prerelease: bool,
    pub notes_url: String,
}

/// What the updater knows right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdaterStatus {
    /// The running version.
    pub current: String,
    /// The newest installable release found by the last check.
    pub offer: Option<Offer>,
    /// False when the binary cannot be replaced; `reason` says how to update instead.
    pub can_install: bool,
    pub reason: Option<String>,
    /// Set once a new version was installed: prr has to restart to use it.
    pub installed: Option<String>,
}

#[derive(Debug)]
pub enum UpdateError {
    /// Nothing to install (no offer, or already installed), or an install is running.
    Conflict(String),
    /// The binary's directory is not writable.
    Cannot(String),
    Failed(String),
}

impl UpdateError {
    fn into_api(self) -> ApiError {
        match self {
            Self::Conflict(m) => ApiError::new(StatusCode::CONFLICT, "updateConflict", m),
            Self::Cannot(m) => ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "updateCannot", m),
            Self::Failed(m) => ApiError::new(StatusCode::BAD_GATEWAY, "updateFailed", m),
        }
    }
}

/// Network and file work of an update, supplied by the program (`prr-cli`).
#[async_trait]
pub trait Updater: Send + Sync + 'static {
    fn status(&self) -> UpdaterStatus;
    /// Look for a release. Answers kept for 6 hours are reused unless `force`. A failure is for the log only.
    async fn check(&self, force: bool) -> Result<(), String>;
    /// Download and verify the offered version, back up the database, replace the binary.
    /// Returns the installed version.
    async fn install(
        &self,
        db: &prr_core::db::Db,
        paths: &prr_core::paths::Paths,
    ) -> Result<String, UpdateError>;
    /// Start the new binary on `port` with the same session `token`. It waits for this process to let go of the port.
    async fn restart(&self, port: u16, token: &str) -> Result<(), String>;
}

/// The updater and what the user chose to hide until the next start.
#[derive(Default)]
pub struct UpdateCtx {
    pub updater: Option<Arc<dyn Updater>>,
    /// `offer:<version>` or `restart:<version>` after "Later".
    later: Mutex<HashSet<String>>,
}

impl UpdateCtx {
    pub fn new(updater: Option<Arc<dyn Updater>>) -> Self {
        Self {
            updater,
            later: Mutex::default(),
        }
    }

    fn later_set(&self) -> HashSet<String> {
        self.later
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn push_later(&self, key: String) {
        self.later
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateAvailable {
    pub version: String,
    pub prerelease: bool,
    pub notes_url: String,
}

/// Answer of `GET /api/update`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateView {
    pub current: String,
    /// The notice to show: Install, Skip this version, Later.
    pub available: Option<UpdateAvailable>,
    /// False when this binary cannot replace itself; `reason` says how to update instead.
    pub can_install: bool,
    #[ts(optional)]
    pub reason: Option<String>,
    /// Set after an install, until the user restarts or chooses Later: the restart prompt.
    #[ts(optional)]
    pub installed: Option<String>,
}

/// What the page shows, from the updater, the settings and the "Later" choices.
pub fn compose(
    status: &UpdaterStatus,
    settings: &UpdateSettings,
    later: &HashSet<String>,
) -> UpdateView {
    let mut view = UpdateView {
        current: status.current.clone(),
        available: None,
        can_install: status.can_install,
        reason: status.reason.clone(),
        installed: None,
    };
    if let Some(v) = &status.installed {
        // The binary is already replaced: the restart prompt stays even with the check off.
        if !later.contains(&format!("restart:{v}")) {
            view.installed = Some(v.clone());
        }
        return view;
    }
    if !settings.check {
        return view;
    }
    if let Some(o) = &status.offer {
        let skipped = settings.skipped_version.as_deref() == Some(o.version.as_str());
        if !skipped && !later.contains(&format!("offer:{}", o.version)) {
            view.available = Some(UpdateAvailable {
                version: o.version.clone(),
                prerelease: o.prerelease,
                notes_url: o.notes_url.clone(),
            });
        }
    }
    view
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/update", get(get_update))
        .route("/api/update/install", post(install))
        .route("/api/update/skip", post(skip))
        .route("/api/update/later", post(later))
        .route("/api/update/restart", post(restart))
}

fn updater(st: &AppState) -> ApiResult<Arc<dyn Updater>> {
    st.update.updater.clone().ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "noUpdater",
            "this build does not update itself",
        )
    })
}

async fn view_now(st: &AppState) -> ApiResult<UpdateView> {
    let up = updater(st)?;
    let settings = Settings::load_update(&st.db).await?;
    Ok(compose(&up.status(), &settings, &st.update.later_set()))
}

async fn get_update(State(st): State<AppState>) -> ApiResult<Json<UpdateView>> {
    Ok(Json(view_now(&st).await?))
}

async fn install(State(st): State<AppState>) -> ApiResult<Json<UpdateView>> {
    let up = updater(&st)?;
    up.install(&st.db, &st.paths)
        .await
        .map_err(UpdateError::into_api)?;
    Ok(Json(view_now(&st).await?))
}

/// Skip the version on offer. A newer one is offered again.
async fn skip(State(st): State<AppState>) -> ApiResult<Json<UpdateView>> {
    let up = updater(&st)?;
    let offer = up.status().offer.ok_or_else(|| {
        ApiError::new(
            StatusCode::CONFLICT,
            "noUpdate",
            "no newer version is on offer",
        )
    })?;
    Settings::set_update_skipped(&st.db, Some(&offer.version)).await?;
    Ok(Json(view_now(&st).await?))
}

/// "Later": hide what is shown now (the offer or the restart prompt) until the next start.
async fn later(State(st): State<AppState>) -> ApiResult<Json<UpdateView>> {
    let status = updater(&st)?.status();
    if let Some(v) = status.installed {
        st.update.push_later(format!("restart:{v}"));
    } else if let Some(o) = status.offer {
        st.update.push_later(format!("offer:{}", o.version));
    }
    Ok(Json(view_now(&st).await?))
}

/// Start the new binary on this port with this session, then stop this process. The open tab
/// keeps its cookie and reconnects to the same address.
async fn restart(State(st): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let up = updater(&st)?;
    if up.status().installed.is_none() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "noUpdate",
            "no new version was installed",
        ));
    }
    up.restart(st.port, &st.token)
        .await
        .map_err(|m| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "restartFailed", m))?;
    st.shutdown.notify_one();
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// At start, in the background: look for a release when the switch is on. Silent on failure.
/// The task is returned so shutdown can stop a check that is still waiting for the network.
pub fn spawn_startup_check(st: &AppState) -> Option<tokio::task::JoinHandle<()>> {
    let up = st.update.updater.clone()?;
    let db = st.db.clone();
    Some(tokio::spawn(async move {
        let on = Settings::load_update(&db).await.is_ok_and(|u| u.check);
        // Not held across the request: the database must close when the server ends.
        drop(db);
        if !on {
            return;
        }
        if let Err(e) = up.check(false).await {
            tracing::info!("update check failed: {e}");
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(offer: Option<&str>, installed: Option<&str>) -> UpdaterStatus {
        UpdaterStatus {
            current: "0.1.0".into(),
            offer: offer.map(|v| Offer {
                version: v.into(),
                prerelease: false,
                notes_url: format!("https://example.test/{v}"),
            }),
            can_install: true,
            reason: None,
            installed: installed.map(Into::into),
        }
    }

    fn later(keys: &[&str]) -> HashSet<String> {
        keys.iter().map(|k| (*k).to_owned()).collect()
    }

    #[test]
    fn an_offer_shows_until_it_is_skipped_or_put_off() {
        let on = UpdateSettings::default();
        let v = compose(&status(Some("0.2.0"), None), &on, &later(&[]));
        assert_eq!(
            v.available.as_ref().map(|a| a.version.as_str()),
            Some("0.2.0")
        );
        // Later hides it for this run only: the set lives in memory, the next start is empty.
        let v = compose(&status(Some("0.2.0"), None), &on, &later(&["offer:0.2.0"]));
        assert!(v.available.is_none());
        // Skip is stored; a newer version is offered again.
        let skipped = UpdateSettings {
            skipped_version: Some("0.2.0".into()),
            ..UpdateSettings::default()
        };
        assert!(
            compose(&status(Some("0.2.0"), None), &skipped, &later(&[]))
                .available
                .is_none()
        );
        let v = compose(&status(Some("0.3.0"), None), &skipped, &later(&[]));
        assert_eq!(v.available.map(|a| a.version), Some("0.3.0".into()));
        // Later on 0.2.0 does not hide 0.3.0.
        let v = compose(&status(Some("0.3.0"), None), &on, &later(&["offer:0.2.0"]));
        assert!(v.available.is_some());
    }

    #[test]
    fn the_switch_off_shows_no_offer_but_keeps_the_restart_prompt() {
        let off = UpdateSettings {
            check: false,
            skipped_version: None,
        };
        assert!(
            compose(&status(Some("0.2.0"), None), &off, &later(&[]))
                .available
                .is_none()
        );
        let v = compose(&status(None, Some("0.2.0")), &off, &later(&[]));
        assert_eq!(v.installed.as_deref(), Some("0.2.0"));
        assert!(v.available.is_none());
    }

    #[test]
    fn after_an_install_the_restart_prompt_replaces_the_offer_and_later_hides_it() {
        let on = UpdateSettings::default();
        let v = compose(&status(Some("0.2.0"), Some("0.2.0")), &on, &later(&[]));
        assert_eq!(v.installed.as_deref(), Some("0.2.0"));
        assert!(v.available.is_none());
        let v = compose(
            &status(Some("0.2.0"), Some("0.2.0")),
            &on,
            &later(&["restart:0.2.0"]),
        );
        assert!(v.installed.is_none() && v.available.is_none());
    }

    #[test]
    fn a_binary_that_cannot_be_replaced_still_shows_the_offer_with_the_hint() {
        let mut s = status(Some("0.2.0"), None);
        s.can_install = false;
        s.reason = Some("prr is installed in /usr/bin".into());
        let v = compose(&s, &UpdateSettings::default(), &later(&[]));
        assert!(v.available.is_some() && !v.can_install);
        assert_eq!(v.reason.as_deref(), Some("prr is installed in /usr/bin"));
    }
}
