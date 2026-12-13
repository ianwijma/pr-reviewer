#!/usr/bin/env bash
# Sourced by the release scripts: the build targets and the release file names (decision 201).
# Keep TARGETS in sync with the `package` matrix in .github/workflows/release.yml and with the asset name logic in
# install.sh (it downloads exactly these names).
#
# Linux is static musl. If the first real release shows that `keyring` or another dependency does not build or run on
# musl, switch both Linux entries here, in the matrix and in install.sh (`os=unknown-linux-musl`) to `-gnu`.
# shellcheck disable=SC2034 # this file is sourced, the scripts that source it use TARGETS
TARGETS=(
  x86_64-unknown-linux-musl
  aarch64-unknown-linux-musl
  x86_64-apple-darwin
  aarch64-apple-darwin
)

# Where `pnpm -C web build` writes the UI (web/vite.config.ts build.outDir) and the cli crate embeds it from
# (crates/cli/src/ui.rs `#[folder = "ui-dist"]`). The one place the release scripts name it.
# shellcheck disable=SC2034
UI_DIST=crates/cli/ui-dist

# asset_name <version> <target>  ->  prr-<version>-<target>.tar.gz
asset_name() {
  echo "prr-$1-$2.tar.gz"
}
