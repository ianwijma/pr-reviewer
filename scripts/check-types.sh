#!/usr/bin/env bash
# Regenerate ts-rs types into a temp dir and diff against web/src/generated.
# Exits non-zero on drift (including a hand edit of a generated file).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

cd "$root"
TS_RS_EXPORT_DIR="$tmp" cargo test -p prr-core -p prr-forge -p prr-ai -p prr-server --quiet -- export_bindings >/dev/null

if diff -r "$root/web/src/generated" "$tmp"; then
  echo "types: no drift"
else
  echo "types: drift detected. Run 'cargo test -p prr-core -p prr-forge -p prr-ai -p prr-server' and commit web/src/generated." >&2
  exit 1
fi
