//! `prr` command line: start the server (and open the browser), stop it, small stubs.

mod auth;
mod doctor;
mod live;
mod lock;
mod open_pr;
mod theme_check;
mod ui;
mod update;

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use clap::{Parser, Subcommand};
use lock::Lock;

/// Bulk pull request review in your browser.
#[derive(Parser)]
#[command(name = "prr", version, about)]
struct Cli {
    /// Print the URL instead of opening the browser.
    #[arg(long, global = true)]
    no_open: bool,
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Stop the running prr server.
    Stop,
    /// Manage accounts.
    Auth {
        #[command(subcommand)]
        command: AuthCmd,
    },
    /// Check the setup.
    Doctor,
    /// Work with themes.
    Theme {
        #[command(subcommand)]
        command: ThemeCmd,
    },
    /// Update prr to the latest release (checks the SHA256SUMS, backs up the database first).
    Update {
        /// Only say whether a newer version exists.
        #[arg(long)]
        check: bool,
        /// Also consider pre-releases.
        #[arg(long)]
        pre: bool,
    },
    /// Open a GitHub or Bitbucket pull request in prr (starts prr when it is not running).
    Open {
        /// The pull request URL, e.g. https://github.com/owner/repo/pull/12.
        url: String,
    },
    /// Internal: start the server again on the same port with the session token from stdin (restart after an update).
    #[command(name = "__resume", hide = true)]
    Resume {
        #[arg(long)]
        port: u16,
    },
}

#[derive(Subcommand)]
enum ThemeCmd {
    /// Check theme CSS files: contrast (WCAG AA), states, hook coverage and the hard rules.
    Check {
        /// One or more theme .css files.
        #[arg(required = true)]
        files: Vec<std::path::PathBuf>,
    },
}

#[derive(Subcommand)]
enum AuthCmd {
    /// Add an account.
    Add {
        #[command(subcommand)]
        forge: Forge,
    },
}

#[derive(Subcommand)]
enum Forge {
    /// Add a GitHub account.
    Github,
    /// Add a Bitbucket account (Atlassian email + API token).
    Bitbucket {
        /// Atlassian account email (prompted on a terminal when left out).
        #[arg(long)]
        email: Option<String>,
    },
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    if let Err(e) = run(Cli::parse()).await {
        eprintln!("prr: {e:#}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> Result<()> {
    match cli.command {
        None => start(cli.no_open, None).await,
        Some(Cmd::Stop) => stop().await,
        Some(Cmd::Update { check, pre }) => update::run(check, pre).await,
        Some(Cmd::Open { url }) => {
            // Parse first: an unknown URL must not start a server.
            let key = open_pr::parse_pr_url(&url)?;
            start(cli.no_open, Some(key)).await
        }
        Some(Cmd::Resume { port }) => resume(port).await,
        Some(Cmd::Auth {
            command: AuthCmd::Add { forge },
        }) => match forge {
            Forge::Github => auth::add_github().await,
            Forge::Bitbucket { email } => auth::add_bitbucket(email).await,
        },
        Some(Cmd::Theme {
            command: ThemeCmd::Check { files },
        }) => {
            if theme_check::run(&files)? {
                Ok(())
            } else {
                std::process::exit(1)
            }
        }
        Some(Cmd::Doctor) => {
            if doctor::run().await? {
                Ok(())
            } else {
                std::process::exit(1)
            }
        }
    }
}

fn http() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()?)
}

async fn healthy(port: u16) -> bool {
    let Ok(c) = http() else { return false };
    match c
        .get(format!("http://127.0.0.1:{port}/api/health"))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r
            .json::<serde_json::Value>()
            .await
            .is_ok_and(|v| v["ok"] == true),
        _ => false,
    }
}

fn new_token() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

/// Open the browser, or print the URL with `--no-open`. This is the only place the token is shown.
fn announce(url: &str, no_open: bool) {
    if no_open {
        println!("{url}");
        return;
    }
    if let Err(e) = open::that(url) {
        tracing::warn!("could not open the browser: {e}");
        println!("{url}");
    }
}

async fn shutdown_signal() -> Result<impl std::future::Future<Output = ()> + Send + 'static> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut term = signal(SignalKind::terminate())?;
    let mut int = signal(SignalKind::interrupt())?;
    Ok(async move {
        tokio::select! {
            _ = term.recv() => {}
            _ = int.recv() => {}
        }
    })
}

