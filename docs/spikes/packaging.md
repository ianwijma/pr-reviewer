# Spike: packaging (M0)

Proof code: `spikes/packaging/` (own workspace, throwaway; crates `prr-spike-core`, `prr-spike-cli` with bin `prr`, `web/` Vite + TS). Tools: cargo 1.100.1, node 22, pnpm 10, rust-embed 8.14.0, axum 0.8.9. Date: 2026-12-08.

## Summary

| id | question | answer | confidence |
| --- | --- | --- | --- |
| P1 | Does `rust-embed` of Vite output work in a workspace, with MIME + SPA fallback? | Yes. Release embeds into the binary (1.04 MB stripped, thin LTO, `opt-level=s`); debug reads from disk. Needs a `build.rs` with `rerun-if-changed`, else a newly built dist is silently not picked up | verified by running |
| P2 | Do Rust-only CI jobs (clippy, test) work without the UI build? | Fails today (`folder ... does not exist`). Fix: `#[allow_missing = true]` on the embed struct (supported in rust-embed 8.14). Clippy and test pass on a clean checkout | verified by running |
| P3 | Can `prr` be installed with `cargo install` from crates.io? | Works with conditions: UI must live inside the cli crate folder and be listed in `include`; every internal crate must be published first (versioned deps), or merge to one crate; the crate name `prr` is taken on crates.io | verified by running (publish itself not done) |
| P4 | Build times for risk 32 | Spike is too small to say anything useful (2.5 to 8.7 s clean release, about 2 s incremental). Re-measure in M1 with real deps | verified by running (not representative) |
| extra | Name `prr` on crates.io | Taken: `prr` 0.21.0, "Mailing list style code reviews for github" (danobi/prr, GPL-2.0). It also installs a `prr` command. `prr-cli`, `prr-core`, `prr-server`, `prr-review` are free today | verified by running (`cargo info`) |

## P1 rust-embed of Vite output

Layout: `spikes/packaging/{Cargo.toml, crates/core, crates/cli, web}`.

Key code: `crates/cli/src/main.rs:9-13` (embed struct), `:14-36` (axum fallback handler), `crates/cli/build.rs`.

Commands and results:
1. `cd web && pnpm install && pnpm build` gives `index.html` + `assets/index-<hash>.js`.
2. `cargo build --release`, then run `target/release/prr` (binds `127.0.0.1:0`, prints port).
3. `curl -si /` gives `200 text/html`; `curl -si /assets/index-*.js` gives `200 text/javascript`; `curl /some/route` gives `200 text/html` (SPA fallback); `curl /assets/nope.js` gives `404`.
4. Binary size: 1,039,584 bytes (release: `strip`, thin LTO, `opt-level = "s"`; axum + tokio, no TLS). Without `strip` or in the default release profile: 1.8 MB (see P3).

Findings:
- `#[folder]` is relative to the directory of the crate's `Cargo.toml` (`CARGO_MANIFEST_DIR`), not the workspace root. `"../../web/dist"` works in the workspace.
- Debug: files are read from disk at run time via an absolute path baked in at compile time. Proven: with `web/dist` moved away the debug binary returned 404, the release binary still returned 200. So `cargo run` always serves the current dist, but the debug binary is not portable. The `debug-embed` feature forces embedding in debug too (not needed).
- MIME comes from the `mime-guess` feature (`file.metadata.mimetype()`); without it the field is missing. Enable it.
- **Stale embed trap (proven):** build release without dist, then run `pnpm build`, then `cargo build --release`: cargo says `Finished` in 0.03 s and the binary still has no UI. rust-embed only tracks files that existed. Fix: `build.rs` printing `cargo:rerun-if-changed=<dist dir>` (cargo scans a directory recursively). After adding it the rebuild embedded the new dist (binary grew 1,030,728 to 1,039,584 bytes).
- Cache headers, ETag, compression are not done in the spike (rust-embed gives a sha256 per file for ETag; M1 detail).

Consequence for plan: section 4.1 text below.

## P2 Rust-only CI jobs without `web/dist`

Failure (clean checkout, no dist), both `cargo clippy --workspace -- -D warnings` and `cargo test --workspace`:

```
error: #[derive(RustEmbed)] folder '.../crates/cli/../../web/dist' does not exist.
error[E0599]: no associated function or constant named `get` found for struct `Ui`
```

Even debug builds fail: the derive checks the folder at compile time.

