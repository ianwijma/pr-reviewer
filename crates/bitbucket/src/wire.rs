//! Wire structs of the Bitbucket REST 2.0 API. Everything is optional and
//! `#[serde(default)]`: strict types break on real data (plan section 6).

use serde::Deserialize;

/// One page of a paged collection. Follow `next` only; never build page URLs.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Page<T> {
    pub values: Vec<T>,
    pub next: Option<String>,
    pub size: Option<u64>,
    pub page: Option<u64>,
    pub pagelen: Option<u64>,
}

impl<T> Default for Page<T> {
    fn default() -> Self {
        Self {
            values: Vec::new(),
            next: None,
            size: None,
            page: None,
            pagelen: None,
        }
    }
}

/// `GET /user`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireUser {
    pub uuid: Option<String>,
    pub account_id: Option<String>,
    pub nickname: Option<String>,
    pub display_name: Option<String>,
    pub links: Option<WireLinks>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireLinks {
    pub avatar: Option<WireLink>,
    pub html: Option<WireLink>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireLink {
    pub href: Option<String>,
}

/// Error body: `{"type":"error","error":{"message":"..."}}`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireError {
    pub error: Option<WireErrorDetail>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WireErrorDetail {
    pub message: Option<String>,
    pub detail: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_tolerates_missing_keys() {
        let p: Page<serde_json::Value> = serde_json::from_str("{}").unwrap();
        assert!(p.values.is_empty() && p.next.is_none());
        let p: Page<WireUser> =
            serde_json::from_str(r#"{"values":[{"nickname":"a","extra":1}],"next":"https://x/2"}"#)
                .unwrap();
        assert_eq!(p.values[0].nickname.as_deref(), Some("a"));
        assert_eq!(p.next.as_deref(), Some("https://x/2"));
    }
}
