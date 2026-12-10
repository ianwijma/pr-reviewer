//! Validation of parsed review output against the PR's files and hunks (M5 spec 7, rules 1-5).

use std::collections::HashMap;

use crate::schema::{RawFinding, RawIntent, RawSide, RelatedRange, ReviewOutput};

/// Findings kept per run (rule 5).
pub const MAX_FINDINGS: usize = 50;
/// Concerns kept per run (decision 138).
pub const MAX_CONCERNS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    Added,
    Deleted,
    Modified,
}

/// Inclusive 1-based line range.
pub type Range = (i64, i64);

/// What validation needs to know about one changed file.
#[derive(Debug, Clone)]
pub struct PrFile {
    pub status: FileStatus,
    /// Line count of the head (new) version; 0 when deleted.
    pub head_lines: i64,
    /// Line count of the base (old) version; 0 when added.
    pub base_lines: i64,
    /// Hunk ranges on the RIGHT (new) side.
    pub right_hunks: Vec<Range>,
    /// Hunk ranges on the LEFT (old) side.
    pub left_hunks: Vec<Range>,
}

impl PrFile {
    fn hunks(&self, side: RawSide) -> &[Range] {
        match side {
            RawSide::Right => &self.right_hunks,
            RawSide::Left => &self.left_hunks,
        }
    }

    fn lines(&self, side: RawSide) -> i64 {
        match side {
            RawSide::Right => self.head_lines,
            RawSide::Left => self.base_lines,
        }
    }
}

