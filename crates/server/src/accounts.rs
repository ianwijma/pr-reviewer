//! Account storage shared by the HTTP API and `prr auth add github`.
//!
//! Tokens go only into the secret store. The `account` row keeps a reference.

use std::fmt;

use jiff::Timestamp;
use prr_core::db::{Account, Db, DbError, NewAccount, NewWatchedRepo};
use prr_core::model::{AccountView, Forge, TokenKind, TokenTestResult};
use prr_core::secrets::{SecretError, SecretStore};
use prr_forge::{ForgeAdapter, ForgeError, Viewer};

use crate::factory::{BitbucketSecret, parse_forge};

pub const GITHUB_HOST: &str = "github.com";
pub const BITBUCKET_HOST: &str = "bitbucket.org";
/// `account.token_kind` of a Bitbucket account (Atlassian API token, spec 5.3).
const BITBUCKET_TOKEN_KIND: &str = "api_token";
const MAX_TOKEN_LEN: usize = 1024;
const MAX_EMAIL_LEN: usize = 254;

#[derive(Debug)]
pub enum AccountError {
    /// Empty, too long, or containing whitespace or control characters.
    BadToken,
    /// Bitbucket needs the Atlassian account email next to the token.
    BadEmail,
    /// The forge refused the credentials. The message says what to check.
    Rejected(String),
    /// The token works but lacks a scope. The message names it.
    MissingScope(String),
    Forge(ForgeError),
    Db(DbError),
    Secret(SecretError),
}

impl fmt::Display for AccountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadToken => f.write_str("the token is empty or has invalid characters"),
            Self::BadEmail => f.write_str("the email is empty or not an email address"),
            Self::Rejected(m) | Self::MissingScope(m) => f.write_str(m),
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
        TokenKind::ApiToken => BITBUCKET_TOKEN_KIND,
    }
}

pub fn account_view(a: &Account) -> AccountView {
    AccountView {
        id: a.id,
        forge: parse_forge(&a.forge).unwrap_or(Forge::Github),
        host: a.host.clone(),
        login: a.login.clone(),
        token_kind: match a.token_kind.as_str() {
            "fineGrained" => TokenKind::FineGrained,
            BITBUCKET_TOKEN_KIND => TokenKind::ApiToken,
            _ => TokenKind::Classic,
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
    let account = store_account(
        db,
        secrets,
        Stored {
            forge: Forge::Github,
            host: GITHUB_HOST,
            ref_base: format!("{GITHUB_HOST}/{}", viewer.login),
            viewer: &viewer,
            token_kind: kind_str(test.token_kind),
            secret: token,
        },
    )
    .await?;
    Ok((account_view(&account), test))
}

/// Trim and check the Bitbucket credentials: an email address and an API token.
pub fn clean_bitbucket(email: &str, token: &str) -> Result<BitbucketSecret, AccountError> {
    let token = clean_token(token)?;
    let email = email.trim();
    let ok = !email.is_empty()
        && email.len() <= MAX_EMAIL_LEN
        && email.matches('@').count() == 1
        && !email.starts_with('@')
        && !email.ends_with('@')
        && !email.chars().any(|c| c.is_whitespace() || c.is_control());
    if !ok {
        return Err(AccountError::BadEmail);
    }
    Ok(BitbucketSecret {
        email: email.to_owned(),
        token,
    })
}

/// The scope a Bitbucket permission error names (`read:workspace:bitbucket`), if it does.
fn scope_in(message: &str) -> Option<&str> {
    message
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '`' | '"' | '\'' | '(' | ')'))
        .map(|w| w.trim_end_matches('.'))
        .find(|w| w.ends_with(":bitbucket"))
}

/// What the user reads when a Bitbucket call fails for a missing scope.
pub fn missing_scope_message(message: &str) -> String {
    match scope_in(message) {
        Some(scope) => format!(
            "The Bitbucket token is missing the scope `{scope}`. Add it to the token on \
             Bitbucket, then replace the token in Settings > Accounts."
        ),
        None => format!(
            "The Bitbucket token lacks a permission this action needs ({message}). Add it to \
             the token on Bitbucket, then replace the token in Settings > Accounts."
        ),
    }
}

