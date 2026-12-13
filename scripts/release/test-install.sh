#!/usr/bin/env bash
# Tests install.sh against a local fake release, without the network: a fake `curl` first on PATH answers the three
# kinds of request install.sh makes (the /releases/latest redirect, release downloads, the API release list) from a
# folder with tarballs that hold a fake `prr` and SHA256SUMS files. Cases: good install, re-run and upgrade in place,
# a foreign prr left alone, latest version lookup, --pre and --version (and their environment variables), rate limit,
# bad checksum and wrong version refused, unsupported processor and system messages, https-only flags, PATH line.
#
#   scripts/release/test-install.sh
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fails=0
ok() { echo "ok:   $1"; }
bad() { echo "FAIL: $1"; fails=$((fails + 1)); }

version=9.9.9
case "$(uname -s)" in Darwin) os=apple-darwin ;; *) os=unknown-linux-musl ;; esac
case "$(uname -m)" in arm64 | aarch64) arch=aarch64 ;; *) arch=x86_64 ;; esac
asset="prr-${version}-${arch}-${os}.tar.gz"
gh_repo="https://github.com/ianwijma/pr-reviewer"

# The fake release.
site="$work/site"
mkdir -p "$site/v${version}" "$work/stage"
printf '#!/bin/sh\necho "prr %s"\n' "$version" > "$work/stage/prr"
chmod +x "$work/stage/prr"
echo "fake licence" > "$work/stage/LICENSE"
tar -czf "$site/v${version}/${asset}" -C "$work/stage" prr LICENSE
(cd "$site/v${version}" && sha256sum "$asset" > SHA256SUMS)
# The tag that /releases/latest redirects to.
echo "v${version}" > "$site/latest"

# A pre-release newer than the latest full release: only --pre (or --version) may pick it.
pre=10.0.0-rc.1
pre_asset="prr-${pre}-${arch}-${os}.tar.gz"
mkdir -p "$site/v${pre}" "$work/stage-pre"
printf '#!/bin/sh\necho "prr %s"\n' "$pre" > "$work/stage-pre/prr"
chmod +x "$work/stage-pre/prr"
tar -czf "$site/v${pre}/${pre_asset}" -C "$work/stage-pre" prr
(cd "$site/v${pre}" && sha256sum "$pre_asset" > SHA256SUMS)
# The release list (what `--pre` reads): newest first by date, not by version, like the GitHub API.
printf '[{"tag_name": "v%s"}, {"tag_name": "v10.0.0-rc.0"}, {"tag_name": "v%s"}, {"tag_name": "v8.8.8"}]\n' "$version" "$pre" > "$site/releases.json"

# A second release whose checksum does not match its archive.
mkdir -p "$site/v8.8.8"
cp "$site/v${version}/${asset}" "$site/v8.8.8/prr-8.8.8-${arch}-${os}.tar.gz"
echo "0000000000000000000000000000000000000000000000000000000000000000  prr-8.8.8-${arch}-${os}.tar.gz" > "$site/v8.8.8/SHA256SUMS"

# A third release whose archive holds another version than its name says (checksum correct).
mkdir -p "$site/v7.7.7"
cp "$site/v${version}/${asset}" "$site/v7.7.7/prr-7.7.7-${arch}-${os}.tar.gz"
(cd "$site/v7.7.7" && sha256sum "prr-7.7.7-${arch}-${os}.tar.gz" > SHA256SUMS)

# The fake curl: logs its arguments, then serves from $FAKE_SITE. FAKE_API_STATUS sets the API's HTTP status.
stub="$work/stubbin"
mkdir -p "$stub"
cat > "$stub/curl" <<'EOF'
#!/bin/sh
# printf, not echo: the --write-out value holds a backslash, which echo would turn into a line break in some shells.
printf '%s\n' "$*" >> "$CURL_LOG"
out=""
url=""
while [ $# -gt 0 ]; do
  case "$1" in
    --output) out="$2"; shift ;;
    --write-out | --proto | --proto-redir | --retry | --retry-delay | --header) shift ;;
    http*) url="$1" ;;
  esac
  shift
done
repo=https://github.com/ianwijma/pr-reviewer
case "$url" in
  "$repo/releases/latest")
    if [ -f "$FAKE_SITE/latest" ]; then printf '%s/releases/tag/%s' "$repo" "$(cat "$FAKE_SITE/latest")"
    else printf '%s/releases' "$repo"; fi
    ;;
  "$repo/releases/download/"*)
    file="$FAKE_SITE/${url#"$repo/releases/download/"}"
    [ -f "$file" ] || exit 22
    cp "$file" "$out"
    ;;
  https://api.github.com/repos/ianwijma/pr-reviewer/releases*)
    status="${FAKE_API_STATUS:-200}"
    if [ "$status" = 200 ]; then cat "$FAKE_SITE/releases.json"; else echo '{"message": "API rate limit exceeded"}'; fi
    printf '\n%s' "$status"
    ;;
  *) exit 22 ;;
