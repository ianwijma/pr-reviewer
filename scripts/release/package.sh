#!/usr/bin/env bash
# Release workflow, `package` job: builds prr for TARGET and writes dist/prr-<VERSION>-<TARGET>.tar.gz holding the
# binary, LICENSE, README.md and THIRD-PARTY-NOTICES. Run after `pnpm -C web build` and scripts/release/notices.sh.
#
# Environment:
#   VERSION   the version being released (must equal the workspace version in Cargo.toml)
#   TARGET    a Rust target triple from scripts/release/targets.sh
set -euo pipefail

: "${VERSION:?}" "${TARGET:?}"
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/release/targets.sh
source scripts/release/targets.sh

# The UI is embedded in the binary: an empty or missing UI build would ship a binary without a UI.
if [[ ! -f "$UI_DIST/index.html" ]]; then
  echo "::error::${UI_DIST}/index.html is missing: run 'pnpm -C web build' first."
  exit 1
fi
for f in LICENSE README.md THIRD-PARTY-NOTICES; do
  [[ -s "$f" ]] || { echo "::error::${f} is missing or empty."; exit 1; }
done

cargo build --release --locked -p prr-cli --target "$TARGET"

bin="target/${TARGET}/release/prr"
stage="$(mktemp -d)"
cp "$bin" LICENSE README.md THIRD-PARTY-NOTICES "$stage/"

# The embedded UI must be inside the binary (a marker from the built index.html).
if ! grep -aq '<div id="root"' "$bin"; then
  echo "::error::The built prr does not contain the web UI (embed is empty)."
  exit 1
fi

name="$(asset_name "$VERSION" "$TARGET")"
mkdir -p dist
out="$PWD/dist/${name}"
rm -f "$out"
# macOS tar would add AppleDouble `._*` entries for extended attributes.
export COPYFILE_DISABLE=1
(cd "$stage" && tar -czf "$out" -- prr LICENSE README.md THIRD-PARTY-NOTICES)

list="$(tar -tzf "$out")"
echo "$list"
while IFS= read -r entry; do
  case "$entry" in
    prr | README.md | LICENSE | THIRD-PARTY-NOTICES) ;;
    *) echo "::error::Unexpected entry in ${name}: ${entry}"; exit 1 ;;
  esac
done <<< "$list"

# The binary must report the version being released. A cross-built target (x86_64 macOS on an arm64 runner) may not
# run here: that is a warning, not a failure.
case "$TARGET" in
  x86_64-*) arch=x86_64 ;;
  aarch64-*) arch=aarch64 ;;
esac
host="$(uname -m)"
[[ "$host" == arm64 ]] && host=aarch64
if said="$("$stage/prr" --version 2>&1)"; then
  [[ "$said" == "prr ${VERSION}" ]] || { echo "::error::prr says '${said}', expected 'prr ${VERSION}'"; exit 1; }
  echo "ok: ${said}"
elif [[ "$arch" == "$host" ]]; then
  echo "::error::The built prr does not run: ${said}"
  exit 1
else
  echo "::warning::Could not run the ${TARGET} binary on this ${host} runner; skipped the checks."
  ls -l "$out"
  exit 0
fi

# Smoke test: start the server, fetch `/` with the session cookie, check the UI is served.
cfg="$(mktemp -d)"
export PRR_CONFIG_DIR="$cfg" PRR_SECRETS=file
# The smoke test never asks the real GitHub for updates: a loopback port nobody listens on (test-only variable).
export PRR_RELEASES_API_URL="http://127.0.0.1:1"
"$stage/prr" --no-open > "$cfg/out" 2> "$cfg/err" &
url=""
for _ in $(seq 1 50); do
  url="$(head -n 1 "$cfg/out" || true)"
  [[ -n "$url" ]] && break
  sleep 0.2
done
if [[ -z "$url" ]]; then
  cat "$cfg/err" >&2
  echo "::error::prr printed no URL"
  exit 1
fi
# Do not echo the URL: it carries the session token.
curl -fsSL -c "$cfg/jar" -b "$cfg/jar" "$url" -o "$cfg/index.html"
grep -q '<div id="root"' "$cfg/index.html" || { echo "::error::/ did not serve the UI"; exit 1; }
"$stage/prr" stop
echo "ok: / served the UI"
ls -l "$out"
