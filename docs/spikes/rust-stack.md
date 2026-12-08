# M0 spikes: Rust stack (R1 to R6)

Date: 2026-12-08. Toolchain: cargo 1.100.1, Linux. Crate dates come from the crates.io API (newest version of each crate on the day of the spike). All spikes are throwaway crates under `spikes/`, each with its own `Cargo.toml` and `[workspace]` (no shared workspace). `target/` is ignored by the root `.gitignore`.

## Summary

| id | question | answer (one line) | confidence |
| --- | --- | --- | --- |
| R1 | Which migrations crate? | `rusqlite_migration` 2.9 (Apache-2.0). `refinery` 0.10 works but only supports rusqlite up to 0.40, so it cannot share a build with rusqlite 0.43. | verified by running |
| R2 | Async pattern for rusqlite? | `tokio-rusqlite` 0.10 (one writer connection, one reader connection, WAL). `spawn_blocking` + `Mutex` also works and is equally fast; the pick is about less code, not speed. | verified by running |
| R3 | Keychain crate? | `keyring` is now 4.2 (the plan says 3.x). Default feature `v1` enables real stores: Secret Service (Linux), Keychain (macOS). Real round trip across processes works here. Without a store there is no silent mock any more in 4.x; the silent mock is the 3.x behaviour (also shown). Keyutils fallback works too. | verified by running (Linux); verified from official docs (macOS) |
| R4 | Mock HTTP server? | Both `wiremock` 0.6.5 and `httpmock` 0.9.0 pass the fixture + header test. Recommend `httpmock` (released Oct 2026; wiremock's last release was Aug 2025). | verified by running |
| R5 | TypeScript types? | `ts-rs` 12.0.1 (stable). `specta` is still `2.0.0-rc.28` with exact `=` pins and a separate `specta-serde` crate. Both generate correct output; CI drift check works with a fresh-dir diff. | verified by running |
| R6 | Self-update crate? | `self_update` 1.3.4: GitHub releases, asset match by target triple, SHA256 / GitHub digest check, zipsign signatures, token for private repos. `axoupdater` only updates apps installed by a cargo-dist installer. | verified by running (config, asset match, digest parse); verified from official docs/source (everything else); a real update was not run |

Licenses are all MIT, Apache-2.0 or MIT OR Apache-2.0: compatible with AGPL-3.0 (decision 23).

---

## R1 Migrations crate

Spike: `spikes/sqlite/` (rusqlite_migration) and `spikes/sqlite/refinery-check/` (refinery). Same two SQL files in `spikes/sqlite/migrations/`.

| crate | version | license | latest release | rusqlite it needs |
| --- | --- | --- | --- | --- |
| `rusqlite` (bundled) | 0.43.0 | MIT | 2026-11-15 | n/a |
| `rusqlite_migration` | 2.9.0 | Apache-2.0 | 2026-11-23 | `^0.43` |
| `refinery` | 0.10.0 | MIT | 2026-10-02 | `>=0.23, <=0.40` |

Commands:

```
cd spikes/sqlite && cargo test r1                 # rusqlite_migration: 2 migrations, re-run no-op
cd spikes/sqlite/refinery-check && cargo test     # refinery: same proof
```

Result: both pass (applied 2, re-run applied 0; columns `id, title, state`).
- First attempt put both in one crate: cargo failed with a `links = "sqlite3"` conflict (`libsqlite3-sys`), because refinery stops at rusqlite 0.40. Refinery therefore trails the current rusqlite by three releases and would hold back every rusqlite upgrade (and `tokio-rusqlite`, which tracks 0.43).
- `rusqlite_migration`: migrations are Rust values (`M::up(include_str!(..))`), version kept in `PRAGMA user_version`, no extra table, `validate()` works as a unit test. Embeds SQL with `include_str!`; no build macro.
- `refinery`: `embed_migrations!` macro, own `refinery_schema_history` table with checksums, file naming `V1__name.sql`.

Recommendation: `rusqlite_migration`. It follows rusqlite releases (same author tracking), is the smaller design, and has no version lag.

Plan section 5, DB row (proposed): "SQLite via `rusqlite` 0.43 (bundled) + `rusqlite_migration` 2.9 (migrations run at start-up, version in `user_version`); `tokio-rusqlite` 0.10 for async (see R2). Crate versions move together (they share `libsqlite3-sys`). Hidden behind a small own `Db` module."

## R2 rusqlite async pattern

Spike: `spikes/sqlite/tests/spike.rs`.

| crate | version | license | latest release |
| --- | --- | --- | --- |
| `tokio-rusqlite` | 0.10.0 | MIT | 2026-11-20 |
| `deadpool-sqlite` (looked at, not used) | 0.15.0 | MIT OR Apache-2.0 | 2026-12-02 |
| `tokio` | 1.54.1 | MIT | n/a |

Command: `cd spikes/sqlite && cargo test r2` (WAL, `PRAGMA journal_mode=WAL` asserted).

Workload: 8 writer tasks x 50 inserts + 8 reader tasks x 50 `count(*)`, concurrent, on a multi-thread tokio runtime; final count asserted = 400.

| pattern | result | time (400 commits) |
| --- | --- | --- |
| `spawn_blocking` + `Arc<Mutex<Connection>>` writer, reader connection opened per call | pass | 4.6 s |
| `tokio-rusqlite`: one writer `Connection`, one reader `Connection`, clones across tasks | pass | 4.2 s |

Both are bound by one fsync per commit (default `synchronous=FULL`), so the time says nothing about the pattern; production should set `synchronous=NORMAL` in WAL and batch writes. No `database is locked` errors in either run.

Differences: `tokio-rusqlite` gives each connection its own thread and a cloneable async handle (`conn.call(|c| ...).await`); no `Mutex` poisoning, no `spawn_blocking` plumbing. The closure error type needs one annotation (`Ok::<_, tokio_rusqlite::Error>`). Cost: one extra crate that must match the rusqlite version (it re-exports rusqlite). `spawn_blocking` needs no extra crate but each call site repeats the lock and move boilerplate. Not tried: a reader pool (`deadpool-sqlite`); needed only if reads become a bottleneck.

Migrations run on a plain blocking `Connection` at start-up before the async handles open (that is what the test does).

Recommendation: `tokio-rusqlite` with one writer and one reader handle (more readers later), WAL, behind the own `Db` interface so it can be swapped for `spawn_blocking` without touching callers.

## R3 keyring

Spike: `spikes/keyring/` (round trip), `spikes/keyring/core-only/`, `spikes/keyring/v3-no-features/`.

| crate | version | license | latest release |
| --- | --- | --- | --- |
| `keyring` | 4.2.0 | MIT OR Apache-2.0 | 2026-08-29 |
| `keyring` (old major, for the comparison) | 3.6.3 | MIT OR Apache-2.0 | 2025-07-27 |
| `keyring-core` | 1.1.0 | MIT OR Apache-2.0 | 2026-11-20 |
| `linux-keyutils-keyring-store` | 1.0.0 | MIT OR Apache-2.0 | 2026-04-21 |
| `zbus-secret-service-keyring-store` | 1.0.1 | MIT OR Apache-2.0 | 2026-08-15 |
| `apple-native-keyring-store` | 1.0.3 | MIT OR Apache-2.0 | 2026-11-22 |

Current major is **4**, not 3. In 4.x `keyring` is a thin wrapper over `keyring-core`; the stores are separate crates.

Features (from the 4.2.0 `Cargo.toml` and docs):

| feature | effect |
| --- | --- |
| `v1` (default) | Real native store, same API as old 3.x `Entry`: macOS Keychain (`apple-native-keyring-store`), Windows Credential Manager, Linux/Unix Secret Service over pure-Rust zbus (`zbus-secret-service-keyring-store`; no system libdbus needed). Needs no further feature flags. |
| `cli` | Pulls in every store (for the keyring demo CLI); do not use in an app. |
| none of the two | `compile_error!`: at least `v1` or `cli` must be on. |
| Own composition | Depend on `keyring-core` + a store crate (for example `linux-keyutils-keyring-store`) and call `set_default_store(..)`. The `v1` module has no keyutils; keyutils needs this route. |

macOS: verified from docs/source only (`v1` selects `apple-native-keyring-store::keychain::Store` on `target_os = "macos"`); not run, no Mac here.

Environment: Secret Service **is** running here (`busctl --user list` shows `org.freedesktop.secrets` owned by `gnome-keyring-d`). Nothing was installed.

Commands (dummy service `prr-spike-dummy-service`, dummy value, deleted at the end of each test):

```
cd spikes/keyring && cargo test                      # 2 tests
cd spikes/keyring/v3-no-features && cargo test -- --nocapture
cd spikes/keyring/core-only && cargo test -- --nocapture
```

Results:
- `secret_service_round_trip_across_processes`: pass. Four separate runs of the `kr` binary: `get` (absent, fails), `set`, `get` (value matches), `delete`, `get` (absent, fails). Persistence across processes proves a real store, not memory.
- `keyutils_round_trip_across_processes`: pass, same steps via `keyring-core` + `linux-keyutils-keyring-store`. Keyutils is the kernel keyring: no daemon needed, but contents do not survive a reboot and it can be missing in containers. It fits the plan's risk 21 as a middle fallback before the `0600` file.
- `v3-no-features`: keyring 3.6.3 without features. `set_password` returns `Ok`, the same `Entry` reads it back, a fresh `Entry` (as a new process would be) gets `NoEntry`. This confirms the plan's "silently uses a mock" for 3.x.
- `core-only`: keyring 4.x ecosystem with no store: `Entry::new` returns `Error::NoDefaultStore` at once. The silent mock is gone in 4.x; a missing store is a loud error (use `keyring::Entry::store_status()` for a start-up check). The explicit mock is `keyring-core`'s `sample` feature, not enabled by default.

Consequence: the keyring spike needs a Secret Service session, so run it by hand or in a CI job with a D-Bus + keyring daemon; the unit tests of the app should use a fake behind a small trait.

Plan section 5, Keychain row (proposed): "`keyring` 4.x with the default `v1` feature (macOS Keychain, Windows Credential Manager, Linux Secret Service via zbus). 4.x has no silent mock: a missing store returns `NoDefaultStore`/`store_status()` error, which maps to the `0600` file fallback (risk 21); optional middle step `keyring-core` + `linux-keyutils-keyring-store`. Tests use a fake behind a small own trait."

## R4 Mock HTTP server

Spike: `spikes/mock-server/`. Fixture: `spikes/mock-server/fixtures/github_pr.json`.

| crate | version | license | latest release |
| --- | --- | --- | --- |
| `wiremock` | 0.6.5 | MIT/Apache-2.0 | 2025-08-24 |
| `httpmock` | 0.9.0 | MIT | 2026-10-20 |
| `reqwest` | 0.13.5 | MIT OR Apache-2.0 | n/a |

Command: `cd spikes/mock-server && cargo test`. Both tests pass (0.02 s): serve the fixture on a random port, request without `Authorization` header gets 404 (no match), request with `Bearer dummy-token` gets 200, the `x-ratelimit-remaining` response header reaches reqwest, the JSON body parses, and the mock verifies exactly one matching call (`.expect(1)` in wiremock, `mock.assert_async()` in httpmock).

Recommendation: `httpmock` as the default, because it is the more recently released (wiremock's last release is 15 months old; it is stable and its API is nicer to read, so it is a fine fallback). Switching later is cheap: the fixture JSON files stay the same and only the test helper changes, so keep the mounting code in one `testkit` module (risk 33).

Plan section 5, Tests (server) row (proposed): "`cargo test`, recorded forge fixtures (JSON files) served by `httpmock` 0.9 (`wiremock` 0.6 verified as fallback), fake Claude and Codex CLIs".

## R5 TypeScript type generation

Spikes: `spikes/typegen/ts-rs/`, `spikes/typegen/specta/`. Same model in both: struct `PullRequest` with `u32`, `String`, enum `ReviewState` (internally tagged, `snake_case`, one struct variant), timestamps (ts-rs proof: `jiff::Timestamp` and `Option<Timestamp>`; specta proof: `chrono::DateTime<Utc>`, left unchanged because specta is not picked), `Vec<Label>`, `rename_all = "camelCase"`, and one field with its own `#[serde(rename = "authorLogin")]`. The ts-rs proof also has a forge id as `String` (`id`) and a local counter `i64` with `#[ts(type = "number")]` (`local_seq`).

| crate | version | license | latest release | note |
| --- | --- | --- | --- | --- |
| `ts-rs` | 12.0.1 | MIT | 2026-01-31 | stable, feature `jiff-impl` (needs `jiff` 0.2) |
| `jiff` | 0.2.46 | MIT OR Unlicense | n/a | date/time crate for the stack (`chrono` is banned, RUSTSEC-2026-0543); `serde` feature |
| `specta` | 2.0.0-rc.28 | MIT | 2026-11-05 | release candidate (newest 1.x stable is 1.0.5, a different API) |
| `specta-typescript` | 0.0.15 | MIT | 2026-11-05 | pins `specta` with `=` |
| `specta-serde` | 0.0.15 | MIT | 2026-11-05 | needed to honour serde attributes |

Commands:

```
cd spikes/typegen/ts-rs
TS_RS_EXPORT_DIR=generated cargo test          # writes generated/*.ts, runs serde JSON shape test
cd ../specta
cargo run -q -- generated/bindings.ts && cargo test
```

Results: both pass and both produce the right shapes (camelCase, rename, tag, `string | null`, array, timestamp as `string`).

| | ts-rs 12 | specta rc.28 |
| --- | --- | --- |
| Output | one `.ts` per type, imports between them (`generated/PullRequest.ts`, ...) | one `bindings.ts` |
| Enum | `{ "kind": "pending" } \| ... \| { "kind": "changes_requested", reason: string }` | same shape |
| Vec | `Array<Label>` | `Label[]` |
| date type | `string` for `jiff::Timestamp` (feature `jiff-impl`) | `string` for chrono (feature `chrono` on `specta`; not re-run with jiff, specta is not picked) |
| Export trigger | `#[ts(export)]` creates a `cargo test` per type | explicit call with a registered root type (`Types::default().register::<T>()`) |
| Setup | one crate | three crates, `=` version pins, `specta_serde::Format` passed to the exporter |
| Maturity | stable 12.x | rc; README and crate docs already disagree on the export call signature |

Drift check (CI), tried on ts-rs: regenerate into a fresh folder and compare to the committed folder:

```
TS_RS_EXPORT_DIR=$(mktemp -d) cargo test export_bindings
diff -r generated "$TS_RS_EXPORT_DIR"        # exit 1 on any difference
```

(Equivalent: regenerate in place, then `git diff --exit-code web/src/generated`.) Verified: with no change `diff -r` is silent; after adding a field `draft: bool` to the struct it printed the changed `PullRequest.ts` line and exited 1; the change was reverted. The same approach works for specta (`cargo run -- <fresh file>` then `diff`; checked: no drift reported).

Date crate: `jiff` 0.2 with ts-rs feature `jiff-impl` (exists in ts-rs 12.0.1, seen with `cargo info ts-rs --verbose`). Verified by running: `cd spikes/licenses && cargo deny check` passes with `jiff` added (advisories, bans, licenses, sources ok). Fallback if it ever fails: `time` with `time::serde::rfc3339` and `#[ts(type = "string")]`.

Id rule (decision): forge ids (GitHub REST/database ids, GraphQL node ids, Bitbucket ids and uuids) are opaque `String` in the API model on the wire. GitHub database ids exceed 32 bits, so `u32`/`i32` is wrong. GraphQL node ids are already strings; numeric ids are stringified at the adapter edge. ts-rs maps `i64`/`u64` to `bigint`, but `JSON.parse` yields `number`, so a bare `i64` over the wire is a type lie. A local SQLite row id that crosses the wire may be `i64` with `#[ts(type = "number")]`, only if guaranteed below 2^53; prefer strings for anything forge-sourced.

Verified by running (`cd spikes/typegen/ts-rs && TS_RS_EXPORT_DIR=generated cargo test`): 5 tests pass (3 export, 2 JSON shape). The new test `id_is_string_and_timestamp_is_rfc3339` serializes a struct with id `9007199254740993` (above 2^53) and checks the JSON id is the exact string, `updatedAt` is `"2026-01-02T03:04:05Z"`, `localSeq` is a JSON number, and the struct round-trips. Generated TS: `id: string`, `localSeq: number`, `updatedAt: string`. Drift check re-run with the commands above: `diff -r` silent, exit 0.

Recommendation: `ts-rs`. Stable, smaller setup, per-type files that diff cleanly. Specta's strengths (typed commands, multiple languages) are not needed for a REST + SSE API.

Plan section 5, Type sharing row (proposed): "TypeScript types generated from Rust with `ts-rs` 12 (`jiff-impl`, timestamps are `jiff::Timestamp`) into `web/src/generated/`; CI regenerates into a temp folder and `diff -r` fails on drift. Forge ids are opaque `String` on the wire (numeric ids stringified at the adapter edge); local counters that cross the wire are `i64` with `#[ts(type = "number")]` and must stay below 2^53."

M1: ts-rs `i64` counters are checked in `prr-core` (`crates/core/src/model.rs`, test `counters_are_json_numbers`): counters with `#[ts(type = "number")]` serialize as JSON numbers and the generated TypeScript says `number`; forge ids stay `String`.

## R6 Self-update crate

Spike: `spikes/self-update/` (compiles and configures; never downloads or replaces a binary).

| crate | version | license | latest release |
| --- | --- | --- | --- |
| `self_update` | 1.3.4 | MIT | 2026-12-01 |
| `axoupdater` | 0.10.3 | MIT OR Apache-2.0 | 2026-10-21 |

Command: `cd spikes/self-update && cargo test` (3 tests pass): the GitHub `Update` builder configures and builds; `Release::asset_for(target)` picks the right file from a list of 4 target assets plus `SHA256SUMS` and returns `None` for an unknown target; `Checksum::parse_digest("sha256:...")` works and rejects `md5:`.

| need | `self_update` 1.3.4 | `axoupdater` 0.10.3 |
| --- | --- | --- |
| GitHub releases backend | yes (`github` feature, also gitlab, gitea, s3, manifest) | yes (and Axo Releases) |
| Asset per target | asset name must contain the target triple; fallback to arch + OS tokens; optional `asset_identifier`; custom `asset_matcher` | n/a: it runs the cargo-dist installer from the release |
| Checksum | `checksums` feature: `checksum_from_asset("SHA256SUMS")`, `verify_checksum`, and `verify_release_digest` (GitHub's per-asset `sha256:` digest) | not in the library; delegated to the installer script (not checked) |
| Signature | `signatures` feature: zipsign (ed25519) via `verifying_keys` | none seen |
| Private repo / token | `auth_token(..)`, or `auth_token_from_env` (`GH_TOKEN`, `GITHUB_TOKEN`) | `set_github_token(..)` (documented for rate limits; private asset download not checked) |
| Constraint | none: any release layout with archives named after the target | only apps installed by a cargo-dist installer (needs the install receipt), and releases built by cargo-dist |
| Maintenance | active (release 2026-12-01) | active (2026-10-21), but tied to cargo-dist |

Fit with decision 47 (install script, binaries as GitHub release assets, self-update): `self_update` works with our own release workflow and the plain install script. `axoupdater` would force cargo-dist as the release and install tool for the whole project. Not verified: an actual download/replace on a real release (would need a published release; the code path was read, not run).

Recommendation: `self_update` with features `checksums`, `signatures` and default `github`, rustls, tar.gz (add `archive-zip` only if a Windows asset ships). Release assets named `prr-<version>-<target-triple>.tar.gz` plus a `SHA256SUMS` asset.

Plan section 5, Packaging row (proposed): "One binary per target as GitHub release assets (`prr-<version>-<target-triple>.tar.gz` + `SHA256SUMS`), install script, `prr self-update` via `self_update` 1.3 (GitHub backend, SHA256 check, optional zipsign signature, token for private repos); `cargo install` only if M0 shows it works".

---

## Open points for the owner

- None forced. Soft choices: keyutils as an extra fallback before the `0600` file (R3); `httpmock` over `wiremock` (R4); signing releases with zipsign or checksums only (R6).
