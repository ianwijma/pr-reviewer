//! M9 reads: where a PR ended up (merge watch) and the PRs of a repo created since a time
//! (follow-up scan). REST, one call per page.

use jiff::Timestamp;
use prr_core::model::{PrRef, PrState};
use prr_forge::{ForgeError, ForgeResult, PrOutcome, RepoPrBrief};
use serde_json::Value;

use crate::client::GitHubClient;
use crate::review::{check_ref, plain};

const PER_PAGE: usize = 100;
/// 300 PRs created within the window is far more than a repo opens in 14 days.
const MAX_PAGES: usize = 3;

fn time_at(v: &Value, key: &str) -> Option<Timestamp> {
    v.get(key)?.as_str()?.parse().ok()
}

pub async fn pr_outcome(client: &GitHubClient, pr: &PrRef) -> ForgeResult<PrOutcome> {
    check_ref(pr)?;
    let (v, _) = client
        .get_path(&format!(
            "/repos/{}/{}/pulls/{}",
            pr.owner, pr.repo, pr.number
        ))
        .await?;
    if let Some(at) = time_at(&v, "merged_at") {
        return Ok(PrOutcome {
            state: PrState::Merged,
            at: Some(at),
        });
    }
    if v.get("state").and_then(Value::as_str) == Some("closed") {
        return Ok(PrOutcome {
            state: PrState::Closed,
            at: time_at(&v, "closed_at"),
        });
    }
    Ok(PrOutcome {
        state: PrState::Open,
        at: None,
    })
}

pub async fn list_prs_created_since(
    client: &GitHubClient,
    owner: &str,
    repo: &str,
    since: Timestamp,
    until: Timestamp,
) -> ForgeResult<Vec<RepoPrBrief>> {
    if !plain(owner) || !plain(repo) {
        return Err(ForgeError::NotFound);
    }
    // The search API takes a created range, so an old window is reached directly (the pulls
    // list only holds the newest PRs within its page cap). Both ends are inclusive there; the
    // caller keeps `created < until`.
    let fmt = "%Y-%m-%dT%H:%M:%SZ";
    let range = format!("{}..{}", since.strftime(fmt), until.strftime(fmt));
    let mut out = Vec::new();
    for page in 1..=MAX_PAGES {
        let (v, _) = client
            .get_path(&format!(
                "/search/issues?q=repo:{owner}/{repo}+is:pr+created:{range}\
                 &sort=created&order=desc&per_page={PER_PAGE}&page={page}"
            ))
            .await?;
        let arr = v
            .get("items")
            .and_then(Value::as_array)
            .ok_or_else(|| ForgeError::Decode("search: expected items".into()))?;
        for p in arr {
            let (Some(number), Some(created_at)) = (
                p.get("number").and_then(Value::as_u64),
                time_at(p, "created_at"),
            ) else {
                continue;
            };
            if created_at < since || created_at >= until {
                continue;
            }
            out.push(RepoPrBrief {
                number: u32::try_from(number).unwrap_or(u32::MAX),
                title: p
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                body: p
                    .get("body")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                url: p
                    .get("html_url")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                created_at,
            });
        }
        if arr.len() < PER_PAGE {
            break;
        }
    }
    Ok(out)
}
