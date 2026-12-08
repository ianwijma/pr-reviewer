//! Typed view over the `setting` table.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::db::{Db, DbResult};
use crate::model::DiffLayout;

pub const DEFAULT_THEME: &str = "raycast";

const KEY_DIFF_LAYOUT: &str = "diff_layout";
const KEY_DIFF_CONTINUOUS: &str = "diff_continuous";
const KEY_HIDE_NOISE: &str = "hide_noise";
const KEY_HIDE_WHITESPACE: &str = "hide_whitespace";
const KEY_THEME: &str = "theme";
const KEY_MODES: &str = "theme_modes";
const KEY_INBOX_SORT: &str = "inbox_sort";

/// Light/dark choice per theme (decision 78).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Light,
    Dark,
    #[default]
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InboxSort {
    #[default]
    Newest,
    Oldest,
    Size,
    Repo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub theme: String,
    /// Theme id to mode; a theme without an entry means `system`.
    pub modes: BTreeMap<String, ThemeMode>,
    pub inbox_sort: InboxSort,
    pub diff_layout: DiffLayout,
    pub diff_continuous: bool,
    pub hide_noise: bool,
    pub hide_whitespace: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: DEFAULT_THEME.to_owned(),
            modes: BTreeMap::new(),
            inbox_sort: InboxSort::default(),
            diff_layout: DiffLayout::default(),
            diff_continuous: false,
            hide_noise: true,
            hide_whitespace: false,
        }
    }
}

impl Settings {
    pub fn mode_for(&self, theme: &str) -> ThemeMode {
        self.modes.get(theme).copied().unwrap_or_default()
    }

    /// Load all settings; missing or unreadable values fall back to defaults.
    pub async fn load(db: &Db) -> DbResult<Self> {
        let d = Self::default();
        Ok(Self {
            theme: get_or(db, KEY_THEME, d.theme).await?,
            modes: get_or(db, KEY_MODES, d.modes).await?,
            inbox_sort: get_or(db, KEY_INBOX_SORT, d.inbox_sort).await?,
            diff_layout: get_or(db, KEY_DIFF_LAYOUT, d.diff_layout).await?,
            diff_continuous: get_or(db, KEY_DIFF_CONTINUOUS, d.diff_continuous).await?,
            hide_noise: get_or(db, KEY_HIDE_NOISE, d.hide_noise).await?,
            hide_whitespace: get_or(db, KEY_HIDE_WHITESPACE, d.hide_whitespace).await?,
        })
    }

    /// Persist the four diff view settings.
    pub async fn set_diff_view(
        db: &Db,
        layout: DiffLayout,
        continuous: bool,
        hide_noise: bool,
        hide_whitespace: bool,
    ) -> DbResult<()> {
        db.set_setting(KEY_DIFF_LAYOUT, &serde_json::to_value(layout)?)
            .await?;
        db.set_setting(KEY_DIFF_CONTINUOUS, &serde_json::json!(continuous))
            .await?;
        db.set_setting(KEY_HIDE_NOISE, &serde_json::json!(hide_noise))
            .await?;
        db.set_setting(KEY_HIDE_WHITESPACE, &serde_json::json!(hide_whitespace))
            .await
    }

    pub async fn set_theme(db: &Db, theme: &str) -> DbResult<()> {
        db.set_setting(KEY_THEME, &serde_json::json!(theme)).await
    }

    pub async fn set_mode(db: &Db, theme: &str, mode: ThemeMode) -> DbResult<()> {
        let mut s = Self::load(db).await?;
        s.modes.insert(theme.to_owned(), mode);
        db.set_setting(KEY_MODES, &serde_json::to_value(&s.modes)?)
            .await
    }

    pub async fn set_inbox_sort(db: &Db, sort: InboxSort) -> DbResult<()> {
        db.set_setting(KEY_INBOX_SORT, &serde_json::to_value(sort)?)
            .await
    }
}

async fn get_or<T: serde::de::DeserializeOwned>(db: &Db, key: &str, default: T) -> DbResult<T> {
    Ok(db
        .get_setting(key)
        .await?
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or(default))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn defaults() {
        let db = Db::open_in_memory().await.unwrap();
        let s = Settings::load(&db).await.unwrap();
        assert_eq!(s.theme, "raycast");
        assert!(s.modes.is_empty());
        assert_eq!(s.mode_for("raycast"), ThemeMode::System);
        assert_eq!(s.inbox_sort, InboxSort::Newest);
    }

    #[tokio::test]
    async fn round_trip() {
        let db = Db::open_in_memory().await.unwrap();
        Settings::set_theme(&db, "github").await.unwrap();
        Settings::set_mode(&db, "github", ThemeMode::Dark)
            .await
            .unwrap();
        Settings::set_mode(&db, "raycast", ThemeMode::Light)
            .await
            .unwrap();
        Settings::set_inbox_sort(&db, InboxSort::Size)
            .await
            .unwrap();
        let s = Settings::load(&db).await.unwrap();
        assert_eq!(s.theme, "github");
        assert_eq!(s.mode_for("github"), ThemeMode::Dark);
        assert_eq!(s.mode_for("raycast"), ThemeMode::Light);
        assert_eq!(s.mode_for("other"), ThemeMode::System);
        assert_eq!(s.inbox_sort, InboxSort::Size);
    }

    #[tokio::test]
    async fn diff_view_defaults_and_round_trip() {
        let db = Db::open_in_memory().await.unwrap();
        let s = Settings::load(&db).await.unwrap();
        assert_eq!(s.diff_layout, DiffLayout::Unified);
        assert!(!s.diff_continuous && s.hide_noise && !s.hide_whitespace);
        Settings::set_diff_view(&db, DiffLayout::Split, true, false, true)
            .await
            .unwrap();
        let s = Settings::load(&db).await.unwrap();
        assert_eq!(s.diff_layout, DiffLayout::Split);
        assert!(s.diff_continuous && !s.hide_noise && s.hide_whitespace);
    }

    #[tokio::test]
    async fn bad_value_falls_back() {
        let db = Db::open_in_memory().await.unwrap();
        db.set_setting("inbox_sort", &serde_json::json!("bogus"))
            .await
            .unwrap();
        assert_eq!(
            Settings::load(&db).await.unwrap().inbox_sort,
            InboxSort::Newest
        );
    }

    #[test]
    fn wire_names() {
        assert_eq!(
            serde_json::to_string(&ThemeMode::System).unwrap(),
            "\"system\""
        );
        assert_eq!(serde_json::to_string(&InboxSort::Repo).unwrap(), "\"repo\"");
    }
}
