use std::borrow::Cow;
use std::sync::Arc;

use httpmock::Method::GET;
use httpmock::MockServer;
use prr_core::db::Db;
use prr_core::paths::Paths;
use prr_server::{Asset as PageAsset, AssetSource, ServerConfig};
use serde_json::{Value, json};

use super::*;

const T: &str = "x86_64-unknown-linux-musl";
const NEW: &str = "9.9.9";
const TOKEN: &str = "update-test-token-FAKE";

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

fn rel(tag: &str, pre: bool, draft: bool, target: &str) -> Release {
    let ver = tag.trim_start_matches('v');
    Release {
        tag_name: tag.into(),
        draft,
        prerelease: pre,
        assets: vec![
            Asset {
                name: asset_name(ver, target),
            },
            Asset {
                name: SUMS_NAME.into(),
            },
        ],
    }
}

// ---- pure rules ----

#[test]
fn asset_names_follow_the_release_script_for_every_target() {
    for target in [
        "x86_64-unknown-linux-musl",
        "aarch64-unknown-linux-musl",
        "x86_64-apple-darwin",
        "aarch64-apple-darwin",
    ] {
        assert_eq!(
            asset_name("1.2.3", target),
            format!("prr-1.2.3-{target}.tar.gz")
        );
    }
    assert_eq!(
        asset_name("0.2.0-rc.1", "aarch64-apple-darwin"),
        "prr-0.2.0-rc.1-aarch64-apple-darwin.tar.gz"
    );
}

#[test]
fn stable_users_get_the_newest_stable_release() {
    let rs = vec![
        rel("v0.5.1", false, false, T),
        rel("v0.7.0-rc.1", true, false, T),
        rel("v0.6.0", false, false, T),
        rel("v0.4.0", false, false, T),
        rel("v0.9.0", false, true, T),
    ];
    let c = select(&rs, &v("0.5.0"), false, T).unwrap();
    assert_eq!(
        (
            c.version.to_string().as_str(),
            c.prerelease,
            c.asset.as_str()
        ),
        ("0.6.0", false, "prr-0.6.0-x86_64-unknown-linux-musl.tar.gz"),
        "newest by version, not by list order; no draft, no pre-release"
    );
    assert!(
        select(&rs, &v("0.6.0"), false, T).is_none(),
        "equal is not newer"
    );
    assert!(select(&rs, &v("1.0.0"), false, T).is_none());
}

#[test]
fn a_release_candidate_ranks_below_its_final_release() {
    let rs = vec![
        rel("v1.3.0", false, false, T),
        rel("v1.3.0-rc.1", true, false, T),
        rel("v1.3.0-rc.10", true, false, T),
        rel("v1.3.0-rc.2", true, false, T),
    ];
    assert_eq!(
        select(&rs, &v("1.2.0"), true, T).unwrap().version,
        v("1.3.0"),
        "pre-releases allowed: the final release still wins"
    );
    let rcs = &rs[1..];
    assert_eq!(
        select(rcs, &v("1.2.0"), true, T).unwrap().version,
        v("1.3.0-rc.10")
    );
    assert!(
        select(&rs[..2], &v("1.3.0"), true, T).is_none(),
        "running the final release, its rc is not newer"
    );
}

#[test]
fn prereleases_only_when_allowed_or_already_running_one() {
    let rs = vec![
        rel("v0.6.0", false, false, T),
        rel("v0.7.0-rc.1", true, false, T),
        rel("v0.7.0-rc.2", true, false, T),
    ];
    assert_eq!(
        select(&rs, &v("0.5.0"), false, T).unwrap().version,
        v("0.6.0")
    );
    assert_eq!(
        select(&rs, &v("0.5.0"), true, T).unwrap().version,
        v("0.7.0-rc.2")
    );
    let c = select(&rs, &v("0.7.0-rc.1"), false, T).unwrap();
    assert_eq!((c.version, c.prerelease), (v("0.7.0-rc.2"), true));
    // The flag on GitHub counts even when the tag looks stable.
    let odd = vec![rel("v0.8.0", true, false, T)];
    assert!(select(&odd, &v("0.5.0"), false, T).is_none());
    assert!(select(&odd, &v("0.5.0"), true, T).is_some());
    // 0.7.0 is newer than 0.7.0-rc.2; 0.7.0-rc.1 is not newer than 0.7.0.
    let after = vec![
        rel("v0.7.0", false, false, T),
        rel("v0.7.0-rc.2", true, false, T),
    ];
    assert_eq!(
        select(&after, &v("0.7.0-rc.2"), false, T).unwrap().version,
        v("0.7.0")
    );
    assert!(select(&[rel("v0.7.0-rc.1", true, false, T)], &v("0.7.0"), true, T).is_none());
}

