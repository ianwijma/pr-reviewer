//! Shared logic of the `fake-claude` and `fake-codex` binaries.
//!
//! Scenarios are JSONL files in `fixtures/ai/` (`<engine>-<name>.jsonl`), one
//! event per line. Placeholders: `{{SESSION}}` (plain text), `"{{FINDINGS}}"`
//! (the findings JSON object) and `"{{FINDINGS_STR}}"` (the same, as a JSON
//! string literal).
//!
//! Environment:
//! - `PRR_FAKE_AI_SCENARIO`: `ok` (default), `findings`, `invalid-then-fixed`,
//!   `invalid-twice`, `limit`, `auth`, `slow`, `crash`, `secrets`.
//! - `PRR_FAKE_AI_SCENARIO_FILE`: file holding a scenario name, read on every
//!   run; wins over `PRR_FAKE_AI_SCENARIO` when it exists and is not empty.
//! - `PRR_FAKE_AI_FINDINGS_FILE`: JSON file replacing the canned findings.
//! - `PRR_FAKE_AI_VERIFY_FILE`: JSON file replacing the canned verify output. A run whose
//!   working directory has `findings.json` is a verify run: the findings placeholders
//!   then render `{ results: [...] }` for the ids in that file (M6).
//! - `PRR_FAKE_AI_DRAFT_FILE`: JSON file replacing the canned draft-text output. A run whose
//!   working directory has `drafts.json` is a draft-text run: the findings placeholders
//!   then render `{ summary }` (M6).
//! - `PRR_FAKE_AI_CLUSTER_FILE`: JSON file replacing the canned cluster-summary output. A run
//!   whose working directory has `cluster.json` is a cluster-summary run (M7).
//! - `PRR_FAKE_AI_VERIFY_GATE`: a verify run waits (before it prints anything) for as long as
//!   this file exists, so a test can hold a verify run `Running` without racing the clock.
//! - `PRR_FAKE_AI_REVIEW_GATE`: the same for a review run (no `findings.json`, `drafts.json` or
//!   `cluster.json` in its working directory). The status commands are never gated.
//! - `PRR_FAKE_AI_RECORD`: append one JSON line per invocation.
//! - `PRR_FAKE_AI_LOGGED_IN`: `false` makes the status commands fail.
//! - `PRR_FAKE_AI_CHILD_PID_FILE`: `slow` writes its child's pid here.

use std::io::{Read, Write};
use std::path::PathBuf;

use serde_json::{Value, json};

const FINDINGS: &str = include_str!("../fixtures/ai/findings.json");

/// Fixed session ids, so tests can assert on them.
pub const CLAUDE_SESSION: &str = "11111111-1111-4111-8111-111111111111";
pub const CODEX_SESSION: &str = "22222222-2222-4222-8222-222222222222";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Claude,
    Codex,
}

impl Engine {
    fn name(self) -> &'static str {
        match self {
            Engine::Claude => "claude",
            Engine::Codex => "codex",
        }
    }
}

fn fixture(engine: Engine, name: &str) -> Option<&'static str> {
    Some(match (engine, name) {
        (Engine::Claude, "ok") => include_str!("../fixtures/ai/claude-ok.jsonl"),
        (Engine::Claude, "findings") => include_str!("../fixtures/ai/claude-findings.jsonl"),
        (Engine::Claude, "invalid") => include_str!("../fixtures/ai/claude-invalid.jsonl"),
        (Engine::Claude, "limit") => include_str!("../fixtures/ai/claude-limit.jsonl"),
        (Engine::Claude, "auth") => include_str!("../fixtures/ai/claude-auth.jsonl"),
        (Engine::Claude, "slow") => include_str!("../fixtures/ai/claude-slow.jsonl"),
        (Engine::Codex, "ok") => include_str!("../fixtures/ai/codex-ok.jsonl"),
        (Engine::Codex, "findings") => include_str!("../fixtures/ai/codex-findings.jsonl"),
        (Engine::Codex, "invalid") => include_str!("../fixtures/ai/codex-invalid.jsonl"),
        (Engine::Codex, "limit") => include_str!("../fixtures/ai/codex-limit.jsonl"),
        (Engine::Codex, "auth") => include_str!("../fixtures/ai/codex-auth.jsonl"),
        (Engine::Codex, "slow") => include_str!("../fixtures/ai/codex-slow.jsonl"),
        _ => return None,
    })
}

