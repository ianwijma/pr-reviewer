#!/usr/bin/env bash
# Tests install.sh against a local fake release: a tarball with a fake `prr` and a SHA256SUMS file, served over plain
# http by a throwaway file server, installed into a temp directory. Cases: good install, latest version lookup,
# --pre and --version (and their environment variables), bad checksum refused, unsupported processor and system messages, https-only without the test override.
#
#   scripts/release/test-install.sh
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
work="$(mktemp -d)"
server_pid=""
cleanup() {
  [[ -z "$server_pid" ]] || kill "$server_pid" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

fails=0
ok() { echo "ok:   $1"; }
bad() { echo "FAIL: $1"; fails=$((fails + 1)); }

version=9.9.9
case "$(uname -s)" in Darwin) os=apple-darwin ;; *) os=unknown-linux-musl ;; esac
case "$(uname -m)" in arm64 | aarch64) arch=aarch64 ;; *) arch=x86_64 ;; esac
asset="prr-${version}-${arch}-${os}.tar.gz"

# The fake release.
site="$work/site"
mkdir -p "$site/v${version}" "$work/stage"
printf '#!/bin/sh\necho "prr %s"\n' "$version" > "$work/stage/prr"
chmod +x "$work/stage/prr"
echo "fake licence" > "$work/stage/LICENSE"
tar -czf "$site/v${version}/${asset}" -C "$work/stage" prr LICENSE
(cd "$site/v${version}" && sha256sum "$asset" > SHA256SUMS)
printf '{"tag_name": "v%s"}\n' "$version" > "$site/latest.json"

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

# Throwaway file server on a free port.
port="$(python3 -I -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
python3 -I -m http.server "$port" --bind 127.0.0.1 --directory "$site" > "$work/server.log" 2>&1 &
server_pid=$!
for _ in $(seq 1 50); do
  curl -fs "http://127.0.0.1:${port}/latest.json" > /dev/null 2>&1 && break
  sleep 0.1
done
url="http://127.0.0.1:${port}"

# run_install <name> [args...]: runs install.sh with a clean HOME; output in $work/out.
run_install() {
  HOME="$work/home" SHELL=/bin/bash PATH="$PATH" PRR_RELEASE_BASE_URL="$url" bash "$root/install.sh" "$@" > "$work/out" 2>&1
}
mkdir -p "$work/home"

# 1. Latest version, good install, PATH line added.
dir="$work/bin1"
if run_install --dir "$dir" \
  && [[ -x "$dir/prr" ]] && [[ "$("$dir/prr" --version)" == "prr ${version}" ]] \
  && grep -hqF "export PATH=\"$dir:\$PATH\"" "$work/home/.bashrc" "$work/home/.profile" 2>/dev/null; then
  ok "good install of the latest version, PATH line written"
else
  bad "good install"; cat "$work/out"
fi

# 2. Installing again does not duplicate the PATH line.
before="$(cat "$work/home/.bashrc" "$work/home/.profile" 2>/dev/null | grep -c 'Added by the prr installer' || true)"
run_install --dir "$dir" || true
after="$(cat "$work/home/.bashrc" "$work/home/.profile" 2>/dev/null | grep -c 'Added by the prr installer' || true)"
if [[ "$before" == "$after" ]]; then ok "second install adds no second PATH line"; else bad "PATH line duplicated"; fi

# 3. --no-modify-path leaves the startup files alone.
rm -rf "$work/home2" && mkdir -p "$work/home2"
if HOME="$work/home2" SHELL=/bin/bash PRR_RELEASE_BASE_URL="$url" bash "$root/install.sh" --no-modify-path --dir "$work/bin3" > "$work/out" 2>&1 \
  && [[ -z "$(ls -A "$work/home2")" ]] && grep -q 'not on your PATH' "$work/out"; then
  ok "--no-modify-path writes no startup file"
else
  bad "--no-modify-path"; cat "$work/out"
fi

# 4. Bad checksum is refused and nothing is installed.
dir="$work/bin2"
if run_install --version 8.8.8 --dir "$dir"; then
  bad "bad checksum was accepted"
elif grep -q 'checksum mismatch' "$work/out" && [[ ! -e "$dir/prr" ]]; then
  ok "bad checksum refused, nothing installed"
else
  bad "bad checksum: wrong message or file installed"; cat "$work/out"
fi

# 4b. The default ignores pre-releases, even a newer one.
dir="$work/bin6"
if run_install --dir "$dir" && [[ "$("$dir/prr" --version)" == "prr ${version}" ]]; then
  ok "default installs the latest full release, not the newer pre-release"
else
  bad "default picked the wrong version"; cat "$work/out"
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

# 4e. No full release yet: the default says so and points at --pre.
mv "$site/latest.json" "$site/latest.json.off"
if run_install --dir "$work/bin11"; then
  bad "install succeeded without a full release"
elif grep -q -- '--pre' "$work/out" && [[ ! -e "$work/bin11/prr" ]]; then
  ok "no full release: clear message that mentions --pre"
else
  bad "no full release: wrong message"; cat "$work/out"
