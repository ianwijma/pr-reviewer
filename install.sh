#!/usr/bin/env bash
# Installs the latest released prr for this machine.
#
#   curl -fsSL https://raw.githubusercontent.com/ianwijma/pr-reviewer/main/install.sh | bash
#
# Options (after `bash -s --` when piping, or as environment variables):
#   --pre            also consider pre-releases            (PRR_PRE=1)
#   --version X.Y.Z  install exactly this version          (PRR_VERSION=X.Y.Z)
#   --dir PATH       install into PATH, default ~/.local/bin (PRR_INSTALL_DIR=PATH)
#   --no-modify-path do not add the install directory to your shell's startup file (PRR_NO_MODIFY_PATH=1)
# GITHUB_TOKEN, when set, is sent to api.github.com for the --pre lookup only (it lifts GitHub's anonymous rate limit).
#
# By default it installs the latest full release; pre-releases (X.Y.Z-rc.N) only with --pre. It downloads the archive for
# this platform from the GitHub release over https, checks it against the release's SHA256SUMS, and puts the `prr`
# binary in the install directory. If that directory is not on your PATH, one line is added to your shell's startup file
# (~/.bashrc, ~/.zshrc, fish config or ~/.profile); nothing else is changed.
# Linux (x86_64, aarch64) and macOS (Intel, Apple silicon). On Windows, use WSL.
#
# Test only: PRR_RELEASE_BASE_URL=<url> replaces the GitHub release and API locations (it expects
# <url>/v<version>/<archive>, <url>/v<version>/SHA256SUMS, <url>/latest.json for the latest full release and
# <url>/releases.json for the release list) and allows plain http. Never set it for a real install.
set -euo pipefail

