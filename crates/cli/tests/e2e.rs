use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};

fn prr(dir: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_prr"));
    c.env("PRR_CONFIG_DIR", dir)
        .env_remove("RUST_LOG")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    c
}

fn first_line(child: &mut Child) -> String {
    let mut line = String::new();
    BufReader::new(child.stdout.as_mut().unwrap())
        .read_line(&mut line)
        .unwrap();
    line.trim().to_owned()
}

fn port_of(url: &str) -> u16 {
    url.strip_prefix("http://127.0.0.1:")
        .and_then(|r| r.split('/').next())
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| panic!("bad url line"))
}

#[test]
fn start_reuse_and_stop() {
    let dir = tempfile::tempdir().unwrap();

    let mut first = prr(dir.path())
        .arg("--no-open")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let url1 = first_line(&mut first);
    assert!(url1.starts_with("http://127.0.0.1:"), "{}", url1.len());
    assert!(url1.contains("/?t="));
    let lock_file = dir.path().join("prr.lock");
    assert!(lock_file.exists());

    // Second start reuses the running server and exits 0.
    let out = prr(dir.path()).arg("--no-open").output().unwrap();
    assert!(out.status.success());
    let url2 = String::from_utf8(out.stdout).unwrap();
    assert_eq!(port_of(url2.trim()), port_of(&url1));

    // Stop removes the lock and ends the first process.
    let out = prr(dir.path()).arg("stop").output().unwrap();
    assert!(out.status.success());
    assert!(!lock_file.exists());
    let status = first.wait().unwrap();
    assert!(status.success());
}

#[test]
fn stale_lock_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let mut dead = Command::new("true").spawn().unwrap();
    let pid = dead.id();
    dead.wait().unwrap();
    std::fs::write(
        dir.path().join("prr.lock"),
        format!(r#"{{"port":1,"pid":{pid},"token":"old-FAKE"}}"#),
    )
    .unwrap();

    let mut p = prr(dir.path())
        .arg("--no-open")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let url = first_line(&mut p);
    assert_ne!(port_of(&url), 1);
    assert!(!url.contains("old-FAKE"));

    let out = prr(dir.path()).arg("stop").output().unwrap();
    assert!(out.status.success());
    p.wait().unwrap();
}

#[test]
fn sigterm_removes_lock() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = prr(dir.path())
        .arg("--no-open")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    first_line(&mut p);
    let pid = p.id();
    let status = Command::new("kill").arg(pid.to_string()).status().unwrap();
    assert!(status.success());
    p.wait().unwrap();
    assert!(!dir.path().join("prr.lock").exists());
}

#[test]
fn stubs_print_not_implemented() {
    let dir = tempfile::tempdir().unwrap();
    for args in [&["doctor"][..], &["auth", "add", "github"][..]] {
        let out = prr(dir.path()).args(args).output().unwrap();
        assert!(out.status.success());
        assert!(String::from_utf8(out.stdout).unwrap().contains("not yet implemented"));
    }
}
