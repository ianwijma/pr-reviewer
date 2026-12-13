//! HTTP API of checkout mode (M8 spec 4.5, 4.6, 4.9).

use std::path::{Path as FsPath, PathBuf};

use axum::extract::{Path, State};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use prr_core::settings::Settings;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::api::{ApiError, ApiResult};
use crate::review::parse_pr_key;
use crate::state::AppState;

use super::git::{Git, GitError, Kind};
use super::remote::{find_matching_remote, parse_remote_url};
use super::wiring::{all_watched, precheck, reason_no_path, reason_off};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/prs/{key}/checkout", get(pr_checkout))
        .route("/api/checkout/repos", get(list_repos))
        .route("/api/checkout/discover", post(super::discover::discover))
        .route("/api/fs/dirs", get(super::discover::fs_dirs))
        .route("/api/watched-repos/{id}/checkout-path", put(put_path))
        .route("/api/worktrees", get(usage).delete(clear))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum CheckoutMode {
    Checkout,
    Api,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CheckoutStatus {
    pub mode: CheckoutMode,
    pub reason: Option<String>,
    pub sparse: bool,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CheckoutRepo {
    #[ts(type = "number")]
    pub repo_id: i64,
    pub forge: String,
    pub owner: String,
    pub repo: String,
    pub checkout_path: Option<String>,
    pub detected_path: Option<String>,
    pub mode: CheckoutMode,
    pub reason: Option<String>,
    pub sparse: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CheckoutPathBody {
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WorktreesUsage {
    #[ts(type = "number")]
    pub count: u64,
    #[ts(type = "number")]
    pub bytes: u64,
    pub root: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WorktreesCleared {
    #[ts(type = "number")]
    pub removed: u64,
    #[ts(type = "number")]
    pub skipped_in_use: u64,
    #[ts(type = "number")]
    pub bytes_freed: u64,
}

/// The git work tree around `path` when it is a clone of `host/owner/repo`; else the reason.
/// Local git calls only (no fetch).
pub async fn validate_clone(
    git: &Git,
    path: &FsPath,
    host: &str,
    owner: &str,
    repo: &str,
) -> Result<PathBuf, String> {
    let not_repo = || format!("checkout path {} is not a git repository", path.display());
    if !path.is_dir() {
        return Err(not_repo());
    }
    let top = match git
        .run(path, &["rev-parse", "--show-toplevel"], Kind::Normal)
        .await
    {
        Ok(out) if !out.trim().is_empty() => PathBuf::from(out.trim()),
        Err(e @ (GitError::NotFound | GitError::Timeout(_))) => return Err(e.to_string()),
        _ => return Err(not_repo()),
    };
    if find_matching_remote(git, &top, host, owner, repo)
        .await
        .is_none()
    {
        return Err(format!(
            "no remote in {} matches {host}/{owner}/{repo}",
            path.display()
        ));
    }
    Ok(top)
}

fn status(
    mode: CheckoutMode,
    reason: Option<String>,
    sparse: bool,
    path: Option<String>,
) -> CheckoutStatus {
    CheckoutStatus {
        mode,
        reason,
        sparse,
        path,
    }
}

async fn pr_checkout(
    State(st): State<AppState>,
    Path(key): Path<String>,
) -> ApiResult<Json<CheckoutStatus>> {
    let pr = parse_pr_key(&key).ok_or_else(|| ApiError::bad_request("invalid pull request key"))?;
    let wt = st.ai.worktrees();
    let path = match precheck(&st.db, &pr).await {
        Ok(p) => p,
        Err(reason) => {
            // The path may be set while the switch is off.
            let set = crate::checkout::wiring::watched_repo_for(&st.db, &pr)
                .await
                .and_then(|w| w.checkout_path);
            return Ok(Json(status(CheckoutMode::Api, Some(reason), false, set)));
        }
    };
    let shown = Some(path.to_string_lossy().into_owned());
    // A recorded runtime reason wins, also over an old worktree (the last run went API-only).
    if let Some(reason) = wt.reason(&key) {
        return Ok(Json(status(CheckoutMode::Api, Some(reason), false, shown)));
    }
    if wt.exists(&key) {
        return Ok(Json(status(
            CheckoutMode::Checkout,
            None,
            wt.is_sparse(&key),
            shown,
        )));
    }
    match validate_clone(wt.git(), &path, &pr.host, &pr.owner, &pr.repo).await {
        Ok(_) => Ok(Json(status(CheckoutMode::Checkout, None, false, shown))),
        Err(reason) => Ok(Json(status(CheckoutMode::Api, Some(reason), false, shown))),
    }
}

async fn list_repos(State(st): State<AppState>) -> ApiResult<Json<Vec<CheckoutRepo>>> {
    let enabled = Settings::load(&st.db)
        .await
        .map(|s| s.checkout.enabled)
        .unwrap_or(true);
    let wt = st.ai.worktrees();
    let mut out = Vec::new();
    for m in all_watched(&st.db).await {
        let w = m.repo;
        let path = w.checkout_path.clone().filter(|p| !p.trim().is_empty());
        let detected_path = match (&path, &st.detected_checkout) {
            (None, Some(d)) => {
                let want = (
                    m.host.to_ascii_lowercase(),
                    w.owner.to_ascii_lowercase(),
                    w.repo.to_ascii_lowercase(),
                );
                d.remotes
                    .iter()
                    .any(|(_, url)| parse_remote_url(url).as_ref() == Some(&want))
                    .then(|| d.toplevel.to_string_lossy().into_owned())
            }
            _ => None,
        };
        let (mode, reason) = if !enabled {
            (CheckoutMode::Api, Some(reason_off()))
        } else if let Some(p) = &path {
            match validate_clone(wt.git(), FsPath::new(p), &m.host, &w.owner, &w.repo).await {
                Ok(_) => (CheckoutMode::Checkout, None),
                Err(r) => (CheckoutMode::Api, Some(r)),
            }
        } else {
            (CheckoutMode::Api, Some(reason_no_path(&w.owner, &w.repo)))
        };
        let repo_key = format!("{}:{}/{}/{}", m.forge, m.host, w.owner, w.repo);
        out.push(CheckoutRepo {
            repo_id: w.id,
            forge: m.forge,
            owner: w.owner,
            repo: w.repo,
            checkout_path: path,
            detected_path,
            mode,
            reason,
            sparse: wt.any_sparse(&repo_key),
        });
    }
    Ok(Json(out))
}

async fn put_path(
    State(st): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<CheckoutPathBody>,
) -> ApiResult<Json<CheckoutPathBody>> {
    let Some(m) = all_watched(&st.db)
        .await
        .into_iter()
        .find(|m| m.repo.id == id)
    else {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "notFound",
            "unknown repository",
        ));
    };
    let stored = match body.path.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(p) => {
            if p.contains('\0') || !FsPath::new(p).is_absolute() {
                return Err(ApiError::bad_request(
                    "checkout path must be an absolute path",
                ));
            }
            let top = validate_clone(
                st.ai.worktrees().git(),
                FsPath::new(p),
                &m.host,
                &m.repo.owner,
                &m.repo.repo,
            )
            .await
            .map_err(ApiError::bad_request)?;
            Some(top.to_string_lossy().into_owned())
        }
    };
    st.db.set_checkout_path(id, stored.as_deref()).await?;
    // Earlier failures were for the old path: the next run (or the cheap check) decides again.
    st.ai.worktrees().forget_reasons(&format!(
        "{}:{}/{}/{}",
        m.forge, m.host, m.repo.owner, m.repo.repo
    ));
    Ok(Json(CheckoutPathBody { path: stored }))
}

async fn usage(State(st): State<AppState>) -> Json<WorktreesUsage> {
    let wt = st.ai.worktrees().clone();
    // Walks the cache dir: off the async threads.
    let u = tokio::task::spawn_blocking(move || wt.usage()).await.ok();
    let wt = st.ai.worktrees();
    Json(match u {
        Some(u) => WorktreesUsage {
            count: u.count as u64,
            bytes: u.bytes,
            root: u.root.to_string_lossy().into_owned(),
        },
        None => WorktreesUsage {
            count: 0,
            bytes: 0,
            root: wt.root().to_string_lossy().into_owned(),
        },
    })
}

async fn clear(State(st): State<AppState>) -> Json<WorktreesCleared> {
    let s = st.ai.worktrees().clear_all().await;
    Json(WorktreesCleared {
        removed: s.removed as u64,
        skipped_in_use: s.skipped_in_use as u64,
        bytes_freed: s.bytes_freed,
    })
}