# Everything runs from main, called on the last line, so a download that was cut off halfway runs nothing.
main() {
  tmp="" # global, so the EXIT trap can read it after main returns
  local repo="ianwijma/pr-reviewer"
  local version="${PRR_VERSION:-}" dir="${PRR_INSTALL_DIR:-$HOME/.local/bin}"
  local no_path="${PRR_NO_MODIFY_PATH:-}" pre="${PRR_PRE:-}"
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --pre) pre=1 ;;
      --version) version="${2:?--version needs a value}"; shift ;;
      --no-modify-path) no_path=1 ;;
      --dir) dir="${2:?--dir needs a value}"; shift ;;
      -h | --help) sed -n '2,20p' "${BASH_SOURCE[0]:-/dev/null}" 2>/dev/null | sed 's/^# \{0,1\}//'; return 0 ;;
      *) die "unknown option: $1" ;;
    esac
    shift
  done
  version="${version#v}"

  # https only, unless the test override is set.
  proto="=https"
  download_base="https://github.com/${repo}/releases/download"
  # The latest full release is read from the github.com redirect, not the API: the API allows only 60 anonymous requests
  # an hour per IP address (shared by offices and VPNs) and then answers 403, which looked like "no release".
  latest_page="https://github.com/${repo}/releases/latest"
  latest_url=""
  list_url="https://api.github.com/repos/${repo}/releases?per_page=30"
  if [[ -n "${PRR_RELEASE_BASE_URL:-}" ]]; then
    proto="=http,https"
    download_base="${PRR_RELEASE_BASE_URL%/}"
    latest_page=""
    latest_url="${PRR_RELEASE_BASE_URL%/}/latest.json"
    list_url="${PRR_RELEASE_BASE_URL%/}/releases.json"
    say "TEST MODE: using ${PRR_RELEASE_BASE_URL}"
  fi

  need curl
  need tar
  local os arch target
  case "$(uname -s)" in
    # Linux builds are static musl (decision 201): they run on any distribution.
    Linux) os=unknown-linux-musl ;;
    Darwin) os=apple-darwin ;;
    MINGW* | MSYS* | CYGWIN*) die "native Windows is not supported yet. Use WSL: https://learn.microsoft.com/windows/wsl/install" ;;
    *) die "unsupported system: $(uname -s). prr supports Linux and macOS (Windows: use WSL)." ;;
  esac
  case "$(uname -m)" in
    x86_64 | amd64) arch=x86_64 ;;
    arm64 | aarch64) arch=aarch64 ;;
    *) die "unsupported processor: $(uname -m). prr supports x86_64 and aarch64." ;;
  esac
  target="${arch}-${os}"

  if [[ -z "$version" ]]; then
    local found=0
    if [[ -n "$pre" ]]; then
      version="$(latest_listed "$list_url")" || found=$?
      [[ "$found" -ne 3 ]] || exit 1 # latest_listed already explained the rate limit
      [[ -n "$version" ]] || die "no release found for ${repo}"
    else
      version="$(latest_full)" || found=$?
      [[ "$found" -ne 3 ]] || exit 1
      [[ -n "$version" ]] || die "no full release found for ${repo} (pre-releases only? run again with --pre)"
    fi
  fi
  [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || die "not a version: ${version}"

  local asset="prr-${version}-${target}.tar.gz"
  local base="${download_base}/v${version}"
  # Work inside the install directory, not the system temp dir: /tmp may be mounted noexec, which would stop the
  # smoke test below. The folder is removed on every exit path.
  mkdir -p "$dir"
  tmp="$(mktemp -d "${dir%/}/.prr-install.XXXXXX")"
  # Single quotes: $tmp is read when the trap runs, so a quote in the path cannot break it.
  trap 'rm -rf "$tmp"' EXIT

  say "Downloading prr ${version} for ${target}"
  fetch "${base}/${asset}" "$tmp/$asset" || die "could not download ${asset} (is there a build of ${version} for ${target}?)"
  fetch "${base}/SHA256SUMS" "$tmp/SHA256SUMS" || die "could not download the checksums"

  local want got
  want="$(awk -v f="$asset" '{ n = $2; sub(/^\*/, "", n); if (n == f) print $1 }' "$tmp/SHA256SUMS" | head -n 1)"
  [[ -n "$want" ]] || die "SHA256SUMS has no entry for ${asset}"
  got="$(sha256 "$tmp/$asset")"
  [[ "$want" == "$got" ]] || die "checksum mismatch for ${asset}; nothing was installed"

  mkdir "$tmp/out"
  tar -xzf "$tmp/$asset" -C "$tmp/out" prr
  chmod 755 "$tmp/out/prr"
  local said
  said="$("$tmp/out/prr" --version 2>/dev/null || true)"
  [[ "$said" == "prr ${version}" ]] || die "the downloaded prr does not run here or reports \"${said}\"; nothing was installed"

  # Copy next to the destination, then rename: an existing prr is replaced in one step, also while it is running.
  cp "$tmp/out/prr" "$dir/.prr.new.$$"
  mv -f "$dir/.prr.new.$$" "$dir/prr"

  say "Installed prr ${version} to ${dir}/prr"
  case ":${PATH}:" in
    *":${dir}:"*) ;;
    *)
      if [[ -n "$no_path" ]]; then
        say "${dir} is not on your PATH. Add it:  export PATH=\"${dir}:\$PATH\""
      else
        add_to_path "$dir"
      fi
      ;;
  esac
  say "Run:  prr"
}

say() { printf '%s\n' "$*"; }
die() { printf 'install.sh: %s\n' "$*" >&2; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || die "\`$1\` is required"; }

# add_to_path <dir>: appends one PATH line to the startup file of the user's shell, once.
add_to_path() {
  local d="$1" shell rc line shown
  shell="$(basename "${SHELL:-}")"
  # Only the "$HOME/" prefix (or HOME itself) becomes $HOME; /home/ian2/bin must stay as it is when HOME=/home/ian.
  shown="$d"
  if [[ -n "${HOME:-}" && "$HOME" != "/" ]]; then
    # shellcheck disable=SC2016 # the literal text $HOME is wanted, it is shown to the user
    if [[ "$d" == "$HOME" ]]; then shown='$HOME'
    elif [[ "$d" == "${HOME%/}/"* ]]; then shown="\$HOME/${d#"${HOME%/}"/}"; fi
  fi
  case "$shell" in
    zsh) rc="${ZDOTDIR:-$HOME}/.zshrc"; line="export PATH=\"${shown}:\$PATH\"" ;;
    bash)
      rc="$HOME/.bashrc"
      # macOS terminals start bash as a login shell, which reads ~/.bash_profile instead.
      if [[ "$(uname -s)" == Darwin || ! -f "$rc" ]] && [[ -f "$HOME/.bash_profile" ]]; then rc="$HOME/.bash_profile"; fi
      line="export PATH=\"${shown}:\$PATH\""
      ;;
    fish) rc="${XDG_CONFIG_HOME:-$HOME/.config}/fish/config.fish"; line="fish_add_path \"${shown}\"" ;;
    *) rc="$HOME/.profile"; line="export PATH=\"${shown}:\$PATH\"" ;;
  esac
  if [[ -f "$rc" ]] && grep -qF "$line" "$rc"; then
    say "${d} is already set up in ${rc}. Open a new terminal to use prr."
    return 0
  fi
  if mkdir -p "$(dirname "$rc")" && printf '\n# Added by the prr installer\n%s\n' "$line" >> "$rc"; then
    say "Added ${d} to your PATH in ${rc}."
    say "Open a new terminal, or run this now:  ${line/\$HOME/$HOME}"
  else
    say "Could not write ${rc}. Add this line to your shell's startup file:  ${line}"
  fi
}