/// The address to show: the start page, or the review screen of `pr_key` (`prr open`).
fn address(l: &Lock, pr_key: Option<&str>) -> String {
    pr_key.map_or_else(|| l.url(), |k| l.url_for_pr(k))
}

/// Start the server on `port` (0 picks a free one) with `token` and write the lock.
async fn launch(
    paths: &prr_core::paths::Paths,
    db: &prr_core::db::Db,
    port: u16,
    token: String,
) -> Result<(Lock, tokio::task::JoinHandle<Result<()>>)> {
    let signals = shutdown_signal().await?;
    let mut cfg = prr_server::ServerConfig::new(
        port,
        token.clone(),
        Arc::new(ui::EmbeddedUi),
        paths.clone(),
        db.clone(),
    );
    cfg.updater = Some(Arc::new(update::Engine::live(paths.dir())));
    // Started inside a git clone: offer it for checkout mode (M8 spec 4.7).
    if let Ok(cwd) = std::env::current_dir() {
        cfg.detected_checkout = prr_server::checkout::detect_checkout(&cwd).await;
    }
    let (addr, handle) = prr_server::serve(cfg, signals).await?;
    let mine = Lock {
        port: addr.port(),
        pid: std::process::id(),
        token,
    };
    if let Err(e) = lock::write(paths.dir(), &mine) {
        handle.abort();
        return Err(e);
    }
    Ok((mine, handle))
}

/// How long a restarted prr waits for the old process to let go of the port.
const RESUME_WAIT: Duration = Duration::from_secs(20);

/// `prr __resume --port <port>`, started by the old process after an update: the session token is on
/// stdin. Serves on the same port with the same token, so the open tab keeps working. If the port stays
/// taken, it starts on a free one instead (the lock names it; `prr` opens it).
async fn resume(port: u16) -> Result<()> {
    use tokio::io::AsyncBufReadExt as _;
    let mut line = String::new();
    let read = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::io::BufReader::new(tokio::io::stdin()).read_line(&mut line),
    )
    .await;
    let token = line.trim().to_owned();
    if read.is_err()
        || token.is_empty()
        || token.len() > 128
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        anyhow::bail!("no session token on stdin");
    }
    let paths = prr_core::paths::Paths::from_env()?;
    paths.ensure()?;
    // The old server wrote the lock; its pid is the process that must be gone before migrations touch the database.
    let old_pid = lock::read(paths.dir())
        .map(|l| l.pid)
        .filter(|p| *p != std::process::id());
    wait_for_handover(port, old_pid, RESUME_WAIT, lock::pid_alive).await;
    let db = prr_core::db::Db::open(paths.db())
        .await
        .context("open database")?;
    let (mine, handle) = match launch(&paths, &db, port, token.clone()).await {
        Ok(x) => x,
        Err(e) => {
            tracing::warn!("could not take port {port} again ({e:#}); using a free port");
            launch(&paths, &db, 0, token).await?
        }
    };
    let res = handle.await.context("server task");
    close_db(&db).await;
    lock::remove_if_pid(paths.dir(), mine.pid);
    res?
}

