//! Child process runner (M5 spec 5.4).
//!
//! Own process group, cleared env with an allowlist, stdin written then closed,
//! stdout read line by line (1 MB cap per line), stderr tail of 16 KB with the
//! home path redacted. Timeout and cancel send SIGTERM to the group, then
//! SIGKILL after 3 s. Unix only (Linux and macOS, decision 49).

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// Longest stdout line kept; the rest of a longer line is dropped.
pub const MAX_LINE_BYTES: usize = 1024 * 1024;
/// Stderr bytes kept (the tail).
pub const STDERR_TAIL_BYTES: usize = 16 * 1024;
/// Grace between SIGTERM and SIGKILL.
pub const KILL_GRACE: Duration = Duration::from_secs(3);

/// Env names that pass to the child, besides `LC_*`.
const ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "HOME",
    "LANG",
    "TZ",
    "TMPDIR",
    "XDG_CONFIG_HOME",
    "XDG_CACHE_HOME",
    "XDG_DATA_HOME",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
];

/// Prefix of the test-only scenario variables read by the fake CLIs. They carry
/// file paths and scenario names, never secrets.
const FAKE_AI_PREFIX: &str = "PRR_FAKE_AI_";

/// True when `name` may reach the child. Forge tokens and `CLAUDECODE` never do.
pub fn env_allowed(name: &str) -> bool {
    ENV_ALLOWLIST.contains(&name) || name.starts_with("LC_") || name.starts_with(FAKE_AI_PREFIX)
}

/// Filter an env listing down to the allowlist.
pub fn filter_env<I>(vars: I) -> Vec<(OsString, OsString)>
where
    I: IntoIterator<Item = (OsString, OsString)>,
{
    vars.into_iter()
        .filter(|(k, _)| k.to_str().is_some_and(env_allowed))
        .collect()
}

/// What to run.
#[derive(Debug, Clone)]
pub struct ProcSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    /// Written to stdin, then stdin is closed. `None` closes it at once.
    pub stdin: Option<Vec<u8>>,
    pub timeout: Duration,
    /// Extra env set on the child after the allowlist (config folder, spec 8).
    pub env: Vec<(OsString, OsString)>,
}

impl ProcSpec {
    pub fn new(program: impl Into<PathBuf>, timeout: Duration) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            stdin: None,
            timeout,
            env: Vec::new(),
        }
    }

    /// Set one env var on the child, overriding an inherited one.
    pub fn env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.args
            .extend(args.into_iter().map(|a| a.as_ref().to_os_string()));
        self
    }
}

/// How the process ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// Exit code; `None` when killed by a signal not sent by us.
    Exited(Option<i32>),
    TimedOut,
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct ProcOutcome {
    pub ending: Ending,
    /// Last 16 KB of stderr, home path replaced by `~`.
    pub stderr_tail: String,
}

impl ProcOutcome {
    pub fn success(&self) -> bool {
        self.ending == Ending::Exited(Some(0))
    }
}

/// A running child. Read `lines` until it closes, then `finish`.
pub struct ProcHandle {
    pub lines: mpsc::Receiver<String>,
    done: JoinHandle<ProcOutcome>,
}

impl ProcHandle {
    pub async fn finish(self) -> ProcOutcome {
        let ProcHandle { lines, done } = self;
        drop(lines);
        done.await.unwrap_or(ProcOutcome {
            ending: Ending::Exited(None),
            stderr_tail: String::new(),
        })
    }
}

