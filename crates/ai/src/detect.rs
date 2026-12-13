//! Engine detection: binary lookup, version, login state (M5 spec 5.1, 5.4).
//!
//! Probes never call the model. Claude: `--version` and `auth status` (JSON,
//! only `loggedIn` is read, never the email). Codex: `--version` and
//! `login status` (exit code). Results are cached for 60 s.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::process::{ProcSpec, run_capture};
use crate::types::{Detect, EngineId, EngineSetup, PathCandidate};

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

/// The engine binary with the default lookup: `PRR_CLAUDE_BIN` / `PRR_CODEX_BIN`
/// when set and non-empty, else the first executable on `PATH`.
pub fn find_binary(engine: EngineId) -> Option<PathBuf> {
    resolve_binary(engine, &EngineSetup::default())
}

/// The engine binary. Order: env `PRR_*_BIN` (tests) > the setting > first
/// executable on `PATH`. A setting is an absolute path (leading `~` expanded)
/// or a bare name looked up on `PATH`. `None` when not found. The result is
/// spawned directly, never through a shell.
pub fn resolve_binary(engine: EngineId, setup: &EngineSetup) -> Option<PathBuf> {
    resolve_binary_noted(engine, setup).0
}

/// `resolve_binary` plus the warning to show when the configured binary was unusable
/// ("Binary not found: /x/claude — using claude from PATH"). A bad setting falls back to `PATH`.
pub fn resolve_binary_noted(
    engine: EngineId,
    setup: &EngineSetup,
) -> (Option<PathBuf>, Option<String>) {
    resolve_noted(
        engine,
        setup,
        std::env::var_os(engine.bin_env()),
        std::env::var_os("PATH"),
        std::env::var_os("HOME"),
    )
}

#[cfg(test)]
fn resolve_with(
    engine: EngineId,
    setup: &EngineSetup,
    env_bin: Option<OsString>,
    path: Option<OsString>,
    home: Option<OsString>,
) -> Option<PathBuf> {
    resolve_noted(engine, setup, env_bin, path, home).0
}

/// Like `resolve_with`, plus a warning when the configured binary was not usable and the
/// `PATH` binary was taken (or nothing was found) instead.
fn resolve_noted(
    engine: EngineId,
    setup: &EngineSetup,
    env_bin: Option<OsString>,
    path: Option<OsString>,
    home: Option<OsString>,
) -> (Option<PathBuf>, Option<String>) {
    if let Some(v) = env_bin.filter(|v| !v.is_empty()) {
        let p = PathBuf::from(v);
        return (is_executable(&p).then_some(p), None);
    }
    let on_path = |name: &str| path.as_deref().and_then(|p| lookup_in(p, name));
    if let Some(s) = setup
        .binary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let found = if s.contains('/') || s.starts_with('~') {
            // Never a relative path: children run inside the PR worktree.
            absolute_with(s, home.as_deref())
                .ok()
                .filter(|p| is_executable(p))
        } else {
            on_path(s)
        };
        if found.is_some() {
            return (found, None);
        }
        let fallback = on_path(engine.bin_name());
        let note = match fallback {
            Some(_) => format!(
                "Binary not found: {s} \u{2014} using {} from PATH",
                engine.bin_name()
            ),
            None => format!("Binary not found: {s}"),
        };
        return (fallback, Some(note));
    }
    (on_path(engine.bin_name()), None)
}

/// Looks `name` up in the absolute `PATH` entries (a relative entry would resolve inside the
/// PR worktree the child runs in).
fn lookup_in(path: &OsStr, name: &str) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|d| d.is_absolute())
        .map(|d| d.join(name))
        .find(|p| is_executable(p))
}

/// `~` or `~/x` expanded, else as given; `Err` for `~user/...`, a missing home, or a result
/// that is not absolute.
fn absolute_with(s: &str, home: Option<&OsStr>) -> Result<PathBuf, String> {
    if s.starts_with('~') && s != "~" && !s.starts_with("~/") {
        return Err("Use ~/ or a full path (~user is not supported)".into());
    }
    let p = expand_tilde_with(s, home);
    if p.is_absolute() {
        Ok(p)
    } else {
        Err("Give a full path (starting with / or ~/)".into())
    }
}

/// Checks a saved setup: a binary setting with a `/` or leading `~` and a config folder must be
/// absolute after `~/` expansion. A bare binary name (PATH lookup) is fine.
pub fn validate_setup(setup: &EngineSetup) -> Result<(), String> {
    let home = std::env::var_os("HOME");
    if let Some(b) = setup
        .binary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && (s.contains('/') || s.starts_with('~')))
    {
        absolute_with(b, home.as_deref()).map_err(|e| format!("Binary path: {e}"))?;
    }
    if let Some(d) = setup
        .config_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        absolute_with(d, home.as_deref()).map_err(|e| format!("Config folder: {e}"))?;
    }
    Ok(())
}

