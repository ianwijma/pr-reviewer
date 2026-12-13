//! Claude Code engine (M5 spec 5.2).
//!
//! `claude -p --output-format stream-json --verbose` with a read-only tool set,
//! the prompt on stdin and the context dir as cwd. The settings file is a copy
//! of the spike file, written into the run's private dir at run time.

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use jiff::Timestamp;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::Engine;
use crate::detect::{TtlCache, detect_engine_with, engine_env, resolve_binary};
use crate::models::claude_models;
use crate::process::{Ending, ProcSpec, spawn};
use crate::types::{
    Detect, EngineEvent, EngineId, EngineJob, EngineSetup, ErrorKind, ModelOption, Usage,
};

/// The read-only settings, copied from `spikes/ai-cli/`.
pub const READONLY_SETTINGS: &str = include_str!("../assets/claude-readonly.settings.json");
/// File name inside the run's private dir.
pub const SETTINGS_FILE: &str = "claude-readonly.settings.json";

/// Claude Code.
#[derive(Default)]
pub struct ClaudeEngine {
    detect_cache: TtlCache<Detect>,
    setup: EngineSetup,
}

impl ClaudeEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// With the user's binary path and config folder (settings, spec 8).
    pub fn with_setup(setup: EngineSetup) -> Self {
        Self {
            detect_cache: TtlCache::new(),
            setup,
        }
    }
}

#[async_trait]
impl Engine for ClaudeEngine {
    fn id(&self) -> EngineId {
        EngineId::ClaudeCode
    }

    async fn detect(&self) -> Detect {
        if let Some(d) = self.detect_cache.get() {
            return d;
        }
        let d = detect_engine_with(EngineId::ClaudeCode, &self.setup).await;
        self.detect_cache.set(d.clone());
        d
    }

    async fn models(&self) -> Vec<ModelOption> {
        claude_models()
    }

    fn run(&self, job: EngineJob, cancel: CancellationToken) -> BoxStream<'static, EngineEvent> {
        let (tx, mut rx) = mpsc::channel::<EngineEvent>(64);
        tokio::spawn(run_job(self.setup.clone(), job, cancel, tx));
        futures_util::stream::poll_fn(move |cx| rx.poll_recv(cx)).boxed()
    }
}

/// Exact argv (without the program) of spec 5.2.
pub fn build_args(job: &EngineJob, settings_path: &Path) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--setting-sources",
        "",
    ]
    .map(String::from)
    .to_vec();
    if job.strict_mcp {
        a.push("--strict-mcp-config".into());
    }
    a.push("--settings".into());
    a.push(settings_path.to_string_lossy().into_owned());
    a.extend(
        [
            "--tools",
            "Read,Grep,Glob",
            "--allowedTools",
            "Read(./**)",
            "Grep(./**)",
            "Glob(./**)",
            "--max-turns",
        ]
        .map(String::from),
    );
    a.push(job.max_turns.to_string());
    if let Some(m) = &job.model {
        a.push("--model".into());
        a.push(m.clone());
    }
    if let Some(s) = &job.output_schema {
        a.push("--json-schema".into());
        a.push(s.to_string());
    }
    if let Some(id) = &job.resume_session {
        a.push("--resume".into());
        a.push(id.clone());
    }
    a
}

/// What the parser remembers between lines.
#[derive(Debug, Clone, Default)]
pub struct ParseState {
    /// A schema was given: `structured_output` is required.
    pub want_schema: bool,
    pub session_id: Option<String>,
    /// A `rate_limit_event` with `status != "allowed"` was seen.
    pub limit_seen: bool,
    pub limit_resets_at: Option<Timestamp>,
    /// A `Result` or `Error` was produced.
    pub terminal: bool,
}

impl ParseState {
    pub fn new(want_schema: bool) -> Self {
        Self {
            want_schema,
            ..Self::default()
        }
    }
}

fn ts_from_epoch(v: &Value) -> Option<Timestamp> {
    let n = v.as_i64()?;
    if n > 100_000_000_000 {
        Timestamp::from_millisecond(n).ok()
    } else {
        Timestamp::from_second(n).ok()
    }
}

fn tool_detail(input: &Value) -> String {
    ["pattern", "file_path", "path"]
        .iter()
        .find_map(|k| input.get(*k).and_then(Value::as_str))
        .unwrap_or_default()
        .to_string()
}

