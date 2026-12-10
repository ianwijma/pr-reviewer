//! Obvious-secret scanner (decision 127, spec section 6).
//!
//! One scanner for two callers: the context builder masks every hit before the
//! AI sees it, and `GET /api/prs/{key}/secrets` lists hits in the added lines
//! of a diff. A secret value is never returned, logged or stored: a hit has a
//! kind and a line, nothing else.
//!
//! Patterns: AWS access key id (`AKIA`/`ASIA` + 16), AWS secret next to
//! `aws_secret_access_key`, GitHub tokens, Slack tokens and webhook URLs, PEM
//! private key blocks. Masking keeps the line count of the text.

use serde::Serialize;

pub const AWS_ACCESS_KEY_ID: &str = "aws-access-key-id";
pub const AWS_SECRET_ACCESS_KEY: &str = "aws-secret-access-key";
pub const GITHUB_TOKEN: &str = "github-token";
pub const SLACK_TOKEN: &str = "slack-token";
pub const SLACK_WEBHOOK: &str = "slack-webhook";
pub const PRIVATE_KEY: &str = "private-key";

/// One match: what kind and on which line (1-based). Never the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Hit {
    pub kind: &'static str,
    pub line: u32,
}

/// One hit of a PR diff's added lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export, rename = "SecretHit")]
pub struct AddedHit {
    pub path: String,
    /// Line number in the new file.
    pub line: u32,
    pub kind: &'static str,
}

/// What a masked secret is replaced with.
pub fn marker(kind: &str) -> String {
    format!("[masked by prr: {kind}]")
}

/// A byte range of one line to replace.
#[derive(Debug, Clone, Copy)]
struct Span {
    start: usize,
    end: usize,
    kind: &'static str,
    /// Counts as a hit (the first line of a key block, not its body).
    report: bool,
    /// The span covers the line up to its end and may start after a diff prefix.
    whole: bool,
}

/// Line scanner with the one bit of state a multi-line key block needs.
#[derive(Default)]
struct Scanner {
    in_key: bool,
}

impl Scanner {
    fn line(&mut self, line: &str) -> Vec<Span> {
        if self.in_key {
            if let Some(i) = line.find("-----END ")
                && line[i..].contains("PRIVATE KEY-----")
            {
                self.in_key = false;
            }
            return vec![Span {
                start: 0,
                end: line.len(),
                kind: PRIVATE_KEY,
                report: false,
                whole: true,
            }];
        }
        if let Some(i) = line.find("-----BEGIN ")
            && line[i..].contains("PRIVATE KEY-----")
        {
            let rest = &line[i..];
            let closed = rest
                .find("-----END ")
                .is_some_and(|j| rest[j..].contains("PRIVATE KEY-----"));
            self.in_key = !closed;
            return vec![Span {
                start: i,
                end: line.len(),
                kind: PRIVATE_KEY,
                report: true,
                whole: false,
            }];
        }
        token_spans(line)
    }
}

fn run_len(b: &[u8], from: usize, pred: impl Fn(u8) -> bool) -> usize {
    b[from.min(b.len())..]
        .iter()
        .take_while(|c| pred(**c))
        .count()
}

fn before_ok(b: &[u8], i: usize) -> bool {
    i == 0 || !b[i - 1].is_ascii_alphanumeric()
}

fn token_spans(line: &str) -> Vec<Span> {
    let b = line.as_bytes();
    let mut out: Vec<Span> = Vec::new();
    let mut add = |start: usize, end: usize, kind: &'static str| {
        out.push(Span {
            start,
            end,
            kind,
            report: true,
            whole: false,
        });
    };

    for prefix in ["AKIA", "ASIA"] {
        for (i, _) in line.match_indices(prefix) {
            let end = i + 20;
            let body_ok = end <= b.len()
                && b[i + 4..end]
                    .iter()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
            if body_ok && before_ok(b, i) && (end == b.len() || !b[end].is_ascii_alphanumeric()) {
                add(i, end, AWS_ACCESS_KEY_ID);
            }
        }
    }

    let lower = line.to_ascii_lowercase();
    for (i, _) in lower.match_indices("aws_secret_access_key") {
        let after = i + "aws_secret_access_key".len();
        let skip = run_len(b, after, |c| {
            matches!(c, b' ' | b'\t' | b'"' | b'\'' | b':' | b'=' | b'>' | b',')
        });
        let start = after + skip;
        let n = run_len(b, start, |c| {
            c.is_ascii_alphanumeric() || matches!(c, b'/' | b'+' | b'=')
        });
        if n >= 40 {
            add(start, start + n, AWS_SECRET_ACCESS_KEY);
        }
    }

    for prefix in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"] {
        for (i, _) in line.match_indices(prefix) {
            let n = run_len(b, i + 4, |c| c.is_ascii_alphanumeric());
            if n >= 36 && before_ok(b, i) {
                add(i, i + 4 + n, GITHUB_TOKEN);
            }
        }
    }
    for (i, _) in line.match_indices("github_pat_") {
        let n = run_len(b, i + 11, |c| c.is_ascii_alphanumeric() || c == b'_');
        if n >= 22 && before_ok(b, i) {
            add(i, i + 11 + n, GITHUB_TOKEN);
        }
    }

    for (i, _) in line.match_indices("xox") {
        let ok = b.get(i + 3).is_some_and(|c| b"abpors".contains(c)) && b.get(i + 4) == Some(&b'-');
        if ok && before_ok(b, i) {
            let n = run_len(b, i + 5, |c| c.is_ascii_alphanumeric() || c == b'-');
            if n >= 10 {
                add(i, i + 5 + n, SLACK_TOKEN);
            }
        }
    }
    const HOOK: &str = "https://hooks.slack.com/services/";
    for (i, _) in line.match_indices(HOOK) {
        let n = run_len(b, i + HOOK.len(), |c| {
            c.is_ascii_alphanumeric() || matches!(c, b'/' | b'_' | b'-')
        });
        if n >= 8 {
            add(i, i + HOOK.len() + n, SLACK_WEBHOOK);
        }
    }

    // Keep the first of overlapping spans.
    out.sort_by_key(|s| s.start);
    let mut kept: Vec<Span> = Vec::new();
    for s in out {
        if kept.last().is_none_or(|l| s.start >= l.end) {
            kept.push(s);
        }
    }
    kept
}