fi
mv "$site/latest.json.off" "$site/latest.json"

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
  if FAKE_UNAME_S="$s" FAKE_UNAME_M="$m" HOME="$work/home" PATH="$fake:$PATH" PRR_RELEASE_BASE_URL="$url" \
    bash "$root/install.sh" --dir "$work/bin4" > "$work/out" 2>&1; then
    bad "$s $m was accepted"
  elif grep -q "$want" "$work/out" && [[ ! -e "$work/bin4/prr" ]]; then
    ok "$s $m refused with a clear message"
  else
    bad "$s $m: wrong message"; cat "$work/out"
  fi
done

# 6. Without the test override every download is https only: a stub curl records its arguments and fails.
stub="$work/stubbin"
mkdir -p "$stub"
cat > "$stub/curl" <<'EOF'
#!/bin/sh
echo "$*" >> "$CURL_LOG"
exit 22
EOF
chmod +x "$stub/curl"
: > "$work/curl.log"
if CURL_LOG="$work/curl.log" HOME="$work/home" PATH="$stub:$PATH" bash "$root/install.sh" --version 9.9.9 --dir "$work/bin5" > "$work/out" 2>&1; then
  bad "install succeeded with a failing curl"
elif [[ -s "$work/curl.log" ]] && grep -q -- '--proto =https' "$work/curl.log" && ! grep -q 'http,https' "$work/curl.log" \
  && grep -q -- '--proto-redir =https' "$work/curl.log" && grep -q -- '--tlsv1.2' "$work/curl.log" \
  && grep -q 'https://github.com/ianwijma/pr-reviewer/releases/download/v9.9.9/' "$work/curl.log"; then
  ok "without the override downloads use --proto =https, --proto-redir, --tlsv1.2 and the GitHub release URL"
else
  bad "https-only default"; cat "$work/curl.log"
fi
# The release lookup (no --version) is hardened the same way.
: > "$work/curl.log"
CURL_LOG="$work/curl.log" HOME="$work/home" PATH="$stub:$PATH" bash "$root/install.sh" --dir "$work/bin5" > "$work/out" 2>&1 || true
# It follows the github.com redirect, not the API: the API's anonymous rate limit (60 an hour per IP) broke installs.
if grep -q 'https://github.com/ianwijma/pr-reviewer/releases/latest' "$work/curl.log" && ! grep -q 'api.github.com' "$work/curl.log" \
  && grep -q -- '--proto =https' "$work/curl.log" \
  && grep -q -- '--proto-redir =https' "$work/curl.log" && grep -q -- '--tlsv1.2' "$work/curl.log"; then
  ok "the release lookup uses the github.com redirect with --proto =https, --proto-redir and --tlsv1.2"
else
  bad "release lookup flags"; cat "$work/curl.log"
fi
# --pre has to list the releases, which only the API can do.
: > "$work/curl.log"
CURL_LOG="$work/curl.log" HOME="$work/home" PATH="$stub:$PATH" bash "$root/install.sh" --pre --dir "$work/bin5" > "$work/out" 2>&1 || true
if grep -q 'api.github.com' "$work/curl.log" && grep -q -- '--proto =https' "$work/curl.log" \
  && grep -q -- '--proto-redir =https' "$work/curl.log" && grep -q -- '--tlsv1.2' "$work/curl.log"; then
  ok "the --pre lookup uses the API with --proto =https, --proto-redir and --tlsv1.2"
else
  bad "--pre lookup flags"; cat "$work/curl.log"
fi

# 7. Nothing is left in the install directory but prr (the work folder lives there and is removed).
if [[ "$(ls -A "$work/bin1")" == "prr" && -z "$(ls -A "$work/bin5" 2>/dev/null)" ]]; then
  ok "no temp files left in the install directory"
else
  bad "leftovers in the install directory"; ls -A "$work/bin1" "$work/bin5"
fi

# 8. The PATH line shortens only the "$HOME/" prefix: /home/ian2/bin is not $HOME2/bin when HOME=/home/ian.
rm -rf "$work/h" "$work/h2" && mkdir -p "$work/h" "$work/h2"
HOME="$work/h" SHELL=/bin/bash PRR_RELEASE_BASE_URL="$url" bash "$root/install.sh" --dir "$work/h2/bin" > "$work/out" 2>&1 || true
if grep -qF "export PATH=\"$work/h2/bin:\$PATH\"" "$work/h/.bashrc" "$work/h/.profile" 2>/dev/null; then
  ok "a directory that only shares the HOME prefix is written in full"
else
  bad "HOME prefix replaced inside a longer name"; cat "$work/out"; cat "$work/h/.bashrc" 2>/dev/null || true
fi
rm -rf "$work/h"; mkdir -p "$work/h"
HOME="$work/h" SHELL=/bin/bash PRR_RELEASE_BASE_URL="$url" bash "$root/install.sh" --dir "$work/h/bin" > "$work/out" 2>&1 || true
# shellcheck disable=SC2016 # the file must hold the literal text $HOME, not its value
if grep -qF 'export PATH="$HOME/bin:$PATH"' "$work/h/.bashrc" "$work/h/.profile" 2>/dev/null; then
  ok "a directory under HOME is written as \$HOME/..."
else
  bad "HOME/ prefix not shortened"; cat "$work/out"
fi

echo
if ((fails)); then echo "${fails} failed"; exit 1; fi
echo "all passed"
