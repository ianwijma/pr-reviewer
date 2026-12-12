//! M9 metrics (spec `docs/specs/m9-metrics.md` section 4, decisions 188-195, 128): the pure
//! calculations behind `GET /api/metrics`, the report types, and the storage of `metric_pr`,
//! `metric_followup` and the daily AI prune. Everything is UTC. Nothing leaves the machine
//! (decision 21).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::db::{Db, DbResult};

/// Days after a merge in which a revert or fix-up counts (decision 191).
pub const FOLLOWUP_DAYS: i64 = 14;
/// A precision row with more than this share dismissed gets a note (decision 193), in percent.
pub const ALARM_PERCENT: i64 = 70;

// ---------------------------------------------------------------------------
// Report types (`GET /api/metrics`)

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MetricsRange {
    pub from: Timestamp,
    pub to: Timestamp,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MetricsByForge {
    pub github: u32,
    pub bitbucket: u32,
}

/// The four tiles. `None` = no samples.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MetricsTiles {
    /// P75 of focused review time per PR (decision 188), milliseconds.
    pub p75_review_ms: Option<f64>,
    /// P50 of focused review time per PR, milliseconds (the trend chart legend).
    pub p50_review_ms: Option<f64>,
    /// P75 of time to first action (decision 189), milliseconds.
    pub p75_first_action_ms: Option<f64>,
    pub prs_reviewed: u32,
    pub prs_reviewed_by_forge: MetricsByForge,
    /// Median share of files viewed per PR, 0..1.
    pub median_depth: Option<f64>,
    pub comments_per100_lines: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TimeInReviewPoint {
    /// `YYYY-MM-DD`; for 90 days the Monday of the ISO week.
    pub day: String,
    pub p50_ms: Option<f64>,
    pub p75_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DepthSpeedPoint {
    pub pr_key: String,
    pub repo: String,
    #[ts(type = "number")]
    pub number: i64,
    pub title: String,
    pub focus_ms: f64,
    pub depth: Option<f64>,
    pub comments_per100_lines: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PrecisionRow {
    pub category: String,
    pub engine: String,
    pub accepted: u32,
    pub dismissed: u32,
    /// accepted / (accepted + dismissed).
    pub precision: Option<f64>,
    /// More than 70 % dismissed (decision 193).
    pub alarm: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FollowupKind {
    Revert,
    Fixup,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FollowupItem {
    pub pr_key: String,
    pub title: String,
    pub kind: FollowupKind,
    /// When the approved PR merged (the "N days after" of a row counts from here).
    pub merged_at: Timestamp,
    pub other_title: String,
    pub other_url: Option<String>,
    pub other_created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WindowItem {
    pub pr_key: String,
    pub title: String,
    pub merged_at: Timestamp,
    pub window_ends: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MetricsReverts {
    pub approved_merged: u32,
    /// PRs I approved in the period that are neither merged nor closed.
    pub approved_not_merged: u32,
    pub followups: Vec<FollowupItem>,
    pub in_window: Vec<WindowItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MetricsRepo {
    pub forge: String,
    /// `host/owner/repo`.
    pub repo: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MetricsReport {
    pub range: MetricsRange,
    pub tiles: MetricsTiles,
    pub previous: MetricsTiles,
    pub time_in_review: Vec<TimeInReviewPoint>,
    pub depth_speed: Vec<DepthSpeedPoint>,
    pub precision: Vec<PrecisionRow>,
    pub reverts: MetricsReverts,
    pub repos: Vec<MetricsRepo>,
}

// ---------------------------------------------------------------------------
// Input rows

#[derive(Debug, Clone, PartialEq)]
pub struct EventRow {
    pub pr_key: String,
    /// `open`, `focus`, `fileView`, `comment`, `verdict`, `merge`.
    pub kind: String,
    pub visible_ms: Option<i64>,
    pub path: Option<String>,
    pub detail: Option<String>,
    pub at: Timestamp,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PrRow {
    pub pr_key: String,
    pub forge: String,
    pub repo: String,
    pub number: i64,
    pub title: String,
    pub url: Option<String>,
    pub files_total: Option<i64>,
    pub lines_changed: Option<i64>,
    pub first_seen_at: Option<Timestamp>,
    pub approved_at: Option<Timestamp>,
    pub merged_at: Option<Timestamp>,
    pub closed_at: Option<Timestamp>,
    pub merge_checked_at: Option<Timestamp>,
    pub followup_checked_at: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingRow {
    pub pr_key: String,
    pub category: String,
    pub engine: String,
    /// `accepted` or `dismissed`.
    pub status: String,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FollowupRow {
    pub pr_key: String,
    pub kind: FollowupKind,
    pub other_pr_key: String,
    pub other_title: String,
    pub other_url: Option<String>,
    pub other_created_at: Timestamp,
}

#[derive(Debug, Clone, Default)]
pub struct MetricsInput {
    pub events: Vec<EventRow>,
    pub prs: Vec<PrRow>,
    pub findings: Vec<FindingRow>,
    pub followups: Vec<FollowupRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricsFilter {
    /// 7, 30 or 90 (checked by the route).
    pub days: u32,
    pub forge: Option<String>,
    /// `host/owner/repo`.
    pub repo: Option<String>,
}

// ---------------------------------------------------------------------------
// Small pure functions

/// Nearest-rank percentile on a sorted copy: rank = ceil(p/100 * n), 1-based. Empty -> `None`.
pub fn percentile(samples: &[f64], p: f64) -> Option<f64> {
    if samples.is_empty() {
        return None;
    }
    let mut v = samples.to_vec();
    v.sort_by(f64::total_cmp);
    // `p * n / 100` keeps whole percents exact (0.7 * 10 would round up).
    let rank = (p * v.len() as f64 / 100.0).ceil().max(1.0) as usize;
    v.get(rank.min(v.len()) - 1).copied()
}

/// The PR a follow-up candidate is compared with.
#[derive(Debug, Clone, Copy)]
pub struct OriginalPr<'a> {
    pub number: u32,
    pub title: &'a str,
    pub url: Option<&'a str>,
}

#[derive(Debug, Clone, Copy)]
pub struct OtherPr<'a> {
    pub title: &'a str,
    pub body: &'a str,
}

/// `#N` with no digit after it.
fn mentions_number(text: &str, number: u32) -> bool {
    let needle = format!("#{number}");
    text.match_indices(&needle).any(|(i, _)| {
        text[i + needle.len()..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_ascii_digit())
    })
}

fn mentions_url(text: &str, url: &str) -> bool {
    if url.is_empty() {
        return false;
    }
    text.match_indices(url).any(|(i, _)| {
        text[i + url.len()..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_ascii_digit())
    })
}

/// Decision 191. A revert is not also a fix-up.
pub fn classify_followup(original: OriginalPr<'_>, other: OtherPr<'_>) -> Option<FollowupKind> {
    let links = |text: &str| {
        mentions_number(text, original.number)
            || original.url.is_some_and(|u| mentions_url(text, u))
    };
    let linked = links(other.title) || links(other.body);
    let title = other.title.to_lowercase();
    if title.trim_start().starts_with("revert") {
        let original_title = original.title.trim().to_lowercase();
        let names_title = !original_title.is_empty() && title.contains(&original_title);
        return (linked || names_title).then_some(FollowupKind::Revert);
    }
    (linked && title.contains("fix")).then_some(FollowupKind::Fixup)
}

/// `merged_at <= created_at < merged_at + 14 days`.
pub fn in_window(merged_at: Timestamp, created_at: Timestamp) -> bool {
    created_at >= merged_at && created_at < window_end(merged_at)
}

pub fn window_end(merged_at: Timestamp) -> Timestamp {
    merged_at
        .checked_add(SignedDuration::from_hours(24 * FOLLOWUP_DAYS))
        .unwrap_or(merged_at)
}

/// Should the follow-up scan of a merged PR run now? Hourly while the window is open, plus one
/// final scan after it ended (spec 4.2).
pub fn followup_due(merged_at: Timestamp, checked_at: Option<Timestamp>, now: Timestamp) -> bool {
    let end = window_end(merged_at);
    match checked_at {
        None => true,
        Some(c) if now < end => now.duration_since(c) >= SignedDuration::from_hours(1),
        Some(c) => c < end,
    }
}

/// Days after the window end up to which a never-scanned PR still gets its final scan.
pub const FOLLOWUP_GRACE_DAYS: i64 = 2;

/// A merged PR never scanned whose window ended more than [`FOLLOWUP_GRACE_DAYS`] ago (a
/// backfilled old approval): it is marked done without a forge call, the scan stamp being the
/// window end, so [`followup_due`] is false from then on.
pub fn followup_expired(
    merged_at: Timestamp,
    checked_at: Option<Timestamp>,
    now: Timestamp,
) -> bool {
    let limit = window_end(merged_at)
        .checked_add(SignedDuration::from_hours(24 * FOLLOWUP_GRACE_DAYS))
        .unwrap_or(merged_at);
    checked_at.is_none() && now >= limit
}

/// One precision row, or `None` without decided findings.
pub fn precision_row(
    category: &str,
    engine: &str,
    accepted: u32,
    dismissed: u32,
) -> Option<PrecisionRow> {
    let decided = accepted + dismissed;
    if decided == 0 {
        return None;
    }
    Some(PrecisionRow {
        category: category.to_owned(),
        engine: engine.to_owned(),
        accepted,
        dismissed,
        precision: Some(f64::from(accepted) / f64::from(decided)),
        // Integer maths: exactly 70 % is not an alarm.
        alarm: i64::from(dismissed) * 100 > i64::from(decided) * ALARM_PERCENT,
    })
}

/// Share of files viewed, capped at 1. `None` without a known file count.
pub fn depth(distinct_files_viewed: usize, files_total: Option<i64>) -> Option<f64> {
    let total = files_total.filter(|t| *t > 0)?;
    Some((distinct_files_viewed as f64 / total as f64).min(1.0))
}

/// Comments per 100 changed lines. `None` without a known, positive line count.
pub fn comments_per_100_lines(comments: usize, lines: Option<i64>) -> Option<f64> {
    let lines = lines.filter(|l| *l > 0)?;
    Some(comments as f64 / lines as f64 * 100.0)
}

fn utc_date(ts: Timestamp) -> Date {
    ts.to_zoned(TimeZone::UTC).date()
}

/// Bucket label of `ts`: the day, or the Monday of its ISO week.
pub fn bucket_of(ts: Timestamp, weekly: bool) -> String {
    let d = utc_date(ts);
    if weekly {
        let back = i64::from(d.weekday().to_monday_zero_offset());
        d.checked_sub(back.days()).unwrap_or(d).to_string()
    } else {
        d.to_string()
    }
}

/// All bucket labels from `from` to `to`, in order.
pub fn buckets(from: Timestamp, to: Timestamp, weekly: bool) -> Vec<String> {
    let step = if weekly { 7 } else { 1 };
    let last = bucket_of(to, weekly);
    let mut cur = bucket_of(from, weekly);
    let mut out = Vec::new();
    while cur <= last && out.len() < 400 {
        out.push(cur.clone());
        let Ok(d) = cur.parse::<Date>() else { break };
        let Ok(next) = d.checked_add(step.days()) else {
            break;
        };
        cur = next.to_string();
    }
    out
}

/// `forge` and `host/owner/repo` of a `forge:host/owner/repo#N` key.
pub fn split_pr_key(key: &str) -> (&str, &str) {
    let (forge, rest) = key.split_once(':').unwrap_or(("", key));
    let repo = rest.rsplit_once('#').map_or(rest, |(r, _)| r);
    (forge, repo)
}

// ---------------------------------------------------------------------------
// The report

/// A PR with a verdict of mine in a period.
struct Reviewed<'a> {
    key: &'a str,
    last_verdict: Timestamp,
    opened: bool,
    focus_ms: f64,
    depth: Option<f64>,
    comments: usize,
}

struct Period<'a> {
    reviewed: Vec<Reviewed<'a>>,
    first_action_ms: Vec<f64>,
}

fn period<'a>(
    by_pr: &HashMap<&'a str, Vec<&'a EventRow>>,
    prs: &HashMap<&str, &PrRow>,
    start: Timestamp,
    end: Timestamp,
) -> Period<'a> {
    let in_period = |t: Timestamp| t >= start && t < end;
    let mut reviewed = Vec::new();
    let mut first_action_ms = Vec::new();
    let mut keys: Vec<&&str> = by_pr.keys().collect();
    keys.sort();
    for key in keys {
        let events = &by_pr[*key];
        let pr = prs.get(*key);
        if let Some(last_verdict) = events
            .iter()
            .filter(|e| e.kind == "verdict" && in_period(e.at))
            .map(|e| e.at)
            .max()
        {
            let upto = || events.iter().filter(|e| e.at <= last_verdict);
            let focus: i64 = upto()
                .filter(|e| e.kind == "focus")
                .filter_map(|e| e.visible_ms)
                .sum();
            let files: HashSet<&str> = upto()
                .filter(|e| e.kind == "fileView")
                .filter_map(|e| e.path.as_deref())
                .collect();
            reviewed.push(Reviewed {
                key,
                last_verdict,
                opened: upto().any(|e| e.kind == "open"),
                focus_ms: focus as f64,
                depth: depth(files.len(), pr.and_then(|p| p.files_total)),
                comments: upto().filter(|e| e.kind == "comment").count(),
            });
        }
        // Time to first action (decision 189).
        // The inbox time counts only when nothing of mine came before it; a PR opened by link
        // or first seen after an upgrade starts at my first open instead.
        let first_open = events
            .iter()
            .filter(|e| e.kind == "open")
            .map(|e| e.at)
            .min();
        let first_mine = events
            .iter()
            .filter(|e| e.kind == "open" || e.kind == "comment" || e.kind == "verdict")
            .map(|e| e.at)
            .min();
        let start_at = match pr.and_then(|p| p.first_seen_at) {
            Some(seen) if first_mine.is_none_or(|m| m >= seen) => Some(seen),
            _ => first_open,
        };
        if let Some(s) = start_at
            && let Some(action) = events
                .iter()
                .filter(|e| (e.kind == "comment" || e.kind == "verdict") && e.at >= s)
                .map(|e| e.at)
                .min()
            && in_period(action)
        {
            first_action_ms.push(action.duration_since(s).as_millis() as f64);
        }
    }
    Period {
        reviewed,
        first_action_ms,
    }
}

fn tiles(p: &Period<'_>, prs: &HashMap<&str, &PrRow>) -> MetricsTiles {
    let opened: Vec<&Reviewed<'_>> = p.reviewed.iter().filter(|r| r.opened).collect();
    let focus: Vec<f64> = opened.iter().map(|r| r.focus_ms).collect();
    let depths: Vec<f64> = opened.iter().filter_map(|r| r.depth).collect();
    let mut by_forge = MetricsByForge::default();
    for r in &p.reviewed {
        match split_pr_key(r.key).0 {
            "github" => by_forge.github += 1,
            "bitbucket" => by_forge.bitbucket += 1,
            _ => {}
        }
    }
    let (mut comments, mut lines) = (0usize, 0i64);
    for r in &p.reviewed {
        if let Some(l) = prs
            .get(r.key)
            .and_then(|pr| pr.lines_changed)
            .filter(|l| *l > 0)
        {
            comments += r.comments;
            lines += l;
        }
    }
    MetricsTiles {
        p75_review_ms: percentile(&focus, 75.0),
        p50_review_ms: percentile(&focus, 50.0),
        p75_first_action_ms: percentile(&p.first_action_ms, 75.0),
        prs_reviewed: u32::try_from(p.reviewed.len()).unwrap_or(u32::MAX),
        prs_reviewed_by_forge: by_forge,
        median_depth: percentile(&depths, 50.0),
        comments_per100_lines: comments_per_100_lines(comments, Some(lines)),
    }
}

/// Build the whole report for the period ending at `now`, with the filters applied.
pub fn build_report(input: &MetricsInput, filter: &MetricsFilter, now: Timestamp) -> MetricsReport {
    let len = SignedDuration::from_hours(24 * i64::from(filter.days));
    let from = now.checked_sub(len).unwrap_or(now);
    let prev_from = from.checked_sub(len).unwrap_or(from);
    // The period includes `now` itself.
    let end = now.checked_add(SignedDuration::from_secs(1)).unwrap_or(now);
    let keep = |key: &str| {
        let (forge, repo) = split_pr_key(key);
        filter.forge.as_deref().is_none_or(|f| f == forge)
            && filter.repo.as_deref().is_none_or(|r| r == repo)
    };
    let prs: HashMap<&str, &PrRow> = input
        .prs
        .iter()
        .filter(|p| keep(&p.pr_key))
        .map(|p| (p.pr_key.as_str(), p))
        .collect();
    let mut by_pr: HashMap<&str, Vec<&EventRow>> = HashMap::new();
    for e in input.events.iter().filter(|e| keep(&e.pr_key)) {
        by_pr.entry(e.pr_key.as_str()).or_default().push(e);
    }
    let current = period(&by_pr, &prs, from, end);
    let before = period(&by_pr, &prs, prev_from, from);

    // Time in review and the scatter: PRs I reviewed and opened.
    let weekly = filter.days >= 90;
    // Exactly `days` daily buckets ending today (the period starts part way into the first
    // day, which would make one more); weekly buckets cover the weeks the period touches.
    let first_bucket = if weekly {
        from
    } else {
        now.checked_sub(SignedDuration::from_hours(
            24 * (i64::from(filter.days) - 1),
        ))
        .unwrap_or(from)
    };
    let mut samples: BTreeMap<String, Vec<f64>> = buckets(first_bucket, now, weekly)
        .into_iter()
        .map(|b| (b, Vec::new()))
        .collect();
    let mut depth_speed = Vec::new();
    for r in current.reviewed.iter().filter(|r| r.opened) {
        if let Some(v) = samples.get_mut(&bucket_of(r.last_verdict, weekly)) {
            v.push(r.focus_ms);
        }
        let pr = prs.get(r.key);
        let lines = pr.and_then(|p| p.lines_changed);
        depth_speed.push(DepthSpeedPoint {
            pr_key: r.key.to_owned(),
            repo: pr.map_or_else(|| split_pr_key(r.key).1.to_owned(), |p| p.repo.clone()),
            number: pr.map_or_else(
                || {
                    r.key
                        .rsplit_once('#')
                        .and_then(|(_, n)| n.parse().ok())
                        .unwrap_or(0)
                },
                |p| p.number,
            ),
            title: pr.map(|p| p.title.clone()).unwrap_or_default(),
            focus_ms: r.focus_ms,
            depth: r.depth,
            comments_per100_lines: comments_per_100_lines(r.comments, lines),
        });
    }
    let time_in_review = samples
        .into_iter()
        .map(|(day, v)| TimeInReviewPoint {
            day,
            p50_ms: percentile(&v, 50.0),
            p75_ms: percentile(&v, 75.0),
        })
        .collect();

    // AI precision: findings decided in the period (decision 193).
    let mut counts: BTreeMap<(&str, &str), (u32, u32)> = BTreeMap::new();
    for f in input
        .findings
        .iter()
        .filter(|f| keep(&f.pr_key) && f.updated_at >= from && f.updated_at < end)
    {
        let c = counts.entry((&f.category, &f.engine)).or_default();
        match f.status.as_str() {
            "accepted" => c.0 += 1,
            "dismissed" => c.1 += 1,
            _ => {}
        }
    }
    let precision = counts
        .into_iter()
        .filter_map(|((cat, eng), (a, d))| precision_row(cat, eng, a, d))
        .collect();

    // Reverts and fix-ups of PRs I approved and that merged in the period (decision 191).
    let mut approved: Vec<&PrRow> = prs
        .values()
        .copied()
        .filter(|p| p.approved_at.is_some() && p.merged_at.is_some())
        .collect();
    approved.sort_by(|a, b| a.pr_key.cmp(&b.pr_key));
    let merged_in_period: HashSet<&str> = approved
        .iter()
        .filter(|p| p.merged_at.is_some_and(|m| m >= from && m < end))
        .map(|p| p.pr_key.as_str())
        .collect();
    let mut followups: Vec<FollowupItem> = input
        .followups
        .iter()
        .filter(|f| merged_in_period.contains(f.pr_key.as_str()))
        .filter_map(|f| {
            let pr = prs.get(f.pr_key.as_str())?;
            Some(FollowupItem {
                pr_key: f.pr_key.clone(),
                title: pr.title.clone(),
                kind: f.kind,
                merged_at: pr.merged_at?,
                other_title: f.other_title.clone(),
                other_url: f.other_url.clone(),
                other_created_at: f.other_created_at,
            })
        })
        .collect();
    followups.sort_by(|a, b| {
        b.other_created_at
            .cmp(&a.other_created_at)
            .then_with(|| a.pr_key.cmp(&b.pr_key))
    });
    let in_window_items = approved
        .iter()
        .filter_map(|p| {
            let m = p.merged_at?;
            (m <= now && now < window_end(m)).then(|| WindowItem {
                pr_key: p.pr_key.clone(),
                title: p.title.clone(),
                merged_at: m,
                window_ends: window_end(m),
            })
        })
        .collect();

    // Every known repo, unfiltered, for the filter menu.
    let repos: BTreeSet<MetricsRepo> = input
        .prs
        .iter()
        .map(|p| MetricsRepo {
            forge: p.forge.clone(),
            repo: p.repo.clone(),
        })
        .collect();

    MetricsReport {
        range: MetricsRange { from, to: now },
        tiles: tiles(&current, &prs),
        previous: tiles(&before, &prs),
        time_in_review,
        depth_speed,
        precision,
        reverts: MetricsReverts {
            approved_merged: u32::try_from(merged_in_period.len()).unwrap_or(u32::MAX),
            approved_not_merged: u32::try_from(
                prs.values()
                    .filter(|p| {
                        p.merged_at.is_none()
                            && p.closed_at.is_none()
                            && p.approved_at.is_some_and(|a| a >= from && a < end)
                    })
                    .count(),
            )
            .unwrap_or(u32::MAX),
            followups,
            in_window: in_window_items,
        },
        repos: repos.into_iter().collect(),
    }
}

// ---------------------------------------------------------------------------
// Storage

/// A PR the metrics should know about (sync, the review screen). `first_seen_at` is only
/// written while the row has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricPrSeen {
    pub pr_key: String,
    pub forge: String,
    /// `host/owner/repo`.
    pub repo: String,
    pub number: i64,
    pub title: String,
    pub url: Option<String>,
    pub files_total: Option<i64>,
    pub lines_changed: Option<i64>,
    pub first_seen_at: Option<Timestamp>,
}

impl MetricPrSeen {
    /// From an inbox summary. A zero file or line count counts as unknown (Bitbucket reports
    /// none until the files are read).
    pub fn from_summary(pr: &crate::model::PrSummary, first_seen_at: Option<Timestamp>) -> Self {
        let known = |n: u32| (n > 0).then_some(i64::from(n));
        Self {
            pr_key: pr.pr_key.clone(),
            forge: split_pr_key(&pr.pr_key).0.to_owned(),
            repo: split_pr_key(&pr.pr_key).1.to_owned(),
            number: i64::from(pr.pr_ref.number),
            title: pr.title.clone(),
            url: Some(pr.url.clone()).filter(|u| !u.is_empty()),
            files_total: known(pr.files_count),
            lines_changed: known(pr.additions.saturating_add(pr.deletions)),
            first_seen_at,
        }
    }

    /// A row with only what the key says, for a PR the cache does not hold (anymore).
    pub fn from_key(pr_key: &str) -> Option<Self> {
        let (forge, repo) = split_pr_key(pr_key);
        let number: i64 = pr_key.rsplit_once('#')?.1.parse().ok()?;
        (!forge.is_empty()).then(|| Self {
            pr_key: pr_key.to_owned(),
            forge: forge.to_owned(),
            repo: repo.to_owned(),
            number,
            title: String::new(),
            url: None,
            files_total: None,
            lines_changed: None,
            first_seen_at: None,
        })
    }
}

/// What the daily prune slimmed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PruneCounts {
    pub runs: usize,
    pub findings: usize,
    pub messages: usize,
}

const PR_COLS: &str = "pr_key, forge, repo, number, title, url, files_total, lines_changed, \
    first_seen_at, approved_at, merged_at, closed_at, merge_checked_at, followup_checked_at";

fn pr_row_from(r: &rusqlite::Row<'_>) -> rusqlite::Result<PrRow> {
    use crate::db::ts_col_opt;
    Ok(PrRow {
        pr_key: r.get(0)?,
        forge: r.get(1)?,
        repo: r.get(2)?,
        number: r.get(3)?,
        title: r.get(4)?,
        url: r.get(5)?,
        files_total: r.get(6)?,
        lines_changed: r.get(7)?,
        first_seen_at: ts_col_opt(r, 8)?,
        approved_at: ts_col_opt(r, 9)?,
        merged_at: ts_col_opt(r, 10)?,
        closed_at: ts_col_opt(r, 11)?,
        merge_checked_at: ts_col_opt(r, 12)?,
        followup_checked_at: ts_col_opt(r, 13)?,
    })
}

/// Called with every audit row inside the same write (spec 4.2): an ok row also writes the
/// matching `metric_event`, and approve, merge and close update `metric_pr`. Bulk approvals
/// come through the same audit path.
pub(crate) fn record_for_audit(
    c: &rusqlite::Connection,
    e: &crate::write::NewAuditEntry,
) -> rusqlite::Result<()> {
    use crate::write::{AuditAction as A, AuditResult};
    let Some(key) = e.pr_key.as_deref() else {
        return Ok(());
    };
    if e.result != AuditResult::Ok {
        return Ok(());
    }
    let at = crate::db::ts_text(&e.at);
    let (kind, detail) = match e.action {
        A::ReviewApprove => ("verdict", Some("approve")),
        A::ReviewRequestChanges => ("verdict", Some("request_changes")),
        A::ReviewComment => ("verdict", Some("comment")),
        A::CommentLine | A::CommentFile | A::CommentPr | A::CommentReply => ("comment", None),
        A::PrMerge => ("merge", None),
        A::PrClose | A::PrReopen => ("", None),
        _ => return Ok(()),
    };
    if !kind.is_empty() {
        c.execute(
            "INSERT INTO metric_event (pr_key, kind, detail, at) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![key, kind, detail, at],
        )?;
    }
    // A reopened PR is open again: it is no longer old enough to prune and the merge watch
    // follows it again.
    if e.action == A::PrReopen {
        c.execute(
            "UPDATE metric_pr SET closed_at = NULL WHERE pr_key = ?1",
            [key],
        )?;
        return Ok(());
    }
    // The column to set on `metric_pr`.
    let column = match e.action {
        A::ReviewApprove => "approved_at",
        A::PrMerge => "merged_at",
        A::PrClose => "closed_at",
        _ => return Ok(()),
    };
    let (forge, repo) = split_pr_key(key);
    let number = e
        .number
        .or_else(|| key.rsplit_once('#').and_then(|(_, n)| n.parse().ok()))
        .unwrap_or(0);
    c.execute(
        &format!(
            "INSERT INTO metric_pr (pr_key, forge, repo, number, title, {column}) \
             VALUES (?1, ?2, ?3, ?4, '', ?5) \
             ON CONFLICT (pr_key) DO UPDATE SET {column} = excluded.{column}"
        ),
        rusqlite::params![key, forge, repo, number, at],
    )?;
    Ok(())
}

impl Db {
    /// Insert or refresh PR rows. Title, url, file and line counts only overwrite with known
    /// values; `first_seen_at` is kept once set. `closed_at` is left alone: use this for a
    /// view, which says nothing about the PR being open.
    pub async fn upsert_metric_prs(&self, prs: Vec<MetricPrSeen>) -> DbResult<()> {
        self.upsert_metric_prs_with(prs, false).await
    }

    /// Like [`Db::upsert_metric_prs`] for PRs the inbox listed. The inbox only lists open PRs,
    /// so a PR seen there is open again and loses its `closed_at`.
    pub async fn upsert_metric_prs_open(&self, prs: Vec<MetricPrSeen>) -> DbResult<()> {
        self.upsert_metric_prs_with(prs, true).await
    }

    async fn upsert_metric_prs_with(&self, prs: Vec<MetricPrSeen>, reopen: bool) -> DbResult<()> {
        if prs.is_empty() {
            return Ok(());
        }
        self.write(move |c| {
            let tx = c.transaction()?;
            {
                let mut st = tx.prepare(
                    "INSERT INTO metric_pr (pr_key, forge, repo, number, title, url, files_total, \
                     lines_changed, first_seen_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
                     ON CONFLICT (pr_key) DO UPDATE SET \
                       title = CASE WHEN excluded.title <> '' THEN excluded.title ELSE title END, \
                       url = COALESCE(excluded.url, url), \
                       files_total = COALESCE(excluded.files_total, files_total), \
                       lines_changed = COALESCE(excluded.lines_changed, lines_changed), \
                       first_seen_at = COALESCE(first_seen_at, excluded.first_seen_at), \
                       closed_at = CASE WHEN ?10 THEN NULL ELSE closed_at END",
                )?;
                for p in &prs {
                    st.execute(rusqlite::params![
                        p.pr_key,
                        p.forge,
                        p.repo,
                        p.number,
                        p.title,
                        p.url,
                        p.files_total,
                        p.lines_changed,
                        p.first_seen_at.as_ref().map(crate::db::ts_text),
                        reopen,
                    ])?;
                }
            }
            tx.commit()
        })
        .await
    }

    /// Insert metric events with a `detail`: `NewMetricEvent` of the review screen has none.
    pub async fn insert_metric_event_detail(
        &self,
        pr_key: &str,
        kind: &str,
        detail: Option<&str>,
        at: Timestamp,
    ) -> DbResult<()> {
        let (key, kind, detail) = (
            pr_key.to_owned(),
            kind.to_owned(),
            detail.map(str::to_owned),
        );
        self.write(move |c| {
            c.execute(
                "INSERT INTO metric_event (pr_key, kind, detail, at) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![key, kind, detail, crate::db::ts_text(&at)],
            )
            .map(|_| ())
        })
        .await
    }

    /// The cached inbox summary of a PR, if the inbox holds it.
    pub async fn cached_summary(&self, pr_key: &str) -> DbResult<Option<crate::model::PrSummary>> {
        use rusqlite::OptionalExtension;
        let key = pr_key.to_owned();
        let raw: Option<String> = self
            .read(move |c| {
                c.query_row(
                    "SELECT summary_json FROM pr_cache WHERE pr_key = ?1 LIMIT 1",
                    [key],
                    |r| r.get(0),
                )
                .optional()
            })
            .await?;
        Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
    }

    pub async fn get_metric_pr(&self, pr_key: &str) -> DbResult<Option<PrRow>> {
        use rusqlite::OptionalExtension;
        let key = pr_key.to_owned();
        self.read(move |c| {
            c.query_row(
                &format!("SELECT {PR_COLS} FROM metric_pr WHERE pr_key = ?1"),
                [key],
                pr_row_from,
            )
            .optional()
        })
        .await
    }

    /// Everything `build_report` needs for periods starting at or after `since`. Events of a PR
    /// come whole (time before the period counts toward its review time).
    pub async fn metrics_input(&self, since: Timestamp) -> DbResult<MetricsInput> {
        use crate::db::ts_col;
        let since = crate::db::ts_text(&since);
        self.read(move |c| {
            let events = c
                .prepare(
                    "SELECT pr_key, kind, visible_ms, path, detail, at FROM metric_event \
                     WHERE kind IN ('open', 'focus', 'fileView', 'comment', 'verdict') \
                       AND pr_key IN (SELECT pr_key FROM metric_event \
                                      WHERE kind IN ('verdict', 'comment') AND at >= ?1) \
                     ORDER BY at, id",
                )?
                .query_map([&since], |r| {
                    Ok(EventRow {
                        pr_key: r.get(0)?,
                        kind: r.get(1)?,
                        visible_ms: r.get(2)?,
                        path: r.get(3)?,
                        detail: r.get(4)?,
                        at: ts_col(r, 5)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let prs = c
                .prepare(&format!("SELECT {PR_COLS} FROM metric_pr"))?
                .query_map([], pr_row_from)?
                .collect::<Result<Vec<_>, _>>()?;
            let findings = c
                .prepare(
                    "SELECT f.pr_key, f.category, r.engine, f.status, f.updated_at \
                     FROM ai_finding f JOIN ai_run r ON r.id = f.run_id \
                     WHERE f.status IN ('accepted', 'dismissed') AND f.updated_at >= ?1",
                )?
                .query_map([&since], |r| {
                    Ok(FindingRow {
                        pr_key: r.get(0)?,
                        category: r.get(1)?,
                        engine: r.get(2)?,
                        status: r.get(3)?,
                        updated_at: ts_col(r, 4)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let followups = c
                .prepare(
                    "SELECT pr_key, kind, other_pr_key, other_title, other_url, other_created_at \
                     FROM metric_followup ORDER BY id",
                )?
                .query_map([], |r| {
                    let kind: String = r.get(1)?;
                    Ok(FollowupRow {
                        pr_key: r.get(0)?,
                        kind: if kind == "revert" {
                            FollowupKind::Revert
                        } else {
                            FollowupKind::Fixup
                        },
                        other_pr_key: r.get(2)?,
                        other_title: r.get(3)?,
                        other_url: r.get(4)?,
                        other_created_at: ts_col(r, 5)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(MetricsInput {
                events,
                prs,
                findings,
                followups,
            })
        })
        .await
    }

    /// Merge watch (spec 4.2): PRs I approved that are neither merged nor closed and were not
    /// checked in the last hour. The caller leaves out PRs still in the open inbox.
    pub async fn list_merge_watch(&self, now: Timestamp) -> DbResult<Vec<PrRow>> {
        let cut = hour_before(now);
        self.read(move |c| {
            c.prepare(&format!(
                "SELECT {PR_COLS} FROM metric_pr WHERE approved_at IS NOT NULL \
                 AND merged_at IS NULL AND closed_at IS NULL \
                 AND (merge_checked_at IS NULL OR merge_checked_at <= ?1) ORDER BY pr_key"
            ))?
            .query_map([cut], pr_row_from)?
            .collect()
        })
        .await
    }

    /// Store what the forge said about a PR: merged, closed, or still open (only the check time).
    pub async fn set_metric_outcome(
        &self,
        pr_key: &str,
        merged_at: Option<Timestamp>,
        closed_at: Option<Timestamp>,
        checked_at: Timestamp,
    ) -> DbResult<()> {
        let key = pr_key.to_owned();
        let t = |v: Option<Timestamp>| v.as_ref().map(crate::db::ts_text);
        let (m, cl, ch) = (t(merged_at), t(closed_at), crate::db::ts_text(&checked_at));
        self.write(move |c| {
            c.execute(
                "UPDATE metric_pr SET merged_at = COALESCE(?2, merged_at), \
                 closed_at = COALESCE(?3, closed_at), merge_checked_at = ?4 WHERE pr_key = ?1",
                rusqlite::params![key, m, cl, ch],
            )
            .map(|_| ())
        })
        .await
    }

    /// PRs I approved that merged and whose follow-up scan is due (see [`followup_due`]).
    pub async fn list_followup_scan(&self, now: Timestamp) -> DbResult<Vec<PrRow>> {
        let rows: Vec<PrRow> = self
            .read(|c| {
                c.prepare(&format!(
                    "SELECT {PR_COLS} FROM metric_pr \
                     WHERE approved_at IS NOT NULL AND merged_at IS NOT NULL ORDER BY pr_key"
                ))?
                .query_map([], pr_row_from)?
                .collect()
            })
            .await?;
        Ok(rows
            .into_iter()
            .filter(|p| {
                p.merged_at
                    .is_some_and(|m| followup_due(m, p.followup_checked_at, now))
            })
            .collect())
    }

    /// Store found follow-ups (duplicates ignored) and the scan time.
    pub async fn finish_followup_scan(
        &self,
        pr_key: &str,
        found: Vec<FollowupRow>,
        now: Timestamp,
    ) -> DbResult<()> {
        let key = pr_key.to_owned();
        let at = crate::db::ts_text(&now);
        self.write(move |c| {
            let tx = c.transaction()?;
            for f in &found {
                tx.execute(
                    "INSERT OR IGNORE INTO metric_followup (pr_key, kind, other_pr_key, \
                     other_title, other_url, other_created_at, found_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    rusqlite::params![
                        key,
                        match f.kind {
                            FollowupKind::Revert => "revert",
                            FollowupKind::Fixup => "fixup",
                        },
                        f.other_pr_key,
                        f.other_title,
                        f.other_url,
                        crate::db::ts_text(&f.other_created_at),
                        at,
                    ],
                )?;
            }
            tx.execute(
                "UPDATE metric_pr SET followup_checked_at = ?2 WHERE pr_key = ?1",
                rusqlite::params![key, at],
            )?;
            tx.commit()
        })
        .await
    }

    /// Decision 128, plan 4.6 "keep counts": for PRs merged or closed more than 30 days ago,
    /// slim the AI data instead of deleting rows. Status, category, engine, tokens and cost
    /// stay, so precision and counts survive.
    pub async fn prune_ai_data(&self, now: Timestamp) -> DbResult<PruneCounts> {
        let cut = crate::db::ts_text(
            &now.checked_sub(SignedDuration::from_hours(24 * 30))
                .unwrap_or(now),
        );
        self.write(move |c| {
            const OLD: &str = "(SELECT pr_key FROM metric_pr WHERE \
                (merged_at IS NOT NULL AND merged_at < ?1) OR (closed_at IS NOT NULL AND closed_at < ?1))";
            let tx = c.transaction()?;
            let runs = tx.execute(
                &format!(
                    "UPDATE ai_run SET summary = NULL, error = NULL, context_files = NULL, \
                     session_id = NULL WHERE pr_key IN {OLD} AND (summary IS NOT NULL \
                     OR error IS NOT NULL OR context_files IS NOT NULL OR session_id IS NOT NULL)"
                ),
                [&cut],
            )?;
            let findings = tx.execute(
                &format!(
                    "UPDATE ai_finding SET body = '', evidence = '', verify_note = NULL, \
                     dismiss_note = NULL WHERE pr_key IN {OLD} AND (body <> '' OR evidence <> '' \
                     OR verify_note IS NOT NULL OR dismiss_note IS NOT NULL)"
                ),
                [&cut],
            )?;
            let messages = tx.execute(
                &format!(
                    "DELETE FROM chat_message WHERE session_id IN \
                     (SELECT id FROM chat_session WHERE pr_key IN {OLD})"
                ),
                [&cut],
            )?;
            tx.commit()?;
            Ok(PruneCounts {
                runs,
                findings,
                messages,
            })
        })
        .await
    }
}

fn hour_before(now: Timestamp) -> String {
    crate::db::ts_text(
        &now.checked_sub(SignedDuration::from_hours(1))
            .unwrap_or(now),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn orig<'a>() -> OriginalPr<'a> {
        OriginalPr {
            number: 12,
            title: "Add retry to the sync loop",
            url: Some("https://github.com/o/r/pull/12"),
        }
    }

    fn other<'a>(title: &'a str, body: &'a str) -> OtherPr<'a> {
        OtherPr { title, body }
    }

    #[test]
    fn percentile_edges() {
        assert_eq!(percentile(&[], 75.0), None);
        assert_eq!(percentile(&[5.0], 75.0), Some(5.0));
        assert_eq!(percentile(&[5.0], 50.0), Some(5.0));
        // Ties.
        assert_eq!(percentile(&[2.0, 2.0, 2.0, 9.0], 50.0), Some(2.0));
        assert_eq!(percentile(&[3.0, 3.0], 75.0), Some(3.0));
        // Nearest rank: p75 of 4 samples is the 3rd, of 5 the 4th, of 10 the 8th.
        assert_eq!(percentile(&[4.0, 1.0, 3.0, 2.0], 75.0), Some(3.0));
        assert_eq!(percentile(&[1.0, 2.0, 3.0, 4.0, 5.0], 75.0), Some(4.0));
        let ten: Vec<f64> = (1..=10).map(f64::from).collect();
        assert_eq!(percentile(&ten, 75.0), Some(8.0));
        assert_eq!(percentile(&ten, 70.0), Some(7.0));
        assert_eq!(percentile(&ten, 50.0), Some(5.0));
        assert_eq!(percentile(&ten, 100.0), Some(10.0));
    }

    #[test]
    fn precision_and_alarm_boundary() {
        assert_eq!(precision_row("bug", "claude", 0, 0), None);
        let r = precision_row("bug", "claude", 3, 7).unwrap();
        assert!((r.precision.unwrap() - 0.3).abs() < 1e-9);
        assert!(!r.alarm, "exactly 70 % dismissed is not an alarm");
        assert!(precision_row("bug", "claude", 29, 71).unwrap().alarm);
        assert!(precision_row("bug", "claude", 0, 1).unwrap().alarm);
        assert!(!precision_row("bug", "claude", 1, 0).unwrap().alarm);
        assert!(!precision_row("bug", "claude", 4, 6).unwrap().alarm);
        assert_eq!(
            precision_row("bug", "codex", 2, 0).unwrap().precision,
            Some(1.0)
        );
    }

    #[test]
    fn window_edges() {
        let m = ts("2026-12-01T10:00:00Z");
        assert!(in_window(m, m), "exactly at merge time is in");
        assert!(in_window(m, ts("2026-12-15T09:59:59Z")));
        assert!(
            !in_window(m, ts("2026-12-15T10:00:00Z")),
            "merged + 14 d is out"
        );
        assert!(
            !in_window(m, ts("2026-12-01T09:59:59Z")),
            "before the merge is out"
        );
        assert_eq!(window_end(m), ts("2026-12-15T10:00:00Z"));
    }

    #[test]
    fn followup_scan_schedule() {
        let m = ts("2026-12-01T10:00:00Z");
        let at = |s| Some(ts(s));
        // Never scanned.
        assert!(followup_due(m, None, ts("2026-12-01T10:05:00Z")));
        // Hourly inside the window.
        assert!(!followup_due(
            m,
            at("2026-12-02T10:00:00Z"),
            ts("2026-12-02T10:30:00Z")
        ));
        assert!(followup_due(
            m,
            at("2026-12-02T10:00:00Z"),
            ts("2026-12-02T11:00:00Z")
        ));
        // One final scan after the window ended, then never again.
        assert!(followup_due(
            m,
            at("2026-12-15T09:00:00Z"),
            ts("2026-12-16T00:00:00Z")
        ));
        assert!(!followup_due(
            m,
            at("2026-12-15T10:00:00Z"),
            ts("2026-12-20T00:00:00Z")
        ));
    }

    #[test]
    fn old_never_scanned_windows_expire_after_a_grace() {
        let m = ts("2026-12-01T10:00:00Z");
        // Window ends 12-15 10:00; grace 2 days.
        assert!(!followup_expired(m, None, ts("2026-12-17T09:00:00Z")));
        assert!(followup_expired(m, None, ts("2026-12-17T10:00:00Z")));
        // Already scanned: the normal final scan rules apply.
        assert!(!followup_expired(
            m,
            Some(ts("2026-12-10T10:00:00Z")),
            ts("2026-12-30T10:00:00Z")
        ));
        // Stamped with the window end, the PR is not due again.
        assert!(!followup_due(
            m,
            Some(window_end(m)),
            ts("2026-12-30T10:00:00Z")
        ));
    }

    #[test]
    fn revert_is_not_also_a_fixup() {
        let k = classify_followup(orig(), other("Revert \"Add retry to the sync loop\"", ""));
        assert_eq!(k, Some(FollowupKind::Revert));
        // A revert that also says "fix" stays a revert.
        let k = classify_followup(orig(), other("Revert #12: fix the build", ""));
        assert_eq!(k, Some(FollowupKind::Revert));
        let k = classify_followup(orig(), other("Fix retry loop from #12", ""));
        assert_eq!(k, Some(FollowupKind::Fixup));
    }

    #[test]
    fn classification_is_case_insensitive() {
        assert_eq!(
            classify_followup(orig(), other("REVERT add retry to THE sync loop", "")),
            Some(FollowupKind::Revert)
        );
        assert_eq!(
            classify_followup(orig(), other("FIXES the retry (#12)", "")),
            Some(FollowupKind::Fixup)
        );
        assert_eq!(
            classify_followup(orig(), other("  revert of #12", "")),
            Some(FollowupKind::Revert)
        );
    }

    #[test]
    fn number_and_url_links() {
        // `#N` in the body, a URL in the body, a URL in the title.
        assert_eq!(
            classify_followup(orig(), other("Fix flaky test", "Follow-up to #12.")),
            Some(FollowupKind::Fixup)
        );
        assert_eq!(
            classify_followup(
                orig(),
                other("hotfix", "see https://github.com/o/r/pull/12 for context")
            ),
            Some(FollowupKind::Fixup)
        );
        assert_eq!(
            classify_followup(orig(), other("Revert https://github.com/o/r/pull/12", "")),
            Some(FollowupKind::Revert)
        );
        // #123 and .../pull/123 are other PRs.
        assert_eq!(
            classify_followup(orig(), other("Fix bug from #123", "")),
            None
        );
        assert_eq!(
            classify_followup(orig(), other("Fix", "https://github.com/o/r/pull/123")),
            None
        );
        let no_url = OriginalPr {
            url: None,
            ..orig()
        };
        assert_eq!(
            classify_followup(no_url, other("Fix", "https://github.com/o/r/pull/12")),
            None
        );
    }

    #[test]
    fn unrelated_prs_are_not_followups() {
        assert_eq!(
            classify_followup(orig(), other("Fix typo in docs", "")),
            None
        );
        // Links the original but is neither a revert nor a fix.
        assert_eq!(
            classify_followup(orig(), other("Extend #12 with metrics", "")),
            None
        );
        // Revert of something else.
        assert_eq!(
            classify_followup(orig(), other("Revert \"Bump serde\"", "")),
            None
        );
    }

    #[test]
    fn depth_is_capped_and_null_without_a_file_count() {
        assert_eq!(depth(3, Some(4)), Some(0.75));
        assert_eq!(depth(9, Some(4)), Some(1.0), "capped at 1");
        assert_eq!(depth(0, Some(4)), Some(0.0));
        assert_eq!(depth(3, None), None);
        assert_eq!(depth(3, Some(0)), None);
    }

    #[test]
    fn comments_per_100_lines_needs_lines() {
        assert_eq!(comments_per_100_lines(3, Some(300)), Some(1.0));
        assert_eq!(comments_per_100_lines(0, Some(50)), Some(0.0));
        assert_eq!(comments_per_100_lines(3, Some(0)), None);
        assert_eq!(comments_per_100_lines(3, None), None);
    }

    #[test]
    fn buckets_are_days_or_iso_weeks() {
        let from = ts("2026-12-09T10:00:00Z");
        let to = ts("2026-12-12T10:00:00Z");
        assert_eq!(
            buckets(from, to, false),
            ["2026-12-09", "2026-12-10", "2026-12-11", "2026-12-12"]
        );
        // 2026-12-12 is a Saturday; its week starts Monday the 7th.
        assert_eq!(bucket_of(to, true), "2026-12-07");
        assert_eq!(bucket_of(ts("2026-12-07T00:00:00Z"), true), "2026-12-07");
        assert_eq!(bucket_of(ts("2026-12-13T23:59:59Z"), true), "2026-12-07");
        assert_eq!(bucket_of(ts("2026-12-14T00:00:00Z"), true), "2026-12-14");
        assert_eq!(
            buckets(ts("2026-11-20T00:00:00Z"), to, true),
            ["2026-11-16", "2026-11-23", "2026-11-30", "2026-12-07"]
        );
    }

    #[test]
    fn pr_key_parts() {
        assert_eq!(
            split_pr_key("github:github.com/octo/hello#42"),
            ("github", "github.com/octo/hello")
        );
    }

    // ---- report

    const NOW: &str = "2026-12-12T12:00:00Z";
    const A: &str = "github:github.com/o/r#1";
    const B: &str = "bitbucket:bitbucket.org/ws/repo#2";

    fn ev(key: &str, kind: &str, at: &str) -> EventRow {
        EventRow {
            pr_key: key.into(),
            kind: kind.into(),
            visible_ms: None,
            path: None,
            detail: None,
            at: ts(at),
        }
    }

    fn focus(key: &str, ms: i64, at: &str) -> EventRow {
        EventRow {
            visible_ms: Some(ms),
            ..ev(key, "focus", at)
        }
    }

    fn view(key: &str, path: &str, at: &str) -> EventRow {
        EventRow {
            path: Some(path.into()),
            ..ev(key, "fileView", at)
        }
    }

    fn pr_row(key: &str) -> PrRow {
        let (forge, repo) = split_pr_key(key);
        PrRow {
            pr_key: key.into(),
            forge: forge.into(),
            repo: repo.into(),
            number: key.rsplit_once('#').unwrap().1.parse().unwrap(),
            title: format!("PR {key}"),
            url: None,
            files_total: Some(4),
            lines_changed: Some(200),
            first_seen_at: None,
            approved_at: None,
            merged_at: None,
            closed_at: None,
            merge_checked_at: None,
            followup_checked_at: None,
        }
    }

    fn filter(days: u32) -> MetricsFilter {
        MetricsFilter {
            days,
            forge: None,
            repo: None,
        }
    }

    #[test]
    fn empty_input_gives_zeros_and_gaps() {
        let r = build_report(&MetricsInput::default(), &filter(7), ts(NOW));
        assert_eq!(r.tiles, MetricsTiles::default());
        assert_eq!(r.previous, MetricsTiles::default());
        assert!(r.depth_speed.is_empty() && r.precision.is_empty() && r.repos.is_empty());
        assert_eq!(r.time_in_review.len(), 7);
        assert!(r.time_in_review.iter().all(|p| p.p75_ms.is_none()));
        assert_eq!(r.reverts.approved_merged, 0);
        assert_eq!(r.range.to, ts(NOW));
    }

    #[test]
    fn focus_time_depth_and_unopened_prs() {
        let input = MetricsInput {
            events: vec![
                ev(A, "open", "2026-12-10T09:00:00Z"),
                focus(A, 60_000, "2026-12-10T09:05:00Z"),
                focus(A, 120_000, "2026-12-10T09:10:00Z"),
                view(A, "a.rs", "2026-12-10T09:06:00Z"),
                view(A, "a.rs", "2026-12-10T09:07:00Z"),
                view(A, "b.rs", "2026-12-10T09:08:00Z"),
                ev(A, "comment", "2026-12-10T09:09:00Z"),
                EventRow {
                    detail: Some("approve".into()),
                    ..ev(A, "verdict", "2026-12-10T09:20:00Z")
                },
                // After the verdict: not counted.
                focus(A, 999_000, "2026-12-10T10:00:00Z"),
                // Bulk approved, never opened.
                ev(B, "verdict", "2026-12-11T09:00:00Z"),
            ],
            prs: vec![pr_row(A), pr_row(B)],
            ..MetricsInput::default()
        };
        let r = build_report(&input, &filter(7), ts(NOW));
        assert_eq!(r.tiles.prs_reviewed, 2);
        assert_eq!(
            r.tiles.prs_reviewed_by_forge,
            MetricsByForge {
                github: 1,
                bitbucket: 1
            }
        );
        assert_eq!(r.tiles.p75_review_ms, Some(180_000.0));
        assert_eq!(r.tiles.p50_review_ms, Some(180_000.0));
        assert_eq!(r.tiles.median_depth, Some(0.5));
        // 1 comment over 400 lines of two PRs: only lines of reviewed PRs count.
        assert!((r.tiles.comments_per100_lines.unwrap() - 0.25).abs() < 1e-9);
        assert_eq!(
            r.depth_speed.len(),
            1,
            "unopened PR stays out of the scatter"
        );
        let p = &r.depth_speed[0];
        assert_eq!((p.focus_ms, p.depth), (180_000.0, Some(0.5)));
        assert_eq!(p.comments_per100_lines, Some(0.5));
        let day = r
            .time_in_review
            .iter()
            .find(|d| d.day == "2026-12-10")
            .unwrap();
        assert_eq!(day.p50_ms, Some(180_000.0));
        assert!(
            r.time_in_review
                .iter()
                .filter(|d| d.p50_ms.is_some())
                .count()
                == 1
        );
    }

    #[test]
    fn null_files_total_gives_null_depth() {
        let mut a = pr_row(A);
        a.files_total = None;
        let input = MetricsInput {
            events: vec![
                ev(A, "open", "2026-12-10T09:00:00Z"),
                view(A, "a.rs", "2026-12-10T09:06:00Z"),
                ev(A, "verdict", "2026-12-10T09:20:00Z"),
            ],
            prs: vec![a],
            ..MetricsInput::default()
        };
        let r = build_report(&input, &filter(7), ts(NOW));
        assert_eq!(r.tiles.median_depth, None);
        assert_eq!(r.depth_speed[0].depth, None);
    }

    #[test]
    fn first_action_uses_first_seen_then_first_open() {
        let mut a = pr_row(A);
        a.first_seen_at = Some(ts("2026-12-09T09:00:00Z"));
        let input = MetricsInput {
            events: vec![
                ev(A, "open", "2026-12-10T09:00:00Z"),
                ev(A, "comment", "2026-12-10T09:30:00Z"),
                // No first_seen_at: start at the first open.
                ev(B, "open", "2026-12-11T08:00:00Z"),
                ev(B, "verdict", "2026-12-11T08:10:00Z"),
                // Neither first_seen_at nor open: left out.
                ev("github:github.com/o/r#3", "verdict", "2026-12-11T08:10:00Z"),
            ],
            prs: vec![a, pr_row(B)],
            ..MetricsInput::default()
        };
        let r = build_report(&input, &filter(7), ts(NOW));
        // A: 24 h 30 min, B: 10 min. P75 of two samples is the larger.
        assert_eq!(r.tiles.p75_first_action_ms, Some(88_200_000.0));
        // A has a comment but no verdict; B and #3 have a verdict.
        assert_eq!(r.tiles.prs_reviewed, 2);
    }

    #[test]
    fn first_action_starts_at_my_first_open_when_my_work_came_before_the_inbox() {
        // First seen by the upgrade sync on the 11th, but I opened and reviewed it on the 8th.
        let mut a = pr_row(A);
        a.first_seen_at = Some(ts("2026-12-11T09:00:00Z"));
        let mut b = pr_row(B);
        b.first_seen_at = Some(ts("2026-12-11T09:00:00Z"));
        let mut c = pr_row("github:github.com/o/r#3");
        c.first_seen_at = Some(ts("2026-12-11T09:00:00Z"));
        let input = MetricsInput {
            events: vec![
                ev(A, "open", "2026-12-08T09:00:00Z"),
                ev(A, "verdict", "2026-12-08T09:20:00Z"),
                // A comment before the inbox saw it, never opened in prr: left out.
                ev(B, "comment", "2026-12-08T09:00:00Z"),
                ev(B, "verdict", "2026-12-12T09:00:00Z"),
                // Opened by link first, then in the inbox: starts at the open.
                ev("github:github.com/o/r#3", "open", "2026-12-10T08:00:00Z"),
                ev("github:github.com/o/r#3", "comment", "2026-12-10T08:40:00Z"),
            ],
            prs: vec![a, b, c],
            ..MetricsInput::default()
        };
        let r = build_report(&input, &filter(7), ts(NOW));
        // A: 20 min, #3: 40 min; B is left out. P75 of two samples is the larger.
        assert_eq!(r.tiles.p75_first_action_ms, Some(2_400_000.0));
    }

    #[test]
    fn exactly_days_daily_buckets_and_no_extra_weekly_one() {
        // A verdict on the partial first day of the period (7 days before NOW, earlier in the
        // day) must not add a bucket.
        let input = MetricsInput {
            events: vec![
                ev(A, "open", "2026-12-05T12:30:00Z"),
                ev(A, "verdict", "2026-12-05T12:40:00Z"),
            ],
            prs: vec![pr_row(A)],
            ..MetricsInput::default()
        };
        for days in [7, 30] {
            let r = build_report(&input, &filter(days), ts(NOW));
            assert_eq!(r.time_in_review.len(), days as usize, "{days} days");
            assert_eq!(r.time_in_review.last().unwrap().day, "2026-12-12");
        }
        let r = build_report(&input, &filter(90), ts(NOW));
        // 2026-09-13 is a Sunday: weeks from Monday 09-07 to Monday 12-07.
        assert_eq!(r.time_in_review.first().unwrap().day, "2026-09-07");
        assert_eq!(r.time_in_review.last().unwrap().day, "2026-12-07");
        assert_eq!(r.time_in_review.len(), 14);
    }

    #[test]
    fn previous_period_and_period_edges() {
        let input = MetricsInput {
            events: vec![
                // In the previous 7 days.
                ev(A, "open", "2026-12-02T09:00:00Z"),
                focus(A, 60_000, "2026-12-02T09:05:00Z"),
                ev(A, "verdict", "2026-12-02T09:10:00Z"),
                // Older than both periods.
                ev(B, "verdict", "2026-11-01T09:10:00Z"),
            ],
            prs: vec![pr_row(A), pr_row(B)],
            ..MetricsInput::default()
        };
        let r = build_report(&input, &filter(7), ts(NOW));
        assert_eq!(r.tiles.prs_reviewed, 0);
        assert_eq!(r.previous.prs_reviewed, 1);
        assert_eq!(r.previous.p75_review_ms, Some(60_000.0));
        assert_eq!(r.range.from, ts("2026-12-05T12:00:00Z"));
    }

    #[test]
    fn filters_by_forge_and_repo_but_not_the_repo_list() {
        let input = MetricsInput {
            events: vec![
                ev(A, "verdict", "2026-12-10T09:10:00Z"),
                ev(B, "verdict", "2026-12-10T09:10:00Z"),
            ],
            prs: vec![pr_row(A), pr_row(B)],
            ..MetricsInput::default()
        };
        let by_forge = MetricsFilter {
            forge: Some("bitbucket".into()),
            ..filter(7)
        };
        let r = build_report(&input, &by_forge, ts(NOW));
        assert_eq!(
            r.tiles.prs_reviewed_by_forge,
            MetricsByForge {
                github: 0,
                bitbucket: 1
            }
        );
        assert_eq!(r.repos.len(), 2);
        let by_repo = MetricsFilter {
            repo: Some("github.com/o/r".into()),
            ..filter(7)
        };
        assert_eq!(
            build_report(&input, &by_repo, ts(NOW)).tiles.prs_reviewed,
            1
        );
    }

    #[test]
    fn precision_counts_decided_findings_in_the_period() {
        let f = |status: &str, at: &str| FindingRow {
            pr_key: A.into(),
            category: "bug".into(),
            engine: "claude".into(),
            status: status.into(),
            updated_at: ts(at),
        };
        let input = MetricsInput {
            findings: vec![
                f("accepted", "2026-12-10T00:00:00Z"),
                f("dismissed", "2026-12-10T00:00:00Z"),
                f("dismissed", "2026-12-10T00:00:00Z"),
                f("dismissed", "2026-11-01T00:00:00Z"),
            ],
            ..MetricsInput::default()
        };
        let r = build_report(&input, &filter(30), ts(NOW));
        assert_eq!(r.precision.len(), 1);
        assert_eq!((r.precision[0].accepted, r.precision[0].dismissed), (1, 2));
        let r = build_report(&input, &filter(7), ts(NOW));
        assert_eq!((r.precision[0].accepted, r.precision[0].dismissed), (1, 2));
    }

    #[test]
    fn reverts_list_followups_and_open_windows() {
        let mut a = pr_row(A);
        a.approved_at = Some(ts("2026-12-08T10:00:00Z"));
        a.merged_at = Some(ts("2026-12-09T10:00:00Z"));
        // Approved and merged long ago: window over.
        let mut old = pr_row("github:github.com/o/r#9");
        old.approved_at = Some(ts("2026-10-01T10:00:00Z"));
        old.merged_at = Some(ts("2026-10-02T10:00:00Z"));
        // Merged but never approved by me.
        let mut other = pr_row("github:github.com/o/r#10");
        other.merged_at = Some(ts("2026-12-09T10:00:00Z"));
        // Approved in the period, not merged or closed: counts. Closed: does not.
        let mut open = pr_row("github:github.com/o/r#11");
        open.approved_at = Some(ts("2026-12-10T10:00:00Z"));
        let mut closed = pr_row("github:github.com/o/r#12");
        closed.approved_at = Some(ts("2026-12-10T10:00:00Z"));
        closed.closed_at = Some(ts("2026-12-11T10:00:00Z"));
        let input = MetricsInput {
            prs: vec![a, old, other, open, closed],
            followups: vec![FollowupRow {
                pr_key: A.into(),
                kind: FollowupKind::Fixup,
                other_pr_key: "github:github.com/o/r#20".into(),
                other_title: "Fix #1".into(),
                other_url: None,
                other_created_at: ts("2026-12-10T10:00:00Z"),
            }],
            ..MetricsInput::default()
        };
        let r = build_report(&input, &filter(7), ts(NOW));
        assert_eq!(r.reverts.approved_merged, 1);
        assert_eq!(r.reverts.approved_not_merged, 1);
        assert_eq!(r.reverts.followups.len(), 1);
        assert_eq!(r.reverts.followups[0].kind, FollowupKind::Fixup);
        assert_eq!(r.reverts.followups[0].merged_at, ts("2026-12-09T10:00:00Z"));
        assert_eq!(r.reverts.in_window.len(), 1);
        assert_eq!(
            r.reverts.in_window[0].window_ends,
            ts("2026-12-23T10:00:00Z")
        );
        // 90 days sees the old one as merged, with no follow-ups.
        let r = build_report(&input, &filter(90), ts(NOW));
        assert_eq!(r.reverts.approved_merged, 2);
    }

    // ---- storage

    use crate::write::{AuditAction, AuditResult, NewAuditEntry};

    fn audit(action: AuditAction, result: AuditResult, key: &str, at: &str) -> NewAuditEntry {
        NewAuditEntry {
            at: ts(at),
            forge: split_pr_key(key).0.to_owned(),
            pr_key: Some(key.to_owned()),
            repo: Some("o/r".to_owned()),
            number: key.rsplit_once('#').and_then(|(_, n)| n.parse().ok()),
            action,
            summary: String::new(),
            bulk_id: None,
            result,
            detail: None,
            url: None,
        }
    }

    async fn events_of(db: &Db, key: &str) -> Vec<(String, Option<String>)> {
        let key = key.to_owned();
        db.read(move |c| {
            c.prepare("SELECT kind, detail FROM metric_event WHERE pr_key = ?1 ORDER BY id")?
                .query_map([key], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect()
        })
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn ok_audit_rows_feed_events_and_pr_dates() {
        let db = Db::open_in_memory().await.unwrap();
        let ok = AuditResult::Ok;
        let rows = [
            (AuditAction::ReviewApprove, ok, "2026-12-01T10:00:00Z"),
            (AuditAction::CommentFile, ok, "2026-12-01T10:01:00Z"),
            (
                AuditAction::ReviewRequestChanges,
                ok,
                "2026-12-01T10:02:00Z",
            ),
            (AuditAction::ReviewApprove, ok, "2026-12-01T10:03:00Z"),
            (AuditAction::PrMerge, ok, "2026-12-01T10:04:00Z"),
            // Failed and unrelated rows write nothing.
            (
                AuditAction::ReviewApprove,
                AuditResult::Failed,
                "2026-12-01T10:05:00Z",
            ),
            (AuditAction::CommentEdit, ok, "2026-12-01T10:06:00Z"),
        ];
        for (a, r, at) in rows {
            db.insert_audit(audit(a, r, A, at)).await.unwrap();
        }
        let got = events_of(&db, A).await;
        let s = |k: &str, d: Option<&str>| (k.to_owned(), d.map(str::to_owned));
        assert_eq!(
            got,
            [
                s("verdict", Some("approve")),
                s("comment", None),
                s("verdict", Some("request_changes")),
                s("verdict", Some("approve")),
                s("merge", None),
            ]
        );
        let pr = db.get_metric_pr(A).await.unwrap().unwrap();
        assert_eq!(
            pr.approved_at,
            Some(ts("2026-12-01T10:03:00Z")),
            "my last approve"
        );
        assert_eq!(pr.merged_at, Some(ts("2026-12-01T10:04:00Z")));
        assert_eq!(
            (pr.forge.as_str(), pr.repo.as_str(), pr.number),
            ("github", "github.com/o/r", 1)
        );
        assert_eq!(pr.title, "");
        // A close sets closed_at.
        let b = "github:github.com/o/r#2";
        db.insert_audit(audit(AuditAction::PrClose, ok, b, "2026-12-02T10:00:00Z"))
            .await
            .unwrap();
        let pr = db.get_metric_pr(b).await.unwrap().unwrap();
        assert_eq!(pr.closed_at, Some(ts("2026-12-02T10:00:00Z")));
        assert!(events_of(&db, b).await.is_empty());
        // A reopen clears it again, so the prune leaves the PR alone and the watch resumes.
        db.insert_audit(audit(AuditAction::PrReopen, ok, b, "2026-12-03T10:00:00Z"))
            .await
            .unwrap();
        let pr = db.get_metric_pr(b).await.unwrap().unwrap();
        assert_eq!(pr.closed_at, None);
        assert!(events_of(&db, b).await.is_empty());
        // Closed again, then seen in the open inbox (reopened on the forge): cleared too.
        db.insert_audit(audit(AuditAction::PrClose, ok, b, "2026-12-04T10:00:00Z"))
            .await
            .unwrap();
        // Opening the PR in prr (a view) does not clear it.
        db.upsert_metric_prs(vec![seen(b, "t", None)])
            .await
            .unwrap();
        let pr = db.get_metric_pr(b).await.unwrap().unwrap();
        assert_eq!(pr.closed_at, Some(ts("2026-12-04T10:00:00Z")));
        // The inbox listing it does.
        db.upsert_metric_prs_open(vec![seen(b, "t", None)])
            .await
            .unwrap();
        let pr = db.get_metric_pr(b).await.unwrap().unwrap();
        assert_eq!(pr.closed_at, None);
    }

    fn seen(key: &str, title: &str, first: Option<&str>) -> MetricPrSeen {
        MetricPrSeen {
            pr_key: key.into(),
            forge: "github".into(),
            repo: "github.com/o/r".into(),
            number: 1,
            title: title.into(),
            url: None,
            files_total: Some(3),
            lines_changed: None,
            first_seen_at: first.map(ts),
        }
    }

    #[tokio::test]
    async fn first_seen_is_kept_and_titles_refresh() {
        let db = Db::open_in_memory().await.unwrap();
        db.upsert_metric_prs(vec![seen(A, "old", Some("2026-12-01T00:00:00Z"))])
            .await
            .unwrap();
        db.upsert_metric_prs(vec![MetricPrSeen {
            files_total: None,
            lines_changed: Some(40),
            ..seen(A, "new", Some("2026-12-05T00:00:00Z"))
        }])
        .await
        .unwrap();
        db.upsert_metric_prs(vec![seen(A, "", None)]).await.unwrap();
        let pr = db.get_metric_pr(A).await.unwrap().unwrap();
        assert_eq!(pr.first_seen_at, Some(ts("2026-12-01T00:00:00Z")));
        assert_eq!(pr.title, "new", "an empty title does not erase it");
        assert_eq!((pr.files_total, pr.lines_changed), (Some(3), Some(40)));
    }

    #[tokio::test]
    async fn merge_watch_and_followup_scan_queues() {
        let db = Db::open_in_memory().await.unwrap();
        let now = ts("2026-12-12T12:00:00Z");
        db.insert_audit(audit(
            AuditAction::ReviewApprove,
            AuditResult::Ok,
            A,
            "2026-12-10T10:00:00Z",
        ))
        .await
        .unwrap();
        assert_eq!(db.list_merge_watch(now).await.unwrap().len(), 1);
        // Checked 10 minutes ago: not due.
        db.set_metric_outcome(A, None, None, ts("2026-12-12T11:50:00Z"))
            .await
            .unwrap();
        assert!(db.list_merge_watch(now).await.unwrap().is_empty());
        assert!(db.list_followup_scan(now).await.unwrap().is_empty());
        db.set_metric_outcome(A, Some(ts("2026-12-11T10:00:00Z")), None, now)
            .await
            .unwrap();
        assert!(db.list_merge_watch(now).await.unwrap().is_empty());
        assert_eq!(db.list_followup_scan(now).await.unwrap().len(), 1);
        let found = FollowupRow {
            pr_key: A.into(),
            kind: FollowupKind::Revert,
            other_pr_key: "github:github.com/o/r#9".into(),
            other_title: "Revert x".into(),
            other_url: None,
            other_created_at: ts("2026-12-12T00:00:00Z"),
        };
        db.finish_followup_scan(A, vec![found.clone()], now)
            .await
            .unwrap();
        db.finish_followup_scan(A, vec![found], now).await.unwrap();
        assert!(db.list_followup_scan(now).await.unwrap().is_empty());
        let input = db.metrics_input(ts("2026-12-01T00:00:00Z")).await.unwrap();
        assert_eq!(input.followups.len(), 1, "duplicates ignored");
    }

    #[tokio::test]
    async fn migration_backfills_from_the_audit_log() {
        use rusqlite_migration::{M, Migrations};
        let all = [
            include_str!("../migrations/V1__init.sql"),
            include_str!("../migrations/V2__review.sql"),
            include_str!("../migrations/V3__write.sql"),
            include_str!("../migrations/V4__bitbucket.sql"),
            include_str!("../migrations/V5__ai.sql"),
            include_str!("../migrations/V6__verify_note.sql"),
            include_str!("../migrations/V7__watched_people.sql"),
            include_str!("../migrations/V8__bulk.sql"),
            include_str!("../migrations/V9__checkout.sql"),
            include_str!("../migrations/V10__metrics.sql"),
        ];
        let migrations = Migrations::new(all.iter().map(|s| M::up(s)).collect());
        let mut c = rusqlite::Connection::open_in_memory().unwrap();
        migrations.to_version(&mut c, 9).unwrap();
        let log = |at: &str, action: &str, result: &str, pr: Option<&str>, number: Option<i64>| {
            c.execute(
                "INSERT INTO action_log (at, forge, pr_key, repo, number, action, summary, result) \
                 VALUES (?1, 'github', ?2, 'o/r', ?3, ?4, '', ?5)",
                rusqlite::params![at, pr, number, action, result],
            )
            .unwrap();
        };
        log(
            "2026-12-01T10:00:00Z",
            "review.approve",
            "ok",
            Some(A),
            Some(1),
        );
        log(
            "2026-12-01T10:01:00Z",
            "comment.reply",
            "ok",
            Some(A),
            Some(1),
        );
        log("2026-12-01T10:02:00Z", "pr.merge", "ok", Some(A), Some(1));
        log(
            "2026-12-01T10:03:00Z",
            "review.approve",
            "failed",
            Some(A),
            Some(1),
        );
        log(
            "2026-12-01T10:04:00Z",
            "review.request_changes",
            "ok",
            Some("github:github.com/o/r#2"),
            Some(2),
        );
        log("2026-12-01T10:05:00Z", "local.done", "ok", Some(A), Some(1));
        log("2026-12-01T10:06:00Z", "review.approve", "ok", None, None);
        migrations.to_latest(&mut c).unwrap();
        let events: Vec<(String, String, Option<String>)> = c
            .prepare("SELECT pr_key, kind, detail FROM metric_event ORDER BY at")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let e = |k: &str, kind: &str, d: Option<&str>| {
            (k.to_owned(), kind.to_owned(), d.map(str::to_owned))
        };
        assert_eq!(
            events,
            [
                e(A, "verdict", Some("approve")),
                e(A, "comment", None),
                e(A, "merge", None),
                e(
                    "github:github.com/o/r#2",
                    "verdict",
                    Some("request_changes")
                ),
            ]
        );
        type PrCols = (String, String, i64, Option<String>, Option<String>);
        let prs: Vec<PrCols> = c
            .prepare("SELECT pr_key, repo, number, approved_at, merged_at FROM metric_pr")
            .unwrap()
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            prs,
            [(
                A.to_owned(),
                "github.com/o/r".to_owned(),
                1,
                Some("2026-12-01T10:00:00Z".to_owned()),
                Some("2026-12-01T10:02:00Z".to_owned())
            )]
        );
    }

    #[tokio::test]
    async fn prune_slims_old_ai_data_and_keeps_precision() {
        let db = Db::open_in_memory().await.unwrap();
        let now = ts("2026-12-12T12:00:00Z");
        let old = "github:github.com/o/r#1";
        let fresh = "github:github.com/o/r#2";
        db.upsert_metric_prs(vec![seen(old, "old", None), seen(fresh, "fresh", None)])
            .await
            .unwrap();
        // `old` merged 40 days ago, `fresh` 5 days ago.
        db.set_metric_outcome(old, Some(ts("2026-11-02T12:00:00Z")), None, now)
            .await
            .unwrap();
        db.set_metric_outcome(fresh, Some(ts("2026-12-07T12:00:00Z")), None, now)
            .await
            .unwrap();
        db.write(move |c| {
            for (i, key) in [old, fresh].into_iter().enumerate() {
                let run = i as i64 + 1;
                c.execute(
                    "INSERT INTO ai_run (id, pr_key, head_sha, engine, kind, priority, state, \
                     queued_at, summary, error, context_files, session_id, input_tokens, cost_usd) \
                     VALUES (?1, ?2, 'h', 'claude', 'review', 1, 'done', '2026-11-01T00:00:00Z', \
                     'sum', 'err', '[]', 'sess', 10, 0.5)",
                    rusqlite::params![run, key],
                )?;
                for (n, status) in ["accepted", "dismissed", "dismissed"].into_iter().enumerate() {
                    c.execute(
                        "INSERT INTO ai_finding (run_id, pr_key, path, side, start_line, end_line, \
                         severity, category, title, body, evidence, confidence, status, \
                         dismiss_note, verify_note, created_at, updated_at) \
                         VALUES (?1, ?2, 'a.rs', 'RIGHT', 1, 1, 'low', 'bug', \
                         ?3, 'body', 'evidence', 0.5, ?4, 'note', 'vnote', \
                         '2026-12-10T00:00:00Z', '2026-12-10T00:00:00Z')",
                        rusqlite::params![run, key, format!("t{n}"), status],
                    )?;
                }
                c.execute(
                    "INSERT INTO chat_session (id, pr_key, engine, head_sha, created_at, updated_at) \
                     VALUES (?1, ?2, 'claude', 'h', '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z')",
                    rusqlite::params![run, key],
                )?;
                c.execute(
                    "INSERT INTO chat_message (session_id, role, content, created_at) \
                     VALUES (?1, 'user', 'hi', '2026-11-01T00:00:00Z')",
                    [run],
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
        let precision = |db: &Db| {
            let db = db.clone();
            async move {
                let input = db.metrics_input(ts("2026-11-01T00:00:00Z")).await.unwrap();
                build_report(&input, &filter(30), now).precision
            }
        };
        let before = precision(&db).await;
        assert_eq!((before[0].accepted, before[0].dismissed), (2, 4));
        let counts = db.prune_ai_data(now).await.unwrap();
        assert_eq!(
            counts,
            PruneCounts {
                runs: 1,
                findings: 3,
                messages: 1
            }
        );
        assert_eq!(
            precision(&db).await,
            before,
            "precision unchanged after prune"
        );
        let left: Vec<(i64, i64, i64, i64)> = db
            .read(|c| {
                c.prepare(
                    "SELECT (SELECT COUNT(*) FROM ai_run WHERE summary IS NOT NULL), \
                            (SELECT COUNT(*) FROM ai_finding WHERE body <> ''), \
                            (SELECT COUNT(*) FROM ai_finding), \
                            (SELECT COUNT(*) FROM chat_message)",
                )?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect()
            })
            .await
            .unwrap();
        // Only the fresh PR keeps its text; no row is deleted; its chat stays.
        assert_eq!(left, [(1, 3, 6, 1)]);
        // A second prune finds nothing to do.
        assert_eq!(db.prune_ai_data(now).await.unwrap(), PruneCounts::default());
    }
}