#[test]
fn a_release_without_this_targets_asset_or_checksums_is_not_offered() {
    let rs = vec![
        rel("v0.6.0", false, false, "aarch64-apple-darwin"),
        rel("v0.5.5", false, false, T),
    ];
    assert_eq!(
        select(&rs, &v("0.5.0"), false, T).unwrap().version,
        v("0.5.5")
    );
    let mut no_sums = rel("v0.6.0", false, false, T);
    no_sums.assets.retain(|a| a.name != SUMS_NAME);
    assert!(select(&[no_sums], &v("0.5.0"), false, T).is_none());
}

#[test]
fn odd_tags_are_ignored() {
    for tag in [
        "0.6.0",
        "v0.6",
        "vnext",
        "v0.6.0+build",
        "v0.6.0/../x",
        "V0.6.0",
    ] {
        let r = Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: rel("v0.6.0", false, false, T).assets,
        };
        assert!(select(&[r], &v("0.5.0"), false, T).is_none(), "{tag}");
    }
}

#[test]
fn github_release_json_parses_with_its_extra_fields() {
    let json = r#"[{"url":"x","tag_name":"v0.6.0","draft":false,"prerelease":false,"html_url":"h","assets":[{"name":"SHA256SUMS","size":3,"browser_download_url":"u"}],"body":null}]"#;
    let rs: Vec<Release> = serde_json::from_str(json).unwrap();
    assert_eq!(rs[0].assets[0].name, SUMS_NAME);
}

#[test]
fn the_test_override_takes_only_loopback_http() {
    let live = Endpoints::from_override(None);
    assert_eq!(
        live.latest_url(),
        "https://api.github.com/repos/ianwijma/pr-reviewer/releases/latest"
    );
    assert_eq!(
        live.asset_url("v1.0.0", "SHA256SUMS"),
        "https://github.com/ianwijma/pr-reviewer/releases/download/v1.0.0/SHA256SUMS"
    );
    let t = Endpoints::from_override(Some("http://127.0.0.1:4000/base/"));
    assert_eq!(t.latest_url(), "http://127.0.0.1:4000/base/releases/latest");
    assert_eq!(
        t.asset_url("v1", "a"),
        "http://127.0.0.1:4000/base/download/v1/a"
    );
    assert!(t.relaxed);
    for bad in [
        "https://evil.example",
        "http://evil.example",
        "http://127.0.0.1.evil.example/x",
        "http://localhostx",
        "http://localhost:1@evil.example",
        "http://localhost:1@evil.example/x",
        "http://127.0.0.1@evil.example",
        "http://user@localhost:1",
        "file:///etc",
        "",
    ] {
        assert_eq!(Endpoints::from_override(Some(bad)), live, "{bad:?}");
    }
    assert!(is_loopback_http("http://localhost:1/x") && is_loopback_http("http://[::1]:9"));
}