/// Start the child. Errors only when the spawn itself fails (binary missing).
pub fn spawn(spec: ProcSpec, cancel: CancellationToken) -> io::Result<ProcHandle> {
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .env_clear()
        .envs(filter_env(std::env::vars_os()))
        .envs(spec.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .process_group(0);
    if let Some(cwd) = &spec.cwd {
        cmd.current_dir(cwd);
    }
    let mut child = cmd.spawn()?;
    let pid = child.id().map(|p| p as libc::pid_t);

    let mut stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let input = spec.stdin.clone();
    let timeout = spec.timeout;

    let (tx, rx) = mpsc::channel::<String>(64);

    let stdin_task = tokio::spawn(async move {
        if let Some(mut s) = stdin.take() {
            if let Some(data) = input {
                // A child that exits early closes the pipe; not an error here.
                let _ = s.write_all(&data).await;
            }
            let _ = s.shutdown().await;
        }
    });
    let out_task = tokio::spawn(async move {
        if let Some(out) = stdout {
            let mut reader = BufReader::new(out);
            while let Some(line) = read_line_capped(&mut reader, MAX_LINE_BYTES).await {
                // Receiver gone: keep draining so the child never blocks.
                let _ = tx.send(line).await;
            }
        }
    });
    let err_task = tokio::spawn(async move {
        let mut tail: Vec<u8> = Vec::new();
        if let Some(mut err) = stderr {
            let mut buf = [0u8; 4096];
            loop {
                match tokio::io::AsyncReadExt::read(&mut err, &mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        tail.extend_from_slice(&buf[..n]);
                        if tail.len() > STDERR_TAIL_BYTES * 2 {
                            let cut = tail.len() - STDERR_TAIL_BYTES;
                            tail.drain(..cut);
                        }
                    }
                }
            }
        }
        if tail.len() > STDERR_TAIL_BYTES {
            let cut = tail.len() - STDERR_TAIL_BYTES;
            tail.drain(..cut);
        }
        String::from_utf8_lossy(&tail).into_owned()
    });

    let done = tokio::spawn(async move {
        let ending = tokio::select! {
            status = child.wait() => Ending::Exited(status.ok().and_then(|s| s.code())),
            () = tokio::time::sleep(timeout) => {
                terminate(&mut child, pid).await;
                Ending::TimedOut
            }
            () = cancel.cancelled() => {
                terminate(&mut child, pid).await;
                Ending::Cancelled
            }
        };
        // Stragglers of the group (background jobs) must not outlive the run
        // or hold the pipes open.
        signal_group(pid, libc::SIGKILL);

        // Readers end when the pipes close; do not wait for ever on an escaped
        // grandchild that kept them.
        let _ = tokio::time::timeout(Duration::from_secs(2), async {
            let _ = stdin_task.await;
            let _ = out_task.await;
        })
        .await;
        let tail = tokio::time::timeout(Duration::from_secs(2), err_task)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        ProcOutcome {
            ending,
            stderr_tail: redact_home(&tail),
        }
    });

    Ok(ProcHandle { lines: rx, done })
}

/// Run to the end, collecting stdout lines (short probes such as `--version`).
pub async fn run_capture(
    spec: ProcSpec,
    cancel: CancellationToken,
) -> io::Result<(ProcOutcome, Vec<String>)> {
    let mut handle = spawn(spec, cancel)?;
    let mut lines = Vec::new();
    while let Some(l) = handle.lines.recv().await {
        lines.push(l);
    }
    let outcome = handle.finish().await;
    Ok((outcome, lines))
}

/// SIGTERM the group, SIGKILL after the grace period, then reap.
async fn terminate(child: &mut tokio::process::Child, pid: Option<libc::pid_t>) {
    signal_group(pid, libc::SIGTERM);
    if tokio::time::timeout(KILL_GRACE, child.wait())
        .await
        .is_err()
    {
        signal_group(pid, libc::SIGKILL);
        let _ = child.wait().await;
    }
}

fn signal_group(pid: Option<libc::pid_t>, sig: libc::c_int) {
    if let Some(pid) = pid.filter(|p| *p > 1) {
        // SAFETY: killpg only sends a signal; the group id is our child's pid.
        // ESRCH (group already gone) is expected and ignored.
        unsafe {
            libc::killpg(pid, sig);
        }
    }
}

/// Replace the home dir in `text` with `~`.
pub fn redact_home(text: &str) -> String {
    redact_path(text, std::env::var("HOME").ok().as_deref())
}

fn redact_path(text: &str, home: Option<&str>) -> String {
    match home {
        Some(h) if h.len() > 1 => text.replace(h.trim_end_matches('/'), "~"),
        _ => text.to_string(),
    }
}

