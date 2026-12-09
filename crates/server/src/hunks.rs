//! Unified-diff hunks, for moving stale drafts to a new head (decision 92): where does a
//! line of the old head sit at the new head, and can GitHub put a comment on it there.

use prr_core::model::DiffSide;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Context,
    Removed,
    Added,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hunk {
    old_start: u32,
    old_len: u32,
    new_start: u32,
    new_len: u32,
    lines: Vec<Kind>,
}

/// `12` or `12,3` -> (start, len); a missing length is 1.
fn range(s: &str) -> Option<(u32, u32)> {
    match s.split_once(',') {
        Some((a, b)) => Some((a.parse().ok()?, b.parse().ok()?)),
        None => Some((s.parse().ok()?, 1)),
    }
}

/// The hunks of a GitHub file patch (no file header lines). Malformed headers end the parse.
pub(crate) fn parse(patch: &str) -> Vec<Hunk> {
    let mut out: Vec<Hunk> = Vec::new();
    for line in patch.lines() {
        if let Some(rest) = line.strip_prefix("@@ -") {
            let header = rest.split(" @@").next().unwrap_or(rest);
            let parsed = header
                .split_once(" +")
                .and_then(|(o, n)| Some((range(o)?, range(n)?)));
            let Some(((old_start, old_len), (new_start, new_len))) = parsed else {
                break;
            };
            out.push(Hunk {
                old_start,
                old_len,
                new_start,
                new_len,
                lines: Vec::new(),
            });
            continue;
        }
        let Some(h) = out.last_mut() else { continue };
        match line.as_bytes().first() {
            Some(b'-') => h.lines.push(Kind::Removed),
            Some(b'+') => h.lines.push(Kind::Added),
            Some(b' ') | None => h.lines.push(Kind::Context),
            // "\ No newline at end of file"
            _ => {}
        }
    }
    out
}

/// Where line `n` of the old file sits in the new file, or none when the line was removed
/// or rewritten (it is inside a hunk as a removed line).
pub(crate) fn map_old_line(hunks: &[Hunk], n: u32) -> Option<u32> {
    let mut delta: i64 = 0;
    for h in hunks {
        let before = if h.old_len == 0 {
            n <= h.old_start
        } else {
            n < h.old_start
        };
        if before {
            break;
        }
        if n < h.old_start + h.old_len {
            let (mut old, mut new) = (h.old_start, h.new_start);
            for k in &h.lines {
                match k {
                    Kind::Context => {
                        if old == n {
                            return Some(new);
                        }
                        old += 1;
                        new += 1;
                    }
                    Kind::Removed => {
                        if old == n {
                            return None;
                        }
                        old += 1;
                    }
                    Kind::Added => new += 1,
                }
            }
            return None;
        }
        delta += i64::from(h.new_len) - i64::from(h.old_len);
    }
    u32::try_from(i64::from(n) + delta).ok().filter(|v| *v > 0)
}

/// Index of the hunk that shows line `n` on `side`.
pub(crate) fn hunk_of(hunks: &[Hunk], side: DiffSide, n: u32) -> Option<usize> {
    hunks.iter().position(|h| {
        let (start, len) = match side {
            DiffSide::Left => (h.old_start, h.old_len),
            DiffSide::Right => (h.new_start, h.new_len),
        };
        n >= start && n < start + len
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "@@ -234,7 +243,13 @@ async fn run_cycle(\n };\n \n ctx.emit();\n-    let result = a;\n+    let result = b;\n+    if x {\n+        return;\n+    }\n     match result {\n         Ok(()) => {\n@@ -331,6 +347,9 @@ fn fetch(\n a\n b\n c\n+d\n+e\n+f\n g\n h\n i\n";

    #[test]
    fn parses_headers_with_and_without_counts() {
        let h = parse("@@ -1 +1,2 @@\n-a\n+b\n+c");
        assert_eq!(
            (h[0].old_start, h[0].old_len, h[0].new_start, h[0].new_len),
            (1, 1, 1, 2)
        );
        assert_eq!(h[0].lines, [Kind::Removed, Kind::Added, Kind::Added]);
    }

    #[test]
    fn lines_before_between_and_after_hunks_shift_by_the_earlier_hunks() {
        let h = parse(PATCH);
        assert_eq!(map_old_line(&h, 10), Some(10));
        // context line of the first hunk
        assert_eq!(map_old_line(&h, 234), Some(243));
        // removed line
        assert_eq!(map_old_line(&h, 237), None);
        // between the hunks: +6 from the first
        assert_eq!(map_old_line(&h, 300), Some(306));
        assert_eq!(map_old_line(&h, 333), Some(349));
        // after both: +9
        assert_eq!(map_old_line(&h, 400), Some(409));
    }

    #[test]
    fn lines_are_found_in_the_side_they_belong_to() {
        let h = parse(PATCH);
        assert_eq!(hunk_of(&h, DiffSide::Right, 243), Some(0));
        assert_eq!(hunk_of(&h, DiffSide::Right, 255), Some(0));
        assert_eq!(hunk_of(&h, DiffSide::Right, 256), None);
        assert_eq!(hunk_of(&h, DiffSide::Left, 234), Some(0));
        assert_eq!(hunk_of(&h, DiffSide::Left, 241), None);
        assert_eq!(hunk_of(&h, DiffSide::Right, 349), Some(1));
    }

    #[test]
    fn an_insert_only_hunk_shifts_what_follows_it() {
        let h = parse("@@ -5,0 +6,2 @@\n+x\n+y");
        assert_eq!(map_old_line(&h, 5), Some(5));
        assert_eq!(map_old_line(&h, 6), Some(8));
    }
}