esac
EOF
chmod +x "$stub/curl"
log="$work/curl.log"
: > "$log"

# run_install [args...]: runs install.sh under sh with the fake curl and a clean HOME; output in $work/out.
# RUNNER picks another shell, HOME_DIR another home.
run_install() {
  HOME="${HOME_DIR:-$work/home}" SHELL=/bin/bash PATH="$stub:$PATH" TMPDIR="$work/tmp" CURL_LOG="$log" FAKE_SITE="$site" \
    "${RUNNER:-sh}" "$root/install.sh" "$@" > "$work/out" 2>&1
}
mkdir -p "$work/home" "$work/tmp"
path_lines() { cat "$work/home/.bashrc" "$work/home/.profile" 2>/dev/null | grep -c 'Added by the prr installer' || true; }

# 1. Latest version, good install, PATH line added.
dir="$work/bin1"
if run_install --dir "$dir" \
  && [[ -x "$dir/prr" ]] && [[ "$("$dir/prr" --version)" == "prr ${version}" ]] \
  && grep -q "installed v${version}" "$work/out" \
  && grep -hqF "export PATH=\"$dir:\$PATH\"" "$work/home/.bashrc" "$work/home/.profile" 2>/dev/null; then
  ok "good install of the latest version, PATH line written"
else
  bad "good install"; cat "$work/out"
fi

# 2. Installing again: already up to date, nothing downloaded; --force reinstalls; no second PATH line either way.
before="$(path_lines)"
: > "$log"
if run_install --dir "$dir" && grep -q 'already up to date' "$work/out" && ! grep -q 'releases/download' "$log"; then
  ok "second install says already up to date and downloads nothing"
else
  bad "second install"; cat "$work/out"
fi
if run_install --dir "$dir" --force && ! grep -q 'already up to date' "$work/out" && grep -q 'releases/download' "$log" \
  && [[ "$(ls -A "$dir")" == "prr" ]]; then
  ok "--force reinstalls, still one binary"
else
  bad "--force"; cat "$work/out"
fi
if [[ "$before" == "$(path_lines)" ]]; then ok "second install adds no second PATH line"; else bad "PATH line duplicated"; fi

# 2b. Without --dir the copy this installer put on PATH is upgraded where it is: no second copy in ~/.local/bin.
mkdir -p "$work/home-b" "$work/bin-b"
HOME_DIR="$work/home-b" run_install --version "$version" --dir "$work/bin-b" --no-modify-path || true
if HOME_DIR="$work/home-b" PATH="$work/bin-b:$PATH" run_install --pre \
  && grep -q "upgraded v${version} -> v${pre}" "$work/out" \
  && [[ "$("$work/bin-b/prr" --version)" == "prr ${pre}" ]] && [[ ! -e "$work/home-b/.local/bin" ]]; then
  ok "re-run without --dir upgrades the installed copy in place"
else
  bad "upgrade in place"; cat "$work/out"
fi

# 2c. Another program called prr on PATH (not installed by this script) is left alone: the install goes to ~/.local/bin.
mkdir -p "$work/home-c" "$work/bin-c"
printf '#!/bin/sh\necho "prr 1.0.0 (someone else)"\n' > "$work/bin-c/prr"
chmod +x "$work/bin-c/prr"
if HOME_DIR="$work/home-c" PATH="$work/bin-c:$PATH" run_install --no-modify-path \
  && grep -q "another prr" "$work/out" \
  && [[ "$("$work/bin-c/prr" --version)" == "prr 1.0.0 (someone else)" ]] \
  && [[ "$("$work/home-c/.local/bin/prr" --version)" == "prr ${version}" ]]; then
  ok "a foreign prr on PATH is left alone, with a note"
else
  bad "foreign prr"; cat "$work/out"
fi

# 3. --no-modify-path leaves the startup files alone: HOME gets only the install receipt (~/.local/state).
rm -rf "$work/home2" && mkdir -p "$work/home2"
if HOME_DIR="$work/home2" run_install --no-modify-path --dir "$work/bin3" \
  && [[ "$(ls -A "$work/home2")" == ".local" ]] && [[ "$(ls -A "$work/home2/.local")" == "state" ]] \
  && grep -qxF "$work/bin3/prr" "$work/home2/.local/state/prr-install/receipt" && grep -q 'not on your PATH' "$work/out"; then
  ok "--no-modify-path writes no startup file"
else
  bad "--no-modify-path"; cat "$work/out"
