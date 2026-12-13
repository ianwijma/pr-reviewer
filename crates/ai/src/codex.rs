//! Codex engine (M5 spec 5.3): `codex exec --json` with a read-only permission
//! profile, prompt on stdin, JSONL events, structured output from the `-o` file.
//!
//! Not live-verified (decision 132): the event shapes follow the docs, the spike
//! (`docs/spikes/ai-cli.md`, A7.1) and the fixtures of `fake-codex`.

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use futures_util::stream::{BoxStream, StreamExt};
use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::Engine;
use crate::detect::{TtlCache, detect_engine_with, engine_env, resolve_binary};
use crate::models::{codex_models_with_env, fallback_models};
use crate::process::{Ending, ProcSpec, redact_home, spawn};
use crate::types::{
    Detect, EngineEvent, EngineId, EngineJob, EngineSetup, ErrorKind, ModelOption, Usage,
};

/// Profile template; the placeholder is resolved at run time.
pub const PROFILE_TEMPLATE: &str = include_str!("../assets/codex-readonly-profile.toml");
const PACKAGES_PLACEHOLDER: &str = "{{CODEX_PACKAGES_DIR}}";
const SCHEMA_FILE: &str = "codex-output-schema.json";
const OUTPUT_FILE: &str = "codex-last-message.json";

/// Files in the run's private dir for structured output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputFiles {
    pub schema: PathBuf,
    pub output: PathBuf,
}

impl OutputFiles {
    pub fn in_dir(private_dir: &Path) -> Self {
        Self {
            schema: private_dir.join(SCHEMA_FILE),
            output: private_dir.join(OUTPUT_FILE),
        }
    }
}

/// The permission profile read from the template, placeholders resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub default_permissions: String,
    pub extends: String,
    pub filesystem: Vec<(String, String)>,
}

/// Parse the template (a small TOML subset: `key = "value"` lines) and resolve
/// `{{CODEX_PACKAGES_DIR}}`.
pub fn resolve_profile(template: &str, packages_dir: &Path) -> Profile {
    let dir = packages_dir.to_string_lossy();
    let mut profile = Profile {
        default_permissions: String::new(),
        extends: String::new(),
        filesystem: Vec::new(),
    };
    let mut section = String::new();
    for line in template.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.to_string();
            continue;
        }
        let Some((k, v)) = line.split_once(" = ") else {
            continue;
        };
        let unquote = |s: &str| {
            s.trim()
                .trim_matches('"')
                .replace(PACKAGES_PLACEHOLDER, &dir)
        };
        let (k, v) = (unquote(k), unquote(v));
        match (section.as_str(), k.as_str()) {
            ("", "default_permissions") => profile.default_permissions = v,
            ("permissions.prr-ro", "extends") => profile.extends = v,
            ("permissions.prr-ro.filesystem", _) => profile.filesystem.push((k, v)),
            _ => {}
        }
    }
    profile
}

fn toml_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The `-c` override values (without the `-c` flags) of the read-only profile.
pub fn profile_overrides(packages_dir: &Path) -> Vec<String> {
    let p = resolve_profile(PROFILE_TEMPLATE, packages_dir);
    let fs: Vec<String> = p
        .filesystem
        .iter()
        .map(|(k, v)| format!("{}={}", toml_str(k), toml_str(v)))
        .collect();
    vec![
        "approval_policy=never".to_string(),
        format!("default_permissions={}", toml_str(&p.default_permissions)),
        format!("permissions.prr-ro.extends={}", toml_str(&p.extends)),
        format!("permissions.prr-ro.filesystem={{{}}}", fs.join(", ")),
    ]
}

/// Codex packages dir: the narrowest directory the binary needs. That is its own
/// canonical directory, widened to the parent of `bin/` only when that parent is the
/// Codex npm package: its `package.json` names `@openai/codex`, or the binary sits under
/// `node_modules`. Never widened to a home dir, and a plain `bin/` such as `~/.cargo/bin`
/// or `~/bin` never widens (a stray `package.json` or credentials live there).
/// `None` for a missing binary, and for a result that is `/`, the home dir or an ancestor of
/// it: the sandbox must not get read access to all of `$HOME`.
pub fn packages_dir(bin: &Path) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").and_then(|h| std::fs::canonicalize(h).ok());
    packages_dir_with(bin, home.as_deref())
}

