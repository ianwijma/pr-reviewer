//! Clusters of look-alike PRs (M7 spec 5, 6.2 and 7). Pure functions: grouping, representative,
//! bump info, sample size and picks, and the eligibility checks of a bulk approve. Storage is
//! in `bulk.rs`.

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::bulk::BulkAction;
use crate::equivalence::{Equivalence, scan_hex, scan_version};
use crate::model::CiState;
use crate::risk::{glob_match, is_lockfile_glob};

/// A PR joins an author batch when it was opened within this many seconds of another member.
pub const AUTHOR_WINDOW_SECS: i64 = 72 * 3600;
/// Fewest active members a cluster is shown with.
pub const MIN_MEMBERS: usize = 2;

/// Logins and display names that count as bots on top of `Author.is_bot` (Bitbucket never sets it).
const BOT_NAMES: &[&str] = &[
    "dependabot",
    "renovate",
    "renovate-bot",
    "snyk-bot",
    "depfu",
];

/// Kinds in precedence order (decision 174 and spec 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ClusterKind {
    BotBump,
    AuthorBatch,
    SameTitle,
    DiffShape,
}

impl ClusterKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BotBump => "bot_bump",
            Self::AuthorBatch => "author_batch",
            Self::SameTitle => "same_title",
            Self::DiffShape => "diff_shape",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [
            Self::BotBump,
            Self::AuthorBatch,
            Self::SameTitle,
            Self::DiffShape,
        ]
        .into_iter()
        .find(|k| k.as_str() == s)
    }
}

/// How far a bump jumps, by semver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum JumpClass {
    Major,
    Minor,
    Patch,
    /// Not parsable as semver: shown as "Version change".
    Other,
}

/// What a bot bump cluster changes. `changelog_url` is filled by the server from the
/// representative's PR body ([`changelog_link`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BumpInfo {
    pub package: String,
    /// Lowest `from` of the members; `None` when no title names one.
    #[ts(optional)]
    pub from: Option<String>,
    pub to: String,
    pub jump: JumpClass,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub changelog_url: Option<String>,
}

/// What clustering needs of one inbox row (`pr_cache`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClusterInput {
    pub pr_key: String,
    pub forge: String,
    pub repo: String,
    pub title: String,
    pub author_login: String,
    pub author_name: Option<String>,
    pub is_bot: bool,
    pub paths: Option<Vec<String>>,
    pub additions: u32,
    pub deletions: u32,
    pub created_at: Timestamp,
    pub head_sha: String,
    pub head_branch: Option<String>,
}

/// One group found by [`compute_clusters`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClusterCandidate {
    pub kind: ClusterKind,
    /// `<kind>:<key>`; the same group gets the same signature on every recompute.
    pub signature: String,
    pub title: String,
    /// Sorted pr keys.
    pub members: Vec<String>,
}

/// A stored cluster as the recompute needs it: all members, and the ones I removed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoredGroup {
    pub signature: String,
    pub members: Vec<String>,
    pub removed: Vec<String>,
}

// ---- titles, versions ----

/// Title template: lower-case; versions, hex runs of 7+, numbers, `#123` refs and quoted text
/// become `*`.
pub fn title_template(title: &str) -> String {
    let c: Vec<char> = title.trim().to_lowercase().chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        let prev_alnum = i > 0 && c[i - 1].is_alphanumeric();
        if matches!(ch, '"' | '`' | '\'')
            && !(ch == '\'' && prev_alnum)
            && let Some(off) = c[i + 1..].iter().position(|x| *x == ch)
        {
            out.push('*');
            i += off + 2;
        } else if ch == '#' && c.get(i + 1).is_some_and(char::is_ascii_digit) {
            out.push('*');
            i += 1;
            while i < c.len() && c[i].is_ascii_digit() {
                i += 1;
            }
        } else if ch.is_ascii_digit() {
            let n = scan_version(&c, i)
                .or_else(|| scan_hex(&c, i))
                .unwrap_or_else(|| c[i..].iter().take_while(|x| x.is_ascii_digit()).count());
            out.push('*');
            i += n;
        } else if let Some(n) = ch.is_ascii_hexdigit().then(|| scan_hex(&c, i)).flatten() {
            out.push('*');
            i += n;
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

fn is_prefix_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '(' | ')' | '!' | ':' | '-')
}

/// `(?i)^(?:[\w()!:-]+:\s*)?(?:bump|update|upgrade)\s+(\S+)\s+(?:from\s+(\S+)\s+)?to\s+(\S+)`:
/// package, from, to.
pub fn parse_bump(title: &str) -> Option<(String, Option<String>, String)> {
    let chars: Vec<char> = title.chars().collect();
    let run = chars.iter().take_while(|c| is_prefix_char(**c)).count();
    // The prefix ends at a ':' inside the run (the regex backtracks over the colons).
    let mut starts: Vec<usize> = (0..run)
        .rev()
        .filter(|i| chars[*i] == ':')
        .map(|i| i + 1)
        .collect();
    starts.push(0);
    for start in starts {
        let rest: String = chars[start..].iter().collect();
        let rest = rest.trim_start();
        if let Some(found) = parse_bump_body(rest) {
            return Some(found);
        }
    }
    None
}

fn parse_bump_body(s: &str) -> Option<(String, Option<String>, String)> {
    let mut words = s.split_whitespace();
    let kw = words.next()?.to_lowercase();
    if !matches!(kw.as_str(), "bump" | "update" | "upgrade") {
        return None;
    }
    let package = words.next()?;
    let w1 = words.next()?;
    if w1.eq_ignore_ascii_case("to") {
        let to = words.next()?;
        return Some((package.to_owned(), None, to.to_owned()));
    }
    if w1.eq_ignore_ascii_case("from") {
        let from = words.next()?;
        if words.next()?.eq_ignore_ascii_case("to") {
            let to = words.next()?;
            return Some((package.to_owned(), Some(from.to_owned()), to.to_owned()));
        }
    }
    None
}

/// `(major, minor, patch)` of a version such as `v4.17.21`, `^1.2` or `2.0.0-beta.1`.
fn semver(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim_start_matches(['v', 'V', '^', '~', '=']);
    let core: String = v
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let mut parts = core
        .split('.')
        .filter(|p| !p.is_empty())
        .map(str::parse::<u64>);
    let major = parts.next()?.ok()?;
    let minor = parts.next().and_then(Result::ok).unwrap_or(0);
    let patch = parts.next().and_then(Result::ok).unwrap_or(0);
    Some((major, minor, patch))
}

/// Jump class from `from` to `to`; `Other` when either is not semver.
pub fn jump_class(from: &str, to: &str) -> JumpClass {
    match (semver(from), semver(to)) {
        (Some(f), Some(t)) if f.0 != t.0 => JumpClass::Major,
        (Some(f), Some(t)) if f.1 != t.1 => JumpClass::Minor,
        (Some(_), Some(_)) => JumpClass::Patch,
        _ => JumpClass::Other,
    }
}

/// Bump info of a cluster from the titles of its members: package and `to` of the first title
/// that parses, the lowest `from`, the jump from that.
pub fn bump_info(titles: &[&str]) -> Option<BumpInfo> {
    let parsed: Vec<_> = titles.iter().filter_map(|t| parse_bump(t)).collect();
    let (package, _, to) = parsed.first()?.clone();
    let from =
        parsed
            .iter()
            .filter_map(|p| p.1.clone())
            .min_by(|a, b| match (semver(a), semver(b)) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => a.cmp(b),
            });
    let jump = from
        .as_deref()
        .map_or(JumpClass::Other, |f| jump_class(f, &to));
    Some(BumpInfo {
        package,
        from,
        to,
        jump,
        changelog_url: None,
    })
}