Options:
| Option | Verdict |
| --- | --- |
| `#[allow_missing = true]` on the embed struct | **Recommended.** One attribute, no build.rs logic, no stub file. Missing folder compiles to an empty embed. Present in rust-embed 8.14.0 (`rust-embed-impl/src/lib.rs:439,482`). Proven |
| `build.rs` that creates an empty `web/dist` | Works but writes into the source tree from a build script; more code for the same result |
| Commit a stub `dist/index.html` | Pollutes git, fights `dist/` in `.gitignore`, can ship by accident |
| cfg/feature flag (`embed-ui`) | Works, but an extra feature to remember in release builds; a release built without it silently has no UI |
| `include`/`exclude` attrs | Do not help: they filter files, the folder must still exist |

Risk of the recommendation: a release build made without running `pnpm build` first compiles fine and ships a binary with no UI. Guard in the release workflow: build web first, and add a smoke step (`curl /` after start, or `prr --version` plus a check that the embed is non-empty). Optional hardening: `build.rs` emits `cargo:warning` when the folder is missing and `PROFILE=release`. A runtime check (embed has `index.html`, else print a clear error) is cheap.

Proof (clean state, no `ui-dist`/`dist` present): `cargo clippy --workspace --all-targets -- -D warnings` rc 0; `cargo test --workspace` rc 0 (1 test passed).

## P3 `cargo install` from crates.io

Commands and results:
1. `cargo package -p prr-spike-cli --list` with the UI at `web/dist` (outside the crate): list is `Cargo.toml(.orig)`, `Cargo.lock`, `build.rs`, `src/main.rs`, `.cargo_vcs_info.json`. **No UI.** A crate cannot reference files outside its folder; a package built from it would not compile (missing folder) or, with `allow_missing`, ship with no UI.
2. `cargo publish --dry-run -p prr-spike-cli` fails: `all dependencies must have a version requirement specified when publishing. dependency prr-spike-core does not specify a version`. After adding `version = "0.0.1"` next to `path`, it fails with `no matching package named prr-spike-core found (crates.io index)`: the internal crate must already be on crates.io.
3. Fix applied: Vite `build.outDir = "../crates/cli/ui-dist"` (`web/vite.config.ts`), `#[folder = "ui-dist"]`, `include = ["src/**", "build.rs", "ui-dist/**", "Cargo.toml"]` in `crates/cli/Cargo.toml`. `ui-dist` is gitignored (`spikes/packaging/.gitignore`); `include` overrides the ignore, so the files ship. `cargo package --list` now shows `ui-dist/index.html` and `ui-dist/assets/*.js`.
4. `cargo package --workspace --allow-dirty` (cargo 1.100 packages and verifies the workspace in dependency order using a temporary local registry, so core need not be on crates.io yet): rc 0, verify build of the unpacked cli crate passed. `.crate` sizes: cli 7.2 KB, core 1.0 KB.
5. Unpack both `.crate` files into a scratch dir, then `cargo install --path <unpacked cli> --root <tmp> --config 'patch.crates-io.prr-spike-core.path=<unpacked core>'`: rc 0 in 12 s, installed `prr` serves the embedded index. The unpacked folder has no `web/` and `build.rs` does not call Node, so the install needs no Node. (My `PATH` excluded `~/.cargo` neighbours but `node` also lives in `/usr/bin`, so "no Node on PATH" itself was not strictly proven; the build has no step that could call it.)
6. The `patch` only stands in for "core is on crates.io". A true end-to-end `cargo install prr-spike-cli` was not run (no real publish, by rule).

Conditions found:
- C1 UI inside the cli crate folder (`crates/cli/ui-dist`), produced by the web build, in `include`. The release workflow and any publish step must run `pnpm build` first. `cargo publish` of a stale or empty `ui-dist` ships a broken UI: the publish job must build web and check `ui-dist/index.html` exists.
- C2 Every internal crate must be published, in dependency order, each with `version` on path deps. For core + forge crates + server + cli that is 4 or more crates, all with public names, all lock-stepped by version. Or: one published crate (cli) that contains the code, with the workspace split kept for dev only (not possible without moving code; a workspace of several crates means several publishes). Or: publish only a thin cli crate and keep the others unpublished: impossible, a published crate cannot depend on unpublished path crates.
- C3 Crate names: `prr` is taken. The cli crate needs another name (e.g. `prr-cli`; the bin can stay `prr`). Every internal crate name must also be free (the 4 checked are free today; reserve early). Caveat: `cargo install prr-cli` and danobi's `cargo install prr` both install a binary called `prr` (the second overwrites unless `--force` is avoided). Install docs must say so. This also touches decision 47 (command name).
- C4 Release profile: `cargo install` of a crates.io package ignores the workspace `[profile.release]` (the packaged manifest is its own root). The installed binary was 1.8 MB against 1.04 MB from the workspace build. Cause not isolated (likely missing `strip`/LTO). Fix: repeat the profile in the published crate, or accept a larger binary for the cargo path.
- C5 Build from source on the user machine: needs a Rust toolchain and compiles all deps (minutes in M1, not measured). Self-update (`prr update`) and release assets stay the main path; `cargo install` users update with `cargo install` again.
- C6 crates.io size limit is 10 MB per crate: the real UI (React bundle) is far below this. The real `cargo package` must be re-checked when the UI exists.

