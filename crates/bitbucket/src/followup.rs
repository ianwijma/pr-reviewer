//! M9 reads: where a PR ended up (merge watch) and the PRs of a repo created since a time
//! (follow-up scan).

use jiff::Timestamp;
use prr_core::model::{PrRef, PrState};
use prr_forge::{ForgeError, ForgeResult, PrOutcome, RepoPrBrief};
use serde_json::Value;

use crate::client::{BitbucketClient, pagelen};
use crate::review::{pct, pr_path};

fn time_at(v: &Value, key: &str) -> Option<Timestamp> {
    v.get(key)?.as_str()?.parse().ok()
}

fn plain(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Bitbucket has no merge time on the PR: `updated_on` is the last change, which for a
/// merged or declined PR is the merge or the decline.
pub async fn pr_outcome(client: &BitbucketClient, pr: &PrRef) -> ForgeResult<PrOutcome> {
    let v = client
        .get_json(&format!("{}?fields=state,updated_on", pr_path(pr)?))
        .await?;
    let at = time_at(&v, "updated_on");
    Ok(match v.get("state").and_then(Value::as_str) {
        Some("MERGED") => PrOutcome {
            state: PrState::Merged,
            at,
        },
        Some("DECLINED" | "SUPERSEDED") => PrOutcome {
            state: PrState::Closed,
            at,
        },
        _ => PrOutcome {
            state: PrState::Open,
            at: None,
        },
    })
}

pub async fn list_prs_created_since(
    client: &BitbucketClient,
    workspace: &str,
    repo: &str,
    since: Timestamp,
) -> ForgeResult<Vec<RepoPrBrief>> {
    if !plain(workspace) || !plain(repo) {
        return Err(ForgeError::NotFound);
    }
    let q = format!("created_on>={}", since.strftime("%Y-%m-%dT%H:%M:%S+00:00"));
    let path = format!(
        "/repositories/{workspace}/{repo}/pullrequests?q={}&sort=-created_on\
         &state=OPEN&state=MERGED&state=DECLINED&state=SUPERSEDED",
        pct(&q)
    );
    let items: Vec<Value> = client.get_all(&path, pagelen::PR_LIST).await?;
    Ok(items
        .iter()
        .filter_map(|p| {
            let number = p.get("id")?.as_u64()?;
            let created_at = time_at(p, "created_on").filter(|c| *c >= since)?;
            let text = |k: &str| {
                p.get(k)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            Some(RepoPrBrief {
                number: u32::try_from(number).unwrap_or(u32::MAX),
                title: text("title"),
                body: text("description"),
                url: p
                    .pointer("/links/html/href")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                created_at,
            })
        })
        .collect())
}