# fetch <url> <file>: https only (proto is relaxed by the test override only).
fetch() { curl -fsSL --proto "$proto" --proto-redir "$proto" --tlsv1.2 --retry 2 -o "$2" "$1"; }

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then shasum -a 256 "$1" | awk '{print $1}'
  else die "\`sha256sum\` or \`shasum\` is required"; fi
}

# latest_full: the newest full release version, without the leading v. github.com redirects /releases/latest to
# /releases/tag/vX.Y.Z (pre-releases and drafts are skipped); with no full release it lands on /releases.
latest_full() {
  local page
  if [[ -z "$latest_page" ]]; then latest_listed "$latest_url"; return; fi # test override: a JSON file
  page="$(curl -fsSIL --proto "$proto" --proto-redir "$proto" --tlsv1.2 -o /dev/null -w '%{url_effective}' "$latest_page" 2>/dev/null)" || return 1
  case "$page" in */releases/tag/v[0-9]*) printf '%s\n' "${page##*/releases/tag/v}"; return 0 ;; esac
  return 1
}

# latest_listed <url>: the highest version in a release list (--pre), without the leading v. Returns 3 after printing a
# message when GitHub's API rate limit was hit.
latest_listed() {
  local auth=() out code json
  # The token goes to GitHub's API only, never to the test override.
  if [[ -n "${GITHUB_TOKEN:-}" && "$1" == https://api.github.com/* ]]; then auth=(-H "Authorization: Bearer ${GITHUB_TOKEN}"); fi
  out="$(curl -sSL --proto "$proto" --proto-redir "$proto" --tlsv1.2 -H 'Accept: application/vnd.github+json' -H 'User-Agent: prr-install' ${auth[@]+"${auth[@]}"} -w '\n%{http_code}' "$1" 2>/dev/null)" || return 1
  code="${out##*$'\n'}"
  json="${out%$'\n'*}"
  if [[ "$code" == 403 || "$code" == 429 ]]; then
    printf '%s\n' "install.sh: GitHub's API rate limit was hit while listing releases for --pre. Wait an hour, set GITHUB_TOKEN, or pass --version X.Y.Z" >&2
    return 3
  fi
  [[ "$code" == 200 ]] || return 1
  # Tags look like v1.2.3 or v1.2.3-rc.0; take the highest version, not the most recently created one.
  printf '%s' "$json" | grep -oE '"tag_name": *"v[0-9][^"]*"' | sed -E 's/.*"v([^"]*)"/\1/' | sort_versions | tail -n 1
}

# Sorts semver lines ascending; a pre-release sorts before its release (1.3.0-rc.1 < 1.3.0). Plain C-locale sort on a
# built key, because `sort -V` differs between BSD (macOS) and GNU.
sort_versions() {
  awk '{ v = $0; core = v; pre = ""; i = index(v, "-"); if (i) { core = substr(v, 1, i - 1); pre = substr(v, i + 1) }
         split(core, p, "."); key = sprintf("%09d.%09d.%09d", p[1], p[2], p[3])
         if (pre == "") key = key " 1"
         else { n = split(pre, ids, "."); out = ""
                for (j = 1; j <= n; j++) out = out "." (ids[j] ~ /^[0-9]+$/ ? sprintf("0%09d", ids[j]) : "1" ids[j])
                key = key " 0" out }
         print key "\t" v }' | LC_ALL=C sort -t "$(printf '\t')" -k1,1 | awk -F '\t' '{print $2}'
}

main "$@"