/// The PR's changed files by path.
#[derive(Debug, Clone, Default)]
pub struct PrFiles {
    pub files: HashMap<String, PrFile>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Line,
    File,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ValidFinding {
    pub finding: RawFinding,
    /// `File`: lines are stored NULL (`start_line`/`end_line` below are `None`).
    pub anchor: Anchor,
    pub start_line: Option<i64>,
    pub end_line: Option<i64>,
    /// False for a kept out-of-diff finding ("not in diff"). File findings count as in diff.
    pub in_diff: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Validated {
    pub summary: String,
    /// Trimmed, non-empty, at most [`MAX_CONCERNS`].
    pub concerns: Vec<String>,
    /// Same length as `concerns`: PR files only, no repeats within a concern.
    pub concern_files: Vec<Vec<String>>,
    pub intent: Option<RawIntent>,
    pub findings: Vec<ValidFinding>,
    /// Fully outside every hunk and no related range overlapping a hunk (rule 4).
    pub dropped_unrelated: usize,
    /// Path not in the PR (rule 1).
    pub dropped_unknown_path: usize,
    /// Valid findings cut by the cap (rule 5).
    pub capped: usize,
}

fn overlaps(hunks: &[Range], start: i64, end: i64) -> bool {
    hunks.iter().any(|&(s, e)| start <= e && end >= s)
}

/// True when `start..=end` lies fully inside a single hunk.
fn inside_one_hunk(hunks: &[Range], start: i64, end: i64) -> bool {
    hunks.iter().any(|&(s, e)| start >= s && end <= e)
}

fn related_hits(file: &PrFile, related: &[RelatedRange]) -> bool {
    let side = if file.status == FileStatus::Deleted {
        RawSide::Left
    } else {
        RawSide::Right
    };
    related.iter().any(|r| {
        let (s, e) = (r.start_line.min(r.end_line), r.start_line.max(r.end_line));
        overlaps(file.hunks(side), s, e)
    })
}

/// Apply rules 1-5 to parsed output.
pub fn validate(output: ReviewOutput, files: &PrFiles) -> Validated {
    let mut v = Validated {
        summary: output.summary,
        intent: output.intent.map(|i| RawIntent {
            verdict: i.verdict,
            note: i.note.trim().to_owned(),
        }),
        ..Default::default()
    };
    // Concerns and their files stay index-aligned: an empty concern drops both.
    for (i, c) in output.concerns.iter().enumerate() {
        let c = c.trim();
        if c.is_empty() {
            continue;
        }
        if v.concerns.len() == MAX_CONCERNS {
            break;
        }
        let mut paths: Vec<String> = Vec::new();
        for p in output.concern_files.get(i).into_iter().flatten() {
            if files.files.contains_key(p) && !paths.contains(p) {
                paths.push(p.clone());
            }
        }
        v.concerns.push(c.to_owned());
        v.concern_files.push(paths);
    }
    for f in output.findings {
        // 1. path must be in the PR
        let Some(file) = files.files.get(&f.path) else {
            v.dropped_unknown_path += 1;
            continue;
        };
        // 2. lines null or outside the file on that side -> file finding
        let len = file.lines(f.side);
        let range = match (f.start_line, f.end_line) {
            (Some(s), Some(e)) if s >= 1 && e >= s && e <= len => Some((s, e)),
            _ => None,
        };
        let Some((s, e)) = range else {
            v.findings.push(ValidFinding {
                finding: f,
                anchor: Anchor::File,
                start_line: None,
                end_line: None,
                in_diff: true,
            });
            continue;
        };
        // 3. start AND end inside one same hunk on its side -> in diff
        //    (touching a hunk, or spanning two, is out of diff; decisions 117, 137)
        // 4. else: partly overlapping a hunk -> kept, not in diff (overlap counts as related);
        //    fully outside every hunk -> kept only when a related range overlaps a hunk
        let in_diff = inside_one_hunk(file.hunks(f.side), s, e);
        if !in_diff && !overlaps(file.hunks(f.side), s, e) && !related_hits(file, &f.related) {
            v.dropped_unrelated += 1;
            continue;
        }
        v.findings.push(ValidFinding {
            finding: f,
            anchor: Anchor::Line,
            start_line: Some(s),
            end_line: Some(e),
            in_diff,
        });
    }
    // 5. cap
    if v.findings.len() > MAX_FINDINGS {
        v.capped = v.findings.len() - MAX_FINDINGS;
        v.findings.truncate(MAX_FINDINGS);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{RawCategory, RawIntentVerdict, RawSeverity};

    fn finding(path: &str, side: RawSide, s: Option<i64>, e: Option<i64>) -> RawFinding {
        RawFinding {
            path: path.into(),
            side,
            start_line: s,
            end_line: e,
            severity: RawSeverity::Low,
            category: RawCategory::Docs,
            title: "t".into(),
            body: "b".into(),
            evidence: "e".into(),
            confidence: 0.5,
            related: vec![],
        }
    }

    fn out(findings: Vec<RawFinding>) -> ReviewOutput {
        ReviewOutput {
            summary: "sum".into(),
            concerns: vec!["  first ".into(), "".into(), "second".into()],
            concern_files: vec![
                vec!["a.rs".into(), "nope.rs".into(), "a.rs".into()],
                vec!["gone.rs".into()],
                vec!["gone.rs".into()],
            ],
            intent: Some(RawIntent {
                verdict: RawIntentVerdict::More,
                note: "  extra refactor ".into(),
            }),
            findings,
        }
    }

    fn files() -> PrFiles {
        let mut m = HashMap::new();
        m.insert(
            "a.rs".to_string(),
            PrFile {
                status: FileStatus::Modified,
                head_lines: 100,
                base_lines: 90,
                right_hunks: vec![(10, 20), (50, 55)],
                left_hunks: vec![(10, 15)],
            },
        );
        m.insert(
            "gone.rs".to_string(),
            PrFile {
                status: FileStatus::Deleted,
                head_lines: 0,
                base_lines: 30,
                right_hunks: vec![],
                left_hunks: vec![(1, 30)],
            },
        );
        PrFiles { files: m }
    }

    #[test]
    fn rule1_unknown_path_dropped() {
        let v = validate(
            out(vec![finding("nope.rs", RawSide::Right, Some(1), Some(1))]),
            &files(),
        );
        assert_eq!(v.dropped_unknown_path, 1);
        assert!(v.findings.is_empty());
        assert_eq!(v.summary, "sum");
        assert_eq!(v.concerns, vec!["first", "second"]);
        // aligned with the kept concerns; unknown and repeated paths dropped
        assert_eq!(
            v.concern_files,
            vec![vec!["a.rs".to_string()], vec!["gone.rs".to_string()]]
        );
        let intent = v.intent.unwrap();
        assert_eq!(intent.verdict, RawIntentVerdict::More);
        assert_eq!(intent.note, "extra refactor");
    }

    #[test]
    fn rule2_null_lines_is_file_finding() {
        let v = validate(
            out(vec![finding("a.rs", RawSide::Right, None, None)]),
            &files(),
        );
        assert_eq!(v.findings[0].anchor, Anchor::File);
        assert_eq!(v.findings[0].start_line, None);
        assert!(v.findings[0].in_diff);
        // one null only
        let v = validate(
            out(vec![finding("a.rs", RawSide::Right, Some(12), None)]),
            &files(),
        );
        assert_eq!(v.findings[0].anchor, Anchor::File);
    }

    #[test]
    fn rule2_past_eof_is_file_finding() {
        let v = validate(
            out(vec![finding("a.rs", RawSide::Right, Some(95), Some(101))]),
            &files(),
        );
        assert_eq!(v.findings[0].anchor, Anchor::File);
        // LEFT side length is the base length (90)
        let v = validate(
            out(vec![finding("a.rs", RawSide::Left, Some(10), Some(91))]),
            &files(),
        );
        assert_eq!(v.findings[0].anchor, Anchor::File);
        // RIGHT side of a deleted file has no lines
        let v = validate(
            out(vec![finding("gone.rs", RawSide::Right, Some(1), Some(1))]),
            &files(),
        );
        assert_eq!(v.findings[0].anchor, Anchor::File);
        // start < 1 and end < start
        let v = validate(
            out(vec![finding("a.rs", RawSide::Right, Some(0), Some(5))]),
            &files(),
        );
        assert_eq!(v.findings[0].anchor, Anchor::File);
        let v = validate(
            out(vec![finding("a.rs", RawSide::Right, Some(9), Some(5))]),
            &files(),
        );
        assert_eq!(v.findings[0].anchor, Anchor::File);
    }

    #[test]
    fn rule3_fully_inside_one_hunk_is_in_diff() {
        let v = validate(
            out(vec![finding("a.rs", RawSide::Right, Some(10), Some(20))]),
            &files(),
        );
        assert_eq!(v.findings[0].anchor, Anchor::Line);
        assert!(v.findings[0].in_diff);
        assert_eq!(v.findings[0].start_line, Some(10));
        // partly overlapping a hunk, no related range: kept, not in diff (overlap counts as related)
        for (s, e) in [(5, 10), (18, 25)] {
            let v = validate(
                out(vec![finding("a.rs", RawSide::Right, Some(s), Some(e))]),
                &files(),
            );
            assert_eq!(v.findings.len(), 1);
            assert!(!v.findings[0].in_diff);
            assert_eq!(v.findings[0].anchor, Anchor::Line);
            assert_eq!(v.dropped_unrelated, 0);
        }
        // partly overlapping with a related hunk: kept, but not in diff
        let mut f = finding("a.rs", RawSide::Right, Some(5), Some(10));
        f.related = vec![RelatedRange {
            start_line: 12,
            end_line: 13,
        }];
        let v = validate(out(vec![f]), &files());
        assert_eq!(v.findings.len(), 1);
        assert!(!v.findings[0].in_diff);
        // spanning two hunks (10-20 and 50-55): not inside one hunk, overlaps, kept not in diff
        let v = validate(
            out(vec![finding("a.rs", RawSide::Right, Some(15), Some(52))]),
            &files(),
        );
        assert_eq!(v.findings.len(), 1);
        assert!(!v.findings[0].in_diff);
        assert_eq!(v.dropped_unrelated, 0);
        // LEFT uses left hunks
        let v = validate(
            out(vec![finding("a.rs", RawSide::Left, Some(12), Some(12))]),
            &files(),
        );
        assert!(v.findings[0].in_diff);
        let v = validate(
            out(vec![finding("a.rs", RawSide::Left, Some(50), Some(51))]),
            &files(),
        );
        assert!(v.findings.is_empty());
        assert_eq!(v.dropped_unrelated, 1);
    }

    #[test]
    fn rule4_out_of_diff_kept_with_related_hunk() {
        let mut f = finding("a.rs", RawSide::Right, Some(70), Some(72));
        f.related = vec![
            RelatedRange {
                start_line: 1,
                end_line: 3,
            },
            RelatedRange {
                start_line: 55,
                end_line: 60,
            },
        ];
        let v = validate(out(vec![f]), &files());
        assert_eq!(v.findings.len(), 1);
        assert_eq!(v.findings[0].anchor, Anchor::Line);
        assert!(!v.findings[0].in_diff);
        assert_eq!(v.dropped_unrelated, 0);
    }

    #[test]
    fn rule4_out_of_diff_dropped_without_related() {
        let mut f = finding("a.rs", RawSide::Right, Some(70), Some(72));
        let v = validate(out(vec![f.clone()]), &files());
        assert!(v.findings.is_empty());
        assert_eq!(v.dropped_unrelated, 1);
        // related that misses every hunk
        f.related = vec![RelatedRange {
            start_line: 21,
            end_line: 49,
        }];
        let v = validate(out(vec![f]), &files());
        assert_eq!(v.dropped_unrelated, 1);
    }

    #[test]
    fn rule4_deleted_file_uses_left_hunks() {
        // out of diff is impossible on LEFT of a fully changed file; use related on RIGHT (ignored)
        let mut f = finding("a.rs", RawSide::Left, Some(40), Some(41));
        f.related = vec![RelatedRange {
            start_line: 11,
            end_line: 12,
        }];
        let v = validate(out(vec![f]), &files());
        assert_eq!(v.findings.len(), 1);
        assert!(!v.findings[0].in_diff);

        let mut files = files();
        files.files.get_mut("gone.rs").unwrap().left_hunks = vec![(1, 5)];
        let mut f = finding("gone.rs", RawSide::Left, Some(20), Some(21));
        f.related = vec![RelatedRange {
            start_line: 2,
            end_line: 3,
        }];
        let v = validate(out(vec![f.clone()]), &files);
        assert_eq!(v.findings.len(), 1);
        assert!(!v.findings[0].in_diff);
        f.related = vec![RelatedRange {
            start_line: 10,
            end_line: 12,
        }];
        let v = validate(out(vec![f]), &files);
        assert_eq!(v.dropped_unrelated, 1);
    }

    #[test]
    fn rule5_cap_50() {
        let list: Vec<RawFinding> = (0..53)
            .map(|_| finding("a.rs", RawSide::Right, Some(10), Some(11)))
            .chain([finding("x.rs", RawSide::Right, Some(1), Some(1))])
            .collect();
        let v = validate(out(list), &files());
        assert_eq!(v.findings.len(), 50);
        assert_eq!(v.capped, 3);
        assert_eq!(v.dropped_unknown_path, 1);
    }
}
