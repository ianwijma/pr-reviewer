# Releasing

The [Release workflow](../.github/workflows/release.yml) tests prr, bumps the version in `Cargo.toml` and `Cargo.lock`, tags it, builds the binaries and attaches them to a GitHub Release. Nothing goes to crates.io (decision 64). No CHANGELOG: notes live on the GitHub Release (decision 199).

## Release files

| File | What it is |
| --- | --- |
| `prr-X.Y.Z-x86_64-unknown-linux-musl.tar.gz` | Linux x64 (static) |
| `prr-X.Y.Z-aarch64-unknown-linux-musl.tar.gz` | Linux arm64 (static) |
| `prr-X.Y.Z-x86_64-apple-darwin.tar.gz` | macOS Intel |
| `prr-X.Y.Z-aarch64-apple-darwin.tar.gz` | macOS Apple silicon |
| `SHA256SUMS` | One `<hex>  <name>` line per archive |

Each archive holds `prr`, `LICENSE`, `README.md` and `THIRD-PARTY-NOTICES`. No Windows build yet (decision 206), no signing (decisions 197, 198).

**Installed copies depend on these names.** `install.sh` and `prr update` look up the release on `ianwijma/pr-reviewer`, download the archive for their target and `SHA256SUMS`, and verify the checksum. Do not rename files, drop `SHA256SUMS`, rename the repository or use tags other than `vX.Y.Z`. The GitHub prerelease flag must agree with the tag (`v0.2.0-rc.1` is a prerelease, `v0.2.0` is not). Marking a stable release as **latest** offers it to every installed prr at its next start.

## One-time setup

1. The workflow must be on the default branch (`main`) before **Run workflow** appears.
2. **Settings > Environments > New environment** named `release`. Under **Deployment branches and tags** allow `main`. No required reviewers on purpose; tick **Required reviewers** there to add an approval step.
3. Optional: repository variable `RELEASE_ACTORS` (space or comma separated logins). Default: the repository owner. Others need write access.
4. If `main` is protected against direct pushes, add **GitHub Actions** to the bypass list. The version job pushes the release commit.
5. Workflow permissions can stay on the read-only default. No secrets are used.
6. Try a dry run first.

## First release (v0.1.0)

`Cargo.toml` is at `0.0.1`. Run the workflow once with:

| Input | Value |
| --- | --- |
| Version bump | `minor` |
| Release type | `release` |
| Dry run | off (after a dry run that passed) |

`0.0.1` + minor gives `0.1.0`, tag `v0.1.0`, a full stable release (decision 199). A release candidate would be `v0.1.0-rc.0`.

## Run a release

1. **Actions > Release > Run workflow** on `main`.
2. **Version bump** (default `patch`): `patch` 1.2.3 to 1.2.4, `minor` to 1.3.0, `major` to 2.0.0.
3. **Release type** (default `prerelease`): `prerelease` makes a candidate (`1.2.3` + minor gives `1.3.0-rc.0`, again gives `-rc.1`) marked as a GitHub prerelease. `release` is stable and marked latest (`1.3.0-rc.2` + minor gives `1.3.0`).
4. **Dry run** is on by default. Everything runs except the push and the GitHub Release. The archives stay as a workflow artifact.
5. **Prerelease identifier** (default `rc`) applies to prereleases only.
6. Starting the run is the approval. **Plan release** fails on blockers (tag or release exists, a stable version not newer than the latest). To stop a run, cancel it before the version job has pushed.
7. Check the new release: files, `SHA256SUMS`, the prerelease flag.

## What the jobs do

| Job | Does |
| --- | --- |
| plan | Allows only `RELEASE_ACTORS` (or the owner) on the default branch. Runs the Node version tests (`scripts/release/*.test.mjs`), `cargo clippy -D warnings`, `cargo test`. Works out the version (`scripts/next-version.mjs`) and writes the summary (`scripts/release/plan.sh`) |
| version | Waits on the `release` environment. Sets the version (`scripts/release/set-version.mjs`), commits `chore(release): vX.Y.Z` as `github-actions[bot]`, creates an annotated tag, pushes both atomically. No push on a dry run |
| package | One job per target (`scripts/release/targets.sh`). Builds the web UI, then prr. Writes `THIRD-PARTY-NOTICES` (`scripts/release/notices.sh`), smoke-tests the binary, writes the archive (`scripts/release/package.sh`) |
| release | Collects the archives, writes `SHA256SUMS`, creates the GitHub Release (`scripts/release/publish.sh`). A version with `-` is a prerelease |

## If it fails

| Failure | Do |
| --- | --- |
| package or release failed | **Re-run failed jobs**. It builds the tag that was already pushed and does not bump again |
| Push rejected (branch moved) | Run the workflow again |
| Plan says the tag or release exists | A previous run got that far. Delete the tag and release if it was a mistake, or pick the next version |
| A bad release is out | `gh release delete vX.Y.Z --cleanup-tag`. Installed copies stop being offered it. Copies that already updated keep it until the next release |

## Test locally

```sh
node --test scripts/release/*.test.mjs
bash scripts/release/test-install.sh
shellcheck install.sh scripts/release/*.sh
```
