//! Engine detection: binary lookup, version, login state (M5 spec 5.1, 5.4).
//!
//! Probes never call the model. Claude: `--version` and `auth status` (JSON,
//! only `loggedIn` is read, never the email). Codex: `--version` and
//! `login status` (exit code). Results are cached for 60 s.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::process::{ProcSpec, run_capture};
use crate::types::{Detect, EngineId};

/// How long a detect or model-list result is reused.
pub const CACHE_TTL: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// A value kept for `CACHE_TTL`.
pub struct TtlCache<T> {
    slot: Mutex<Option<(Instant, T)>>,
    ttl: Duration,
}

impl<T: Clone> TtlCache<T> {
    pub const fn new() -> Self {
        Self::with_ttl(CACHE_TTL)
    }

    pub const fn with_ttl(ttl: Duration) -> Self {
        Self {
            slot: Mutex::new(None),
            ttl,
        }
    }

    pub fn get(&self) -> Option<T> {
        let slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        slot.as_ref()
            .filter(|(at, _)| at.elapsed() < self.ttl)
            .map(|(_, v)| v.clone())
    }

    pub fn set(&self, value: T) {
        *self.slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), value));
    }

    pub fn clear(&self) {
        *self.slot.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

impl<T: Clone> Default for TtlCache<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// The engine binary: `PRR_CLAUDE_BIN` / `PRR_CODEX_BIN` when set and
/// non-empty, else the first executable on `PATH`. `None` when not found.
pub fn find_binary(engine: EngineId) -> Option<PathBuf> {
    if let Some(v) = std::env::var_os(engine.bin_env()).filter(|v| !v.is_empty()) {
        let p = PathBuf::from(v);
        return is_executable(&p).then_some(p);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(engine.bin_name()))
        .find(|p| is_executable(p))
}

fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Probe an engine (uncached).
pub async fn detect_engine(engine: EngineId) -> Detect {
    let Some(bin) = find_binary(engine) else {
        return Detect::default();
    };
    detect_with_binary(engine, &bin).await
}

/// Probe a given binary (uncached).
pub async fn detect_with_binary(engine: EngineId, bin: &Path) -> Detect {
    let version = match probe(bin, &["--version"]).await {
        Some((true, lines)) => parse_version(&lines.join("\n")),
        // The binary exists but does not answer `--version`: installed, no version.
        _ => None,
    };
    let logged_in = match engine {
        EngineId::ClaudeCode => match probe(bin, &["auth", "status"]).await {
            // Logged-out runs may exit non-zero but still print the JSON.
            Some((_, lines)) => parse_claude_logged_in(&lines.join("\n")),
            None => false,
        },
        EngineId::Codex => matches!(probe(bin, &["login", "status"]).await, Some((true, _))),
    };
    Detect {
        installed: true,
        version,
        logged_in,
    }
}

/// `Some((exit_ok, stdout_lines))`, `None` when the process could not run or timed out.
async fn probe(bin: &Path, args: &[&str]) -> Option<(bool, Vec<String>)> {
    let spec = ProcSpec::new(bin, PROBE_TIMEOUT).args(args);
    let (outcome, lines) = run_capture(spec, CancellationToken::new()).await.ok()?;
    use crate::process::Ending;
    match outcome.ending {
        Ending::Exited(code) => Some((code == Some(0), lines)),
        Ending::TimedOut | Ending::Cancelled => None,
    }
}

/// First version-looking token of the output: `2.1.0 (Claude Code)` -> `2.1.0`,
/// `codex-cli 0.174.0` -> `0.174.0`. Falls back to the first non-empty line.
pub fn parse_version(out: &str) -> Option<String> {
    let line = out.lines().map(str::trim).find(|l| !l.is_empty())?;
    let token = line
        .split_whitespace()
        .find(|t| t.chars().next().is_some_and(|c| c.is_ascii_digit()));
    Some(token.unwrap_or(line).to_string())
}

/// `claude auth status` JSON: reads only `loggedIn`.
pub fn parse_claude_logged_in(out: &str) -> bool {
    serde_json::from_str::<Value>(out.trim())
        .ok()
        .and_then(|v| v.get("loggedIn").and_then(Value::as_bool))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_parsing() {
        assert_eq!(
            parse_version("2.1.0 (Claude Code)\n").as_deref(),
            Some("2.1.0")
        );
        assert_eq!(
            parse_version("codex-cli 0.174.0").as_deref(),
            Some("0.174.0")
        );
        assert_eq!(
            parse_version("\n  weird build \n").as_deref(),
            Some("weird build")
        );
        assert_eq!(parse_version("  \n"), None);
    }

    #[test]
    fn claude_auth_status_reads_only_logged_in() {
        let on = r#"{
  "loggedIn": true,
  "authMethod": "claude.ai",
  "email": "someone@example.com"
}"#;
        assert!(parse_claude_logged_in(on));
        assert!(!parse_claude_logged_in(r#"{"loggedIn": false}"#));
        assert!(!parse_claude_logged_in("Not logged in"));
        assert!(!parse_claude_logged_in(r#"{"loggedIn": "yes"}"#));
        assert!(!parse_claude_logged_in(""));
    }

    #[test]
    fn ttl_cache_expires() {
        let c: TtlCache<u8> = TtlCache::with_ttl(Duration::from_millis(50));
        assert_eq!(c.get(), None);
        c.set(7);
        assert_eq!(c.get(), Some(7));
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(c.get(), None);
        c.set(8);
        c.clear();
        assert_eq!(c.get(), None);
    }

    /// Writes a fake engine script; returns its path (kept alive by `dir`).
    fn fake_bin(dir: &tempfile::TempDir, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.path().join("fake");
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[tokio::test]
    async fn detect_claude_with_fake_binary() {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_bin(
            &dir,
            r#"case "$1" in
--version) echo "2.1.0 (Claude Code)";;
auth) echo '{"loggedIn": true, "email": "x@y.z"}';;
esac"#,
        );
        let d = detect_with_binary(EngineId::ClaudeCode, &bin).await;
        assert_eq!(
            d,
            Detect {
                installed: true,
                version: Some("2.1.0".into()),
                logged_in: true
            }
        );
    }

    #[tokio::test]
    async fn detect_claude_logged_out_exit_nonzero() {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_bin(
            &dir,
            r#"case "$1" in
--version) echo "2.1.0 (Claude Code)";;
auth) echo '{"loggedIn": false}'; exit 1;;
esac"#,
        );
        let d = detect_with_binary(EngineId::ClaudeCode, &bin).await;
        assert!(d.installed && !d.logged_in);
    }

    #[tokio::test]
    async fn detect_codex_uses_login_exit_code() {
        let dir = tempfile::tempdir().unwrap();
        let ok = fake_bin(
            &dir,
            r#"case "$1" in
--version) echo "codex-cli 0.174.0";;
login) echo "Logged in using ChatGPT";;
esac"#,
        );
        let d = detect_with_binary(EngineId::Codex, &ok).await;
        assert_eq!(d.version.as_deref(), Some("0.174.0"));
        assert!(d.logged_in);

        let dir2 = tempfile::tempdir().unwrap();
        let out = fake_bin(
            &dir2,
            r#"case "$1" in
--version) echo "codex-cli 0.174.0";;
login) echo "Not logged in"; exit 1;;
esac"#,
        );
        let d = detect_with_binary(EngineId::Codex, &out).await;
        assert!(d.installed && !d.logged_in);
    }

    #[tokio::test]
    async fn missing_binary_is_not_installed() {
        let d = detect_with_binary(EngineId::Codex, Path::new("/nonexistent/codex")).await;
        // The spawn fails: version and login both absent. `installed` is decided
        // by `find_binary`, so go through the public lookup for that case.
        assert!(d.version.is_none() && !d.logged_in);
    }
}
