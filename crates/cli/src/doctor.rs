//! `prr doctor`: a table of setup checks. Never prints a token.

use std::fmt::Write as _;

use anyhow::Result;
use prr_core::secrets::{SecretStore, StoreKind};
use prr_forge::ForgeError;
use prr_server::sync::{github_api_url_from_env, github_factory};

use crate::live;

pub const LIVE_ENV: &str = "PRR_LIVE_GITHUB_TOKEN";
pub const LIVE_REPO_ENV: &str = "PRR_LIVE_REPO";
pub const DEFAULT_LIVE_REPO: &str = "ianwijma/prr-sandbox";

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

    print!("{}", render(&checks));
    Ok(!checks.iter().any(|c| c.level == Level::Fail))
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
            for o in &t.optional_scopes {
                checks.push(Check::new("optional", Level::Info, o.clone()));
            }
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

#[cfg(test)]
mod tests {
    use super::*;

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
