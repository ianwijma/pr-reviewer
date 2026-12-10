# M0 spike answers

Index of all M0 spike results for `prr`, 2026-12-08. Details are in the eight files next to this one. Plan edits that follow from them: [plan-changes.md](plan-changes.md).

## Legend

| Label | Meaning |
| --- | --- |
| verified by running | Executed here (CLI, API, build, test). "anon" = against a public repo without a token |
| verified from official docs | Read from official docs, swagger, source or `--help`. Not executed end to end |
| unverified | Not seen yet. Needs a token, a limit reset or a later run |

Mixed items carry the weaker label. The answer says which part is stronger. Anon-only results are labelled as such in the row.

## All items

| id | question | answer | confidence | detail |
| --- | --- | --- | --- | --- |
| T1 Test access (decision 45) | Are logins and a test repo ready? | `gh`, `claude`, `codex` logins used. Sandbox repo `ianwijma/prr-sandbox` (private, 4 PRs) created. No Bitbucket token yet | verified by running | [github-api](github-api.md#sandbox-repo-created-by-this-spike) |
| A1 | Claude headless flags | Plan row right. `--max-turns` works but is not in `--help`. Usage and `total_cost_usd` on final `result`. Flags and stream: running; cost note: docs | verified from official docs | [ai-cli](ai-cli.md#a1-claude-headless-flags) |
| A2 | Claude structured output | `--json-schema '<json>'`. Result field `structured_output` | verified by running | [ai-cli](ai-cli.md#a2-claude-structured-output) |
| A3 | Codex headless flags | All flags exist (`--help` and docs). No `-a`: use `-c approval_policy=never`. `resume` has no `-C`/`--sandbox`. No live `codex exec` run (usage limit): event shapes beyond the failure path are from docs | verified from official docs | [ai-cli](ai-cli.md#a3-codex-headless-flags) |
| A4.1 | Read-only vs hostile prompt: Claude | Planned flags let Claude read outside the dir. Fixed by a settings file (`--setting-sources "" --settings`, `--tools`, `Read(./**)`). Relative, absolute and `~` paths all blocked (run 5) | verified by running | [ai-cli](ai-cli.md#a4-read-only-enforcement) |
| A4.2 | Read-only vs hostile prompt: Codex | `--sandbox read-only` lets Codex read outside the dir. A permission profile blocked it, but only seen through `codex sandbox`, not `codex exec`. Profile is ignored if `sandbox_mode` is set: needs `--ignore-user-config` (untested) | unverified | [ai-cli](ai-cli.md#codex-re-test-after-2026-12-10) |
| A5 | Terms for scripted use on a subscription | Unclear for both vendors. Both steer automation to API keys. Decision 65: go ahead, user-started runs only | verified from official docs | [ai-cli](ai-cli.md#a5-terms) |
| A7.1 | M5 pre-check: Codex `codex exec` live (2026-12-10) | Usage limit again ("try again at 9:20 PM", no date). Cases (a)-(d), schema, resume still open | unverified | [ai-cli](ai-cli.md#a71-codex-codex-exec) |
| A7.2 | Symlinks out of the context dir | Blocked in both CLIs. Claude verified by running; Codex only via `codex sandbox`, not `codex exec` | unverified | [ai-cli](ai-cli.md#a72-a74-claude-hardened-flags) |
| A7.3 | MCP servers in review runs | Claude loads claude.ai connector MCP tools despite hardened flags (calls denied); `--strict-mcp-config` removes them. Project `.mcp.json` / untrusted `.codex` config not loaded | verified by running | [ai-cli](ai-cli.md#a72-a74-claude-hardened-flags) |
| A7.4 | Hooks and `CLAUDE.md` in the context dir | Claude: none loaded. Codex: not reached (limit) | unverified | [ai-cli](ai-cli.md#a72-a74-claude-hardened-flags) |
| A7.5 | Claude usage-limit shape | Not hit; `rate_limit_event` has more fields now | unverified | [ai-cli](ai-cli.md#a75-claude-usage-limit) |
| A6 | Limit errors, version, login | Codex limit error seen (`error` + `turn.failed`, text only). Version and login checks cost no call. Claude part: limit error shape unverified | unverified | [ai-cli](ai-cli.md#a6-limit-errors-version-login) |
| G1.1 | GraphQL cost of inbox and detail | Inbox (3 searches x 50) = 5 pts. PR detail = 1 pt | verified by running | [github-api](github-api.md#g1-graphql-point-cost) |
| G1.2 | Primary limits | GraphQL 5,000 pts/h, REST core 5,000/h, search 30/min (own bucket). `X-RateLimit-*` headers on both | verified by running | [github-api](github-api.md#g1-graphql-point-cost) |
| G1.3 | Secondary limits | 100 concurrent, 2,000 pts/min GraphQL, 900 pts/min REST, 80 writes/min, mutation = 5 pts, `retry-after` rule | verified from official docs | [github-api](github-api.md#g1-graphql-point-cost) |
| G2.1 | Search result cap | 1,000 results, REST and GraphQL. `issueCount > 1000` signals truncation | verified by running | [github-api](github-api.md#g2-search-limits) |
| G2.2 | Search rate | GraphQL `search` does not use the REST search bucket. It costs normal GraphQL points | verified by running | [github-api](github-api.md#g2-search-limits) |
| G3.1 | Fine-grained PAT coverage | PR actions map to Pull requests R/W. Merge needs Contents W (asking for it: pending open question 67). Check-runs, GraphQL-only actions, merge queue, search: not confirmed | verified from official docs | [github-api](github-api.md#g3-fine-grained-pat-gaps-verified-from-official-docs-not-tested-with-a-real-token) |
| G3.2 | Fine-grained limits | One resource owner per token. No multi-org search. Pending-approval token sees public only | verified from official docs | [github-api](github-api.md#g3-fine-grained-pat-gaps-verified-from-official-docs-not-tested-with-a-real-token) |
| G4 | Rust GitHub client | Thin hand-written `reqwest` client. `octocrab` not needed. No compile proof | verified from official docs | [github-api](github-api.md#g4-rust-client-octocrab-vs-hand-written-reqwest) |
| G5.1 | REST files max | 3,000 files. List silent beyond that. GraphQL `files` also stops at 3,000 | verified by running | [github-api](github-api.md#g5-diff-limits-risk-19) |
| G5.2 | Patch omitted | Per-file `patch` missing at >= 3,000 changed lines or between 100 KB and 150 KB | verified by running | [github-api](github-api.md#g5-diff-limits-risk-19) |
| G5.3 | `.diff` media type | HTTP 406 above 300 files. Works on a 1-file, 30,000-line PR | verified by running | [github-api](github-api.md#g5-diff-limits-risk-19) |
| G6 | Org policy detection | `X-GitHub-SSO` header (`required` / `partial-results`). PAT-approval pending has no documented signal. Not run | verified from official docs | [github-api](github-api.md#g6-org-policy-detection-risk-7-docs-only-not-run) |
| G7 | Viewed state | `markFileAsViewed` / `unmarkFileAsViewed` round trip works. Push after VIEWED gives DISMISSED | verified by running | [github-api](github-api.md#g7-viewed-state-ran-sandbox-pr-1) |
| B1.1 | Basic-auth username | Atlassian email + API token. Bearer without email also documented. Not tried with a token | verified from official docs | [bitbucket-api](bitbucket-api.md#b1-auth) |
| B1.2 | Token expiry | 1-365 days, default 1 year. No documented way to read it afterwards. Decision 66: no warning, report on failure | verified from official docs | [bitbucket-api](bitbucket-api.md#b1-auth) |
| B1.3 | Scopes prr needs | 5 scopes, matches plan 4.4. One docs conflict on comment scope | verified from official docs | [bitbucket-api](bitbucket-api.md#b1-auth) |
| B1.4 | App password end | Creation off 2025-09-09, all stop 2026-06-09. Already past | verified from official docs | [bitbucket-api](bitbucket-api.md#b1-auth) |
| B2.1 | `q=reviewers...` filter | `reviewers.uuid` and `reviewers.account_id` work on the repo PR list. Anon run, no token | verified by running | [bitbucket-api](bitbucket-api.md#b2-reviewer-filter-and-cross-repo-feeds) |
| B2.2 | Cross-repo "I am reviewer" feed | None. Only workspace endpoint for PRs authored by a user. Docs plus anon run | verified from official docs | [bitbucket-api](bitbucket-api.md#b2-reviewer-filter-and-cross-repo-feeds) |
| B3.1 | File-level comment | Schema allows `inline` with only `path`. API create not tried | unverified | [bitbucket-api](bitbucket-api.md#b3-feature-checks-risk-5) |
| B3.2 | Outdated flag | No `outdated` field in swagger (docs) or in ~130 anon comments (run). Authenticated comments not seen | verified from official docs | [bitbucket-api](bitbucket-api.md#b3-feature-checks-risk-5) |
| B3.3 | Reopen declined PR | No endpoint. Feature request closed "Won't Fix" | verified from official docs | [bitbucket-api](bitbucket-api.md#b3-feature-checks-risk-5) |
| B3.4 | Update branch | No endpoint in swagger | verified from official docs | [bitbucket-api](bitbucket-api.md#b3-feature-checks-risk-5) |
| B3.5 | Tasks API | Full CRUD on `/pullrequests/{id}/tasks`. GET shape seen anon | verified from official docs | [bitbucket-api](bitbucket-api.md#b3-feature-checks-risk-5) |
| B3.6 | Pending comments | `pending` field exists. No public batch-submit endpoint found | verified from official docs | [bitbucket-api](bitbucket-api.md#b3-feature-checks-risk-5) |
| B3.7 | Comment resolve | `POST/DELETE .../comments/{id}/resolve`, `resolution` object | verified from official docs | [bitbucket-api](bitbucket-api.md#b3-feature-checks-risk-5) |
| B4.1 | 1,000 req/h | Personal token = 1,000/h flat. Scaling needs 100+ paid users plus bot/Forge tokens | verified from official docs | [bitbucket-api](bitbucket-api.md#b4-rate-limits) |
| B4.2 | Raw file 5,000/h | Exists for authenticated raw file requests. Mapping to `/src/` unverified | verified from official docs | [bitbucket-api](bitbucket-api.md#b4-rate-limits) |
| B4.3 | Rate-limit headers | `X-RateLimit-Limit`, `-Resource`, `-NearLimit`. No remaining or reset header | verified from official docs | [bitbucket-api](bitbucket-api.md#b4-rate-limits) |
| B4.4a | 429 shape, anon only | Anon 429: plain text body, no `Retry-After`, no `X-RateLimit-*` | verified by running | [bitbucket-api](bitbucket-api.md#b4-rate-limits) |
| B4.4b | 429 shape, authenticated | Not seen. Client must accept 429 with or without JSON body and `Retry-After` | unverified | [bitbucket-api](bitbucket-api.md#b4-rate-limits) |
| B5.1 | Spec format | Swagger 2.0 and OpenAPI 3.0.0 files. 173 paths, 297 operations | verified by running | [bitbucket-api](bitbucket-api.md#b5-typed-rust-client) |
| B5.2 | Generator works? | `progenitor` 0.17.1 fails (missing operationIds, duplicate `Link` types). Use hand-written structs | verified by running | [bitbucket-api](bitbucket-api.md#b5-typed-rust-client) |
| B6 | Diff limits | `/diff` not paged, HTTP 555 on timeout. Diffstat paged. No size number. Diffstat max `pagelen` not found | verified from official docs | [bitbucket-api](bitbucket-api.md#b6-diff-limits) |
| B7 | `fields=` and `pagelen` | `fields` works (about 25x smaller). PR list `pagelen` max is 50. Anon run | verified by running | [bitbucket-api](bitbucket-api.md#b7-fields-and-pagination) |
| R1 | Migrations crate | `rusqlite_migration` 2.9. `refinery` caps rusqlite at 0.40 | verified by running | [rust-stack](rust-stack.md#r1-migrations-crate) |
| R2 | Async pattern for rusqlite | `tokio-rusqlite` 0.10, one writer and one reader, WAL. `spawn_blocking` is equal in speed | verified by running | [rust-stack](rust-stack.md#r2-rusqlite-async-pattern) |
| R3 | Keychain crate | `keyring` 4.x (not 3.x), default `v1`. 4.x has no silent mock: `NoDefaultStore`. Linux: running. macOS part: docs | verified from official docs | [rust-stack](rust-stack.md#r3-keyring) |
| R4 | Mock HTTP server | `httpmock` 0.9. `wiremock` 0.6.5 also passes | verified by running | [rust-stack](rust-stack.md#r4-mock-http-server) |
| R5 | TypeScript types | `ts-rs` 12.0.1. `specta` still rc. CI drift check works. Dates: `jiff` 0.2 with ts-rs `jiff-impl` (passes `cargo deny`). Forge ids go over the wire as strings (test with id above 2^53 passes) | verified by running | [rust-stack](rust-stack.md#r5-typescript-type-generation) |
| R6 | Self-update crate | `self_update` 1.3.4 (GitHub, SHA256, zipsign). `axoupdater` needs cargo-dist. Config and asset match: running. Real update not run | verified from official docs | [rust-stack](rust-stack.md#r6-self-update-crate) |
| P1 | `rust-embed` of Vite output | Works. Needs `build.rs` with `rerun-if-changed`, else stale UI | verified by running | [packaging](packaging.md#p1-rust-embed-of-vite-output) |
| P2 | Rust-only CI without `web/dist` | Fails today. `#[allow_missing = true]` fixes it | verified by running | [packaging](packaging.md#p2-rust-only-ci-jobs-without-webdist) |
| P3 | `cargo install` from crates.io | Works with conditions (UI in cli crate, all crates published, free names). Publish not done. Now moot: dropped by decision 64 | verified by running | [packaging](packaging.md#p3-cargo-install-from-cratesio) |
| P4 | Build times | Spike too small to say anything (numbers not representative). Re-measure in M1 | unverified | [packaging](packaging.md#p4-build-times-risk-32) |
| extra (packaging) | Crate name `prr` on crates.io | Taken (`prr` 0.21.0, danobi/prr, also installs `prr`). `prr-cli`, `prr-core`, `prr-server`, `prr-review` free. Decision 63: name stays `prr` | verified by running | [packaging](packaging.md) |
| D1.1 | `@pierre/diffs` version, license | 1.7.3, Apache-2.0, AGPL-compatible | verified by running | [diff-viewer](diff-viewer.md#d1-pierrediffs) |
| D1.2 | React bindings | `@pierre/diffs/react` with `PatchDiff`, `CodeView` and more | verified by running | [diff-viewer](diff-viewer.md#d1-pierrediffs) |
| D1.3 | Line annotations | `lineAnnotations` + `renderAnnotation` work, also in virtualized view | verified by running | [diff-viewer](diff-viewer.md#d1-pierrediffs) |
| D1.4 | Virtualization | `CodeView` renders about 40-50 rows for a 5,000-line file | verified by running | [diff-viewer](diff-viewer.md#d1-pierrediffs) |
| D1.5 | Shiki | Yes, lazy language and theme chunks, worker pool available | verified by running | [diff-viewer](diff-viewer.md#d1-pierrediffs) |
| D1.6 | React 19 peers | Works with React 19.3.1, no warning | verified by running | [diff-viewer](diff-viewer.md#d1-pierrediffs) |
| D1.7 | Bundle size | Untrimmed `dist` 11.8 MB, 403 files | verified by running | [diff-viewer](diff-viewer.md#d1-pierrediffs) |
| D1.8 | Shiki trimming | Vite aliases cut `dist` to 3.5 MB (-70%). Relies on library internals | verified by running | [diff-viewer](diff-viewer.md#d18-shiki-trimming) |
| D2 | Fallback `@git-diff-view/react` | 0.1.8, MIT, widget API, no virtualization documented | verified from official docs | [diff-viewer](diff-viewer.md#d2-fallback-git-diff-viewreact) |
| L1.1 | Rust crate licenses | 265 crates, all AGPL-compatible, `cargo deny check licenses` passes | verified by running | [licenses](licenses.md#l1-rust-crate-licenses) |
| L1.2 | `ring` / OpenSSL-style licenses | `ring` not in build. `aws-lc-sys` OpenSSL code is Apache-2.0 | verified by running | [licenses](licenses.md#l1-rust-crate-licenses) |
| L1.3 | MPL-2.0 | Not used. Allowed (section 3.3 permits AGPL combination) | verified from official docs | [licenses](licenses.md#why-mpl-20-is-allowed) |
| L1.4 | Advisories, bans, sources | `chrono` fails RUSTSEC-2026-0543. Use `jiff` (passes `cargo deny`; `time` is the fallback). Rest passes | verified by running | [licenses](licenses.md#advisories-bans-sources) |
| L2 | UI package licenses | 16 of 18 MIT, 2 Apache-2.0. All compatible. Full tree checked in CI later | verified by running | [licenses](licenses.md#l2-ui-package-licenses) |
| L3.1 | Rust CI gate | `cargo deny check licenses advisories bans sources` with `deny.toml` | verified by running | [licenses](licenses.md#l3-ci-license-gate) |
| L3.2 | npm CI gate | `pnpm licenses list --prod --json` + `jq` allow-list, pass and fail tested | verified by running | [licenses](licenses.md#npm) |
| N1 | Is `prr` free as a command? | No. danobi/prr is on crates.io, Homebrew core, Debian/Ubuntu. Decision 63: clash accepted | verified by running | [names](names.md#n1-commands-and-results) |
| N1b | npm `prr` | Taken (unrelated). Irrelevant, no npm package | verified by running | [names](names.md) |
| N1c | Arch / AUR `prr` | Free | verified by running | [names](names.md) |
| N2 | Crates `prr-core`, `prr-server`, `prr-cli`, `prr-github`, `prr-bitbucket`, `prr-forge` | All free on crates.io | verified by running | [names](names.md) |
| N3 | Free alternative names | `revu`, `prvw`, `prbulk`, `prsweep`, `prkit`, `batchr`, `prflow`, `prw` free everywhere checked | verified by running | [names](names.md) |

## Counts

| Confidence | Items |
| --- | --- |
| verified by running | 43 |
| verified from official docs | 27 |
| unverified | 5 |
| Total | 75 |

Unverified: A4.2 (Codex read-only through `codex exec`), A6 (Claude limit error shape), B3.1 (BB file-level comment), B4.4b (BB authenticated 429 shape), P4 (build times).

## Owner decisions

| # | Decision |
| --- | --- |
| 63 | Name stays `prr`. Clash with `danobi/prr` accepted |
| 64 | `cargo install` dropped. Install script and downloads, with self-update. No crates.io publishing |
| 65 | AI goes ahead. Runs only when the user starts them, on their own CLI and login |
| 66 | No Bitbucket token expiry warning. prr reports when the token stops working |

Pending: open question 67 (GitHub "Contents: write" for merge: ask only as an optional extra?). Not decided.

## Risk: AI CLI terms (decision 65)

The terms for scripted use on a personal subscription are unclear for both vendors ([ai-cli](ai-cli.md#a5-terms)). Both steer automation to API keys. prr runs the unmodified CLI, on the user's machine, with the user's own login, only when the user starts a run. A vendor could still read bulk use as outside "ordinary, individual usage". The risk is accepted and recorded.

## Still to re-check

| What | When | Condition |
| --- | --- | --- |
| Codex `codex exec` live run: `--json` events, `--output-schema`, `resume`, permission-profile enforcement | After 2026-12-10 21:20, before M5 | Codex usage limit resets 2026-12-10 |
| Codex config-override test: user config with `sandbox_mode` ignores the profile? Does `--ignore-user-config` fix it? | After 2026-12-10, before M5 | Cases (a) to (d) in [ai-cli](ai-cli.md#codex-re-test-after-2026-12-10) |
| Claude usage-limit error shape | M5 | Needs a real limit hit |
| Symlink escape and MCP/hook loading in the context dir, both CLIs | M5 | |
| Bitbucket real-token checks (scopes, 429 shape, comments, drafts, diffstat `pagelen`) | Before M4 | Real token, see re-check list in [bitbucket-api](bitbucket-api.md#re-check-with-a-real-token) (token, test data, 22 calls) |
| Fine-grained GitHub PAT checks | M1 | Real fine-grained PAT, see G3 list in [github-api](github-api.md#g3-fine-grained-pat-gaps-verified-from-official-docs-not-tested-with-a-real-token) (6 items) |
| SSO and PAT-approval org behaviour | M1 | Needs an org with those policies |
| macOS checks: keyring, signing, a real self-update run | M10 | Needs a Mac and a published release |
| Build times (P4), `ts-rs` 64-bit local counters, `@pierre/diffs` on real diffs | M1 | Real dependency set and real diffs |
| The other unverified items above (A6, B3.1) | With their milestone | See the list under Counts |
