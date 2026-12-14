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

/// At most this many pages of the window listing.
const MAX_PAGES: usize = 3;

/// Bitbucket has no merge time on the PR: `updated_on` is the last change (a later comment
/// moves it), so a merged PR reads the activity feed once for its `MERGED` update and keeps
/// `updated_on` only as the fallback. A declined PR keeps `updated_on`.
pub async fn pr_outcome(client: &BitbucketClient, pr: &PrRef) -> ForgeResult<PrOutcome> {
    let v = client
        .get_json(&format!("{}?fields=state,updated_on", pr_path(pr)?))
        .await?;
    let at = time_at(&v, "updated_on");
    Ok(match v.get("state").and_then(Value::as_str) {
        Some("MERGED") => PrOutcome {
            state: PrState::Merged,
            at: merged_at(client, pr).await.or(at),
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

/// The date of the newest `MERGED` update of the first activity page (one call). Any failure
/// is `None`: the caller falls back to `updated_on`.
async fn merged_at(client: &BitbucketClient, pr: &PrRef) -> Option<Timestamp> {
    let path = format!(
        "{}/activity?pagelen={}",
        pr_path(pr).ok()?,
        pagelen::PR_LIST
    );
    let page = client.get_page::<Value>(&path).await.ok()?;
    let merged = merged_update(&page.values);
    if merged.is_none() && page.next.is_some() {
        tracing::warn!(
            pr = %pr.number,
            "bitbucket activity feed has more pages; only the first was read for the merge time"
        );
    }
    merged
}

fn merged_update(feed: &[Value]) -> Option<Timestamp> {
    feed.iter()
        .filter_map(|e| e.get("update"))
        .filter(|u| u.get("state").and_then(Value::as_str) == Some("MERGED"))
        .filter_map(|u| time_at(u, "date"))
        .max()
}

/// `created_on` bounded on both ends: `since <= created < until`.
fn window_query(since: Timestamp, until: Timestamp) -> String {
    let fmt = "%Y-%m-%dT%H:%M:%S+00:00";
    format!(
        "created_on>={} AND created_on<{}",
        since.strftime(fmt),
        until.strftime(fmt)
    )
}

pub async fn list_prs_created_since(
    client: &BitbucketClient,
    workspace: &str,
    repo: &str,
    since: Timestamp,
    until: Timestamp,
) -> ForgeResult<Vec<RepoPrBrief>> {
    if !plain(workspace) || !plain(repo) {
        return Err(ForgeError::NotFound);
    }
    let q = window_query(since, until);
    let mut url = format!(
        "/repositories/{workspace}/{repo}/pullrequests?q={}&sort=-created_on\
         &state=OPEN&state=MERGED&state=DECLINED&state=SUPERSEDED&pagelen={}",
        pct(&q),
        pagelen::PR_LIST
    );
    let mut items: Vec<Value> = Vec::new();
    for read in 1..=MAX_PAGES {
        let page = client.get_page::<Value>(&url).await?;
        items.extend(page.values);
        match page.next {
            Some(next) if client.is_own_url(&next) => {
                if read == MAX_PAGES {
                    tracing::warn!(
                        workspace,
                        repo,
                        max_pages = MAX_PAGES,
                        "bitbucket follow-up window has more pages; results are capped"
                    );
                    break;
                }
                url = next;
            }
            _ => break,
        }
    }
    Ok(items
        .iter()
        .filter_map(|p| {
            let number = p.get("id")?.as_u64()?;
            let created_at = time_at(p, "created_on").filter(|c| *c >= since && *c < until)?;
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn merge_time_is_the_merged_update_not_the_last_change() {
        let feed = [
            json!({ "comment": { "created_on": "2026-12-05T09:00:00+00:00" } }),
            json!({ "update": { "state": "MERGED", "date": "2026-12-02T10:00:00+00:00" } }),
            json!({ "update": { "state": "OPEN", "date": "2026-12-01T10:00:00+00:00" } }),
        ];
        assert_eq!(
            merged_update(&feed),
            Some("2026-12-02T10:00:00Z".parse().unwrap())
        );
        assert_eq!(merged_update(&feed[2..]), None);
    }

    #[test]
    fn window_query_has_both_bounds() {
        let since: Timestamp = "2026-12-01T10:00:00Z".parse().unwrap();
        let until: Timestamp = "2026-12-15T10:00:00Z".parse().unwrap();
        assert_eq!(
            window_query(since, until),
            "created_on>=2026-12-01T10:00:00+00:00 AND created_on<2026-12-15T10:00:00+00:00"
        );
    }
}