fn mask_impl(text: &str, diff: bool) -> (String, Vec<Hit>) {
    let mut out = String::with_capacity(text.len());
    let mut hits = Vec::new();
    let mut scanner = Scanner::default();
    for (n, raw) in text.split_inclusive('\n').enumerate() {
        let line_no = (n + 1) as u32;
        let body = raw.trim_end_matches('\n');
        let (body, eol) = match body.strip_suffix('\r') {
            Some(b) => (b, &raw[b.len()..]),
            None => (body, &raw[body.len()..]),
        };
        let spans = scanner.line(body);
        let mut cursor = 0;
        for s in spans {
            // A whole-line span in a diff keeps the one-character prefix.
            let start = if s.whole && diff && !body.is_empty() {
                1
            } else {
                s.start
            };
            if start < cursor {
                continue;
            }
            out.push_str(&body[cursor..start]);
            out.push_str(&marker(s.kind));
            cursor = s.end;
            if s.report {
                hits.push(Hit {
                    kind: s.kind,
                    line: line_no,
                });
            }
        }
        out.push_str(&body[cursor..]);
        out.push_str(eol);
    }
    (out, hits)
}

/// Replaces every hit of plain text with `[masked by prr: <kind>]`. The line
/// count stays the same.
pub fn mask(text: &str) -> (String, Vec<Hit>) {
    mask_impl(text, false)
}

/// Same as [`mask`] for unified-diff text: the `+`/`-`/space prefix of a key
/// block's body lines is kept, so hunks still add up.
pub fn mask_diff(text: &str) -> (String, Vec<Hit>) {
    mask_impl(text, true)
}

/// `12` or `12,3` -> start line.
fn new_start(header: &str) -> Option<u32> {
    let rest = header.strip_prefix("@@ -")?;
    let (_, new) = rest.split_once(" +")?;
    let new = new.split(' ').next()?;
    new.split(',').next()?.parse().ok()
}

