//! Contract tests: each engine against its fake CLI (`fake-claude`, `fake-codex`).
//!
//! The fakes are built by `cargo build -p prr-testkit` and found next to the
//! test binary (`target/<profile>/`). The engines read `PRR_CLAUDE_BIN` /
//! `PRR_CODEX_BIN` and the fakes read `PRR_FAKE_AI_*` from the process env, so
//! the tests serialize on one lock and set the env while they hold it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::StreamExt;
use prr_ai::claude::ClaudeEngine;
use prr_ai::codex::CodexEngine;
use prr_ai::schema::{ReviewOutput, fix_json_message, review_schema};
use prr_ai::{Engine, EngineEvent, EngineId, EngineJob, ErrorKind, JobKind};
use serde_json::Value;
use tokio::sync::{Mutex, MutexGuard};
use tokio_util::sync::CancellationToken;

static LOCK: Mutex<()> = Mutex::const_new(());

/// Session ids the fakes use when not resuming (`crates/testkit/src/ai.rs`).
const CLAUDE_SESSION: &str = "11111111-1111-4111-8111-111111111111";
const CODEX_SESSION: &str = "22222222-2222-4222-8222-222222222222";

const ENGINES: [EngineId; 2] = [EngineId::ClaudeCode, EngineId::Codex];

fn engine(id: EngineId) -> Box<dyn Engine> {
    match id {
        EngineId::ClaudeCode => Box::new(ClaudeEngine::new()),
        EngineId::Codex => Box::new(CodexEngine::new()),
    }
}

fn default_session(id: EngineId) -> &'static str {
    match id {
        EngineId::ClaudeCode => CLAUDE_SESSION,
        EngineId::Codex => CODEX_SESSION,
    }
}

/// `target/<profile>/<name>`: the nearest directory above the test binary that
/// holds it (works for the `deps/` layout and for a split build dir).
fn fake_bin(id: EngineId) -> PathBuf {
    let name = match id {
        EngineId::ClaudeCode => "fake-claude",
        EngineId::Codex => "fake-codex",
    };
    let exe = std::env::current_exe().unwrap();
    exe.ancestors()
        .skip(1)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
        .unwrap_or_else(|| {
            panic!("{name} not found above {exe:?}: run `cargo build -p prr-testkit`")
        })
}

/// Env and temp dir of one test. Holds the global lock until dropped.
struct Fx {
    _guard: MutexGuard<'static, ()>,
    dir: tempfile::TempDir,
}

impl Fx {
    async fn new(id: EngineId, scenario: &str) -> Fx {
        let guard = LOCK.lock().await;
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: every test in this file holds LOCK while it touches the env,
        // and no other thread of this process reads it meanwhile.
        unsafe {
            std::env::set_var(
                EngineId::ClaudeCode.bin_env(),
                fake_bin(EngineId::ClaudeCode),
            );
            std::env::set_var(EngineId::Codex.bin_env(), fake_bin(EngineId::Codex));
            std::env::set_var("PRR_FAKE_AI_SCENARIO", scenario);
            std::env::set_var("PRR_FAKE_AI_RECORD", dir.path().join("record.jsonl"));
            std::env::set_var("PRR_FAKE_AI_CHILD_PID_FILE", dir.path().join("child.pid"));
            std::env::remove_var("PRR_FAKE_AI_LOGGED_IN");
            std::env::remove_var("PRR_FAKE_AI_FINDINGS_FILE");
            // Names the child must never see.
            std::env::set_var("GITHUB_TOKEN", "ghp_contract_test");
            std::env::set_var("GH_TOKEN", "ghp_contract_test");
            std::env::set_var("BITBUCKET_TOKEN", "bb_contract_test");
            std::env::set_var("PRR_GITHUB_TOKEN", "ghp_contract_test");
            std::env::set_var("CLAUDECODE", "1");
        }
        let _ = id;
        std::fs::create_dir_all(dir.path().join("work")).unwrap();
        Fx { _guard: guard, dir }
    }