fn packages_dir_with(bin: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let real = std::fs::canonicalize(bin).ok()?;
    let dir = real.parent()?;
    let too_broad = |d: &Path| d.parent().is_none() || home.is_some_and(|h| h.starts_with(d));
    if dir.file_name().is_some_and(|n| n == "bin")
        && let Some(parent) = dir.parent()
        && !too_broad(parent)
        && (real.components().any(|c| c.as_os_str() == "node_modules")
            || names_codex_package(&parent.join("package.json")))
    {
        return Some(parent.to_path_buf());
    }
    (!too_broad(dir)).then(|| dir.to_path_buf())
}

fn names_codex_package(package_json: &Path) -> bool {
    std::fs::read_to_string(package_json)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .is_some_and(|v| v.get("name").and_then(Value::as_str) == Some("@openai/codex"))
}

/// The argv (without the program) of spec 5.3. Never `--sandbox`, never `--trust`.
/// The prompt goes on stdin (`-`).
pub fn build_args(
    job: &EngineJob,
    packages_dir: &Path,
    files: Option<&OutputFiles>,
) -> Vec<String> {
    let mut a: Vec<String> = vec!["exec".into()];
    if let Some(id) = &job.resume_session {
        a.push("resume".into());
        a.push(id.clone());
    }
    a.push("--json".into());
    a.push("--ignore-user-config".into());
    if job.resume_session.is_none() {
        a.push("--skip-git-repo-check".into());
        a.push("-C".into());
        a.push(job.workdir.to_string_lossy().into_owned());
    }
    for o in profile_overrides(packages_dir) {
        a.push("-c".into());
        a.push(o);
    }
    if let Some(m) = job.model.as_deref().filter(|m| !m.is_empty()) {
        a.push("-m".into());
        a.push(m.to_string());
    }
    if let Some(f) = files {
        a.push("--output-schema".into());
        a.push(f.schema.to_string_lossy().into_owned());
        a.push("-o".into());
        a.push(f.output.to_string_lossy().into_owned());
    }
    a.push("-".into());
    a
}

/// One parsed JSONL line.
#[derive(Debug, Clone, PartialEq)]
pub enum Parsed {
    ThreadStarted(String),
    /// An `agent_message`.
    Message(String),
    Tool {
        name: String,
        detail: String,
    },
    Usage(Usage),
    /// An `error` event (may be a notice; fatal only with `TurnFailed` or a bad exit).
    Error(String),
    TurnFailed(String),
}

/// Parse one stdout line; `None` for lines that carry nothing we use.
pub fn parse_line(line: &str) -> Option<Parsed> {
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    let str_of = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    match v.get("type")?.as_str()? {
        "thread.started" => str_of(&v, "thread_id").map(Parsed::ThreadStarted),
        "item.completed" => parse_item(v.get("item")?),
        "turn.completed" => {
            let u = v.get("usage")?;
            let n = |k: &str| u.get(k).and_then(Value::as_i64);
            Some(Parsed::Usage(Usage {
                input: n("input_tokens"),
                output: n("output_tokens"),
                cache_read: n("cached_input_tokens"),
                cache_write: None,
            }))
        }
        "error" => Some(Parsed::Error(str_of(&v, "message").unwrap_or_default())),
        "turn.failed" => {
            let msg = v
                .get("error")
                .and_then(|e| str_of(e, "message"))
                .or_else(|| str_of(&v, "message"))
                .unwrap_or_default();
            Some(Parsed::TurnFailed(msg))
        }
        _ => None,
    }
}

fn parse_item(item: &Value) -> Option<Parsed> {
    let s = |k: &str| item.get(k).and_then(Value::as_str).unwrap_or_default();
    match item.get("type")?.as_str()? {
        "agent_message" => Some(Parsed::Message(s("text").to_string())),
        "command_execution" => Some(Parsed::Tool {
            name: "command".into(),
            detail: s("command").to_string(),
        }),
        "mcp_tool_call" => Some(Parsed::Tool {
            name: "mcp".into(),
            detail: format!("{}/{}", s("server"), s("tool")),
        }),
        "file_change" => {
            let paths: Vec<&str> = item
                .get("changes")
                .and_then(Value::as_array)
                .map(|c| {
                    c.iter()
                        .filter_map(|x| x.get("path").and_then(Value::as_str))
                        .collect()
                })
                .unwrap_or_default();
            Some(Parsed::Tool {
                name: "file".into(),
                detail: paths.join(", "),
            })
        }
        _ => None,
    }
}

