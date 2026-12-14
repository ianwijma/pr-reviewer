//! Typed view over the `setting` table.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::ai::EngineId;
use crate::db::{Db, DbResult};
use crate::model::{DiffLayout, FileOrder, NotifyMode};

pub const DEFAULT_THEME: &str = "raycast";

const KEY_DIFF_LAYOUT: &str = "diff_layout";
const KEY_FILE_ORDER: &str = "file_order";
const KEY_DIFF_CONTINUOUS: &str = "diff_continuous";
const KEY_HIDE_NOISE: &str = "hide_noise";
const KEY_HIDE_WHITESPACE: &str = "hide_whitespace";
const KEY_THEME: &str = "theme";
const KEY_MODES: &str = "theme_modes";
const KEY_INBOX_SORT: &str = "inbox_sort";
const KEY_AI: &str = "ai";
const KEY_RISK: &str = "risk";
const KEY_CHECKOUT: &str = "checkout";
const KEY_UPDATE_CHECK: &str = "update_check";
const KEY_UPDATE_SKIPPED: &str = "update_skipped";
const KEY_NOTIFY: &str = "notify";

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
    Risk,
    Newest,
    Oldest,
    Size,
    Repo,
}

/// Chosen model per engine; none means the CLI default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct AiModels {
    #[ts(optional)]
    pub claude_code: Option<String>,
    #[ts(optional)]
    pub codex: Option<String>,
}

/// Run limits (decision 131).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct AiLimits {
    pub review_turns: u32,
    pub review_minutes: u32,
    pub chat_turns: u32,
    pub chat_minutes: u32,
}

impl Default for AiLimits {
    fn default() -> Self {
        Self {
            review_turns: 60,
            review_minutes: 20,
            chat_turns: 30,
            chat_minutes: 10,
        }
    }
}

/// Per-repo rules file switch (decision 126).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct AiRepoRules {
    pub enabled: bool,
    pub path: String,
}

/// Where one AI CLI lives (spec setup-review-ux-fixes 8). Empty = the default lookup.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct AiEngineSetup {
    /// Absolute path (`~` expanded) or a bare name on `PATH`. No shell, no aliases.
    pub binary_path: Option<String>,
    /// Passed as `CLAUDE_CONFIG_DIR` (Claude) or `CODEX_HOME` (Codex).
    pub config_dir: Option<String>,
}

/// AI settings (spec section 11), stored as one JSON value under the `ai` key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct AiSettings {
    pub engine: EngineId,
    pub models: AiModels,
    pub max_concurrent: u32,
    /// Hand a limited job to the other engine (decision 120).
    pub hand_over: bool,
    /// Claude runs with `--strict-mcp-config` (decision 130).
    pub claude_strict_mcp: bool,
    /// Run a verify pass after a review that found something (M6 spec section 6).
    pub verify: bool,
    pub limits: AiLimits,
    /// Repo key to rules file switch.
    pub rules: BTreeMap<String, AiRepoRules>,
    /// Claude Code binary and config folder.
    pub claude: AiEngineSetup,
    /// Codex binary and config folder.
    pub codex: AiEngineSetup,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            engine: EngineId::ClaudeCode,
            models: AiModels::default(),
            max_concurrent: 2,
            hand_over: false,
            claude_strict_mcp: true,
            verify: true,
            limits: AiLimits::default(),
            rules: BTreeMap::new(),
            claude: AiEngineSetup::default(),
            codex: AiEngineSetup::default(),
        }
    }
}

/// Edits of the default sensitive path list of one repo (decision 142).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct RepoRiskRules {
    /// Globs added to the defaults.
    pub add: Vec<String>,
    /// Default globs taken out.
    pub remove: Vec<String>,
}

/// Risk settings, stored as one JSON value under the `risk` key. Only user edits are
/// stored; the default list stays in code so updates apply (decision 142).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct RiskSettings {
    /// Repo key (`<forge>:<owner>/<repo>`) to its edits.
    pub repos: BTreeMap<String, RepoRiskRules>,
}

impl RiskSettings {
    /// Effective sensitive globs of a repo: defaults minus `remove`, plus `add`.
    pub fn sensitive_for(&self, repo_key: &str) -> Vec<String> {
        let mut list = crate::risk::default_sensitive();
        if let Some(rules) = self.repos.get(repo_key) {
            list.retain(|g| !rules.remove.contains(g));
            for g in &rules.add {
                if !list.contains(g) {
                    list.push(g.clone());
                }
            }
        }
        list
    }
}

/// Checkout mode settings (M8 spec section 2), stored as one JSON value under the `checkout` key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct CheckoutSettings {
    /// Off means every run is API-only.
    pub enabled: bool,
    /// Worktrees unused for this many days are removed.
    pub cleanup_days: u32,
    /// Folders scanned for local clones ("Find local clones"). User edited; empty by default.
    pub scan_roots: Vec<String>,
}

impl Default for CheckoutSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            cleanup_days: 7,
            scan_roots: Vec::new(),
        }
    }
}