    fn job(&self, schema: bool) -> EngineJob {
        EngineJob {
            kind: JobKind::Review,
            workdir: self.dir.path().join("work"),
            private_dir: self.dir.path().join("priv"),
            prompt: "review this".into(),
            output_schema: schema.then(review_schema),
            model: None,
            max_turns: 5,
            timeout: Duration::from_secs(30),
            strict_mcp: true,
            resume_session: None,
        }
    }

    /// One JSON object per fake invocation.
    fn records(&self) -> Vec<Value> {
        let text =
            std::fs::read_to_string(self.dir.path().join("record.jsonl")).unwrap_or_default();
        text.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn child_pid_file(&self) -> PathBuf {
        self.dir.path().join("child.pid")
    }
}

fn argv(rec: &Value) -> Vec<String> {
    rec["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_string())
        .collect()
}

async fn run_all(e: &dyn Engine, job: EngineJob) -> Vec<EngineEvent> {
    e.run(job, CancellationToken::new()).collect().await
}

fn last_error(events: &[EngineEvent]) -> (ErrorKind, Option<jiff::Timestamp>) {
    match events.last() {
        Some(EngineEvent::Error {
            kind, resets_at, ..
        }) => (*kind, *resets_at),
        other => panic!("expected a final Error, got {other:?}"),
    }
}

fn final_result(events: &[EngineEvent]) -> (Option<Value>, Option<String>) {
    match events.last() {
        Some(EngineEvent::Result {
            output, session_id, ..
        }) => (output.clone(), session_id.clone()),
        other => panic!("expected a final Result, got {other:?}"),
    }
}

/// A single terminal event, always last.
fn assert_one_terminal(events: &[EngineEvent]) {
    let n = events
        .iter()
        .filter(|e| matches!(e, EngineEvent::Result { .. } | EngineEvent::Error { .. }))
        .count();
    assert_eq!(n, 1, "{events:?}");
    assert!(matches!(
        events.last(),
        Some(EngineEvent::Result { .. } | EngineEvent::Error { .. })
    ));
}

#[tokio::test]
async fn review_ok_with_schema_gives_structured_output() {
    for id in ENGINES {
        let fx = Fx::new(id, "findings").await;
        let events = run_all(engine(id).as_ref(), fx.job(true)).await;
        assert_one_terminal(&events);
        let (output, session) = final_result(&events);
        let review: ReviewOutput = serde_json::from_value(output.expect("output")).unwrap();
        assert_eq!(review.findings.len(), 3, "{id:?}");
        assert!(review.summary.starts_with("Fake review"));
        assert_eq!(session.as_deref(), Some(default_session(id)));
        // Tool use shows up as events before the result.
        assert!(
            events.iter().any(|e| matches!(e, EngineEvent::Tool { .. })),
            "{id:?}: no tool event"
        );
        let recs = fx.records();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0]["stdin"], "review this");
    }
}