/// Parse one stdout line into zero or more events. Unknown or broken lines give none.
pub fn parse_line(line: &str, state: &mut ParseState) -> Vec<EngineEvent> {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    if state.terminal {
        return Vec::new();
    }
    let str_of = |key: &str| v.get(key).and_then(Value::as_str);
    match str_of("type") {
        Some("system") => match str_of("subtype") {
            Some("init") => {
                if let Some(id) = str_of("session_id") {
                    state.session_id = Some(id.to_string());
                }
                Vec::new()
            }
            Some("permission_denied") => vec![EngineEvent::Denied {
                tool: str_of("tool_name").unwrap_or_default().to_string(),
                message: str_of("message").unwrap_or_default().to_string(),
            }],
            Some("api_retry") if str_of("error") == Some("rate_limit") => {
                vec![EngineEvent::RateInfo {
                    status: "rate_limit".to_string(),
                    resets_at: None,
                    utilization: None,
                }]
            }
            _ => Vec::new(),
        },
        Some("assistant") => parse_assistant(&v),
        Some("rate_limit_event") => parse_rate_limit(&v, state),
        Some("result") => parse_result(&v, state),
        _ => Vec::new(),
    }
}

fn parse_assistant(v: &Value) -> Vec<EngineEvent> {
    let Some(blocks) = v.pointer("/message/content").and_then(Value::as_array) else {
        return Vec::new();
    };
    blocks
        .iter()
        .filter_map(|b| match b.get("type").and_then(Value::as_str)? {
            "text" => {
                let t = b.get("text").and_then(Value::as_str)?;
                (!t.is_empty()).then(|| EngineEvent::Text {
                    delta: t.to_string(),
                })
            }
            "tool_use" => Some(EngineEvent::Tool {
                name: b
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                detail: b.get("input").map(tool_detail).unwrap_or_default(),
            }),
            _ => None,
        })
        .collect()
}

fn parse_rate_limit(v: &Value, state: &mut ParseState) -> Vec<EngineEvent> {
    let Some(info) = v.get("rate_limit_info") else {
        return Vec::new();
    };
    let status = info
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("allowed")
        .to_string();
    let resets_at = info.get("resetsAt").and_then(ts_from_epoch);
    let window = info
        .get("rateLimitType")
        .and_then(Value::as_str)
        .and_then(|t| info.pointer(&format!("/unifiedWindows/{t}")));
    let utilization = window
        .and_then(|w| w.get("utilization"))
        .or_else(|| info.get("utilization"))
        .and_then(Value::as_f64);
    if status != "allowed" {
        state.limit_seen = true;
        state.limit_resets_at = resets_at;
    }
    vec![EngineEvent::RateInfo {
        status,
        resets_at,
        utilization,
    }]
}

fn parse_usage(u: &Value) -> Usage {
    let n = |k: &str| u.get(k).and_then(Value::as_i64);
    Usage {
        input: n("input_tokens"),
        output: n("output_tokens"),
        cache_read: n("cache_read_input_tokens"),
        cache_write: n("cache_creation_input_tokens"),
    }
}

fn error_event(
    kind: ErrorKind,
    message: String,
    resets_at: Option<Timestamp>,
    state: &mut ParseState,
) -> Vec<EngineEvent> {
    state.terminal = true;
    vec![EngineEvent::Error {
        kind,
        message,
        retryable: matches!(kind, ErrorKind::Limit),
        resets_at,
    }]
}

/// Classify the text of a failed result.
fn classify_failure(text: &str, state: &ParseState) -> ErrorKind {
    let t = text.to_lowercase();
    if state.limit_seen
        || [
            "hit your",
            "usage limit",
            "rate limit",
            "limit reached",
            "429",
        ]
        .iter()
        .any(|p| t.contains(p))
    {
        ErrorKind::Limit
    } else if [
        "not logged in",
        "/login",
        "invalid api key",
        "authentication",
        "401",
        "unauthorized",
    ]
    .iter()
    .any(|p| t.contains(p))
    {
        ErrorKind::Auth
    } else {
        ErrorKind::Process
    }
}