/// True when the text reports a usage limit (case-insensitive; the apostrophe
/// in "You've" varies, so only the phrase is matched).
pub fn is_usage_limit(text: &str) -> bool {
    text.to_lowercase().contains("usage limit")
}

fn is_auth_problem(text: &str) -> bool {
    let t = text.to_lowercase();
    t.contains("not logged in") || t.contains("codex login") || t.contains("unauthorized")
}

/// Best-effort "try again at <time>" parse. Formats seen: `Dec 10th, 2026 9:20 PM`
/// and `9:20 PM` (no date: today in `tz`, or tomorrow when already past).
pub fn parse_try_again(text: &str, now: Timestamp, tz: &TimeZone) -> Option<Timestamp> {
    let lower = text.to_lowercase();
    let at = lower.find("try again at ")? + "try again at ".len();
    let rest = text[at..].trim().trim_end_matches(['.', ' ']);
    let toks: Vec<&str> = rest
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .collect();
    // Time is the last two tokens: `9:20 PM`.
    let n = toks.len();
    if n < 2 {
        return None;
    }
    let time = parse_time(toks[n - 2], toks[n - 1])?;
    let date_toks = &toks[..n - 2];
    let today = tz.to_datetime(now).date();
    let (date, explicit) = match date_toks {
        [] => (today, false),
        [mon, day] => (
            Date::new(today.year(), parse_month(mon)?, parse_day(day)?).ok()?,
            true,
        ),
        [mon, day, year] => (
            Date::new(year.parse().ok()?, parse_month(mon)?, parse_day(day)?).ok()?,
            true,
        ),
        _ => return None,
    };
    let ts = |d: Date| -> Option<Timestamp> {
        Some(tz.to_zoned(DateTime::from_parts(d, time)).ok()?.timestamp())
    };
    let t = ts(date)?;
    if !explicit && t <= now {
        return ts(date.tomorrow().ok()?);
    }
    Some(t)
}

fn parse_month(s: &str) -> Option<i8> {
    let l = s.to_lowercase();
    let l = l.get(..3)?;
    let i = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ]
    .iter()
    .position(|m| *m == l)?;
    i8::try_from(i + 1).ok()
}

fn parse_day(s: &str) -> Option<i8> {
    s.trim_end_matches(|c: char| c.is_ascii_alphabetic())
        .parse()
        .ok()
}

fn parse_time(hm: &str, ampm: &str) -> Option<Time> {
    let (h, m) = hm.split_once(':')?;
    let (h, m): (i8, i8) = (h.parse().ok()?, m.parse().ok()?);
    let h = match ampm.to_lowercase().as_str() {
        "am" if h == 12 => 0,
        "am" => h,
        "pm" if h == 12 => 12,
        "pm" => h.checked_add(12)?,
        _ => return None,
    };
    Time::new(h, m, 0, 0).ok()
}

fn error_event(kind: ErrorKind, message: String, resets_at: Option<Timestamp>) -> EngineEvent {
    let retryable = matches!(
        kind,
        ErrorKind::Limit | ErrorKind::Timeout | ErrorKind::Process
    );
    EngineEvent::Error {
        kind,
        message,
        retryable,
        resets_at,
    }
}

fn failure_event(message: &str) -> EngineEvent {
    if is_usage_limit(message) {
        let at = parse_try_again(message, Timestamp::now(), &TimeZone::system());
        error_event(ErrorKind::Limit, message.to_string(), at)
    } else if is_auth_problem(message) {
        error_event(ErrorKind::Auth, message.to_string(), None)
    } else {
        error_event(ErrorKind::Process, message.to_string(), None)
    }
}

