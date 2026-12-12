//! Update check and self-update (decisions 196, 197, 198). The approach is vpr's `src/update.rs`.
//!
//! - **Check:** at start, in the background, `GET api.github.com/repos/ianwijma/pr-reviewer/releases/latest` (full
//!   releases only; the release list only when the running version is itself a pre-release or `prr update --pre`).
//!   No token, no cookie, a generic `User-Agent: prr`, nothing about the user. The answer is kept in
//!   `<config>/update-check.json` for 6 hours. Failures are silent (logged).
//! - **Choice:** the newest version above the running one with an asset for this build's target and a `SHA256SUMS`
//!   file. Drafts are skipped. Download URLs are never taken from the API answer: they are built from the tag and
//!   the asset name below [`DOWNLOAD_BASE`].
//! - **Install:** download the archive and `SHA256SUMS` into a private temp dir, verify the SHA-256, unpack only the
//!   expected files, run the new binary with `--version`, back up the database, then replace the running
//!   executable (write next to it, `rename` over it). Any failure before the last step leaves the installed program
//!   and the database as they were.
//! - **Restart:** the new binary is started as `prr __resume --port <port>` with the session token on its stdin; it
//!   waits for this process to let go of the port, so the open browser tab keeps its address and its cookie.
//!
//! Test only: `PRR_RELEASES_API_URL=http://127.0.0.1:<port>/<base>` replaces the GitHub API and download locations
//! (`<base>/releases/latest`, `<base>/releases?per_page=30`, `<base>/download/<tag>/<file>`). Only `http` to the
//! loopback address is accepted; any other value is ignored. Never set it for real use.

use std::io::Write as _;
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use async_trait::async_trait;
use prr_server::update::{Offer, UpdateError, Updater, UpdaterStatus};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const REPO: &str = "ianwijma/pr-reviewer";
const API_BASE: &str = "https://api.github.com/repos/ianwijma/pr-reviewer";
/// Everything is downloaded from below this URL (release assets of this repository).
const DOWNLOAD_BASE: &str = "https://github.com/ianwijma/pr-reviewer/releases/download";
const NOTES_BASE: &str = "https://github.com/ianwijma/pr-reviewer/releases/tag";
const INSTALL_SCRIPT: &str =
    "https://raw.githubusercontent.com/ianwijma/pr-reviewer/main/install.sh";
/// The target triple this binary was built for (set by `build.rs`).
pub const TARGET: &str = env!("PRR_TARGET");
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const CHECK_TTL_SECS: u64 = 6 * 3600;
const SUMS_NAME: &str = "SHA256SUMS";
const MAX_API_BYTES: usize = 4 * 1024 * 1024;
const MAX_ASSET_BYTES: u64 = 300_000_000;
/// Database backups kept in the config dir (decision 198).
pub const KEEP_BACKUPS: usize = 3;
const CACHE_FILE: &str = "update-check.json";

// ------------------------------------------------------------------ releases and the choice

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
}

/// The parts of a GitHub release this module looks at.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// A release that can be installed here.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub version: Version,
    pub tag: String,
    pub prerelease: bool,
    pub asset: String,
}

/// `prr-<version>-<target>.tar.gz` (the names `scripts/release/package.sh` writes and `install.sh` downloads).
pub fn asset_name(version: &str, target: &str) -> String {
    format!("prr-{version}-{target}.tar.gz")
}

pub fn current_version() -> Version {
    Version::parse(CURRENT).expect("CARGO_PKG_VERSION is semver")
}

/// The newest installable release above `current`. Pre-releases only when `allow_pre` or `current` is one.
pub fn select(
    releases: &[Release],
    current: &Version,
    allow_pre: bool,
    target: &str,
) -> Option<Candidate> {
    let pre_ok = allow_pre || !current.pre.is_empty();
    releases
        .iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let version = Version::parse(r.tag_name.strip_prefix('v')?).ok()?;
            // Only `vX.Y.Z[-pre]` tags: the tag is part of the download URL.
            if r.tag_name != format!("v{version}")
                || !version.build.is_empty()
                || version <= *current
            {
                return None;
            }
            let prerelease = r.prerelease || !version.pre.is_empty();
            if prerelease && !pre_ok {
                return None;
            }
            let asset = asset_name(&version.to_string(), target);
            let has = |n: &str| r.assets.iter().any(|a| a.name == n);
            (has(&asset) && has(SUMS_NAME)).then(|| Candidate {
                version,
                tag: r.tag_name.clone(),
                prerelease,
                asset,
            })
        })
        .max_by(|a, b| a.version.cmp(&b.version))
}