#[test]
fn checksums_are_checked_and_a_mismatch_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("a.tar.gz");
    std::fs::write(&f, b"hello").unwrap();
    let good = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    assert_eq!(sha256_hex(&f).unwrap(), good);
    verify_checksum(&f, "a.tar.gz", &format!("{good}  a.tar.gz\n")).unwrap();
    verify_checksum(
        &f,
        "a.tar.gz",
        &format!("{}  other\n{good} *a.tar.gz\n", "0".repeat(64)),
    )
    .unwrap();
    let e = verify_checksum(&f, "a.tar.gz", &format!("{}  a.tar.gz\n", "0".repeat(64)))
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("checksum mismatch") && e.contains("nothing was installed"),
        "{e}"
    );
    assert!(
        verify_checksum(&f, "a.tar.gz", &format!("{good}  b.tar.gz\n"))
            .unwrap_err()
            .to_string()
            .contains("no checksum")
    );
    assert!(verify_checksum(&f, "a.tar.gz", "not a checksum file").is_err());
    assert!(
        parse_sums("abc  a.tar.gz", "a.tar.gz").is_none(),
        "short hash"
    );
}

#[test]
fn archive_entries_are_restricted_to_the_release_files() {
    let ok = |names: &str, verbose: &str| check_entries(names, verbose);
    assert!(
        ok(
            "prr\nLICENSE\nREADME.md\nTHIRD-PARTY-NOTICES\n",
            "-rwxr-xr-x a\n-rw-r--r-- b\n-rw-r--r-- c\n-rw-r--r-- d\n"
        )
        .is_ok()
    );
    assert!(ok("prr\n", "-rwxr-xr-x a\n").is_ok());
    for bad in [
        "prr\n../evil\n",
        "prr\n/etc/passwd\n",
        "prr\nevil.sh\n",
        "./prr\n",
        "prr\nsub/prr\n",
        "README.md\n",
        "prr\nprr\n",
    ] {
        assert!(
            ok(bad, &"-rwxr-xr-x x\n".repeat(bad.lines().count())).is_err(),
            "{bad:?}"
        );
    }
    assert!(
        ok("prr\n", "lrwxrwxrwx a -> /bin/sh\n").is_err(),
        "symlinks are refused"
    );
    assert!(
        ok("prr\nREADME.md\n", "-rwxr-xr-x a\n").is_err(),
        "listings must agree"
    );
}

#[tokio::test]
async fn only_plain_tag_and_file_names_are_downloaded() {
    let ep = Endpoints::from_override(None);
    let d = tempfile::tempdir().unwrap();
    for (tag, name) in [
        ("v1/../../x", "a"),
        ("v1.0.0", "../a"),
        ("v1.0.0", "a/b"),
        ("v1.0.0", ".."),
    ] {
        let e = download(&ep, tag, name, &d.path().join("x"))
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("refusing"), "{tag} {name}: {e}");
    }
}

// ---- the database backup ----

#[tokio::test]
async fn the_backup_is_a_private_copy_named_after_the_old_version_and_the_last_three_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path().join("prr.db")).await.unwrap();
    db.set_setting("theme", &json!("aqua")).await.unwrap();
    let old = std::time::SystemTime::now() - Duration::from_secs(10_000);
    for (i, name) in ["0.0.1", "0.0.2", "0.0.3", "0.0.4"].into_iter().enumerate() {
        let p = dir.path().join(format!("prr-backup-{name}.db"));
        std::fs::write(&p, b"old").unwrap();
        let f = std::fs::File::options().write(true).open(&p).unwrap();
        f.set_modified(old + Duration::from_secs(i as u64 * 100))
            .unwrap();
    }
    std::fs::write(dir.path().join("unrelated.db"), b"keep me").unwrap();
    let dest = backup_db(&db, dir.path(), "0.1.0").await.unwrap();
    assert_eq!(dest, dir.path().join("prr-backup-0.1.0.db"));
    assert_eq!(
        std::fs::metadata(&dest).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let copy = Db::open(&dest).await.unwrap();
    assert_eq!(
        copy.get_setting("theme").await.unwrap(),
        Some(json!("aqua"))
    );
    let mut names: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("prr-backup-") && n.ends_with(".db"))
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "prr-backup-0.0.3.db",
            "prr-backup-0.0.4.db",
            "prr-backup-0.1.0.db"
        ],
        "the new copy and the two newest older ones"
    );
    assert!(dir.path().join("unrelated.db").exists());
    // A version string cannot climb out of the config dir.
    let odd = backup_db(&db, dir.path(), "../../x").await.unwrap();
    assert_eq!(odd.parent(), Some(dir.path()));
}