/// The Codex engine.
#[derive(Default)]
pub struct CodexEngine {
    detect_cache: TtlCache<Detect>,
    models_cache: TtlCache<Vec<ModelOption>>,
    setup: EngineSetup,
}

impl CodexEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// With the user's binary path and config folder (settings, spec 8).
    pub fn with_setup(setup: EngineSetup) -> Self {
        Self {
            detect_cache: TtlCache::new(),
            models_cache: TtlCache::new(),
            setup,
        }
    }
}

#[async_trait]
impl Engine for CodexEngine {
    fn id(&self) -> EngineId {
        EngineId::Codex
    }

    async fn detect(&self) -> Detect {
        if let Some(d) = self.detect_cache.get() {
            return d;
        }
        let d = detect_engine_with(EngineId::Codex, &self.setup).await;
        self.detect_cache.set(d.clone());
        d
    }

    async fn models(&self) -> Vec<ModelOption> {
        if let Some(m) = self.models_cache.get() {
            return m;
        }
        let bin = resolve_binary(EngineId::Codex, &self.setup);
        let env = engine_env(EngineId::Codex, &self.setup);
        let m = match (bin, env) {
            (Some(bin), Ok(env)) => codex_models_with_env(&bin, &env).await,
            _ => fallback_models(),
        };
        self.models_cache.set(m.clone());
        m
    }

    fn run(&self, job: EngineJob, cancel: CancellationToken) -> BoxStream<'static, EngineEvent> {
        let (tx, mut rx) = mpsc::channel::<EngineEvent>(64);
        let setup = self.setup.clone();
        tokio::spawn(async move {
            let stop = cancel.child_token();
            run_job(setup, job, stop, &tx).await;
        });
        futures_util::stream::poll_fn(move |cx| rx.poll_recv(cx)).boxed()
    }
}

async fn run_job(
    setup: EngineSetup,
    job: EngineJob,
    cancel: CancellationToken,
    tx: &mpsc::Sender<EngineEvent>,
) {
    let Some(bin) = resolve_binary(EngineId::Codex, &setup) else {
        let _ = tx
            .send(error_event(
                ErrorKind::Missing,
                "codex is not installed".into(),
                None,
            ))
            .await;
        return;
    };
    let env = match engine_env(EngineId::Codex, &setup) {
        Ok(env) => env,
        Err(e) => {
            let _ = tx.send(error_event(ErrorKind::Process, e, None)).await;
            return;
        }
    };
    let Some(pkg) = packages_dir(&bin) else {
        let _ = tx
            .send(error_event(
                ErrorKind::Missing,
                "codex binary not found, or it sits in your home folder or `/`: move it into a subfolder"
                    .into(),
                None,
            ))
            .await;
        return;
    };
    let files = job
        .output_schema
        .as_ref()
        .map(|_| OutputFiles::in_dir(&job.private_dir));
    if let (Some(f), Some(schema)) = (&files, &job.output_schema) {
        let _ = std::fs::remove_file(&f.output);
        let written = std::fs::create_dir_all(&job.private_dir)
            .map_err(|e| e.to_string())
            .and_then(|()| serde_json::to_vec(schema).map_err(|e| e.to_string()))
            .and_then(|b| std::fs::write(&f.schema, b).map_err(|e| e.to_string()));
        if let Err(e) = written {
            let _ = tx
                .send(error_event(
                    ErrorKind::Process,
                    format!("cannot write schema file: {e}"),
                    None,
                ))
                .await;
            return;
        }
    }

    let mut spec = ProcSpec::new(&bin, job.timeout).args(build_args(&job, &pkg, files.as_ref()));
    spec.cwd = Some(job.workdir.clone());
    spec.stdin = Some(job.prompt.clone().into_bytes());
    spec.env = env;
    let mut handle = match spawn(spec, cancel.clone()) {
        Ok(h) => h,
        Err(e) => {
            let kind = if e.kind() == std::io::ErrorKind::NotFound {
                ErrorKind::Missing
            } else {
                ErrorKind::Process
            };
            let _ = tx
                .send(error_event(kind, format!("cannot start codex: {e}"), None))
                .await;
            return;
        }
    };

    let mut thread_id: Option<String> = job.resume_session.clone();
    let mut last_text = String::new();
    let mut usage: Option<Usage> = None;
    let mut last_error: Option<String> = None;
    let mut turn_failed: Option<String> = None;

    while let Some(line) = handle.lines.recv().await {
        let Some(parsed) = parse_line(&line) else {
            continue;
        };
        let event = match parsed {
            Parsed::ThreadStarted(id) => {
                thread_id = Some(id);
                None
            }
            Parsed::Message(text) => {
                last_text.clone_from(&text);
                Some(EngineEvent::Text { delta: text })
            }
            Parsed::Tool { name, detail } => Some(EngineEvent::Tool { name, detail }),
            Parsed::Usage(u) => {
                usage = Some(u);
                None
            }
            Parsed::Error(m) => {
                last_error = Some(m);
                None
            }
            Parsed::TurnFailed(m) => {
                turn_failed = Some(m);
                None
            }
        };
        if let Some(ev) = event
            && tx.send(ev).await.is_err()
        {
            // The consumer is gone: stop the process.
            cancel.cancel();
            break;
        }
    }
    let outcome = handle.finish().await;

    let end = match outcome.ending {
        Ending::TimedOut => error_event(
            ErrorKind::Timeout,
            format!("codex run exceeded {} s", job.timeout.as_secs()),
            None,
        ),
        Ending::Cancelled => error_event(ErrorKind::Cancelled, "cancelled".into(), None),
        Ending::Exited(code) => {
            let stderr = redact_home(outcome.stderr_tail.trim());
            if let Some(msg) =
                turn_failed.or_else(|| (code != Some(0)).then(|| last_error.clone()).flatten())
            {
                failure_event(&msg)
            } else if code != Some(0) {
                if is_usage_limit(&stderr) {
                    failure_event(&stderr)
                } else {
                    error_event(
                        ErrorKind::Process,
                        format!(
                            "codex exited with {}: {stderr}",
                            code.map_or("a signal".into(), |c| c.to_string())
                        ),
                        None,
                    )
                }
            } else {
                finish_ok(&job, files.as_ref(), thread_id, last_text, usage)
            }
        }
    };
    let _ = tx.send(end).await;
}

