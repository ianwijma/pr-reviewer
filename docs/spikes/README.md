# M0 spike answers

Index of all M0 spike results for `prr`, 2026-12-08. Details are in the eight files next to this one. Plan edits that follow from them: [plan-changes.md](plan-changes.md).

## Legend

| Label | Meaning |
| --- | --- |
| verified by running | Executed here (CLI, API, build, test). "anon" = against a public repo without a token |
| verified from official docs | Read from official docs, swagger, source or `--help`. Not executed end to end |
| unverified | Not seen yet. Needs a token, a limit reset or a later run |

Mixed items carry the weaker label. The answer says which part is stronger.

## All items

| id | question | answer | confidence | detail |
| --- | --- | --- | --- | --- |
| T1 Test access (decision 45) | Are logins and a test repo ready? | `gh`, `claude`, `codex` logins used. Sandbox repo `ianwijma/prr-sandbox` (private, 4 PRs) created. No Bitbucket token yet | verified by running | [github-api](github-api.md#sandbox-repo-created-by-this-spike) |
| A1 | Claude headless flags | Plan row right. `--max-turns` works but is not in `--help`. Usage and `total_cost_usd` on final `result`. Flags and stream: running; cost note: docs | verified from official docs | [ai-cli](ai-cli.md#a1-claude-headless-flags) |
| A2 | Claude structured output | `--json-schema '<json>'`. Result field `structured_output` | verified by running | [ai-cli](ai-cli.md#a2-claude-structured-output) |
| A3 | Codex headless flags | All flags exist. No `-a`: use `-c approval_policy=never`. `resume` has no `-C`/`--sandbox`. `--help` run; no live `exec` (usage limit) | verified from official docs | [ai-cli](ai-cli.md#a3-codex-headless-flags) |
| A4 | Read-only vs hostile prompt | Planned flags let both CLIs read outside the dir. Fixed by Claude settings file and Codex permission profile. Claude: running. Codex part: `codex sandbox` only, not `codex exec` | verified by running | [ai-cli](ai-cli.md#a4-read-only-enforcement) |
| A5 | Terms for scripted use on a subscription | Unclear for both vendors. Both steer automation to API keys. See Q3 | verified from official docs | [ai-cli](ai-cli.md#a5-terms) |
| A6 | Limit errors, version, login | Codex limit error seen (`error` + `turn.failed`, text only). Version and login checks cost no call. Claude part: limit error shape unverified | unverified | [ai-cli](ai-cli.md#a6-limit-errors-version-login) |
| G1.1 | GraphQL cost of inbox and detail | Inbox (3 searches x 50) = 5 pts. PR detail = 1 pt | verified by running | [github-api](github-api.md#g1-graphql-point-cost) |
| G1.2 | Primary limits | GraphQL 5,000 pts/h, REST core 5,000/h, search 30/min (own bucket). `X-RateLimit-*` headers on both | verified by running | [github-api](github-api.md#g1-graphql-point-cost) |
| G1.3 | Secondary limits | 100 concurrent, 2,000 pts/min GraphQL, 900 pts/min REST, 80 writes/min, mutation = 5 pts, `retry-after` rule | verified from official docs | [github-api](github-api.md#g1-graphql-point-cost) |
| G2.1 | Search result cap | 1,000 results, REST and GraphQL. `issueCount > 1000` signals truncation | verified by running | [github-api](github-api.md#g2-search-limits) |
| G2.2 | Search rate | GraphQL `search` does not use the REST search bucket. It costs normal GraphQL points | verified by running | [github-api](github-api.md#g2-search-limits) |
| G3.1 | Fine-grained PAT coverage | PR actions map to Pull requests R/W. Merge needs Contents W. Check-runs, GraphQL-only actions, merge queue, search: not confirmed | verified from official docs | [github-api](github-api.md#g3-fine-grained-pat-gaps-verified-from-official-docs-not-tested-with-a-real-token) |
| G3.2 | Fine-grained limits | One resource owner per token. No multi-org search. Pending-approval token sees public only | verified from official docs | [github-api](github-api.md#g3-fine-grained-pat-gaps-verified-from-official-docs-not-tested-with-a-real-token) |
| G4 | Rust GitHub client | Thin hand-written `reqwest` client. `octocrab` not needed. No compile proof | verified from official docs | [github-api](github-api.md#g4-rust-client-octocrab-vs-hand-written-reqwest) |
| G5.1 | REST files max | 3,000 files. List silent beyond that. GraphQL `files` also stops at 3,000 | verified by running | [github-api](github-api.md#g5-diff-limits-risk-19) |
| G5.2 | Patch omitted | Per-file `patch` missing at >= 3,000 changed lines or between 100 KB and 150 KB | verified by running | [github-api](github-api.md#g5-diff-limits-risk-19) |
| G5.3 | `.diff` media type | HTTP 406 above 300 files. Works on a 1-file, 30,000-line PR | verified by running | [github-api](github-api.md#g5-diff-limits-risk-19) |
| G6 | Org policy detection | `X-GitHub-SSO` header (`required` / `partial-results`). PAT-approval pending has no documented signal. Not run | verified from official docs | [github-api](github-api.md#g6-org-policy-detection-risk-7-docs-only-not-run) |
| G7 | Viewed state | `markFileAsViewed` / `unmarkFileAsViewed` round trip works. Push after VIEWED gives DISMISSED | verified by running | [github-api](github-api.md#g7-viewed-state-ran-sandbox-pr-1) |
| B1.1 | Basic-auth username | Atlassian email + API token. Bearer without email also documented. Not tried with a token | verified from official docs | [bitbucket-api](bitbucket-api.md#b1-auth) |
| B1.2 | Token expiry | 1-365 days, default 1 year. No documented way to read it afterwards. See Q4 | verified from official docs | [bitbucket-api](bitbucket-api.md#b1-auth) |
| B1.3 | Scopes prr needs | 5 scopes, matches plan 4.4. One docs conflict on comment scope | verified from official docs | [bitbucket-api](bitbucket-api.md#b1-auth) |
| B1.4 | App password end | Creation off 2025-09-09, all stop 2026-06-09. Already past | verified from official docs | [bitbucket-api](bitbucket-api.md#b1-auth) |
| B2.1 | `q=reviewers...` filter | `reviewers.uuid` and `reviewers.account_id` work on the repo PR list. Anon run, no token | verified by running | [bitbucket-api](bitbucket-api.md#b2-reviewer-filter-and-cross-repo-feeds) |
| B2.2 | Cross-repo "I am reviewer" feed | None. Only workspace endpoint for PRs authored by a user. Docs plus anon run | verified from official docs | [bitbucket-api](bitbucket-api.md#b2-reviewer-filter-and-cross-repo-feeds) |
| B3.1 | File-level comment | Schema allows `inline` with only `path`. API create not tried | unverified | [bitbucket-api](bitbucket-api.md#b3-feature-checks-risk-5) |
| B3.2 | Outdated flag | No `outdated` field in swagger or ~130 anon comments | verified by running | [bitbucket-api](bitbucket-api.md#b3-feature-checks-risk-5) |
| B3.3 | Reopen declined PR | No endpoint. Feature request closed "Won't Fix" | verified from official docs | [bitbucket-api](bitbucket-api.md#b3-feature-checks-risk-5) |
| B3.4 | Update branch | No endpoint in swagger | verified from official docs | [bitbucket-api](bitbucket-api.md#b3-feature-checks-risk-5) |
| B3.5 | Tasks API | Full CRUD on `/pullrequests/{id}/tasks`. GET shape seen anon | verified from official docs | [bitbucket-api](bitbucket-api.md#b3-feature-checks-risk-5) |
| B3.6 | Pending comments | `pending` field exists. No public batch-submit endpoint found | verified from official docs | [bitbucket-api](bitbucket-api.md#b3-feature-checks-risk-5) |
| B3.7 | Comment resolve | `POST/DELETE .../comments/{id}/resolve`, `resolution` object | verified from official docs | [bitbucket-api](bitbucket-api.md#b3-feature-checks-risk-5) |
| B4.1 | 1,000 req/h | Personal token = 1,000/h flat. Scaling needs 100+ paid users plus bot/Forge tokens | verified from official docs | [bitbucket-api](bitbucket-api.md#b4-rate-limits) |
| B4.2 | Raw file 5,000/h | Exists for authenticated raw file requests. Mapping to `/src/` unverified | verified from official docs | [bitbucket-api](bitbucket-api.md#b4-rate-limits) |
| B4.3 | Rate-limit headers | `X-RateLimit-Limit`, `-Resource`, `-NearLimit`. No remaining or reset header | verified from official docs | [bitbucket-api](bitbucket-api.md#b4-rate-limits) |
| B4.4 | 429 shape | Text body, no `Retry-After`, no `X-RateLimit-*`. Anon run | verified by running | [bitbucket-api](bitbucket-api.md#b4-rate-limits) |
| B5.1 | Spec format | Swagger 2.0 and OpenAPI 3.0.0 files. 173 paths, 297 operations | verified by running | [bitbucket-api](bitbucket-api.md#b5-typed-rust-client) |
| B5.2 | Generator works? | `progenitor` 0.17.1 fails (missing operationIds, duplicate `Link` types). Use hand-written structs | verified by running | [bitbucket-api](bitbucket-api.md#b5-typed-rust-client) |
| B6 | Diff limits | `/diff` not paged, HTTP 555 on timeout. Diffstat paged. No size number. Diffstat max `pagelen` not found | verified from official docs | [bitbucket-api](bitbucket-api.md#b6-diff-limits) |
| B7 | `fields=` and `pagelen` | `fields` works (about 25x smaller). PR list `pagelen` max is 50. Anon run | verified by running | [bitbucket-api](bitbucket-api.md#b7-fields-and-pagination) |
| R1 | Migrations crate | `rusqlite_migration` 2.9. `refinery` caps rusqlite at 0.40 | verified by running | [rust-stack](rust-stack.md#r1-migrations-crate) |
| R2 | Async pattern for rusqlite | `tokio-rusqlite` 0.10, one writer and one reader, WAL. `spawn_blocking` is equal in speed | verified by running | [rust-stack](rust-stack.md#r2-rusqlite-async-pattern) |
| R3 | Keychain crate | `keyring` 4.x (not 3.x), default `v1`. 4.x has no silent mock: `NoDefaultStore`. Linux: running. macOS part: docs | verified from official docs | [rust-stack](rust-stack.md#r3-keyring) |
| R4 | Mock HTTP server | `httpmock` 0.9. `wiremock` 0.6.5 also passes | verified by running | [rust-stack](rust-stack.md#r4-mock-http-server) |
| R5 | TypeScript types | `ts-rs` 12. `specta` still rc. CI drift check works | verified by running | [rust-stack](rust-stack.md#r5-typescript-type-generation) |
| R6 | Self-update crate | `self_update` 1.3.4 (GitHub, SHA256, zipsign). `axoupdater` needs cargo-dist. Config and asset match: running. Real update not run | verified from official docs | [rust-stack](rust-stack.md#r6-self-update-crate) |
| P1 | `rust-embed` of Vite output | Works. Needs `build.rs` with `rerun-if-changed`, else stale UI | verified by running | [packaging](packaging.md#p1-rust-embed-of-vite-output) |
| P2 | Rust-only CI without `web/dist` | Fails today. `#[allow_missing = true]` fixes it | verified by running | [packaging](packaging.md#p2-rust-only-ci-jobs-without-webdist) |
| P3 | `cargo install` from crates.io | Works with conditions (UI in cli crate, all crates published, free names). Publish not done. See Q2 | verified by running | [packaging](packaging.md#p3-cargo-install-from-cratesio) |
| P4 | Build times | Spike too small to say anything. Re-measure in M1 | verified by running | [packaging](packaging.md#p4-build-times-risk-32) |
| extra (packaging) | Crate name `prr` on crates.io | Taken (`prr` 0.21.0, danobi/prr, also installs `prr`). `prr-cli`, `prr-core`, `prr-server`, `prr-review` free. See Q1 | verified by running | [packaging](packaging.md) |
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
| L1.4 | Advisories, bans, sources | `chrono` fails RUSTSEC-2026-0543. Use `time`. Rest passes | verified by running | [licenses](licenses.md#advisories-bans-sources) |
| L2 | UI package licenses | 16 of 18 MIT, 2 Apache-2.0. All compatible. Full tree checked in CI later | verified by running | [licenses](licenses.md#l2-ui-package-licenses) |
| L3.1 | Rust CI gate | `cargo deny check licenses advisories bans sources` with `deny.toml` | verified by running | [licenses](licenses.md#l3-ci-license-gate) |
| L3.2 | npm CI gate | `pnpm licenses list --prod --json` + `jq` allow-list, pass and fail tested | verified by running | [licenses](licenses.md#npm) |
| N1 | Is `prr` free as a command? | No. danobi/prr is on crates.io, Homebrew core, Debian/Ubuntu. See Q1 | verified by running | [names](names.md#n1-commands-and-results) |
| N1b | npm `prr` | Taken (unrelated). Irrelevant, no npm package | verified by running | [names](names.md) |
| N1c | Arch / AUR `prr` | Free | verified by running | [names](names.md) |
| N2 | Crates `prr-core`, `prr-server`, `prr-cli`, `prr-github`, `prr-bitbucket`, `prr-forge` | All free on crates.io | verified by running | [names](names.md) |
| N3 | Free alternative names | `revu`, `prvw`, `prbulk`, `prsweep`, `prkit`, `batchr`, `prflow`, `prw` free everywhere checked | verified by running | [names](names.md) |

## Counts

| Confidence | Items |
| --- | --- |
| verified by running | 45 |
| verified from official docs | 26 |
| unverified | 2 |
| Total | 73 |

Unverified: A6 (Claude limit error shape), B3.1 (BB file-level comment).

## Open owner questions

| # | Question | Options |
| --- | --- | --- |
| Q1 | `prr` is taken: `danobi/prr` on crates.io, Homebrew, Debian (same domain). What now? ([names](names.md#options-owner-choice-decision-47--9)) | **A** rename (`prsweep`, `prbulk`, `prw`...; recommended). **B** keep the `prr` command, use other crate names. **C** keep `prr`, drop crates.io |
| Q2 | Offer `cargo install`? ([packaging](packaging.md#question)) | **A** drop it (recommended). **B** publish 4+ crates. **C** collapse to one crate |
| Q3 | AI CLI terms for scripted use on personal subscriptions are unclear for both vendors ([ai-cli](ai-cli.md#a5-terms)) | Recommended: proceed with user-started runs only, record the risk, re-check terms before release. Other options in the detail file: optional API-key mode later, ask vendor support |
| Q4 | Bitbucket token expiry cannot be read via the API ([bitbucket-api](bitbucket-api.md#b1-auth)) | **A** ask the expiry date at `prr auth add` (recommended). **B** warn after a 401. **C** no expiry display |

## Still to re-check

| What | When | Condition |
| --- | --- | --- |
| Codex `codex exec` live run: `--json` events, `--output-schema`, permission-profile enforcement, `resume` | M5 (after 2026-12-10 21:20) | Codex usage limit resets 2026-12-10 |
| Claude usage-limit error shape | M5 | Needs a real limit hit |
| Symlink escape and MCP/hook loading in the context dir, both CLIs | M5 | |
| All Bitbucket items | M4 | Real token, see re-check list in [bitbucket-api](bitbucket-api.md#re-check-with-a-real-token) (token, test data, 22 calls) |
| Fine-grained GitHub PAT checks | M1 | Real fine-grained PAT, see G3 list in [github-api](github-api.md#g3-fine-grained-pat-gaps-verified-from-official-docs-not-tested-with-a-real-token) (6 items) |
| SSO and PAT-approval org behaviour | M1 | Needs an org with those policies |
| macOS keyring and a real self-update run | M10 | Needs a Mac and a published release |
| Build times, `cargo install` size, `ts-rs` 64-bit ids, `@pierre/diffs` on real diffs | M1 | Real dependency set and real diffs |
