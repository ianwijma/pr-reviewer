//! Remote URL parsing and matching of a local clone against a PR's repo.

use std::path::{Path, PathBuf};

use super::git::{Git, Kind};

/// What `prr start` found in its working directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedCheckout {
    pub toplevel: PathBuf,
    /// `(remote name, fetch url)`.
    pub remotes: Vec<(String, String)>,
}

/// `(host, owner, repo)`, all lowercase, without a trailing `.git`.
fn split_path(host: &str, path: &str) -> Option<(String, String, String)> {
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let mut it = path.split('/');
    let owner = it.next().filter(|s| !s.is_empty())?;
    let repo = it.next().filter(|s| !s.is_empty())?;
    if it.next().is_some() || host.is_empty() {
        return None;
    }
    Some((
        host.to_ascii_lowercase(),
        owner.to_ascii_lowercase(),
        repo.to_ascii_lowercase(),
    ))
}

/// Host without user info and port.
fn bare_host(authority: &str) -> &str {
    let host = authority.rsplit('@').next().unwrap_or(authority);
    host.split(':').next().unwrap_or(host)
}

/// Parses https, `ssh://` and scp-like (`git@host:owner/repo`) remote urls.
pub fn parse_remote_url(url: &str) -> Option<(String, String, String)> {
    let url = url.trim();
    if let Some((scheme, rest)) = url.split_once("://") {
        if !matches!(scheme, "https" | "http" | "ssh" | "git") {
            return None;
        }
        let (authority, path) = rest.split_once('/')?;
        return split_path(bare_host(authority), path);
    }
    // scp-like: [user@]host:owner/repo
    let (left, path) = url.split_once(':')?;
    if left.contains('/') {
        return None;
    }
    split_path(bare_host(left), path)
}

/// The remote whose fetch url points at `host/owner/repo`, from `git remote -v`.
pub async fn find_matching_remote(
    git: &Git,
    checkout_dir: &Path,
    host: &str,
    owner: &str,
    repo: &str,
) -> Option<(String, String)> {
    let want = (
        host.to_ascii_lowercase(),
        owner.to_ascii_lowercase(),
        repo.to_ascii_lowercase(),
    );
    let remotes = list_remotes(git, checkout_dir).await?;
    remotes
        .into_iter()
        .find(|(_, url)| parse_remote_url(url).as_ref() == Some(&want))
}

/// The urls as written in the config (`remote.<name>.url`), then the fetch lines of `git remote -v`
/// (which shows urls after `url.<base>.insteadOf` rewriting).
pub(crate) async fn list_remotes(git: &Git, dir: &Path) -> Option<Vec<(String, String)>> {
    let out = git.run(dir, &["remote", "-v"], Kind::Normal).await.ok()?;
    let mut remotes = Vec::new();
    let raw = git
        .run(
            dir,
            &["config", "--get-regexp", r"^remote\..+\.url$"],
            Kind::Normal,
        )
        .await
        .unwrap_or_default();
    for line in raw.lines() {
        let Some((key, url)) = line.split_once(' ') else {
            continue;
        };
        let name = key
            .strip_prefix("remote.")
            .and_then(|k| k.strip_suffix(".url"));
        if let Some(name) = name {
            remotes.push((name.to_string(), url.trim().to_string()));
        }
    }
    for line in out.lines() {
        let Some((name, rest)) = line.split_once('\t') else {
            continue;
        };
        let Some(url) = rest.strip_suffix(" (fetch)") else {
            continue;
        };
        let pair = (name.to_string(), url.to_string());
        if !remotes.contains(&pair) {
            remotes.push(pair);
        }
    }
    Some(remotes)
}

/// The url of a fork next to `matched_url`: same scheme and host, path swapped.
pub fn fork_url(matched_url: &str, fork_owner: &str, fork_repo: &str) -> String {
    let had_git = matched_url
        .trim_end_matches('/')
        .to_ascii_lowercase()
        .ends_with(".git");
    let suffix = if had_git { ".git" } else { "" };
    if let Some((scheme, rest)) = matched_url.split_once("://") {
        let authority = rest.split_once('/').map_or(rest, |(a, _)| a);
        return format!("{scheme}://{authority}/{fork_owner}/{fork_repo}{suffix}");
    }
    let prefix = matched_url.split_once(':').map_or(matched_url, |(l, _)| l);
    format!("{prefix}:{fork_owner}/{fork_repo}{suffix}")
}

/// The work tree around `dir` and its remotes. `None` on any failure.
pub async fn detect_checkout(dir: &Path) -> Option<DetectedCheckout> {
    let git = Git::default();
    let top = git
        .run(dir, &["rev-parse", "--show-toplevel"], Kind::Normal)
        .await
        .ok()?;
    let top = top.trim();
    if top.is_empty() {
        return None;
    }
    let toplevel = PathBuf::from(top);
    let remotes = list_remotes(&git, &toplevel).await?;
    Some(DetectedCheckout { toplevel, remotes })
}

#[cfg(test)]
mod tests {
    use super::*;

    type Parsed = Option<(String, String, String)>;

    fn t(h: &str, o: &str, r: &str) -> Parsed {
        Some((h.into(), o.into(), r.into()))
    }

    #[test]
    fn parses_the_url_forms() {
        let table: &[(&str, Parsed)] = &[
            (
                "https://github.com/acme/api.git",
                t("github.com", "acme", "api"),
            ),
            (
                "https://github.com/acme/api",
                t("github.com", "acme", "api"),
            ),
            (
                "https://github.com/acme/api/",
                t("github.com", "acme", "api"),
            ),
            (
                "https://github.com/acme/api.git/",
                t("github.com", "acme", "api"),
            ),
            (
                "https://user@github.com/acme/api.git",
                t("github.com", "acme", "api"),
            ),
            (
                "https://user:tok@ghe.example.com:8443/Acme/API.git",
                t("ghe.example.com", "acme", "api"),
            ),
            (
                "git@github.com:acme/api.git",
                t("github.com", "acme", "api"),
            ),
            ("git@github.com:Acme/Api", t("github.com", "acme", "api")),
            ("github.com:acme/api", t("github.com", "acme", "api")),
            (
                "ssh://git@bitbucket.org/acme/api.git",
                t("bitbucket.org", "acme", "api"),
            ),
            (
                "ssh://git@bitbucket.org:7999/acme/api.git",
                t("bitbucket.org", "acme", "api"),
            ),
            ("https://github.com/acme", None),
            ("https://github.com/acme/api/extra", None),
            ("file:///srv/git/api.git", None),
            ("/srv/git/api.git", None),
            ("", None),
        ];
        for (url, want) in table {
            assert_eq!(&parse_remote_url(url), want, "{url}");
        }
    }

    #[test]
    fn fork_urls_keep_scheme_and_host() {
        assert_eq!(
            fork_url("https://bitbucket.org/acme/api.git", "bob", "api-fork"),
            "https://bitbucket.org/bob/api-fork.git"
        );
        assert_eq!(
            fork_url("https://u@bitbucket.org/acme/api", "bob", "f"),
            "https://u@bitbucket.org/bob/f"
        );
        assert_eq!(
            fork_url("git@bitbucket.org:acme/api.git", "bob", "f"),
            "git@bitbucket.org:bob/f.git"
        );
        assert_eq!(
            fork_url("ssh://git@bitbucket.org:7999/acme/api.git", "bob", "f"),
            "ssh://git@bitbucket.org:7999/bob/f.git"
        );
    }
}
