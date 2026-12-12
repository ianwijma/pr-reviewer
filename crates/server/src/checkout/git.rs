//! One runner for every git call of checkout mode.
//!
//! Hooks never run (`core.hooksPath=/dev/null`), no prompts, no LFS download, no submodule recursion,
//! no auto gc or maintenance.

use std::fmt;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

/// Default timeout of every git call except fetch.
pub const GIT_TIMEOUT: Duration = Duration::from_secs(60);
/// Default timeout of `git fetch`.
pub const FETCH_TIMEOUT: Duration = Duration::from_secs(120);

/// Which timeout a call gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Normal,
    Fetch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    /// The git binary is missing.
    NotFound,
    /// The call ran longer than its timeout (seconds, rounded up).
    Timeout(u64),
    Failed {
        args: String,
        stderr_first_line: String,
    },
}

impl fmt::Display for GitError {
    /// The user-facing reason text (callers add a prefix such as `fetch failed: `).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitError::NotFound => write!(f, "git not found"),
            GitError::Timeout(secs) => write!(f, "timed out after {secs} s"),
            GitError::Failed {
                stderr_first_line, ..
            } => write!(f, "{stderr_first_line}"),
        }
    }
}

impl std::error::Error for GitError {}

#[derive(Debug, Clone)]
pub struct Git {
    pub timeout: Duration,
    pub fetch_timeout: Duration,
    /// Also allow the `file` transport (a remote that is a local path). Off in the app: forge
    /// remotes are https or ssh. Tests turn it on for their local bare "origin" repos.
    pub allow_local_remotes: bool,
}

impl Default for Git {
    fn default() -> Self {
        Self {
            timeout: GIT_TIMEOUT,
            fetch_timeout: FETCH_TIMEOUT,
            allow_local_remotes: false,
        }
    }
}

/// The only variables a git child inherits (plan 4.9: no tokens, no `GIT_*` of the user, no
/// tokens, no credential variables of other tools). Only locations and network settings that git needs to find credentials and reach the
/// forge: `SSH_AUTH_SOCK` (the user's ssh agent socket), `DBUS_SESSION_BUS_ADDRESS` and
/// `XDG_RUNTIME_DIR` (secret-service credential helpers), the proxy variables (both cases) and the
/// TLS certificate locations. A proxy URL may carry the user's own proxy login; it is what the
/// user's git would use anyway. No `*_TOKEN` variable is ever allowed.
const ENV_ALLOW: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "TMPDIR",
    "XDG_CONFIG_HOME",
    "SSH_AUTH_SOCK",
    "DBUS_SESSION_BUS_ADDRESS",
    "XDG_RUNTIME_DIR",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "ALL_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "all_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "GIT_SSL_CAINFO",
];

/// Removes what must never reach the browser from git's own words: credentials inside URLs
/// (`https://user:token@host/`) and obvious secrets (the AI context masker).
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("://") {
        let (head, tail) = rest.split_at(i + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '/' | '\'' | '"'))
            .unwrap_or(tail.len());
        let (authority, after) = tail.split_at(end);
        match authority.rfind('@') {
            Some(at) => {
                out.push_str("***");
                out.push_str(&authority[at..]);
            }
            None => out.push_str(authority),
        }
        rest = after;
    }
    out.push_str(rest);
    crate::ai::secrets::mask(&out).0
}