/// Hits in the added lines of a unified diff (several files, `diff --git`
/// headers). Line numbers are lines of the new file.
pub fn scan_added_lines(diff: &str) -> Vec<AddedHit> {
    let mut out = Vec::new();
    let mut path = String::new();
    let mut in_hunk = false;
    let mut new_line = 0u32;
    let mut scanner = Scanner::default();
    for line in diff.lines() {
        if !in_hunk || line.starts_with("diff --git ") {
            if let Some(p) = line.strip_prefix("+++ ") {
                path = p.strip_prefix("b/").unwrap_or(p).to_owned();
                continue;
            }
            if line.starts_with("diff --git ") {
                in_hunk = false;
                scanner = Scanner::default();
                continue;
            }
        }
        if line.starts_with("@@ ") {
            if let Some(s) = new_start(line) {
                new_line = s;
                in_hunk = true;
                scanner = Scanner::default();
            }
            continue;
        }
        if !in_hunk {
            continue;
        }
        match line.as_bytes().first() {
            Some(b'+') => {
                for s in scanner.line(&line[1..]) {
                    if s.report {
                        out.push(AddedHit {
                            path: path.clone(),
                            line: new_line,
                            kind: s.kind,
                        });
                    }
                }
                new_line += 1;
            }
            Some(b'-') | Some(b'\\') => {}
            _ => new_line += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Obvious fakes, built at runtime so secret scanners in CI do not trip.
    fn aws_id() -> String {
        ["AK", "IA", "ABCDEFGHIJKLMNOP"].concat()
    }
    fn gh(prefix: &str) -> String {
        [prefix, "_", &"a1B2".repeat(9)].concat()
    }
    fn slack() -> String {
        ["xo", "xb-", "1234567890-abcdefghij"].concat()
    }
    fn hook() -> String {
        [
            "https://hooks.",
            "slack.com/services/",
            "T0000000/B0000000/",
            "abcdefghijkl",
        ]
        .concat()
    }
    fn aws_secret() -> String {
        "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_owned()
    }
    fn pem() -> String {
        let begin = ["-----BEGIN ", "RSA PRIVATE", " KEY-----"].concat();
        let end = ["-----END ", "RSA PRIVATE", " KEY-----"].concat();
        format!("{begin}\nMIIEfake1\nMIIEfake2\n{end}\n")
    }

    fn kinds(hits: &[Hit]) -> Vec<&'static str> {
        hits.iter().map(|h| h.kind).collect()
    }

    #[test]
    fn masks_each_kind() {
        let cases: Vec<(String, &str)> = vec![
            (format!("key = \"{}\"", aws_id()), AWS_ACCESS_KEY_ID),
            (
                format!("AWS_SECRET_ACCESS_KEY={}", aws_secret()),
                AWS_SECRET_ACCESS_KEY,
            ),
            (format!("t = {}", gh("ghp")), GITHUB_TOKEN),
            (format!("t = {}", gh("gho")), GITHUB_TOKEN),
            (format!("t = {}", gh("ghu")), GITHUB_TOKEN),
            (format!("t = {}", gh("ghs")), GITHUB_TOKEN),
            (format!("t = {}", gh("ghr")), GITHUB_TOKEN),
            (
                format!("t = github_pat_{}", "A1b2C3d4E5_".repeat(4)),
                GITHUB_TOKEN,
            ),
            (format!("t: {}", slack()), SLACK_TOKEN),
            (format!("url={}", hook()), SLACK_WEBHOOK),
        ];
        for (text, kind) in cases {
            let (out, hits) = mask(&text);
            assert_eq!(kinds(&hits), vec![kind], "{text}");
            assert!(out.contains(&marker(kind)), "{out}");
            assert_eq!(hits[0].line, 1);
        }
    }

    #[test]
    fn asia_key_and_value_is_gone() {
        let key = ["AS", "IA", "ABCDEFGHIJKLMNOP"].concat();
        let (out, hits) = mask(&format!("a {key} b"));
        assert_eq!(hits.len(), 1);
        assert!(!out.contains(&key));
        assert_eq!(out, format!("a {} b", marker(AWS_ACCESS_KEY_ID)));
    }

    #[test]
    fn masks_key_block_and_keeps_line_count() {
        let text = format!("before\n{}after\n", pem());
        let (out, hits) = mask(&text);
        assert_eq!(
            hits,
            vec![Hit {
                kind: PRIVATE_KEY,
                line: 2
            }]
        );
        assert_eq!(out.lines().count(), text.lines().count());
        assert!(!out.contains("MIIEfake"));
        assert!(out.starts_with("before\n"));
        assert!(out.ends_with("after\n"));
    }

    #[test]
    fn diff_mode_keeps_line_prefixes() {
        let text = format!(
            "@@ -0,0 +1,4 @@\n{}",
            pem().lines().map(|l| format!("+{l}\n")).collect::<String>()
        );
        let (out, hits) = mask_diff(&text);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 2);
        for l in out.lines().skip(1) {
            assert!(l.starts_with('+'), "{l}");
        }
        assert!(!out.contains("MIIEfake"));
    }

    #[test]
    fn plain_text_is_untouched() {
        let text = "just text\r\nAKIAshort and ghp_short\r\n";
        let (out, hits) = mask(text);
        assert!(hits.is_empty());
        assert_eq!(out, text);
    }

    #[test]
    fn short_or_embedded_tokens_are_not_hits() {
        let (_, hits) = mask(&format!("x{}", aws_id()));
        assert!(hits.is_empty());
        let (_, hits) = mask("aws_secret_access_key = tooShort");
        assert!(hits.is_empty());
    }

    #[test]
    fn scans_added_lines_only() {
        let diff = format!(
            "diff --git a/a.env b/a.env\n--- a/a.env\n+++ b/a.env\n@@ -1,2 +1,3 @@\n keep\n-old {}\n+new {}\n+ok\n\
             diff --git a/k.pem b/k.pem\nnew file mode 100644\n--- /dev/null\n+++ b/k.pem\n@@ -0,0 +1,4 @@\n{}",
            gh("ghp"),
            gh("ghp"),
            pem().lines().map(|l| format!("+{l}\n")).collect::<String>(),
        );
        let hits = scan_added_lines(&diff);
        assert_eq!(
            hits,
            vec![
                AddedHit {
                    path: "a.env".into(),
                    line: 2,
                    kind: GITHUB_TOKEN
                },
                AddedHit {
                    path: "k.pem".into(),
                    line: 1,
                    kind: PRIVATE_KEY
                },
            ]
        );
    }
}
