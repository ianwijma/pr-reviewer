# Spike: licenses (M0, L1 to L3)

Date: 2026-12-08. Decision 23: prr is AGPL-3.0. Proof code: `spikes/licenses/` (throwaway crate, own `[workspace]`, `target/` ignored by the root `.gitignore`). Tools: cargo 1.100.1, cargo-deny 0.22.2 (already installed), npm, pnpm 10.34.9.

## Summary

| id | question | answer (one line) | confidence |
| --- | --- | --- | --- |
| L1 | Are all planned Rust crates (full tree) AGPL-compatible? | Yes. 265 third-party crates (Linux + macOS targets); every one passes `cargo deny check licenses` with the allow-list in `deny.toml`. No GPL-incompatible, missing or unknown license. | verified by running |
| L1 | `ring` / OpenSSL-style licenses? | `ring` and `webpki-roots` are not in the build (`reqwest` rustls uses `aws-lc-rs` + `rustls-platform-verifier`). `aws-lc-sys` mentions OpenSSL but its LICENSE file says the OpenSSL-derived code is Apache-2.0 (no advertising clause). No `openssl` crate. | verified by running + license file read |
| L1 | MPL-2.0 needed? | No crate uses it today (not encountered). Kept in the allow-list: MPL-2.0 is file-level copyleft and explicitly allows a larger work under GPL-family terms (section 3.3). | verified from official docs |
| L1 | Advisories / bans / sources | `bans`, `sources` pass (only a duplicate `syn` warning). `advisories` FAILED on `chrono` (RUSTSEC-2026-0543: unmaintained, no fix). **Use `time` (or `jiff`), not `chrono`.** After the swap all four checks pass. | verified by running |
| L2 | UI package licenses | 16 of 18 are MIT; `@pierre/diffs` 1.7.3 is Apache-2.0 (registry says lowercase `apache-2.0`), `@playwright/test` is Apache-2.0. All compatible with AGPL-3.0. | verified by running (`npm view`) |
| L3 | Rust CI gate | `cargo deny check licenses advisories bans sources` with `deny.toml` (committed). Fails the job on a new bad license. | verified by running |
| L3 | npm CI gate | `pnpm licenses list --prod --json` + `jq` allow-list works in `spikes/diff-viewer` (tested pass and fail). No extra package needed. | verified by running |

Decision for the owner: none. One plan change: the date crate is `time`, not `chrono` (see L1, advisories).

---

## L1 Rust crate licenses

Files: `spikes/licenses/Cargo.toml`, `spikes/licenses/deny.toml`, `spikes/licenses/src/main.rs` (empty `main`).

The crate depends on the whole planned set: `clap` (derive), `anyhow`, `tokio`, `axum`, `rust-embed` (mime-guess), `mime_guess`, `rusqlite` 0.43 (bundled), `rusqlite_migration`, `tokio-rusqlite`, `reqwest` 0.13 (rustls, no default features), `serde`, `serde_json`, `ts-rs` 12, `keyring` 4.2, `self_update` 1.3 (checksums, signatures), `time`, and `httpmock` (dev). The `reqwest` GitHub and Bitbucket clients are hand-written (G4, B5), so no `octocrab` or generated client is in the tree.

Commands:

```
cd spikes/licenses
cargo check                                  # passes (warnings: unused deps only)
cargo deny check licenses                    # licenses ok
cargo deny check advisories bans sources     # all ok after chrono -> time
cargo deny list                              # per-license crate list
```

### Result

265 third-party crates in the dependency graph for the four release targets (`x86_64` and `aarch64` for Linux gnu and macOS). Counts are per license term (a crate with `MIT OR Apache-2.0` counts under both):

| license | crates | notes |
| --- | --- | --- |
| MIT | 235 | |
| Apache-2.0 | 184 | mostly `MIT OR Apache-2.0` |
| Unicode-3.0 | 19 | `icu_*`, `zerovec`, `unicode-ident` (via `url` / `idna`) |
| ISC | 7 | `aws-lc-rs`, `aws-lc-sys`, ... |
| BSD-3-Clause | 5 | `aws-lc-sys`, `matchit` (MIT AND BSD-3-Clause), ... |
| Unlicense | 5 | `aho-corasick`, `memchr`, `walkdir`, `same-file`, `termcolor` (all `OR MIT`) |
| Apache-2.0 WITH LLVM-exception | 3 | `rustix`, `linux-raw-sys`, `zipsign-api` (all as an option) |
| MIT-0 | 2 | `dunce` and one `aws-lc-sys` option (both `OR`) |
| Zlib | 2 | `foldhash`, `miniz_oxide` |
| 0BSD, BSL-1.0, CC0-1.0 | 1 each | `adler2` (OR), `ryu` (OR), `dunce` (OR) |
| AGPL-3.0-only | 1 | the spike crate itself |
| Missing / unknown / GPL-incompatible | **0** | |