/// The pattern the members of a cluster share (spec A10): the files they touch, the title
/// template and the size of the diff. Deterministic, no AI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClusterPattern {
    /// Common file names or globs (`package.json`, `*lock`, `*.rs`); empty when the paths are not known.
    pub files: Vec<String>,
    /// The most common [`title_template`] of the members.
    pub title: String,
    /// Changed lines per PR as `±3 lines` or `±3–5 lines`; empty without members.
    pub diff_shape: String,
}

const MAX_PATTERN_FILES: usize = 4;

/// The file name of a path; every lock file (`yarn.lock`, `package-lock.json`, ...) is `*lock`.
fn base_name(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name.to_lowercase().contains("lock") {
        "*lock"
    } else {
        name
    }
}

/// Files pattern: the file names every member touches (lock files folded into `*lock`), else
/// the extensions every member touches as `*.ext`.
fn files_pattern(inputs: &[&ClusterInput]) -> Vec<String> {
    let sets: Vec<BTreeSet<&str>> = inputs
        .iter()
        .filter_map(|i| i.paths.as_ref())
        .map(|p| p.iter().map(|x| base_name(x)).collect())
        .collect();
    let Some((first, rest)) = sets.split_first() else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    fn push(out: &mut Vec<String>, s: String) {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    for name in first
        .iter()
        .filter(|n| rest.iter().all(|s| s.contains(**n)))
    {
        push(&mut out, (*name).to_owned());
    }
    if out.is_empty() {
        let ext = |n: &&str| {
            n.rsplit_once('.')
                .map(|(_, e)| e.to_owned())
                .filter(|e| !e.is_empty())
        };
        let exts: Vec<BTreeSet<String>> = sets
            .iter()
            .map(|s| s.iter().filter_map(ext).collect())
            .collect();
        if let Some((f, r)) = exts.split_first() {
            for e in f.iter().filter(|e| r.iter().all(|s| s.contains(*e))) {
                push(&mut out, format!("*.{e}"));
            }
        }
    }
    out.truncate(MAX_PATTERN_FILES);
    out
}

/// The shared pattern of a cluster's members.
pub fn cluster_pattern(inputs: &[&ClusterInput]) -> ClusterPattern {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for i in inputs {
        *counts.entry(title_template(&i.title)).or_default() += 1;
    }
    // Most common template; ties go to the first alphabetically (BTreeMap order).
    let title = counts
        .into_iter()
        .fold(
            (String::new(), 0),
            |best, (t, n)| if n > best.1 { (t, n) } else { best },
        )
        .0;
    let sizes: Vec<u64> = inputs
        .iter()
        .map(|i| u64::from(i.additions) + u64::from(i.deletions))
        .collect();
    let diff_shape = match (sizes.iter().min(), sizes.iter().max()) {
        (Some(lo), Some(hi)) if lo == hi => format!("±{lo} lines"),
        (Some(lo), Some(hi)) => format!("±{lo}–{hi} lines"),
        _ => String::new(),
    };
    ClusterPattern {
        files: files_pattern(inputs),
        title,
        diff_shape,
    }
}

/// First URL in a PR body that contains `releases` or `changelog` (case-insensitive).
pub fn changelog_link(body: &str) -> Option<String> {
    let mut rest = body;
    while let Some(i) = rest.find("http") {
        let tail = &rest[i..];
        if tail.starts_with("http://") || tail.starts_with("https://") {
            let end = tail
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | '\'' | '`')
                })
                .unwrap_or(tail.len());
            let url = &tail[..end];
            let lower = url.to_lowercase();
            if lower.contains("releases") || lower.contains("changelog") {
                return Some(url.trim_end_matches(['.', ',', ';']).to_owned());
            }
            rest = &tail[end.max(4)..];
        } else {
            rest = &tail[4..];
        }
    }
    None
}

// ---- grouping ----

fn is_bot(p: &ClusterInput) -> bool {
    let named = |n: &str| BOT_NAMES.contains(&n.trim().to_lowercase().as_str());
    p.is_bot || named(&p.author_login) || p.author_name.as_deref().is_some_and(named)
}

/// Stable 64-bit FNV-1a, hex: the key of a diff-shape group.
fn fnv_hex(s: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Last two path segments, digit runs replaced by `#`.
fn path_pattern(path: &str) -> String {
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let tail = segs[segs.len().saturating_sub(2)..].join("/");
    let mut out = String::new();
    let mut in_digits = false;
    for c in tail.chars() {
        if c.is_ascii_digit() {
            if !in_digits {
                out.push('#');
            }
            in_digits = true;
        } else {
            in_digits = false;
            out.push(c);
        }
    }
    out
}

struct Group<'a> {
    kind: ClusterKind,
    key: String,
    members: Vec<&'a ClusterInput>,
}

fn sort_by_age(members: &mut [&ClusterInput]) {
    members.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.pr_key.cmp(&b.pr_key))
    });
}

fn bot_bump_groups(inputs: &[ClusterInput]) -> Vec<Group<'_>> {
    let mut map: BTreeMap<String, Vec<&ClusterInput>> = BTreeMap::new();
    for p in inputs.iter().filter(|p| is_bot(p)) {
        if let Some((package, _, to)) = parse_bump(&p.title) {
            map.entry(format!("{package}@{to}")).or_default().push(p);
        }
    }
    map.into_iter()
        .map(|(key, members)| Group {
            kind: ClusterKind::BotBump,
            key,
            members,
        })
        .collect()
}

fn author_batch_groups<'a>(inputs: &'a [ClusterInput], stored: &[StoredGroup]) -> Vec<Group<'a>> {
    let mut map: BTreeMap<String, Vec<&ClusterInput>> = BTreeMap::new();
    for p in inputs.iter().filter(|p| !is_bot(p)) {
        let author = p.author_login.to_lowercase();
        let key = match p
            .head_branch
            .as_deref()
            .map(str::trim)
            .filter(|b| !b.is_empty())
        {
            Some(branch) => format!("{author}|branch:{branch}"),
            None => format!("{author}|title:{}", title_template(&p.title)),
        };
        map.entry(key).or_default().push(p);
    }
    let mut out = Vec::new();
    for (key, mut members) in map {
        sort_by_age(&mut members);
        // Chained 72 h windows.
        let mut comps: Vec<Vec<&ClusterInput>> = Vec::new();
        for p in members {
            match comps.last_mut() {
                Some(c)
                    if p.created_at.as_second()
                        - c.last().map_or(0, |l| l.created_at.as_second())
                        <= AUTHOR_WINDOW_SECS =>
                {
                    c.push(p);
                }
                _ => comps.push(vec![p]),
            }
        }
        comps.retain(|c| {
            let repos: BTreeSet<(&str, &str)> = c
                .iter()
                .map(|p| (p.forge.as_str(), p.repo.as_str()))
                .collect();
            c.len() >= 2 && repos.len() >= 2
        });
        let sig = format!("{}:{key}", ClusterKind::AuthorBatch.as_str());
        let held: BTreeSet<&str> = stored
            .iter()
            .filter(|s| s.signature == sig)
            .flat_map(|s| s.members.iter().map(String::as_str))
            .collect();
        // Most members already stored wins the key, else the largest (first on a tie).
        let best = comps
            .into_iter()
            .enumerate()
            .max_by_key(|(i, c)| {
                (
                    c.iter()
                        .filter(|p| held.contains(p.pr_key.as_str()))
                        .count(),
                    c.len(),
                    std::cmp::Reverse(*i),
                )
            })
            .map(|(_, c)| c);
        if let Some(members) = best {
            out.push(Group {
                kind: ClusterKind::AuthorBatch,
                key,
                members,
            });
        }
    }
    out
}