// ------------------------------------------------------------------ where releases come from

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    api: String,
    download: String,
    /// Plain http to the loopback address (the test override only).
    relaxed: bool,
}

impl Endpoints {
    pub fn live() -> Self {
        Self::from_override(std::env::var("PRR_RELEASES_API_URL").ok().as_deref())
    }

    fn from_override(value: Option<&str>) -> Self {
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            let base = v.trim_end_matches('/');
            if is_loopback_http(base) {
                return Self {
                    api: base.to_owned(),
                    download: format!("{base}/download"),
                    relaxed: true,
                };
            }
            tracing::warn!(
                "PRR_RELEASES_API_URL is ignored: it must be http://127.0.0.1 or http://localhost"
            );
        }
        Self {
            api: API_BASE.into(),
            download: DOWNLOAD_BASE.into(),
            relaxed: false,
        }
    }

    fn latest_url(&self) -> String {
        format!("{}/releases/latest", self.api)
    }

    fn list_url(&self) -> String {
        format!("{}/releases?per_page=30", self.api)
    }

    fn asset_url(&self, tag: &str, name: &str) -> String {
        format!("{}/{tag}/{name}", self.download)
    }
}

/// `http://127.0.0.1[:port][/...]`, `http://localhost[...]` or `http://[::1][...]`: the parsed host must be loopback,
/// and the URL must carry no user info (`http://localhost:1@evil.example` has the host `evil.example`).
fn is_loopback_http(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else {
        return false;
    };
    u.scheme() == "http"
        && u.username().is_empty()
        && u.password().is_none()
        && match u.host() {
            Some(url::Host::Domain(d)) => d == "localhost",
            Some(url::Host::Ipv4(ip)) => ip == std::net::Ipv4Addr::LOCALHOST,
            Some(url::Host::Ipv6(ip)) => ip == std::net::Ipv6Addr::LOCALHOST,
            None => false,
        }
}

fn client(ep: &Endpoints) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent("prr")
        .https_only(!ep.relaxed)
        .connect_timeout(Duration::from_secs(10))
        .build()?)
}

/// GET `url` and return at most `max` bytes (more is an error). Only a 2xx answer counts.
async fn get_capped(ep: &Endpoints, url: &str, max: u64, timeout: Duration) -> Result<Vec<u8>> {
    let mut resp = client(ep)?
        .get(url)
        .header("accept", "application/vnd.github+json")
        .timeout(timeout)
        .send()
        .await
        .map_err(|e| anyhow!("request failed: {}", e.without_url()))?;
    if !resp.status().is_success() {
        bail!("answered {}", resp.status());
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.without_url())? {
        if out.len() as u64 + chunk.len() as u64 > max {
            bail!("the answer is larger than {max} bytes");
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// `releases/latest` (a full release), or the release list when pre-releases are allowed.
async fn fetch_releases(ep: &Endpoints, with_pre: bool) -> Result<Vec<Release>> {
    let timeout = Duration::from_secs(20);
    if with_pre {
        let body = get_capped(ep, &ep.list_url(), MAX_API_BYTES as u64, timeout).await?;
        serde_json::from_slice(&body).context("the releases answer is not the expected JSON")
    } else {
        let body = get_capped(ep, &ep.latest_url(), MAX_API_BYTES as u64, timeout).await?;
        let one: Release = serde_json::from_slice(&body)
            .context("the releases answer is not the expected JSON")?;
        Ok(vec![one])
    }
}

/// Download one release asset into `dest` (never more than [`MAX_ASSET_BYTES`]).
async fn download(ep: &Endpoints, tag: &str, name: &str, dest: &Path) -> Result<()> {
    if name.contains(['/', '\\']) || tag.contains(['/', '\\']) || name.contains("..") {
        bail!("refusing to download {tag}/{name}");
    }
    let url = ep.asset_url(tag, name);
    let mut resp = client(ep)?
        .get(&url)
        .timeout(Duration::from_secs(300))
        .send()
        .await
        .map_err(|e| anyhow!("could not download {name}: {}", e.without_url()))?;
    if !resp.status().is_success() {
        bail!("could not download {name}: answered {}", resp.status());
    }
    let mut file = std::fs::File::create(dest).context("could not write the download")?;
    let mut total = 0u64;
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.without_url())? {
        total += chunk.len() as u64;
        if total > MAX_ASSET_BYTES {
            bail!("{name} is larger than {MAX_ASSET_BYTES} bytes; refusing it");
        }
        file.write_all(&chunk)
            .context("could not write the download")?;
    }
    Ok(())
}

// ------------------------------------------------------------------ the 6 hour memory

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[derive(Serialize, Deserialize)]
struct CheckEntry {
    checked_at: u64,
    /// Where and how the list was asked for; another source is another answer.
    key: String,
    releases: Vec<Release>,
}

fn read_cache(file: &Path, key: &str, now: u64) -> Option<Vec<Release>> {
    let e: CheckEntry = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    (e.key == key && now.saturating_sub(e.checked_at) < CHECK_TTL_SECS).then_some(e.releases)
}

fn write_cache(file: &Path, key: &str, now: u64, releases: &[Release]) {
    let entry = CheckEntry {
        checked_at: now,
        key: key.to_owned(),
        releases: releases.to_vec(),
    };
    let Ok(text) = serde_json::to_string(&entry) else {
        return;
    };
    let _ = std::fs::remove_file(file);
    let opened = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(file);
    if let Ok(mut f) = opened {
        let _ = f.write_all(text.as_bytes());
    }
}

// ------------------------------------------------------------------ the engine

#[derive(Default)]
struct State {
    releases: Option<Vec<Release>>,
    /// Version and path of the binary written by an install.
    installed: Option<(String, PathBuf)>,
    busy: bool,
}

struct BusyGuard<'a>(&'a Mutex<State>);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).busy = false;
    }
}

