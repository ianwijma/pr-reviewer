//! Risk score of a PR (M6 spec section 4). Pure functions: size, file count, CI, sensitive
//! paths and missing test changes add points; the points give a tier and the reasons show why.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::model::{CiState, PrSummary};
use crate::noise::{is_test_path, noise_kind};
use crate::review::FileStatus;

// ---- points table ----

/// Lines (additions + deletions) from which a change adds 1, 2 and 3 points.
const LINES_MEDIUM: u64 = 50;
const LINES_LARGE: u64 = 200;
const LINES_HUGE: u64 = 500;
/// Files from which the count adds 1 point.
const MANY_FILES: u64 = 20;
const POINTS_FILES: u32 = 1;
const POINTS_CI: u32 = 2;
const POINTS_SENSITIVE: u32 = 3;
const POINTS_NO_TESTS: u32 = 1;
const POINTS_AUTHOR: u32 = 1;
/// "No test changes" only counts for changes of at least this many lines.
const NO_TESTS_MIN_LINES: u64 = 50;
/// Score from which the tier is Medium and High.
const TIER_MEDIUM: u32 = 3;
const TIER_HIGH: u32 = 5;

/// Decision 52 and 142: auth and permission code, CI and deploy config, migrations, secrets
/// and env files, lockfiles. `word:<w>` matches a whole path word (decision 145): the path is
/// split on `/ . _ -` and case changes, and a word equals `<w>` or `<w>s`.
pub const DEFAULT_SENSITIVE: &[&str] = &[
    "word:auth",
    "word:permission",
    ".github/workflows/**",
    ".gitlab-ci.yml",
    "bitbucket-pipelines.yml",
    "**/Dockerfile",
    "deploy/**",
    "infra/**",
    "**/migrations/**",
    "**/.env*",
    "**/*secret*",
    "**/*.pem",
    "**/*.key",
    "**/package-lock.json",
    "**/pnpm-lock.yaml",
    "**/yarn.lock",
    "**/Cargo.lock",
    "**/poetry.lock",
    "**/Gemfile.lock",
    "**/composer.lock",
    "**/go.sum",
];

/// File names of the lockfile globs in [`DEFAULT_SENSITIVE`] (`**/<name>`).
pub const LOCKFILE_NAMES: &[&str] = &[
    "package-lock.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "Cargo.lock",
    "poetry.lock",
    "Gemfile.lock",
    "composer.lock",
    "go.sum",
];