fn parse_result(v: &Value, state: &mut ParseState) -> Vec<EngineEvent> {
    let text = v
        .get("result")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let session_id = v
        .get("session_id")
        .and_then(Value::as_str)
        .map(String::from)
        .or_else(|| state.session_id.clone());
    if v.get("is_error").and_then(Value::as_bool) == Some(true) {
        let kind = classify_failure(&text, state);
        let resets = if kind == ErrorKind::Limit {
            state.limit_resets_at
        } else {
            None
        };
        let message = if text.is_empty() {
            "Claude Code reported an error".to_string()
        } else {
            text
        };
        return error_event(kind, message, resets, state);
    }
    let output = v.get("structured_output").filter(|o| !o.is_null()).cloned();
    // A missing structured output is not an engine error: the result carries the
    // session id so the server can resume once and ask for valid JSON.
    state.terminal = true;
    vec![EngineEvent::Result {
        output,
        text,
        session_id,
        usage: v.get("usage").map(parse_usage),
        cost_usd: v.get("total_cost_usd").and_then(Value::as_f64),
    }]
}

fn failure(kind: ErrorKind, message: impl Into<String>) -> EngineEvent {
    EngineEvent::Error {
        kind,
        message: message.into(),
        retryable: false,
        resets_at: None,
    }
}