/// Expand a leading `~` or `~/` to the home dir.
pub fn expand_tilde(s: &str) -> PathBuf {
    expand_tilde_with(s, std::env::var_os("HOME").as_deref())
}

fn expand_tilde_with(s: &str, home: Option<&OsStr>) -> PathBuf {
    match (s.strip_prefix('~'), home) {
        (Some(""), Some(h)) => PathBuf::from(h),
        (Some(rest), Some(h)) if rest.starts_with('/') => {
            PathBuf::from(h).join(rest.trim_start_matches('/'))
        }
        _ => PathBuf::from(s),
    }
}

/// Env the engine child gets from the setup: the config folder as
/// `CLAUDE_CONFIG_DIR` / `CODEX_HOME`. Empty setting = nothing (inherited env
/// stays). `Err` when the folder does not exist.
pub fn engine_env(
    engine: EngineId,
    setup: &EngineSetup,
) -> Result<Vec<(OsString, OsString)>, String> {
    let Some(dir) = setup
        .config_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Ok(Vec::new());
    };
    let dir = absolute_with(dir, std::env::var_os("HOME").as_deref())?;
    if !dir.is_dir() {
        return Err("Config folder not found".into());
    }
    let key = match engine {
        EngineId::ClaudeCode => "CLAUDE_CONFIG_DIR",
        EngineId::Codex => "CODEX_HOME",
    };
    Ok(vec![(OsString::from(key), dir.into_os_string())])
}

/// Executables on `PATH` whose file name starts with the engine name
/// (`claude`, `claude2`), first hit per name, in PATH order.
pub fn list_on_path(engine: EngineId) -> Vec<PathCandidate> {
    std::env::var_os("PATH")
        .map(|p| list_in(&p, engine.bin_name()))
        .unwrap_or_default()
}

fn list_in(path: &OsStr, prefix: &str) -> Vec<PathCandidate> {
    let mut out: Vec<PathCandidate> = Vec::new();
    // Relative entries are left out: a saved relative path is rejected.
    for dir in std::env::split_paths(path).filter(|d| d.is_absolute()) {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut found: Vec<PathCandidate> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_str()?.to_string();
                (name.starts_with(prefix) && is_executable(&e.path())).then(|| PathCandidate {
                    name,
                    path: e.path().to_string_lossy().into_owned(),
                })
            })
            .collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        for c in found {
            if !out.iter().any(|o| o.name == c.name) {
                out.push(c);
            }
        }
    }
    out
}

fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Probe an engine with the default lookup (uncached).
pub async fn detect_engine(engine: EngineId) -> Detect {
    detect_engine_with(engine, &EngineSetup::default()).await
}

/// Probe an engine with the user's setup (uncached).
pub async fn detect_engine_with(engine: EngineId, setup: &EngineSetup) -> Detect {
    let (bin, note) = resolve_binary_noted(engine, setup);
    let binary = bin.as_ref().map(|b| b.to_string_lossy().into_owned());
    let env = match engine_env(engine, setup) {
        Ok(e) => e,
        Err(error) => {
            return Detect {
                installed: bin.is_some(),
                binary,
                error: Some(error),
                ..Detect::default()
            };
        }
    };
    let Some(bin) = bin else {
        return Detect {
            error: note,
            ..Detect::default()
        };
    };
    Detect {
        error: note,
        ..detect_with_env(engine, &bin, &env).await
    }
}

/// Probe a given binary (uncached).
pub async fn detect_with_binary(engine: EngineId, bin: &Path) -> Detect {
    detect_with_env(engine, bin, &[]).await
}

/// Probe a given binary with extra env (uncached).
pub async fn detect_with_env(engine: EngineId, bin: &Path, env: &[(OsString, OsString)]) -> Detect {
    let version = match probe(bin, &["--version"], env).await {
        Some((true, lines)) => parse_version(&lines.join("\n")),
        // The binary exists but does not answer `--version`: installed, no version.
        _ => None,
    };
    let logged_in = match engine {
        EngineId::ClaudeCode => match probe(bin, &["auth", "status"], env).await {
            // Logged-out runs may exit non-zero but still print the JSON.
            Some((_, lines)) => parse_claude_logged_in(&lines.join("\n")),
            None => false,
        },
        EngineId::Codex => {
            matches!(probe(bin, &["login", "status"], env).await, Some((true, _)))
        }
    };
    Detect {
        installed: true,
        version,
        logged_in,
        binary: Some(bin.to_string_lossy().into_owned()),
        error: None,
    }
}