impl Git {
    /// Names of the `filter.<name>` drivers configured for the repo at `dir` (all scopes). A PR's
    /// `.gitattributes` can name any of them, and a driver is a shell command. Best effort: if
    /// the listing fails there is nothing to neutralize that we know of.
    async fn filter_drivers(&self, dir: &Path) -> Vec<String> {
        let mut cmd = self.command(dir, &[], &[]);
        cmd.args(["config", "--name-only", "--get-regexp", "^filter\\."]);
        let Ok(Ok(out)) = tokio::time::timeout(self.timeout, cmd.output()).await else {
            return Vec::new();
        };
        let mut names: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| {
                // `filter.<name>.<variable>`; the name may hold dots itself.
                let rest = l.trim().strip_prefix("filter.")?;
                let (name, _var) = rest.rsplit_once('.')?;
                (!name.is_empty()).then(|| name.to_owned())
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// The command for `git <args>` in `dir`: cleared environment, config forced per call.
    /// `filters` are driver names whose commands are blanked (an empty command is a no-op).
    fn command(&self, dir: &Path, args: &[&str], filters: &[String]) -> Command {
        let mut cmd = Command::new("git");
        cmd.env_clear();
        for key in ENV_ALLOW {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
        cmd.args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "submodule.recurse=false",
            // A fetch must not start gc or maintenance in the user's clone. `-c` works on every
            // git version (older ones ignore `maintenance.auto`, `gc.auto` covers them).
            "-c",
            "gc.auto=0",
            "-c",
            "maintenance.auto=false",
            // Repo config must not pick the ssh program (never runs `diff`, so no `diff.external`).
            "-c",
            "core.sshCommand=ssh",
            // Transports: https and ssh only (the forges), nothing else (`ext::`, `git://`).
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "protocol.ssh.allow=always",
        ]);
        if self.allow_local_remotes {
            cmd.args(["-c", "protocol.file.allow=always"]);
        }
        for name in filters {
            for var in ["smudge=", "clean=", "process=", "required=false"] {
                cmd.arg("-c").arg(format!("filter.{name}.{var}"));
            }
        }
        cmd.args(args)
            .current_dir(dir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_LFS_SKIP_SMUDGE", "1")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        cmd
    }

    /// Runs `git <args>` in `dir` and returns stdout.
    pub async fn run(&self, dir: &Path, args: &[&str], kind: Kind) -> Result<String, GitError> {
        let limit = match kind {
            Kind::Normal => self.timeout,
            Kind::Fetch => self.fetch_timeout,
        };
        // Listing the drivers is itself a `git config` read; it must not recurse.
        let filters = if args.first() == Some(&"config") {
            Vec::new()
        } else {
            self.filter_drivers(dir).await
        };
        let mut cmd = self.command(dir, args, &filters);

        let child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound && !dir.exists() {
                // A missing working dir also reports NotFound; tell it apart from a missing binary.
                GitError::Failed {
                    args: redact(&args.join(" ")),
                    stderr_first_line: format!("{} does not exist", dir.display()),
                }
            } else if e.kind() == std::io::ErrorKind::NotFound {
                GitError::NotFound
            } else {
                GitError::Failed {
                    args: redact(&args.join(" ")),
                    stderr_first_line: e.to_string(),
                }
            }
        })?;
        let out = match tokio::time::timeout(limit, child.wait_with_output()).await {
            Err(_) => return Err(GitError::Timeout(limit.as_secs().max(1))),
            Ok(Err(e)) => {
                return Err(GitError::Failed {
                    args: redact(&args.join(" ")),
                    stderr_first_line: e.to_string(),
                });
            }
            Ok(Ok(out)) => out,
        };
        if out.status.success() {
            return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        let first = stderr
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map_or_else(|| "git failed".to_owned(), redact);
        Err(GitError::Failed {
            args: redact(&args.join(" ")),
            stderr_first_line: first,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_strips_url_credentials_and_keeps_the_rest() {
        assert_eq!(
            redact("fatal: unable to access 'https://bob:hunter2@github.com/a/b.git/': 403"),
            "fatal: unable to access 'https://***@github.com/a/b.git/': 403"
        );
        assert_eq!(
            redact(
                "x-token-auth:abc@bitbucket.org and ssh://git@host/r https://a:b@h1/ https://c@h2/"
            ),
            "x-token-auth:abc@bitbucket.org and ssh://***@host/r https://***@h1/ https://***@h2/"
        );
        // Nothing to hide: unchanged. An `@` after the host (in the path) is not a credential.
        let plain = "fatal: repository 'https://github.com/a/b@c.git/' not found";
        assert_eq!(redact(plain), plain);
    }

    #[test]
    fn redact_masks_obvious_secrets() {
        let token = ["gh", "p_", &"a1B2".repeat(9)].concat();
        let out = redact(&format!("remote: bad token {token}"));
        assert!(!out.contains(&token), "{out}");
        assert!(out.contains("[masked by prr: github-token]"), "{out}");
    }

    #[test]
    fn child_env_only_holds_the_allow_list_and_our_git_vars() {
        let cmd = Git::default().command(Path::new("."), &["status"], &[]);
        for (k, _) in cmd.as_std().get_envs() {
            let k = k.to_string_lossy();
            assert!(
                ENV_ALLOW.contains(&k.as_ref()) || k.starts_with("GIT_"),
                "unexpected variable {k}"
            );
        }
    }

    #[test]
    fn allow_list_has_credential_and_network_locations_but_no_tokens() {
        for k in [
            "SSH_AUTH_SOCK",
            "DBUS_SESSION_BUS_ADDRESS",
            "XDG_RUNTIME_DIR",
            "HTTPS_PROXY",
            "https_proxy",
            "NO_PROXY",
            "all_proxy",
            "SSL_CERT_FILE",
            "SSL_CERT_DIR",
            "GIT_SSL_CAINFO",
        ] {
            assert!(ENV_ALLOW.contains(&k), "{k} must be allowed");
        }
        for k in ENV_ALLOW {
            let up = k.to_ascii_uppercase();
            assert!(
                !["TOKEN", "SECRET", "PASSWORD", "KEY"]
                    .iter()
                    .any(|w| up.contains(w)),
                "{k} looks like a secret"
            );
        }
        // Set in the child when present in the parent (PATH always is).
        let cmd = Git::default().command(Path::new("."), &["status"], &[]);
        assert!(cmd.as_std().get_envs().any(|(k, _)| k == "PATH"));
    }

    #[tokio::test]
    async fn child_does_not_see_the_parent_env() {
        // cargo sets CARGO_* for every test process; a `git` alias prints what the child sees.
        assert!(std::env::var_os("CARGO_PKG_NAME").is_some());
        let tmp = tempfile::tempdir().unwrap();
        let out = Git::default()
            .run(
                tmp.path(),
                &["-c", "alias.showenv=!env", "showenv"],
                Kind::Normal,
            )
            .await
            .unwrap();
        assert!(out.contains("GIT_TERMINAL_PROMPT=0"), "{out}");
        assert!(out.lines().any(|l| l.starts_with("PATH=")), "{out}");
        assert!(!out.contains("CARGO_"), "{out}");
    }

    #[tokio::test]
    async fn only_forge_transports_are_allowed() {
        let tmp = tempfile::tempdir().unwrap();
        let err = |g: Git, url: String| {
            let dir = tmp.path().to_path_buf();
            async move {
                g.run(&dir, &["ls-remote", &url], Kind::Normal)
                    .await
                    .unwrap_err()
                    .to_string()
            }
        };
        let file = format!("file://{}", tmp.path().display());
        let msg = err(Git::default(), file.clone()).await;
        assert!(msg.contains("not allowed"), "{msg}");
        let msg = err(Git::default(), "ext::sh -c true".to_owned()).await;
        assert!(msg.contains("not allowed"), "{msg}");
        let msg = err(Git::default(), "git://127.0.0.1:1/x.git".to_owned()).await;
        assert!(msg.contains("not allowed"), "{msg}");
        // Tests opt in to local remotes; then the failure is a different one (not a git repo).
        let local = Git {
            allow_local_remotes: true,
            ..Git::default()
        };
        let msg = err(local, file).await;
        assert!(!msg.contains("not allowed"), "{msg}");
    }

    #[tokio::test]
    async fn git_errors_do_not_carry_url_credentials() {
        let tmp = tempfile::tempdir().unwrap();
        let e = Git::default()
            .run(
                tmp.path(),
                &["ls-remote", "https://bob:hunter2@127.0.0.1:1/x.git"],
                Kind::Normal,
            )
            .await
            .unwrap_err();
        assert!(!e.to_string().contains("hunter2"), "{e}");
        assert!(!format!("{e:?}").contains("hunter2"), "{e:?}");
    }
}