fn env_flag_false(name: &str) -> bool {
    matches!(std::env::var(name).as_deref(), Ok("false" | "0"))
}

/// The verify output, compact. A verify run is recognised by `findings.json` in the
/// working directory (only the verify context has one at its root). Canned verdicts:
/// first finding `valid`, second `invalid`, the others `unsure`.
/// `PRR_FAKE_AI_VERIFY_FILE` replaces them with its JSON (e.g. to send unknown ids).
fn verify_json(findings: &str) -> Result<String, String> {
    let text = match std::env::var("PRR_FAKE_AI_VERIFY_FILE") {
        Ok(p) if !p.is_empty() => {
            std::fs::read_to_string(&p).map_err(|e| format!("verify file {p}: {e}"))?
        }
        _ => {
            let list: Value =
                serde_json::from_str(findings).map_err(|e| format!("findings.json: {e}"))?;
            let results: Vec<Value> = list
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let verdict = match i {
                        0 => "valid",
                        1 => "invalid",
                        _ => "unsure",
                    };
                    json!({
                        "id": f["id"],
                        "verdict": verdict,
                        "evidence": format!("fake evidence for finding {}", f["id"]),
                    })
                })
                .collect();
            json!({ "results": results }).to_string()
        }
    };
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("verify json: {e}"))?;
    Ok(v.to_string())
}

/// The draft-text output, compact. A draft-text run is recognised by `drafts.json` in the
/// working directory. The canned text names the counts of the comments and findings in
/// that file; `PRR_FAKE_AI_DRAFT_FILE` replaces the whole output with its JSON.
fn draft_json(drafts: &str) -> Result<String, String> {
    let text = match std::env::var("PRR_FAKE_AI_DRAFT_FILE") {
        Ok(p) if !p.is_empty() => {
            std::fs::read_to_string(&p).map_err(|e| format!("draft file {p}: {e}"))?
        }
        _ => {
            let v: Value = serde_json::from_str(drafts).map_err(|e| format!("drafts.json: {e}"))?;
            let count = |k: &str| v[k].as_array().map_or(0, Vec::len);
            json!({
                "summary": format!(
                    "Fake summary: {} comment(s), {} accepted finding(s).",
                    count("comments"),
                    count("findings")
                )
            })
            .to_string()
        }
    };
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("draft json: {e}"))?;
    Ok(v.to_string())
}

/// The cluster-summary output, compact. A cluster-summary run is recognised by `cluster.json`
/// in the working directory. The canned text names the member count;
/// `PRR_FAKE_AI_CLUSTER_FILE` replaces the whole output with its JSON.
fn cluster_json(cluster: &str) -> Result<String, String> {
    let text = match std::env::var("PRR_FAKE_AI_CLUSTER_FILE") {
        Ok(p) if !p.is_empty() => {
            std::fs::read_to_string(&p).map_err(|e| format!("cluster file {p}: {e}"))?
        }
        _ => {
            let v: Value =
                serde_json::from_str(cluster).map_err(|e| format!("cluster.json: {e}"))?;
            let members = v["members"].as_array().cloned().unwrap_or_default();
            let differences: Vec<Value> = members
                .iter()
                .skip(1)
                .take(1)
                .map(|m| {
                    json!({
                        "pr": format!("{}#{}", m["repo"].as_str().unwrap_or(""), m["number"]),
                        "note": "Fake note: differs from the representative.",
                    })
                })
                .collect();
            json!({
                "summary": format!("Fake cluster summary: {} member(s).", members.len()),
                "differences": differences,
            })
            .to_string()
        }
    };
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("cluster json: {e}"))?;
    Ok(v.to_string())
}

