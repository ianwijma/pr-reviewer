//! `prr open <pr-url>`: turn a GitHub or Bitbucket pull request URL into the PR key the review route uses.

use anyhow::{Result, bail};

/// `github:github.com/<owner>/<repo>#<n>` or `bitbucket:bitbucket.org/<workspace>/<repo>#<n>`
/// (the same spelling as `PrRef::pr_key`).
pub fn parse_pr_url(input: &str) -> Result<String> {
    let url = input.trim();
    let Some((scheme, rest)) = url.split_once("://") else {
        bail!(
            "not a pull request URL: {input:?}. Expected https://github.com/<owner>/<repo>/pull/<number> or https://bitbucket.org/<workspace>/<repo>/pull-requests/<number>"
        );
    };
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        bail!("not a pull request URL: {input:?} (only http and https links)");
    }
    // Drop the query and the fragment (`?diff=split`, `#discussion_r1`).
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let mut parts = rest.split('/');
    let host = parts.next().unwrap_or("").to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let segs: Vec<&str> = parts.filter(|s| !s.is_empty()).collect();
    let (forge, canonical, marker) = match host {
        "github.com" => ("github", "github.com", "pull"),
        "bitbucket.org" => ("bitbucket", "bitbucket.org", "pull-requests"),
        other => bail!(
            "unknown host {other:?} in {input:?}. prr opens pull requests of github.com and bitbucket.org"
        ),
    };
    let shape = match forge {
        "github" => "https://github.com/<owner>/<repo>/pull/<number>",
        _ => "https://bitbucket.org/<workspace>/<repo>/pull-requests/<number>",
    };
    let (owner, repo, number) = match segs.as_slice() {
        [owner, repo, m, number, ..] if *m == marker => (*owner, *repo, *number),
        _ => bail!("{input:?} is not a pull request URL of {canonical}. Expected {shape}"),
    };
    if !plain(owner) || !plain(repo) {
        bail!("{input:?} has an owner or repository name prr cannot open. Expected {shape}");
    }
    let n: u32 = match number.parse() {
        Ok(n) if n > 0 => n,
        _ => bail!("{number:?} is not a pull request number in {input:?}. Expected {shape}"),
    };
    Ok(format!("{forge}:{canonical}/{owner}/{repo}#{n}"))
}

/// The rule the server applies to every part of a key.
fn plain(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Percent-encode everything but unreserved characters (the key goes into one URL segment and one query value).
pub fn encode_key(key: &str) -> String {
    let mut out = String::new();
    for b in key.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_urls_become_keys() {
        for (url, key) in [
            (
                "https://github.com/ianwijma/pr-reviewer/pull/12",
                "github:github.com/ianwijma/pr-reviewer#12",
            ),
            (
                "http://www.GitHub.com/o/r.js/pull/7/files",
                "github:github.com/o/r.js#7",
            ),
            (
                "https://github.com/o/r/pull/3/commits/abc?diff=split#discussion_r9",
                "github:github.com/o/r#3",
            ),
            (
                "  https://github.com/o/r/pull/3/  ",
                "github:github.com/o/r#3",
            ),
        ] {
            assert_eq!(parse_pr_url(url).unwrap(), key, "{url}");
        }
    }

    #[test]
    fn bitbucket_urls_become_keys() {
        for (url, key) in [
            (
                "https://bitbucket.org/acme/web/pull-requests/45",
                "bitbucket:bitbucket.org/acme/web#45",
            ),
            (
                "https://bitbucket.org/acme/web/pull-requests/45/diff",
                "bitbucket:bitbucket.org/acme/web#45",
            ),
            (
                "https://www.bitbucket.org/acme/web/pull-requests/45/overview?x=1",
                "bitbucket:bitbucket.org/acme/web#45",
            ),
        ] {
            assert_eq!(parse_pr_url(url).unwrap(), key, "{url}");
        }
    }

    #[test]
    fn anything_else_is_a_clear_error() {
        let host = parse_pr_url("https://gitlab.com/o/r/merge_requests/1").unwrap_err();
        assert!(
            host.to_string().contains("github.com and bitbucket.org"),
            "{host}"
        );
        for bad in [
            "",
            "github.com/o/r/pull/1",
            "ftp://github.com/o/r/pull/1",
            "https://github.com/o/r",
            "https://github.com/o/r/issues/1",
            "https://github.com/o/r/pull/abc",
            "https://github.com/o/r/pull/0",
            "https://github.com/o/r/pull/99999999999",
            "https://github.com/o/r/pull-requests/1",
            "https://bitbucket.org/o/r/pull/1",
            "https://github.com/../r/pull/1",
            "https://github.com/o/r%2F/pull/1",
        ] {
            let e = parse_pr_url(bad).unwrap_err().to_string();
            assert!(
                e.contains("Expected") || e.contains("not a pull request"),
                "{bad}: {e}"
            );
        }
    }

    #[test]
    fn keys_are_percent_encoded_for_one_segment() {
        assert_eq!(
            encode_key("github:github.com/o/r#12"),
            "github%3Agithub.com%2Fo%2Fr%2312"
        );
    }
}
