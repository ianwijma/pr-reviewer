//! Adapter factory and the per-forge adapter map (spec 4.5, decision 95: one account per forge).
//!
//! The factory is the only place that knows the forge crates. Everything else asks
//! [`Adapters`] for the adapter of an account.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use prr_core::db::Account;
use prr_core::model::Forge;
use prr_core::secrets::SecretStore;
use prr_forge::{ForgeAdapter, ForgeError, ForgeResult};
use prr_github::{GitHubAdapter, GitHubClient};
use serde::{Deserialize, Serialize};

/// Builds the adapter of `forge` from its stored secret: the raw token for GitHub,
/// the JSON of [`BitbucketSecret`] for Bitbucket.
pub type AdapterFactory =
    Arc<dyn Fn(Forge, &str) -> ForgeResult<Arc<dyn ForgeAdapter>> + Send + Sync>;

/// Builds a GitHub adapter from a token.
pub type TokenFactory = Arc<dyn Fn(&str) -> ForgeResult<Arc<dyn ForgeAdapter>> + Send + Sync>;

/// `forge` column of the `account` table back to a [`Forge`].
pub fn parse_forge(s: &str) -> Option<Forge> {
    match s {
        "github" => Some(Forge::Github),
        "bitbucket" => Some(Forge::Bitbucket),
        _ => None,
    }
}

/// GitHub adapters on `base_url` (default `api.github.com`).
pub fn github_factory(base_url: Option<String>) -> TokenFactory {
    Arc::new(move |token| github_adapter(base_url.as_deref(), token))
}

fn github_adapter(base_url: Option<&str>, token: &str) -> ForgeResult<Arc<dyn ForgeAdapter>> {
    let client = GitHubClient::new(base_url, token)?;
    Ok(Arc::new(GitHubAdapter::new(client)) as Arc<dyn ForgeAdapter>)
}

/// Base URL override for tests and e2e runs (env `PRR_GITHUB_API_URL`).
pub fn github_api_url_from_env() -> Option<String> {
    env_url("PRR_GITHUB_API_URL")
}

/// Base URL override for tests and e2e runs (env `PRR_BITBUCKET_API_URL`).
pub fn bitbucket_api_url_from_env() -> Option<String> {
    env_url("PRR_BITBUCKET_API_URL")
}

fn env_url(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// What the keychain holds for Bitbucket (spec 5.3): Basic auth needs both parts.
#[derive(Clone, Serialize, Deserialize)]
pub struct BitbucketSecret {
    pub email: String,
    pub token: String,
}

impl BitbucketSecret {
    pub fn to_json(&self) -> String {
        // Two plain strings cannot fail to serialize.
        serde_json::to_string(self).unwrap_or_default()
    }

    /// A stored value that is not the expected JSON counts as a bad token: the user must add it again.
    pub fn parse(raw: &str) -> ForgeResult<Self> {
        serde_json::from_str(raw).map_err(|_| ForgeError::TokenInvalid)
    }
}

impl fmt::Debug for BitbucketSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BitbucketSecret")
            .field("email", &self.email)
            .field("token", &"<redacted>")
            .finish()
    }
}

/// HOOK for the Bitbucket crate (`prr-bitbucket`, M4 steps 5 and later): build the adapter
/// from the account secret. There is no adapter yet, so this answers `Unsupported`.
/// When the crate lands, replace the body with `BitbucketAdapter::new(...)` and add the
/// dependency; nothing else in the server changes.
pub fn bitbucket_adapter(
    _base_url: Option<&str>,
    _secret: &BitbucketSecret,
) -> ForgeResult<Arc<dyn ForgeAdapter>> {
    Err(ForgeError::Unsupported)
}

/// The production factory: GitHub through `prr-github`, Bitbucket through the hook above.
pub fn default_factory(github: Option<String>, bitbucket: Option<String>) -> AdapterFactory {
    Arc::new(move |forge, secret| match forge {
        Forge::Github => github_adapter(github.as_deref(), secret),
        Forge::Bitbucket => {
            bitbucket_adapter(bitbucket.as_deref(), &BitbucketSecret::parse(secret)?)
        }
    })
}

/// Map `Forge -> adapter`. An adapter is cached while its secret stays the same, so the
/// review routes and the sync loop share one budget count per forge.
pub struct Adapters {
    factory: AdapterFactory,
    cache: Mutex<HashMap<Forge, Cached>>,
}

/// An adapter with the secret it was built from.
type Cached = (String, Arc<dyn ForgeAdapter>);

impl Adapters {
    pub fn new(factory: AdapterFactory) -> Arc<Self> {
        Arc::new(Self {
            factory,
            cache: Mutex::default(),
        })
    }

    /// A fresh adapter for `secret`, not cached. Used to test a token before it is stored.
    pub fn build(&self, forge: Forge, secret: &str) -> ForgeResult<Arc<dyn ForgeAdapter>> {
        (self.factory)(forge, secret)
    }

    /// The cached adapter of `forge` when it was built from this `secret`, else a new one.
    pub fn get(&self, forge: Forge, secret: &str) -> ForgeResult<Arc<dyn ForgeAdapter>> {
        let mut g = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((s, a)) = g.get(&forge)
            && s == secret
        {
            return Ok(a.clone());
        }
        let a = (self.factory)(forge, secret)?;
        g.insert(forge, (secret.to_owned(), a.clone()));
        Ok(a)
    }

    /// The adapter for the stored secret of `account`.
    pub fn for_account(
        &self,
        secrets: &dyn SecretStore,
        account: &Account,
    ) -> ForgeResult<Arc<dyn ForgeAdapter>> {
        let forge = parse_forge(&account.forge).ok_or(ForgeError::Unsupported)?;
        let secret = match secrets.get(&account.keychain_ref) {
            Ok(Some(s)) => s,
            Ok(None) => return Err(ForgeError::TokenInvalid),
            Err(e) => {
                tracing::error!("secret store: {e}");
                return Err(ForgeError::Decode("secret store unavailable".into()));
            }
        };
        self.get(forge, &secret)
    }

    /// Drop the cached adapter of `forge` (account added, replaced or removed).
    pub fn forget(&self, forge: Forge) {
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&forge);
    }

    /// Drop every cached adapter.
    pub fn forget_all(&self) {
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_round_trips_and_hides_the_token() {
        let s = BitbucketSecret {
            email: "me@example.com".into(),
            token: "ATBBsecret".into(),
        };
        let back = BitbucketSecret::parse(&s.to_json()).unwrap();
        assert_eq!(back.email, "me@example.com");
        assert!(!format!("{back:?}").contains("ATBBsecret"));
        assert!(matches!(
            BitbucketSecret::parse("not json"),
            Err(ForgeError::TokenInvalid)
        ));
    }

    #[test]
    fn bitbucket_hook_is_unsupported_until_the_crate_lands() {
        let f = default_factory(None, None);
        let json = BitbucketSecret {
            email: "a@b.c".into(),
            token: "t".into(),
        }
        .to_json();
        assert!(matches!(
            f(Forge::Bitbucket, &json),
            Err(ForgeError::Unsupported)
        ));
        assert!(matches!(
            f(Forge::Bitbucket, "junk"),
            Err(ForgeError::TokenInvalid)
        ));
    }

    #[test]
    fn forge_names_parse() {
        assert_eq!(parse_forge("github"), Some(Forge::Github));
        assert_eq!(parse_forge("bitbucket"), Some(Forge::Bitbucket));
        assert_eq!(parse_forge("gitlab"), None);
    }
}