/// Update check settings (decision 196). Stored under the keys `update_check` and `update_skipped`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct UpdateSettings {
    /// Look for a new release at start (on by default). Off: prr makes no request to GitHub releases.
    pub check: bool,
    /// The version the user chose to skip; a newer one is offered again. Read-only on PUT: it is set by
    /// `POST /api/update/skip`.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_version: Option<String>,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            check: true,
            skipped_version: None,
        }
    }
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
    pub file_order: FileOrder,
    pub ai: AiSettings,
    pub risk: RiskSettings,
    pub checkout: CheckoutSettings,
    pub update: UpdateSettings,
    pub notify: NotifyMode,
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
            file_order: FileOrder::default(),
            ai: AiSettings::default(),
            risk: RiskSettings::default(),
            checkout: CheckoutSettings::default(),
            update: UpdateSettings::default(),
            notify: NotifyMode::default(),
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
            file_order: get_or(db, KEY_FILE_ORDER, d.file_order).await?,
            ai: get_or(db, KEY_AI, d.ai).await?,
            risk: get_or(db, KEY_RISK, d.risk).await?,
            checkout: get_or(db, KEY_CHECKOUT, d.checkout).await?,
            update: Self::load_update(db).await?,
            notify: get_or(db, KEY_NOTIFY, d.notify).await?,
        })
    }

    pub async fn set_notify(db: &Db, mode: NotifyMode) -> DbResult<()> {
        db.set_setting(KEY_NOTIFY, &serde_json::to_value(mode)?)
            .await
    }

    pub async fn load_update(db: &Db) -> DbResult<UpdateSettings> {
        let d = UpdateSettings::default();
        Ok(UpdateSettings {
            check: get_or(db, KEY_UPDATE_CHECK, d.check).await?,
            skipped_version: get_or(db, KEY_UPDATE_SKIPPED, d.skipped_version).await?,
        })
    }

    pub async fn set_update_check(db: &Db, on: bool) -> DbResult<()> {
        db.set_setting(KEY_UPDATE_CHECK, &serde_json::json!(on))
            .await
    }

    /// Remember the version the user skipped (`None` forgets it).
    pub async fn set_update_skipped(db: &Db, version: Option<&str>) -> DbResult<()> {
        db.set_setting(KEY_UPDATE_SKIPPED, &serde_json::json!(version))
            .await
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

    pub async fn set_file_order(db: &Db, order: FileOrder) -> DbResult<()> {
        db.set_setting(KEY_FILE_ORDER, &serde_json::to_value(order)?)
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

    pub async fn set_ai(db: &Db, ai: &AiSettings) -> DbResult<()> {
        db.set_setting(KEY_AI, &serde_json::to_value(ai)?).await
    }

    pub async fn set_checkout(db: &Db, checkout: &CheckoutSettings) -> DbResult<()> {
        db.set_setting(KEY_CHECKOUT, &serde_json::to_value(checkout)?)
            .await
    }

    /// Persist the risk settings; empty per-repo edits are dropped (only edits are stored).
    pub async fn set_risk(db: &Db, risk: &RiskSettings) -> DbResult<()> {
        let mut risk = risk.clone();
        risk.repos
            .retain(|_, r| !r.add.is_empty() || !r.remove.is_empty());
        db.set_setting(KEY_RISK, &serde_json::to_value(&risk)?)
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
        assert_eq!(s.inbox_sort, InboxSort::Risk);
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
    async fn notify_defaults_and_round_trip() {
        let db = Db::open_in_memory().await.unwrap();
        assert_eq!(
            Settings::load(&db).await.unwrap().notify,
            NotifyMode::ReviewRequests
        );
        Settings::set_notify(&db, NotifyMode::AllNew).await.unwrap();
        assert_eq!(
            Settings::load(&db).await.unwrap().notify,
            NotifyMode::AllNew
        );
        Settings::set_notify(&db, NotifyMode::Off).await.unwrap();
        assert_eq!(Settings::load(&db).await.unwrap().notify, NotifyMode::Off);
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
    async fn file_order_defaults_and_round_trip() {
        let db = Db::open_in_memory().await.unwrap();
        assert_eq!(
            Settings::load(&db).await.unwrap().file_order,
            FileOrder::Concern
        );
        Settings::set_file_order(&db, FileOrder::Folder)
            .await
            .unwrap();
        assert_eq!(
            Settings::load(&db).await.unwrap().file_order,
            FileOrder::Folder
        );
    }

    #[tokio::test]
    async fn bad_value_falls_back() {
        let db = Db::open_in_memory().await.unwrap();
        db.set_setting("inbox_sort", &serde_json::json!("bogus"))
            .await
            .unwrap();
        assert_eq!(
            Settings::load(&db).await.unwrap().inbox_sort,
            InboxSort::Risk
        );
    }

    #[tokio::test]
    async fn ai_defaults_and_round_trip() {
        let db = Db::open_in_memory().await.unwrap();
        let ai = Settings::load(&db).await.unwrap().ai;
        assert_eq!(ai.engine, EngineId::ClaudeCode);
        assert_eq!(ai.models, AiModels::default());
        assert_eq!(ai.max_concurrent, 2);
        assert!(!ai.hand_over);
        assert!(ai.claude_strict_mcp);
        assert_eq!(
            ai.limits,
            AiLimits {
                review_turns: 60,
                review_minutes: 20,
                chat_turns: 30,
                chat_minutes: 10
            }
        );
        assert!(ai.rules.is_empty());

        let mut set = ai.clone();
        set.engine = EngineId::Codex;
        set.models.codex = Some("gpt-5".into());
        set.max_concurrent = 4;
        set.hand_over = true;
        set.claude_strict_mcp = false;
        set.limits.chat_minutes = 5;
        set.rules.insert(
            "gh:o/r".into(),
            AiRepoRules {
                enabled: true,
                path: ".prr/rules.md".into(),
            },
        );
        Settings::set_ai(&db, &set).await.unwrap();
        assert_eq!(Settings::load(&db).await.unwrap().ai, set);
        // other settings are untouched
        assert_eq!(Settings::load(&db).await.unwrap().theme, "raycast");
    }

    #[tokio::test]
    async fn ai_partial_value_fills_defaults() {
        let db = Db::open_in_memory().await.unwrap();
        db.set_setting(
            "ai",
            &serde_json::json!({ "engine": "codex", "limits": { "reviewTurns": 10 } }),
        )
        .await
        .unwrap();
        let ai = Settings::load(&db).await.unwrap().ai;
        assert_eq!(ai.engine, EngineId::Codex);
        assert_eq!(ai.limits.review_turns, 10);
        assert_eq!(ai.limits.review_minutes, 20);
        assert!(ai.claude_strict_mcp);
        // an old saved value without `verify` keeps the default (on)
        assert!(ai.verify);
        assert_eq!(ai.max_concurrent, 2);
        // an unknown engine falls back to the whole default
        db.set_setting("ai", &serde_json::json!({ "engine": "gpt" }))
            .await
            .unwrap();
        assert_eq!(Settings::load(&db).await.unwrap().ai, AiSettings::default());
    }

    #[tokio::test]
    async fn checkout_defaults_and_round_trip() {
        let db = Db::open_in_memory().await.unwrap();
        let c = Settings::load(&db).await.unwrap().checkout;
        assert!(c.enabled);
        assert_eq!(c.cleanup_days, 7);
        let set = CheckoutSettings {
            enabled: false,
            cleanup_days: 14,
            scan_roots: vec!["/home/u/code".into()],
        };
        Settings::set_checkout(&db, &set).await.unwrap();
        assert_eq!(Settings::load(&db).await.unwrap().checkout, set);
        db.set_setting("checkout", &serde_json::json!({ "cleanupDays": 3 }))
            .await
            .unwrap();
        let p = Settings::load(&db).await.unwrap().checkout;
        assert!(p.enabled);
        assert_eq!(p.cleanup_days, 3);
    }

    #[tokio::test]
    async fn update_settings_default_on_and_round_trip() {
        let db = Db::open_in_memory().await.unwrap();
        let u = Settings::load(&db).await.unwrap().update;
        assert!(u.check, "the check is on by default");
        assert_eq!(u.skipped_version, None);
        Settings::set_update_check(&db, false).await.unwrap();
        Settings::set_update_skipped(&db, Some("0.2.0"))
            .await
            .unwrap();
        let u = Settings::load(&db).await.unwrap().update;
        assert!(!u.check);
        assert_eq!(u.skipped_version.as_deref(), Some("0.2.0"));
        Settings::set_update_skipped(&db, None).await.unwrap();
        assert_eq!(
            Settings::load(&db).await.unwrap().update.skipped_version,
            None
        );
    }

    #[tokio::test]
    async fn risk_defaults_and_round_trip() {
        let db = Db::open_in_memory().await.unwrap();
        assert_eq!(
            Settings::load(&db).await.unwrap().risk,
            RiskSettings::default()
        );
        let mut r = RiskSettings::default();
        r.repos.insert(
            "github:o/r".into(),
            RepoRiskRules {
                add: vec!["**/*.sql".into()],
                remove: vec!["**/go.sum".into()],
            },
        );
        r.repos
            .insert("github:o/empty".into(), RepoRiskRules::default());
        Settings::set_risk(&db, &r).await.unwrap();
        let s = Settings::load(&db).await.unwrap().risk;
        assert_eq!(s.repos.len(), 1);
        let list = s.sensitive_for("github:o/r");
        assert!(list.contains(&"**/*.sql".to_owned()));
        assert!(!list.contains(&"**/go.sum".to_owned()));
        assert!(list.contains(&"**/Cargo.lock".to_owned()));
        // A repo without edits gets the defaults.
        assert_eq!(
            s.sensitive_for("github:o/x"),
            crate::risk::default_sensitive()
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