/// The [`Updater`] of the program: network, files and the restart.
pub struct Engine {
    ep: Endpoints,
    target: String,
    current: Version,
    /// Also consider pre-releases (the running version is one).
    allow_pre: bool,
    cache_file: PathBuf,
    /// The running executable; `None` when the OS cannot tell.
    exe: Option<PathBuf>,
    /// Result of the write probe of the install folder, made once (see [`writable_dir`]).
    writable: std::sync::OnceLock<Result<(), String>>,
    state: Mutex<State>,
}

impl Engine {
    /// The engine of a running server: the real source, this binary, the cache file in the config dir.
    pub fn live(config_dir: &Path) -> Self {
        let current = current_version();
        Self::new(
            Endpoints::live(),
            TARGET,
            current,
            config_dir.join(CACHE_FILE),
            std::env::current_exe().ok(),
        )
    }

    pub fn new(
        ep: Endpoints,
        target: &str,
        current: Version,
        cache_file: PathBuf,
        exe: Option<PathBuf>,
    ) -> Self {
        Self {
            ep,
            target: target.to_owned(),
            allow_pre: !current.pre.is_empty(),
            current,
            cache_file,
            exe,
            writable: std::sync::OnceLock::new(),
            state: Mutex::default(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn candidate(&self) -> Option<Candidate> {
        let st = self.state();
        select(
            st.releases.as_deref()?,
            &self.current,
            self.allow_pre,
            &self.target,
        )
    }

    async fn refresh(&self, force: bool) -> Result<()> {
        let now = unix_now();
        let url = if self.allow_pre {
            self.ep.list_url()
        } else {
            self.ep.latest_url()
        };
        let key = format!("{url} pre={}", self.allow_pre);
        let kept = if force {
            None
        } else {
            read_cache(&self.cache_file, &key, now)
        };
        let releases = match kept {
            Some(r) => r,
            None => {
                let r = fetch_releases(&self.ep, self.allow_pre).await?;
                write_cache(&self.cache_file, &key, now, &r);
                r
            }
        };
        self.state().releases = Some(releases);
        Ok(())
    }
}

#[async_trait]
impl Updater for Engine {
    fn status(&self) -> UpdaterStatus {
        let installed = self.state().installed.as_ref().map(|(v, _)| v.clone());
        let offer = self.candidate().map(|c| Offer {
            notes_url: format!("{NOTES_BASE}/{}", c.tag),
            version: c.version.to_string(),
            prerelease: c.prerelease,
        });
        let (can_install, reason) = match (&offer, self.exe.as_deref()) {
            (None, _) => (true, None),
            (Some(_), None) => (false, Some(cannot_tell_hint())),
            // The probe creates a file, so run it once per process, not on every poll of `GET /api/update`.
            (Some(_), Some(exe)) => match self.writable.get_or_init(|| writable_dir(exe)) {
                Ok(()) => (true, None),
                Err(why) => (false, Some(why.clone())),
            },
        };
        UpdaterStatus {
            current: self.current.to_string(),
            offer,
            can_install,
            reason,
            installed,
        }
    }

    async fn check(&self, force: bool) -> Result<(), String> {
        self.refresh(force).await.map_err(|e| format!("{e:#}"))
    }

    async fn install(
        &self,
        db: &prr_core::db::Db,
        paths: &prr_core::paths::Paths,
    ) -> Result<String, UpdateError> {
        let cand = {
            let mut st = self.state();
            if st.installed.is_some() {
                return Err(UpdateError::Conflict(
                    "already updated: restart prr to use the new version".into(),
                ));
            }
            if st.busy {
                return Err(UpdateError::Conflict("an update is already running".into()));
            }
            let cand = st
                .releases
                .as_deref()
                .and_then(|r| select(r, &self.current, self.allow_pre, &self.target));
            let Some(cand) = cand else {
                return Err(UpdateError::Conflict("no newer version is on offer".into()));
            };
            st.busy = true;
            cand
        };
        let _busy = BusyGuard(&self.state);
        let exe = self
            .exe
            .clone()
            .ok_or_else(|| UpdateError::Cannot(cannot_tell_hint()))?;
        writable_dir(&exe).map_err(UpdateError::Cannot)?;
        let old = self.current.to_string();
        install_to(&cand, &self.ep, &exe, backup_db(db, paths.dir(), &old))
            .await
            .map_err(|e| UpdateError::Failed(format!("{e:#}")))?;
        let version = cand.version.to_string();
        self.state().installed = Some((version.clone(), exe));
        Ok(version)
    }

    async fn restart(&self, port: u16, token: &str) -> Result<(), String> {
        let exe = self
            .state()
            .installed
            .as_ref()
            .map(|(_, p)| p.clone())
            .or_else(|| self.exe.clone())
            .ok_or_else(cannot_tell_hint)?;
        spawn_resume(&exe, port, token).map_err(|e| format!("{e:#}"))
    }
}

fn cannot_tell_hint() -> String {
    format!(
        "prr cannot tell where it is installed. Update it the way you installed it, for example: curl -fsSL {INSTALL_SCRIPT} | bash"
    )
}

/// The directory of `exe` must accept a new file (the new binary is written next to it, then renamed over it).
fn writable_dir(exe: &Path) -> Result<(), String> {
    let hint = |dir: &Path| {
        format!(
            "prr is installed in {}, which you cannot write to, so it cannot update itself. Update it the way you installed it (for example: curl -fsSL {INSTALL_SCRIPT} | bash) or download the release from https://github.com/{REPO}/releases",
            dir.display()
        )
    };
    let Some(dir) = exe.parent() else {
        return Err(cannot_tell_hint());
    };
    match tempfile::Builder::new()
        .prefix(".prr-probe-")
        .tempfile_in(dir)
    {
        Ok(_) => Ok(()),
        Err(_) => Err(hint(dir)),
    }
}

// ------------------------------------------------------------------ backup of the database

/// Copy the database to `<config dir>/prr-backup-<old version>.db` (mode 0600) and keep the last
/// [`KEEP_BACKUPS`] copies (decision 198).
pub async fn backup_db(db: &prr_core::db::Db, dir: &Path, old_version: &str) -> Result<PathBuf> {
    let safe: String = old_version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        .collect();
    let dest = dir.join(format!("prr-backup-{safe}.db"));
    db.backup_to(&dest)
        .await
        .map_err(|e| anyhow!("could not back up the database: {e}"))?;
    prune_backups(dir, KEEP_BACKUPS, &dest);
    Ok(dest)
}

/// Delete all but the `keep` newest `prr-backup-*.db` files; `newest` is always one of the kept.
fn prune_backups(dir: &Path, keep: usize, newest: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            n.starts_with("prr-backup-") && n.ends_with(".db")
        })
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file()
                .then(|| (m.modified().unwrap_or(std::time::UNIX_EPOCH), e.path()))
        })
        .collect();
    // Newest first; the file just written leads, then by time, then by name for a stable order.
    files.sort_by(|a, b| {
        let lead = |p: &Path| p == newest;
        lead(&b.1)
            .cmp(&lead(&a.1))
            .then(b.0.cmp(&a.0))
            .then(b.1.cmp(&a.1))
    });
    for (_, p) in files.into_iter().skip(keep) {
        let _ = std::fs::remove_file(p);
    }
}