/// Bitbucket errors during connect, worded for the Connect screen (spec 5.3).
fn bitbucket_error(e: ForgeError) -> AccountError {
    match e {
        ForgeError::TokenInvalid => AccountError::Rejected(
            "Bitbucket rejected the email or token. Check the Atlassian email and the API token."
                .into(),
        ),
        ForgeError::TokenPermission { message } => {
            AccountError::MissingScope(missing_scope_message(&message))
        }
        other => AccountError::Forge(other),
    }
}

/// Write access cannot be probed without a write (spec 5.3 step 4).
const BITBUCKET_WRITE_NOTE: &str = "Write access is checked on your first write. If it is missing, \
     Bitbucket answers 403 and the error names write:pullrequest:bitbucket.";

/// The three read probes of spec 5.3 (`GET /user`, `/user/workspaces`, one repo list), run by
/// the adapter. A failure names the call and the missing scope.
pub async fn test_bitbucket(adapter: &dyn ForgeAdapter) -> Result<TokenTestResult, AccountError> {
    let mut test = adapter.test_token().await.map_err(bitbucket_error)?;
    if !test.warnings.iter().any(|w| w == BITBUCKET_WRITE_NOTE) {
        test.warnings.push(BITBUCKET_WRITE_NOTE.to_owned());
    }
    Ok(test)
}

/// Test the credentials, then store them and the account. One Bitbucket account
/// (decision 95): an existing account is replaced and keeps its watched repos when the
/// login stays the same. The secret is the JSON `{"email", "token"}` under
/// `bitbucket.org/<account_id>` (spec 5.3).
pub async fn connect_bitbucket(
    db: &Db,
    secrets: &dyn SecretStore,
    adapter: &dyn ForgeAdapter,
    creds: &BitbucketSecret,
) -> Result<(AccountView, TokenTestResult), AccountError> {
    let test = test_bitbucket(adapter).await?;
    let viewer = adapter.viewer().await.map_err(bitbucket_error)?;
    let account = store_account(
        db,
        secrets,
        Stored {
            forge: Forge::Bitbucket,
            host: BITBUCKET_HOST,
            ref_base: format!("{BITBUCKET_HOST}/{}", viewer.id),
            viewer: &viewer,
            token_kind: BITBUCKET_TOKEN_KIND,
            secret: &creds.to_json(),
        },
    )
    .await?;
    Ok((account_view(&account), test))
}

/// What `store_account` writes.
struct Stored<'a> {
    forge: Forge,
    host: &'a str,
    /// Keychain ref before the slot suffix.
    ref_base: String,
    viewer: &'a Viewer,
    token_kind: &'a str,
    secret: &'a str,
}

