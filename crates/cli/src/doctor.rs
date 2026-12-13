//! `prr doctor`: a table of setup checks. Never prints a token.

use std::fmt::Write as _;

use anyhow::Result;
use prr_ai::{Detect, EngineId};
use prr_bitbucket::BitbucketClient;
use prr_core::model::{BudgetLevel, Forge, RateBudget, TokenTestResult};
use prr_core::secrets::{SecretStore, StoreKind};
use prr_forge::ForgeError;
use prr_server::accounts::{self, AccountError};
use prr_server::factory::{BitbucketSecret, bitbucket_api_url_from_env, default_factory};
use prr_server::sync::{github_api_url_from_env, github_factory};

use crate::live;

pub const LIVE_ENV: &str = "PRR_LIVE_GITHUB_TOKEN";
pub const LIVE_REPO_ENV: &str = "PRR_LIVE_REPO";
pub const DEFAULT_LIVE_REPO: &str = "ianwijma/prr-sandbox";
pub const LIVE_BB_EMAIL_ENV: &str = "PRR_LIVE_BITBUCKET_EMAIL";
pub const LIVE_BB_TOKEN_ENV: &str = "PRR_LIVE_BITBUCKET_TOKEN";
pub const LIVE_BB_REPO_ENV: &str = "PRR_LIVE_BITBUCKET_REPO";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warn,
    Fail,
    Info,
}

