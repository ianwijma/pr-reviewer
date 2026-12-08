#!/usr/bin/env bash
# License allow-list for the production npm dependencies of web/ (decision 23, AGPL-3.0).
# Fails when a prod dependency has a license outside the allow-list.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root/web"

# Lowercase SPDX ids. Compound expressions (A OR B) are accepted when every
# part is allowed; AND/OR parts are split and checked one by one.
allowed='["mit","apache-2.0","isc","bsd-2-clause","bsd-3-clause","0bsd","mpl-2.0","cc0-1.0","blueoak-1.0.0","unlicense","python-2.0","cc-by-4.0"]'

out="$(pnpm licenses list --prod --json)"

bad="$(printf '%s' "$out" | jq -r --argjson allowed "$allowed" '
  [ to_entries[]
    | .key as $lic
    | select(
        ($lic | ascii_downcase | gsub("[()]"; "") | split(" or ") | map(split(" and ")) | flatten
          | map(select(. as $p | $allowed | index($p) | not)) | length) > 0
      )
    | "\($lic): \([.value[].name] | join(", "))"
  ] | .[]')"

if [ -n "$bad" ]; then
  echo "npm licenses: not in allow-list:" >&2
  echo "$bad" >&2
  exit 1
fi

echo "npm licenses: ok"
printf '%s' "$out" | jq -r 'to_entries[] | "  \(.key): \(.value | length)"'
