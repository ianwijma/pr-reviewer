//! Local clone discovery (`POST /api/checkout/discover`) and the folder browser (`GET /api/fs/dirs`).
//!
//! Discovery walks the user's scan roots without a shell and without following symlinks, reads the
//! remotes of every git repo through the checkout git runner and matches them against the watched
//! repos. Both routes sit behind the same cookie guard as every other `/api` route.

use std::collections::BTreeSet;
use std::path::{Path as FsPath, PathBuf};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use prr_core::settings::Settings;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::api::{ApiError, ApiResult};
use crate::state::AppState;

use super::remote::{list_remotes, parse_remote_url};
use super::wiring::all_watched;

/// Folders below a scan root that are looked at (the root is depth 0).
pub const MAX_DEPTH: usize = 4;
/// Directories read before a scan stops.
pub const MAX_DIRS: usize = 5000;
/// Wall clock budget of one discovery.
pub const MAX_TIME: Duration = Duration::from_secs(20);

/// Folder names a scan never enters (hidden folders are skipped as well).
const SKIP: &[&str] = &["node_modules", "target", "vendor"];

/// `~` and `~/x` to the home folder; anything else unchanged.
pub fn expand_home(p: &str) -> PathBuf {
    let p = p.trim();
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty());
    match (p, home) {
        ("~", Some(h)) => PathBuf::from(h),
        (_, Some(h)) if p.starts_with("~/") => PathBuf::from(h).join(&p[2..]),
        _ => PathBuf::from(p),
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Scan {
    /// Work tree roots found (a folder holding `.git`), sorted, without duplicates.
    pub repos: Vec<PathBuf>,
    pub visited: usize,
    /// A cap (dirs or time) stopped the scan early.
    pub truncated: bool,
}

/// Walks `roots` (a root that is a repo is recorded and still scanned); never descends into a
/// repo found below a root, hidden folders, `node_modules`, `target`,
/// `vendor` or symlinks.
pub fn scan_roots(roots: &[PathBuf], max_depth: usize, max_dirs: usize, deadline: Instant) -> Scan {
    let mut found = BTreeSet::new();
    let mut visited = 0usize;
    let mut truncated = false;
    'roots: for root in roots {
        let mut stack = vec![(root.clone(), 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            if visited >= max_dirs || Instant::now() >= deadline {
                truncated = true;
                break 'roots;
            }
            visited += 1;
            if dir.join(".git").exists() {
                found.insert(dir.clone());
                // A root itself is always scanned further (say `~` with a dotfiles repo);
                // repos below it are not.
                if depth > 0 {
                    continue;
                }
            }
            if depth >= max_depth {
                continue;
            }
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in rd.flatten() {
                let name = e.file_name();
                let name = name.to_string_lossy();
                if name.starts_with('.') || SKIP.contains(&name.as_ref()) {
                    continue;
                }
                // `file_type` does not follow symlinks: no loops, no escapes.
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    stack.push((e.path(), depth + 1));
                }
            }
        }
    }
    Scan {
        repos: found.into_iter().collect(),
        visited,
        truncated,
    }
}

/// A watched repo to look for.
#[derive(Debug, Clone)]
pub struct Wanted {
    pub id: i64,
    pub host: String,
    pub owner: String,
    pub repo: String,
}

/// `{watchedRepoId, path}`: a clone found for a watched repo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CloneSuggestion {
    #[ts(type = "number")]
    pub watched_repo_id: i64,
    pub path: String,
}

/// Matches clones (path and remote urls) against watched repos with the host/owner/repo matcher
/// of checkout mode. Sorted by repo id, then path.
pub fn match_clones(found: &[(PathBuf, Vec<String>)], wanted: &[Wanted]) -> Vec<CloneSuggestion> {
    let mut out = Vec::new();
    for (path, urls) in found {
        let parsed: Vec<_> = urls.iter().filter_map(|u| parse_remote_url(u)).collect();
        for w in wanted {
            let want = (
                w.host.to_ascii_lowercase(),
                w.owner.to_ascii_lowercase(),
                w.repo.to_ascii_lowercase(),
            );
            if parsed.contains(&want) {
                out.push(CloneSuggestion {
                    watched_repo_id: w.id,
                    path: path.to_string_lossy().into_owned(),
                });
            }
        }
    }
    out.sort_by(|a, b| (a.watched_repo_id, &a.path).cmp(&(b.watched_repo_id, &b.path)));
    out.dedup();
    out
}