fn same_title_groups(inputs: &[ClusterInput]) -> Vec<Group<'_>> {
    let mut map: BTreeMap<String, Vec<&ClusterInput>> = BTreeMap::new();
    for p in inputs {
        let t = title_template(&p.title);
        if !t.is_empty() {
            map.entry(t).or_default().push(p);
        }
    }
    map.into_iter()
        .map(|(key, members)| Group {
            kind: ClusterKind::SameTitle,
            key,
            members,
        })
        .collect()
}

fn diff_shape_groups(inputs: &[ClusterInput]) -> Vec<Group<'_>> {
    let mut map: BTreeMap<String, Vec<&ClusterInput>> = BTreeMap::new();
    for p in inputs {
        let Some(paths) = p.paths.as_ref().filter(|p| !p.is_empty()) else {
            continue;
        };
        let shape: BTreeSet<String> = paths.iter().map(|x| path_pattern(x)).collect();
        let joined = shape.into_iter().collect::<Vec<_>>().join("\n");
        let key = fnv_hex(&format!("{joined}\n+{} -{}", p.additions, p.deletions));
        map.entry(key).or_default().push(p);
    }
    map.into_iter()
        .map(|(key, members)| Group {
            kind: ClusterKind::DiffShape,
            key,
            members,
        })
        .collect()
}

fn group_title(g: &Group<'_>) -> String {
    let first = g.members[0];
    match g.kind {
        ClusterKind::BotBump => {
            let titles: Vec<&str> = g.members.iter().map(|p| p.title.as_str()).collect();
            match bump_info(&titles) {
                Some(b) => match b.from {
                    Some(from) => format!("Bump {} {from} → {}", b.package, b.to),
                    None => format!("Bump {} → {}", b.package, b.to),
                },
                None => first.title.clone(),
            }
        }
        ClusterKind::AuthorBatch => match g.key.split_once("|branch:") {
            Some((author, branch)) => format!("{author}: {branch}"),
            None => format!("{}: {}", first.author_login, first.title),
        },
        ClusterKind::SameTitle => first.title.clone(),
        ClusterKind::DiffShape => {
            let files = first.paths.as_ref().map_or(0, Vec::len);
            format!(
                "Same diff shape: +{} −{} in {files} files",
                first.additions, first.deletions
            )
        }
    }
}

/// Every group of the open PRs in `inputs` (all kinds, a PR may be in several; decision 174).
/// Members I removed (`stored[..].removed`) are left out first; groups under [`MIN_MEMBERS`]
/// are dropped; of two groups with exactly the same members only the higher kind stays.
/// The result is ordered by kind precedence, then signature.
pub fn compute_clusters(inputs: &[ClusterInput], stored: &[StoredGroup]) -> Vec<ClusterCandidate> {
    let mut groups = bot_bump_groups(inputs);
    groups.extend(author_batch_groups(inputs, stored));
    groups.extend(same_title_groups(inputs));
    groups.extend(diff_shape_groups(inputs));

    let mut cands: Vec<ClusterCandidate> = Vec::new();
    for mut g in groups {
        let signature = format!("{}:{}", g.kind.as_str(), g.key);
        let removed: BTreeSet<&str> = stored
            .iter()
            .filter(|s| s.signature == signature)
            .flat_map(|s| s.removed.iter().map(String::as_str))
            .collect();
        g.members.retain(|p| !removed.contains(p.pr_key.as_str()));
        if g.members.len() < MIN_MEMBERS {
            continue;
        }
        sort_by_age(&mut g.members);
        let title = group_title(&g);
        let mut members: Vec<String> = g.members.iter().map(|p| p.pr_key.clone()).collect();
        members.sort();
        members.dedup();
        cands.push(ClusterCandidate {
            kind: g.kind,
            signature,
            title,
            members,
        });
    }
    cands.sort_by(|a, b| (a.kind, &a.signature).cmp(&(b.kind, &b.signature)));
    let mut seen: BTreeSet<Vec<String>> = BTreeSet::new();
    cands.retain(|c| seen.insert(c.members.clone()));
    cands
}

/// The representative: mine when set and among `members` (the open ones), else the smallest
/// diff (additions + deletions), then the oldest (decision 177).
pub fn choose_representative(chosen: Option<&str>, members: &[&ClusterInput]) -> Option<String> {
    if let Some(c) = chosen
        && members.iter().any(|m| m.pr_key == c)
    {
        return Some(c.to_owned());
    }
    members
        .iter()
        .min_by(|a, b| {
            (u64::from(a.additions) + u64::from(a.deletions))
                .cmp(&(u64::from(b.additions) + u64::from(b.deletions)))
                .then(a.created_at.cmp(&b.created_at))
                .then_with(|| a.pr_key.cmp(&b.pr_key))
        })
        .map(|m| m.pr_key.clone())
}

// ---- sampling (spec 6.2) ----

/// One member of a cluster as sampling sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SampleCandidate {
    pub pr_key: String,
    /// Equivalence is `Same` at the current heads.
    pub same: bool,
    pub is_representative: bool,
    pub mine: bool,
    pub draft: bool,
    /// Touches a sensitive path, lockfiles included (decisions 52, 142, 185).
    pub forced: bool,
    /// The member's file paths are known; without them `forced` cannot be told.
    pub paths_known: bool,
    /// Picked now (`cluster_member.sampled`).
    pub sampled: bool,
    /// Every file viewed at the current head.
    pub viewed: bool,
}

/// Does any path match a sensitive glob? Lockfile globs count (forced picks, decision 185).
pub fn forced_by_sensitive(paths: &[String], globs: &[String]) -> bool {
    paths.iter().any(|p| globs.iter().any(|g| glob_match(g, p)))
}

/// The first sensitive glob a path matches, lockfile globs ignored (the hold, decision 171).
pub fn sensitive_hold(paths: &[String], globs: &[String]) -> Option<String> {
    for p in paths {
        for g in globs.iter().filter(|g| !is_lockfile_glob(g)) {
            if glob_match(g, p) {
                return Some(g.strip_prefix("word:").unwrap_or(g).to_owned());
            }
        }
    }
    None
}

/// The members a sample vouches for: `Same`, not the representative, not mine, not a draft.
pub fn sample_pool(cands: &[SampleCandidate]) -> Vec<&SampleCandidate> {
    cands
        .iter()
        .filter(|c| c.same && !c.is_representative && !c.mine && !c.draft)
        .collect()
}

/// `max(2, ceil(10 % of pool))`, capped at the pool (decision 173).
pub fn suggested_sample_size(pool: usize) -> usize {
    pool.div_ceil(10).max(2).min(pool)
}

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn shuffle<T>(v: &mut [T], seed: u64) {
    let mut s = seed;
    for i in (1..v.len()).rev() {
        let j = (splitmix(&mut s) % (i as u64 + 1)) as usize;
        v.swap(i, j);
    }
}

