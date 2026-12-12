//! Equivalence of a cluster member to its representative (M7 spec 6.1). Pure: the server
//! fetches the patches, this module normalizes and compares them. Lockfiles get the same
//! exact compare as every other file (decision 180).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// More files than this make a diff "too large to compare".
pub const MAX_FILES: usize = 300;
/// More changed (`+` and `-`) lines than this make a diff "too large to compare".
pub const MAX_CHANGED_LINES: usize = 20_000;
/// Longest reason text, in characters.
pub const MAX_REASON_CHARS: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Equivalence {
    Same,
    Deviates,
}

/// One changed file of a PR as the forge returns it: path and unified patch text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePatch {
    pub path: String,
    pub patch: String,
    /// The forge gave no patch text for a changed file (binary, too large): `patch` is empty and
    /// the file is compared by `sha`.
    pub no_patch: bool,
    /// Binary file (only meaningful with `no_patch`).
    pub binary: bool,
    /// Blob sha of the head version.
    pub sha: Option<String>,
}

impl FilePatch {
    /// A file with a patch text.
    pub fn text(path: impl Into<String>, patch: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            patch: patch.into(),
            no_patch: false,
            binary: false,
            sha: None,
        }
    }
}

/// Verdict of one comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EquivalenceResult {
    pub equivalence: Equivalence,
    /// One line, set when the member deviates.
    pub reason: Option<String>,
}

impl EquivalenceResult {
    fn same() -> Self {
        Self {
            equivalence: Equivalence::Same,
            reason: None,
        }
    }

    fn deviates(reason: impl AsRef<str>) -> Self {
        Self {
            equivalence: Equivalence::Deviates,
            reason: Some(clip(reason.as_ref())),
        }
    }
}

/// Normalized changed lines of one file: normalized line to (count, first original line).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NormalizedFile {
    pub added: BTreeMap<String, (u32, String)>,
    pub removed: BTreeMap<String, (u32, String)>,
}

/// Normalized diff: path to its changed lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NormalizedDiff {
    pub files: BTreeMap<String, NormalizedFile>,
}

fn clip(s: &str) -> String {
    if s.chars().count() <= MAX_REASON_CHARS {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(MAX_REASON_CHARS - 1).collect();
    out.push('…');
    out
}

// ---- token scanners (shared with cluster.rs) ----

/// Length of a version at `i`: `\d+(\.\d+)+[\w.-]*`. The caller checks the left boundary.
pub(crate) fn scan_version(c: &[char], i: usize) -> Option<usize> {
    let mut j = i;
    while j < c.len() && c[j].is_ascii_digit() {
        j += 1;
    }
    if j == i {
        return None;
    }
    let mut groups = 0;
    while j + 1 < c.len() && c[j] == '.' && c[j + 1].is_ascii_digit() {
        j += 1;
        while j < c.len() && c[j].is_ascii_digit() {
            j += 1;
        }
        groups += 1;
    }
    if groups == 0 {
        return None;
    }
    while j < c.len() && (c[j].is_alphanumeric() || matches!(c[j], '_' | '.' | '-')) {
        j += 1;
    }
    Some(j - i)
}

/// Length of a hex run of 7 or more at `i`, standing alone (no alphanumeric neighbours).
pub(crate) fn scan_hex(c: &[char], i: usize) -> Option<usize> {
    if i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_') {
        return None;
    }
    let mut j = i;
    while j < c.len() && c[j].is_ascii_hexdigit() {
        j += 1;
    }
    if j - i < 7 || (j < c.len() && (c[j].is_alphanumeric() || c[j] == '_')) {
        return None;
    }
    Some(j - i)
}

/// `sha\d+-[A-Za-z0-9+/=]+` (npm integrity hashes).
fn scan_hash(c: &[char], i: usize) -> Option<usize> {
    if i > 0 && c[i - 1].is_alphanumeric() {
        return None;
    }
    let tail = c.get(i..i + 3)?;
    if tail != ['s', 'h', 'a'] {
        return None;
    }
    let mut j = i + 3;
    let digits = j;
    while j < c.len() && c[j].is_ascii_digit() {
        j += 1;
    }
    if j == digits || c.get(j) != Some(&'-') {
        return None;
    }
    j += 1;
    let body = j;
    while j < c.len() && (c[j].is_ascii_alphanumeric() || matches!(c[j], '+' | '/' | '=')) {
        j += 1;
    }
    (j > body).then_some(j - i)
}

