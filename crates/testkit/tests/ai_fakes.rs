//! Self-tests of the `fake-claude` and `fake-codex` binaries.

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

const CLAUDE: &str = env!("CARGO_BIN_EXE_fake-claude");
const CODEX: &str = env!("CARGO_BIN_EXE_fake-codex");

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("prr-fake-ai-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(bin: &str, args: &[&str], envs: &[(&str, &str)], stdin: &str) -> Output {
    let mut child = Command::new(bin)
        .args(args)
        .envs(envs.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn events(out: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn claude(scenario: &str, extra: &[&str]) -> Output {
    let mut args = vec!["-p", "--output-format", "stream-json", "--verbose"];
    args.extend_from_slice(extra);
    run(
        CLAUDE,
        &args,
        &[("PRR_FAKE_AI_SCENARIO", scenario)],
        "review this",
    )
}

fn codex(scenario: &str, args: &[&str]) -> Output {
    run(
        CODEX,
        args,
        &[("PRR_FAKE_AI_SCENARIO", scenario)],
        "review this",
    )
}

fn result(evs: &[Value]) -> &Value {
    evs.iter().find(|e| e["type"] == "result").unwrap()
}

#[test]
fn version_and_status() {
    let o = run(CLAUDE, &["--version"], &[], "");
    assert!(String::from_utf8_lossy(&o.stdout).contains("Claude Code"));
    let o = run(CODEX, &["--version"], &[], "");
    assert!(String::from_utf8_lossy(&o.stdout).starts_with("codex-cli"));

    let o = run(CLAUDE, &["auth", "status"], &[], "");
    assert!(o.status.success());
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["loggedIn"], true);
    let o = run(
        CLAUDE,
        &["auth", "status"],
        &[("PRR_FAKE_AI_LOGGED_IN", "false")],
        "",
    );
    assert!(!o.status.success());
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["loggedIn"], false);

    assert!(run(CODEX, &["login", "status"], &[], "").status.success());
    let o = run(
        CODEX,
        &["login", "status"],
        &[("PRR_FAKE_AI_LOGGED_IN", "false")],
        "",
    );
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn codex_models_catalog() {
    let o = run(CODEX, &["debug", "models"], &[], "");
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let models = v["models"].as_array().unwrap();
    assert!(
        models
            .iter()
            .any(|m| m["visibility"] == "list" && m["slug"] == "gpt-6.2-sol")
    );
    assert!(models.iter().any(|m| m["visibility"] == "hide"));
    assert!(models.iter().all(|m| m["display_name"].is_string()));
}

#[test]
fn claude_ok_and_session() {
    let evs = events(&claude("ok", &[]));
    assert_eq!(evs[0]["type"], "system");
    assert_eq!(evs[0]["session_id"], prr_testkit::ai::CLAUDE_SESSION);
    let r = result(&evs);
    assert_eq!(r["is_error"], false);
    assert!(r["structured_output"].is_null());
    assert_eq!(r["session_id"], prr_testkit::ai::CLAUDE_SESSION);

    let evs = events(&claude("ok", &["--resume", "abc-123"]));
    assert_eq!(evs[0]["session_id"], "abc-123");
    assert_eq!(result(&evs)["session_id"], "abc-123");
}

fn check_findings(v: &Value) {
    let f = v["findings"].as_array().unwrap();
    assert_eq!(f.len(), 3);
    assert!(f[0]["related"].as_array().unwrap().is_empty());
    assert!(!f[1]["related"].as_array().unwrap().is_empty());
    assert!(f[2]["start_line"].is_null() && f[2]["end_line"].is_null());
}

#[test]
fn claude_findings_and_override() {
    let evs = events(&claude("findings", &[]));
    check_findings(&result(&evs)["structured_output"]);

    let dir = scratch("override");
    let file = dir.join("f.json");
    std::fs::write(&file, r#"{"summary":"custom","findings":[]}"#).unwrap();
    let o = run(
        CLAUDE,
        &["-p"],
        &[
            ("PRR_FAKE_AI_SCENARIO", "findings"),
            ("PRR_FAKE_AI_FINDINGS_FILE", file.to_str().unwrap()),
        ],
        "",
    );
    let evs = events(&o);
    assert_eq!(result(&evs)["structured_output"]["summary"], "custom");
}

#[test]
fn claude_invalid_scenarios() {
    let evs = events(&claude("invalid-then-fixed", &[]));
    assert_eq!(result(&evs)["structured_output"]["summary"], 5);
    let evs = events(&claude("invalid-then-fixed", &["--resume", "s1"]));
    check_findings(&result(&evs)["structured_output"]);
    assert_eq!(evs[0]["session_id"], "s1");
    let evs = events(&claude("invalid-twice", &["--resume", "s1"]));
    assert_eq!(result(&evs)["structured_output"]["summary"], 5);
}

#[test]
fn claude_limit_auth_crash() {
    let o = claude("limit", &[]);
    assert_eq!(o.status.code(), Some(1));
    let evs = events(&o);
    let rl = evs
        .iter()
        .find(|e| e["type"] == "rate_limit_event")
        .unwrap();
    assert_eq!(rl["rate_limit_info"]["status"], "rejected");
    let r = result(&evs);
    assert_eq!(r["is_error"], true);
    assert!(r["result"].as_str().unwrap().contains("resets"));

    let o = claude("auth", &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        result(&events(&o))["result"]
            .as_str()
            .unwrap()
            .contains("Not logged in")
    );

    let o = claude("crash", &[]);
    assert_eq!(o.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&o.stderr).contains("crashed"));
}

#[test]
fn codex_ok_writes_output_file() {
    let dir = scratch("codex-ok");
    let out = dir.join("out.txt");
    let o = codex("ok", &["exec", "--json", "-o", out.to_str().unwrap(), "-"]);
    assert!(o.status.success());
    let evs = events(&o);
    assert_eq!(evs[0]["type"], "thread.started");
    assert_eq!(evs[0]["thread_id"], prr_testkit::ai::CODEX_SESSION);
    assert!(evs.iter().any(|e| e["type"] == "turn.completed"));
    assert_eq!(
        std::fs::read_to_string(out).unwrap(),
        "Fake answer from fake-codex."
    );
}

#[test]
fn codex_findings_invalid_and_resume() {
    let dir = scratch("codex-findings");
    let out = dir.join("out.json");
    let o = codex(
        "findings",
        &["exec", "--json", "-o", out.to_str().unwrap(), "-"],
    );
    assert!(o.status.success());
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    check_findings(&v);

    let o = codex(
        "invalid-then-fixed",
        &["exec", "--json", "-o", out.to_str().unwrap(), "-"],
    );
    assert!(o.status.success());
    assert!(serde_json::from_str::<Value>(&std::fs::read_to_string(&out).unwrap()).is_err());

    let o = codex(
        "invalid-then-fixed",
        &[
            "exec",
            "resume",
            "thr-9",
            "--json",
            "-o",
            out.to_str().unwrap(),
            "-",
        ],
    );
    assert_eq!(events(&o)[0]["thread_id"], "thr-9");
    check_findings(&serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap());

    let o = codex(
        "invalid-twice",
        &[
            "exec",
            "resume",
            "thr-9",
            "--json",
            "-o",
            out.to_str().unwrap(),
            "-",
        ],
    );
    assert!(o.status.success());
    assert!(serde_json::from_str::<Value>(&std::fs::read_to_string(&out).unwrap()).is_err());
}

#[test]
fn codex_limit_auth_crash() {
    let o = codex("limit", &["exec", "--json", "-"]);
    assert_eq!(o.status.code(), Some(1));
    let evs = events(&o);
    assert_eq!(evs[0]["type"], "thread.started");
    let failed = evs.iter().find(|e| e["type"] == "turn.failed").unwrap();
    let msg = failed["error"]["message"].as_str().unwrap();
    assert!(msg.to_lowercase().contains("usage limit"));
    assert!(msg.contains("try again at"));

    let o = codex("auth", &["exec", "--json", "-"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(events(&o).iter().any(|e| e["type"] == "turn.failed"));

    let o = codex("crash", &["exec", "--json", "-"]);
    assert_eq!(o.status.code(), Some(3));
}

#[test]
fn record_file_has_one_line_per_invocation() {
    let dir = scratch("record");
    let rec = dir.join("rec.jsonl");
    let envs = [
        ("PRR_FAKE_AI_RECORD", rec.to_str().unwrap()),
        ("PRR_FAKE_AI_SCENARIO", "ok"),
    ];
    run(CLAUDE, &["--version"], &envs, "");
    let o = Command::new(CLAUDE)
        .args(["-p", "--model", "haiku"])
        .envs(envs)
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .map(|mut c| {
            c.stdin.take().unwrap().write_all(b"the prompt").unwrap();
            c.wait().unwrap()
        })
        .unwrap();
    assert!(o.success());

    let text = std::fs::read_to_string(&rec).unwrap();
    let lines: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["argv"], serde_json::json!(["--version"]));
    assert_eq!(
        lines[1]["argv"],
        serde_json::json!(["-p", "--model", "haiku"])
    );
    assert_eq!(lines[1]["stdin"], "the prompt");
    let cwd = std::fs::canonicalize(lines[1]["cwd"].as_str().unwrap()).unwrap();
    assert_eq!(cwd, std::fs::canonicalize(&dir).unwrap());
    let names: Vec<&str> = lines[1]["env_names"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(names.contains(&"PRR_FAKE_AI_SCENARIO"));
}

#[test]
fn slow_sleeps_until_group_kill_and_child_dies_too() {
    let dir = scratch("slow");
    let pid_file = dir.join("child.pid");
    let mut child = Command::new(CODEX)
        .args(["exec", "--json", "-"])
        .env("PRR_FAKE_AI_SCENARIO", "slow")
        .env("PRR_FAKE_AI_CHILD_PID_FILE", &pid_file)
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    drop(child.stdin.take());

    let start = Instant::now();
    let grandchild: u32 = loop {
        if let Ok(s) = std::fs::read_to_string(&pid_file)
            && let Ok(p) = s.trim().parse()
        {
            break p;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "child pid file never appeared"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(
        child.try_wait().unwrap().is_none(),
        "slow must keep running"
    );
    assert!(pid_alive(grandchild));

    let killed = Command::new("kill")
        .args(["-KILL", "--", &format!("-{}", child.id())])
        .status()
        .unwrap();
    assert!(killed.success());
    child.wait().unwrap();

    let start = Instant::now();
    while pid_alive(grandchild) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "grandchild survived the group kill"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Portable (Linux and macOS) liveness check: a missing pid or a zombie
/// awaiting reaping counts as gone.
fn pid_alive(pid: u32) -> bool {
    let out = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    out.status.success()
        && !String::from_utf8_lossy(&out.stdout)
            .trim_start()
            .starts_with('Z')
}