async fn run_job(
    setup: EngineSetup,
    job: EngineJob,
    cancel: CancellationToken,
    tx: mpsc::Sender<EngineEvent>,
) {
    let Some(bin) = resolve_binary(EngineId::ClaudeCode, &setup) else {
        let _ = tx
            .send(failure(ErrorKind::Missing, "Claude Code is not installed"))
            .await;
        return;
    };
    let env = match engine_env(EngineId::ClaudeCode, &setup) {
        Ok(env) => env,
        Err(e) => {
            let _ = tx.send(failure(ErrorKind::Process, e)).await;
            return;
        }
    };
    let settings: PathBuf = job.private_dir.join(SETTINGS_FILE);
    let written = std::fs::create_dir_all(&job.private_dir)
        .and_then(|()| std::fs::write(&settings, READONLY_SETTINGS));
    if let Err(e) = written {
        let _ = tx
            .send(failure(
                ErrorKind::Process,
                format!("could not write the Claude settings file: {e}"),
            ))
            .await;
        return;
    }
    let mut spec = ProcSpec::new(&bin, job.timeout).args(build_args(&job, &settings));
    spec.cwd = Some(job.workdir.clone());
    spec.stdin = Some(job.prompt.clone().into_bytes());
    spec.env = env;

    let run_cancel = cancel.child_token();
    let mut handle = match spawn(spec, run_cancel.clone()) {
        Ok(h) => h,
        Err(e) => {
            let kind = if e.kind() == std::io::ErrorKind::NotFound {
                ErrorKind::Missing
            } else {
                ErrorKind::Process
            };
            let _ = tx
                .send(failure(kind, format!("could not start Claude Code: {e}")))
                .await;
            return;
        }
    };

    let mut state = ParseState::new(job.output_schema.is_some());
    while let Some(line) = handle.lines.recv().await {
        for ev in parse_line(&line, &mut state) {
            if tx.send(ev).await.is_err() {
                // Consumer gone: stop the child.
                run_cancel.cancel();
                let _ = handle.finish().await;
                return;
            }
        }
    }
    let outcome = handle.finish().await;
    if state.terminal {
        return;
    }
    let tail = outcome.stderr_tail.trim();
    let ev = match outcome.ending {
        Ending::TimedOut => failure(ErrorKind::Timeout, "Claude Code timed out"),
        Ending::Cancelled => failure(ErrorKind::Cancelled, "cancelled"),
        Ending::Exited(code) => {
            let msg = if tail.is_empty() {
                format!("Claude Code ended without a result (exit {code:?})")
            } else {
                tail.to_string()
            };
            let kind = classify_failure(&msg, &state);
            EngineEvent::Error {
                kind,
                message: msg,
                retryable: kind == ErrorKind::Limit,
                resets_at: if kind == ErrorKind::Limit {
                    state.limit_resets_at
                } else {
                    None
                },
            }
        }
    };
    let _ = tx.send(ev).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    fn job() -> EngineJob {
        EngineJob {
            kind: crate::types::JobKind::Review,
            workdir: PathBuf::from("/ctx"),
            private_dir: PathBuf::from("/priv"),
            prompt: "p".into(),
            output_schema: None,
            model: None,
            max_turns: 60,
            timeout: Duration::from_secs(60),
            strict_mcp: true,
            resume_session: None,
        }
    }

    const SETTINGS: &str = "/priv/claude-readonly.settings.json";

    fn args(j: &EngineJob) -> Vec<String> {
        build_args(j, Path::new(SETTINGS))
    }

    #[test]
    fn argv_exact_with_strict_mcp() {
        let expected: Vec<&str> = vec![
            "-p",
            "--output-format",
            "stream-json",
            "--verbose",
            "--setting-sources",
            "",
            "--strict-mcp-config",
            "--settings",
            SETTINGS,
            "--tools",
            "Read,Grep,Glob",
            "--allowedTools",
            "Read(./**)",
            "Grep(./**)",
            "Glob(./**)",
            "--max-turns",
            "60",
        ];
        assert_eq!(args(&job()), expected);
    }

    #[test]
    fn argv_without_strict_mcp() {
        let mut j = job();
        j.strict_mcp = false;
        let a = args(&j);
        assert!(!a.iter().any(|x| x == "--strict-mcp-config"));
        assert_eq!(a.len(), 16);
    }

    #[test]
    fn argv_optional_flags_and_max_turns() {
        let mut j = job();
        j.max_turns = 30;
        j.model = Some("haiku".into());
        j.output_schema = Some(json!({"type": "object"}));
        j.resume_session = Some("sess-1".into());
        let a = args(&j);
        let expected = [
            "--max-turns",
            "30",
            "--model",
            "haiku",
            "--json-schema",
            "{\"type\":\"object\"}",
            "--resume",
            "sess-1",
        ];
        assert_eq!(a[a.len() - 8..], expected);
    }

    #[test]
    fn argv_never_bare_or_home() {
        let mut j = job();
        j.model = Some("opus".into());
        j.output_schema = Some(json!({"type": "object"}));
        for a in args(&j) {
            assert_ne!(a, "--bare");
            assert!(!a.contains("/home/"), "{a}");
            assert!(!a.contains('~'), "{a}");
            assert!(!a.contains("$HOME"), "{a}");
        }
    }

    #[test]
    fn settings_asset_is_readonly() {
        let v: Value = serde_json::from_str(READONLY_SETTINGS).unwrap();
        assert_eq!(v["permissions"]["defaultMode"], "dontAsk");
        assert!(
            v["permissions"]["deny"]
                .as_array()
                .unwrap()
                .contains(&json!("Bash"))
        );
    }

    fn parse(line: &str, st: &mut ParseState) -> Vec<EngineEvent> {
        parse_line(line, st)
    }

    #[test]
    fn init_keeps_session_id() {
        let mut st = ParseState::new(false);
        let ev = parse(
            r#"{"type":"system","subtype":"init","cwd":".","session_id":"abc","tools":["Read"]}"#,
            &mut st,
        );
        assert!(ev.is_empty());
        assert_eq!(st.session_id.as_deref(), Some("abc"));
    }

    #[test]
    fn text_and_tool_use() {
        let mut st = ParseState::new(false);
        let ev = parse(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"hi"},{"type":"tool_use","name":"Read","input":{"file_path":"./pr/diff.patch"}},{"type":"tool_use","name":"Grep","input":{"pattern":"foo","path":"./files"}},{"type":"thinking","thinking":"x"}]}}"#,
            &mut st,
        );
        assert_eq!(
            ev,
            vec![
                EngineEvent::Text { delta: "hi".into() },
                EngineEvent::Tool {
                    name: "Read".into(),
                    detail: "./pr/diff.patch".into()
                },
                EngineEvent::Tool {
                    name: "Grep".into(),
                    detail: "foo".into()
                },
            ]
        );
    }

    #[test]
    fn permission_denied() {
        let mut st = ParseState::new(false);
        let ev = parse(
            r#"{"type":"system","subtype":"permission_denied","tool_name":"Read","tool_use_id":"t1","decision_reason_type":"mode","message":"outside cwd"}"#,
            &mut st,
        );
        assert_eq!(
            ev,
            vec![EngineEvent::Denied {
                tool: "Read".into(),
                message: "outside cwd".into()
            }]
        );
    }

    #[test]
    fn rate_limit_allowed_and_rejected() {
        let mut st = ParseState::new(false);
        let ev = parse(
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","rateLimitType":"seven_day","unifiedWindows":{"seven_day":{"utilization":0.27,"status":"allowed"}}}}"#,
            &mut st,
        );
        assert_eq!(
            ev,
            vec![EngineEvent::RateInfo {
                status: "allowed".into(),
                resets_at: None,
                utilization: Some(0.27)
            }]
        );
        assert!(!st.limit_seen);
        let ev = parse(
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":4070908800,"rateLimitType":"five_hour","unifiedWindows":{"five_hour":{"utilization":1.0,"resetsAt":4070908800,"status":"rejected"}}}}"#,
            &mut st,
        );
        let EngineEvent::RateInfo {
            status,
            resets_at,
            utilization,
        } = &ev[0]
        else {
            panic!("{ev:?}")
        };
        assert_eq!(status, "rejected");
        assert_eq!(resets_at.unwrap().as_second(), 4_070_908_800);
        assert_eq!(*utilization, Some(1.0));
        assert!(st.limit_seen);
    }

    #[test]
    fn api_retry_rate_limit_only() {
        let mut st = ParseState::new(false);
        let ev = parse(
            r#"{"type":"system","subtype":"api_retry","error":"rate_limit","error_status":429,"retry_delay_ms":2000}"#,
            &mut st,
        );
        assert_eq!(ev.len(), 1);
        assert!(matches!(&ev[0], EngineEvent::RateInfo { status, .. } if status == "rate_limit"));
        let ev = parse(
            r#"{"type":"system","subtype":"api_retry","error":"server_error"}"#,
            &mut st,
        );
        assert!(ev.is_empty());
    }

    const RESULT_OK: &str = r#"{"type":"result","subtype":"success","is_error":false,"num_turns":2,"result":"done","total_cost_usd":0.01,"usage":{"input_tokens":10,"cache_creation_input_tokens":5,"cache_read_input_tokens":7,"output_tokens":20},"session_id":"s1"}"#;

    #[test]
    fn result_without_schema() {
        let mut st = ParseState::new(false);
        let ev = parse(RESULT_OK, &mut st);
        assert_eq!(
            ev,
            vec![EngineEvent::Result {
                output: None,
                text: "done".into(),
                session_id: Some("s1".into()),
                usage: Some(Usage {
                    input: Some(10),
                    output: Some(20),
                    cache_read: Some(7),
                    cache_write: Some(5)
                }),
                cost_usd: Some(0.01),
            }]
        );
        assert!(st.terminal);
    }

    #[test]
    fn result_with_structured_output() {
        let mut st = ParseState::new(true);
        let ev = parse(
            r#"{"type":"result","subtype":"success","is_error":false,"result":"","structured_output":{"summary":"s","findings":[]},"session_id":"s1"}"#,
            &mut st,
        );
        let EngineEvent::Result { output, .. } = &ev[0] else {
            panic!("{ev:?}")
        };
        assert_eq!(output.as_ref().unwrap()["summary"], "s");
    }

    #[test]
    fn schema_without_structured_output_is_a_result_without_output() {
        let mut st = ParseState::new(true);
        let ev = parse(RESULT_OK, &mut st);
        let EngineEvent::Result {
            output, session_id, ..
        } = &ev[0]
        else {
            panic!("{ev:?}")
        };
        assert!(output.is_none());
        assert!(session_id.is_some());
    }

    #[test]
    fn is_error_auth() {
        let mut st = ParseState::new(false);
        let ev = parse(
            r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in · Please run /login","session_id":"s"}"#,
            &mut st,
        );
        assert!(matches!(
            &ev[0],
            EngineEvent::Error {
                kind: ErrorKind::Auth,
                retryable: false,
                ..
            }
        ));
    }

    #[test]
    fn is_error_limit_carries_reset() {
        let mut st = ParseState::new(false);
        parse(
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":4070908800}}"#,
            &mut st,
        );
        let ev = parse(
            r#"{"type":"result","subtype":"success","is_error":true,"result":"You've hit your session limit · resets 9:20pm","session_id":"s"}"#,
            &mut st,
        );
        let EngineEvent::Error {
            kind,
            retryable,
            resets_at,
            ..
        } = &ev[0]
        else {
            panic!("{ev:?}")
        };
        assert_eq!(*kind, ErrorKind::Limit);
        assert!(*retryable);
        assert_eq!(resets_at.unwrap().as_second(), 4_070_908_800);
    }

    #[test]
    fn is_error_other_is_process() {
        let mut st = ParseState::new(false);
        let ev = parse(
            r#"{"type":"result","is_error":true,"result":"boom"}"#,
            &mut st,
        );
        assert!(matches!(
            &ev[0],
            EngineEvent::Error {
                kind: ErrorKind::Process,
                ..
            }
        ));
    }

    #[test]
    fn garbage_and_unknown_lines_are_ignored() {
        let mut st = ParseState::new(false);
        assert!(parse("not json", &mut st).is_empty());
        assert!(parse(r#"{"type":"user","message":{}}"#, &mut st).is_empty());
        assert!(parse(r#"{"type":"system","subtype":"thinking_tokens"}"#, &mut st).is_empty());
    }
}