#[derive(Debug, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct DiscoverBody {
    /// Roots to scan now; none means the saved `checkout.scanRoots`.
    #[ts(optional)]
    pub roots: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DiscoverResult {
    pub suggestions: Vec<CloneSuggestion>,
    pub repos_found: u32,
    pub dirs_visited: u32,
    /// The dir or time cap stopped the scan: the list may be incomplete.
    pub truncated: bool,
}

pub(super) async fn discover(
    State(st): State<AppState>,
    body: Option<Json<DiscoverBody>>,
) -> ApiResult<Json<DiscoverResult>> {
    let started = Instant::now();
    let given = body.and_then(|b| b.0.roots);
    let saved_roots = given.is_none();
    let raw = match given {
        Some(r) => r,
        None => Settings::load(&st.db)
            .await
            .map(|s| s.checkout.scan_roots)
            .unwrap_or_default(),
    };
    let mut roots = Vec::new();
    for r in raw.iter().filter(|r| !r.trim().is_empty()) {
        let p = expand_home(r);
        if r.contains('\0') || !p.is_absolute() {
            // A bad saved root must not break every scan: skip it.
            if saved_roots {
                continue;
            }
            return Err(ApiError::bad_request(format!(
                "scan folder {r} must be an absolute path"
            )));
        }
        if p.is_dir() {
            roots.push(p);
        }
    }
    let deadline = started + MAX_TIME;
    let scan =
        tokio::task::spawn_blocking(move || scan_roots(&roots, MAX_DEPTH, MAX_DIRS, deadline))
            .await
            .map_err(|_| ApiError::bad_request("scan failed"))?;
    let git = st.ai.worktrees().git();
    let mut found = Vec::new();
    let mut truncated = scan.truncated;
    for path in &scan.repos {
        if Instant::now() >= deadline {
            truncated = true;
            break;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        let remotes = tokio::time::timeout(left, list_remotes(git, path)).await;
        match remotes {
            Ok(Some(r)) => found.push((path.clone(), r.into_iter().map(|(_, u)| u).collect())),
            Ok(None) => {}
            Err(_) => {
                truncated = true;
                break;
            }
        }
    }
    let wanted: Vec<Wanted> = all_watched(&st.db)
        .await
        .into_iter()
        .map(|m| Wanted {
            id: m.repo.id,
            host: m.host,
            owner: m.repo.owner,
            repo: m.repo.repo,
        })
        .collect();
    Ok(Json(DiscoverResult {
        suggestions: match_clones(&found, &wanted),
        repos_found: scan.repos.len() as u32,
        dirs_visited: scan.visited as u32,
        truncated,
    }))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FsDir {
    pub name: String,
    pub is_git: bool,
    /// Last modified, in seconds since the Unix epoch. `None` when the file system cannot say.
    #[ts(type = "number | null")]
    pub modified: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FsDirs {
    pub path: String,
    pub parent: Option<String>,
    pub dirs: Vec<FsDir>,
}

#[derive(Debug, Deserialize)]
pub(super) struct DirsQuery {
    path: Option<String>,
    hidden: Option<String>,
}

/// Why a folder could not be listed. `code` is stable (the web app switches on it); `message` is for people.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsError {
    pub code: &'static str,
    pub message: String,
}

impl FsError {
    fn new(code: &'static str, message: String) -> Self {
        Self { code, message }
    }
}

impl From<FsError> for ApiError {
    fn from(e: FsError) -> Self {
        ApiError::new(StatusCode::BAD_REQUEST, e.code, e.message)
    }
}

/// Sub folders of `path` (directories only, symlinks to folders included).
pub fn list_dirs(path: &FsPath, hidden: bool) -> Result<FsDirs, FsError> {
    let shown = path.to_string_lossy().into_owned();
    let io_error = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => {
            FsError::new("fsNotFound", format!("{shown} does not exist"))
        }
        std::io::ErrorKind::PermissionDenied => {
            FsError::new("fsDenied", format!("no access to {shown}"))
        }
        _ => FsError::new("fsUnreadable", format!("cannot read {shown}: {e}")),
    };
    if !std::fs::metadata(path).map_err(io_error)?.is_dir() {
        return Err(FsError::new(
            "fsNotFolder",
            format!("{shown} is not a folder"),
        ));
    }
    let rd = std::fs::read_dir(path).map_err(io_error)?;
    let mut dirs: Vec<FsDir> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !hidden && name.starts_with('.') {
                return None;
            }
            let p = e.path();
            p.is_dir().then(|| FsDir {
                is_git: p.join(".git").exists(),
                modified: std::fs::metadata(&p)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64),
                name,
            })
        })
        .collect();
    dirs.sort_by_key(|d| d.name.to_lowercase());
    Ok(FsDirs {
        parent: path.parent().map(|p| p.to_string_lossy().into_owned()),
        path: shown,
        dirs,
    })
}