/// The picks for `size` non-forced members plus every forced member of the pool, in pool order.
/// Viewed picks stay; unviewed picks stay unless `redraw_unviewed`; missing picks are drawn
/// at random (`seed`) from the other non-forced members. Lowering the size drops unviewed
/// picks first.
pub fn pick_sample(
    cands: &[SampleCandidate],
    size: usize,
    seed: u64,
    redraw_unviewed: bool,
) -> Vec<String> {
    let pool = sample_pool(cands);
    let rest: Vec<&SampleCandidate> = pool.iter().copied().filter(|c| !c.forced).collect();
    let size = size.min(rest.len());
    let mut chosen: Vec<&str> = rest
        .iter()
        .filter(|c| c.sampled && c.viewed)
        .map(|c| c.pr_key.as_str())
        .take(size)
        .collect();
    if !redraw_unviewed {
        let mut old: Vec<&str> = rest
            .iter()
            .filter(|c| c.sampled && !c.viewed)
            .map(|c| c.pr_key.as_str())
            .collect();
        shuffle(&mut old, seed ^ 0xa5a5);
        chosen.extend(old.into_iter().take(size - chosen.len()));
    }
    if chosen.len() < size {
        let mut fresh: Vec<&str> = rest
            .iter()
            .map(|c| c.pr_key.as_str())
            .filter(|k| !chosen.contains(k))
            .collect();
        shuffle(&mut fresh, seed);
        chosen.extend(fresh.into_iter().take(size - chosen.len()));
    }
    pool.iter()
        .filter(|c| c.forced || chosen.contains(&c.pr_key.as_str()))
        .map(|c| c.pr_key.clone())
        .collect()
}

/// Sample done = every pick of the pool is viewed, and so is every member with a sensitive path
/// (lockfiles included, decision 185), whether or not it is stored as picked. A pool member whose
/// paths are not known yet is not done. A cluster whose size is not set yet is not done, unless
/// the pool is empty.
pub fn sample_done(cands: &[SampleCandidate], size_set: bool) -> bool {
    let pool = sample_pool(cands);
    if pool.is_empty() {
        return true;
    }
    size_set
        && pool
            .iter()
            .all(|c| c.paths_known && (!(c.sampled || c.forced) || c.viewed))
}

/// Is a stored equivalence still for the current heads? `None` = stale or never checked.
pub fn fresh_equivalence(
    stored: Option<Equivalence>,
    stored_head: Option<&str>,
    stored_rep_head: Option<&str>,
    head: &str,
    rep_head: &str,
) -> Option<Equivalence> {
    (stored_head == Some(head) && stored_rep_head == Some(rep_head))
        .then_some(stored)
        .flatten()
}

// ---- eligibility (spec 7) ----

/// Why a PR is left out of a bulk action. The serde form is the code stored in
/// `bulk_item.left_out`; [`ExcludeReason::text`] is the text shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ExcludeReason {
    NotOpen,
    YourOwnPr,
    Draft,
    ChangedSinceCheck,
    NotInCluster,
    Deviates,
    NotChecked,
    RepresentativeNotReviewed,
    NotSampled,
    CiFailing,
    CiPending,
    NoCi,
    SensitivePath,
    PathsNotKnown,
}

impl ExcludeReason {
    pub fn text(self) -> &'static str {
        match self {
            Self::NotOpen => "not open",
            Self::YourOwnPr => "your own PR",
            Self::Draft => "draft",
            Self::ChangedSinceCheck => "changed since check",
            Self::NotInCluster => "not in a cluster",
            Self::Deviates => "deviates from its cluster",
            Self::NotChecked => "not checked",
            Self::RepresentativeNotReviewed => "representative not reviewed",
            Self::NotSampled => "not sampled yet",
            Self::CiFailing => "CI failing",
            Self::CiPending => "CI pending",
            Self::NoCi => "no CI",
            Self::SensitivePath => "sensitive path",
            Self::PathsNotKnown => "paths not known yet",
        }
    }

    /// The stored code, e.g. `changed_since_check`.
    pub fn code(self) -> String {
        crate::write::enum_text(&self)
    }

    pub fn from_code(code: &str) -> Option<Self> {
        serde_json::from_value(serde_json::Value::String(code.to_owned())).ok()
    }

    /// Position in the check order of spec 7; a higher one got further.
    fn rank(self) -> u8 {
        match self {
            Self::NotOpen => 0,
            Self::YourOwnPr => 1,
            Self::Draft => 2,
            Self::ChangedSinceCheck => 3,
            Self::NotInCluster => 4,
            Self::Deviates | Self::NotChecked => 5,
            Self::RepresentativeNotReviewed => 6,
            Self::NotSampled => 7,
            Self::CiFailing | Self::CiPending | Self::NoCi => 8,
            Self::SensitivePath | Self::PathsNotKnown => 9,
        }
    }
}

/// A failed check with its detail (the glob of a sensitive path).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excluded {
    pub reason: ExcludeReason,
    pub detail: Option<String>,
}

impl Excluded {
    fn of(reason: ExcludeReason) -> Self {
        Self {
            reason,
            detail: None,
        }
    }

    /// `sensitive path: <glob>` or the plain reason text.
    pub fn text(&self) -> String {
        match &self.detail {
            Some(d) => format!("{}: {d}", self.reason.text()),
            None => self.reason.text().to_owned(),
        }
    }
}

/// What eligibility needs of the PR itself.
#[derive(Debug, Clone)]
pub struct MemberFacts<'a> {
    pub open: bool,
    pub mine: bool,
    pub draft: bool,
    pub head_sha: &'a str,
    /// Head at preview; `None` = no preview to compare with.
    pub preview_head: Option<&'a str>,
    pub ci: CiState,
    pub paths: Option<&'a [String]>,
    /// Sensitive globs of the PR's repo.
    pub sensitive: &'a [String],
}

/// What eligibility needs of one cluster the PR is in.
#[derive(Debug, Clone)]
pub struct ClusterFacts {
    pub is_representative: bool,
    /// Equivalence at the current heads (see [`fresh_equivalence`]); `None` = not checked.
    pub equivalence: Option<Equivalence>,
    pub representative_reviewed: bool,
    pub sample_done: bool,
}

fn open_checks(m: &MemberFacts<'_>, mine_blocks: bool) -> Result<(), Excluded> {
    if !m.open {
        return Err(Excluded::of(ExcludeReason::NotOpen));
    }
    if mine_blocks && m.mine {
        return Err(Excluded::of(ExcludeReason::YourOwnPr));
    }
    Ok(())
}

fn head_check(m: &MemberFacts<'_>) -> Result<(), Excluded> {
    match m.preview_head {
        Some(h) if h != m.head_sha => Err(Excluded::of(ExcludeReason::ChangedSinceCheck)),
        _ => Ok(()),
    }
}

fn cluster_checks(m: &MemberFacts<'_>, c: &ClusterFacts) -> Result<(), Excluded> {
    if !c.is_representative {
        match c.equivalence {
            Some(Equivalence::Same) => {}
            Some(Equivalence::Deviates) => return Err(Excluded::of(ExcludeReason::Deviates)),
            None => return Err(Excluded::of(ExcludeReason::NotChecked)),
        }
    }
    if !c.representative_reviewed {
        return Err(Excluded::of(ExcludeReason::RepresentativeNotReviewed));
    }
    if !c.sample_done {
        return Err(Excluded::of(ExcludeReason::NotSampled));
    }
    match m.ci {
        CiState::Success => {}
        CiState::Pending => return Err(Excluded::of(ExcludeReason::CiPending)),
        CiState::None => return Err(Excluded::of(ExcludeReason::NoCi)),
        CiState::Failure | CiState::Error => return Err(Excluded::of(ExcludeReason::CiFailing)),
    }
    let Some(paths) = m.paths else {
        return Err(Excluded::of(ExcludeReason::PathsNotKnown));
    };
    if let Some(glob) = sensitive_hold(paths, m.sensitive) {
        return Err(Excluded {
            reason: ExcludeReason::SensitivePath,
            detail: Some(glob),
        });
    }
    Ok(())
}

