#!/usr/bin/env bash
# Run the theme hook checker against the running app (decision 82): connect before setup,
# inbox and settings after. Starts fake-github and prr with a temp config dir, stops both at the end.
#
# Needs: target/debug/prr and target/debug/fake-github (or PRR_BIN, FAKE_GITHUB_BIN), a built web UI,
# and `npm ci --prefix docs/designs/themes/tools` (plus a Chromium for playwright-core).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
prr_bin="${PRR_BIN:-$root/target/debug/prr}"
fake_bin="${FAKE_GITHUB_BIN:-$root/target/debug/fake-github}"
check="$root/docs/designs/themes/tools/check-hooks.mjs"
tmp="$(mktemp -d)"
token="ghp_FAKEclassic000000000000000000000000"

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

# Guide vs app (WP8): docs/designs/theming/hooks.md names every hook area the app renders, and only real ones.
echo "== hooks.md vs the app"
node "$root/scripts/check-hooks-doc.mjs"

"$fake_bin" >"$tmp/fake.out" 2>"$tmp/fake.err" &
fake_pid=$!
fake_url="$(first_line "$tmp/fake.out")"
# PRR_RELEASES_API_URL (test-only): the update check asks the fake, never the real GitHub.
PRR_GITHUB_API_URL="$fake_url" PRR_RELEASES_API_URL="$fake_url" "$prr_bin" --no-open >"$tmp/prr.out" 2>"$tmp/prr.err" &
url="$(first_line "$tmp/prr.out")"
base="${url%%/\?t=*}"

# The root div carries a hook, so wait for a screen's own hook instead of the first [data-prr].
echo "== connect (before setup)"
node "$check" --url "$url" --screen connect --wait '[data-prr^="connect."]' --quiet

# Same cookie exchange the browser does. Do not echo the URL: it carries the session token.
jar="$tmp/jar"
curl -fsS -c "$jar" -b "$jar" -L "$url" -o /dev/null
cookie="$(awk '$6 == "prr_session" { print $7 }' "$jar")"
[ -n "$cookie" ] || { echo "no session cookie" >&2; exit 1; }
post() { curl -fsS -b "$jar" -H "Origin: $base" -H 'content-type: application/json' -X "$1" -d "$3" "$base$2" -o /dev/null; }
post POST /api/accounts/github "{\"token\":\"$token\"}"
post PUT /api/watched-repos '{"repos":[{"owner":"ianwijma","name":"prr-sandbox"},{"owner":"acme","name":"widgets"}]}'

echo "== inbox"
node "$check" --url "$base/inbox" --cookie "prr_session=$cookie" --screen inbox --wait '[data-prr="inbox.list.row"]' --quiet
echo "== review (sandbox #1, Files tab)"
pr_key='github%3Agithub.com%2Fianwijma%2Fprr-sandbox%231'
node "$check" --url "$base/pr/$pr_key?tab=files" --cookie "prr_session=$cookie" --screen review --wait '[data-prr="review.viewer.file-header.path"]' --quiet
echo "== audit"
node "$check" --url "$base/audit" --cookie "prr_session=$cookie" --screen audit --wait '[data-prr="audit.header"]' --quiet
echo "== metrics"
node "$check" --url "$base/metrics" --cookie "prr_session=$cookie" --screen metrics --wait '[data-prr="metrics.toolbar"]' --quiet
echo "== settings"
node "$check" --url "$base/settings/appearance" --cookie "prr_session=$cookie" --screen settings --wait '[data-theme-id]' --quiet