pub(super) async fn fs_dirs(Query(q): Query<DirsQuery>) -> ApiResult<Json<FsDirs>> {
    let raw = q.path.as_deref().map(str::trim).filter(|p| !p.is_empty());
    let path = match raw {
        Some(p) if p.contains('\0') => {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "fsInvalid",
                "invalid path",
            ));
        }
        Some(p) => expand_home(p),
        None => expand_home("~"),
    };
    if !path.is_absolute() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "fsRelative",
            "path must be absolute",
        ));
    }
    let hidden = matches!(q.hidden.as_deref(), Some("1" | "true"));
    let listed = tokio::task::spawn_blocking(move || {
        // Clean `..` and symlinks so the breadcrumb and "Up" are what the user sees on disk.
        let real = std::fs::canonicalize(&path).unwrap_or(path);
        list_dirs(&real, hidden)
    })
    .await
    .map_err(|_| ApiError::bad_request("could not read the folder"))?;
    Ok(Json(listed?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(id: i64, host: &str, owner: &str, repo: &str) -> Wanted {
        Wanted {
            id,
            host: host.into(),
            owner: owner.into(),
            repo: repo.into(),
        }
    }

    fn far() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    #[test]
    fn matches_every_url_form_case_and_git_suffix() {
        let wanted = [w(1, "github.com", "Acme", "Api")];
        for url in [
            "https://github.com/acme/api",
            "https://github.com/acme/api.git",
            "ssh://git@github.com/acme/api.git",
            "git@github.com:acme/api.git",
            "git@GitHub.com:ACME/API",
        ] {
            let found = [(PathBuf::from("/c/a"), vec![url.to_string()])];
            let got = match_clones(&found, &wanted);
            assert_eq!(got.len(), 1, "{url}");
            assert_eq!(got[0].watched_repo_id, 1);
            assert_eq!(got[0].path, "/c/a");
        }
        let miss = [(
            PathBuf::from("/c/b"),
            vec![
                "https://github.com/acme/other.git".into(),
                "https://gitlab.com/acme/api.git".into(),
                "/srv/git/api.git".into(),
            ],
        )];
        assert!(match_clones(&miss, &wanted).is_empty());
    }

    #[test]
    fn several_paths_per_repo_and_several_repos_per_path() {
        let wanted = [
            w(2, "github.com", "acme", "api"),
            w(1, "bitbucket.org", "acme", "api"),
        ];
        let found = [
            (
                PathBuf::from("/b"),
                vec!["git@github.com:acme/api.git".into()],
            ),
            (
                PathBuf::from("/a"),
                vec![
                    "https://github.com/acme/api".into(),
                    "https://bitbucket.org/acme/api.git".into(),
                ],
            ),
        ];
        let got = match_clones(&found, &wanted);
        let flat: Vec<_> = got
            .iter()
            .map(|s| (s.watched_repo_id, s.path.as_str()))
            .collect();
        assert_eq!(flat, [(1, "/a"), (2, "/a"), (2, "/b")]);
    }

    fn mkrepo(p: &FsPath) {
        std::fs::create_dir_all(p.join(".git")).unwrap();
    }

    #[test]
    fn scan_skips_hidden_and_vendor_dirs_and_does_not_enter_repos() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        mkrepo(&r.join("one"));
        mkrepo(&r.join("group/two"));
        mkrepo(&r.join("one/nested"));
        mkrepo(&r.join(".hidden/h"));
        mkrepo(&r.join("node_modules/n"));
        mkrepo(&r.join("target/t"));
        mkrepo(&r.join("vendor/v"));
        // `.git` as a file (worktrees, submodules) counts.
        std::fs::create_dir_all(r.join("filegit")).unwrap();
        std::fs::write(r.join("filegit/.git"), "gitdir: /x").unwrap();
        let s = scan_roots(&[r.to_path_buf()], MAX_DEPTH, MAX_DIRS, far());
        let names: Vec<_> = s
            .repos
            .iter()
            .map(|p| p.strip_prefix(r).unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["filegit", "group/two", "one"]);
        assert!(!s.truncated);
    }

    #[test]
    fn a_root_that_is_a_repo_is_recorded_and_still_scanned() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        mkrepo(r);
        mkrepo(&r.join("a"));
        mkrepo(&r.join("a/nested"));
        let s = scan_roots(&[r.to_path_buf()], MAX_DEPTH, MAX_DIRS, far());
        assert_eq!(s.repos, [r.to_path_buf(), r.join("a")]);
    }

    #[test]
    fn scan_depth_limit() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        mkrepo(&r.join("a/b/c/d"));
        mkrepo(&r.join("a/b/c/e/f"));
        let s = scan_roots(&[r.to_path_buf()], MAX_DEPTH, MAX_DIRS, far());
        assert_eq!(s.repos, [r.join("a/b/c/d")], "depth 4 yes, depth 5 no");
    }

    #[test]
    fn scan_stops_at_the_dir_cap_and_the_deadline() {
        let t = tempfile::tempdir().unwrap();
        for i in 0..10 {
            std::fs::create_dir_all(t.path().join(format!("d{i}"))).unwrap();
        }
        let s = scan_roots(&[t.path().to_path_buf()], MAX_DEPTH, 3, far());
        assert!(s.truncated);
        assert_eq!(s.visited, 3);
        let s = scan_roots(
            &[t.path().to_path_buf()],
            MAX_DEPTH,
            MAX_DIRS,
            Instant::now(),
        );
        assert!(s.truncated);
    }

    #[cfg(unix)]
    #[test]
    fn scan_does_not_follow_symlinks() {
        let t = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        mkrepo(&out.path().join("elsewhere"));
        std::os::unix::fs::symlink(out.path(), t.path().join("link")).unwrap();
        let s = scan_roots(&[t.path().to_path_buf()], MAX_DEPTH, MAX_DIRS, far());
        assert!(s.repos.is_empty());
    }

    #[test]
    fn dirs_lists_folders_only_marks_git_and_filters_hidden() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        mkrepo(&r.join("Zed"));
        std::fs::create_dir_all(r.join("alpha")).unwrap();
        std::fs::create_dir_all(r.join(".secret")).unwrap();
        std::fs::write(r.join("file.txt"), "x").unwrap();
        let d = list_dirs(r, false).unwrap();
        let got: Vec<_> = d.dirs.iter().map(|d| (d.name.as_str(), d.is_git)).collect();
        assert_eq!(got, [("alpha", false), ("Zed", true)]);
        assert_eq!(d.parent.as_deref(), r.parent().and_then(|p| p.to_str()));
        let all = list_dirs(r, true).unwrap();
        assert!(all.dirs.iter().any(|d| d.name == ".secret"));
        assert!(list_dirs(&r.join("file.txt"), false).is_err());
        assert!(d.dirs.iter().all(|d| d.modified.is_some_and(|m| m > 0)));
        assert_eq!(
            list_dirs(&r.join("missing"), false).unwrap_err().code,
            "fsNotFound"
        );
        assert_eq!(
            list_dirs(&r.join("file.txt"), false).unwrap_err().code,
            "fsNotFolder"
        );
    }

    #[test]
    fn expands_the_home_folder() {
        // HOME is read from the environment; compare against the same source.
        if let Some(h) = std::env::var_os("HOME").filter(|h| !h.is_empty()) {
            assert_eq!(expand_home("~"), PathBuf::from(&h));
            assert_eq!(expand_home("~/code"), PathBuf::from(&h).join("code"));
        }
        assert_eq!(expand_home("/abs/x"), PathBuf::from("/abs/x"));
        assert_eq!(expand_home("~other/x"), PathBuf::from("~other/x"));
    }
}