fi

# 4. Bad checksum is refused and nothing is installed.
dir="$work/bin2"
if run_install --version 8.8.8 --dir "$dir"; then
  bad "bad checksum was accepted"
elif grep -q 'checksum mismatch' "$work/out" && [[ -z "$(ls -A "$dir" 2>/dev/null)" ]]; then
  ok "bad checksum refused, nothing installed"
else
  bad "bad checksum: wrong message or file installed"; cat "$work/out"
fi

# 4a. A download that reports another version than asked for is refused; the installed copy stays.
dir="$work/bin16"
run_install --version "$version" --dir "$dir" || true
if run_install --version 7.7.7 --dir "$dir"; then
  bad "wrong-version download was accepted"
elif grep -q "reports version ${version}, expected 7.7.7" "$work/out" && [[ "$(ls -A "$dir")" == "prr" ]] \
  && [[ "$("$dir/prr" --version)" == "prr ${version}" ]]; then
  ok "download that reports the wrong version refused, nothing replaced"
else
  bad "wrong version: wrong message or file replaced"; cat "$work/out"
fi

# 4b. The default ignores pre-releases, even a newer one, and does not call the API.
dir="$work/bin6"
: > "$log"
if run_install --dir "$dir" && [[ "$("$dir/prr" --version)" == "prr ${version}" ]] && ! grep -q 'api.github.com' "$log"; then
  ok "default installs the latest full release, not the newer pre-release, without the API"
else
  bad "default picked the wrong version or called the API"; cat "$work/out"
fi

# 4b2. Version order (semver): a final release ranks above its own pre-releases, numbers compare as numbers.
eval "$(sed -n '/^sort_versions() {/,/^}/p' "$root/install.sh")"
want="1.2.9
1.3.0-rc.2
1.3.0-rc.10
1.3.0
1.10.0-rc.0
1.10.0"
got="$(printf '%s\n' 1.10.0 1.3.0 1.3.0-rc.10 1.10.0-rc.0 1.2.9 1.3.0-rc.2 | sort_versions)"
if [[ "$got" == "$want" && "$(printf '%s\n' 1.3.0-rc.1 1.3.0 | sort_versions | tail -n 1)" == "1.3.0" ]]; then
  ok "version order: 1.3.0-rc.1 < 1.3.0"
else
  bad "version order"; echo "$got"
fi

# 4c. --pre (and PRR_PRE=1) take the highest version in the release list, the pre-release here.
dir="$work/bin7"
if run_install --pre --dir "$dir" && [[ "$("$dir/prr" --version)" == "prr ${pre}" ]]; then
  ok "--pre installs the newest version, pre-releases included"
else
  bad "--pre"; cat "$work/out"
fi
dir="$work/bin8"
if PRR_PRE=1 run_install --dir "$dir" && [[ "$("$dir/prr" --version)" == "prr ${pre}" ]]; then
  ok "PRR_PRE=1 works like --pre"
else
  bad "PRR_PRE"; cat "$work/out"
fi

# 4c2. --pre when the API is rate limited: stops, names GITHUB_TOKEN and --version, never installs stable instead.
dir="$work/bin12"
if FAKE_API_STATUS=403 run_install --pre --dir "$dir"; then
  bad "--pre installed something although the API was rate limited"; cat "$work/out"
elif grep -q 'rate limit' "$work/out" && grep -q 'GITHUB_TOKEN' "$work/out" && grep -q -- '--version' "$work/out" \
  && [[ ! -e "$dir/prr" ]]; then
  ok "--pre with a rate-limited API stops and names GITHUB_TOKEN and --version"
else
  bad "--pre rate limit: wrong message or file installed"; cat "$work/out"
fi

# 4c3. GITHUB_TOKEN goes to api.github.com only.
: > "$log"
GITHUB_TOKEN=secret-token run_install --pre --dir "$work/bin13" || true
with_token="$(grep -c 'secret-token' "$log" || true)"
if [[ "$with_token" == 1 ]] && grep -q 'Bearer secret-token.*https://api\.github\.com/' "$log"; then
  ok "GITHUB_TOKEN is sent to the API only"
else
  bad "GITHUB_TOKEN"; cat "$log"
fi

# 4d. --version pins a version, also a pre-release, and a leading v is accepted.
dir="$work/bin9"
if run_install --version "v${pre}" --dir "$dir" && [[ "$("$dir/prr" --version)" == "prr ${pre}" ]]; then
  ok "--version installs exactly that version (pre-release, leading v)"
else
  bad "--version"; cat "$work/out"
fi
dir="$work/bin10"
if PRR_VERSION="$version" run_install --dir "$dir" && [[ "$("$dir/prr" --version)" == "prr ${version}" ]]; then
  ok "PRR_VERSION works like --version"