Mandatory-license crates (no `OR` escape), worth knowing:
- `aws-lc-sys` 0.47: `ISC AND Apache-2.0 AND MIT AND BSD-3-Clause AND ...`. All permissive. Its LICENSE file says it is a fork of BoringSSL / OpenSSL, but the OpenSSL-derived code is Apache-2.0 (checked in the crate source), not the old OpenSSL/SSLeay advertising license (which is GPL-incompatible).
- `ring` 0.17 (`Apache-2.0 AND ISC`) appears in the `cargo metadata` package list but not in the build graph (`cargo tree --target all -i ring` prints nothing).
- `unicode-ident`: `(MIT OR Apache-2.0) AND Unicode-3.0`; Unicode-3.0 is permissive.
- `encoding_rs` / `webpki-roots` (`CDLA-Permissive-2.0`): not in the graph with reqwest 0.13 + rustls-platform-verifier; allowed anyway.

Apache-2.0 vs AGPL: Apache-2.0 is compatible with GPLv3 and AGPLv3 (one-way: the combined binary is AGPL). It is not compatible with GPLv2-only; irrelevant here because prr is AGPL-3.0.

### Why MPL-2.0 is allowed

MPL-2.0 copyleft applies per file: changes to MPL files must stay MPL. Section 3.3 lets MPL code be combined into a larger work under GPL / LGPL / AGPL ("Secondary Licenses"), so linking an unmodified MPL crate into an AGPL binary is fine. No crate uses it now, so the entry is a standby (cargo-deny warns "license not encountered", which is harmless; it also warns for `BSD-2-Clause` and `CDLA-Permissive-2.0`). If prr ever patches an MPL crate, those files stay MPL and the patch must be published.

### Advisories, bans, sources

| check | result |
| --- | --- |
| `licenses` | ok (3 "not encountered" warnings) |
| `bans` | ok. Warning: `syn` 2.x and 3.x both present (`multiple-versions = "warn"`). `openssl`, `openssl-sys`, `native-tls` are denied and absent. |
| `sources` | ok (crates.io only) |
| `advisories` | With `chrono`: **FAILED**, RUSTSEC-2026-0543 "chrono is unmaintained; all versions affected; alternatives `jiff`, `time`". With `time` 0.3: ok. |

Consequence: the plan says "chrono or time". Pick `time` (or `jiff`). Do not use `chrono`, or `deny.toml` must ignore the advisory. Note `unmaintained = "workspace"` only flags direct dependencies; transitive unmaintained crates are not blocking.

### Consequence for the plan

- Risk 24 can change from "unverified" to "Rust crates checked in M0: all permissive; CI gate in L3".
- Plan section 5 license paragraph: replace "M0 checks every crate license" with the result above; mention `aws-lc-sys` (OpenSSL lineage, Apache-2.0) once so nobody re-raises it.
- `Cargo.lock` of the spike is committed (not ignored); it pins the versions this result is for. `target/` is ignored (`git check-ignore` confirms `.gitignore:17`).

---

## L2 UI package licenses

Command: `npm view <pkg> license version` for each package (registry state on 2026-12-08).

| package | version | license |
| --- | --- | --- |
| react | 19.3.1 | MIT |
| react-dom | 19.3.1 | MIT |
| vite | 8.4.1 | MIT |
| @tanstack/react-router | 1.171.0 | MIT |
| @tanstack/react-query | 5.108.6 | MIT |
| @tanstack/react-virtual | 3.14.32 | MIT |
| @radix-ui/react-dialog | 1.3.4 | MIT |
| cmdk | 1.1.1 | MIT |
| tinykeys | 4.0.1 | MIT |
| react-markdown | 10.1.0 | MIT |
| rehype-sanitize | 6.0.0 | MIT |
| recharts | 3.11.3 | MIT |
| tailwindcss | 4.3.5 | MIT |
| shiki | 4.6.1 | MIT |
| **@pierre/diffs** | 1.7.3 | **Apache-2.0** (registry value is lowercase `apache-2.0`, not a canonical SPDX spelling) |
| @git-diff-view/react (fallback) | 0.1.8 | MIT |
| vitest | 5.1.2 | MIT |
| @playwright/test | 1.65.2 | Apache-2.0 |

