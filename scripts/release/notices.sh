#!/usr/bin/env bash
# Writes THIRD-PARTY-NOTICES at the repository root (not committed; the release workflow generates it and puts it in
# every archive). Needs `cargo-about`, `pnpm` (with `pnpm -C web install` done), `jq`.
#
#   Rust: cargo about generate (licenses accepted = the deny.toml allow-list, see about.toml)
#   npm:  pnpm licenses list --prod --json (production dependencies of web/, which end up bundled in the UI)
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"
out="$root/THIRD-PARTY-NOTICES"

{
  echo "prr third-party notices"
  echo "======================="
  echo
  echo "prr is licensed under AGPL-3.0-only (see LICENSE). It includes the third-party software below."
  echo
} > "$out"

# Rust crates in the prr binary.
cargo about generate --locked --config scripts/release/about.toml scripts/release/about.hbs >> "$out"

{
  echo
  echo "NPM DEPENDENCIES (web UI)"
  echo "========================="
  echo
} >> "$out"

# npm production dependencies of web/: one block per package, with its license file when the package has one.
json="$(pnpm -C web licenses list --prod --json)"
while IFS=$'\t' read -r license name version dir; do
  {
    echo "--------------------------------------------------------------------------------"
    echo "${name} ${version}"
    echo "License: ${license}"
    echo
  } >> "$out"
  found=""
  for f in LICENSE LICENSE.md LICENSE.txt LICENCE LICENCE.md license license.md license.txt; do
    if [[ -f "$dir/$f" ]]; then
      cat "$dir/$f" >> "$out"
      echo >> "$out"
      found=1
      break
    fi
  done
  [[ -n "$found" ]] || echo "(no license file in the package)" >> "$out"
done < <(printf '%s' "$json" | jq -r 'to_entries[] | .key as $l | .value[] | . as $p | $p.versions | to_entries[] | [$l, $p.name, .value, $p.paths[.key]] | @tsv')

[[ -s "$out" ]] || { echo "THIRD-PARTY-NOTICES is empty" >&2; exit 1; }
echo "wrote $out"
