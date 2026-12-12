//! `prr theme check`: fixtures, and the shipped themes must pass.

use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/themes")
        .join(name)
}

fn check(files: &[PathBuf]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_prr"))
        .env("PRR_RELEASES_API_URL", "http://127.0.0.1:1")
        .args(["theme", "check"])
        .args(files)
        .output()
        .expect("run prr");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

#[test]
fn good_theme_passes_without_warnings() {
    let (ok, out) = check(&[fixture("good.css")]);
    assert!(ok, "{out}");
    assert!(
        out.contains("RESULT good.css: PASS (0 failures, 0 warnings)"),
        "{out}"
    );
}

#[test]
fn low_contrast_theme_fails_in_light_only() {
    let (ok, out) = check(&[fixture("low-contrast.css")]);
    assert!(!ok);
    assert!(
        out.contains("FAIL  low-contrast.css: [light] contrast --text-3 on --surface:"),
        "{out}"
    );
    assert!(!out.contains("[dark] contrast"), "{out}");
}

#[test]
fn unknown_hooks_are_listed_as_warnings() {
    let (ok, out) = check(&[fixture("unknown-hook.css")]);
    assert!(ok, "{out}");
    assert!(
        out.contains("WARN  unknown-hook.css: unknown hook [data-prr=\"inbox.lisst.row\"]"),
        "{out}"
    );
    assert!(
        out.contains("unknown hook [data-prr$=\"no-such.hook.anywhere\"]"),
        "{out}"
    );
    assert!(
        !out.contains("\"inbox.list.row\"] in"),
        "known hook reported as unknown: {out}"
    );
}

#[test]
fn missing_states_fail() {
    let (ok, out) = check(&[fixture("missing-state.css")]);
    assert!(!ok);
    assert!(
        out.contains("[light] missing required token --focus"),
        "{out}"
    );
    assert!(
        out.contains("[dark] missing required token --sel-bg"),
        "{out}"
    );
}

#[test]
fn layout_and_remote_css_fail() {
    let (ok, out) = check(&[fixture("layout-misuse.css")]);
    assert!(!ok);
    for want in [
        "layout property `padding`",
        "layout property `display`",
        "layout property `transform`",
        "remote url in `background`",
        "layout token --pane-gap must be a length",
        "@import",
    ] {
        assert!(out.contains(want), "missing `{want}`: {out}");
    }
}

#[test]
fn built_in_themes_pass() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<PathBuf> = std::fs::read_dir(root.join("web/public/themes"))
        .expect("themes dir")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "css"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 11, "built-in themes: {files:?}");
    files.push(root.join("docs/designs/themes/user/twitch.css"));
    let (ok, out) = check(&files);
    assert!(ok, "{out}");
}
