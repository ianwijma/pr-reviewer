//! Settings, theme listing, user theme files, and the themed `index.html`.

use std::collections::HashMap;
use std::path::Path;

use axum::extract::{Path as UrlPath, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use prr_core::model::{InboxSort, Settings, ThemeInfo, ThemeList, ThemeMode};
use prr_core::settings as store;

use crate::assets::{self, IndexTheme};
use crate::state::AppState;

/// Built-in themes (ids and names match `web/src/theme/switch.ts`).
pub const BUILTIN_THEMES: [(&str, &str); 11] = [
    ("aqua", "Aqua"),
    ("arc", "Arc"),
    ("chatgpt", "ChatGPT"),
    ("cursor", "Cursor"),
    ("discord", "Discord"),
    ("gmail", "Gmail"),
    ("gnome", "GNOME"),
    ("kde", "KDE Plasma 6"),
    ("linear", "Linear"),
    ("raycast", "Raycast"),
    ("win95", "Windows 95"),
];

const USER_PREFIX: &str = "user:";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/settings", get(get_settings).put(put_settings))
        .route("/api/themes", get(list_themes))
        .route("/themes/user/{file}", get(user_theme))
}

fn internal(e: impl std::fmt::Display) -> Response {
    tracing::error!("{e}");
    (StatusCode::INTERNAL_SERVER_ERROR, "internal error\n").into_response()
}

// ---- settings ----

pub(crate) fn to_wire(s: store::Settings) -> Settings {
    Settings {
        theme: s.theme,
        modes: s
            .modes
            .into_iter()
            .map(|(k, m)| (k, mode_to_wire(m)))
            .collect::<HashMap<_, _>>(),
        sort: match s.inbox_sort {
            store::InboxSort::Risk => InboxSort::Risk,
            store::InboxSort::Newest => InboxSort::NewestActivity,
            store::InboxSort::Oldest => InboxSort::Oldest,
            store::InboxSort::Size => InboxSort::Size,
            store::InboxSort::Repo => InboxSort::Repo,
        },
        diff_layout: s.diff_layout,
        diff_continuous: s.diff_continuous,
        hide_noise: s.hide_noise,
        hide_whitespace: s.hide_whitespace,
        file_order: s.file_order,
        ai: Some(s.ai),
        risk: Some(s.risk),
        risk_defaults: Some(prr_core::risk::default_sensitive()),
        checkout: Some(s.checkout),
        update: Some(s.update),
        notify: Some(s.notify),
    }
}

/// Most added (and most removed) globs per repo, and most `/` segments per glob (F5).
const MAX_GLOBS_PER_REPO: usize = 100;
const MAX_GLOB_SEGMENTS: usize = 16;

/// Bounds of the risk settings a client may save (spec 10.2).
fn valid_risk(risk: &store::RiskSettings) -> bool {
    let glob = |g: &String| {
        !g.trim().is_empty() && g.len() <= 255 && g.split('/').count() <= MAX_GLOB_SEGMENTS
    };
    risk.repos.len() <= 1000
        && risk.repos.iter().all(|(k, r)| {
            k.len() <= 255
                && r.add.len() <= MAX_GLOBS_PER_REPO
                && r.remove.len() <= MAX_GLOBS_PER_REPO
                && r.add.iter().all(glob)
                && r.remove.iter().all(glob)
        })
}

/// Bounds of the AI settings a client may save (spec 11).
/// At most 50 roots, each short, without NUL, absolute after `~/` expansion.
fn valid_scan_roots(roots: &[String]) -> bool {
    roots.len() <= 50
        && roots.iter().all(|r| {
            r.len() <= 4096
                && !r.contains('\0')
                && (r.trim().is_empty() || crate::checkout::discover::expand_home(r).is_absolute())
        })
}

fn valid_ai(ai: &store::AiSettings) -> bool {
    let l = &ai.limits;
    (1..=8).contains(&ai.max_concurrent)
        && [
            l.review_turns,
            l.review_minutes,
            l.chat_turns,
            l.chat_minutes,
        ]
        .iter()
        .all(|v| (1..=10_000).contains(v))
        && ai
            .models
            .claude_code
            .iter()
            .chain(ai.models.codex.iter())
            .all(|m| m.len() <= 255)
        && [&ai.claude, &ai.codex].iter().all(|s| {
            s.binary_path
                .iter()
                .chain(s.config_dir.iter())
                .all(|p| p.len() <= 4096)
                && prr_ai::detect::validate_setup(&prr_ai::types::EngineSetup {
                    binary: s.binary_path.clone(),
                    config_dir: s.config_dir.clone(),
                })
                .is_ok()
        })
        && ai
            .rules
            .iter()
            .all(|(k, r)| k.len() <= 255 && r.path.len() <= 1024)
}