/// A sensitive glob that only names a lockfile (decision 171 lifts the bulk hold for these).
pub fn is_lockfile_glob(glob: &str) -> bool {
    let name = glob.strip_prefix("**/").unwrap_or(glob);
    LOCKFILE_NAMES.iter().any(|n| n.eq_ignore_ascii_case(name))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum RiskTier {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum RiskReasonKind {
    Size,
    Files,
    Sensitive,
    Tests,
    Ci,
    Author,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RiskReason {
    pub kind: RiskReasonKind,
    /// E.g. "Large change: 599 lines".
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Risk {
    pub score: u32,
    pub tier: RiskTier,
    pub reasons: Vec<RiskReason>,
    /// The changed paths were known; false means the path factors were skipped.
    pub paths_known: bool,
}

pub struct RiskInput<'a> {
    pub additions: u64,
    pub deletions: u64,
    pub files_count: u64,
    pub ci_state: CiState,
    /// Changed paths, when the file list is known.
    pub paths: Option<&'a [String]>,
    /// Sensitive path globs, usually [`DEFAULT_SENSITIVE`].
    pub sensitive: &'a [String],
    /// The author is a first-time contributor: adds 1 point (decision 148).
    pub first_time_author: Option<bool>,
}

pub fn tier_of(score: u32) -> RiskTier {
    if score >= TIER_HIGH {
        RiskTier::High
    } else if score >= TIER_MEDIUM {
        RiskTier::Medium
    } else {
        RiskTier::Low
    }
}

pub fn default_sensitive() -> Vec<String> {
    DEFAULT_SENSITIVE.iter().map(|s| (*s).to_owned()).collect()
}

/// Risk of a PR from its summary alone: no paths, default sensitive globs.
pub fn assess_summary(s: &PrSummary) -> Risk {
    assess(&RiskInput {
        additions: u64::from(s.additions),
        deletions: u64::from(s.deletions),
        files_count: u64::from(s.files_count),
        ci_state: s.ci_state,
        paths: None,
        sensitive: &[],
        first_time_author: s.first_time_author,
    })
}

pub fn assess(input: &RiskInput) -> Risk {
    let mut score = 0;
    let mut reasons = Vec::new();
    let mut add = |points: u32, kind: RiskReasonKind, label: String| {
        score += points;
        reasons.push(RiskReason { kind, label });
    };

    let lines = input.additions + input.deletions;
    if lines >= LINES_MEDIUM {
        let (points, label) = if lines >= LINES_HUGE {
            (3, format!("Large change: {lines} lines"))
        } else if lines >= LINES_LARGE {
            (2, format!("Large change: {lines} lines"))
        } else {
            (1, format!("Change: {lines} lines"))
        };
        add(points, RiskReasonKind::Size, label);
    }
    if input.files_count >= MANY_FILES {
        add(
            POINTS_FILES,
            RiskReasonKind::Files,
            format!("Many files: {}", input.files_count),
        );
    }
    if input.ci_state == CiState::Failure {
        add(POINTS_CI, RiskReasonKind::Ci, "CI failing".to_owned());
    }
    if input.first_time_author == Some(true) {
        add(
            POINTS_AUTHOR,
            RiskReasonKind::Author,
            "First-time contributor".to_owned(),
        );
    }
    if let Some(paths) = input.paths {
        if let Some(what) = first_sensitive(paths, input.sensitive) {
            add(
                POINTS_SENSITIVE,
                RiskReasonKind::Sensitive,
                format!("Touches {what} (sensitive path)"),
            );
        }
        // A stored list shorter than the file count was cut short: a test file may be missing.
        let complete = paths.len() as u64 >= input.files_count;
        if complete && lines >= NO_TESTS_MIN_LINES && changes_source_without_tests(paths) {
            add(
                POINTS_NO_TESTS,
                RiskReasonKind::Tests,
                "No test changes".to_owned(),
            );
        }
    }
    Risk {
        score,
        tier: tier_of(score),
        reasons,
        paths_known: input.paths.is_some(),
    }
}

/// A non-noise, non-test source file changed and no test file did.
fn changes_source_without_tests(paths: &[String]) -> bool {
    if paths.iter().any(|p| is_test_path(p)) {
        return false;
    }
    paths
        .iter()
        .any(|p| noise_kind(p, FileStatus::Modified, 1, 0).is_none())
}

/// The first changed path that is sensitive, shown as its directory for a directory glob
/// (`.github/workflows`) and as the file otherwise.
fn first_sensitive(paths: &[String], globs: &[String]) -> Option<String> {
    for path in paths {
        for glob in globs {
            if let Some(word) = glob.strip_prefix(WORD_PREFIX) {
                if let Some(i) = word_segment(word, path) {
                    let segs: Vec<&str> = path.split('/').collect();
                    return Some(if i + 1 < segs.len() {
                        segs[..=i].join("/")
                    } else {
                        path.clone()
                    });
                }
            } else if glob_match(glob, path) {
                return Some(if glob.ends_with("/**") {
                    path.rsplit_once('/')
                        .map_or_else(|| path.clone(), |(dir, _)| dir.to_owned())
                } else {
                    path.clone()
                });
            }
        }
    }
    None
}

const WORD_PREFIX: &str = "word:";

/// Words of one path segment: split on `. _ -` and case changes (`UserAuth` is `user`,
/// `auth`; `HTTPAuth` is `http`, `auth`), lowercased.
fn segment_words(seg: &str) -> Vec<String> {
    let chars: Vec<char> = seg.chars().collect();
    let mut words = Vec::new();
    let mut cur = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if matches!(c, '.' | '_' | '-') {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            continue;
        }
        let prev = i.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(i + 1).copied();
        let boundary = c.is_uppercase()
            && prev.is_some_and(|p| {
                p.is_lowercase() || (p.is_uppercase() && next.is_some_and(char::is_lowercase))
            });
        if boundary && !cur.is_empty() {
            words.push(std::mem::take(&mut cur));
        }
        cur.extend(c.to_lowercase());
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

/// Index of the first path segment holding the whole word `word` (or its plural).
fn word_segment(word: &str, path: &str) -> Option<usize> {
    let word = word.to_lowercase();
    let plural = format!("{word}s");
    path.split('/').position(|seg| {
        segment_words(seg)
            .iter()
            .any(|w| *w == word || *w == plural)
    })
}

/// Case-insensitive glob over `/`-separated paths: `**` as a whole segment matches zero or
/// more directories, `*` matches any run of characters inside a segment, `?` one character.
/// `word:<w>` matches a path with the whole word `<w>` in it (see [`DEFAULT_SENSITIVE`]).
pub fn glob_match(pattern: &str, path: &str) -> bool {
    if let Some(word) = pattern.strip_prefix(WORD_PREFIX) {
        return word_segment(word, path).is_some();
    }
    let pat: Vec<String> = pattern.split('/').map(str::to_lowercase).collect();
    let segs: Vec<String> = path.split('/').map(str::to_lowercase).collect();
    segments_match(&pat, &segs)
}

fn segments_match(pat: &[String], segs: &[String]) -> bool {
    // Table over pattern segments from the back: `next[j]` = the rest of the pattern matches
    // `segs[j..]`. Linear in pattern x path (F5), no recursion.
    let n = segs.len();
    let mut next: Vec<bool> = (0..=n).map(|j| j == n).collect();
    for (i, p) in pat.iter().enumerate().rev() {
        let mut cur = vec![false; n + 1];
        if p == "**" {
            if i + 1 == pat.len() {
                // A trailing `**` needs at least one more segment (a directory has content).
                for (j, c) in cur.iter_mut().enumerate() {
                    *c = j < n;
                }
            } else {
                // Zero or more directories: any later start of the rest works.
                let mut any = false;
                for j in (0..=n).rev() {
                    any |= next[j];
                    cur[j] = any;
                }
            }
        } else {
            for j in 0..n {
                cur[j] = next[j + 1] && segment_match(p, &segs[j]);
            }
        }
        next = cur;
    }
    next[0]
}

/// `*` and `?` inside one segment.
fn segment_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) && p[pi] != '*' {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ti));
            pi += 1;
        } else if let Some((sp, st)) = star {
            pi = sp + 1;
            ti = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sens() -> Vec<String> {
        default_sensitive()
    }

    fn paths(p: &[&str]) -> Vec<String> {
        p.iter().map(|s| (*s).to_owned()).collect()
    }

    fn run(lines: u64, files: u64, ci: CiState, p: Option<&[&str]>) -> Risk {
        let owned = p.map(paths);
        let sensitive = sens();
        assess(&RiskInput {
            additions: lines,
            deletions: 0,
            files_count: files,
            ci_state: ci,
            paths: owned.as_deref(),
            sensitive: &sensitive,
            first_time_author: None,
        })
    }

    fn kinds(r: &Risk) -> Vec<RiskReasonKind> {
        r.reasons.iter().map(|x| x.kind).collect()
    }

    #[test]
    fn small_change_is_low_without_reasons() {
        let r = run(10, 2, CiState::Success, None);
        assert_eq!((r.score, r.tier), (0, RiskTier::Low));
        assert!(r.reasons.is_empty() && !r.paths_known);
    }

    #[test]
    fn size_steps() {
        assert_eq!(run(49, 1, CiState::None, None).score, 0);
        let r = run(50, 1, CiState::None, None);
        assert_eq!(r.score, 1);
        assert_eq!(r.reasons[0].label, "Change: 50 lines");
        assert_eq!(run(199, 1, CiState::None, None).score, 1);
        let r = run(200, 1, CiState::None, None);
        assert_eq!(r.score, 2);
        assert_eq!(r.reasons[0].label, "Large change: 200 lines");
        assert_eq!(run(499, 1, CiState::None, None).score, 2);
        assert_eq!(run(500, 1, CiState::None, None).score, 3);
    }

    #[test]
    fn additions_and_deletions_add_up() {
        let r = assess(&RiskInput {
            additions: 300,
            deletions: 299,
            files_count: 1,
            ci_state: CiState::None,
            paths: None,
            sensitive: &[],
            first_time_author: Some(true),
        });
        assert_eq!(r.reasons[0].label, "Large change: 599 lines");
    }

    #[test]
    fn many_files_and_ci() {
        assert_eq!(run(0, 19, CiState::None, None).score, 0);
        let r = run(0, 20, CiState::None, None);
        assert_eq!(r.score, 1);
        assert_eq!(r.reasons[0].label, "Many files: 20");
        let r = run(0, 1, CiState::Failure, None);
        assert_eq!((r.score, kinds(&r)), (2, vec![RiskReasonKind::Ci]));
        // Only a failure counts.
        assert_eq!(run(0, 1, CiState::Error, None).score, 0);
        assert_eq!(run(0, 1, CiState::Pending, None).score, 0);
    }

    #[test]
    fn sensitive_path_needs_known_paths() {
        let r = run(1, 1, CiState::None, Some(&["src/auth/login.rs"]));
        assert_eq!(r.score, 3);
        assert_eq!(r.tier, RiskTier::Medium);
        assert_eq!(r.reasons[0].label, "Touches src/auth (sensitive path)");
        assert!(r.paths_known);
        let r = run(1, 1, CiState::None, None);
        assert_eq!(r.score, 0);
    }

    #[test]
    fn sensitive_label_names_dir_or_file() {
        let r = run(1, 1, CiState::None, Some(&[".github/workflows/ci.yml"]));
        assert_eq!(
            r.reasons[0].label,
            "Touches .github/workflows (sensitive path)"
        );
        let r = run(1, 1, CiState::None, Some(&["Cargo.lock"]));
        assert_eq!(r.reasons[0].label, "Touches Cargo.lock (sensitive path)");
        let r = run(
            1,
            1,
            CiState::None,
            Some(&["crates/db/src/migrations/001.sql"]),
        );
        assert_eq!(
            r.reasons[0].label,
            "Touches crates/db/src/migrations (sensitive path)"
        );
    }

    #[test]
    fn no_test_changes() {
        let r = run(50, 1, CiState::None, Some(&["src/lib.rs"]));
        assert_eq!(kinds(&r), vec![RiskReasonKind::Size, RiskReasonKind::Tests]);
        assert_eq!(r.score, 2);
        // A test file changed.
        let r = run(50, 2, CiState::None, Some(&["src/lib.rs", "tests/a.rs"]));
        assert_eq!(kinds(&r), vec![RiskReasonKind::Size]);
        // Below 50 lines.
        let r = run(49, 1, CiState::None, Some(&["src/lib.rs"]));
        assert!(r.reasons.is_empty());
        // Only noise changed: no source file.
        let r = run(60, 1, CiState::None, Some(&["web/pnpm-lock.yaml"]));
        assert!(!kinds(&r).contains(&RiskReasonKind::Tests));
        // Unknown paths skip the factor.
        let r = run(60, 1, CiState::None, None);
        assert_eq!(kinds(&r), vec![RiskReasonKind::Size]);
    }

    #[test]
    fn no_test_changes_needs_the_whole_file_list() {
        // 3 files changed but only 2 paths stored: a test file may be missing.
        let r = run(60, 3, CiState::None, Some(&["src/a.rs", "src/b.rs"]));
        assert!(!kinds(&r).contains(&RiskReasonKind::Tests));
        let r = run(60, 2, CiState::None, Some(&["src/a.rs", "src/b.rs"]));
        assert!(kinds(&r).contains(&RiskReasonKind::Tests));
    }

    #[test]
    fn auth_and_permission_match_whole_words() {
        for p in [
            "src/auth/x.rs",
            "auth.ts",
            "user_auth.go",
            "src/UserAuth.java",
            "src/permissions/mod.rs",
            "lib/permission.rb",
            "api/http-auth.rs",
        ] {
            assert_eq!(run(1, 1, CiState::None, Some(&[p])).score, 3, "{p}");
        }
        for p in [
            "web/AuthorChip.tsx",
            "oauthlib/x.py",
            "src/author.rs",
            "src/authentication.rs",
        ] {
            assert_eq!(run(1, 1, CiState::None, Some(&[p])).score, 0, "{p}");
        }
    }

    #[test]
    fn lockfile_globs_are_told_apart() {
        for n in LOCKFILE_NAMES {
            let glob = format!("**/{n}");
            assert!(DEFAULT_SENSITIVE.contains(&glob.as_str()), "{glob}");
            assert!(is_lockfile_glob(&glob), "{glob}");
        }
        let lock_count = DEFAULT_SENSITIVE
            .iter()
            .filter(|g| is_lockfile_glob(g))
            .count();
        assert_eq!(lock_count, LOCKFILE_NAMES.len());
        assert!(!is_lockfile_glob("**/migrations/**"));
        assert!(!is_lockfile_glob("word:auth"));
    }

    #[test]
    fn lockfiles_are_default_sensitive_globs() {
        for p in [
            "Cargo.lock",
            "web/pnpm-lock.yaml",
            "go.sum",
            "a/b/Gemfile.lock",
        ] {
            let r = run(1, 1, CiState::None, Some(&[p]));
            assert_eq!(r.score, 3, "{p}");
            assert_eq!(r.reasons[0].label, format!("Touches {p} (sensitive path)"));
        }
        // With the glob removed, the lockfile no longer counts.
        let r = assess(&RiskInput {
            additions: 1,
            deletions: 0,
            files_count: 1,
            ci_state: CiState::None,
            paths: Some(&["Cargo.lock".to_owned()]),
            sensitive: &[],
            first_time_author: None,
        });
        assert_eq!(r.score, 0);
    }

    #[test]
    fn first_time_contributor_adds_one_point() {
        let r = assess(&RiskInput {
            additions: 1,
            deletions: 0,
            files_count: 1,
            ci_state: CiState::None,
            paths: None,
            sensitive: &[],
            first_time_author: Some(true),
        });
        assert_eq!((r.score, kinds(&r)), (1, vec![RiskReasonKind::Author]));
        assert_eq!(r.reasons[0].label, "First-time contributor");
        assert_eq!(run(1, 1, CiState::None, None).score, 0);
    }

    #[test]
    fn pathological_glob_finishes_fast() {
        let pattern = format!("{}x", "**/".repeat(200));
        let path = format!("{}y", "a/".repeat(200));
        let start = std::time::Instant::now();
        assert!(!glob_match(&pattern, &path));
        assert!(glob_match(&pattern, &format!("{}x", "a/".repeat(200))));
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn tier_edges() {
        assert_eq!(tier_of(0), RiskTier::Low);
        assert_eq!(tier_of(2), RiskTier::Low);
        assert_eq!(tier_of(3), RiskTier::Medium);
        assert_eq!(tier_of(4), RiskTier::Medium);
        assert_eq!(tier_of(5), RiskTier::High);
        assert_eq!(tier_of(9), RiskTier::High);
        // 3 (size) + 2 (ci) = 5.
        assert_eq!(run(500, 1, CiState::Failure, None).tier, RiskTier::High);
    }

    #[test]
    fn glob_matcher() {
        assert!(glob_match("**/auth/**", "auth/x.rs"));
        assert!(glob_match("**/auth/**", "a/b/auth/x.rs"));
        assert!(!glob_match("**/auth/**", "a/author/x.rs"));
        assert!(!glob_match("**/auth/**", "a/auth"));
        assert!(glob_match("**/*auth*.*", "src/oauth_client.rs"));
        assert!(!glob_match("**/*auth*.*", "src/author"));
        assert!(glob_match(
            ".github/workflows/**",
            ".github/workflows/ci.yml"
        ));
        assert!(!glob_match(
            ".github/workflows/**",
            "x/.github/workflows/ci.yml"
        ));
        assert!(glob_match(".gitlab-ci.yml", ".gitlab-ci.yml"));
        assert!(glob_match("**/Dockerfile", "Dockerfile"));
        assert!(glob_match("**/Dockerfile", "svc/Dockerfile"));
        assert!(glob_match("**/.env*", "app/.env.production"));
        assert!(glob_match("**/*.pem", "certs/Server.PEM"));
        assert!(glob_match("a?c", "abc"));
        assert!(!glob_match("*.rs", "src/a.rs"));
        assert!(glob_match("**/*secret*", "config/my_secrets.yaml"));
    }
}