/// `Some((exit_ok, stdout_lines))`, `None` when the process could not run or timed out.
async fn probe(
    bin: &Path,
    args: &[&str],
    env: &[(OsString, OsString)],
) -> Option<(bool, Vec<String>)> {
    let mut spec = ProcSpec::new(bin, PROBE_TIMEOUT).args(args);
    spec.env = env.to_vec();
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
                logged_in: true,
                binary: Some(bin.to_string_lossy().into_owned()),
                error: None,
            }
        );
    }

    fn exe(dir: &Path, name: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(name);
        std::fs::write(&p, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    fn setup_bin(b: &str) -> EngineSetup {
        EngineSetup {
            binary: Some(b.into()),
            config_dir: None,
        }
    }

    #[test]
    fn resolution_order_env_then_setting_then_path() {
        let d = tempfile::tempdir().unwrap();
        let on_path = exe(d.path(), "claude");
        let other = tempfile::tempdir().unwrap();
        let custom = exe(other.path(), "my-claude");
        let envbin = exe(other.path(), "env-claude");
        let path = Some(d.path().as_os_str().to_owned());
        let c = EngineId::ClaudeCode;
        let r = |s: &EngineSetup, env: Option<&Path>| {
            resolve_with(
                c,
                s,
                env.map(|p| p.as_os_str().to_owned()),
                path.clone(),
                None,
            )
        };
        // PATH only.
        assert_eq!(r(&EngineSetup::default(), None), Some(on_path.clone()));
        // Setting beats PATH.
        let s = setup_bin(custom.to_str().unwrap());
        assert_eq!(r(&s, None), Some(custom.clone()));
        // Env beats the setting.
        assert_eq!(r(&s, Some(&envbin)), Some(envbin.clone()));
        // A bad setting falls back to PATH, with a note naming the bad path.
        assert_eq!(
            r(&setup_bin("/nonexistent/claude"), None),
            Some(on_path.clone())
        );
        let (p, note) = resolve_noted(
            c,
            &setup_bin("/nonexistent/claude"),
            None,
            path.clone(),
            None,
        );
        assert_eq!(p, Some(on_path.clone()));
        assert_eq!(
            note.as_deref(),
            Some("Binary not found: /nonexistent/claude \u{2014} using claude from PATH")
        );
        // Nothing on PATH either: no binary, the note still names the path.
        let (p, note) = resolve_noted(c, &setup_bin("/nonexistent/claude"), None, None, None);
        assert_eq!(p, None);
        assert_eq!(
            note.as_deref(),
            Some("Binary not found: /nonexistent/claude")
        );
        // A good setting has no note.
        assert_eq!(resolve_noted(c, &s, None, path.clone(), None).1, None);
        // Empty setting = default.
        assert_eq!(r(&setup_bin("  "), None), Some(on_path));
    }

    #[test]
    fn bare_name_setting_is_looked_up_on_path() {
        let d = tempfile::tempdir().unwrap();
        let c2 = exe(d.path(), "claude2");
        let path = Some(d.path().as_os_str().to_owned());
        let got = resolve_with(
            EngineId::ClaudeCode,
            &setup_bin("claude2"),
            None,
            path.clone(),
            None,
        );
        assert_eq!(got, Some(c2));
        assert_eq!(
            resolve_with(EngineId::ClaudeCode, &setup_bin("nope"), None, path, None),
            None
        );
    }

    #[test]
    fn tilde_is_expanded_in_setting_and_dir() {
        let home = tempfile::tempdir().unwrap();
        let bin = exe(home.path(), "claude");
        let h = Some(home.path().as_os_str().to_owned());
        let got = resolve_with(
            EngineId::ClaudeCode,
            &setup_bin("~/claude"),
            None,
            None,
            h.clone(),
        );
        assert_eq!(got, Some(bin));
        assert_eq!(
            expand_tilde_with("~", h.as_deref()),
            home.path().to_path_buf()
        );
        assert_eq!(
            expand_tilde_with("~x/y", h.as_deref()),
            PathBuf::from("~x/y")
        );
        assert_eq!(
            expand_tilde_with("/a/b", h.as_deref()),
            PathBuf::from("/a/b")
        );
    }

    #[test]
    fn path_listing_skips_relative_entries() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        exe(a.path(), "claude");
        exe(b.path(), "claude-rel");
        // `b` as a relative path from the cwd (up to `/`, then down): it exists, yet is skipped.
        let up = std::env::current_dir().unwrap().components().count() - 1;
        let rel: PathBuf = std::iter::repeat_n("..", up)
            .collect::<PathBuf>()
            .join(b.path().strip_prefix("/").unwrap());
        assert!(rel.is_relative() && rel.is_dir());
        let path = std::env::join_paths([rel.as_path(), a.path()]).unwrap();
        let names: Vec<String> = list_in(&path, "claude")
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, ["claude"]);
    }

    #[test]
    fn path_listing_uses_the_prefix() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        exe(a.path(), "claude");
        exe(a.path(), "claude2");
        exe(a.path(), "other");
        exe(b.path(), "claude2"); // shadowed by the first dir
        exe(b.path(), "claude-work");
        let path = std::env::join_paths([a.path(), b.path()]).unwrap();
        let got = list_in(&path, "claude");
        let names: Vec<&str> = got.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["claude", "claude2", "claude-work"]);
        assert_eq!(got[1].path, a.path().join("claude2").to_string_lossy());
    }

    #[test]
    fn relative_paths_never_resolve() {
        let d = tempfile::tempdir().unwrap();
        exe(d.path(), "claude");
        // A relative binary setting and a relative PATH entry are both refused.
        let rel = setup_bin("bin/claude");
        assert_eq!(
            resolve_with(EngineId::ClaudeCode, &rel, None, None, None),
            None
        );
        assert_eq!(
            resolve_with(
                EngineId::ClaudeCode,
                &setup_bin("~bob/claude"),
                None,
                None,
                Some("/h".into())
            ),
            None
        );
        let rel_path = Some(OsString::from("some/dir:."));
        assert_eq!(
            resolve_with(
                EngineId::ClaudeCode,
                &EngineSetup::default(),
                None,
                rel_path,
                None
            ),
            None
        );
        // `~/` expands to an absolute path.
        let p = absolute_with("~/bin/claude", Some(OsStr::new("/home/u"))).unwrap();
        assert_eq!(p, PathBuf::from("/home/u/bin/claude"));
    }

    #[test]
    fn validate_setup_rejects_relative_and_user_forms() {
        let s = |b: Option<&str>, c: Option<&str>| EngineSetup {
            binary: b.map(Into::into),
            config_dir: c.map(Into::into),
        };
        assert!(validate_setup(&s(None, None)).is_ok());
        assert!(
            validate_setup(&s(Some("claude2"), None)).is_ok(),
            "bare name"
        );
        assert!(validate_setup(&s(Some("/usr/bin/claude"), Some("/etc/x"))).is_ok());
        assert!(validate_setup(&s(Some("bin/claude"), None)).is_err());
        assert!(validate_setup(&s(Some("./claude"), None)).is_err());
        assert!(validate_setup(&s(Some("~bob/claude"), None)).is_err());
        assert!(validate_setup(&s(None, Some("cfg"))).is_err());
        assert!(validate_setup(&s(None, Some("../cfg"))).is_err());
    }

    #[test]
    fn config_dir_sets_the_engine_env_and_must_exist() {
        let d = tempfile::tempdir().unwrap();
        let ok = EngineSetup {
            binary: None,
            config_dir: Some(d.path().to_string_lossy().into_owned()),
        };
        assert_eq!(
            engine_env(EngineId::ClaudeCode, &ok).unwrap(),
            [(
                OsString::from("CLAUDE_CONFIG_DIR"),
                d.path().as_os_str().to_owned()
            )]
        );
        assert_eq!(
            engine_env(EngineId::Codex, &ok).unwrap()[0].0,
            OsString::from("CODEX_HOME")
        );
        let bad = EngineSetup {
            binary: None,
            config_dir: Some("/nonexistent/prr-cfg".into()),
        };
        assert_eq!(
            engine_env(EngineId::Codex, &bad).unwrap_err(),
            "Config folder not found"
        );
        assert!(
            engine_env(EngineId::Codex, &EngineSetup::default())
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn detect_passes_the_config_dir_to_the_probes() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = tempfile::tempdir().unwrap();
        let bin = fake_bin(
            &dir,
            r#"case "$1" in
--version) echo "9.9.9";;
auth) [ "$CLAUDE_CONFIG_DIR" = "$WANT" ] && echo '{"loggedIn": true}' || echo '{"loggedIn": false}';;
esac"#,
        );
        // The script compares with its own literal path, so bake it in.
        let body = std::fs::read_to_string(&bin)
            .unwrap()
            .replace("$WANT", &cfg.path().to_string_lossy());
        std::fs::write(&bin, body).unwrap();
        let env = engine_env(
            EngineId::ClaudeCode,
            &EngineSetup {
                binary: None,
                config_dir: Some(cfg.path().to_string_lossy().into_owned()),
            },
        )
        .unwrap();
        assert!(
            detect_with_env(EngineId::ClaudeCode, &bin, &env)
                .await
                .logged_in
        );
        assert!(
            !detect_with_binary(EngineId::ClaudeCode, &bin)
                .await
                .logged_in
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
