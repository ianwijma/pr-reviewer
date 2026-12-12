use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};

fn prr(dir: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_prr"));
    // Never reach the real api.github.com: the update check goes to a loopback port nobody listens on.
    c.env("PRR_CONFIG_DIR", dir)
        .env("PRR_RELEASES_API_URL", "http://127.0.0.1:1")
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
fn stale_lock_says_the_old_prr_is_gone() {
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
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    first_line(&mut p);
    assert!(
        prr(dir.path())
            .arg("stop")
            .output()
            .unwrap()
            .status
            .success()
    );
    let out = p.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains(&format!("pid {pid}")) && err.contains("no longer running"),
        "{err}"
    );
    assert!(!err.contains("old-FAKE"));
}

/// A database from a newer prr is refused with a clear message and left untouched.
#[test]
fn a_database_from_a_newer_prr_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("prr.db");
    // A first run creates the database; its shutdown folds the WAL into the file.
    let mut first = prr(dir.path())
        .arg("--no-open")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    first_line(&mut first);
    assert!(
        prr(dir.path())
            .arg("stop")
            .output()
            .unwrap()
            .status
            .success()
    );
    first.wait().unwrap();
    assert!(db_path.exists());
    assert!(
        !dir.path().join("prr.db-wal").exists(),
        "the WAL must be folded in first"
    );
    // `user_version` is the big-endian u32 at byte 60 of the SQLite header.
    let mut bytes = std::fs::read(&db_path).unwrap();
    bytes[60..64].copy_from_slice(&999u32.to_be_bytes());
    std::fs::write(&db_path, &bytes).unwrap();

    let out = prr(dir.path())
        .arg("--no-open")
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("newer prr") && err.contains("does not downgrade"),
        "{err}"
    );
    assert!(
        out.stdout.is_empty(),
        "no URL for a server that did not start"
    );
    assert!(!dir.path().join("prr.lock").exists());
    assert_eq!(
        std::fs::read(&db_path).unwrap(),
        bytes,
        "file must not change"
    );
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
fn stop_works_with_an_open_event_stream() {
    use std::io::{Read, Write};
    let dir = tempfile::tempdir().unwrap();
    let mut p = prr(dir.path())
        .arg("--no-open")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let url = first_line(&mut p);
    let port = port_of(&url);
    let token = url.rsplit("t=").next().unwrap().to_owned();

    // A browser tab: an SSE connection that stays open.
    let mut sse = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    sse.set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    write!(
        sse,
        "GET /api/events HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: prr_session={token}\r\n\r\n"
    )
    .unwrap();
    let mut head = [0u8; 12];
    sse.read_exact(&mut head).unwrap();
    assert!(head.starts_with(b"HTTP/1.1 200"));

    let started = std::time::Instant::now();
    let out = prr(dir.path()).arg("stop").output().unwrap();
    assert!(out.status.success());
    assert!(started.elapsed() < std::time::Duration::from_secs(7));
    assert!(!dir.path().join("prr.lock").exists());
    assert!(p.wait().unwrap().success());
    drop(sse);
}

#[test]
fn stop_does_not_signal_an_unrelated_process_behind_a_foreign_listener() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in listener.incoming().flatten().take(4) {
            let mut s = s;
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            let _ = s.write_all(
                b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\nconnection: close\r\n\r\nhello",
            );
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let mut other = Command::new("sleep").arg("30").spawn().unwrap();
    std::fs::write(
        dir.path().join("prr.lock"),
        format!(
            r#"{{"port":{port},"pid":{},"token":"old-FAKE"}}"#,
            other.id()
        ),
    )
    .unwrap();

    let out = prr(dir.path()).arg("stop").output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("stale"));
    assert!(!dir.path().join("prr.lock").exists());
    assert!(other.try_wait().unwrap().is_none());
    other.kill().unwrap();
    other.wait().unwrap();
}

#[test]
fn stop_keeps_the_lock_and_signals_nothing_when_the_pid_lives_but_the_port_is_silent() {
    let dir = tempfile::tempdir().unwrap();
    let mut other = Command::new("sleep").arg("30").spawn().unwrap();
    std::fs::write(
        dir.path().join("prr.lock"),
        format!(r#"{{"port":1,"pid":{},"token":"old-FAKE"}}"#, other.id()),
    )
    .unwrap();

    let out = prr(dir.path()).arg("stop").output().unwrap();
    assert!(!out.status.success());
    assert!(dir.path().join("prr.lock").exists());
    // Still running: try_wait gives None.
    assert!(other.try_wait().unwrap().is_none());
    other.kill().unwrap();
    other.wait().unwrap();
}