else
  bad "PRR_VERSION"; cat "$work/out"
fi

# 4e. No full release yet: the default fails with a clear message.
mv "$site/latest" "$site/latest.off"
if run_install --dir "$work/bin11"; then
  bad "install succeeded without a full release"
elif grep -q 'could not find the latest release' "$work/out" && [[ ! -e "$work/bin11/prr" ]]; then
  ok "no full release: clear message, nothing installed"
else
  bad "no full release: wrong message"; cat "$work/out"
fi
mv "$site/latest.off" "$site/latest"

# 4f. --dry-run prints the download URL last and installs nothing.
if run_install --dry-run --dir "$work/bin14" \
  && [[ "$(tail -n 1 "$work/out")" == "${gh_repo}/releases/download/v${version}/${asset}" ]] && [[ ! -e "$work/bin14" ]]; then
  ok "--dry-run prints the download URL and installs nothing"
else
  bad "--dry-run"; cat "$work/out"
fi

# 4g. The script also runs under bash (`curl ... | bash` from older instructions).
dir="$work/bin15"
if RUNNER=bash run_install --dir "$dir" && [[ "$("$dir/prr" --version)" == "prr ${version}" ]]; then
  ok "runs under bash too"
else
  bad "bash"; cat "$work/out"
fi

# 5. Unsupported processor and system: a fake `uname` first on PATH.
fake="$work/fakebin"
mkdir -p "$fake"
cat > "$fake/uname" <<'EOF'
#!/bin/sh
case "$1" in
  -s) echo "${FAKE_UNAME_S:-Linux}" ;;
  -m) echo "${FAKE_UNAME_M:-x86_64}" ;;
esac
EOF
chmod +x "$fake/uname"
for case_ in "Linux riscv64 unsupported processor" "FreeBSD x86_64 unsupported system" "MINGW64_NT-10.0 x86_64 WSL"; do
  read -r s m want <<< "$case_"
  if FAKE_UNAME_S="$s" FAKE_UNAME_M="$m" PATH="$fake:$PATH" run_install --dir "$work/bin4"; then
    bad "$s $m was accepted"
  elif grep -q "$want" "$work/out" && [[ ! -e "$work/bin4/prr" ]]; then
    ok "$s $m refused with a clear message"
  else
    bad "$s $m: wrong message"; cat "$work/out"
  fi
done

# 6. Every request is https only, to GitHub: the lookup, the downloads and the API call.
: > "$log"
run_install --pre --dir "$work/bin5" || true
if [[ "$(grep -c . "$log")" -eq 3 ]] && ! grep -qv -- '--proto =https --proto-redir =https --tlsv1.2' "$log" \
  && ! grep -q 'http,https' "$log" && ! grep -q 'http://' "$log" \
  && grep -q "${gh_repo}/releases/download/v${pre}/" "$log"; then
  ok "all requests use --proto =https, --proto-redir =https, --tlsv1.2 and GitHub URLs"
else
  bad "https-only"; cat "$log"
fi

# 7. Nothing is left in the install directory but prr, and nothing in the temp directory.
if [[ "$(ls -A "$work/bin1")" == "prr" && -z "$(ls -A "$work/tmp")" ]]; then
  ok "no temp files left behind"
else
  bad "leftovers"; ls -A "$work/bin1" "$work/tmp"
fi

# 8. The PATH line shortens only the "$HOME/" prefix: /home/ian2/bin is not $HOME2/bin when HOME=/home/ian.
rm -rf "$work/h" "$work/h2" && mkdir -p "$work/h" "$work/h2"
HOME_DIR="$work/h" run_install --dir "$work/h2/bin" || true
if grep -qF "export PATH=\"$work/h2/bin:\$PATH\"" "$work/h/.bashrc" "$work/h/.profile" 2>/dev/null; then
  ok "a directory that only shares the HOME prefix is written in full"
else
  bad "HOME prefix replaced inside a longer name"; cat "$work/out"; cat "$work/h/.bashrc" 2>/dev/null || true
fi
rm -rf "$work/h"; mkdir -p "$work/h"
HOME_DIR="$work/h" run_install --dir "$work/h/bin" || true
# shellcheck disable=SC2016 # the file must hold the literal text $HOME, not its value
if grep -qF 'export PATH="$HOME/bin:$PATH"' "$work/h/.bashrc" "$work/h/.profile" 2>/dev/null; then
  ok "a directory under HOME is written as \$HOME/..."
else
  bad "HOME/ prefix not shortened"; cat "$work/out"
fi

echo
if ((fails)); then echo "${fails} failed"; exit 1; fi
echo "all passed"