/// A `http(s)://` URL up to whitespace or a closing quote or bracket.
fn scan_url(c: &[char], i: usize) -> Option<usize> {
    let rest: String = c[i..c.len().min(i + 8)].iter().collect();
    if !(rest.starts_with("http://") || rest.starts_with("https://")) {
        return None;
    }
    let mut j = i;
    while j < c.len()
        && !c[j].is_whitespace()
        && !matches!(c[j], '"' | '\'' | ')' | ',' | '<' | '>')
    {
        j += 1;
    }
    Some(j - i)
}

fn has_version(c: &[char]) -> bool {
    (0..c.len()).any(|i| {
        c[i].is_ascii_digit()
            && (i == 0 || !c[i - 1].is_alphanumeric())
            && scan_version(c, i).is_some()
    })
}

/// Replace versions, hex runs, integrity hashes and versioned URLs with placeholders.
pub fn normalize_line(line: &str) -> String {
    let c: Vec<char> = line.trim().chars().collect();
    let mut out = String::with_capacity(c.len());
    let mut i = 0;
    while i < c.len() {
        if let Some(n) = scan_hash(&c, i) {
            out.push_str("<hash>");
            i += n;
        } else if let Some(n) = scan_url(&c, i) {
            if has_version(&c[i..i + n]) {
                out.push_str("<url>");
            } else {
                out.extend(&c[i..i + n]);
            }
            i += n;
        } else if let Some(n) = scan_hex(&c, i) {
            out.push_str("<sha>");
            i += n;
        } else if let Some(n) = (c[i].is_ascii_digit() && (i == 0 || !c[i - 1].is_alphanumeric()))
            .then(|| scan_version(&c, i))
            .flatten()
        {
            out.push_str("<ver>");
            i += n;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

/// Changed lines of one patch, normalized. Lines before the first `@@` are file headers.
pub fn normalize_patch(patch: &str) -> NormalizedFile {
    let has_hunk = patch.lines().any(|l| l.starts_with("@@"));
    let mut file = NormalizedFile::default();
    let mut in_hunk = !has_hunk;
    for line in patch.lines() {
        if line.starts_with("@@") {
            in_hunk = true;
            continue;
        }
        if !in_hunk {
            continue;
        }
        let (map, text) = if let Some(t) = line.strip_prefix('+') {
            (&mut file.added, t)
        } else if let Some(t) = line.strip_prefix('-') {
            (&mut file.removed, t)
        } else {
            continue;
        };
        let norm = normalize_line(text);
        map.entry(norm)
            .and_modify(|e| e.0 += 1)
            .or_insert((1, text.trim().to_owned()));
    }
    file
}

pub fn normalize_diff(files: &[FilePatch]) -> NormalizedDiff {
    NormalizedDiff {
        files: files
            .iter()
            .map(|f| (f.path.clone(), normalize_patch(&f.patch)))
            .collect(),
    }
}

/// More than [`MAX_FILES`] files or [`MAX_CHANGED_LINES`] changed lines.
pub fn too_large(files: &[FilePatch]) -> bool {
    if files.len() > MAX_FILES {
        return true;
    }
    let changed: usize = files
        .iter()
        .map(|f| {
            f.patch
                .lines()
                .filter(|l| l.starts_with('+') || l.starts_with('-'))
                .count()
        })
        .sum();
    changed > MAX_CHANGED_LINES
}

/// Reason of a failed fetch.
pub fn load_error(error: &str) -> EquivalenceResult {
    EquivalenceResult::deviates(format!("could not load diff: {error}"))
}

fn first_line_diff(
    path: &str,
    rep: &BTreeMap<String, (u32, String)>,
    member: &BTreeMap<String, (u32, String)>,
) -> Option<String> {
    for (k, (n, orig)) in member {
        if rep.get(k).map_or(0, |e| e.0) < *n {
            return Some(format!("extra line in {path}: {orig}"));
        }
    }
    for (k, (n, orig)) in rep {
        if member.get(k).map_or(0, |e| e.0) < *n {
            return Some(format!("line missing in {path}: {orig}"));
        }
    }
    None
}

/// Same = same file keys and, per file, the same multiset of normalized `+` lines and of `-` lines.
pub fn compare(rep: &NormalizedDiff, member: &NormalizedDiff) -> EquivalenceResult {
    let mut paths: Vec<&String> = rep.files.keys().chain(member.files.keys()).collect();
    paths.sort();
    paths.dedup();
    for path in paths {
        match (rep.files.get(path), member.files.get(path)) {
            (None, Some(_)) => {
                return EquivalenceResult::deviates(format!("adds {path} (not in representative)"));
            }
            (Some(_), None) => return EquivalenceResult::deviates(format!("misses {path}")),
            (Some(r), Some(m)) => {
                if let Some(why) = first_line_diff(path, &r.added, &m.added)
                    .or_else(|| first_line_diff(path, &r.removed, &m.removed))
                {
                    return EquivalenceResult::deviates(why);
                }
            }
            (None, None) => {}
        }
    }
    EquivalenceResult::same()
}

/// Files without patch text are compared by blob sha: equal sha is the same file; a different or
/// missing sha cannot be vouched for, so it deviates (decision 180).
fn compare_unpatched(rep: &[FilePatch], member: &[FilePatch]) -> Option<EquivalenceResult> {
    let mut paths: Vec<&str> = rep
        .iter()
        .chain(member)
        .filter(|f| f.no_patch)
        .map(|f| f.path.as_str())
        .collect();
    paths.sort_unstable();
    paths.dedup();
    for path in paths {
        let r = rep.iter().find(|f| f.path == path);
        let m = member.iter().find(|f| f.path == path);
        let (Some(r), Some(m)) = (r, m) else {
            continue; // one side misses the file: `compare` reports it
        };
        match (&r.sha, &m.sha) {
            (Some(a), Some(b)) if a == b => {}
            (Some(_), Some(_)) if r.binary || m.binary => {
                return Some(EquivalenceResult::deviates(format!(
                    "binary file differs: {path}"
                )));
            }
            _ => {
                return Some(EquivalenceResult::deviates(format!(
                    "too large to compare: {path}"
                )));
            }
        }
    }
    None
}

/// Cap check, normalize and compare two sets of file patches.
pub fn compare_patches(rep: &[FilePatch], member: &[FilePatch]) -> EquivalenceResult {
    if too_large(rep) || too_large(member) {
        return EquivalenceResult::deviates("too large to compare");
    }
    let base = compare(&normalize_diff(rep), &normalize_diff(member));
    if base.equivalence == Equivalence::Deviates {
        return base;
    }
    compare_unpatched(rep, member).unwrap_or(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fp(path: &str, patch: &str) -> FilePatch {
        FilePatch::text(path, patch)
    }

    fn nopatch(path: &str, sha: Option<&str>, binary: bool) -> FilePatch {
        FilePatch {
            path: path.into(),
            patch: String::new(),
            no_patch: true,
            binary,
            sha: sha.map(Into::into),
        }
    }

    #[test]
    fn files_without_a_patch_compare_by_sha() {
        let a = [nopatch("package-lock.json", Some("aaa"), false)];
        let same = [nopatch("package-lock.json", Some("aaa"), false)];
        let other = [nopatch("package-lock.json", Some("bbb"), false)];
        let none = [nopatch("package-lock.json", None, false)];
        assert_eq!(compare_patches(&a, &same).equivalence, Equivalence::Same);
        let r = compare_patches(&a, &other);
        assert_eq!(r.equivalence, Equivalence::Deviates);
        assert_eq!(
            r.reason.as_deref(),
            Some("too large to compare: package-lock.json")
        );
        let r = compare_patches(&a, &none);
        assert_eq!(
            r.reason.as_deref(),
            Some("too large to compare: package-lock.json")
        );
        let img_a = [nopatch("logo.png", Some("1"), true)];
        let img_b = [nopatch("logo.png", Some("2"), true)];
        let r = compare_patches(&img_a, &img_b);
        assert_eq!(r.reason.as_deref(), Some("binary file differs: logo.png"));
    }

    #[test]
    fn normalizes_versions_hex_hashes_urls() {
        assert_eq!(
            normalize_line("  \"lodash\": \"^4.17.20\","),
            "\"lodash\": \"^<ver>\","
        );
        assert_eq!(normalize_line("rev: 0123abcd"), "rev: <sha>");
        assert_eq!(
            normalize_line("\"integrity\": \"sha512-Ab+/9==\""),
            "\"integrity\": \"<hash>\""
        );
        assert_eq!(
            normalize_line("\"resolved\": \"https://r.io/lodash/-/lodash-4.17.21.tgz\""),
            "\"resolved\": \"<url>\""
        );
        // A URL without a version stays as it is.
        assert_eq!(
            normalize_line("see https://example.com/docs"),
            "see https://example.com/docs"
        );
        // Short hex and plain numbers are kept.
        assert_eq!(normalize_line("abc123 42"), "abc123 42");
    }

    #[test]
    fn same_after_version_bump_in_other_package() {
        let a = [fp(
            "package.json",
            "@@ -1 +1 @@\n-\"a\": \"1.2.3\"\n+\"a\": \"1.2.4\"",
        )];
        let b = [fp(
            "package.json",
            "@@ -1 +1 @@\n-\"a\": \"2.0.0\"\n+\"a\": \"2.0.1\"",
        )];
        assert_eq!(compare_patches(&a, &b).equivalence, Equivalence::Same);
    }

    #[test]
    fn headers_before_first_hunk_are_ignored() {
        let a = [fp("x", "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b")];
        let b = [fp("x", "@@ -1 +1 @@\n-a\n+b")];
        assert_eq!(compare_patches(&a, &b).equivalence, Equivalence::Same);
    }

    #[test]
    fn reasons_for_each_difference() {
        let rep = [fp("a.txt", "@@\n-x\n+y"), fp("b.txt", "@@\n+z")];
        let r = compare_patches(&rep, &[fp("a.txt", "@@\n-x\n+y")]);
        assert_eq!(r.reason.as_deref(), Some("misses b.txt"));
        let r = compare_patches(
            &rep[..1],
            &[fp("a.txt", "@@\n-x\n+y"), fp("c.txt", "@@\n+q")],
        );
        assert_eq!(
            r.reason.as_deref(),
            Some("adds c.txt (not in representative)")
        );
        let r = compare_patches(&rep[..1], &[fp("a.txt", "@@\n-x\n+y\n+extra")]);
        assert_eq!(r.reason.as_deref(), Some("extra line in a.txt: extra"));
        let r = compare_patches(&rep[..1], &[fp("a.txt", "@@\n+y")]);
        assert_eq!(r.reason.as_deref(), Some("line missing in a.txt: x"));
        assert_eq!(r.equivalence, Equivalence::Deviates);
    }

    #[test]
    fn duplicate_lines_are_compared_as_multiset() {
        let a = [fp("f", "@@\n+same\n+same")];
        let b = [fp("f", "@@\n+same")];
        assert_eq!(compare_patches(&a, &b).equivalence, Equivalence::Deviates);
        assert_eq!(compare_patches(&a, &a).equivalence, Equivalence::Same);
    }

    #[test]
    fn lockfile_compares_exact_normalized_lines() {
        let rep = [fp(
            "package-lock.json",
            "@@\n-\"version\": \"1.0.0\"\n+\"version\": \"1.0.1\"\n+\"integrity\": \"sha512-AAA=\"",
        )];
        let same = [fp(
            "package-lock.json",
            "@@\n-\"version\": \"2.0.0\"\n+\"version\": \"2.0.9\"\n+\"integrity\": \"sha512-BBB=\"",
        )];
        let other = [fp(
            "package-lock.json",
            "@@\n-\"version\": \"1.0.0\"\n+\"version\": \"1.0.1\"\n+\"integrity\": \"sha512-AAA=\"\n+\"dev\": true",
        )];
        assert_eq!(compare_patches(&rep, &same).equivalence, Equivalence::Same);
        let r = compare_patches(&rep, &other);
        assert_eq!(
            r.reason.as_deref(),
            Some("extra line in package-lock.json: \"dev\": true")
        );
    }

    #[test]
    fn size_cap_and_load_error() {
        let many: Vec<FilePatch> = (0..=MAX_FILES)
            .map(|i| fp(&format!("f{i}"), "@@\n+a"))
            .collect();
        let r = compare_patches(&many, &many);
        assert_eq!(r.reason.as_deref(), Some("too large to compare"));
        let big = fp(
            "big",
            &format!("@@\n{}", "+a\n".repeat(MAX_CHANGED_LINES + 1)),
        );
        assert!(too_large(&[big]));
        assert!(!too_large(&[fp("ok", "@@\n+a")]));
        let e = load_error("boom");
        assert_eq!(e.reason.as_deref(), Some("could not load diff: boom"));
    }

    #[test]
    fn reason_is_clipped_to_100_chars() {
        let long = "x".repeat(300);
        let r = compare_patches(
            &[fp("f", "@@\n+a")],
            &[fp("f", &format!("@@\n+a\n+{long}"))],
        );
        let reason = r.reason.unwrap();
        assert_eq!(reason.chars().count(), MAX_REASON_CHARS);
        assert!(reason.starts_with("extra line in f: xxx"));
    }
}