/// Bulk approve eligibility, first failed check wins (spec 7). `clusters` are the clusters the
/// PR is in; it is eligible when it passes in at least one (decision 184). When none passes
/// the reason of the cluster where it got furthest is returned. Done and Snoozed are not
/// checked (decision 183); drafts and own PRs are out (decision 182).
pub fn eligibility(m: &MemberFacts<'_>, clusters: &[ClusterFacts]) -> Result<(), Excluded> {
    open_checks(m, true)?;
    if m.draft {
        return Err(Excluded::of(ExcludeReason::Draft));
    }
    head_check(m)?;
    if clusters.is_empty() {
        return Err(Excluded::of(ExcludeReason::NotInCluster));
    }
    let mut furthest: Option<Excluded> = None;
    for c in clusters {
        match cluster_checks(m, c) {
            Ok(()) => return Ok(()),
            Err(e) => {
                if furthest
                    .as_ref()
                    .is_none_or(|f| e.reason.rank() > f.reason.rank())
                {
                    furthest = Some(e);
                }
            }
        }
    }
    Err(furthest.unwrap_or_else(|| Excluded::of(ExcludeReason::NotInCluster)))
}

/// Checks per action: approve as [`eligibility`]; request changes needs open, not mine, head
/// unchanged; comment needs open and head unchanged; local actions have no checks.
pub fn check_action(
    action: BulkAction,
    m: &MemberFacts<'_>,
    clusters: &[ClusterFacts],
) -> Result<(), Excluded> {
    match action {
        BulkAction::Approve => eligibility(m, clusters),
        BulkAction::RequestChanges => {
            open_checks(m, true)?;
            if m.draft {
                return Err(Excluded::of(ExcludeReason::Draft));
            }
            head_check(m)
        }
        BulkAction::Comment => {
            open_checks(m, false)?;
            head_check(m)
        }
        BulkAction::Done | BulkAction::Snooze | BulkAction::Tag => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn pr(key: &str, repo: &str, title: &str, author: &str) -> ClusterInput {
        ClusterInput {
            pr_key: key.into(),
            forge: "github".into(),
            repo: repo.into(),
            title: title.into(),
            author_login: author.into(),
            author_name: None,
            is_bot: false,
            paths: None,
            additions: 5,
            deletions: 1,
            created_at: ts("2026-12-10T10:00:00Z"),
            head_sha: "h".into(),
            head_branch: None,
        }
    }

    fn bot(key: &str, repo: &str, title: &str) -> ClusterInput {
        ClusterInput {
            is_bot: true,
            ..pr(key, repo, title, "dependabot[bot]")
        }
    }

    // ---- pattern ----

    fn with_paths(mut p: ClusterInput, paths: &[&str], add: u32, del: u32) -> ClusterInput {
        p.paths = Some(paths.iter().map(|s| (*s).to_owned()).collect());
        p.additions = add;
        p.deletions = del;
        p
    }

    #[test]
    fn pattern_files_title_and_diff_shape() {
        let a = with_paths(
            bot("a#1", "a", "Bump lodash from 4.17.20 to 4.17.21"),
            &["package.json", "yarn.lock"],
            2,
            1,
        );
        let b = with_paths(
            bot("b#2", "b", "Bump lodash from 4.17.19 to 4.17.21"),
            &["web/package.json", "web/package-lock.json"],
            2,
            1,
        );
        let p = cluster_pattern(&[&a, &b]);
        assert_eq!(p.files, vec!["*lock".to_owned(), "package.json".to_owned()]);
        assert_eq!(p.title, "bump lodash from * to *");
        assert_eq!(p.diff_shape, "±3 lines");
    }

    #[test]
    fn pattern_falls_back_to_extensions_and_a_range() {
        let a = with_paths(pr("a#1", "a", "Fix x", "u"), &["src/a.rs"], 1, 1);
        let b = with_paths(
            pr("b#2", "b", "Fix x", "u"),
            &["lib/b.rs", "README.md"],
            3,
            2,
        );
        let p = cluster_pattern(&[&a, &b]);
        assert_eq!(p.files, vec!["*.rs".to_owned()]);
        assert_eq!(p.diff_shape, "±2–5 lines");
        // no known paths: no files, the rest still works
        let c = pr("c#3", "c", "Fix x", "u");
        assert!(cluster_pattern(&[&c]).files.is_empty());
    }

    // ---- bump ----

    #[test]
    fn bump_parse_dependabot_renovate_and_prefixes() {
        let p = |t| parse_bump(t);
        assert_eq!(
            p("Bump lodash from 4.17.20 to 4.17.21"),
            Some(("lodash".into(), Some("4.17.20".into()), "4.17.21".into()))
        );
        assert_eq!(
            p("chore(deps): bump lodash from 4.17.20 to 4.17.21"),
            Some(("lodash".into(), Some("4.17.20".into()), "4.17.21".into()))
        );
        assert_eq!(
            p("Update dependency react to v18.3.1"),
            None,
            "renovate wording has `dependency` as the package, then no `to` word"
        );
        assert_eq!(
            p("Update react to v18.3.1"),
            Some(("react".into(), None, "v18.3.1".into()))
        );
        assert_eq!(
            p("Upgrade serde to 1.0.200"),
            Some(("serde".into(), None, "1.0.200".into()))
        );
        assert_eq!(p("Bump the npm group with 2 updates"), None);
        assert_eq!(p("Fix the bump in the road"), None);
    }

    #[test]
    fn bot_names_count_for_bitbucket() {
        let mut p = bot("a", "r1", "Bump x to 2.0.0");
        p.is_bot = false;
        p.author_login = "renovate-bot".into();
        assert!(is_bot(&p));
        p.author_login = "someone".into();
        p.author_name = Some("Snyk-Bot".into());
        assert!(is_bot(&p));
        p.author_name = None;
        assert!(!is_bot(&p));
    }

    #[test]
    fn jump_classes() {
        assert_eq!(jump_class("4.17.20", "4.17.21"), JumpClass::Patch);
        assert_eq!(jump_class("4.16.9", "4.17.0"), JumpClass::Minor);
        assert_eq!(jump_class("v1.9.9", "v2.0.0"), JumpClass::Major);
        assert_eq!(jump_class("2.0.0-beta.1", "2.0.0"), JumpClass::Patch);
        assert_eq!(jump_class("abc", "2.0.0"), JumpClass::Other);
        assert_eq!(jump_class("1.0", "latest"), JumpClass::Other);
    }

    #[test]
    fn bump_info_takes_lowest_from() {
        let b = bump_info(&[
            "Bump lodash from 4.17.20 to 4.17.21",
            "Bump lodash from 4.16.0 to 4.17.21",
            "Bump lodash from 4.17.5 to 4.17.21",
        ])
        .unwrap();
        assert_eq!(b.package, "lodash");
        assert_eq!(b.from.as_deref(), Some("4.16.0"));
        assert_eq!(b.to, "4.17.21");
        assert_eq!(b.jump, JumpClass::Minor);
        assert!(bump_info(&["Fix typo"]).is_none());
        let no_from = bump_info(&["Update react to 18.0.0"]).unwrap();
        assert_eq!(no_from.jump, JumpClass::Other);
    }

    #[test]
    fn changelog_link_picks_first_matching_url() {
        let body = "See https://github.com/x/y/issues/1 and \
            [notes](https://github.com/lodash/lodash/releases/tag/4.17.21). Also https://x.io/CHANGELOG.md";
        assert_eq!(
            changelog_link(body).as_deref(),
            Some("https://github.com/lodash/lodash/releases/tag/4.17.21")
        );
        assert_eq!(
            changelog_link("only https://x.io/changelog here").as_deref(),
            Some("https://x.io/changelog")
        );
        assert_eq!(changelog_link("https://x.io/docs"), None);
    }

    #[test]
    fn title_templates() {
        assert_eq!(
            title_template("Bump lodash from 4.17.20 to 4.17.21"),
            "bump lodash from * to *"
        );
        assert_eq!(
            title_template("Fix #123 in 'foo bar' (abcdef1234)"),
            "fix * in * (*)"
        );
        assert_eq!(title_template("  Release 42  "), "release *");
        assert_eq!(title_template("Don't touch"), "don't touch");
        assert_eq!(title_template("Update \"a\" to `b`"), "update * to *");
    }

    // ---- grouping ----

    #[test]
    fn bot_bump_groups_by_package_and_to_version() {
        let inputs = [
            bot("k1", "o/a", "Bump lodash from 4.17.20 to 4.17.21"),
            bot("k2", "o/b", "Bump lodash from 4.17.19 to 4.17.21"),
            bot("k3", "o/c", "Bump lodash from 4.17.20 to 4.17.22"),
            pr("k4", "o/d", "Bump lodash from 1.0.0 to 4.17.21", "human"),
        ];
        let c = compute_clusters(&inputs, &[]);
        let bump: Vec<_> = c
            .iter()
            .filter(|c| c.kind == ClusterKind::BotBump)
            .collect();
        assert_eq!(bump.len(), 1);
        assert_eq!(bump[0].signature, "bot_bump:lodash@4.17.21");
        assert_eq!(bump[0].members, ["k1", "k2"]);
        assert_eq!(bump[0].title, "Bump lodash 4.17.19 → 4.17.21");
    }

    #[test]
    fn min_two_members_and_removed_not_readded() {
        let inputs = [
            bot("k1", "o/a", "Bump x from 1.0.0 to 1.0.1"),
            bot("k2", "o/b", "Bump x from 1.0.0 to 1.0.1"),
            bot("k3", "o/c", "Bump x from 1.0.0 to 1.0.1"),
        ];
        assert_eq!(compute_clusters(&inputs[..1], &[]).len(), 0);
        let stored = [StoredGroup {
            signature: "bot_bump:x@1.0.1".into(),
            members: vec!["k1".into(), "k2".into(), "k3".into()],
            removed: vec!["k3".into()],
        }];
        let c = compute_clusters(&inputs, &stored);
        assert_eq!(c[0].members, ["k1", "k2"]);
        // Removing a second member leaves one: hidden.
        let stored = [StoredGroup {
            removed: vec!["k2".into(), "k3".into()],
            ..stored[0].clone()
        }];
        assert!(
            compute_clusters(&inputs, &stored)
                .iter()
                .all(|c| c.kind != ClusterKind::BotBump)
        );
    }

    #[test]
    fn signature_is_stable_when_members_change() {
        let mut inputs = vec![
            bot("k1", "o/a", "Bump x from 1.0.0 to 1.0.1"),
            bot("k2", "o/b", "Bump x from 1.0.0 to 1.0.1"),
            bot("k3", "o/c", "Bump x from 1.0.0 to 1.0.1"),
        ];
        let a = compute_clusters(&inputs, &[]);
        inputs.remove(0);
        let b = compute_clusters(&inputs, &[]);
        assert_eq!(a[0].signature, b[0].signature);
        assert_eq!(b[0].members, ["k2", "k3"]);
    }

    #[test]
    fn identical_member_sets_keep_higher_kind() {
        // Both bump and same-title groups have the same two members.
        let inputs = [
            bot("k1", "o/a", "Bump x from 1.0.0 to 1.0.1"),
            bot("k2", "o/b", "Bump x from 1.0.0 to 1.0.1"),
        ];
        let c = compute_clusters(&inputs, &[]);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].kind, ClusterKind::BotBump);
    }

    #[test]
    fn one_pr_in_several_clusters() {
        let mut inputs = vec![
            pr("a1", "o/a", "Migrate widget one", "ann"),
            pr("a2", "o/b", "Migrate widget two", "ann"),
            pr("c1", "o/c", "Migrate widget one", "cy"),
        ];
        inputs[0].head_branch = Some("migrate".into());
        inputs[1].head_branch = Some("migrate".into());
        let c = compute_clusters(&inputs, &[]);
        let kinds: Vec<_> = c.iter().map(|c| (c.kind, c.members.clone())).collect();
        assert!(kinds.contains(&(ClusterKind::AuthorBatch, vec!["a1".into(), "a2".into()])));
        assert!(kinds.contains(&(ClusterKind::SameTitle, vec!["a1".into(), "c1".into()])));
    }

    #[test]
    fn author_batch_by_branch_needs_two_repos() {
        let mut inputs = vec![pr("k1", "o/a", "One", "ann"), pr("k2", "o/a", "Two", "ann")];
        inputs[0].head_branch = Some("rename".into());
        inputs[1].head_branch = Some("rename".into());
        assert!(compute_clusters(&inputs, &[]).is_empty(), "same repo only");
        inputs[1].repo = "o/b".into();
        let c = compute_clusters(&inputs, &[]);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].signature, "author_batch:ann|branch:rename");
        assert_eq!(c[0].title, "ann: rename");
    }

    #[test]
    fn author_batch_by_title_within_72_hours_chained() {
        let mut inputs = vec![
            pr("k1", "o/a", "Rename foo to bar in 1", "ann"),
            pr("k2", "o/b", "Rename foo to bar in 2", "ann"),
            pr("k3", "o/c", "Rename foo to bar in 3", "ann"),
            pr("k4", "o/d", "Rename foo to bar in 4", "ann"),
        ];
        inputs[0].created_at = ts("2026-12-01T00:00:00Z");
        inputs[1].created_at = ts("2026-12-03T23:00:00Z"); // 71 h after k1
        inputs[2].created_at = ts("2026-12-06T22:00:00Z"); // 71 h after k2, chained
        inputs[3].created_at = ts("2026-12-12T00:00:00Z"); // far away
        let c = compute_clusters(&inputs, &[]);
        let batch = c
            .iter()
            .find(|c| c.kind == ClusterKind::AuthorBatch)
            .unwrap();
        assert_eq!(batch.members, ["k1", "k2", "k3"]);
        assert!(batch.signature.starts_with("author_batch:ann|title:"));
        assert!(!batch.signature.contains("12"), "no time in the key");
    }

    #[test]
    fn author_batch_split_keeps_stored_group_then_largest() {
        let mk = |k: &str, repo: &str, day: u32| {
            let mut p = pr(k, repo, "x", "ann");
            p.head_branch = Some("b".into());
            p.created_at = ts(&format!("2026-12-{day:02}T00:00:00Z"));
            p
        };
        // Group A: k1,k2 early. Group B: k3,k4,k5 late (larger).
        let inputs = [
            mk("k1", "o/a", 1),
            mk("k2", "o/b", 1),
            mk("k3", "o/a", 10),
            mk("k4", "o/b", 10),
            mk("k5", "o/c", 10),
        ];
        let batch = |c: Vec<ClusterCandidate>| {
            c.into_iter()
                .find(|c| c.kind == ClusterKind::AuthorBatch)
                .unwrap()
                .members
        };
        assert_eq!(batch(compute_clusters(&inputs, &[])), ["k3", "k4", "k5"]);
        let stored = [StoredGroup {
            signature: "author_batch:ann|branch:b".into(),
            members: vec!["k1".into(), "k2".into(), "k9".into()],
            removed: vec![],
        }];
        assert_eq!(batch(compute_clusters(&inputs, &stored)), ["k1", "k2"]);
    }

    #[test]
    fn same_title_template_groups_and_bots_excluded_from_author_batch() {
        let inputs = [
            pr("k1", "o/a", "Release 1.2.3", "ann"),
            pr("k2", "o/b", "Release 2.0.0", "bob"),
        ];
        let c = compute_clusters(&inputs, &[]);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].kind, ClusterKind::SameTitle);
        assert_eq!(c[0].signature, "same_title:release *");
        let bots = [bot("k1", "o/a", "Sync data"), bot("k2", "o/b", "Sync data")];
        let c = compute_clusters(&bots, &[]);
        assert!(c.iter().all(|c| c.kind != ClusterKind::AuthorBatch));
    }

    #[test]
    fn diff_shape_groups_by_paths_and_size() {
        let mut a = pr("k1", "o/a", "A", "ann");
        let mut b = pr("k2", "o/b", "B", "bob");
        let mut c3 = pr("k3", "o/c", "C", "cy");
        a.paths = Some(vec![
            "src/db/migrations/001_x.sql".into(),
            "README.md".into(),
        ]);
        b.paths = Some(vec![
            "lib/db/migrations/002_x.sql".into(),
            "README.md".into(),
        ]);
        c3.paths = Some(vec![
            "lib/db/migrations/002_x.sql".into(),
            "README.md".into(),
        ]);
        c3.additions = 99;
        let c = compute_clusters(&[a, b, c3], &[]);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].kind, ClusterKind::DiffShape);
        assert_eq!(c[0].members, ["k1", "k2"]);
        assert_eq!(c[0].title, "Same diff shape: +5 −1 in 2 files");
    }

    #[test]
    fn representative_smallest_diff_then_oldest_unless_chosen() {
        let mut a = pr("a", "o/a", "t", "x");
        let mut b = pr("b", "o/b", "t", "x");
        let mut c = pr("c", "o/c", "t", "x");
        a.additions = 10;
        b.additions = 3;
        c.additions = 3;
        b.created_at = ts("2026-12-09T00:00:00Z");
        c.created_at = ts("2026-12-08T00:00:00Z");
        let all = [&a, &b, &c];
        assert_eq!(choose_representative(None, &all).as_deref(), Some("c"));
        assert_eq!(choose_representative(Some("a"), &all).as_deref(), Some("a"));
        // Chosen one closed: automatic again.
        assert_eq!(choose_representative(Some("z"), &all).as_deref(), Some("c"));
        assert_eq!(choose_representative(None, &[]), None);
    }

    // ---- sampling ----

    fn cand(key: &str) -> SampleCandidate {
        SampleCandidate {
            pr_key: key.into(),
            same: true,
            is_representative: false,
            mine: false,
            draft: false,
            forced: false,
            paths_known: true,
            sampled: false,
            viewed: false,
        }
    }

    #[test]
    fn suggested_size_is_ten_percent_min_two_capped() {
        assert_eq!(suggested_sample_size(0), 0);
        assert_eq!(suggested_sample_size(1), 1);
        assert_eq!(suggested_sample_size(2), 2);
        assert_eq!(suggested_sample_size(5), 2);
        assert_eq!(suggested_sample_size(20), 2);
        assert_eq!(suggested_sample_size(21), 3);
        assert_eq!(suggested_sample_size(100), 10);
    }

    #[test]
    fn pool_excludes_mine_draft_representative_and_deviating() {
        let mut v: Vec<_> = ["a", "b", "c", "d", "e", "f"]
            .into_iter()
            .map(cand)
            .collect();
        v[1].mine = true;
        v[2].draft = true;
        v[3].is_representative = true;
        v[4].same = false;
        let pool: Vec<_> = sample_pool(&v).iter().map(|c| c.pr_key.as_str()).collect();
        assert_eq!(pool, ["a", "f"]);
    }

    #[test]
    fn forced_picks_come_on_top_incl_lockfiles() {
        let globs = crate::risk::default_sensitive();
        let lock = vec!["Cargo.lock".to_owned()];
        let plain = vec!["src/a.rs".to_owned()];
        assert!(forced_by_sensitive(&lock, &globs));
        assert!(!forced_by_sensitive(&plain, &globs));
        let mut v: Vec<_> = ["a", "b", "c", "d"].into_iter().map(cand).collect();
        v[0].forced = true;
        let picks = pick_sample(&v, 2, 7, false);
        assert_eq!(picks.len(), 3);
        assert!(picks.contains(&"a".to_owned()));
        let picks = pick_sample(&v, 0, 7, false);
        assert_eq!(picks, ["a"]);
    }

    #[test]
    fn lockfiles_do_not_hold_but_other_sensitive_paths_do() {
        let globs = crate::risk::default_sensitive();
        assert_eq!(sensitive_hold(&["Cargo.lock".to_owned()], &globs), None);
        assert_eq!(
            sensitive_hold(&["web/package-lock.json".to_owned()], &globs),
            None
        );
        assert_eq!(
            sensitive_hold(&[".github/workflows/ci.yml".to_owned()], &globs).as_deref(),
            Some(".github/workflows/**")
        );
        assert_eq!(
            sensitive_hold(&["src/auth/mod.rs".to_owned()], &globs).as_deref(),
            Some("auth")
        );
    }

    #[test]
    fn pick_keeps_viewed_redraws_unviewed_and_lowering_drops_unviewed_first() {
        let mut v: Vec<_> = ["a", "b", "c", "d", "e", "f"]
            .into_iter()
            .map(cand)
            .collect();
        v[0].sampled = true;
        v[0].viewed = true;
        v[1].sampled = true;
        v[2].sampled = true;
        // Same size: nothing moves.
        let keep = pick_sample(&v, 3, 1, false);
        assert_eq!(keep, ["a", "b", "c"]);
        // Lower to 2: the viewed one stays, one unviewed is dropped.
        let lower = pick_sample(&v, 2, 1, false);
        assert_eq!(lower.len(), 2);
        assert!(lower.contains(&"a".to_owned()));
        // Redraw: viewed stays, size is met again.
        let redraw = pick_sample(&v, 3, 99, true);
        assert_eq!(redraw.len(), 3);
        assert!(redraw.contains(&"a".to_owned()));
        // Grow: existing picks stay.
        let grow = pick_sample(&v, 5, 3, false);
        assert_eq!(grow.len(), 5);
        assert!(
            ["a", "b", "c"]
                .iter()
                .all(|k| grow.contains(&(*k).to_owned()))
        );
        // Size beyond the pool is capped.
        assert_eq!(pick_sample(&v, 50, 3, false).len(), 6);
    }

    #[test]
    fn sample_done_needs_size_and_all_picks_viewed() {
        let mut v: Vec<_> = ["a", "b"].into_iter().map(cand).collect();
        assert!(!sample_done(&v, false));
        v[0].sampled = true;
        assert!(!sample_done(&v, true));
        v[0].viewed = true;
        assert!(sample_done(&v, true));
        assert!(sample_done(&[], false), "empty pool is done");
    }

    #[test]
    fn sample_done_needs_forced_and_known_paths() {
        let mut v: Vec<_> = ["a", "b"].into_iter().map(cand).collect();
        v[0].sampled = true;
        v[0].viewed = true;
        assert!(sample_done(&v, true));
        // A lockfile member not stored as picked still has to be viewed.
        v[1].forced = true;
        assert!(!sample_done(&v, true));
        v[1].viewed = true;
        assert!(sample_done(&v, true));
        // Unknown paths: not done.
        v[1].paths_known = false;
        assert!(!sample_done(&v, true));
    }

    #[test]
    fn fresh_equivalence_needs_both_heads() {
        let s = Some(Equivalence::Same);
        assert_eq!(fresh_equivalence(s, Some("h"), Some("r"), "h", "r"), s);
        assert_eq!(fresh_equivalence(s, Some("h"), Some("r"), "h2", "r"), None);
        assert_eq!(fresh_equivalence(s, Some("h"), Some("r"), "h", "r2"), None);
        assert_eq!(fresh_equivalence(s, None, None, "h", "r"), None);
    }

    // ---- eligibility ----

    fn paths() -> Vec<String> {
        vec!["src/a.rs".into()]
    }

    fn ok_cluster() -> ClusterFacts {
        ClusterFacts {
            is_representative: false,
            equivalence: Some(Equivalence::Same),
            representative_reviewed: true,
            sample_done: true,
        }
    }

    fn facts<'a>(p: &'a [String], sens: &'a [String]) -> MemberFacts<'a> {
        MemberFacts {
            open: true,
            mine: false,
            draft: false,
            head_sha: "h",
            preview_head: Some("h"),
            ci: CiState::Success,
            paths: Some(p),
            sensitive: sens,
        }
    }

    fn reason(r: Result<(), Excluded>) -> ExcludeReason {
        r.unwrap_err().reason
    }

    #[test]
    fn eligible_when_everything_passes() {
        let p = paths();
        let sens = crate::risk::default_sensitive();
        assert!(eligibility(&facts(&p, &sens), &[ok_cluster()]).is_ok());
    }

    #[test]
    fn one_test_per_reason() {
        let p = paths();
        let sens = crate::risk::default_sensitive();
        let ok = || facts(&p, &sens);
        let c = ok_cluster;

        let mut m = ok();
        m.open = false;
        assert_eq!(reason(eligibility(&m, &[c()])), ExcludeReason::NotOpen);
        let mut m = ok();
        m.mine = true;
        assert_eq!(reason(eligibility(&m, &[c()])), ExcludeReason::YourOwnPr);
        let mut m = ok();
        m.draft = true;
        assert_eq!(reason(eligibility(&m, &[c()])), ExcludeReason::Draft);
        let mut m = ok();
        m.preview_head = Some("old");
        assert_eq!(
            reason(eligibility(&m, &[c()])),
            ExcludeReason::ChangedSinceCheck
        );
        assert_eq!(reason(eligibility(&ok(), &[])), ExcludeReason::NotInCluster);

        let mut cl = c();
        cl.equivalence = Some(Equivalence::Deviates);
        assert_eq!(reason(eligibility(&ok(), &[cl])), ExcludeReason::Deviates);
        let mut cl = c();
        cl.equivalence = None;
        assert_eq!(reason(eligibility(&ok(), &[cl])), ExcludeReason::NotChecked);
        // The representative itself needs no equivalence.
        let mut cl = c();
        cl.equivalence = None;
        cl.is_representative = true;
        assert!(eligibility(&ok(), &[cl]).is_ok());
        let mut cl = c();
        cl.representative_reviewed = false;
        assert_eq!(
            reason(eligibility(&ok(), &[cl])),
            ExcludeReason::RepresentativeNotReviewed
        );
        let mut cl = c();
        cl.sample_done = false;
        assert_eq!(reason(eligibility(&ok(), &[cl])), ExcludeReason::NotSampled);

        for (ci, want) in [
            (CiState::Failure, ExcludeReason::CiFailing),
            (CiState::Error, ExcludeReason::CiFailing),
            (CiState::Pending, ExcludeReason::CiPending),
            (CiState::None, ExcludeReason::NoCi),
        ] {
            let mut m = ok();
            m.ci = ci;
            assert_eq!(reason(eligibility(&m, &[c()])), want);
        }

        let mut m = ok();
        m.paths = None;
        assert_eq!(
            reason(eligibility(&m, &[c()])),
            ExcludeReason::PathsNotKnown
        );
        let sens_paths = vec!["infra/main.tf".to_owned()];
        let m = facts(&sens_paths, &sens);
        let e = eligibility(&m, &[c()]).unwrap_err();
        assert_eq!(e.reason, ExcludeReason::SensitivePath);
        assert_eq!(e.text(), "sensitive path: infra/**");
    }

    #[test]
    fn lockfile_touch_does_not_hold_the_bulk() {
        let sens = crate::risk::default_sensitive();
        let p = vec!["package.json".to_owned(), "package-lock.json".to_owned()];
        assert!(eligibility(&facts(&p, &sens), &[ok_cluster()]).is_ok());
    }

    #[test]
    fn eligible_when_any_cluster_passes_else_furthest_reason() {
        let p = paths();
        let sens = crate::risk::default_sensitive();
        let m = facts(&p, &sens);
        let mut deviates = ok_cluster();
        deviates.equivalence = Some(Equivalence::Deviates);
        let mut unsampled = ok_cluster();
        unsampled.sample_done = false;
        assert!(eligibility(&m, &[deviates.clone(), ok_cluster()]).is_ok());
        assert!(eligibility(&m, &[ok_cluster(), deviates.clone()]).is_ok());
        assert_eq!(
            reason(eligibility(&m, &[deviates, unsampled])),
            ExcludeReason::NotSampled
        );
    }

    #[test]
    fn done_and_snoozed_are_not_a_check_and_other_actions() {
        // MemberFacts carries no Done / Snoozed: nothing to leave out (decision 183).
        let p = paths();
        let sens = crate::risk::default_sensitive();
        let mut m = facts(&p, &sens);
        m.mine = true;
        m.ci = CiState::Failure;
        assert!(
            check_action(BulkAction::Comment, &m, &[]).is_ok(),
            "mine may be commented"
        );
        assert_eq!(
            reason(check_action(BulkAction::RequestChanges, &m, &[])),
            ExcludeReason::YourOwnPr
        );
        m.mine = false;
        assert!(check_action(BulkAction::RequestChanges, &m, &[]).is_ok());
        m.preview_head = Some("old");
        assert_eq!(
            reason(check_action(BulkAction::Comment, &m, &[])),
            ExcludeReason::ChangedSinceCheck
        );
        m.open = false;
        for a in [BulkAction::Done, BulkAction::Snooze, BulkAction::Tag] {
            assert!(check_action(a, &m, &[]).is_ok());
        }
        assert_eq!(
            reason(check_action(BulkAction::Approve, &m, &[])),
            ExcludeReason::NotOpen
        );
    }

    #[test]
    fn reason_codes_round_trip() {
        for r in [
            ExcludeReason::ChangedSinceCheck,
            ExcludeReason::YourOwnPr,
            ExcludeReason::SensitivePath,
        ] {
            assert_eq!(ExcludeReason::from_code(&r.code()), Some(r));
        }
        assert_eq!(
            ExcludeReason::ChangedSinceCheck.code(),
            "changed_since_check"
        );
        assert_eq!(ExcludeReason::from_code("nope"), None);
        assert_eq!(
            ClusterKind::parse("diff_shape"),
            Some(ClusterKind::DiffShape)
        );
    }
}