Transitive check for the diff library (`pnpm licenses list --prod` in `spikes/diff-viewer`, 55 production packages): MIT 48, apache-2.0 5 (`@pierre/diffs`, `highlights`, `patches`, `theme`, `theming`), ISC 1 (`@ungap/structured-clone`), BSD-3-Clause 1 (`diff`). With dev packages (120 total) one more kind appears: `caniuse-lite` is **CC-BY-4.0** (browser-support data, dev only through browserslist/Vite tooling; not shipped in the UI bundle; attribution license, not copyleft).

Consequence: confirms the plan's "UI picks are MIT or Apache-2.0", and `@pierre/diffs` is confirmed Apache-2.0 including its own `@pierre/*` dependencies. The plan's full UI tree (React, TanStack, Radix, Recharts, ...) is only checked at package level here; the full transitive check runs in CI (L3) once `web/` exists. Because the registry writes `apache-2.0` in lowercase, the npm gate must compare case-insensitively.

---

## L3 CI license gate

### Rust

`spikes/licenses/deny.toml` is the proposed config; copy it to the repo root when the workspace exists. It allows MIT, Apache-2.0 (also with LLVM-exception), BSD-2/3, ISC, Zlib, Unicode-3.0, MPL-2.0, CC0-1.0, Unlicense, 0BSD, BSL-1.0, CDLA-Permissive-2.0; denies `openssl`, `openssl-sys`, `native-tls`; crates.io only; `yanked = "deny"`. Targets are the four release triples (decision 49: Linux and macOS); add Windows triples if they ship.

GitHub Actions step (one job, Linux):

```yaml
  deny:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: EmbarkStudios/cargo-deny-action@v2
        with:
          command: check licenses advisories bans sources
```

Or without the action: `cargo install cargo-deny --locked && cargo deny check licenses advisories bans sources` (the action is faster, it ships a prebuilt binary; the action itself was not run here, the command was).

Notes:
- `advisories` depends on the live RustSec database, so a green PR can turn red overnight. Run `licenses bans sources` on every PR (blocking) and `advisories` on PRs plus a weekly schedule (can be non-blocking on PRs, `continue-on-error`). That is a CI-policy choice, a suggestion only.
- Run in the repo root (the future workspace), so new workspace crates are covered.

### npm

`pnpm licenses list` only lists; it has no allow-list or exit code. Verified in `spikes/diff-viewer`:

```
pnpm licenses list --prod --json | jq -e '[to_entries[]
  | select((.key|ascii_downcase) as $l
      | ["mit","apache-2.0","bsd-2-clause","bsd-3-clause","isc","0bsd","cc0-1.0","unlicense","mpl-2.0"]
      | index($l) | not)] | length == 0'
```

Result: exit 0 on the current tree (`true`); with an allow-list of only `mit` it prints `false` and exits 1 (negative test). `--prod` skips dev-only packages such as `caniuse-lite` (CC-BY-4.0); that is right for what ships in the binary. A second non-blocking run without `--prod` can list dev licenses for review. `jq` is on GitHub-hosted runners.

Alternative: `license-checker-rseidelsohn` 5.0.1 (BSD-3-Clause, `--onlyAllow "MIT;Apache-2.0;..."`). It was only looked up (`npm view`), not run; the `pnpm` + `jq` route needs no extra dependency and works with pnpm's layout, so recommended.

CI step (in the UI job, after `pnpm install --frozen-lockfile`, working directory `web/`):

```yaml
      - run: pnpm licenses list --prod --json | jq -e '[to_entries[] | select((.key|ascii_downcase) as $l | ["mit","apache-2.0","bsd-2-clause","bsd-3-clause","isc","0bsd","cc0-1.0","unlicense","mpl-2.0"] | index($l) | not)] | length == 0'
```

If a package is dual-licensed with an SPDX expression (for example `(MIT OR Apache-2.0)`), pnpm prints it as one key and the gate fails; then add that exact expression to the list after a manual check.

### Trademarks

GitHub and Bitbucket logos are trademarks and are not covered by the AGPL (plan section 5, license paragraph); follow each brand guideline. Not re-checked here.

### Consequence for the plan

- CI row in section 5: add `cargo deny` job and the `pnpm licenses` + `jq` step.
- M0 exit: the "crate licenses against AGPL-3.0" item is answered; the only action is `time` instead of `chrono`.
