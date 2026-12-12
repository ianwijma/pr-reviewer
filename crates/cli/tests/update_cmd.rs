//! `prr update`, the restart after an update and `prr open`, with the real binary and a fake release server.

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use httpmock::Method::GET;
use httpmock::MockServer;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const TARGET: &str = env!("PRR_TARGET");
const OLD: &str = env!("CARGO_PKG_VERSION");
const NEW: &str = "9.9.9";

/// A copy of the real binary in its own directory (an update replaces the file it runs from).
struct Install {
    _dir: tempfile::TempDir,
    bin: PathBuf,
    real: PathBuf,
    cfg: tempfile::TempDir,
}

impl Install {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("prr");
        std::fs::copy(env!("CARGO_BIN_EXE_prr"), &bin).unwrap();
        // The stub of the new version hands every other command to this untouched copy.
        let real = dir.path().join("real-prr");
        std::fs::copy(env!("CARGO_BIN_EXE_prr"), &real).unwrap();
        Self {
            _dir: dir,
            bin,
            real,
            cfg: tempfile::tempdir().unwrap(),
        }
    }

    fn cmd(&self, releases: Option<&str>) -> Command {
        let mut c = Command::new(&self.bin);
        c.env("PRR_CONFIG_DIR", self.cfg.path())
            .env("REAL_PRR", &self.real)
            .env_remove("RUST_LOG")
            .env_remove("PRR_RELEASES_API_URL")
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        if let Some(r) = releases {
            c.env("PRR_RELEASES_API_URL", r);
        }
        c
    }

    fn lock(&self) -> Option<Value> {
        serde_json::from_slice(&std::fs::read(self.cfg.path().join("prr.lock")).ok()?).ok()
    }
}