fn finish_ok(
    job: &EngineJob,
    files: Option<&OutputFiles>,
    thread_id: Option<String>,
    text: String,
    usage: Option<Usage>,
) -> EngineEvent {
    let output = match files {
        None => None,
        // A missing or non-JSON file is not an engine error: the result carries the
        // thread id so the server can resume once and ask for valid JSON.
        Some(f) => read_output(&f.output).ok(),
    };
    let _ = job;
    EngineEvent::Result {
        output,
        text,
        session_id: thread_id,
        usage,
        cost_usd: None,
    }
}

/// Read the `-o` file and parse it as JSON.
pub fn read_output(path: &Path) -> Result<Value, String> {
    let raw =
        std::fs::read_to_string(path).map_err(|e| format!("codex wrote no output file ({e})"))?;
    serde_json::from_str(raw.trim()).map_err(|e| format!("codex output is not valid JSON: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn job() -> EngineJob {
        EngineJob {
            kind: crate::types::JobKind::Review,
            workdir: PathBuf::from("/ctx/run1"),
            private_dir: PathBuf::from("/priv/run1"),
            prompt: "hi".into(),
            output_schema: None,
            model: None,
            max_turns: 60,
            timeout: Duration::from_secs(60),
            strict_mcp: false,
            resume_session: None,
        }
    }

    const PKG: &str = "/opt/codex/pkg";

    fn profile_args() -> Vec<String> {
        let mut v = Vec::new();
        for o in [
            "approval_policy=never",
            "default_permissions=\"prr-ro\"",
            "permissions.prr-ro.extends=\":read-only\"",
            "permissions.prr-ro.filesystem={\":root\"=\"deny\", \":minimal\"=\"read\", \":workspace_roots\"=\"read\", \"/opt/codex/pkg\"=\"read\"}",
        ] {
            v.push("-c".to_string());
            v.push(o.to_string());
        }
        v
    }

    fn strs(v: &[&str]) -> Vec<String> {
        v.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn exec_argv_is_exact() {
        let args = build_args(&job(), Path::new(PKG), None);
        let mut want = strs(&[
            "exec",
            "--json",
            "--ignore-user-config",
            "--skip-git-repo-check",
            "-C",
            "/ctx/run1",
        ]);
        want.extend(profile_args());
        want.push("-".into());
        assert_eq!(args, want);
    }

    #[test]
    fn exec_argv_with_model_and_schema() {
        let mut j = job();
        j.model = Some("gpt-5".into());
        j.output_schema = Some(serde_json::json!({"type": "object"}));
        let files = OutputFiles::in_dir(&j.private_dir);
        let args = build_args(&j, Path::new(PKG), Some(&files));
        let tail = &args[args.len() - 7..];
        assert_eq!(
            tail,
            strs(&[
                "-m",
                "gpt-5",
                "--output-schema",
                "/priv/run1/codex-output-schema.json",
                "-o",
                "/priv/run1/codex-last-message.json",
                "-"
            ])
        );
    }

    #[test]
    fn resume_argv_is_exact() {
        let mut j = job();
        j.resume_session = Some("thread-1".into());
        let args = build_args(&j, Path::new(PKG), None);
        let mut want = strs(&[
            "exec",
            "resume",
            "thread-1",
            "--json",
            "--ignore-user-config",
        ]);
        want.extend(profile_args());
        want.push("-".into());
        assert_eq!(args, want);
        assert!(!args.iter().any(|a| a == "-C"));
    }

    #[test]
    fn never_sandbox_or_trust() {
        for resume in [None, Some("t".to_string())] {
            let mut j = job();
            j.resume_session = resume;
            j.model = Some("m".into());
            let args = build_args(&j, Path::new(PKG), None);
            assert!(
                !args
                    .iter()
                    .any(|a| a.contains("--sandbox") || a.contains("--trust"))
            );
            assert!(!args.iter().any(|a| a.contains("sandbox_mode")));
        }
    }

    /// Plan 4.9 row 3: the Codex profile is read-only, never asks for approval, and nothing in
    /// it (or the argv) turns on writes or network. Decision 132: not live-tested.
    #[test]
    fn profile_is_read_only_with_no_network_or_write_access() {
        let p = resolve_profile(PROFILE_TEMPLATE, Path::new(PKG));
        assert_eq!(p.extends, ":read-only");
        let overrides = profile_overrides(Path::new(PKG));
        assert!(overrides.contains(&"approval_policy=never".to_string()));
        let all = overrides.join(" ").to_lowercase();
        let mut j = job();
        j.resume_session = Some("t".into());
        let argv = build_args(&j, Path::new(PKG), None)
            .join(" ")
            .to_lowercase();
        for text in [all, argv, PROFILE_TEMPLATE.to_lowercase()] {
            for bad in [
                "network",
                "workspace-write",
                "danger",
                "full-access",
                "bypass",
                "\"write\"",
                "--yolo",
            ] {
                assert!(!text.contains(bad), "{bad} in {text}");
            }
        }
        // Reads outside the workspace are denied except the minimal set and the codex package.
        assert!(p.filesystem.contains(&(":root".into(), "deny".into())));
        assert!(p.filesystem.iter().all(|(_, v)| v == "read" || v == "deny"));
    }

    #[test]
    fn placeholders_are_resolved_and_template_has_no_home_literal() {
        let p = resolve_profile(PROFILE_TEMPLATE, Path::new(PKG));
        assert_eq!(p.default_permissions, "prr-ro");
        assert_eq!(p.extends, ":read-only");
        assert_eq!(
            p.filesystem.last().unwrap(),
            &(PKG.to_string(), "read".to_string())
        );
        let joined = profile_overrides(Path::new(PKG)).join(" ");
        assert!(!joined.contains("{{"));
        assert!(!PROFILE_TEMPLATE.contains("/home/"));
        assert!(!PROFILE_TEMPLATE.contains("/Users/"));
        assert!(PROFILE_TEMPLATE.contains(PACKAGES_PLACEHOLDER));
    }

    #[test]
    fn packages_dir_is_narrow() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        // A plain bin/ (like ~/.cargo/bin): only the binary's own dir, never the parent.
        std::fs::create_dir_all(root.join("cargo/bin")).unwrap();
        std::fs::write(root.join("cargo/credentials.toml"), "").unwrap();
        std::fs::write(root.join("cargo/bin/codex"), "").unwrap();
        let g = packages_dir(&root.join("cargo/bin/codex")).unwrap();
        assert_eq!(g, root.join("cargo/bin"));
        assert!(!profile_overrides(&g).join(" ").contains("cargo\"=\"read"));
        // A stray package.json that does not name Codex does not widen the grant.
        std::fs::create_dir_all(root.join("home/bin")).unwrap();
        std::fs::write(root.join("home/package.json"), "{}").unwrap();
        std::fs::write(root.join("home/bin/codex"), "").unwrap();
        assert_eq!(
            packages_dir(&root.join("home/bin/codex")),
            Some(root.join("home/bin"))
        );
        std::fs::write(root.join("home/package.json"), r#"{"name":"other"}"#).unwrap();
        assert_eq!(
            packages_dir(&root.join("home/bin/codex")),
            Some(root.join("home/bin"))
        );
        // Under node_modules the package root is granted, even with a bare package.json.
        std::fs::create_dir_all(root.join("nm/node_modules/@openai/codex/bin")).unwrap();
        std::fs::write(root.join("nm/node_modules/@openai/codex/bin/codex"), "").unwrap();
        assert_eq!(
            packages_dir(&root.join("nm/node_modules/@openai/codex/bin/codex")),
            Some(root.join("nm/node_modules/@openai/codex"))
        );
        // A package.json naming @openai/codex is granted as a whole.
        std::fs::create_dir_all(root.join("pkg/bin")).unwrap();
        std::fs::write(root.join("pkg/package.json"), r#"{"name":"@openai/codex"}"#).unwrap();
        std::fs::write(root.join("pkg/bin/codex"), "").unwrap();
        assert_eq!(
            packages_dir(&root.join("pkg/bin/codex")),
            Some(root.join("pkg"))
        );
        std::fs::write(root.join("pkg/other"), "").unwrap();
        assert_eq!(
            packages_dir(&root.join("pkg/other")),
            Some(root.join("pkg"))
        );
        assert_eq!(packages_dir(&root.join("missing")), None);
    }

    #[test]
    fn packages_dir_refuses_home_and_its_ancestors() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let home = root.join("u");
        std::fs::create_dir_all(home.join("sub")).unwrap();
        std::fs::write(home.join("codex"), "").unwrap();
        std::fs::write(home.join("sub/codex"), "").unwrap();
        std::fs::write(root.join("codex"), "").unwrap();
        // Binary directly in home, or in an ancestor of home: refused.
        assert_eq!(packages_dir_with(&home.join("codex"), Some(&home)), None);
        assert_eq!(packages_dir_with(&root.join("codex"), Some(&home)), None);
        // A subfolder of home is fine.
        assert_eq!(
            packages_dir_with(&home.join("sub/codex"), Some(&home)),
            Some(home.join("sub"))
        );
        // `~/bin/codex` with a Codex package.json in home does not widen to home.
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::write(home.join("bin/codex"), "").unwrap();
        std::fs::write(home.join("package.json"), r#"{"name":"@openai/codex"}"#).unwrap();
        assert_eq!(
            packages_dir_with(&home.join("bin/codex"), Some(&home)),
            Some(home.join("bin"))
        );
    }

    #[test]
    fn parses_thread_started_and_messages() {
        assert_eq!(
            parse_line(r#"{"type":"thread.started","thread_id":"abc"}"#),
            Some(Parsed::ThreadStarted("abc".into()))
        );
        assert_eq!(
            parse_line(
                r#"{"type":"item.completed","item":{"id":"i","type":"agent_message","text":"hello"}}"#
            ),
            Some(Parsed::Message("hello".into()))
        );
        assert_eq!(parse_line(r#"{"type":"turn.started"}"#), None);
        assert_eq!(parse_line("not json"), None);
    }

    #[test]
    fn parses_tool_items() {
        assert_eq!(
            parse_line(
                r#"{"type":"item.completed","item":{"type":"command_execution","command":"cat a","exit_code":0}}"#
            ),
            Some(Parsed::Tool {
                name: "command".into(),
                detail: "cat a".into()
            })
        );
        assert_eq!(
            parse_line(
                r#"{"type":"item.completed","item":{"type":"mcp_tool_call","server":"s","tool":"t"}}"#
            ),
            Some(Parsed::Tool {
                name: "mcp".into(),
                detail: "s/t".into()
            })
        );
        assert_eq!(
            parse_line(
                r#"{"type":"item.completed","item":{"type":"file_change","changes":[{"path":"a.rs","kind":"update"},{"path":"b.rs","kind":"add"}]}}"#
            ),
            Some(Parsed::Tool {
                name: "file".into(),
                detail: "a.rs, b.rs".into()
            })
        );
        assert_eq!(
            parse_line(r#"{"type":"item.completed","item":{"type":"reasoning","text":"x"}}"#),
            None
        );
    }

    #[test]
    fn parses_turn_completed_usage() {
        assert_eq!(
            parse_line(
                r#"{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":10,"output_tokens":20}}"#
            ),
            Some(Parsed::Usage(Usage {
                input: Some(100),
                output: Some(20),
                cache_read: Some(10),
                cache_write: None
            }))
        );
    }

    #[test]
    fn parses_error_and_turn_failed() {
        assert_eq!(
            parse_line(r#"{"type":"error","message":"boom"}"#),
            Some(Parsed::Error("boom".into()))
        );
        assert_eq!(
            parse_line(r#"{"type":"turn.failed","error":{"message":"bad"}}"#),
            Some(Parsed::TurnFailed("bad".into()))
        );
    }

    fn utc_now() -> Timestamp {
        "2026-12-10T12:00:00Z".parse().unwrap()
    }

    #[test]
    fn limit_with_a_date() {
        let msg = "You\u{2019}ve hit your usage limit. Upgrade to Pro, visit https://chatgpt.com/settings/usage to purchase more credits or try again at Dec 10th, 2026 9:20 PM.";
        assert!(is_usage_limit(msg));
        let at = parse_try_again(msg, utc_now(), &TimeZone::UTC);
        assert_eq!(at, Some("2026-12-10T21:20:00Z".parse().unwrap()));
        match failure_event(msg) {
            EngineEvent::Error {
                kind, retryable, ..
            } => {
                assert_eq!(kind, ErrorKind::Limit);
                assert!(retryable);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn limit_without_a_date() {
        let msg = "You\u{2019}ve hit your USAGE LIMIT. try again at 9:20 PM.";
        assert!(is_usage_limit(msg));
        assert_eq!(
            parse_try_again(msg, utc_now(), &TimeZone::UTC),
            Some("2026-12-10T21:20:00Z".parse().unwrap())
        );
        // Already past today: tomorrow.
        let late: Timestamp = "2026-12-10T22:00:00Z".parse().unwrap();
        assert_eq!(
            parse_try_again(msg, late, &TimeZone::UTC),
            Some("2026-12-11T21:20:00Z".parse().unwrap())
        );
    }

    #[test]
    fn limit_with_unparseable_time_still_limit() {
        let msg = "usage limit reached, try again at some point";
        assert_eq!(parse_try_again(msg, utc_now(), &TimeZone::UTC), None);
        assert_eq!(
            parse_try_again("usage limit", utc_now(), &TimeZone::UTC),
            None
        );
        match failure_event(msg) {
            EngineEvent::Error {
                kind, resets_at, ..
            } => {
                assert_eq!(kind, ErrorKind::Limit);
                assert_eq!(resets_at, None);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn non_limit_failures() {
        match failure_event("Not logged in. Run `codex login` first.") {
            EngineEvent::Error { kind, .. } => assert_eq!(kind, ErrorKind::Auth),
            other => panic!("{other:?}"),
        }
        match failure_event("something else") {
            EngineEvent::Error { kind, .. } => assert_eq!(kind, ErrorKind::Process),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn output_file_missing_or_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("o.json");
        assert!(read_output(&p).is_err());
        std::fs::write(&p, "{\"a\": 5").unwrap();
        assert!(read_output(&p).is_err());
        std::fs::write(&p, "{\"a\": 5}\n").unwrap();
        assert_eq!(read_output(&p).unwrap(), serde_json::json!({"a": 5}));
    }
}