#[tokio::test]
async fn review_ok_without_schema_gives_text() {
    for id in ENGINES {
        let fx = Fx::new(id, "ok").await;
        let events = run_all(engine(id).as_ref(), fx.job(false)).await;
        assert_one_terminal(&events);
        match events.last().unwrap() {
            EngineEvent::Result { output, text, .. } => {
                assert!(output.is_none());
                assert!(text.starts_with("Fake answer"), "{id:?}: {text}");
            }
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test]
async fn schema_retry_invalid_then_fixed() {
    for id in ENGINES {
        let fx = Fx::new(id, "invalid-then-fixed").await;
        let e = engine(id);

        // First run: the output does not match the review schema.
        let first = run_all(e.as_ref(), fx.job(true)).await;
        assert_one_terminal(&first);
        let (serde_error, session) = match id {
            // Claude returns the (wrong-shaped) structured output; serde rejects it.
            EngineId::ClaudeCode => {
                let (output, session) = final_result(&first);
                let err = serde_json::from_value::<ReviewOutput>(output.expect("output"))
                    .expect_err("invalid output must not parse");
                (err.to_string(), session.expect("session"))
            }
            // Codex wrote a file that is not JSON; the engine reports it itself.
            // The error carries no session id, so use the fake's fixed one.
            EngineId::Codex => {
                let (kind, _) = last_error(&first);
                assert_eq!(kind, ErrorKind::InvalidOutput);
                ("not valid JSON".to_string(), CODEX_SESSION.to_string())
            }
        };

        // Second run: resume the session with the fix message.
        let fix = fix_json_message(&serde_error);
        let mut job = fx.job(true);
        job.prompt = fix.clone();
        job.resume_session = Some(session.clone());
        let second = run_all(e.as_ref(), job).await;
        assert_one_terminal(&second);
        let (output, resumed) = final_result(&second);
        let review: ReviewOutput = serde_json::from_value(output.expect("output")).unwrap();
        assert_eq!(review.findings.len(), 3);
        assert_eq!(resumed.as_deref(), Some(session.as_str()));

        let recs = fx.records();
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[1]["stdin"], fix.as_str());
        let a = argv(&recs[1]);
        match id {
            EngineId::ClaudeCode => {
                let i = a.iter().position(|x| x == "--resume").expect("--resume");
                assert_eq!(a[i + 1], session);
            }
            EngineId::Codex => assert_eq!(a[..3], ["exec", "resume", session.as_str()]),
        }
    }
}

#[tokio::test]
async fn invalid_twice_stays_invalid() {
    for id in ENGINES {
        let fx = Fx::new(id, "invalid-twice").await;
        let e = engine(id);
        for resume in [None, Some(default_session(id).to_string())] {
            let mut job = fx.job(true);
            job.resume_session = resume;
            let events = run_all(e.as_ref(), job).await;
            assert_one_terminal(&events);
            let bad = match events.last().unwrap() {
                EngineEvent::Error { kind, .. } => *kind == ErrorKind::InvalidOutput,
                EngineEvent::Result { output, .. } => output
                    .clone()
                    .is_none_or(|v| serde_json::from_value::<ReviewOutput>(v).is_err()),
                other => panic!("{other:?}"),
            };
            assert!(bad, "{id:?}: output should stay invalid");
        }
    }
}

#[tokio::test]
async fn limit_gives_limit_error() {
    for id in ENGINES {
        let fx = Fx::new(id, "limit").await;
        let events = run_all(engine(id).as_ref(), fx.job(true)).await;
        assert_one_terminal(&events);
        let (kind, resets_at) = last_error(&events);
        assert_eq!(kind, ErrorKind::Limit, "{id:?}");
        if id == EngineId::ClaudeCode {
            // The rate_limit_event carries `resetsAt` (epoch seconds).
            assert_eq!(resets_at.map(|t| t.as_second()), Some(4_070_908_800));
        }
        if let Some(t) = resets_at {
            assert!(t.as_second() > 0, "{id:?}: {t}");
        }
    }
}

#[tokio::test]
async fn auth_failure_gives_auth_error() {
    for id in ENGINES {
        let fx = Fx::new(id, "auth").await;
        let events = run_all(engine(id).as_ref(), fx.job(false)).await;
        assert_one_terminal(&events);
        assert_eq!(last_error(&events).0, ErrorKind::Auth, "{id:?}");
    }
}

#[tokio::test]
async fn crash_gives_process_error() {
    for id in ENGINES {
        let fx = Fx::new(id, "crash").await;
        let events = run_all(engine(id).as_ref(), fx.job(false)).await;
        assert_one_terminal(&events);
        assert_eq!(last_error(&events).0, ErrorKind::Process, "{id:?}");
    }
}

/// Wait until the slow fake has spawned its child; return the child's pid.
async fn wait_child_pid(fx: &Fx) -> libc::pid_t {
    let path = fx.child_pid_file();
    for _ in 0..200 {
        if let Ok(s) = std::fs::read_to_string(&path)
            && let Ok(pid) = s.trim().parse()
        {
            return pid;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the fake never wrote {path:?}");
}

fn alive(pid: libc::pid_t) -> bool {
    // SAFETY: signal 0 only checks existence.
    if unsafe { libc::kill(pid, 0) } != 0 {
        return false;
    }
    // A zombie still answers kill(0); treat it as gone.
    match std::fs::read_to_string(Path::new("/proc").join(pid.to_string()).join("stat")) {
        Ok(s) => !s.contains(") Z"),
        Err(_) => true,
    }
}

async fn assert_gone(pid: libc::pid_t) {
    for _ in 0..100 {
        if !alive(pid) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("process {pid} still running");
}

#[tokio::test]
async fn cancel_kills_the_process_group() {
    for id in ENGINES {
        let fx = Fx::new(id, "slow").await;
        let cancel = CancellationToken::new();
        let mut stream = engine(id).run(fx.job(false), cancel.clone());

        let pid = wait_child_pid(&fx).await;
        assert!(alive(pid), "{id:?}: child should run before the cancel");
        cancel.cancel();

        let mut events = Vec::new();
        let drained = tokio::time::timeout(Duration::from_secs(15), async {
            while let Some(ev) = stream.next().await {
                events.push(ev);
            }
        })
        .await;
        assert!(drained.is_ok(), "{id:?}: stream did not end after cancel");
        assert_one_terminal(&events);
        assert_eq!(last_error(&events).0, ErrorKind::Cancelled, "{id:?}");
        assert_gone(pid).await;
    }
}

#[tokio::test]
async fn timeout_gives_timeout_error_and_kills_the_group() {
    for id in ENGINES {
        let fx = Fx::new(id, "slow").await;
        let mut job = fx.job(false);
        job.timeout = Duration::from_millis(1500);
        let events = run_all(engine(id).as_ref(), job).await;
        assert_one_terminal(&events);
        assert_eq!(last_error(&events).0, ErrorKind::Timeout, "{id:?}");
        let pid = wait_child_pid(&fx).await;
        assert_gone(pid).await;
    }
}

#[tokio::test]
async fn resume_keeps_the_session_id() {
    for id in ENGINES {
        let fx = Fx::new(id, "ok").await;
        let mut job = fx.job(false);
        job.kind = JobKind::Chat;
        job.resume_session = Some("33333333-3333-4333-8333-333333333333".into());
        let events = run_all(engine(id).as_ref(), job).await;
        let (_, session) = final_result(&events);
        assert_eq!(
            session.as_deref(),
            Some("33333333-3333-4333-8333-333333333333"),
            "{id:?}"
        );
    }
}

#[tokio::test]
async fn detect_logged_in_logged_out_and_missing() {
    for id in ENGINES {
        let fx = Fx::new(id, "ok").await;
        let d = engine(id).detect().await;
        assert!(d.installed && d.logged_in, "{id:?}: {d:?}");
        let want = match id {
            EngineId::ClaudeCode => "2.1.339",
            EngineId::Codex => "0.174.0",
        };
        assert_eq!(d.version.as_deref(), Some(want));

        // SAFETY: LOCK is held by `fx`.
        unsafe { std::env::set_var("PRR_FAKE_AI_LOGGED_IN", "false") };
        let d = engine(id).detect().await;
        assert!(d.installed && !d.logged_in, "{id:?}: {d:?}");
        assert!(d.version.is_some());
        unsafe { std::env::remove_var("PRR_FAKE_AI_LOGGED_IN") };

        unsafe { std::env::set_var(id.bin_env(), fx.dir.path().join("nonexistent")) };
        let d = engine(id).detect().await;
        assert!(
            !d.installed && !d.logged_in && d.version.is_none(),
            "{id:?}: {d:?}"
        );
    }
}

#[tokio::test]
async fn missing_binary_gives_missing_error() {
    for id in ENGINES {
        let fx = Fx::new(id, "ok").await;
        // SAFETY: LOCK is held by `fx`.
        unsafe { std::env::set_var(id.bin_env(), fx.dir.path().join("nonexistent")) };
        let events = run_all(engine(id).as_ref(), fx.job(false)).await;
        assert_one_terminal(&events);
        assert_eq!(last_error(&events).0, ErrorKind::Missing, "{id:?}");
    }
}

#[tokio::test]
async fn models_codex_lists_visible_models_and_claude_is_fixed() {
    let fx = Fx::new(EngineId::Codex, "ok").await;
    let codex: Vec<(Option<String>, String)> = engine(EngineId::Codex)
        .models()
        .await
        .into_iter()
        .map(|m| (m.value, m.label))
        .collect();
    assert_eq!(
        codex,
        [
            (None, "Default".to_string()),
            (Some("gpt-6.2-sol".into()), "GPT-6.2-Sol".to_string()),
            (Some("gpt-6.2-mini".into()), "GPT-6.2-Mini".to_string()),
        ]
    );

    let claude: Vec<Option<String>> = engine(EngineId::ClaudeCode)
        .models()
        .await
        .into_iter()
        .map(|m| m.value)
        .collect();
    assert_eq!(
        claude,
        [
            None,
            Some("fable".into()),
            Some("opus".into()),
            Some("sonnet".into()),
            Some("haiku".into()),
        ]
    );
    // The claude list needs no binary; no fake was started for it.
    assert_eq!(fx.records().len(), 1, "only `debug models` ran");
}

#[tokio::test]
async fn codex_models_fall_back_to_default_when_the_binary_is_missing() {
    let fx = Fx::new(EngineId::Codex, "ok").await;
    // SAFETY: LOCK is held by `fx`.
    unsafe { std::env::set_var(EngineId::Codex.bin_env(), fx.dir.path().join("nonexistent")) };
    let models = engine(EngineId::Codex).models().await;
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].value, None);
}

#[tokio::test]
async fn claude_strict_mcp_flag_follows_the_job() {
    let fx = Fx::new(EngineId::ClaudeCode, "ok").await;
    let e = engine(EngineId::ClaudeCode);
    for strict in [true, false] {
        let mut job = fx.job(false);
        job.strict_mcp = strict;
        let events = run_all(e.as_ref(), job).await;
        assert!(matches!(events.last(), Some(EngineEvent::Result { .. })));
    }
    let recs = fx.records();
    assert_eq!(recs.len(), 2);
    assert!(argv(&recs[0]).iter().any(|a| a == "--strict-mcp-config"));
    assert!(!argv(&recs[1]).iter().any(|a| a == "--strict-mcp-config"));
    for r in &recs {
        let a = argv(r);
        assert!(!a.iter().any(|x| x == "--bare"));
        assert!(!a.iter().any(|x| x == "--sandbox"));
    }
}

#[tokio::test]
async fn codex_argv_has_no_sandbox_and_no_strict_mcp() {
    let fx = Fx::new(EngineId::Codex, "ok").await;
    let events = run_all(engine(EngineId::Codex).as_ref(), fx.job(false)).await;
    assert!(matches!(events.last(), Some(EngineEvent::Result { .. })));
    let a = argv(&fx.records()[0]);
    assert_eq!(a[0], "exec");
    assert!(
        !a.iter()
            .any(|x| x == "--sandbox" || x == "--strict-mcp-config")
    );
}

#[tokio::test]
async fn child_env_has_no_forge_tokens_and_no_claudecode() {
    for id in ENGINES {
        let fx = Fx::new(id, "ok").await;
        let events = run_all(engine(id).as_ref(), fx.job(false)).await;
        assert!(matches!(events.last(), Some(EngineEvent::Result { .. })));
        let recs = fx.records();
        let names: Vec<&str> = recs[0]["env_names"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap())
            .collect();
        for bad in [
            "GITHUB_TOKEN",
            "GH_TOKEN",
            "BITBUCKET_TOKEN",
            "PRR_GITHUB_TOKEN",
            "CLAUDECODE",
        ] {
            assert!(!names.contains(&bad), "{id:?}: {bad} leaked: {names:?}");
        }
        assert!(
            !names.iter().any(|n| n.contains("TOKEN")),
            "{id:?}: {names:?}"
        );
        // The test-only scenario variables do pass.
        assert!(names.contains(&"PRR_FAKE_AI_RECORD"), "{names:?}");
        // The run's cwd is the context dir.
        let cwd = std::fs::canonicalize(recs[0]["cwd"].as_str().unwrap()).unwrap();
        assert_eq!(
            cwd,
            std::fs::canonicalize(fx.dir.path().join("work")).unwrap()
        );
    }
}