impl Drop for Install {
    fn drop(&mut self) {
        // Stop whatever server is left (also the one a restart started), with the untouched copy.
        let _ = Command::new(&self.real)
            .env("PRR_CONFIG_DIR", self.cfg.path())
            .arg("stop")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn first_line(child: &mut Child) -> String {
    let mut line = String::new();
    BufReader::new(child.stdout.as_mut().unwrap())
        .read_line(&mut line)
        .unwrap();
    line.trim().to_owned()
}

/// A fake `releases/latest` for `NEW` whose archive holds a stub `prr`: it reports the new version and hands
/// every other command to the real binary (`$REAL_PRR`), so the restart really starts a server.
async fn fake_releases() -> (MockServer, String) {
    let work = tempfile::tempdir().unwrap();
    std::fs::write(
        work.path().join("prr"),
        format!("#!/bin/sh\ncase \"$1\" in --version) echo 'prr {NEW}';; *) exec \"$REAL_PRR\" \"$@\";; esac\n"),
    )
    .unwrap();
    std::fs::set_permissions(
        work.path().join("prr"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    std::fs::write(work.path().join("README.md"), "readme").unwrap();
    let out = work.path().join("a.tar.gz");
    assert!(
        Command::new("tar")
            .arg("czf")
            .arg(&out)
            .arg("-C")
            .arg(work.path())
            .args(["prr", "README.md"])
            .status()
            .unwrap()
            .success()
    );
    let archive = std::fs::read(&out).unwrap();
    let asset = format!("prr-{NEW}-{TARGET}.tar.gz");
    let sum: String = Sha256::digest(&archive)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let sums = format!("{sum}  {asset}\n");
    let server = MockServer::start_async().await;
    let release = json!({
        "tag_name": format!("v{NEW}"), "draft": false, "prerelease": false,
        "assets": [{ "name": asset }, { "name": "SHA256SUMS" }],
    });
    server
        .mock_async(|when, then| {
            when.method(GET).path("/x/releases/latest");
            then.status(200).json_body(release);
        })
        .await;
    let name = asset.clone();
    server
        .mock_async(move |when, then| {
            when.method(GET).path(format!("/x/download/v{NEW}/{name}"));
            then.status(200).body(archive);
        })
        .await;
    server
        .mock_async(move |when, then| {
            when.method(GET)
                .path(format!("/x/download/v{NEW}/SHA256SUMS"));
            then.status(200).body(sums);
        })
        .await;
    let base = format!("{}/x", server.base_url());
    (server, base)
}

fn version_of(bin: &Path) -> String {
    let mut tries = 0;
    loop {
        match Command::new(bin).arg("--version").output() {
            Ok(o) => return String::from_utf8_lossy(&o.stdout).trim().to_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 100 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => panic!("{e}"),
        }
    }
}

#[tokio::test]
async fn prr_update_check_then_update_replaces_the_binary_and_backs_up_the_database() {
    let (_server, base) = fake_releases().await;
    let inst = Install::new();
    // A first run creates the database.
    let mut first = inst
        .cmd(None)
        .arg("--no-open")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    first_line(&mut first);
    assert!(inst.cmd(None).arg("stop").status().unwrap().success());
    first.wait().unwrap();
    assert!(inst.cfg.path().join("prr.db").exists());

    let out = inst
        .cmd(Some(&base))
        .args(["update", "--check"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && said.contains(&format!("prr {NEW} is available")),
        "{said}"
    );
    assert_eq!(
        version_of(&inst.bin),
        format!("prr {OLD}"),
        "--check changes nothing"
    );

    let out = inst.cmd(Some(&base)).arg("update").output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && said.contains(&format!("updated to {NEW}")),
        "{said}"
    );
    assert_eq!(version_of(&inst.bin), format!("prr {NEW}"));
    let backup = inst.cfg.path().join(format!("prr-backup-{OLD}.db"));
    assert_eq!(
        std::fs::metadata(&backup).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[tokio::test]
async fn restart_after_an_install_keeps_the_port_and_the_session() {
    let (_server, base) = fake_releases().await;
    let inst = Install::new();
    let mut first = inst
        .cmd(Some(&base))
        .arg("--no-open")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let url = first_line(&mut first);
    let lock = inst.lock().unwrap();
    let (port, token) = (
        lock["port"].as_u64().unwrap(),
        lock["token"].as_str().unwrap().to_owned(),
    );
    let old_pid = lock["pid"].as_u64().unwrap();
    assert!(url.contains(&token));

    let http = reqwest::Client::new();
    let call = |method: reqwest::Method, path: &str| {
        http.request(method, format!("http://127.0.0.1:{port}{path}"))
            .header("cookie", format!("prr_session={token}"))
            .send()
    };
    // The startup check finds the fake release.
    let mut offered = false;
    for _ in 0..100 {
        let v: Value = call(reqwest::Method::GET, "/api/update")
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if v["available"]["version"] == NEW {
            offered = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(offered, "no offer from the fake release server");
    let r = call(reqwest::Method::POST, "/api/update/install")
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["installed"], NEW);
    assert_eq!(version_of(&inst.bin), format!("prr {NEW}"));

    // Restart now: the same port answers again, as another process, with the same cookie.
    let r = call(reqwest::Method::POST, "/api/update/restart")
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    first.wait().unwrap();
    let mut new_pid = old_pid;
    for _ in 0..200 {
        if let Some(l) = inst.lock()
            && l["pid"].as_u64() != Some(old_pid)
            && let Ok(r) = call(reqwest::Method::GET, "/api/update").await
            && r.status() == 200
        {
            assert_eq!(l["port"].as_u64(), Some(port), "same port");
            assert_eq!(
                l["token"].as_str(),
                Some(token.as_str()),
                "same session token"
            );
            new_pid = l["pid"].as_u64().unwrap();
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_ne!(new_pid, old_pid, "the new process did not take over");
    // The token never appears on a command line.
    let cmdline = std::fs::read(format!("/proc/{new_pid}/cmdline")).unwrap_or_default();
    assert!(!String::from_utf8_lossy(&cmdline).contains(&token));
    // The old tab's cookie still works and a wrong one does not.
    let r = http
        .get(format!("http://127.0.0.1:{port}/api/update"))
        .header("cookie", "prr_session=wrong")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
}

#[tokio::test]
async fn prr_open_starts_or_reuses_the_server_and_lands_on_the_review_route() {
    let inst = Install::new();
    let mut first = inst
        .cmd(None)
        .args([
            "--no-open",
            "open",
            "https://github.com/acme/web/pull/42/files",
        ])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let url = first_line(&mut first);
    assert!(
        url.contains("/?t=") && url.ends_with("&next=github%3Agithub.com%2Facme%2Fweb%2342"),
        "{}",
        url.len()
    );
    let no_follow = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let r = no_follow.get(&url).send().await.unwrap();
    assert_eq!(r.status(), 303);
    assert_eq!(
        r.headers()["location"],
        "/pr/github%3Agithub.com%2Facme%2Fweb%2342"
    );
    assert!(
        r.headers()["set-cookie"]
            .to_str()
            .unwrap()
            .starts_with("prr_session=")
    );

    // A second `prr open` (Bitbucket) reuses the running server.
    let out = inst
        .cmd(None)
        .args([
            "--no-open",
            "open",
            "https://bitbucket.org/acme/web/pull-requests/7",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let second = String::from_utf8(out.stdout).unwrap();
    let port = |u: &str| {
        u.split("127.0.0.1:")
            .nth(1)
            .unwrap()
            .split('/')
            .next()
            .unwrap()
            .to_owned()
    };
    assert_eq!(port(second.trim()), port(&url), "same server");
    assert!(
        second
            .trim()
            .ends_with("&next=bitbucket%3Abitbucket.org%2Facme%2Fweb%237"),
        "{}",
        second.len()
    );

    // The redirect target is never taken from the query as it is.
    let bad = url.split("&next=").next().unwrap().to_owned() + "&next=%2F%2Fevil.example";
    let r = no_follow.get(&bad).send().await.unwrap();
    assert_eq!(
        r.headers()["location"],
        "/pr/%2F%2Fevil.example",
        "one path segment below /pr/, never another host"
    );

    assert!(inst.cmd(None).arg("stop").status().unwrap().success());
    first.wait().unwrap();
}

#[test]
fn prr_open_with_an_unknown_url_says_so_and_starts_nothing() {
    let inst = Install::new();
    for (url, needle) in [
        (
            "https://gitlab.com/a/b/merge_requests/1",
            "github.com and bitbucket.org",
        ),
        ("https://github.com/acme/web", "Expected"),
        ("not a url", "not a pull request URL"),
    ] {
        let out = inst
            .cmd(None)
            .args(["--no-open", "open", url])
            .stderr(Stdio::piped())
            .stdout(Stdio::piped())
            .output()
            .unwrap();
        assert!(!out.status.success(), "{url}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(needle), "{url}: {err}");
        assert!(
            out.stdout.is_empty(),
            "no URL for a server that did not start"
        );
    }
    assert!(inst.lock().is_none(), "no server was started");
}
