//! Plan 4.9 "AI posting by itself": no code path from engine output to a forge write.
//!
//! The AI modules hold a `ForgeAdapter` (to read files and diffs for the context), so the
//! guarantee is a source rule: they never call a write method of the adapter and never reach
//! the write, submit or bulk modules. A new call fails this test and needs a decision.

use std::path::{Path, PathBuf};

/// Every `ForgeAdapter` method that changes something on the forge.
const WRITE_METHODS: &[&str] = &[
    "set_viewed",
    "post_comment",
    "reply",
    "set_thread_resolved",
    "edit_comment",
    "delete_comment",
    "submit_review",
    "merge",
    "dismiss_review",
    "set_pr_state",
    "set_verdict",
    "create_task",
    "set_task_state",
    "edit_task",
    "delete_task",
    "post_json",
    "put_json",
    "delete_path",
    "graphql_mutation",
];

/// Path prefixes under which the write modules can be named.
const MODULE_PREFIXES: &[&str] = &["crate", "super::super", "prr_server"];

/// Modules of the server that write to a forge.
const MODULES: &[&str] = &["write", "submit", "bulk"];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn code_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim_start().starts_with("//"))
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The code of `text` without comment lines and with whitespace kept only between two identifier characters (so a
/// call or an import split over lines or written with spaces looks the same), and the 1-based source line of every
/// byte of it.
fn squeeze(text: &str) -> (String, Vec<usize>) {
    let mut out = String::new();
    let mut lines = Vec::new();
    for (n, line) in code_lines(text) {
        // A line break is whitespace.
        let mut gap = true;
        for c in line.chars() {
            if c.is_whitespace() {
                gap = true;
                continue;
            }
            if gap && is_ident(c) && out.ends_with(is_ident) {
                out.push(' ');
                lines.push(n + 1);
            }
            gap = false;
            out.push(c);
            lines.extend(std::iter::repeat_n(n + 1, c.len_utf8()));
        }
    }
    (out, lines)
}

/// The items of the `{...}` group that starts right after `rest`'s opening brace: split at top-level commas.
fn group_items(rest: &str) -> Vec<&str> {
    let (mut depth, mut start, mut items) = (0usize, 0usize, Vec::new());
    for (i, c) in rest.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => {
                items.push(&rest[start..i]);
                return items;
            }
            '}' => depth -= 1,
            ',' if depth == 0 => {
                items.push(&rest[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    items.push(&rest[start..]);
    items
}

/// Every place in `text` that calls a forge write or names a write module: `(line, what)`.
///
/// Catches `x.post_comment(..)`, `ForgeAdapter::post_comment(..)` and `Self::post_comment` (also as a function value),
/// `crate::write::..`, and grouped imports like `use crate::{write, other};` (also nested, also over several lines).
fn violations(text: &str) -> Vec<(usize, String)> {
    let (code, lines) = squeeze(text);
    let mut bad = Vec::new();
    for m in WRITE_METHODS {
        for (i, _) in code.match_indices(m) {
            let before = &code[..i];
            let after = &code[i + m.len()..];
            if !(before.ends_with('.') || before.ends_with("::")) || after.starts_with(is_ident) {
                continue;
            }
            // `.merge(x::routes())` joins axum routers; it is not the forge merge.
            if *m == "merge"
                && after
                    .chars()
                    .take(80)
                    .collect::<String>()
                    .contains("routes()")
            {
                continue;
            }
            bad.push((lines[i], format!("call of {m}")));
        }
    }
    for p in MODULE_PREFIXES {
        let head = format!("{p}::");
        for (i, _) in code.match_indices(&head) {
            // `my_crate::x` must not count as `crate::x`: the prefix starts a path.
            if code[..i].ends_with(is_ident) || code[..i].ends_with("::") {
                continue;
            }
            let after = &code[i + head.len()..];
            let items: Vec<&str> = match after.strip_prefix('{') {
                Some(rest) => group_items(rest),
                None => vec![after],
            };
            for item in items {
                for m in MODULES {
                    let Some(tail) = item.strip_prefix(m) else {
                        continue;
                    };
                    if tail.starts_with(is_ident) {
                        continue;
                    }
                    // `check_summary` only validates the text length of a local draft.
                    if tail.starts_with("::check_summary")
                        && !tail["::check_summary".len()..].starts_with(is_ident)
                    {
                        continue;
                    }
                    bad.push((lines[i], format!("{p}::{m}")));
                }
            }
        }
    }
    bad.sort();
    bad.dedup();
    bad
}

#[test]
fn engine_modules_never_call_a_forge_write() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src/ai"), &mut files);
    rust_files(&root.join("../ai/src"), &mut files);
    assert!(files.len() > 10, "found {} files", files.len());

    let mut bad = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        for (n, what) in violations(&text) {
            bad.push(format!("{}:{n}: {what}", f.display()));
        }
    }
    assert!(
        bad.is_empty(),
        "AI code reaches a write path:\n{}",
        bad.join("\n")
    );
}

#[test]
fn the_scanner_catches_what_the_old_text_search_missed() {
    // Each of these was missed by the line search for `crate::write` / `.post_comment(`.
    let missed = [
        "use crate::{write, other};",
        "use crate::{\n    other::thing,\n    submit::{a, b},\n};",
        "use prr_server::{ai::x, bulk};",
        "use super::super::{write as w};",
        "ForgeAdapter::post_comment(&adapter, pr, draft).await?;",
        "let f = Self::submit_review;",
        "adapter\n    .\n    post_comment (pr, c)\n    .await?;",
        "adapter.post_json::<T>(path, body)",
    ];
    for src in missed {
        assert!(!violations(src).is_empty(), "not caught: {src}");
    }
    // The line numbers point at the real line.
    assert_eq!(violations("fn f() {}\nuse crate::{x,\n  write};")[0].0, 2);
}

#[test]
fn the_scanner_leaves_harmless_code_alone() {
    let fine = [
        "// use crate::{write, other};",
        "use crate::write::check_summary;",
        "use crate::{other, write::check_summary};",
        "use crate::{writer, submitted};",
        "use my_crate::write;",
        "let n = crate::write::check_summary(&text)?;",
        "let app = a.merge(b::routes());",
        "adapter.reply_text(x);",
        "let post_comment = 1;",
        "use crate::ai::{runner, store};",
    ];
    for src in fine {
        assert!(
            violations(src).is_empty(),
            "false alarm: {src}: {:?}",
            violations(src)
        );
    }
}

#[test]
fn ai_crate_cannot_reach_the_forge_crates() {
    // `prr-ai` is the engine runner. Without a dependency on a forge crate it cannot write.
    let manifest =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../ai/Cargo.toml"))
            .unwrap();
    for dep in [
        "prr-github",
        "prr-bitbucket",
        "prr-forge",
        "reqwest",
        "hyper",
        "ureq",
    ] {
        assert!(
            !manifest.lines().any(|l| l.trim_start().starts_with(dep)),
            "prr-ai depends on {dep}"
        );
    }
}

#[test]
fn ai_routes_that_write_state_are_not_forge_writes() {
    // The AI routes may only write prr's own database. They are the only route sets that start
    // an engine; none of them takes a post, submit or merge path.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let routes = std::fs::read_to_string(root.join("src/ai/routes.rs")).unwrap();
    for (_, line) in code_lines(&routes) {
        if line.contains(".route(") {
            let path = line.split('"').nth(1).unwrap_or_default();
            for word in ["submit", "post", "merge", "bulk", "comment"] {
                assert!(!path.contains(word), "AI route names a write: {line}");
            }
        }
    }
}
