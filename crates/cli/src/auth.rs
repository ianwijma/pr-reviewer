//! `prr auth add github`: read a token without echo, test it, store it.

use std::io::{BufRead, IsTerminal};

use anyhow::{Context, Result, bail};
use prr_server::accounts;
use prr_server::sync::{github_api_url_from_env, github_factory};

/// Hidden prompt on a terminal, one line from stdin otherwise.
fn read_token() -> Result<String> {
    let stdin = std::io::stdin();
    let raw = if stdin.is_terminal() {
        rpassword::prompt_password("GitHub token (input is hidden): ")
            .context("cannot read the token")?
    } else {
        let mut line = String::new();
        stdin
            .lock()
            .read_line(&mut line)
            .context("cannot read the token from stdin")?;
        line
    };
    if raw.trim().is_empty() {
        bail!("no token given");
    }
    Ok(raw)
}

pub async fn add_github() -> Result<()> {
    let token = accounts::clean_token(&read_token()?)?;

    let paths = prr_core::paths::Paths::from_env()?;
    paths.ensure()?;
    let db = prr_core::db::Db::open(paths.db())
        .await
        .context("open database")?;
    let selection = prr_core::secrets::select_store(&paths.tokens());
    if let Some(w) = &selection.warning {
        eprintln!("warning: {w}");
    }

    let adapter =
        github_factory(github_api_url_from_env())(&token).map_err(|e| anyhow::anyhow!("{e}"))?;
    let (account, test) =
        accounts::connect_github(&db, selection.store.as_ref(), adapter.as_ref(), &token)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;

    println!(
        "Connected GitHub account {} ({:?} token).",
        account.login, test.token_kind
    );
    if !test.scopes_found.is_empty() {
        println!("Scopes: {}", test.scopes_found.join(", "));
    }
    if !test.missing_scopes.is_empty() {
        println!("Missing: {}", test.missing_scopes.join(", "));
    }
    if !test.optional_scopes.is_empty() {
        println!("Optional: {}", test.optional_scopes.join(", "));
    }
    for w in &test.warnings {
        println!("Note: {w}");
    }
    Ok(())
}
