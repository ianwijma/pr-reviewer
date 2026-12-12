#!/usr/bin/env bash
# Theme matrix against the real app (M10, decisions 202 and 205): every theme x light/dark x every screen and overlay,
# contrast + clipping + layout vs Raycast + hook coverage, plus the asset check (no vendor logos, fonts or images).
#
#   scripts/check-themes-app.sh                      full matrix over web/public/themes/*.css
#   scripts/check-themes-app.sh --self-test          test of the test: the deliberately broken fixture MUST fail every check
#   scripts/check-themes-app.sh --themes a.css,b.css --screens inbox,review-files   a subset (passed on to check-theme.mjs)
#   --shots DIR        also save a PNG of every screen reached (<theme>-<screen>-<mode>.png)
#   --report-dir DIR  where failures.json, failures.md and matrix.log go (default: target/themes-app)
#
# Needs: target/debug/{prr,fake-github,fake-claude} (or PRR_BIN, FAKE_GITHUB_BIN, FAKE_CLAUDE_BIN), a built web UI (crates/cli/ui-dist),
# `npm ci --prefix docs/designs/themes/tools` and a Chromium for playwright-core. Starts fake-github (with the look-alike PRs of
# PRR_FAKE_CLUSTERS) and prr with a temp config dir, like web/e2e does, and stops both at the end. In GitHub Actions the failure
# table is appended to the job summary.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tools="$root/docs/designs/themes/tools"
prr_bin="${PRR_BIN:-$root/target/debug/prr}"
fake_bin="${FAKE_GITHUB_BIN:-$root/target/debug/fake-github}"
claude_bin="${FAKE_CLAUDE_BIN:-$root/target/debug/fake-claude}"
report="$root/target/themes-app"
themes="$root/web/public/themes"
screens="all"
reference=""
shots=""
self_test=0
while [ $# -gt 0 ]; do
  case "$1" in
    --self-test) self_test=1 ;;
    --themes) themes="$2"; shift ;;
    --screens) screens="$2"; shift ;;
    --report-dir) report="$2"; shift ;;
    --reference) reference="$2"; shift ;;
    --shots) shots="$2"; shift ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done

summary() { [ -n "${GITHUB_STEP_SUMMARY:-}" ] && cat "$1" >> "$GITHUB_STEP_SUMMARY" || true; }

# ---- Test of the test: the broken fixture must fail the asset check and every app check ------------------------------------------
if [ "$self_test" = 1 ]; then
  broken="$tools/fixtures/broken.css"
  report="$report/self-test"
  mkdir -p "$report"
  echo "== self-test: asset check on the broken fixture (must fail)"
  if node "$tools/check-theme-assets.mjs" "$broken" --json "$report/assets.json"; then
    echo "SELF-TEST FAILED: the asset check passed the broken fixture" >&2; exit 1
  fi
  echo "== self-test: app matrix on the broken fixture (must fail)"
  # Raycast is the layout reference, the broken fixture the only theme under test.
  if GITHUB_STEP_SUMMARY="" bash "$0" --themes "$broken" --screens inbox,review-files-findings --report-dir "$report/app" --reference "$themes/raycast.css"; then
    echo "SELF-TEST FAILED: the app matrix passed the broken fixture" >&2; exit 1
  fi
  for c in contrast clip layout; do
    grep -q "\"check\": \"$c\"" "$report/app/failures.json" || { echo "SELF-TEST FAILED: no $c failure for the broken fixture" >&2; exit 1; }
  done
  echo "SELF-TEST OK: the broken fixture fails the asset check, contrast, clipping and layout"
  exit 0
fi

# ---- Asset check (decision 205) ----------------------------------------------------------------------------------------------------
mkdir -p "$report"
asset_files=()
IFS=',' read -r -a entries <<< "$themes"
for e in "${entries[@]}"; do
  if [ -d "$e" ]; then for f in "$e"/*.css; do asset_files+=("$f"); done; else asset_files+=("$e"); fi
done
echo "== asset check"
asset_status=0
node "$tools/check-theme-assets.mjs" "${asset_files[@]}" --json "$report/assets.json" | tee "$report/assets.txt" || asset_status=$?

# ---- Servers -----------------------------------------------------------------------------------------------------------------------
tmp="$(mktemp -d)"
export PRR_CONFIG_DIR="$tmp/config"
export PRR_SECRETS=file
mkdir -p "$PRR_CONFIG_DIR"
cleanup() {
  "$prr_bin" stop >/dev/null 2>&1 || true
  [ -n "${fake_pid:-}" ] && kill "$fake_pid" 2>/dev/null || true
  rm -rf "$tmp"
}
trap cleanup EXIT

first_line() { # file
  local v=""
  for _ in $(seq 1 100); do
    v="$(head -n 1 "$1" 2>/dev/null || true)"
    [ -n "$v" ] && break
    sleep 0.2
  done
  [ -n "$v" ] || { echo "no output in $1" >&2; exit 1; }
  printf '%s' "$v"
}

printf 'findings\n' > "$tmp/scenario"
PRR_FAKE_CLUSTERS=1 "$fake_bin" >"$tmp/fake.out" 2>"$tmp/fake.err" &
fake_pid=$!
fake_url="$(first_line "$tmp/fake.out")"
# PRR_RELEASES_API_URL (test-only): the update check asks the fake (404, no release), never the real GitHub.
PRR_GITHUB_API_URL="$fake_url" PRR_RELEASES_API_URL="$fake_url" \
  PRR_CLAUDE_BIN="$claude_bin" PRR_CODEX_BIN="$tmp/no-such-codex" \
  PRR_FAKE_AI_FINDINGS_FILE="$tools/fixtures/ai-findings.json" PRR_FAKE_AI_SCENARIO_FILE="$tmp/scenario" \
  "$prr_bin" --no-open >"$tmp/prr.out" 2>"$tmp/prr.err" &
url="$(first_line "$tmp/prr.out")"

# ---- Matrix ------------------------------------------------------------------------------------------------------------------------
# Pass the URL as an argument: it carries the session token, so do not echo it.
echo "== app matrix"
matrix_status=0
node "$tools/check-theme.mjs" --url "$url" --themes "$themes" --app-screens "$screens" --report-dir "$report" \
  ${reference:+--reference "$reference"} ${shots:+--shots "$shots"} || matrix_status=$?
summary "$report/failures.md"
if [ "$asset_status" != 0 ]; then
  { echo "## Theme assets"; echo; echo '```'; cat "$report/assets.txt"; echo '```'; } > "$report/assets.md"
  summary "$report/assets.md"
fi
[ "$asset_status" = 0 ] && [ "$matrix_status" = 0 ]