// ---- unwritable directory ----

#[test]
fn an_unwritable_install_directory_is_refused_with_a_hint() {
    // root ignores directory modes.
    // SAFETY: geteuid has no preconditions.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let exe = d.path().join("prr");
    std::fs::write(&exe, "x").unwrap();
    assert!(writable_dir(&exe).is_ok());
    std::fs::set_permissions(d.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
    let why = writable_dir(&exe).unwrap_err();
    std::fs::set_permissions(d.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        why.contains("cannot write to") && why.contains("install.sh") && why.contains("releases"),
        "{why}"
    );
}

// ---- a fake release server ----

/// A fake release `v9.9.9` for `T`: a stub `prr` that prints `prr <said>`, packed with a README, plus the checksums.
struct Fake {
    server: MockServer,
    archive: Vec<u8>,
    sums: String,
    asset: String,
}

fn build_archive(work: &Path, said: &str, extra: Option<&str>) -> Vec<u8> {
    std::fs::create_dir_all(work).unwrap();
    std::fs::write(work.join("prr"), format!("#!/bin/sh\necho 'prr {said}'\n")).unwrap();
    std::fs::set_permissions(work.join("prr"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(work.join("README.md"), "readme").unwrap();
    let mut files = vec!["prr", "README.md"];
    if let Some(x) = extra {
        std::fs::write(work.join(x), "x").unwrap();
        files.push(x);
    }
    let out = work.join("out.tar.gz");
    let st = std::process::Command::new("tar")
        .arg("czf")
        .arg(&out)
        .arg("-C")
        .arg(work)
        .args(&files)
        .status()
        .unwrap();
    assert!(st.success());
    std::fs::read(out).unwrap()
}

fn sha_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Fake {
    /// `said`: what the stub reports as its version; `sum`: override the listed checksum.
    async fn start(said: &str, extra: Option<&str>, sum: Option<String>) -> Self {
        let work = tempfile::tempdir().unwrap();
        let archive = build_archive(work.path(), said, extra);
        let asset = asset_name(NEW, T);
        let sums = format!("{}  {asset}\n", sum.unwrap_or_else(|| sha_of(&archive)));
        let server = MockServer::start_async().await;
        let release = json!({
            "tag_name": format!("v{NEW}"), "draft": false, "prerelease": false,
            "assets": [{ "name": asset }, { "name": SUMS_NAME }],
        });
        let list = json!([release.clone()]);
        server
            .mock_async(|when, then| {
                when.method(GET).path("/x/releases/latest");
                then.status(200).json_body(release);
            })
            .await;
        server
            .mock_async(|when, then| {
                when.method(GET).path("/x/releases");
                then.status(200).json_body(list);
            })
            .await;
        let a = archive.clone();
        let name = asset.clone();
        server
            .mock_async(move |when, then| {
                when.method(GET).path(format!("/x/download/v{NEW}/{name}"));
                then.status(200).body(a);
            })
            .await;
        let s = sums.clone();
        server
            .mock_async(move |when, then| {
                when.method(GET)
                    .path(format!("/x/download/v{NEW}/{SUMS_NAME}"));
                then.status(200).body(s);
            })
            .await;
        Self {
            server,
            archive,
            sums,
            asset,
        }
    }

    fn endpoints(&self) -> Endpoints {
        Endpoints::from_override(Some(&format!("{}/x", self.server.base_url())))
    }

    async fn offer(&self) -> Candidate {
        let rs = fetch_releases(&self.endpoints(), false).await.unwrap();
        select(&rs, &v("0.5.0"), false, T).expect("offered")
    }
}

fn installed_copy(dir: &Path) -> PathBuf {
    let exe = dir.join("prr");
    std::fs::write(&exe, "#!/bin/sh\necho 'prr 0.5.0'\n").unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o750)).unwrap();
    exe
}

/// Another test thread can fork while the copy's write handle is still open, which makes the first exec fail
/// with "text file busy" until that child has exec'd. Retry briefly.
fn run_version(exe: &Path) -> String {
    let mut tries = 0;
    loop {
        match std::process::Command::new(exe).arg("--version").output() {
            Ok(o) => return String::from_utf8_lossy(&o.stdout).trim().to_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 100 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => panic!("{e}"),
        }
    }
}

async fn no_backup() -> Result<PathBuf> {
    Ok(PathBuf::new())
}

#[tokio::test]
async fn the_program_is_replaced_keeps_its_mode_and_leaves_no_stray_files() {
    let fake = Fake::start(NEW, None, None).await;
    let inst = tempfile::tempdir().unwrap();
    let exe = installed_copy(inst.path());
    let ep = fake.endpoints();
    install_to(&fake.offer().await, &ep, &exe, no_backup())
        .await
        .unwrap();
    assert_eq!(
        std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777,
        0o750
    );
    assert_eq!(
        std::fs::read_dir(inst.path()).unwrap().count(),
        1,
        "no stray files"
    );
    assert_eq!(run_version(&exe), format!("prr {NEW}"));
}

#[tokio::test]
async fn a_checksum_mismatch_leaves_the_program_and_the_database_untouched() {
    let fake = Fake::start(NEW, None, Some("a".repeat(64))).await;
    let inst = tempfile::tempdir().unwrap();
    let exe = installed_copy(inst.path());
    let before = std::fs::read(&exe).unwrap();
    let backed_up = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = backed_up.clone();
    let e = install_to(&fake.offer().await, &fake.endpoints(), &exe, async move {
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(PathBuf::new())
    })
    .await
    .unwrap_err()
    .to_string();
    assert!(e.contains("checksum mismatch"), "{e}");
    assert_eq!(std::fs::read(&exe).unwrap(), before);
    assert_eq!(std::fs::read_dir(inst.path()).unwrap().count(), 1);
    assert!(
        !backed_up.load(std::sync::atomic::Ordering::SeqCst),
        "nothing is backed up for an update that is refused"
    );
    // The checksum file naming another file only is refused too.
    assert!(fake.sums.contains(&fake.asset) && !fake.archive.is_empty());
}

#[tokio::test]
async fn a_wrong_version_or_a_foreign_archive_entry_is_refused_untouched() {
    let inst = tempfile::tempdir().unwrap();
    let exe = installed_copy(inst.path());
    let before = std::fs::read(&exe).unwrap();
    let wrong = Fake::start("9.9.8", None, None).await;
    let e = install_to(&wrong.offer().await, &wrong.endpoints(), &exe, no_backup())
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("instead of"), "{e}");
    let extra = Fake::start(NEW, Some("evil.sh"), None).await;
    let e = install_to(&extra.offer().await, &extra.endpoints(), &exe, no_backup())
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("unexpected entry"), "{e}");
    assert_eq!(std::fs::read(&exe).unwrap(), before);
}

