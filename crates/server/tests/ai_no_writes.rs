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

const WRITE_MODULES: &[&str] = &[
    "crate::write",
    "crate::submit",
    "crate::bulk",
    "super::super::write",
    "super::super::submit",
    "super::super::bulk",
    "prr_server::write",
    "prr_server::submit",
    "prr_server::bulk",
];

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
        for (n, line) in code_lines(&text) {
            for m in WRITE_METHODS {
                // `.merge(x::routes())` joins axum routers; it is not the forge merge.
                if *m == "merge" && line.contains("routes()") {
                    continue;
                }
                if line.contains(&format!(".{m}(")) || line.contains(&format!(".{m}::<")) {
                    bad.push(format!("{}:{}: .{m}(", f.display(), n + 1));
                }
            }
            for m in WRITE_MODULES {
                // `check_summary` only validates the text length of a local draft.
                if line.contains(m) && !line.contains("crate::write::check_summary") {
                    bad.push(format!("{}:{}: {m}", f.display(), n + 1));
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "AI code reaches a write path:\n{}",
        bad.join("\n")
    );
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