/// Read one line without the newline. A line longer than `cap` is cut at `cap`
/// bytes and the rest of it dropped. `None` at EOF or on a read error.
async fn read_line_capped<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    cap: usize,
) -> Option<String> {
    let mut line: Vec<u8> = Vec::new();
    let mut got_any = false;
    while let Ok(chunk) = reader.fill_buf().await {
        if chunk.is_empty() {
            break;
        }
        got_any = true;
        let (take, found) = match chunk.iter().position(|b| *b == b'\n') {
            Some(i) => (i, true),
            None => (chunk.len(), false),
        };
        let room = cap.saturating_sub(line.len());
        line.extend_from_slice(&chunk[..take.min(room)]);
        let consume = if found { take + 1 } else { take };
        reader.consume(consume);
        if found {
            break;
        }
    }
    if !got_any {
        return None;
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    Some(String::from_utf8_lossy(&line).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn sh(script: &str, timeout: Duration) -> ProcSpec {
        ProcSpec::new("sh", timeout).args(["-c", script])
    }

    fn os(k: &str, v: &str) -> (OsString, OsString) {
        (OsString::from(k), OsString::from(v))
    }

    #[test]
    fn env_allowlist_blocks_tokens_and_claudecode() {
        let input = vec![
            os("PATH", "/usr/bin"),
            os("HOME", "/home/x"),
            os("LANG", "C"),
            os("LC_ALL", "C"),
            os("TZ", "UTC"),
            os("TMPDIR", "/tmp"),
            os("XDG_CONFIG_HOME", "a"),
            os("XDG_CACHE_HOME", "a"),
            os("XDG_DATA_HOME", "a"),
            os("CLAUDE_CONFIG_DIR", "a"),
            os("CODEX_HOME", "a"),
            os("GITHUB_TOKEN", "ghp_x"),
            os("GH_TOKEN", "x"),
            os("BITBUCKET_TOKEN", "x"),
            os("PRR_GITHUB_TOKEN", "x"),
            os("CLAUDECODE", "1"),
            os("ANTHROPIC_API_KEY", "x"),
            os("AWS_SECRET_ACCESS_KEY", "x"),
            os("LCX", "x"),
        ];
        let kept: Vec<String> = filter_env(input)
            .into_iter()
            .map(|(k, _)| k.into_string().unwrap())
            .collect();
        assert_eq!(
            kept,
            [
                "PATH",
                "HOME",
                "LANG",
                "LC_ALL",
                "TZ",
                "TMPDIR",
                "XDG_CONFIG_HOME",
                "XDG_CACHE_HOME",
                "XDG_DATA_HOME",
                "CLAUDE_CONFIG_DIR",
                "CODEX_HOME"
            ]
        );
    }

    #[test]
    fn fake_ai_vars_pass_but_secrets_do_not() {
        let input = vec![
            os("PRR_FAKE_AI_SCENARIO", "slow"),
            os("PRR_FAKE_AI_RECORD", "/x"),
            os("PRR_FAKE_AI", "no"),
            os("PRR_GITHUB_TOKEN", "x"),
            os("GITHUB_TOKEN", "x"),
            os("CLAUDECODE", "1"),
        ];
        let kept: Vec<String> = filter_env(input)
            .into_iter()
            .map(|(k, _)| k.into_string().unwrap())
            .collect();
        assert_eq!(kept, ["PRR_FAKE_AI_SCENARIO", "PRR_FAKE_AI_RECORD"]);
    }

    #[tokio::test]
    async fn child_sees_only_allowlisted_env() {
        let (out, lines) = run_capture(
            ProcSpec::new("env", Duration::from_secs(10)),
            CancellationToken::new(),
        )
        .await
        .unwrap();
        assert!(out.success());
        for l in lines {
            let name = l.split('=').next().unwrap();
            assert!(env_allowed(name), "leaked {name}");
        }
    }

    #[tokio::test]
    async fn extra_env_reaches_the_child_and_overrides() {
        let spec = sh("echo $PRR_T_VAR", Duration::from_secs(10)).env("PRR_T_VAR", "abc");
        let (out, lines) = run_capture(spec, CancellationToken::new()).await.unwrap();
        assert!(out.success());
        assert_eq!(lines, ["abc"]);
    }

    #[tokio::test]
    async fn stdin_is_written_then_closed() {
        let mut spec = ProcSpec::new("cat", Duration::from_secs(10));
        spec.stdin = Some(b"one\ntwo\n".to_vec());
        let (out, lines) = run_capture(spec, CancellationToken::new()).await.unwrap();
        assert!(out.success());
        assert_eq!(lines, ["one", "two"]);
    }

    #[tokio::test]
    async fn nonzero_exit_and_stderr_tail() {
        let (out, _) = run_capture(
            sh("echo boom >&2; exit 3", Duration::from_secs(10)),
            CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(out.ending, Ending::Exited(Some(3)));
        assert_eq!(out.stderr_tail.trim(), "boom");
    }

    #[tokio::test]
    async fn stderr_keeps_only_the_tail() {
        let (out, _) = run_capture(
            sh(
                "head -c 40000 /dev/zero | tr '\\0' a >&2; echo END >&2",
                Duration::from_secs(10),
            ),
            CancellationToken::new(),
        )
        .await
        .unwrap();
        assert!(out.stderr_tail.len() <= STDERR_TAIL_BYTES);
        assert!(out.stderr_tail.trim_end().ends_with("END"));
    }

    #[tokio::test]
    async fn long_line_is_capped() {
        let (out, lines) = run_capture(
            sh(
                "head -c 2000000 /dev/zero | tr '\\0' a; echo; echo next",
                Duration::from_secs(20),
            ),
            CancellationToken::new(),
        )
        .await
        .unwrap();
        assert!(out.success());
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].len(), MAX_LINE_BYTES);
        assert_eq!(lines[1], "next");
    }

    #[test]
    fn home_is_redacted() {
        assert_eq!(
            redact_path("open /home/ian/.claude/x failed", Some("/home/ian")),
            "open ~/.claude/x failed"
        );
        assert_eq!(redact_path("a /b", Some("/")), "a /b");
        assert_eq!(redact_path("a", None), "a");
    }

    #[tokio::test]
    async fn missing_binary_is_a_spawn_error() {
        let r = spawn(
            ProcSpec::new("/nonexistent/prr-bin", Duration::from_secs(1)),
            CancellationToken::new(),
        );
        assert_eq!(r.err().map(|e| e.kind()), Some(io::ErrorKind::NotFound));
    }

    #[tokio::test]
    async fn timeout_kills_the_whole_group() {
        let started = Instant::now();
        let mut h = spawn(
            sh("sleep 30 & echo $! ; sleep 30", Duration::from_millis(300)),
            CancellationToken::new(),
        )
        .unwrap();
        let bg: libc::pid_t = h.lines.recv().await.unwrap().trim().parse().unwrap();
        let out = h.finish().await;
        assert_eq!(out.ending, Ending::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_gone(bg).await;
    }

    #[tokio::test]
    async fn cancel_kills_the_whole_group() {
        let cancel = CancellationToken::new();
        let mut h = spawn(
            sh("sleep 30 & echo $! ; sleep 30", Duration::from_secs(60)),
            cancel.clone(),
        )
        .unwrap();
        let bg: libc::pid_t = h.lines.recv().await.unwrap().trim().parse().unwrap();
        cancel.cancel();
        let out = h.finish().await;
        assert_eq!(out.ending, Ending::Cancelled);
        assert_gone(bg).await;
    }

    #[tokio::test]
    async fn sigkill_follows_when_sigterm_is_ignored() {
        let cancel = CancellationToken::new();
        let mut h = spawn(
            sh(
                "trap '' TERM; echo ready; while :; do sleep 1; done",
                Duration::from_secs(60),
            ),
            cancel.clone(),
        )
        .unwrap();
        assert_eq!(h.lines.recv().await.unwrap(), "ready");
        let t = Instant::now();
        cancel.cancel();
        let out = h.finish().await;
        assert_eq!(out.ending, Ending::Cancelled);
        assert!(t.elapsed() >= Duration::from_secs(2));
        assert!(t.elapsed() < Duration::from_secs(8));
    }

    #[tokio::test]
    async fn background_job_does_not_outlive_a_finished_child() {
        let mut h = spawn(
            sh("sleep 30 & echo $!", Duration::from_secs(10)),
            CancellationToken::new(),
        )
        .unwrap();
        let bg: libc::pid_t = h.lines.recv().await.unwrap().trim().parse().unwrap();
        let out = h.finish().await;
        assert!(out.success());
        assert_gone(bg).await;
    }

    /// The pid is gone (or a zombie awaiting reaping by init) within 2 s.
    async fn assert_gone(pid: libc::pid_t) {
        for _ in 0..40 {
            if !alive(pid) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("process {pid} still running");
    }

    fn alive(pid: libc::pid_t) -> bool {
        // SAFETY: signal 0 only checks existence.
        if unsafe { libc::kill(pid, 0) } != 0 {
            return false;
        }
        // A zombie still answers kill(0); treat it as gone.
        match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            Ok(s) => !s.contains(") Z"),
            Err(_) => true,
        }
    }
}
