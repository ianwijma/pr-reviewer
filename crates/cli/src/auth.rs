//! `prr auth add github|bitbucket`: read credentials without echo, test them, store them.

use std::io::{BufRead, IsTerminal, Write};

use anyhow::{Context, Result, bail};
use prr_core::model::Forge;
use prr_server::accounts;
use prr_server::factory::{bitbucket_api_url_from_env, default_factory};
use prr_server::sync::{github_api_url_from_env, github_factory};

/// One line from `reader`; empty input is an error naming `what`.
fn read_line_from(reader: &mut impl BufRead, what: &str) -> Result<String> {
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .with_context(|| format!("cannot read the {what} from stdin"))?;
    if line.trim().is_empty() {
        bail!("no {what} given");
    }
    Ok(line)
}

/// Hidden prompt on a terminal, one line from stdin otherwise.
fn read_secret(prompt: &str, what: &str) -> Result<String> {
    let stdin = std::io::stdin();
    let raw = if stdin.is_terminal() {
        rpassword::prompt_password(prompt).with_context(|| format!("cannot read the {what}"))?
    } else {
        read_line_from(&mut stdin.lock(), what)?
    };
    if raw.trim().is_empty() {
        bail!("no {what} given");
    }
    Ok(raw)
}

/// `--email` when given, else a prompt on a terminal. Off a terminal stdin carries the
/// token, so the email must come from the flag.
fn resolve_email(flag: Option<String>, tty: bool, reader: &mut impl BufRead) -> Result<String> {
    if let Some(e) = flag {
        return Ok(e);
    }
    if !tty {
        bail!("pass --email (stdin carries only the token)");
    }
    eprint!("Atlassian email: ");
    let _ = std::io::stderr().flush();
    read_line_from(reader, "email")
}

async fn open() -> Result<(prr_core::db::Db, prr_core::secrets::Selection)> {
    let paths = prr_core::paths::Paths::from_env()?;
    paths.ensure()?;
    let db = prr_core::db::Db::open(paths.db())
        .await
        .context("open database")?;
    let selection = prr_core::secrets::select_store(&paths.tokens());
    if let Some(w) = &selection.warning {
        eprintln!("warning: {w}");
    }
    Ok((db, selection))
}

pub async fn add_github() -> Result<()> {
    let token = accounts::clean_token(&read_secret("GitHub token (input is hidden): ", "token")?)?;
    let (db, selection) = open().await?;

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

pub async fn add_bitbucket(email: Option<String>) -> Result<()> {
    let tty = std::io::stdin().is_terminal();
    let email = resolve_email(email, tty, &mut std::io::stdin().lock())?;
    let token = read_secret("Bitbucket API token (input is hidden): ", "token")?;
    let creds = accounts::clean_bitbucket(&email, &token).map_err(|e| anyhow::anyhow!("{e}"))?;
    let (db, selection) = open().await?;

    let factory = default_factory(github_api_url_from_env(), bitbucket_api_url_from_env());
    let adapter =
        factory(Forge::Bitbucket, &creds.to_json()).map_err(|e| anyhow::anyhow!("{e}"))?;
    let (account, test) =
        accounts::connect_bitbucket(&db, selection.store.as_ref(), adapter.as_ref(), &creds)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;

    println!("Connected Bitbucket account {}.", account.login);
    for w in &test.warnings {
        println!("Note: {w}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_stdin_line_is_read_and_empty_is_refused() {
        let mut r = std::io::Cursor::new(b"tok\nrest\n".to_vec());
        assert_eq!(read_line_from(&mut r, "token").unwrap().trim(), "tok");
        let mut empty = std::io::Cursor::new(b"\n".to_vec());
        assert!(read_line_from(&mut empty, "token").is_err());
    }

    #[test]
    fn email_flag_wins_and_stdin_without_flag_is_refused() {
        let mut r = std::io::Cursor::new(b"other@x.com\n".to_vec());
        assert_eq!(
            resolve_email(Some("me@x.com".into()), false, &mut r).unwrap(),
            "me@x.com"
        );
        let err = resolve_email(None, false, &mut r).unwrap_err().to_string();
        assert!(err.contains("--email"), "{err}");
    }
}