/// The findings JSON, compact. `PRR_FAKE_AI_FINDINGS_FILE` replaces the canned one.
/// In a verify context it is the verify output instead, see [`verify_json`], in a
/// draft-text context the `{ summary }` object, see [`draft_json`], and in a cluster
/// context the cluster summary, see [`cluster_json`].
fn findings_json() -> Result<String, String> {
    if let Ok(list) = std::fs::read_to_string("findings.json") {
        return verify_json(&list);
    }
    if let Ok(cluster) = std::fs::read_to_string("cluster.json") {
        return cluster_json(&cluster);
    }
    if let Ok(drafts) = std::fs::read_to_string("drafts.json") {
        return draft_json(&drafts);
    }
    let text = match std::env::var("PRR_FAKE_AI_FINDINGS_FILE") {
        Ok(p) if !p.is_empty() => {
            std::fs::read_to_string(&p).map_err(|e| format!("findings file {p}: {e}"))?
        }
        _ => FINDINGS.to_string(),
    };
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("findings json: {e}"))?;
    Ok(v.to_string())
}

fn render(template: &str, session: &str) -> Result<String, String> {
    let mut out = template.replace("{{SESSION}}", session);
    if out.contains("{{FINDINGS") {
        let f = findings_json()?;
        out = out.replace(
            "\"{{FINDINGS_STR}}\"",
            &Value::String(f.clone()).to_string(),
        );
        out = out.replace("\"{{FINDINGS}}\"", &f);
    }
    Ok(out)
}

fn record(args: &[String], stdin: &str) {
    let Ok(path) = std::env::var("PRR_FAKE_AI_RECORD") else {
        return;
    };
    if path.is_empty() {
        return;
    }
    let mut env_names: Vec<String> = std::env::vars().map(|(k, _)| k).collect();
    env_names.sort();
    let line = json!({
        "argv": args,
        "stdin": stdin,
        "cwd": std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default(),
        "env_names": env_names,
    });
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{line}");
    }
}

fn read_stdin() -> String {
    let mut s = String::new();
    let _ = std::io::stdin().read_to_string(&mut s);
    s
}

fn flag_value<'a>(args: &'a [String], names: &[&str]) -> Option<&'a str> {
    args.iter()
        .position(|a| names.contains(&a.as_str()))
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// Entry point of both binaries; returns the exit code.
pub fn run(engine: Engine, args: Vec<String>) -> i32 {
    let first = args.first().map(String::as_str);
    let second = args.get(1).map(String::as_str);
    let is_run = match engine {
        Engine::Claude => args.iter().any(|a| a == "-p" || a == "--print"),
        Engine::Codex => first == Some("exec"),
    };
    let stdin = if is_run { read_stdin() } else { String::new() };
    record(&args, &stdin);

    if args.iter().any(|a| a == "--version" || a == "-V") && !is_run {
        println!(
            "{}",
            match engine {
                Engine::Claude => "2.1.339 (Claude Code)",
                Engine::Codex => "codex-cli 0.174.0",
            }
        );
        return 0;
    }
    let logged_in = !env_flag_false("PRR_FAKE_AI_LOGGED_IN");
    match (engine, first, second) {
        (Engine::Claude, Some("auth"), Some("status")) => {
            let v = if logged_in {
                json!({"loggedIn": true, "authMethod": "claude.ai", "apiProvider": "firstParty"})
            } else {
                json!({"loggedIn": false})
            };
            println!("{v}");
            return if logged_in { 0 } else { 1 };
        }
        (Engine::Codex, Some("login"), Some("status")) => {
            if logged_in {
                println!("Logged in using ChatGPT");
                return 0;
            }
            eprintln!("Not logged in");
            return 1;
        }
        (Engine::Codex, Some("debug"), Some("models")) => {
            let v = json!({"models": [
                {"slug": "gpt-6.2-sol", "display_name": "GPT-6.2-Sol", "description": "Fake default model", "visibility": "list"},
                {"slug": "gpt-6.2-mini", "display_name": "GPT-6.2-Mini", "description": "Fake small model", "visibility": "list"},
                {"slug": "gpt-5-hidden", "display_name": "GPT-5-Hidden", "description": "Not listed", "visibility": "hide"},
            ]});
            println!("{v}");
            return 0;
        }
        _ => {}
    }
    if !is_run {
        eprintln!("fake-{}: unsupported invocation: {args:?}", engine.name());
        return 2;
    }
    run_scenario(engine, &args)
}