// ------------------------------------------------------------------ installing

/// Download, verify, unpack and test `cand`; then run `backup`; then put the binary in place of `exe`.
/// `exe` and the database are untouched unless every step before succeeded.
pub async fn install_to(
    cand: &Candidate,
    ep: &Endpoints,
    exe: &Path,
    backup: impl std::future::Future<Output = Result<PathBuf>>,
) -> Result<()> {
    // Work inside the install folder, not the system temp dir: that may be mounted noexec, which would stop the
    // smoke test. `TempDir` removes the folder on every exit path (success, error, panic).
    let parent = exe
        .parent()
        .ok_or_else(|| anyhow!("prr cannot tell where it is installed"))?;
    let tmp = tempfile::Builder::new()
        .prefix(".prr-update-")
        .tempdir_in(parent)
        .context("could not create a temporary directory next to prr")?;
    let dir = tmp.path();
    download(ep, &cand.tag, &cand.asset, &dir.join(&cand.asset)).await?;
    download(ep, &cand.tag, SUMS_NAME, &dir.join(SUMS_NAME)).await?;
    let sums = std::fs::read_to_string(dir.join(SUMS_NAME)).context("could not read SHA256SUMS")?;
    verify_checksum(&dir.join(&cand.asset), &cand.asset, &sums)?;
    let bin = unpack(dir, &cand.asset).await?;
    sanity_run(&bin, &cand.version.to_string()).await?;
    // The last step before the replace that can still be refused: a failed backup stops the update.
    backup.await?;
    replace_exe(&bin, exe)
}

