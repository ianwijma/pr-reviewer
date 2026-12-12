//! Watched people on Bitbucket (M6b, decisions 161, 167, 168): the per-person PR poll, its
//! schedule and budget share, the workspace members search, and the add check.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use jiff::{SignedDuration, Timestamp};
use prr_core::model::{PersonCandidate, PrSummary, Section, WatchedReason};
use prr_forge::{ForgeError, ForgeResult, WatchedPersonRef};

use crate::client::{BITBUCKET_BUDGET_CAPACITY, BitbucketClient, pagelen, spare_budget};
use crate::inbox::{list_url, merge_row};
use crate::mapping::{Extras, map_summary, my_verdict_on};
use crate::review::pct;
use crate::wire::{WirePr, WireUser};

/// A person is polled again after this long.
pub const POLL_EVERY_MINUTES: i64 = 10;
/// Share of the spare budget (remaining above the 15 % reserve) the people polls may use, in percent.
pub const BUDGET_SHARE_PERCENT: u32 = 25;
/// Pages followed per person and workspace (50 PRs per page).
pub const MAX_PAGES: usize = 3;
/// The members of a workspace are cached this long.
const MEMBERS_TTL: SignedDuration = SignedDuration::from_hours(1);
/// Pages of the members list read at most.
const MEMBERS_MAX_PAGES: usize = 10;
/// Candidates a search returns at most.
const MAX_CANDIDATES: usize = 25;

/// Calls the people polls may use with `remaining` tokens left in the bucket. The hourly total
/// is capped the same way on the full bucket (see [`hourly_left`]).
pub fn people_cap(remaining: u32) -> usize {
    (spare_budget(remaining) * BUDGET_SHARE_PERCENT / 100) as usize
}

/// `(workspace, user_id)`.
pub type PersonKey = (String, String);

/// What the people polls remember between cycles (in memory; a restart polls once).
#[derive(Debug, Default)]
pub struct PeopleState {
    last: HashMap<PersonKey, Timestamp>,
    cursor: usize,
    /// When each people call of the last hour was made (the hourly budget share).
    spent: Vec<Timestamp>,
    /// Per workspace: when read, and each member with the lowercase nickname.
    members: HashMap<String, (Timestamp, Vec<(PersonCandidate, String)>)>,
}

/// The people part of one inbox fetch.
#[derive(Debug, Clone, Default)]
pub struct PeopleCtx {
    pub people: Vec<WatchedPersonRef>,
    /// Workspaces holding a watched repo of the account (decision 167).
    pub workspaces: Vec<String>,
    pub state: Arc<Mutex<PeopleState>>,
}

/// What a poll round did.
#[derive(Debug, Default)]
pub struct PeoplePoll {
    pub rows: Vec<(PersonKey, Vec<PrSummary>)>,
    /// Pairs not refreshed this cycle: not due, over the budget share, or an error.
    pub kept: Vec<PersonKey>,
    pub warnings: Vec<String>,
    /// The viewer's `participated_on` per PR with a verdict (same as the repo fan-out collects).
    pub verdicts: Vec<(String, String)>,
}

/// Which `(workspace, person)` pairs a cycle polls: the due ones, round-robin from where the
/// last cycle stopped, at most `cap`. The caller marks each one with [`mark_polled`] after a
/// successful fetch.
pub fn plan_people(
    state: &mut PeopleState,
    pairs: &[PersonKey],
    now: Timestamp,
    cap: usize,
) -> (Vec<PersonKey>, Vec<PersonKey>) {
    let n = pairs.len();
    let mut polled: Vec<PersonKey> = Vec::new();
    if n > 0 && cap > 0 {
        let due_before = now
            .checked_sub(SignedDuration::from_mins(POLL_EVERY_MINUTES))
            .unwrap_or(Timestamp::UNIX_EPOCH);
        let start = state.cursor % n;
        let mut last_taken = None;
        for k in 0..n {
            if polled.len() >= cap {
                break;
            }
            let i = (start + k) % n;
            let due = state.last.get(&pairs[i]).is_none_or(|t| *t <= due_before);
            if due {
                polled.push(pairs[i].clone());
                last_taken = Some(i);
            }
        }
        if let Some(i) = last_taken {
            state.cursor = (i + 1) % n;
        }
    }
    let kept = pairs
        .iter()
        .filter(|p| !polled.contains(p))
        .cloned()
        .collect();
    (polled, kept)
}

