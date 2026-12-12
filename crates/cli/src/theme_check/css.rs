//! A small parser for the CSS subset theme files use: comments, at-rules (`@media`, `@import`,
//! `@font-face`), rules with selector lists and declarations. No nesting of style rules.

#[derive(Debug, Clone)]
pub struct Rule {
    pub selector: String,
    pub decls: Vec<(String, String)>,
    /// The `@media` condition this rule sits in, if any.
    pub media: Option<String>,
}

#[derive(Debug, Default)]
pub struct Sheet {
    pub rules: Vec<Rule>,
    /// `@import ...` and `@font-face` statements, as written (name plus prelude).
    pub at_rules: Vec<String>,
}

pub fn strip_comments(src: &str) -> String {
    let b: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let mut quote: Option<char> = None;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = quote {
            out.push(c);
            if c == '\\' && i + 1 < b.len() {
                out.push(b[i + 1]);
                i += 1;
            } else if c == q {
                quote = None;
            }
            i += 1;
        } else if c == '"' || c == '\'' {
            quote = Some(c);
            out.push(c);
            i += 1;
        } else if c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i < b.len() && !(b[i] == '*' && b.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 2;
            out.push(' ');
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

pub fn parse(src: &str) -> Sheet {
    let text: Vec<char> = strip_comments(src).chars().collect();
    let mut sheet = Sheet::default();
    parse_block(&text, &mut 0, None, &mut sheet, false);
    sheet
}

/// Parse rules until the end of input or (when `nested`) the closing `}`.
fn parse_block(t: &[char], i: &mut usize, media: Option<&str>, sheet: &mut Sheet, nested: bool) {
    while *i < t.len() {
        skip_ws(t, i);
        if *i >= t.len() {
            return;
        }
        if t[*i] == '}' {
            if nested {
                *i += 1;
                return;
            }
            *i += 1;
            continue;
        }
        let prelude = read_until(t, i, &['{', ';', '}']);
        let prelude = prelude.trim().to_string();
        if *i >= t.len() {
            return;
        }
        match t[*i] {
            ';' => {
                *i += 1;
                if prelude.starts_with('@') {
                    sheet.at_rules.push(prelude);
                }
            }
            '}' => {} // stray text before a closing brace: leave it for the loop
            _ => {
                *i += 1; // consume '{'
                if let Some(rest) = prelude.strip_prefix('@') {
                    let name = rest
                        .split(|c: char| c.is_whitespace() || c == '(')
                        .next()
                        .unwrap_or("");
                    if matches!(name, "media" | "supports" | "layer") {
                        let cond = rest[name.len()..].trim().to_string();
                        let cond = if name == "media" {
                            Some(cond)
                        } else {
                            media.map(str::to_string)
                        };
                        parse_block(t, i, cond.as_deref(), sheet, true);
                    } else {
                        sheet.at_rules.push(prelude.clone());
                        skip_block(t, i);
                    }
                } else {
                    let body = read_block(t, i);
                    sheet.rules.push(Rule {
                        selector: prelude,
                        decls: parse_decls(&body),
                        media: media.map(str::to_string),
                    });
                }
            }
        }
    }
}

fn skip_ws(t: &[char], i: &mut usize) {
    while *i < t.len() && t[*i].is_whitespace() {
        *i += 1;
    }
}

/// Read up to (not including) one of `stops` at paren depth 0 and outside quotes.
fn read_until(t: &[char], i: &mut usize, stops: &[char]) -> String {
    let mut s = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    while *i < t.len() {
        let c = t[*i];
        if let Some(q) = quote {
            s.push(c);
            if c == '\\' && *i + 1 < t.len() {
                s.push(t[*i + 1]);
                *i += 1;
            } else if c == q {
                quote = None;
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
            s.push(c);
        } else if c == '(' || c == '[' {
            depth += 1;
            s.push(c);
        } else if c == ')' || c == ']' {
            depth -= 1;
            s.push(c);
        } else if depth <= 0 && stops.contains(&c) {
            return s;
        } else {
            s.push(c);
        }
        *i += 1;
    }
    s
}

/// After `{`: return the body up to the matching `}` and consume it.
fn read_block(t: &[char], i: &mut usize) -> String {
    let start = *i;
    skip_block(t, i);
    t[start..(*i).saturating_sub(1).max(start)].iter().collect()
}

fn skip_block(t: &[char], i: &mut usize) {
    let mut depth = 1;
    let mut quote: Option<char> = None;
    while *i < t.len() {
        let c = t[*i];
        *i += 1;
        if let Some(q) = quote {
            if c == '\\' {
                *i += 1;
            } else if c == q {
                quote = None;
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
        } else if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth -= 1;
            if depth == 0 {
                return;
            }
        }
    }
}

pub fn parse_decls(body: &str) -> Vec<(String, String)> {
    let t: Vec<char> = body.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < t.len() {
        let d = read_until(&t, &mut i, &[';']);
        i += 1;
        if let Some((k, v)) = d.split_once(':') {
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim().trim_end_matches("!important").trim().to_string();
            if !k.is_empty() {
                out.push((
                    if k.starts_with("--") {
                        k
                    } else {
                        k.to_ascii_lowercase()
                    },
                    v,
                ));
            }
        }
    }
    out
}

/// Split on a separator at paren depth 0 (outside quotes).
pub fn split_top(s: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for c in s.chars() {
        if let Some(q) = quote {
            cur.push(c);
            if c == q {
                quote = None;
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
            cur.push(c);
        } else if c == '(' || c == '[' {
            depth += 1;
            cur.push(c);
        } else if c == ')' || c == ']' {
            depth -= 1;
            cur.push(c);
        } else if c == sep && depth == 0 {
            out.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    if !cur.trim().is_empty() || !out.is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rules_media_and_data_urls() {
        let s = parse(
            "/* c */ :root { --a: #fff; --u: url(\"data:image/svg+xml,%3Csvg a='1;2'%3E\"); }\n\
             @import url(x.css);\n\
             @media (prefers-color-scheme: dark) { :root:not([data-theme=\"light\"]) { --a: #000 } }\n\
             a, b { color: red !important }",
        );
        assert_eq!(sheet_len(&s), 3);
        assert_eq!(s.rules[0].decls.len(), 2);
        assert_eq!(
            s.rules[1].media.as_deref(),
            Some("(prefers-color-scheme: dark)")
        );
        assert_eq!(s.rules[2].decls[0].1, "red");
        assert_eq!(s.at_rules.len(), 1);
    }

    fn sheet_len(s: &Sheet) -> usize {
        s.rules.len()
    }

    #[test]
    fn split_top_respects_parens() {
        assert_eq!(
            split_top("a, rgb(1, 2, 3), c", ','),
            vec!["a", "rgb(1, 2, 3)", "c"]
        );
    }
}