fn sha256_hex(path: &Path) -> std::io::Result<String> {
    use std::io::Read as _;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// The hash listed for `name` in a `sha256sum` style file (`<hex>  <name>`, `*` marks binary mode).
fn parse_sums(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (hash, file) = l.trim().split_once(char::is_whitespace)?;
        let file = file.trim().trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

fn verify_checksum(file: &Path, name: &str, sums: &str) -> Result<()> {
    let want = parse_sums(sums, name)
        .ok_or_else(|| anyhow!("{SUMS_NAME} has no checksum for {name}; nothing was installed"))?;
    let got = sha256_hex(file).context("could not read the download")?;
    if got != want {
        bail!("checksum mismatch for {name} (expected {want}, got {got}); nothing was installed");
    }
    Ok(())
}

/// Entries the archive may hold: the binary and the files next to it (`package.sh`), as plain top-level regular files.
fn check_entries(names: &str, verbose: &str) -> Result<()> {
    let names: Vec<&str> = names
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .collect();
    let types: Vec<char> = verbose
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| l.chars().next())
        .collect();
    if names.len() != types.len() {
        bail!("cannot read the archive listing");
    }
    for (n, t) in names.iter().zip(&types) {
        if !matches!(*n, "prr" | "README.md" | "LICENSE" | "THIRD-PARTY-NOTICES") {
            bail!("the archive holds an unexpected entry ({n:?}); refusing to unpack it");
        }
        if *t != '-' {
            bail!("the archive entry {n:?} is not a regular file; refusing to unpack it");
        }
    }
    if names.iter().filter(|n| **n == "prr").count() != 1 {
        bail!("the archive does not hold exactly one prr");
    }
    Ok(())
}

async fn tool(program: &str, dir: &Path, args: &[&str]) -> Result<String> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args)
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(60), cmd.output())
        .await
        .map_err(|_| anyhow!("`{program}` timed out"))?
        .map_err(|e| anyhow!("could not run `{program}`: {e}"))?;
    if !out.status.success() {
        bail!(
            "`{program}` failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// List the archive, check what it holds, and extract only the binary (into `<dir>/out/`).
async fn unpack(dir: &Path, archive: &str) -> Result<PathBuf> {
    let names = tool("tar", dir, &["-tzf", archive]).await?;
    let verbose = tool("tar", dir, &["-tzvf", archive]).await?;
    check_entries(&names, &verbose)?;
    std::fs::create_dir(dir.join("out")).context("could not create a temporary directory")?;
    tool("tar", dir, &["-xzf", archive, "-C", "out", "prr"]).await?;
    let path = dir.join("out").join("prr");
    let meta = std::fs::symlink_metadata(&path).context("the archive did not unpack the binary")?;
    if !meta.is_file() {
        bail!("the unpacked prr is not a regular file");
    }
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    Ok(path)
}

/// The new binary must run and report exactly the expected version.
async fn sanity_run(bin: &Path, version: &str) -> Result<()> {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.arg("--version")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(15), cmd.output())
        .await
        .map_err(|_| {
            anyhow!("the downloaded prr did not answer `--version`; nothing was installed")
        })?
        .map_err(|e| {
            anyhow!("the downloaded prr does not run on this machine ({e}); nothing was installed")
        })?;
    let said = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || said != format!("prr {version}") {
        bail!(
            "the downloaded prr reports {said:?} instead of \"prr {version}\"; nothing was installed"
        );
    }
    Ok(())
}

/// Put `new` in place of the running `exe`, keeping its permissions: written next to it, then renamed over it.
fn replace_exe(new: &Path, exe: &Path) -> Result<()> {
    let dir = exe
        .parent()
        .ok_or_else(|| anyhow!("cannot tell where prr is installed"))?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".prr-new-")
        .tempfile_in(dir)
        .context("cannot write next to the installed prr")?;
    std::io::copy(&mut std::fs::File::open(new)?, tmp.as_file_mut())?;
    let mode = std::fs::metadata(exe)
        .map(|m| m.permissions().mode() & 0o7777)
        .unwrap_or(0o755)
        | 0o100;
    tmp.as_file()
        .set_permissions(std::fs::Permissions::from_mode(mode))?;
    tmp.as_file().sync_all()?;
    tmp.persist(exe)
        .map_err(|e| anyhow!("could not replace {}: {}", exe.display(), e.error))?;
    Ok(())
}