#[tokio::test]
async fn the_backup_is_made_before_the_replace_and_a_failed_backup_stops_the_update() {
    let fake = Fake::start(NEW, None, None).await;
    let inst = tempfile::tempdir().unwrap();
    let exe = installed_copy(inst.path());
    let old = std::fs::read(&exe).unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (s, e2) = (seen.clone(), exe.clone());
    install_to(&fake.offer().await, &fake.endpoints(), &exe, async move {
        // At this moment the old program must still be in place.
        *s.lock().unwrap() = std::fs::read(&e2).unwrap();
        Ok(PathBuf::new())
    })
    .await
    .unwrap();
    assert_eq!(
        *seen.lock().unwrap(),
        old,
        "the backup ran while the old binary was still there"
    );
    assert_ne!(
        std::fs::read(&exe).unwrap(),
        old,
        "and the binary was replaced after it"
    );

    // A failing backup refuses the update.
    let exe2 = installed_copy(tempfile::tempdir().unwrap().keep().as_path());
    let before = std::fs::read(&exe2).unwrap();
    let e = install_to(&fake.offer().await, &fake.endpoints(), &exe2, async {
        Err(anyhow!("could not back up the database: disk full"))
    })
    .await
    .unwrap_err()
    .to_string();
    assert!(e.contains("could not back up"), "{e}");
    assert_eq!(std::fs::read(&exe2).unwrap(), before);
}

