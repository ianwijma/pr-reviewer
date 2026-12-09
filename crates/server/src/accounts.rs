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

    let old_github: Vec<&Account> = old.iter().filter(|a| a.forge == "github").collect();
    // The new secret never overwrites the old one: while the swap is in flight the
    // old account must keep a working token. Two slots alternate.
    let keychain_ref = if old_github.iter().any(|a| a.keychain_ref == keychain_ref) {
        format!("{keychain_ref}#2")
    } else {
        keychain_ref
    };

    secrets.set(&keychain_ref, token)?;
    let new = NewAccount {
        forge: "github".into(),
        host: GITHUB_HOST.into(),
        login: viewer.login.clone(),
        user_id: viewer.id.clone(),
        token_kind: kind_str(test.token_kind).into(),
        keychain_ref: keychain_ref.clone(),
        created_at: Timestamp::now(),
    };
    // One transaction: delete the old accounts, insert the new one with its repos.
    let delete_ids = old_github.iter().map(|a| a.id).collect();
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
    for account_id in old_github.iter().map(|a| a.id).chain([id]) {
        if let Err(e) = db.clear_contents_write_denied(account_id).await {
            tracing::warn!("could not clear the contents-write flag: {e}");
        }
    }
    // Only after the commit: the old secrets are no longer referenced.
    for a in &old_github {
        if a.keychain_ref != keychain_ref
            && let Err(e) = secrets.delete(&a.keychain_ref)
        {
            tracing::warn!("could not delete an old secret: {e}");
        }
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