/// Store the secret and replace the account of `forge` (one per forge). Watched repos survive
/// when the login stays the same.
async fn store_account(
    db: &Db,
    secrets: &dyn SecretStore,
    s: Stored<'_>,
) -> Result<Account, AccountError> {
    let Stored {
        forge,
        host,
        ref_base,
        viewer,
        token_kind,
        secret,
    } = s;
    let forge_str = forge.as_str();
    let old = db.list_accounts().await?;
    let mut kept_repos: Vec<NewWatchedRepo> = Vec::new();
    for a in old.iter().filter(|a| a.forge == forge_str) {
        if a.login == viewer.login && a.host == host {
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

    let old_forge: Vec<&Account> = old.iter().filter(|a| a.forge == forge_str).collect();
    // The new secret never overwrites the old one: while the swap is in flight the
    // old account must keep a working token. Two slots alternate.
    let keychain_ref = if old_forge.iter().any(|a| a.keychain_ref == ref_base) {
        format!("{ref_base}#2")
    } else {
        ref_base
    };

    secrets.set(&keychain_ref, secret)?;
    let new = NewAccount {
        forge: forge_str.into(),
        host: host.into(),
        login: viewer.login.clone(),
        user_id: viewer.id.clone(),
        token_kind: token_kind.into(),
        keychain_ref: keychain_ref.clone(),
        created_at: Timestamp::now(),
    };
    // One transaction: delete the old accounts, insert the new one with its repos.
    let delete_ids = old_forge.iter().map(|a| a.id).collect();
    let id = match db
        .replace_accounts(delete_ids, new.clone(), kept_repos)
        .await
    {
        Ok(id) => id,
        Err(e) => {
            // The old account and its secret are untouched. Drop the new secret.
            let _ = secrets.delete(&keychain_ref);
            return Err(e.into());
        }
    };
    // A new token may carry the permission the old one lacked (merge needs Contents: write).
    for account_id in old_forge.iter().map(|a| a.id).chain([id]) {
        if let Err(e) = db.clear_contents_write_denied(account_id).await {
            tracing::warn!("could not clear the contents-write flag: {e}");
        }
    }
    // Only after the commit: the old secrets are no longer referenced.
    for a in &old_forge {
        if a.keychain_ref != keychain_ref
            && let Err(e) = secrets.delete(&a.keychain_ref)
        {
            tracing::warn!("could not delete an old secret: {e}");
        }
    }
    Ok(Account {
        id,
        forge: new.forge,
        host: new.host,
        login: new.login,
        user_id: new.user_id,
        token_kind: new.token_kind,
        keychain_ref: new.keychain_ref,
        created_at: new.created_at,
    })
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
    db.clear_contents_write_denied(id).await?;
    secrets.delete(&a.keychain_ref)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prr_core::model::RateBudget;
    use prr_core::model::RepoGroup;
    use prr_core::secrets::MemoryStore;
    use prr_forge::{Caps, ForgeResult, InboxPage, InboxQuery, Viewer};
    use std::sync::atomic::{AtomicBool, Ordering};

    struct Fake;

    #[async_trait::async_trait]
    impl ForgeAdapter for Fake {
        fn forge(&self) -> Forge {
            Forge::Github
        }
        fn caps(&self) -> Caps {
            Caps::default()
        }
        async fn viewer(&self) -> ForgeResult<Viewer> {
            Ok(Viewer {
                login: "octo".into(),
                id: "1".into(),
                avatar_url: None,
            })
        }
        async fn test_token(&self) -> ForgeResult<TokenTestResult> {
            Ok(TokenTestResult {
                login: "octo".into(),
                token_kind: TokenKind::Classic,
                scopes_found: vec![],
                missing_scopes: vec![],
                optional_scopes: vec![],
                warnings: vec![],
                display_name: None,
                workspaces: vec![],
            })
        }
        async fn list_repos(&self) -> ForgeResult<Vec<RepoGroup>> {
            Ok(vec![])
        }
        async fn list_inbox(&self, _q: InboxQuery) -> ForgeResult<InboxPage> {
            unreachable!()
        }
        async fn get_pr(
            &self,
            _pr: &prr_core::model::PrRef,
        ) -> ForgeResult<prr_core::model::PrDetail> {
            unreachable!()
        }
        async fn list_files(
            &self,
            _pr: &prr_core::model::PrRef,
            _head_sha: &str,
        ) -> ForgeResult<Vec<prr_core::model::FileDiff>> {
            unreachable!()
        }
        async fn compare(
            &self,
            _pr: &prr_core::model::PrRef,
            _from_sha: &str,
            _to_sha: &str,
        ) -> ForgeResult<(Vec<prr_core::model::FileDiff>, String)> {
            unreachable!()
        }
        async fn set_viewed(
            &self,
            _pr: &prr_core::model::PrRef,
            _pr_node_id: &str,
            _path: &str,
            _viewed: bool,
        ) -> ForgeResult<prr_core::model::ViewedState> {
            unreachable!()
        }
        fn budget(&self) -> Option<RateBudget> {
            None
        }
    }

    /// Memory store that can be told to fail `set` or `delete`.
    #[derive(Debug, Default)]
    struct Flaky {
        inner: MemoryStore,
        fail_set: AtomicBool,
        fail_delete: AtomicBool,
    }

    impl SecretStore for Flaky {
        fn get(&self, key: &str) -> prr_core::secrets::SecretResult<Option<String>> {
            self.inner.get(key)
        }
        fn set(&self, key: &str, value: &str) -> prr_core::secrets::SecretResult<()> {
            if self.fail_set.load(Ordering::SeqCst) {
                return Err(SecretError::Keyring("injected".into()));
            }
            self.inner.set(key, value)
        }
        fn delete(&self, key: &str) -> prr_core::secrets::SecretResult<()> {
            if self.fail_delete.load(Ordering::SeqCst) {
                return Err(SecretError::Keyring("injected".into()));
            }
            self.inner.delete(key)
        }
        fn kind(&self) -> prr_core::secrets::StoreKind {
            prr_core::secrets::StoreKind::Memory
        }
    }

    #[test]
    fn bitbucket_credentials_are_checked() {
        let ok = clean_bitbucket("  me@example.com ", " ATBB-x ").unwrap();
        assert_eq!(
            (ok.email.as_str(), ok.token.as_str()),
            ("me@example.com", "ATBB-x")
        );
        for bad in ["", "me", "@x.com", "me@", "a@b@c", "me @x.com"] {
            assert!(
                matches!(clean_bitbucket(bad, "t"), Err(AccountError::BadEmail)),
                "{bad}"
            );
        }
        assert!(matches!(
            clean_bitbucket("me@example.com", " "),
            Err(AccountError::BadToken)
        ));
    }

    #[test]
    fn missing_scope_message_names_the_scope() {
        let m = missing_scope_message("GET /user/workspaces: needs `read:workspace:bitbucket`.");
        assert!(m.contains("`read:workspace:bitbucket`"), "{m}");
        let m = missing_scope_message("403 forbidden");
        assert!(m.contains("403 forbidden"), "{m}");
    }

    #[tokio::test]
    async fn failed_replace_keeps_old_account_and_secret() {
        let db = Db::open_in_memory().await.unwrap();
        let store = Flaky::default();
        connect_github(&db, &store, &Fake, "ghp_FAKEold")
            .await
            .unwrap();
        let before = db.list_accounts().await.unwrap();
        assert_eq!(before.len(), 1);

        store.fail_set.store(true, Ordering::SeqCst);
        assert!(
            connect_github(&db, &store, &Fake, "ghp_FAKEnew")
                .await
                .is_err()
        );
        let after = db.list_accounts().await.unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, before[0].id);
        assert_eq!(
            store.get(&after[0].keychain_ref).unwrap().as_deref(),
            Some("ghp_FAKEold")
        );
    }

    #[tokio::test]
    async fn replace_swaps_slots_and_survives_a_failed_old_delete() {
        let db = Db::open_in_memory().await.unwrap();
        let store = Flaky::default();
        connect_github(&db, &store, &Fake, "ghp_FAKEone")
            .await
            .unwrap();
        let first = db.list_accounts().await.unwrap().remove(0);

        // The old secret cannot be deleted: the replace still succeeds.
        store.fail_delete.store(true, Ordering::SeqCst);
        connect_github(&db, &store, &Fake, "ghp_FAKEtwo")
            .await
            .unwrap();
        let second = db.list_accounts().await.unwrap();
        assert_eq!(second.len(), 1);
        assert_ne!(second[0].keychain_ref, first.keychain_ref);
        assert_eq!(
            store.get(&second[0].keychain_ref).unwrap().as_deref(),
            Some("ghp_FAKEtwo")
        );

        // And again: back to the first slot.
        store.fail_delete.store(false, Ordering::SeqCst);
        connect_github(&db, &store, &Fake, "ghp_FAKEthree")
            .await
            .unwrap();
        let third = db.list_accounts().await.unwrap();
        assert_eq!(third[0].keychain_ref, first.keychain_ref);
        assert_eq!(
            store.get(&third[0].keychain_ref).unwrap().as_deref(),
            Some("ghp_FAKEthree")
        );
        assert_eq!(store.get(&second[0].keychain_ref).unwrap(), None);
    }
}