fn mode_to_wire(m: store::ThemeMode) -> ThemeMode {
    match m {
        store::ThemeMode::Light => ThemeMode::Light,
        store::ThemeMode::Dark => ThemeMode::Dark,
        store::ThemeMode::System => ThemeMode::System,
    }
}

fn mode_to_store(m: ThemeMode) -> store::ThemeMode {
    match m {
        ThemeMode::Light => store::ThemeMode::Light,
        ThemeMode::Dark => store::ThemeMode::Dark,
        ThemeMode::System => store::ThemeMode::System,
    }
}

async fn get_settings(State(st): State<AppState>) -> Response {
    match store::Settings::load(&st.db).await {
        Ok(s) => Json(to_wire(s)).into_response(),
        Err(e) => internal(e),
    }
}

async fn put_settings(State(st): State<AppState>, Json(body): Json<Settings>) -> Response {
    if body.theme.is_empty() || body.theme.len() > 255 || body.modes.keys().any(|k| k.len() > 255) {
        return (StatusCode::BAD_REQUEST, "invalid settings\n").into_response();
    }
    if body.ai.as_ref().is_some_and(|ai| !valid_ai(ai)) {
        return (StatusCode::BAD_REQUEST, "invalid AI settings\n").into_response();
    }
    if body.risk.as_ref().is_some_and(|r| !valid_risk(r)) {
        return (StatusCode::BAD_REQUEST, "invalid risk settings\n").into_response();
    }
    if body
        .checkout
        .as_ref()
        .is_some_and(|c| !(1..=365).contains(&c.cleanup_days) || !valid_scan_roots(&c.scan_roots))
    {
        return (StatusCode::BAD_REQUEST, "invalid checkout settings\n").into_response();
    }
    let sort = match body.sort {
        InboxSort::Risk => store::InboxSort::Risk,
        InboxSort::NewestActivity => store::InboxSort::Newest,
        InboxSort::Oldest => store::InboxSort::Oldest,
        InboxSort::Size => store::InboxSort::Size,
        InboxSort::Repo => store::InboxSort::Repo,
    };
    let saved = async {
        store::Settings::set_theme(&st.db, &body.theme).await?;
        for (theme, mode) in &body.modes {
            store::Settings::set_mode(&st.db, theme, mode_to_store(*mode)).await?;
        }
        store::Settings::set_inbox_sort(&st.db, sort).await?;
        store::Settings::set_diff_view(
            &st.db,
            body.diff_layout,
            body.diff_continuous,
            body.hide_noise,
            body.hide_whitespace,
        )
        .await?;
        store::Settings::set_file_order(&st.db, body.file_order).await?;
        if let Some(ai) = &body.ai {
            store::Settings::set_ai(&st.db, ai).await?;
        }
        if let Some(risk) = &body.risk {
            store::Settings::set_risk(&st.db, risk).await?;
        }
        if let Some(checkout) = &body.checkout {
            store::Settings::set_checkout(&st.db, checkout).await?;
        }
        // Only the switch: the skipped version is set by `POST /api/update/skip`, never by a PUT.
        if let Some(update) = &body.update {
            store::Settings::set_update_check(&st.db, update.check).await?;
        }
        if let Some(mode) = body.notify {
            store::Settings::set_notify(&st.db, mode).await?;
        }
        store::Settings::load(&st.db).await
    }
    .await;
    match saved {
        Ok(s) => {
            if body.ai.is_some() {
                st.ai.settings_saved().await;
            }
            Json(to_wire(s)).into_response()
        }
        Err(e) => internal(e),
    }
}

// ---- user theme files ----

/// `^[A-Za-z0-9._ -]+\.css$`, a non-empty stem, and no `..`.
pub fn valid_theme_file(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".css") else {
        return false;
    };
    !stem.is_empty()
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b' ' | b'-'))
}

/// Regular files directly in the themes dir with a valid name, sorted by name.
fn scan_user_themes(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<String> = rd
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| valid_theme_file(n) && dir.join(n).is_file())
        .collect();
    files.sort();
    files
}