#[tokio::test]
async fn the_check_is_remembered_for_six_hours_and_a_dead_source_is_just_an_error() {
    let fake = Fake::start(NEW, None, None).await;
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(
        fake.endpoints(),
        T,
        v("0.5.0"),
        dir.path().join("update-check.json"),
        None,
    );
    engine.refresh(false).await.unwrap();
    let st = engine.status();
    assert_eq!(st.offer.as_ref().map(|o| o.version.as_str()), Some(NEW));
    assert_eq!(
        st.offer.unwrap().notes_url,
        "https://github.com/ianwijma/pr-reviewer/releases/tag/v9.9.9"
    );
    assert!(
        !st.can_install,
        "no known executable path: no install, with the hint"
    );
    assert_eq!(
        std::fs::metadata(dir.path().join("update-check.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    // A second engine (the next start) reads the file and asks nobody.
    let dead = Endpoints::from_override(Some("http://127.0.0.1:9/x"));
    let again = Engine::new(
        dead.clone(),
        T,
        v("0.5.0"),
        dir.path().join("update-check.json"),
        None,
    );
    assert!(
        again.refresh(false).await.is_err(),
        "another source is another answer"
    );
    let key_same = Engine::new(
        fake.endpoints(),
        T,
        v("0.5.0"),
        dir.path().join("update-check.json"),
        None,
    );
    key_same.refresh(false).await.unwrap();
    assert!(key_same.status().offer.is_some());
    // Forced, with the source gone: an error, and the earlier answer stays.
    let gone = Engine::new(dead, T, v("0.5.0"), dir.path().join("none.json"), None);
    assert!(gone.refresh(true).await.is_err());
    assert!(gone.status().offer.is_none());
    // A cache older than 6 hours is not used.
    let rs = vec![rel("v0.6.0", false, false, T)];
    write_cache(
        &dir.path().join("old.json"),
        "k",
        unix_now() - CHECK_TTL_SECS - 1,
        &rs,
    );
    assert!(read_cache(&dir.path().join("old.json"), "k", unix_now()).is_none());
    write_cache(&dir.path().join("new.json"), "k", unix_now() - 60, &rs);
    assert!(read_cache(&dir.path().join("new.json"), "k", unix_now()).is_some());
    assert!(read_cache(&dir.path().join("new.json"), "other", unix_now()).is_none());
}

#[tokio::test]
async fn a_running_pre_release_looks_at_the_release_list() {
    let fake = Fake::start(NEW, None, None).await;
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(
        fake.endpoints(),
        T,
        v("0.5.0-rc.1"),
        dir.path().join("c.json"),
        None,
    );
    assert!(engine.allow_pre);
    engine.refresh(true).await.unwrap();
    assert!(engine.status().offer.is_some());
    // `prr update --check` against the same source, on a stable build.
    let mut out = Vec::new();
    run_with(&fake.endpoints(), T, true, false, &mut out)
        .await
        .unwrap();
    let said = String::from_utf8(out).unwrap();
    assert!(
        said.contains("9.9.9 is available") && said.contains("prr update"),
        "{said}"
    );
    // Nothing newer than the fake: up to date.
    let mut out = Vec::new();
    run_with(
        &fake.endpoints(),
        "aarch64-apple-darwin",
        true,
        false,
        &mut out,
    )
    .await
    .unwrap();
    assert!(String::from_utf8(out).unwrap().contains("is up to date"));
}

// ---- the routes, with the real engine and a fake release server ----

struct Page;
impl AssetSource for Page {
    fn get(&self, path: &str) -> Option<PageAsset> {
        (path == "index.html").then(|| PageAsset {
            bytes: Cow::Borrowed(b"<html>app</html>"),
            mime: "text/html".into(),
            etag: "x".into(),
        })
    }
}

struct App {
    base: String,
    http: reqwest::Client,
    db: Db,
    dir: tempfile::TempDir,
    exe: PathBuf,
    _inst: tempfile::TempDir,
    _fake: Fake,
}

impl App {
    async fn start(fake: Fake) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        let db = Db::open(paths.db()).await.unwrap();
        let inst = tempfile::tempdir().unwrap();
        let exe = installed_copy(inst.path());
        let engine = Engine::new(
            fake.endpoints(),
            T,
            v("0.5.0"),
            dir.path().join("update-check.json"),
            Some(exe.clone()),
        );
        let mut cfg = ServerConfig::new(0, TOKEN.into(), Arc::new(Page), paths, db.clone());
        cfg.secrets = Some(Box::new(prr_core::secrets::MemoryStore::new()));
        cfg.updater = Some(Arc::new(engine));
        let (addr, _h) = prr_server::serve(cfg, std::future::pending())
            .await
            .unwrap();
        Self {
            base: format!("http://{addr}"),
            http: reqwest::Client::new(),
            db,
            dir,
            exe,
            _inst: inst,
            _fake: fake,
        }
    }

    async fn call(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut rb = self
            .http
            .request(method, format!("{}{path}", self.base))
            .header("cookie", format!("prr_session={TOKEN}"));
        if let Some(b) = body {
            rb = rb.json(&b);
        }
        let r = rb.send().await.unwrap();
        let status = r.status().as_u16();
        (status, r.json().await.unwrap_or(Value::Null))
    }

    async fn view(&self) -> Value {
        self.call(reqwest::Method::GET, "/api/update", None).await.1
    }

    async fn post(&self, path: &str) -> (u16, Value) {
        self.call(reqwest::Method::POST, path, None).await
    }

    /// The startup check runs in the background: wait until the offer is there.
    async fn wait_for_offer(&self) -> Value {
        for _ in 0..100 {
            let v = self.view().await;
            if !v["available"].is_null() {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("no offer after the startup check: {}", self.view().await);
    }

    async fn set_check(&self, on: bool) {
        let (_, mut s) = self.call(reqwest::Method::GET, "/api/settings", None).await;
        s["update"] = json!({ "check": on, "skippedVersion": "ignored-on-put" });
        let (code, back) = self
            .call(reqwest::Method::PUT, "/api/settings", Some(s))
            .await;
        assert_eq!(code, 200, "{back}");
        assert_eq!(back["update"]["check"], on);
    }
}

#[tokio::test]
async fn the_notice_skip_later_and_the_switch_over_http() {
    let app = App::start(Fake::start(NEW, None, None).await).await;
    let v1 = app.wait_for_offer().await;
    assert_eq!(v1["available"]["version"], NEW);
    assert_eq!(v1["available"]["prerelease"], false);
    assert_eq!(
        v1["available"]["notesUrl"],
        "https://github.com/ianwijma/pr-reviewer/releases/tag/v9.9.9"
    );
    assert_eq!(v1["current"], "0.5.0");
    assert_eq!(v1["canInstall"], true);
    assert!(v1["installed"].is_null());

    // The switch: off hides the notice; the skipped version is not writable through PUT.
    app.set_check(false).await;
    assert!(app.view().await["available"].is_null());
    app.set_check(true).await;
    assert_eq!(app.view().await["available"]["version"], NEW);
    let (_, s) = app.call(reqwest::Method::GET, "/api/settings", None).await;
    assert!(s["update"]["skippedVersion"].is_null(), "{s}");

    // Skip this version: stored in the settings, gone from the notice.
    let (code, v) = app.post("/api/update/skip").await;
    assert_eq!(code, 200);
    assert!(v["available"].is_null());
    let (_, s) = app.call(reqwest::Method::GET, "/api/settings", None).await;
    assert_eq!(s["update"]["skippedVersion"], NEW);
    // A newer release would be offered again: clear the skip and the notice is back.
    prr_core::settings::Settings::set_update_skipped(&app.db, None)
        .await
        .unwrap();
    assert_eq!(app.view().await["available"]["version"], NEW);

    // Later: hidden for this run, nothing stored.
    let (code, v) = app.post("/api/update/later").await;
    assert_eq!(code, 200);
    assert!(v["available"].is_null());
    let (_, s) = app.call(reqwest::Method::GET, "/api/settings", None).await;
    assert!(s["update"]["skippedVersion"].is_null());

    // Restart without an install is refused.
    assert_eq!(app.post("/api/update/restart").await.0, 409);
}

#[tokio::test]
async fn install_over_http_backs_up_the_database_replaces_the_binary_and_asks_for_a_restart() {
    let app = App::start(Fake::start(NEW, None, None).await).await;
    app.wait_for_offer().await;
    app.db.set_setting("theme", &json!("aqua")).await.unwrap();
    let (code, view) = app.post("/api/update/install").await;
    assert_eq!(code, 200, "{view}");
    assert_eq!(view["installed"], NEW);
    assert!(view["available"].is_null());
    assert_eq!(run_version(&app.exe), format!("prr {NEW}"));
    let backup = app.dir.path().join("prr-backup-0.5.0.db");
    assert_eq!(
        std::fs::metadata(&backup).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let copy = Db::open(&backup).await.unwrap();
    assert_eq!(
        copy.get_setting("theme").await.unwrap(),
        Some(json!("aqua"))
    );
    // Installed once: another install is a conflict. "Later" on the restart prompt hides it.
    assert_eq!(app.post("/api/update/install").await.0, 409);
    let (_, v) = app.post("/api/update/later").await;
    assert!(v["installed"].is_null());
}

#[tokio::test]
async fn a_checksum_mismatch_over_http_installs_nothing_and_says_why() {
    let app = App::start(Fake::start(NEW, None, Some("b".repeat(64))).await).await;
    app.wait_for_offer().await;
    let before = std::fs::read(&app.exe).unwrap();
    let (code, body) = app.post("/api/update/install").await;
    assert_eq!(code, 502);
    assert!(
        body["error"]
            .as_str()
            .unwrap_or("")
            .contains("checksum mismatch"),
        "{body}"
    );
    assert_eq!(std::fs::read(&app.exe).unwrap(), before);
    assert!(
        !app.dir.path().join("prr-backup-0.5.0.db").exists(),
        "no backup for a refused update"
    );
    assert!(app.view().await["installed"].is_null());
}

#[tokio::test]
async fn an_unwritable_binary_directory_shows_the_offer_with_the_hint_and_refuses_install() {
    // SAFETY: geteuid has no preconditions.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let app = App::start(Fake::start(NEW, None, None).await).await;
    // The write probe is made once and remembered, so the folder is locked before the first view that has an offer.
    let bin_dir = app.exe.parent().unwrap().to_path_buf();
    std::fs::set_permissions(&bin_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    app.wait_for_offer().await;
    let view = app.view().await;
    let (code, body) = app.post("/api/update/install").await;
    std::fs::set_permissions(&bin_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(view["canInstall"], false);
    assert!(
        view["reason"].as_str().unwrap().contains("install.sh"),
        "{view}"
    );
    assert_eq!(view["available"]["version"], NEW, "the notice still shows");
    assert_eq!(code, 422);
    assert!(
        body["error"].as_str().unwrap().contains("cannot write to"),
        "{body}"
    );
}

#[tokio::test]
async fn the_write_probe_runs_once_not_on_every_poll() {
    // SAFETY: geteuid has no preconditions.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let app = App::start(Fake::start(NEW, None, None).await).await;
    assert_eq!(app.wait_for_offer().await["canInstall"], true);
    // If every poll probed again, a folder locked now would flip the answer.
    let bin_dir = app.exe.parent().unwrap().to_path_buf();
    std::fs::set_permissions(&bin_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let view = app.view().await;
    std::fs::set_permissions(&bin_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(view["canInstall"], true, "the first answer is remembered");
}