/// Remember a pair as polled at `now` (only after its fetch worked).
pub fn mark_polled(state: &mut PeopleState, pair: &PersonKey, now: Timestamp) {
    state.last.insert(pair.clone(), now);
}

/// Calls the people polls may still make in the rolling hour ending at `now` (decision 161).
/// Forgets calls older than an hour.
pub fn hourly_left(state: &mut PeopleState, now: Timestamp) -> usize {
    let from = now
        .checked_sub(SignedDuration::from_hours(1))
        .unwrap_or(Timestamp::UNIX_EPOCH);
    state.spent.retain(|t| *t > from);
    people_cap(BITBUCKET_BUDGET_CAPACITY).saturating_sub(state.spent.len())
}

fn record_calls(state: &mut PeopleState, now: Timestamp, n: usize) {
    state.spent.extend(std::iter::repeat_n(now, n));
}

fn same_id(a: &str, b: &str) -> bool {
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

/// People whose id matches the PR author (free match in the repo fan-out).
pub fn author_reasons(people: &[WatchedPersonRef], w: &WirePr) -> Vec<WatchedReason> {
    let Some(a) = &w.author else {
        return Vec::new();
    };
    let ids = [a.uuid.as_deref(), a.account_id.as_deref()];
    people
        .iter()
        .filter(|p| {
            ids.iter()
                .flatten()
                .any(|id| same_id(id, &p.user_id) || same_id(id, &p.login))
        })
        .map(WatchedPersonRef::reason)
        .collect()
}

/// Add the People section and the reasons to a row.
pub fn mark_row(row: &mut PrSummary, reasons: Vec<WatchedReason>) {
    if reasons.is_empty() {
        return;
    }
    if !row.sections.contains(&Section::WatchedAuthor) {
        row.sections.push(Section::WatchedAuthor);
    }
    for r in reasons {
        if !row.watched_by.contains(&r) {
            row.watched_by.push(r);
        }
    }
}

/// An error that stops the cycle. Anything else for one person (401, 403, 404, 5xx, odd data)
/// skips that person this round (decision 168).
fn stops_cycle(e: &ForgeError) -> bool {
    matches!(
        e,
        ForgeError::RateLimited { .. }
            | ForgeError::SecondaryLimit { .. }
            | ForgeError::Offline
            | ForgeError::Timeout
    )
}

/// All open PRs of one person in one workspace: first page plus `next`, at most [`MAX_PAGES`],
/// each page one call of `allowance`. `Ok(None)` when the allowance ran out first.
async fn fetch_person(
    client: &BitbucketClient,
    ws: &str,
    user_id: &str,
    allowance: &mut usize,
) -> ForgeResult<Option<Vec<WirePr>>> {
    let mut url = list_url(
        client,
        &format!("/workspaces/{ws}/pullrequests/{}", pct(user_id)),
        Some(pagelen::PR_LIST),
    )?;
    let mut out = Vec::new();
    for _ in 0..MAX_PAGES {
        if *allowance == 0 {
            return Ok(None);
        }
        *allowance -= 1;
        let page = client.get_page::<WirePr>(&url).await?;
        out.extend(page.values);
        match page.next {
            Some(next) if client.is_own_url(&next) => url = next,
            _ => break,
        }
    }
    Ok(Some(out))
}

/// Poll the due people (see [`plan_people`]). Never fails because of one person.
pub async fn poll(
    client: &BitbucketClient,
    ctx: &PeopleCtx,
    viewer_id: &str,
) -> ForgeResult<PeoplePoll> {
    let mut out = PeoplePoll::default();
    let mut ids: Vec<&str> = Vec::new();
    for p in &ctx.people {
        if !ids.contains(&p.user_id.as_str()) {
            ids.push(&p.user_id);
        }
    }
    let pairs: Vec<PersonKey> = ctx
        .workspaces
        .iter()
        .flat_map(|ws| ids.iter().map(move |id| (ws.clone(), (*id).to_owned())))
        .collect();
    if pairs.is_empty() {
        return Ok(out);
    }
    let now = client.clock().now();
    let (polled, kept, cap) = {
        let mut st = ctx.state.lock().unwrap_or_else(|e| e.into_inner());
        let cap = people_cap(client.budget().remaining).min(hourly_left(&mut st, now));
        let (polled, kept) = plan_people(&mut st, &pairs, now, cap);
        (polled, kept, cap)
    };
    out.kept = kept;
    let mut allowance = cap;
    for (ws, uid) in polled {
        let before = allowance;
        let res = fetch_person(client, &ws, &uid, &mut allowance).await;
        {
            let mut st = ctx.state.lock().unwrap_or_else(|e| e.into_inner());
            record_calls(&mut st, now, before - allowance);
            // Only a cut-off attempt (budget, rate limit, offline) is retried at once; a person
            // who fails for his own reasons (404, 403) waits the normal ten minutes.
            if !matches!(&res, Ok(None)) && !res.as_ref().is_err_and(stops_cycle) {
                mark_polled(&mut st, &(ws.clone(), uid.clone()), now);
            }
        }
        match res {
            Ok(Some(list)) => {
                let reasons: Vec<WatchedReason> = ctx
                    .people
                    .iter()
                    .filter(|p| p.user_id == uid)
                    .map(WatchedPersonRef::reason)
                    .collect();
                let mut rows: Vec<PrSummary> = Vec::new();
                let mut index = HashMap::new();
                for w in &list {
                    // Only People: a review request in a repo that is not watched stays out
                    // (decision 165). In a watched repo the repo fan-out gives that section
                    // and `merge_row` puts both on one row.
                    if let Some(mut row) =
                        map_summary(w, None, Some(viewer_id), Vec::new(), Extras::default())
                    {
                        if let Some(on) = my_verdict_on(w, Some(viewer_id)) {
                            out.verdicts.push((row.pr_key.clone(), on));
                        }
                        mark_row(&mut row, reasons.clone());
                        merge_row(&mut rows, &mut index, row);
                    }
                }
                out.rows.push(((ws, uid), rows));
            }
            Ok(None) => out.kept.push((ws, uid)),
            Err(e) if stops_cycle(&e) => return Err(e),
            Err(e) => {
                tracing::warn!("watched person {uid} in {ws}: skipped this round: {e}");
                out.warnings.push(format!("{ws}: person skipped: {e}"));
                out.kept.push((ws, uid));
            }
        }
    }
    Ok(out)
}

fn candidate(u: &WireUser) -> Option<PersonCandidate> {
    let user_id = u.uuid.clone().or_else(|| u.account_id.clone())?;
    Some(PersonCandidate {
        login: u.account_id.clone().unwrap_or_else(|| user_id.clone()),
        display_name: u.display_name.clone().or_else(|| u.nickname.clone()),
        avatar_url: u
            .links
            .as_ref()
            .and_then(|l| l.avatar.as_ref())
            .and_then(|a| a.href.clone()),
        user_id,
    })
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
struct WireMember {
    user: Option<WireUser>,
}

/// Members of a workspace whose display name or nickname contains `q` (case-insensitive).
/// The member list is cached for an hour per workspace.
pub async fn members(
    client: &BitbucketClient,
    state: &Mutex<PeopleState>,
    workspace: &str,
    q: &str,
) -> ForgeResult<Vec<PersonCandidate>> {
    let now = client.clock().now();
    let cached = {
        let st = state.lock().unwrap_or_else(|e| e.into_inner());
        st.members
            .get(workspace)
            .filter(|(at, _)| now.duration_since(*at) < MEMBERS_TTL)
            .map(|(_, v)| v.clone())
    };
    let all = match cached {
        Some(v) => v,
        None => {
            let mut url = format!(
                "/workspaces/{}/members?pagelen={}",
                pct(workspace),
                pagelen::MEMBERS
            );
            let mut all: Vec<(PersonCandidate, String)> = Vec::new();
            for _ in 0..MEMBERS_MAX_PAGES {
                let page = client.get_page::<WireMember>(&url).await?;
                all.extend(page.values.iter().filter_map(|m| {
                    let u = m.user.as_ref()?;
                    let nick = u.nickname.clone().unwrap_or_default().to_lowercase();
                    candidate(u).map(|c| (c, nick))
                }));
                match page.next {
                    Some(next) if client.is_own_url(&next) => url = next,
                    _ => break,
                }
            }
            state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .members
                .insert(workspace.to_owned(), (now, all.clone()));
            all
        }
    };
    let needle = q.trim().to_lowercase();
    Ok(all
        .into_iter()
        .filter(|(c, nick)| {
            needle.is_empty()
                || c.display_name
                    .as_deref()
                    .is_some_and(|n| n.to_lowercase().contains(&needle))
                || nick.contains(&needle)
                || c.login.to_lowercase().contains(&needle)
        })
        .map(|(c, _)| c)
        .take(MAX_CANDIDATES)
        .collect())
}

/// The person behind a UUID or `account_id` (`GET /users/{id}`). `NotFound` when unknown.
pub async fn resolve(client: &BitbucketClient, id: &str) -> ForgeResult<PersonCandidate> {
    let bytes = client
        .get_json(&format!("/users/{}", pct(id.trim())))
        .await?;
    let u: WireUser =
        serde_json::from_value(bytes).map_err(|e| ForgeError::Decode(e.to_string()))?;
    candidate(&u).ok_or(ForgeError::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn pairs(n: usize) -> Vec<PersonKey> {
        (0..n)
            .map(|i| ("w".to_owned(), format!("{{u{i}}}")))
            .collect()
    }

    #[test]
    fn hourly_budget_is_counted_over_a_rolling_hour() {
        let mut st = PeopleState::default();
        let t0 = at("2026-12-11T10:00:00Z");
        let full = people_cap(BITBUCKET_BUDGET_CAPACITY);
        assert_eq!(hourly_left(&mut st, t0), full);
        record_calls(&mut st, t0, full - 3);
        // A minute later the cap still counts them: only 3 calls left.
        assert_eq!(hourly_left(&mut st, at("2026-12-11T10:01:00Z")), 3);
        record_calls(&mut st, at("2026-12-11T10:01:00Z"), 3);
        assert_eq!(hourly_left(&mut st, at("2026-12-11T10:59:00Z")), 0);
        // After an hour the first batch is forgotten.
        assert_eq!(hourly_left(&mut st, at("2026-12-11T11:00:30Z")), full - 3);
    }

    #[test]
    fn budget_share_is_a_quarter_of_the_spare_part() {
        // 900 tokens, 135 of them reserve: 765 spare, a quarter is 191.
        assert_eq!(people_cap(900), 191);
        assert_eq!(people_cap(135), 0);
        assert_eq!(people_cap(100), 0);
        assert_eq!(people_cap(535), 100);
    }

    #[test]
    fn people_are_due_after_ten_minutes_and_rotate() {
        let mut st = PeopleState::default();
        let p = pairs(5);
        let t0 = at("2026-12-11T10:00:00Z");
        // Cap 2: the first two, then the next two (round robin), then the last one.
        let (a, kept) = plan_people(&mut st, &p, t0, 2);
        assert_eq!(a, p[0..2].to_vec());
        assert_eq!(kept.len(), 3);
        a.iter().for_each(|k| mark_polled(&mut st, k, t0));
        let (b, _) = plan_people(&mut st, &p, t0, 2);
        assert_eq!(b, p[2..4].to_vec());
        b.iter().for_each(|k| mark_polled(&mut st, k, t0));
        let (c, _) = plan_people(&mut st, &p, t0, 2);
        assert_eq!(c, vec![p[4].clone()]);
        c.iter().for_each(|k| mark_polled(&mut st, k, t0));
        // All polled a moment ago: none is due for 10 minutes.
        let (none, kept) = plan_people(&mut st, &p, at("2026-12-11T10:09:59Z"), 5);
        assert!(none.is_empty());
        assert_eq!(kept.len(), 5);
        let (again, _) = plan_people(&mut st, &p, at("2026-12-11T10:10:00Z"), 2);
        assert_eq!(again.len(), 2);
    }

    #[test]
    fn zero_cap_polls_nobody() {
        let mut st = PeopleState::default();
        let p = pairs(2);
        let (polled, kept) = plan_people(&mut st, &p, at("2026-12-11T10:00:00Z"), 0);
        assert!(polled.is_empty());
        assert_eq!(kept, p);
    }
}