async fn list_themes(State(st): State<AppState>) -> Response {
    let dir = st.paths.themes();
    let files = tokio::task::spawn_blocking({
        let dir = dir.clone();
        move || scan_user_themes(&dir)
    })
    .await
    .unwrap_or_default();
    let mut themes: Vec<ThemeInfo> = BUILTIN_THEMES
        .iter()
        .map(|(id, name)| ThemeInfo {
            id: (*id).to_owned(),
            name: (*name).to_owned(),
            builtin: true,
            file: None,
        })
        .collect();
    themes.extend(files.into_iter().map(|f| ThemeInfo {
        id: format!("{USER_PREFIX}{f}"),
        name: f.strip_suffix(".css").unwrap_or(&f).to_owned(),
        builtin: false,
        file: Some(f),
    }));
    Json(ThemeList {
        themes,
        user_folder: display_path(&dir, std::env::var_os("HOME").as_deref().map(Path::new)),
    })
    .into_response()
}

/// Show a path under the home directory as `~/...` (display only).
fn display_path(dir: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| dir.strip_prefix(h).ok()) {
        Some(rest) if !rest.as_os_str().is_empty() => format!("~/{}", rest.to_string_lossy()),
        _ => dir.to_string_lossy().into_owned(),
    }
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod display_path_tests {
    use super::display_path;
    use std::path::Path;

    #[test]
    fn shortens_paths_under_home() {
        let home = Path::new("/home/u");
        assert_eq!(
            display_path(Path::new("/home/u/.config/prr/themes"), Some(home)),
            "~/.config/prr/themes"
        );
        assert_eq!(
            display_path(Path::new("/srv/prr/themes"), Some(home)),
            "/srv/prr/themes"
        );
        assert_eq!(
            display_path(Path::new("/home/u2/x"), Some(home)),
            "/home/u2/x"
        );
        assert_eq!(display_path(Path::new("/a/b"), None), "/a/b");
    }
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "not found\n").into_response()
}

/// Read `<themes>/<file>`, only when it resolves to a regular file directly in the themes dir.
fn read_user_theme(dir: &Path, file: &str) -> Option<Vec<u8>> {
    if !valid_theme_file(file) {
        return None;
    }
    let root = dir.canonicalize().ok()?;
    let path = root.join(file).canonicalize().ok()?;
    if path.parent()? != root || !path.is_file() {
        return None;
    }
    std::fs::read(path).ok()
}

async fn user_theme(State(st): State<AppState>, UrlPath(file): UrlPath<String>) -> Response {
    let dir = st.paths.themes();
    let body = tokio::task::spawn_blocking(move || read_user_theme(&dir, &file))
        .await
        .ok()
        .flatten();
    let Some(body) = body else {
        return not_found();
    };
    let mut res = body.into_response();
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/css; charset=utf-8"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    res
}

// ---- static fallback with the themed index.html ----

/// Percent-encode the spaces a theme file name may contain.
fn href_for(id: &str) -> String {
    match id.strip_prefix(USER_PREFIX) {
        Some(file) => format!("/themes/user/{}", file.replace(' ', "%20")),
        None => format!("/themes/{id}.css"),
    }
}

/// The theme to bake into `index.html`: the saved one, or raycast when it is unknown or missing.
async fn index_theme(st: &AppState) -> IndexTheme {
    let settings = store::Settings::load(&st.db).await.unwrap_or_default();
    let known = match settings.theme.strip_prefix(USER_PREFIX) {
        Some(file) => {
            valid_theme_file(file) && {
                let dir = st.paths.themes();
                let file = file.to_owned();
                tokio::task::spawn_blocking(move || read_user_theme(&dir, &file).is_some())
                    .await
                    .unwrap_or(false)
            }
        }
        None => BUILTIN_THEMES.iter().any(|(id, _)| *id == settings.theme),
    };
    let id = if known {
        settings.theme.clone()
    } else {
        store::DEFAULT_THEME.to_owned()
    };
    let mode = match settings.mode_for(&id) {
        store::ThemeMode::Light => Some("light"),
        store::ThemeMode::Dark => Some("dark"),
        store::ThemeMode::System => None,
    };
    IndexTheme {
        href: href_for(&id),
        id,
        mode,
    }
}

pub async fn fallback(State(st): State<AppState>, uri: Uri, headers: HeaderMap) -> Response {
    let theme = if assets::wants_index(uri.path()) {
        Some(index_theme(&st).await)
    } else {
        None
    };
    assets::respond(st.assets.as_ref(), &uri, &headers, theme.as_ref())
}
