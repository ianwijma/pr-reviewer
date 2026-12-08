//! `prr` command line: start the server (and open the browser), stop it, small stubs.

mod auth;
mod doctor;
mod live;
mod lock;
mod ui;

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
        None => start(cli.no_open).await,
        Some(Cmd::Stop) => stop().await,
        Some(Cmd::Auth {
            command: AuthCmd::Add {
                forge: Forge::Github,
            },
        }) => auth::add_github().await,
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

async fn start(no_open: bool) -> Result<()> {
    let paths = prr_core::paths::Paths::from_env()?;
    let dir = paths.dir().to_path_buf();
    if let Some(existing) = lock::read(&dir) {
        if lock::pid_alive(existing.pid) && healthy(existing.port).await {
            announce(&existing.url(), no_open);
            return Ok(());
        }
        tracing::info!("replacing stale lock file");
    }

    paths.ensure()?;
    let db = prr_core::db::Db::open(paths.db())
        .await
        .context("open database")?;
    let token = new_token();
    let signals = shutdown_signal().await?;
    let cfg = prr_server::ServerConfig::new(0, token.clone(), Arc::new(ui::EmbeddedUi), paths, db);
    let (addr, handle) = prr_server::serve(cfg, signals).await?;
    let mine = Lock {
        port: addr.port(),
        pid: std::process::id(),
        token,
    };
    if let Err(e) = lock::write(&dir, &mine) {
        handle.abort();
        return Err(e);
    }
    announce(&mine.url(), no_open);

    let res = handle.await.context("server task");
    lock::remove_if_pid(&dir, mine.pid);
    res?
}

async fn stop() -> Result<()> {
    let dir = prr_core::paths::config_dir()?;
    let Some(l) = lock::read(&dir) else {
        println!("prr is not running");
        return Ok(());
    };
    // A pid alone proves nothing (it may have been reused). Signal it only when
    // the lock's port answers as prr and accepts the lock's token.
    if !is_our_server(&l).await {
        lock::remove(&dir);
        println!("removed a stale lock (no prr server answers on its port); nothing was stopped");
        return Ok(());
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
    if !wait_until_gone(&l).await {
        anyhow::bail!(
            "prr (pid {}) did not stop within {} s; the lock file is kept",
            l.pid,
            STOP_WAIT.as_secs()
        );
    }
    lock::remove(&dir);
    println!("prr stopped");
    Ok(())
}

/// The server's own graceful shutdown ends after 3 s at most.
const STOP_WAIT: Duration = Duration::from_secs(8);

/// The lock's port answers `/api/health` and accepts the lock's token.
async fn is_our_server(l: &Lock) -> bool {
    if !lock::pid_alive(l.pid) || !healthy(l.port).await {
        return false;
    }
    let Ok(c) = http() else { return false };
    c.get(format!("http://127.0.0.1:{}/api/state", l.port))
        .header("cookie", format!("prr_session={}", l.token))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
}

/// Gone means: health no longer answers and the pid is gone.
async fn wait_until_gone(l: &Lock) -> bool {
    let deadline = tokio::time::Instant::now() + STOP_WAIT;
    loop {
        if !lock::pid_alive(l.pid) && !healthy(l.port).await {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
