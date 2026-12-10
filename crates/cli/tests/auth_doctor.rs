//! `prr auth add github` and `prr doctor` against the fake GitHub.

use std::path::Path;
use std::process::{Output, Stdio};

use prr_testkit::{BAD_TOKEN, CLASSIC_TOKEN, FakeGitHub};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// `target/debug/<name>`, built by `cargo build -p prr-testkit`.
fn fake_bin(name: &str) -> std::path::PathBuf {
    // Next to the `prr` binary.
    Path::new(env!("CARGO_BIN_EXE_prr"))
        .parent()
        .unwrap()
        .join(name)
}

fn prr(dir: &Path, github: &str) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_prr"));
    // A usable engine, so the AI rows never add a FAIL; the real CLIs are never probed.
    c.env("PRR_CLAUDE_BIN", fake_bin("fake-claude"))
        .env("PRR_CODEX_BIN", fake_bin("fake-codex"))
        .env_remove("PRR_FAKE_AI_LOGGED_IN")
        .env_remove("PRR_LIVE_AI")
        .env_remove("PRR_LIVE_AI_CODEX");
    c.env("PRR_CONFIG_DIR", dir)
        .env("PRR_SECRETS", "file")
        .env("PRR_GITHUB_API_URL", github)
        .env_remove("PRR_LIVE_GITHUB_TOKEN")
        .env_remove("PRR_LIVE_REPO")
        .env_remove("RUST_LOG")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    c
}

async fn run(c: &mut Command, stdin: &str) -> Output {
    let mut child = c.spawn().unwrap();
    let mut si = child.stdin.take().unwrap();
    si.write_all(stdin.as_bytes()).await.unwrap();
    drop(si);
    child.wait_with_output().await.unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[tokio::test]
async fn auth_add_then_doctor() {
    let fake = FakeGitHub::start().await;
    let dir = tempfile::tempdir().unwrap();
    let url = fake.base_url();

    // Doctor before an account: fails on the account row.
    let out = run(prr(dir.path(), &url).arg("doctor"), "").await;
    let t = text(&out);
    assert!(!out.status.success(), "{t}");
    assert!(t.contains("config dir"), "{t}");
    assert!(t.contains("migration version 5"), "{t}");
    assert!(t.contains("account") && t.contains("FAIL"), "{t}");

    // Add the account; the token comes from stdin (not a terminal).
    let out = run(
        prr(dir.path(), &url).args(["auth", "add", "github"]),
        &format!("{CLASSIC_TOKEN}\n"),
    )
    .await;
    let t = text(&out);
    assert!(out.status.success(), "{t}");
    assert!(t.contains("Connected GitHub account ianwijma"), "{t}");
    assert!(!t.contains(CLASSIC_TOKEN), "token printed");
    let tokens = dir.path().join("tokens");
    let stored = std::fs::read_to_string(&tokens).unwrap();
    assert!(stored.contains(CLASSIC_TOKEN));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&tokens).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // The GitHub rows pass and report the pending live checks. Doctor still exits
    // non-zero: no Bitbucket account is connected (decision 108).
    let out = run(prr(dir.path(), &url).arg("doctor"), "").await;
    let t = text(&out);
    assert!(!out.status.success(), "{t}");
    let fails: Vec<&str> = t.lines().filter(|l| l.contains("FAIL")).collect();
    assert_eq!(fails.len(), 1, "{t}");
    assert!(fails[0].starts_with("bitbucket account"), "{t}");
    for want in [
        "CHECK",
        "database",
        "secret store",
        "ianwijma",
        "valid for ianwijma",
        "scopes found",
        "repo, read:org",
        "scopes missing",
        "Contents: write (for merging)",
        "watched repos",
        "fine-grained live checks",
        "pending live token (set PRR_LIVE_GITHUB_TOKEN)",
    ] {
        assert!(t.contains(want), "missing {want:?} in:\n{t}");
    }
    assert!(!t.contains(CLASSIC_TOKEN), "token printed");
}

/// `prr auth add bitbucket` builds the real adapter through the factory (M4 step 7).
#[tokio::test]
async fn auth_add_bitbucket_through_the_factory() {
    use prr_testkit::FakeBitbucket;
    use prr_testkit::bitbucket::{EMAIL, VALID_TOKEN};

    let fake = FakeBitbucket::start().await;
    let dir = tempfile::tempdir().unwrap();
    let mut c = prr(dir.path(), "http://127.0.0.1:1");
    c.env("PRR_BITBUCKET_API_URL", fake.base_url()).args([
        "auth",
        "add",
        "bitbucket",
        "--email",
        EMAIL,
    ]);
    let out = run(&mut c, &format!("{VALID_TOKEN}\n")).await;
    let t = text(&out);
    assert!(out.status.success(), "{t}");
    assert!(!t.contains(VALID_TOKEN), "token printed");
    let stored = std::fs::read_to_string(dir.path().join("tokens")).unwrap();
    assert!(stored.contains(VALID_TOKEN) && stored.contains(EMAIL));
}