// ------------------------------------------------------------------ restart

/// Start `exe __resume --port <port>` in its own process group with the token on stdin (never on the command line).
fn spawn_resume(exe: &Path, port: u16, token: &str) -> Result<()> {
    use std::os::unix::process::CommandExt as _;
    let mut child = std::process::Command::new(exe)
        .arg("__resume")
        .arg("--port")
        .arg(port.to_string())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .with_context(|| format!("could not start {}", exe.display()))?;
    let mut stdin = child.stdin.take().context("no stdin for the new prr")?;
    writeln!(stdin, "{token}").context("could not hand the session to the new prr")?;
    drop(stdin);
    // Reap it when it ends, so a test process leaves no zombie.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

// ------------------------------------------------------------------ `prr update`

/// `prr update [--check] [--pre]`.
pub async fn run(check_only: bool, pre: bool) -> Result<()> {
    run_with(
        &Endpoints::live(),
        TARGET,
        check_only,
        pre,
        &mut std::io::stdout(),
    )
    .await
}

async fn run_with(
    ep: &Endpoints,
    target: &str,
    check_only: bool,
    pre: bool,
    out: &mut dyn std::io::Write,
) -> Result<()> {
    let current = current_version();
    let allow = pre || !current.pre.is_empty();
    let releases = fetch_releases(ep, allow)
        .await
        .context("could not look for a new version")?;
    let Some(cand) = select(&releases, &current, allow, target) else {
        writeln!(out, "prr {current} is up to date.")?;
        return Ok(());
    };
    if check_only {
        writeln!(
            out,
            "prr {} is available (you have {current}). Run `prr update` to install it.\nRelease notes: {NOTES_BASE}/{}",
            cand.version, cand.tag
        )?;
        return Ok(());
    }
    let exe = std::env::current_exe().context("cannot tell where prr is installed")?;
    writable_dir(&exe).map_err(|e| anyhow!("{e}"))?;
    let paths = prr_core::paths::Paths::from_env()?;
    writeln!(out, "prr: updating {current} to {} ...", cand.version)?;
    let old = current.to_string();
    let db_file = paths.db();
    let backup = async {
        // No database yet (prr never ran): nothing to back up.
        if !db_file.exists() {
            return Ok(db_file.clone());
        }
        let db = prr_core::db::Db::open(&db_file)
            .await
            .map_err(|e| anyhow!("could not open the database for the backup: {e}"))?;
        backup_db(&db, paths.dir(), &old).await
    };
    install_to(&cand, ep, &exe, backup).await?;
    writeln!(
        out,
        "prr: updated to {}. A running prr keeps the old version until it is restarted: `prr stop`, then `prr`.",
        cand.version
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
