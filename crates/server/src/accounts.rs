//! Account storage shared by the HTTP API and `prr auth add github`.
//!
//! Tokens go only into the secret store. The `account` row keeps a reference.

use std::fmt;

use jiff::Timestamp;
use prr_core::db::{Account, Db, DbError, NewAccount, NewWatchedRepo};
use prr_core::model::{AccountView, Forge, TokenKind, TokenTestResult};
use prr_core::secrets::{SecretError, SecretStore};
use prr_forge::{ForgeAdapter, ForgeError};

pub const GITHUB_HOST: &str = "github.com";
const MAX_TOKEN_LEN: usize = 1024;

#[derive(Debug)]
pub enum AccountError {
    /// Empty, too long, or containing whitespace or control characters.
    BadToken,
    Forge(ForgeError),
    Db(DbError),
    Secret(SecretError),
}

impl fmt::Display for AccountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadToken => f.write_str("the token is empty or has invalid characters"),
            Self::Forge(e) => write!(f, "{e}"),
            Self::Db(e) => write!(f, "{e}"),
            Self::Secret(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for AccountError {}

impl From<ForgeError> for AccountError {
    fn from(e: ForgeError) -> Self {
        Self::Forge(e)
    }
}
impl From<DbError> for AccountError {
    fn from(e: DbError) -> Self {
        Self::Db(e)
    }
}
impl From<SecretError> for AccountError {
    fn from(e: SecretError) -> Self {
        Self::Secret(e)
    }
}

/// Trim and check a pasted token.
pub fn clean_token(raw: &str) -> Result<String, AccountError> {
    let t = raw.trim();
    if t.is_empty()
        || t.len() > MAX_TOKEN_LEN
        || t.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(AccountError::BadToken);
    }
    Ok(t.to_owned())
}

fn kind_str(k: TokenKind) -> &'static str {
    match k {
        TokenKind::Classic => "classic",
        TokenKind::FineGrained => "fineGrained",
    }
}

pub fn account_view(a: &Account) -> AccountView {
    AccountView {
        id: a.id,
        forge: Forge::Github,
        host: a.host.clone(),
        login: a.login.clone(),
        token_kind: if a.token_kind == "fineGrained" {
            TokenKind::FineGrained
        } else {
            TokenKind::Classic
        },
        created_at: a.created_at,
    }
}

/// Test the token, then store it and the account. One GitHub account in M1
/// (decision 77): an existing account is replaced. Watched repos survive when
/// the login stays the same.
pub async fn connect_github(
    db: &Db,
    secrets: &dyn SecretStore,
    adapter: &dyn ForgeAdapter,
    token: &str,
) -> Result<(AccountView, TokenTestResult), AccountError> {
    let test = adapter.test_token().await?;
    let viewer = adapter.viewer().await?;
    let keychain_ref = format!("{GITHUB_HOST}/{}", viewer.login);

    let old = db.list_accounts().await?;
    let mut kept_repos: Vec<NewWatchedRepo> = Vec::new();
    for a in old.iter().filter(|a| a.forge == "github") {
        if a.login == viewer.login && a.host == GITHUB_HOST {
            kept_repos = db
                .list_watched_repos(a.id)
                .await?
                .into_iter()
                .map(|w| NewWatchedRepo {
                    owner: w.owner,
                    repo: w.repo,
                    enabled: w.enabled,
                })
                .collect();
        }
    }

    secrets.set(&keychain_ref, token)?;
    for a in old.iter().filter(|a| a.forge == "github") {
        db.delete_account(a.id).await?;
        if a.keychain_ref != keychain_ref {
            secrets.delete(&a.keychain_ref)?;
        }
    }
    let new = NewAccount {
        forge: "github".into(),
        host: GITHUB_HOST.into(),
        login: viewer.login.clone(),
        user_id: viewer.id.clone(),
        token_kind: kind_str(test.token_kind).into(),
        keychain_ref: keychain_ref.clone(),
        created_at: Timestamp::now(),
    };
    let inserted = db.insert_account(new.clone()).await;
    let id = match inserted {
        Ok(id) => id,
        Err(e) => {
            // Do not leave a token without an account.
            let _ = secrets.delete(&keychain_ref);
            return Err(e.into());
        }
    };
    if !kept_repos.is_empty() {
        db.replace_watched_repos(id, kept_repos).await?;
    }
    let account = Account {
        id,
        forge: new.forge,
        host: new.host,
        login: new.login,
        user_id: new.user_id,
        token_kind: new.token_kind,
        keychain_ref: new.keychain_ref,
        created_at: new.created_at,
    };
    Ok((account_view(&account), test))
}

/// Remove the account row (and with it watched repos and cache) and its token.
pub async fn remove_account(
    db: &Db,
    secrets: &dyn SecretStore,
    id: i64,
) -> Result<bool, AccountError> {
    let Some(a) = db.list_accounts().await?.into_iter().find(|a| a.id == id) else {
        return Ok(false);
    };
    db.delete_account(id).await?;
    secrets.delete(&a.keychain_ref)?;
    Ok(true)
}