impl Level {
    fn label(self) -> &'static str {
        match self {
            Level::Ok => "ok",
            Level::Warn => "warn",
            Level::Fail => "FAIL",
            Level::Info => "info",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Check {
    pub name: String,
    pub level: Level,
    pub detail: String,
}

impl Check {
    pub fn new(name: &str, level: Level, detail: impl Into<String>) -> Self {
        Self {
            name: name.to_owned(),
            level,
            detail: detail.into(),
        }
    }
}

pub fn render(checks: &[Check]) -> String {
    let w = checks
        .iter()
        .map(|c| c.name.chars().count())
        .max()
        .unwrap_or(5)
        .max(5);
    let mut out = String::new();
    let _ = writeln!(out, "{:<w$}  {:<6}  DETAIL", "CHECK", "STATUS");
    let _ = writeln!(out, "{:-<w$}  {:-<6}  {:-<40}", "", "", "");
    for c in checks {
        let _ = writeln!(out, "{:<w$}  {:<6}  {}", c.name, c.level.label(), c.detail);
    }
    out
}

pub async fn run() -> Result<bool> {
    let mut checks = Vec::new();
    let paths = prr_core::paths::Paths::from_env()?;

    checks.push(config_dir_check(&paths));

    let db = match prr_core::db::Db::open(paths.db()).await {
        Ok(db) => {
            let detail = match db.schema_version().await {
                Ok(v) => format!("{} (migration version {v})", paths.db().display()),
                Err(e) => format!("{} opened, version unknown: {e}", paths.db().display()),
            };
            checks.push(Check::new("database", Level::Ok, detail));
            Some(db)
        }
        Err(e) => {
            checks.push(Check::new(
                "database",
                Level::Fail,
                format!("cannot open: {e}"),
            ));
            None
        }
    };

    let selection = prr_core::secrets::select_store(&paths.tokens());
    checks.push(secret_store_check(
        selection.store.kind(),
        selection.warning.as_deref(),
    ));

    if let Some(db) = &db {
        account_checks(db, selection.store.as_ref(), &mut checks).await;
        bitbucket_checks(db, selection.store.as_ref(), &mut checks).await;
    }

    let bb_env = |name: &str| {
        std::env::var(name)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    match (
        bb_env(LIVE_BB_EMAIL_ENV),
        bb_env(LIVE_BB_TOKEN_ENV),
        bb_env(LIVE_BB_REPO_ENV),
    ) {
        (Some(email), Some(token), Some(repo)) => {
            let base = prr_server::factory::bitbucket_api_url_from_env();
            checks.extend(live::run_bitbucket(&email, &token, base.as_deref(), &repo).await);
        }
        _ => checks.push(Check::new(
            "bitbucket live checks",
            Level::Info,
            format!("pending (set {LIVE_BB_EMAIL_ENV}, {LIVE_BB_TOKEN_ENV}, {LIVE_BB_REPO_ENV})"),
        )),
    }

    match std::env::var(LIVE_ENV)
        .ok()
        .filter(|t| !t.trim().is_empty())
    {
        Some(token) => {
            let repo = std::env::var(LIVE_REPO_ENV)
                .ok()
                .filter(|r| !r.trim().is_empty())
                .unwrap_or_else(|| DEFAULT_LIVE_REPO.to_owned());
            let base = github_api_url_from_env();
            checks.extend(live::run(token.trim(), base.as_deref(), repo.trim()).await);
        }
        None => checks.push(Check::new(
            "fine-grained live checks",
            Level::Info,
            format!("pending live token (set {LIVE_ENV})"),
        )),
    }

    checks.extend(ai_checks(db.as_ref()).await);
    if std::env::var(live::LIVE_AI_ENV).is_ok_and(|v| v.trim() == "1") {
        checks.extend(live::run_ai().await);
    }

    print!("{}", render(&checks));
    Ok(!checks.iter().any(|c| c.level == Level::Fail))
}

/// AI engine rows from detect only (no model call). Never shows an email or account.
/// Uses the binary path and config folder saved in Settings > AI engines.
async fn ai_checks(db: Option<&prr_core::db::Db>) -> Vec<Check> {
    let ai = match db {
        Some(db) => prr_core::settings::Settings::load(db)
            .await
            .map(|s| s.ai)
            .unwrap_or_default(),
        None => prr_core::settings::AiSettings::default(),
    };
    let setup = |s: &prr_core::settings::AiEngineSetup| prr_ai::EngineSetup {
        binary: s.binary_path.clone(),
        config_dir: s.config_dir.clone(),
    };
    let (claude_setup, codex_setup) = (setup(&ai.claude), setup(&ai.codex));
    let (claude, codex) = tokio::join!(
        prr_ai::detect::detect_engine_with(EngineId::ClaudeCode, &claude_setup),
        prr_ai::detect::detect_engine_with(EngineId::Codex, &codex_setup)
    );
    ai_rows(&claude, &codex)
}

/// Decision 121: WARN per missing or logged-out engine, FAIL only when none is usable.
fn ai_rows(claude: &Detect, codex: &Detect) -> Vec<Check> {
    let mut rows = vec![
        engine_row(
            "ai: Claude Code",
            claude,
            "install it from https://docs.claude.com/en/docs/claude-code/setup",
            "run `claude auth login`",
        ),
        engine_row(
            "ai: Codex",
            codex,
            "install it from https://github.com/openai/codex",
            "run `codex login`",
        ),
    ];
    let usable = |d: &Detect| d.installed && d.logged_in;
    if !usable(claude) && !usable(codex) {
        rows.push(Check::new(
            "ai engines",
            Level::Fail,
            "no usable engine: install and log in to Claude Code or Codex",
        ));
    }
    rows
}

fn engine_row(name: &str, d: &Detect, install_hint: &str, login_hint: &str) -> Check {
    if let Some(e) = &d.error {
        return Check::new(name, Level::Warn, e.clone());
    }
    if !d.installed {
        return Check::new(name, Level::Warn, format!("not installed; {install_hint}"));
    }
    let version = d
        .version
        .as_deref()
        .map_or_else(|| "version unknown".to_owned(), |v| format!("version {v}"));
    if d.logged_in {
        Check::new(name, Level::Ok, format!("installed, logged in, {version}"))
    } else {
        Check::new(
            name,
            Level::Warn,
            format!("installed ({version}) but logged out; {login_hint}"),
        )
    }
}

fn config_dir_check(paths: &prr_core::paths::Paths) -> Check {
    let probe = || -> std::io::Result<()> {
        paths.ensure().map_err(std::io::Error::other)?;
        let f = paths.dir().join(format!(".doctor-{}", std::process::id()));
        std::fs::write(&f, b"x")?;
        std::fs::remove_file(&f)
    };
    match probe() {
        Ok(()) => Check::new(
            "config dir",
            Level::Ok,
            format!("{} is writable", paths.dir().display()),
        ),
        Err(e) => Check::new(
            "config dir",
            Level::Fail,
            format!("{} is not writable: {e}", paths.dir().display()),
        ),
    }
}

fn secret_store_check(kind: StoreKind, warning: Option<&str>) -> Check {
    match (kind, warning) {
        (StoreKind::Keyring, _) => Check::new("secret store", Level::Ok, "system keychain"),
        (StoreKind::File, Some(w)) => {
            Check::new("secret store", Level::Warn, format!("file fallback: {w}"))
        }
        (StoreKind::File, None) => {
            Check::new("secret store", Level::Info, "token file (PRR_SECRETS=file)")
        }
        (StoreKind::Memory, _) => Check::new(
            "secret store",
            Level::Info,
            "memory (PRR_SECRETS=memory, tokens are lost on exit)",
        ),
    }
}

async fn account_checks(db: &prr_core::db::Db, secrets: &dyn SecretStore, checks: &mut Vec<Check>) {
    let accounts = match db.list_accounts().await {
        Ok(a) => a,
        Err(e) => {
            checks.push(Check::new(
                "account",
                Level::Fail,
                format!("cannot read accounts: {e}"),
            ));
            return;
        }
    };
    let Some(account) = accounts.into_iter().find(|a| a.forge == "github") else {
        checks.push(Check::new(
            "account",
            Level::Fail,
            "none (run `prr auth add github`)",
        ));
        checks.push(Check::new("token", Level::Info, "no account"));
        checks.push(Check::new("watched repos", Level::Info, "0"));
        return;
    };
    checks.push(Check::new(
        "account",
        Level::Ok,
        format!("{} on {}", account.login, account.host),
    ));

    match db.list_watched_repos(account.id).await {
        Ok(w) => checks.push(Check::new(
            "watched repos",
            if w.is_empty() { Level::Warn } else { Level::Ok },
            w.iter().filter(|r| r.enabled).count().to_string(),
        )),
        Err(e) => checks.push(Check::new("watched repos", Level::Fail, e.to_string())),
    }

    let token = match secrets.get(&account.keychain_ref) {
        Ok(Some(t)) => t,
        Ok(None) => {
            checks.push(Check::new(
                "token",
                Level::Fail,
                "missing from the secret store",
            ));
            return;
        }
        Err(e) => {
            checks.push(Check::new(
                "token",
                Level::Fail,
                format!("secret store: {e}"),
            ));
            return;
        }
    };
    let adapter = match github_factory(github_api_url_from_env())(&token) {
        Ok(a) => a,
        Err(e) => {
            checks.push(Check::new("token", Level::Fail, e.to_string()));
            return;
        }
    };
    drop(token);
    match adapter.test_token().await {
        Ok(t) => {
            checks.push(Check::new(
                "token",
                Level::Ok,
                format!("valid for {} ({:?})", t.login, t.token_kind),
            ));
            let scopes = if t.scopes_found.is_empty() {
                "none listed (fine-grained tokens list no scopes)".to_owned()
            } else {
                t.scopes_found.join(", ")
            };
            checks.push(Check::new("scopes found", Level::Info, scopes));
            checks.push(if t.missing_scopes.is_empty() {
                Check::new("scopes missing", Level::Ok, "none")
            } else {
                Check::new("scopes missing", Level::Fail, t.missing_scopes.join(", "))
            });
            for w in &t.warnings {
                checks.push(Check::new("token note", Level::Info, w.clone()));
            }
        }
        Err(ForgeError::TokenInvalid) => checks.push(Check::new(
            "token",
            Level::Fail,
            "GitHub rejected it (invalid or revoked); run `prr auth add github`",
        )),
        Err(e) => checks.push(Check::new(
            "token",
            Level::Fail,
            format!("cannot check: {e}"),
        )),
    }
}

/// Bitbucket rows (spec C2, decision 108). A missing account is FAIL, like GitHub.
/// Errors come from the adapter and never carry the token.
async fn bitbucket_checks(
    db: &prr_core::db::Db,
    secrets: &dyn SecretStore,
    checks: &mut Vec<Check>,
) {
    let accounts = match db.list_accounts().await {
        Ok(a) => a,
        Err(e) => {
            checks.push(Check::new(
                "bitbucket account",
                Level::Fail,
                format!("cannot read accounts: {e}"),
            ));
            return;
        }
    };
    let Some(account) = accounts.into_iter().find(|a| a.forge == "bitbucket") else {
        checks.push(Check::new(
            "bitbucket account",
            Level::Fail,
            "none (run `prr auth add bitbucket`)",
        ));
        return;
    };
    checks.push(Check::new(
        "bitbucket account",
        Level::Ok,
        format!("{} on {}", account.login, account.host),
    ));

    match db.list_watched_repos(account.id).await {
        Ok(w) => checks.push(Check::new(
            "bitbucket watched repos",
            if w.is_empty() { Level::Warn } else { Level::Ok },
            w.iter().filter(|r| r.enabled).count().to_string(),
        )),
        Err(e) => checks.push(Check::new(
            "bitbucket watched repos",
            Level::Fail,
            e.to_string(),
        )),
    }

    let raw = match secrets.get(&account.keychain_ref) {
        Ok(Some(t)) => t,
        Ok(None) => {
            checks.push(Check::new(
                "bitbucket token",
                Level::Fail,
                "missing from the secret store",
            ));
            return;
        }
        Err(e) => {
            checks.push(Check::new(
                "bitbucket token",
                Level::Fail,
                format!("secret store: {e}"),
            ));
            return;
        }
    };
    let secret = match BitbucketSecret::parse(&raw) {
        Ok(s) => s,
        Err(_) => {
            checks.push(Check::new(
                "bitbucket token",
                Level::Fail,
                "stored secret is unreadable; run `prr auth add bitbucket`",
            ));
            return;
        }
    };
    drop(raw);
    let base = bitbucket_api_url_from_env();
    let factory = default_factory(None, base.clone());
    let adapter = match factory(Forge::Bitbucket, &secret.to_json()) {
        Ok(a) => a,
        Err(e) => {
            checks.push(Check::new("bitbucket token", Level::Fail, e.to_string()));
            return;
        }
    };
    let token_ok = {
        let rows = token_checks(accounts::test_bitbucket(adapter.as_ref()).await);
        let ok = rows.first().is_some_and(|c| c.level == Level::Ok);
        checks.extend(rows);
        ok
    };
    if token_ok {
        let ws = match BitbucketClient::new(base.as_deref(), &secret.email, &secret.token) {
            Ok(c) => workspace_slugs(&c).await,
            Err(e) => Err(e.to_string()),
        };
        checks.push(workspace_check(ws));
    }
    checks.push(budget_check(adapter.budget()));
}

async fn workspace_slugs(client: &BitbucketClient) -> Result<Vec<String>, String> {
    let rows = client
        .get_all::<serde_json::Value>("/user/workspaces", 100)
        .await
        .map_err(|e| e.to_string())?;
    Ok(rows
        .iter()
        .filter_map(|r| r.pointer("/workspace/slug").and_then(|s| s.as_str()))
        .map(str::to_owned)
        .collect())
}

/// Token and scope rows from the adapter's three read probes (spec 5.3). Scopes show only as
/// far as the calls go: write scopes are not probed.
fn token_checks(test: Result<TokenTestResult, AccountError>) -> Vec<Check> {
    match test {
        Ok(t) => {
            let mut rows = vec![
                Check::new(
                    "bitbucket token",
                    Level::Ok,
                    format!("valid for {}", t.login),
                ),
                Check::new(
                    "bitbucket scopes",
                    Level::Ok,
                    "read probes passed: user, workspaces, repositories",
                ),
            ];
            for w in &t.warnings {
                rows.push(Check::new("bitbucket note", Level::Info, w.clone()));
            }
            rows
        }
        Err(AccountError::MissingScope(m)) => {
            vec![Check::new("bitbucket scopes", Level::Fail, m)]
        }
        Err(AccountError::Rejected(m)) => vec![Check::new("bitbucket token", Level::Fail, m)],
        Err(e) => vec![Check::new(
            "bitbucket token",
            Level::Fail,
            format!("cannot check: {e}"),
        )],
    }
}

fn workspace_check(ws: Result<Vec<String>, String>) -> Check {
    match ws {
        Ok(w) if w.is_empty() => Check::new("bitbucket workspaces", Level::Warn, "none visible"),
        Ok(w) => Check::new("bitbucket workspaces", Level::Ok, w.join(", ")),
        Err(e) => Check::new("bitbucket workspaces", Level::Fail, e),
    }
}

fn budget_check(b: Option<RateBudget>) -> Check {
    match b {
        None => Check::new("bitbucket budget", Level::Info, "no request counted yet"),
        Some(b) => Check::new(
            "bitbucket budget",
            match b.level {
                BudgetLevel::Green => Level::Ok,
                BudgetLevel::Amber | BudgetLevel::Red => Level::Warn,
            },
            format!(
                "{}/{} left{}, {:?}, resets {}",
                b.remaining,
                b.limit,
                if b.estimated { " (own count)" } else { "" },
                b.level,
                b.reset_at
            ),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prr_server::accounts::missing_scope_message;

    const TOKEN: &str = "ATBB-secret-token-value";

    fn all_text(rows: &[Check]) -> String {
        render(rows)
    }

    #[test]
    fn bitbucket_rows_never_contain_the_token() {
        let mut rows = token_checks(Err(AccountError::Rejected(
            "Bitbucket rejected the email or token.".into(),
        )));
        rows.extend(token_checks(Err(AccountError::MissingScope(
            missing_scope_message("GET /user/workspaces needs `read:workspace:bitbucket`"),
        ))));
        rows.extend(token_checks(Err(AccountError::BadToken)));
        rows.push(workspace_check(Err("transport error".into())));
        rows.push(budget_check(None));
        assert!(!all_text(&rows).contains(TOKEN));
    }

    #[test]
    fn missing_scope_is_named_and_fails() {
        let rows = token_checks(Err(AccountError::MissingScope(missing_scope_message(
            "needs `read:repository:bitbucket`",
        ))));
        assert_eq!(rows[0].level, Level::Fail);
        assert_eq!(rows[0].name, "bitbucket scopes");
        assert!(rows[0].detail.contains("read:repository:bitbucket"));
    }

    #[test]
    fn workspaces_and_budget_rows() {
        let w = workspace_check(Ok(vec!["a".into(), "b".into()]));
        assert_eq!((w.level, w.detail.as_str()), (Level::Ok, "a, b"));
        assert_eq!(workspace_check(Ok(vec![])).level, Level::Warn);
        assert_eq!(budget_check(None).level, Level::Info);
    }

    #[tokio::test]
    async fn doctor_rows_for_a_stored_account_hide_the_token() {
        use prr_core::db::{Db, NewAccount};
        use prr_core::secrets::MemoryStore;

        let db = Db::open_in_memory().await.unwrap();
        let store = MemoryStore::default();
        let secret = BitbucketSecret {
            email: "me@example.com".into(),
            token: TOKEN.into(),
        };
        store.set("bitbucket.org/u1", &secret.to_json()).unwrap();
        db.replace_accounts(
            vec![],
            NewAccount {
                forge: "bitbucket".into(),
                host: "bitbucket.org".into(),
                login: "me".into(),
                user_id: "u1".into(),
                token_kind: "api_token".into(),
                keychain_ref: "bitbucket.org/u1".into(),
                created_at: jiff::Timestamp::now(),
            },
            vec![],
        )
        .await
        .unwrap();

        let mut rows = Vec::new();
        bitbucket_checks(&db, &store, &mut rows).await;
        let text = all_text(&rows);
        assert!(text.contains("bitbucket account"), "{text}");
        assert!(text.contains("bitbucket watched repos"), "{text}");
        assert!(!text.contains(TOKEN), "{text}");
        assert!(!text.contains("me@example.com"), "{text}");
    }

    #[tokio::test]
    async fn no_bitbucket_account_is_fail() {
        let db = prr_core::db::Db::open_in_memory().await.unwrap();
        let mut rows = Vec::new();
        bitbucket_checks(&db, &prr_core::secrets::MemoryStore::default(), &mut rows).await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].level, Level::Fail);
    }

    fn det(installed: bool, logged_in: bool) -> Detect {
        Detect {
            installed,
            version: installed.then(|| "2.1.0".to_owned()),
            logged_in,
            ..Detect::default()
        }
    }

    #[test]
    fn ai_rows_ok_when_both_usable() {
        let rows = ai_rows(&det(true, true), &det(true, true));
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.level == Level::Ok));
        assert!(rows[0].detail.contains("2.1.0"));
    }

    #[test]
    fn ai_one_engine_missing_or_logged_out_is_only_warn() {
        let rows = ai_rows(&det(true, true), &det(false, false));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].level, Level::Warn);
        assert!(rows[1].detail.contains("github.com/openai/codex"));

        let rows = ai_rows(&det(true, false), &det(true, true));
        assert_eq!(rows[0].level, Level::Warn);
        assert!(rows[0].detail.contains("claude auth login"));
        assert!(!rows.iter().any(|r| r.level == Level::Fail));
    }

    #[test]
    fn ai_fail_only_when_no_engine_is_usable() {
        let rows = ai_rows(&det(true, false), &det(false, false));
        assert_eq!(rows[0].level, Level::Warn);
        assert_eq!(rows[1].level, Level::Warn);
        let last = rows.last().unwrap();
        assert_eq!(
            (last.name.as_str(), last.level),
            ("ai engines", Level::Fail)
        );
        assert!(rows[0].detail.contains("claude auth login"));
    }

    #[test]
    fn table_aligns_columns() {
        let t = render(&[
            Check::new("a", Level::Ok, "fine"),
            Check::new("longer name", Level::Fail, "bad"),
        ]);
        let lines: Vec<&str> = t.lines().collect();
        assert!(lines[0].starts_with("CHECK"));
        assert!(lines[2].contains("ok"));
        assert!(lines[3].starts_with("longer name  FAIL"));
        assert_eq!(lines[2].find("fine"), lines[3].find("bad"));
    }
}