#[tokio::test]
async fn auth_add_rejects_bad_token_without_echo() {
    let fake = FakeGitHub::start().await;
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        prr(dir.path(), &fake.base_url()).args(["auth", "add", "github"]),
        &format!("{BAD_TOKEN}\n"),
    )
    .await;
    let t = text(&out);
    assert!(!out.status.success());
    assert!(!t.contains(BAD_TOKEN), "token printed: {t}");
    assert!(!dir.path().join("tokens").exists());

    let out = run(
        prr(dir.path(), &fake.base_url()).args(["auth", "add", "github"]),
        "\n",
    )
    .await;
    assert!(!out.status.success());
    assert!(text(&out).contains("no token"));
}

/// Doctor text with the given engine env, no account, no network.
async fn doctor_ai(claude: &Path, codex: &Path, logged_in: bool) -> String {
    let dir = tempfile::tempdir().unwrap();
    // prr-ai strips `PRR_FAKE_*` from the engine's env, so logged-out fakes need a wrapper.
    let wrap = |name: &str, real: &Path| {
        use std::os::unix::fs::PermissionsExt;
        if logged_in || !real.exists() {
            return real.to_owned();
        }
        let p = dir.path().join(name);
        std::fs::write(
            &p,
            format!(
                "#!/bin/sh\nPRR_FAKE_AI_LOGGED_IN=false exec {} \"$@\"\n",
                real.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    };
    let (claude, codex) = (wrap("claude", claude), wrap("codex", codex));
    let mut c = prr(dir.path(), "http://127.0.0.1:1");
    c.arg("doctor")
        .env("PRR_CLAUDE_BIN", claude)
        .env("PRR_CODEX_BIN", codex);
    let out = run(&mut c, "").await;
    text(&out)
}

fn ai_lines(t: &str) -> Vec<&str> {
    t.lines()
        .filter(|l| l.starts_with("ai: ") || l.starts_with("ai engines"))
        .collect()
}

#[tokio::test]
async fn doctor_ai_rows_ok_with_fake_engines() {
    let t = doctor_ai(&fake_bin("fake-claude"), &fake_bin("fake-codex"), true).await;
    let rows = ai_lines(&t);
    assert_eq!(rows.len(), 2, "{t}");
    assert!(rows.iter().all(|l| l.contains(" ok ")), "{t}");
    assert!(rows.iter().all(|l| l.contains("logged in")), "{t}");
    assert!(!t.contains("ai engines"), "{t}");
}

#[tokio::test]
async fn doctor_ai_one_missing_is_warn_not_fail() {
    let t = doctor_ai(&fake_bin("fake-claude"), Path::new("/nonexistent/codex"), true).await;
    let rows = ai_lines(&t);
    assert_eq!(rows.len(), 2, "{t}");
    assert!(rows[1].contains("warn") && rows[1].contains("not installed"), "{t}");
    assert!(rows[1].contains("github.com/openai/codex"), "{t}");
    assert!(!t.contains("ai engines"), "{t}");
}

#[tokio::test]
async fn doctor_ai_all_logged_out_fails_with_hints_and_no_secrets() {
    let t = doctor_ai(&fake_bin("fake-claude"), &fake_bin("fake-codex"), false).await;
    let rows = ai_lines(&t);
    assert_eq!(rows.len(), 3, "{t}");
    assert!(rows[0].contains("warn") && rows[0].contains("claude auth login"), "{t}");
    assert!(rows[1].contains("warn") && rows[1].contains("codex login"), "{t}");
    assert!(rows[2].contains("FAIL"), "{t}");
    for l in &rows {
        assert!(!l.contains('@') && !l.to_lowercase().contains("token"), "{l}");
    }
}

#[tokio::test]
async fn doctor_live_checks_run_with_env_token_and_never_print_it() {
    let fake = FakeGitHub::start().await;
    let dir = tempfile::tempdir().unwrap();
    let mut c = prr(dir.path(), &fake.base_url());
    c.arg("doctor")
        .env("PRR_LIVE_GITHUB_TOKEN", CLASSIC_TOKEN)
        .env("PRR_LIVE_REPO", "ianwijma/prr-sandbox");
    let out = run(&mut c, "").await;
    let t = text(&out);
    // The fake has no mocks for the live queries, so rows fail or warn; they must exist.
    for want in [
        "live: target",
        "live 1:",
        "live 2:",
        "live 3:",
        "live 5:",
        "live 6:",
    ] {
        assert!(t.contains(want), "missing {want:?} in:\n{t}");
    }
    assert!(!t.contains("pending live token"), "{t}");
    assert!(!t.contains(CLASSIC_TOKEN), "token printed");
}