/// Wait (up to `max`) until the old process let go of `port` and, when its pid is known, has exited, so the new
/// process never opens or migrates the database while the old one still has it open.
async fn wait_for_handover(
    port: u16,
    old_pid: Option<u32>,
    max: Duration,
    alive: impl Fn(u32) -> bool,
) {
    let deadline = tokio::time::Instant::now() + max;
    loop {
        let port_taken = std::net::TcpListener::bind(("127.0.0.1", port)).is_err();
        let old_running = old_pid.is_some_and(&alive);
        if (!port_taken && !old_running) || tokio::time::Instant::now() >= deadline {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn start(no_open: bool, pr_key: Option<String>) -> Result<()> {
    let paths = prr_core::paths::Paths::from_env()?;
    let dir = paths.dir().to_path_buf();
    if let Some(existing) = lock::read(&dir) {
        if lock::pid_alive(existing.pid) && healthy(existing.port).await {
            announce(&address(&existing, pr_key.as_deref()), no_open);
            return Ok(());
        }
        eprintln!(
            "prr: {}",
            stale_lock_note(&existing, lock::pid_alive(existing.pid))
        );
    }
    if let Some(note) = ui::missing_note(&ui::EmbeddedUi) {
        eprintln!("prr: warning: {note}");
    }

    paths.ensure()?;
    let db = prr_core::db::Db::open(paths.db())
        .await
        .context("open database")?;
    let (mine, handle) = launch(&paths, &db, 0, new_token()).await?;
    announce(&address(&mine, pr_key.as_deref()), no_open);

    let res = handle.await.context("server task");
    close_db(&db).await;
    lock::remove_if_pid(&dir, mine.pid);
    res?
}

/// After the server task ended: close the database and wait, so its WAL is folded into the file before the
/// process exits (a bare drop only asks the connection threads to close, and exit can win that race).
async fn close_db(db: &prr_core::db::Db) {
    if let Err(e) = db.close().await {
        tracing::warn!("closing the database: {e}");
    }
}

/// What to say when `start` finds a lock it cannot reuse and replaces.
fn stale_lock_note(l: &Lock, pid_alive: bool) -> String {
    if pid_alive {
        format!(
            "the lock file names pid {} on port {}, which is alive but does not answer as prr; replacing the lock",
            l.pid, l.port
        )
    } else {
        format!(
            "the lock file belongs to pid {}, which is no longer running (prr was killed or crashed); replaced it",
            l.pid
        )
    }
}

async fn stop() -> Result<()> {
    let dir = prr_core::paths::config_dir()?;
    let Some(l) = lock::read(&dir) else {
        println!("prr is not running");
        return Ok(());
    };
    // A pid alone proves nothing (it may have been reused). Signal it only when
    // the lock's port answers as prr and accepts the lock's token.
    let alive = lock::pid_alive(l.pid);
    let probe = if alive {
        probe_port(&l).await
    } else {
        Probe::Silent
    };
    match plan_stop(alive, probe) {
        StopPlan::Stale => {
            lock::remove(&dir);
            println!("removed a stale lock (the server is gone); nothing was stopped");
            return Ok(());
        }
        StopPlan::Stalled => anyhow::bail!(
            "prr (pid {}) is running but does not answer on port {}; nothing was stopped \
             and the lock file is kept",
            l.pid,
            l.port
        ),
        StopPlan::Signal => {}
    }
    let posted = match http()?
        .post(format!("http://127.0.0.1:{}/api/shutdown", l.port))
        .header("x-prr-token", &l.token)
        .send()
        .await
    {
        Ok(r) => r.status().is_success(),
        Err(_) => false,
    };
    if !posted && let Ok(pid) = i32::try_from(l.pid) {
        // SAFETY: the pid was just confirmed to be the prr server of this lock.
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
    if !wait_until_gone(&dir, &l).await {
        anyhow::bail!(
            "prr (pid {}) did not stop within {} s; the lock file is kept",
            l.pid,
            STOP_WAIT.as_secs()
        );
    }
    lock::remove_if_pid(&dir, l.pid);
    println!("prr stopped");
    Ok(())
}

/// The server's own graceful shutdown ends after 3 s at most.
const STOP_WAIT: Duration = Duration::from_secs(8);

/// What answers on the lock's port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe {
    /// prr answered `/api/health` and accepted the lock's token.
    Ours,
    /// Something answered, but it is provably not our server (not prr, or wrong token).
    Foreign,
    /// No answer (refused, or no reply within the timeout).
    Silent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopPlan {
    /// Delete the lock; there is nothing to stop.
    Stale,
    /// Safe to signal: our server answered with the lock token.
    Signal,
    /// The pid lives but the port is silent: keep the lock and fail.
    Stalled,
}

/// Decide what `stop` does. A failed health check alone never makes a lock stale.
fn plan_stop(pid_alive: bool, probe: Probe) -> StopPlan {
    match (pid_alive, probe) {
        (false, _) | (true, Probe::Foreign) => StopPlan::Stale,
        (true, Probe::Ours) => StopPlan::Signal,
        (true, Probe::Silent) => StopPlan::Stalled,
    }
}

/// The server is gone when it no longer answers as ours and it either removed
/// its own lock or its pid is dead. Pid liveness alone is not trusted: an
/// unreaped zombie still answers `kill(pid, 0)` on macOS.
fn is_gone(probe: Probe, lock_still_ours: bool, pid_alive: bool) -> bool {
    probe != Probe::Ours && (!lock_still_ours || !pid_alive)
}

async fn probe_port(l: &Lock) -> Probe {
    let Ok(c) = http() else { return Probe::Silent };
    let Ok(r) = c
        .get(format!("http://127.0.0.1:{}/api/health", l.port))
        .send()
        .await
    else {
        return Probe::Silent;
    };
    let is_prr = r.status().is_success()
        && r.json::<serde_json::Value>()
            .await
            .is_ok_and(|v| v["ok"] == true);
    if !is_prr {
        return Probe::Foreign;
    }
    match c
        .get(format!("http://127.0.0.1:{}/api/state", l.port))
        .header("cookie", format!("prr_session={}", l.token))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => Probe::Ours,
        Ok(_) => Probe::Foreign,
        Err(_) => Probe::Silent,
    }
}

async fn wait_until_gone(dir: &std::path::Path, l: &Lock) -> bool {
    let deadline = tokio::time::Instant::now() + STOP_WAIT;
    loop {
        let lock_still_ours = lock::read(dir).as_ref() == Some(l);
        if is_gone(probe_port(l).await, lock_still_ours, lock::pid_alive(l.pid)) {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stale_lock_note_names_the_dead_pid() {
        let l = Lock {
            port: 4321,
            pid: 77,
            token: "tok-FAKE".into(),
        };
        let dead = stale_lock_note(&l, false);
        assert!(
            dead.contains("pid 77") && dead.contains("no longer running"),
            "{dead}"
        );
        assert!(!dead.contains("tok-FAKE"));
        assert!(stale_lock_note(&l, true).contains("does not answer"));
    }

    #[test]
    fn dead_pid_is_stale_whatever_the_port_says() {
        for p in [Probe::Ours, Probe::Foreign, Probe::Silent] {
            assert_eq!(plan_stop(false, p), StopPlan::Stale);
        }
    }

    #[test]
    fn live_pid_with_silent_port_keeps_the_lock() {
        assert_eq!(plan_stop(true, Probe::Silent), StopPlan::Stalled);
    }

    #[test]
    fn live_pid_with_foreign_listener_is_stale() {
        assert_eq!(plan_stop(true, Probe::Foreign), StopPlan::Stale);
    }

    #[test]
    fn only_our_verified_server_is_signalled() {
        assert_eq!(plan_stop(true, Probe::Ours), StopPlan::Signal);
        assert_ne!(plan_stop(true, Probe::Silent), StopPlan::Signal);
        assert_ne!(plan_stop(true, Probe::Foreign), StopPlan::Signal);
    }

    #[test]
    fn gone_when_lock_removed_even_if_pid_looks_alive() {
        // macOS: an unreaped zombie still answers kill(pid, 0).
        assert!(is_gone(Probe::Silent, false, true));
        assert!(is_gone(Probe::Foreign, false, true));
    }

    #[test]
    fn gone_when_pid_dead_even_if_lock_remains() {
        assert!(is_gone(Probe::Silent, true, false));
    }

    #[test]
    fn not_gone_while_the_server_still_answers_or_holds_its_lock() {
        assert!(!is_gone(Probe::Ours, false, false));
        assert!(!is_gone(Probe::Silent, true, true));
    }

    fn free_port() -> u16 {
        std::net::TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    #[tokio::test]
    async fn the_restart_waits_for_the_old_pid_even_when_the_port_is_free() {
        let asked = std::sync::atomic::AtomicU32::new(0);
        wait_for_handover(free_port(), Some(4242), Duration::from_secs(5), |pid| {
            assert_eq!(pid, 4242);
            // Alive for the first three looks, gone after that.
            asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 3
        })
        .await;
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 4);
    }

    #[tokio::test]
    async fn the_restart_waits_for_the_port_and_gives_up_at_the_deadline() {
        let held = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = held.local_addr().unwrap().port();
        let t = std::time::Instant::now();
        wait_for_handover(port, None, Duration::from_millis(300), |_| false).await;
        assert!(t.elapsed() >= Duration::from_millis(300));
        drop(held);
        let t = std::time::Instant::now();
        wait_for_handover(port, None, Duration::from_secs(5), |_| false).await;
        assert!(
            t.elapsed() < Duration::from_secs(1),
            "free port, no old pid: no wait"
        );
    }
}
