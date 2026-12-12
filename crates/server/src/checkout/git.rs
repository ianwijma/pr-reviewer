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
}

impl Default for Git {
    fn default() -> Self {
        Self {
            timeout: GIT_TIMEOUT,
            fetch_timeout: FETCH_TIMEOUT,
        }
    }
}

impl Git {
    /// Runs `git <args>` in `dir` and returns stdout.
    pub async fn run(&self, dir: &Path, args: &[&str], kind: Kind) -> Result<String, GitError> {
        let limit = match kind {
            Kind::Normal => self.timeout,
            Kind::Fetch => self.fetch_timeout,
        };
        let mut cmd = Command::new("git");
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
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

        let child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound && !dir.exists() {
                // A missing working dir also reports NotFound; tell it apart from a missing binary.
                GitError::Failed {
                    args: args.join(" "),
                    stderr_first_line: format!("{} does not exist", dir.display()),
                }
            } else if e.kind() == std::io::ErrorKind::NotFound {
                GitError::NotFound
            } else {
                GitError::Failed {
                    args: args.join(" "),
                    stderr_first_line: e.to_string(),
                }
            }
        })?;
        let out = match tokio::time::timeout(limit, child.wait_with_output()).await {
            Err(_) => return Err(GitError::Timeout(limit.as_secs().max(1))),
            Ok(Err(e)) => {
                return Err(GitError::Failed {
                    args: args.join(" "),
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
            .unwrap_or("git failed")
            .to_string();
        Err(GitError::Failed {
            args: args.join(" "),
            stderr_first_line: first,
        })
    }
}