fn run_scenario(engine: Engine, args: &[String]) -> i32 {
    // The scenario file is read on every run, so one test can switch scenarios without a restart.
    let from_file = std::env::var("PRR_FAKE_AI_SCENARIO_FILE")
        .ok()
        .filter(|p| !p.is_empty())
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let scenario = from_file
        .or_else(|| std::env::var("PRR_FAKE_AI_SCENARIO").ok())
        .unwrap_or_else(|| "ok".into());
    let (resume_id, default_session) = match engine {
        Engine::Claude => (
            flag_value(args, &["--resume", "-r"]).map(str::to_owned),
            CLAUDE_SESSION,
        ),
        Engine::Codex => (
            (args.get(1).map(String::as_str) == Some("resume"))
                .then(|| args.get(2).cloned())
                .flatten(),
            CODEX_SESSION,
        ),
    };
    let resumed = resume_id.is_some();
    let session = resume_id.unwrap_or_else(|| default_session.to_string());

    // A verify run (it has `findings.json` in its working directory) waits while the gate exists.
    if let Ok(gate) = std::env::var("PRR_FAKE_AI_VERIFY_GATE")
        && !gate.is_empty()
        && std::path::Path::new("findings.json").exists()
    {
        for _ in 0..3000 {
            if !std::path::Path::new(&gate).exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    // A review run (none of the marker files in its working directory) waits while its gate exists.
    if let Ok(gate) = std::env::var("PRR_FAKE_AI_REVIEW_GATE")
        && !gate.is_empty()
        && ["findings.json", "drafts.json", "cluster.json"]
            .iter()
            .all(|f| !std::path::Path::new(f).exists())
    {
        for _ in 0..3000 {
            if !std::path::Path::new(&gate).exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    let file = match scenario.as_str() {
        "ok" | "secrets" => "ok",
        "findings" => "findings",
        "invalid-then-fixed" if resumed => "findings",
        "invalid-then-fixed" | "invalid-twice" => "invalid",
        "limit" => "limit",
        "auth" => "auth",
        "slow" => "slow",
        "crash" => {
            eprintln!("fake-{}: crashed on purpose", engine.name());
            return 3;
        }
        other => {
            eprintln!("fake-{}: unknown scenario {other:?}", engine.name());
            return 2;
        }
    };
    let Some(template) = fixture(engine, file) else {
        eprintln!("fake-{}: no fixture {file}", engine.name());
        return 2;
    };
    let text = match render(template, &session) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("fake-{}: {e}", engine.name());
            return 2;
        }
    };

    let mut last_message: Option<String> = None;
    let mut out = std::io::stdout().lock();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        if let Ok(v) = serde_json::from_str::<Value>(line)
            && v["item"]["type"] == "agent_message"
            && let Some(t) = v["item"]["text"].as_str()
        {
            last_message = Some(t.to_string());
        }
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }
    drop(out);

    if engine == Engine::Codex
        && scenario != "slow"
        && let Some(path) = flag_value(args, &["-o", "--output-last-message"])
        && let Some(msg) = last_message
        && let Err(e) = std::fs::write(PathBuf::from(path), msg)
    {
        eprintln!("fake-codex: cannot write {path}: {e}");
        return 1;
    }

    match scenario.as_str() {
        "slow" => slow(),
        "limit" | "auth" => 1,
        _ => 0,
    }
}

/// Sleep until killed. A child `sleep` in the same process group lets tests
/// check that a group kill leaves no orphan.
fn slow() -> ! {
    if let Ok(child) = std::process::Command::new("sleep").arg("600").spawn()
        && let Ok(path) = std::env::var("PRR_FAKE_AI_CHILD_PID_FILE")
    {
        let _ = std::fs::write(path, child.id().to_string());
    }
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