Conclusion: **works with conditions** (C1 to C4). It costs: a publish pipeline for N crates, name reservation, a build-web-before-publish guard. It adds no benefit over install script + release downloads except users who already have Rust.

## P4 Build times (risk 32)

| Run | Time |
| --- | --- |
| Clean release build, no dist (`cargo clean`, then build; axum + tokio + rust-embed) | 8.7 s first run, 2.5 s a later run (warm registry and page cache) |
| Release rebuild after touching `main.rs` | 2.1 s |
| Release rebuild after a no-op | 0.05 s |
| `pnpm build` of a one-file Vite app | 0.06 s (vite itself); `pnpm install` 1.2 s |
| `cargo install` from unpacked crate (own target dir) | 12 s |

Not representative: no SQLite, TLS, reqwest, serde, tokio full. Re-measure in M1 once the real dependency set exists; the thin-LTO and per-target-cache decisions in risk 32 stand untested.

### P4 re-measured in M1

Real dependency set (axum, tokio, rusqlite, reqwest, serde, rust-embed with the built web UI). Linux, 16 cores, rustc 1.100.1, 2026-12-08.

| Measure | Result |
| --- | --- |
| `target/release/prr` size | 16,463,472 bytes (about 15.7 MiB) |
| Clean release build (`cargo build --release -p prr-cli`, fresh `CARGO_TARGET_DIR`, warm registry) | 21 s |
| Incremental release build after touching `crates/cli/src/main.rs` | 7 s |

The risk 32 worry (slow release builds) does not show up at this size on a 16 core machine. CI runners with fewer cores will be slower; re-check on the first CI run.

## Proposed plan wording

### Section 4.1 (after the paragraph "One process, one small binary")

> The UI is built with Vite straight into the `cli` crate folder (`crates/cli/ui-dist`, gitignored) and embedded with `rust-embed` (`#[folder = "ui-dist"]`, `#[allow_missing = true]`, `mime-guess` feature). Debug builds read the folder from disk, release builds embed it. The `cli` crate has a `build.rs` with `cargo:rerun-if-changed=ui-dist`, so a newly built UI is always picked up. Rust-only CI jobs (clippy, test) need no UI build because of `allow_missing`; the release workflow builds `web/` first and smoke-tests the binary (`/` returns the index). Proven in the M0 packaging spike (`docs/spikes/packaging.md`).

Repo layout table row for `web/`: "React + TypeScript UI (Vite, pnpm). Builds into `crates/cli/ui-dist`, embedded with `rust-embed`".

### Section 4.2 (Install bullet)

> Install like vpr (decision 47): install script and release download per target, with self-update. `cargo install` is possible but only with conditions (see section 5 Packaging row); it is not the primary path. No npm package.

### Section 5 Packaging row

> One binary per target as GitHub release assets, install script, self-update from GitHub releases (decision 47). `cargo install prr-cli` is optional and works only if: the UI is built into the cli crate folder and listed in `include`; all internal crates are published in order with versioned path deps; the publish job builds `web/` first; crate names are reserved (`prr` itself is taken on crates.io by another tool that also installs a `prr` command). M0 spike: proven with `cargo package --workspace` and `cargo install --path` from the unpacked `.crate`. No npm package.

### Risks

- Risk 26: "setup proven in M0 packaging spike (embed, `allow_missing`, `build.rs` rerun)". Remaining risk: a release built without the web build ships no UI; mitigation is the smoke test in the release workflow.
- Risk 38: "Works with conditions (spike): needs UI inside the cli crate, N crates published, free names. Fallback stays install script + downloads."

## QUESTION

QUESTION: Do we offer `cargo install` at all? Forced choice, because the answer changes crate names and the release pipeline.

| Option | Cost | Note |
| --- | --- | --- |
| A. Drop `cargo install`; install script + release downloads only (recommended) | None | Matches vpr. Avoids publishing 4+ crates, name reservation, the stale-UI publish risk, and the `prr` binary name clash with crates.io `prr` |
| B. Publish all workspace crates (`prr-core`, forge crates, `prr-server`, `prr-cli`) | Publish pipeline in order, lock-stepped versions, UI-in-crate (C1), profile duplication (C4) | Works; do it later if users ask |
| C. Collapse to one published crate | Gives up the multi-crate split (decision 48) | Not recommended |

Whichever is picked, the crate names (C3) should be reserved or chosen now, and decision 47's name check should note the existing `prr` crate and command.
