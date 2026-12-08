# Plan changes forced by M0

Date 2026-12-08. Each item: where in `docs/plan.md`, current text, proposed wording, source. Not applied to `plan.md` yet (only the "answered" markers are). Spike ids are explained in [README.md](README.md).

| # | Section | Topic | Source |
| --- | --- | --- | --- |
| 1 | 4.7 | Headless invocation table | A1-A4 |
| 2 | 4.4 | GitHub fine-grained scopes | G3 |
| 3 | 4.5 | GitHub limits and diff size | G1, G2, G5 |
| 4 | 4.5 | Bitbucket paging, diff, rate limit | B4, B6, B7 |
| 5 | 4.3 | Bitbucket caps | B3 |
| 6 | 5 | Tech stack rows | R1-R6, G4, B5, P1-P2, D1, L1-L3 |
| 7 | 7 | Risks answered | see item |
| 8 | many | Owner decisions 63-66 applied, 67 pending | Decisions |
| 9 | 4.1, 4.4, 4.5 | Smaller edits | P1, B1, B2 |

## 1. Section 4.7 Headless invocation (plan.md:676-686, 707)

Current: table header "exact flags verified in milestone 0", rows as in plan. Replace the table with the corrected rows below (from [ai-cli.md](ai-cli.md#proposed-corrected-plan-47-headless-invocation-rows)). Header: "**Headless invocation** (flags verified in M0, versions Claude Code 2.1.337, codex-cli 0.174.0)".

| | Claude Code | Codex |
| --- | --- | --- |
| Command | `claude -p` (prompt on stdin) | `codex exec -` (prompt on stdin) |
| Streaming | `--output-format stream-json --verbose` | `--json` |
| Read-only tools | `--tools "Read,Grep,Glob" --allowedTools "Read(./**)" "Grep(./**)" "Glob(./**)" --setting-sources "" --settings <readonly.settings.json>` (settings: `defaultMode dontAsk`, deny Bash/Edit/Write/Web*). Plain `--allowedTools "Read"` allows reads outside cwd. Relative, absolute and `~` paths all blocked (verified by running) | `-c approval_policy=never`, `--ignore-user-config` and a permission profile via `-c default_permissions=...` (`:root` deny, `:minimal` + `:workspace_roots` read). Do not pass `--sandbox` with the profile. **Not yet verified by `codex exec`** (only `codex sandbox`); re-test after 2026-12-10 |
| Working dir | spawn with `cwd = workdir` | `-C workdir --skip-git-repo-check` (not yet verified by `codex exec`) |
| Structured output | `--json-schema '<json>'`, read `structured_output` on `result` | `--output-schema <file>` (+ `-o`) (not yet verified by `codex exec`) |
| Chat resume | `--resume <session_id>` | `codex exec resume <thread_id> -c ...` (no `-C`/`--sandbox`: repeat the profile with `-c`) (not yet verified by `codex exec`) |
| Limits | `--max-turns` (undocumented in `--help`, cap not proven), `--max-budget-usd`, our timeout | our timeout |
| Usage | `result`: `usage`, `total_cost_usd` (conversation total on resume) | `turn.completed.usage` (docs, not observed) |
| Limit detect | `rate_limit_event`, `system/api_retry`, error text | `error` / `turn.failed` message text `usage limit` |

Add below the table: "Never use `claude --bare` (API key only). Review runs use `--setting-sources ""` so the user's `~/.claude` settings and CLAUDE.md stay out. Codex cells: not yet verified by `codex exec`, see README."

Context-dir sentence (plan.md:707):
- Current: "Engine can Read / Grep only inside this dir."
- Proposed: "Engine can Read / Grep only inside this dir **only with the read-only flags in the table above**. With the first-planned flags both CLIs could read files outside the dir (A4). For Codex this holds only once verified by `codex exec`."

Findings to add to 4.7 (from ai-cli.md A4, README A4.1 / A4.2):

| Finding | Plan wording | Status |
| --- | --- | --- |
| Codex profile paths are per machine | The committed profile is a template with placeholders (`{{CODEX_PACKAGES_DIR}}`, `{{CONTEXT_DIR}}`). prr resolves them at run time: canonical absolute context dir, codex install dir from the executable. Never a literal home path | Codex: via `codex sandbox` only |
| Codex ignores the profile if `sandbox_mode` is set (user config, project config or `--sandbox`) | Pass `--ignore-user-config`. Do not trust the context dir (no project config) | Docs only. Re-test (cases a to d) after 2026-12-10 |
| Claude absolute and `~` paths | Blocked by the same flags (6 denials, no decoy content) | Verified by running |
| Symlinks in the context dir, MCP servers and hooks | Not tested (M5). Suggest `--strict-mcp-config` | Unverified |

Source: A1, A2, A3, A4.1, A4.2.

## 2. Section 4.4 GitHub scopes (plan.md:592)

- Current: "Fine-grained: Pull requests R/W, Contents R, Metadata R, Checks R, Commit statuses R."
- Proposed: "Fine-grained: Pull requests R/W, Contents R, Metadata R, Checks R, Commit statuses R. **Merge needs Contents W: pending open question 67 (suggested: optional extra "for merging", merge disabled without it).** **One token covers one owner (user or one org): several orgs need one token each, or a classic PAT.** Unconfirmed on fine-grained tokens: GraphQL search, GraphQL-only actions, check runs (re-check, see README)."

Source: G3.1, G3.2.

## 3. Section 4.5 GitHub (plan.md:616-626)

| Where | Current | Proposed | Source |
| --- | --- | --- | --- |
| Inbox query | "GraphQL `search` per section" | Add: "GraphQL search only (REST search is a separate 30/min bucket). Search returns at most 1,000 results: warn when `issueCount > 1000` and narrow with `updated:>T`." | G2.1, G2.2 |
| Budget | "Read `X-RateLimit-*` and GraphQL `rateLimit { cost remaining }`" | Add: "Measured: inbox (3 sections x 50) = 5 pts, PR detail = 1 pt. Planned polling = about 480 of 5,000 pts/h. `remaining` varies between responses: use the lowest seen. Include `rateLimit` in every query." | G1.1, G1.2 |
| Diff size (plan.md:626) | "large diffs are fetched per file and virtualized; if the forge truncates, show 'diff truncated, open on forge' per file" | "Never use the whole-PR `.diff` (HTTP 406 above 300 files): use the files list and per-file patches. The files list stops at 3,000 files: show 'N of M files shown' from `changedFiles`. A file's `patch` is missing at >= 3,000 changed lines or about 100-150 KB: treat `patch == null && changes > 0 && !binary` as truncated and fall back to fetching both blobs (raw media type) and diffing locally, or link to the forge." | G5.1-G5.3 |
| Secondary limits (plan.md:625) | "max 80 content writes per minute" | Confirmed. Add: mutation = 5 secondary pts; on 403/429 wait `retry-after`, else until reset, else >= 60 s, then backoff. | G1.3 |

## 4. Section 4.5 Bitbucket (plan.md:616-620, 626)

| Where | Current | Proposed | Source |
| --- | --- | --- | --- |
| Inbox query | `GET .../pullrequests?state=OPEN&q=updated_on>"T"&sort=-updated_on&fields=…` | Add `pagelen=50` ("max is 50, not 100; 400 'Invalid pagelen' falls back to 50") and `q=reviewers.account_id="<me>"` for review-requested. Authored by me: one call per workspace `/workspaces/{ws}/pullrequests/{me}`. Cap repos polled per cycle and tell the user (about 33 repos at 1,000 req/h and 120 s polls). | B7, B2.1, B2.2 |
| Diff size | "if the forge truncates, show 'diff truncated'" | "Bitbucket does not truncate: `/diff` is one document and fails with HTTP 555 on timeout. Call diffstat first (paged), then fetch per file with `?path=` when the file is opened. On 555 per file show 'diff too large, open on forge'." | B6 |
| Budget | "1,000 req/h per user ...; count our own calls; back off on 429" | "No remaining or reset header exists, only `X-RateLimit-Limit` and `X-RateLimit-NearLimit` (brake when true). Count own calls (token bucket). On 429 honour `Retry-After` if present, else back off in minutes; do not assume a JSON body (shape seen on anon calls only: plain text, no `Retry-After`; the authenticated 429 shape is unverified, README B4.4b). Personal tokens get no scaled limits." | B4.1-B4.4 |

## 5. Section 4.3 caps and features (plan.md:555-557, 586)

| Cap / feature | Bitbucket value | Note | Source |
| --- | --- | --- | --- |
| `reopen` | false | No endpoint (Won't Fix). Hide the action | B3.3 |
| update branch | false | No endpoint. Add `updateBranch` to `caps` (not in the list today) | B3.4 |
| outdated flag | none from API | `Thread.outdated`: compute locally (compare the comment's commit range to head) or hide. Not verified | B3.2 |
| `tasks` | true | Full CRUD | B3.5 |
| resolve thread | true | `POST/DELETE .../resolve`. Confirm response with a token | B3.7 |
| `pendingReview` | false | `pending` field exists, but no public batch submit. Local drafts stay (decision 5) | B3.6 |
| `fileComments` | pending | Unverified: needs a token | B3.1 |
| suggestions | false | Risk 6 stands | B3 |

Line 587: current "Bitbucket typed client generated or hand-written ... (M0 picks which)". Proposed: "Bitbucket client is hand-written (structs with all-`Option` fields, `#[serde(default)]`, `Page<T>`); the swagger is a field reference only. `progenitor` fails on the spec and strict generated types break on real data (null fields)." Source: B5.2.

## 6. Section 5 rows (plan.md:781-803)

| Row | Current | Proposed | Source |
| --- | --- | --- | --- |
| UI embedding | `rust-embed` ... (setup is an M0 spike) | `rust-embed` with `mime-guess`, `#[folder = "ui-dist"]` and `#[allow_missing = true]` (Rust-only CI needs no UI build). `build.rs` with `cargo:rerun-if-changed=ui-dist`, else a new UI build is silently not picked up. Release workflow builds `web/` first and smoke-tests `/`. | P1, P2 |
| DB | `rusqlite` + migrations crate (for example `refinery`) ... `spawn_blocking` or `tokio-rusqlite` | "`rusqlite` 0.43 (bundled) + `rusqlite_migration` 2.9 (version in `user_version`); `tokio-rusqlite` 0.10 for async (one writer, one reader, WAL, `synchronous=NORMAL`). Versions move together (shared `libsqlite3-sys`). Behind a small own `Db` module." (`refinery` stops at rusqlite 0.40) | R1, R2 |
| GitHub client | `reqwest` by hand, or `octocrab` | "Hand-written thin `reqwest` client behind the adapter trait. Needs every response's rate-limit headers, partial GraphQL data and `X-GitHub-SSO`; `octocrab` does not expose them on typed paths." | G4 |
| Bitbucket client | Typed `reqwest`, generated or hand-written | "Hand-written structs on `reqwest`. `progenitor` fails on the spec." | B5 |
| Type sharing | `ts-rs` or `specta` | "`ts-rs` 12 into `web/src/generated/`; CI regenerates into a temp dir and `diff -r` fails on drift. Forge ids are opaque strings on the wire; local counters are `i64` with `#[ts(type = "number")]` only below 2^53." | R5 |
| Keychain | `keyring` ... 3.x needs platform features, else silent mock | "`keyring` 4.x, default `v1` feature (macOS Keychain, Windows, Linux Secret Service via zbus). No silent mock in 4.x: a missing store returns `NoDefaultStore` (`Entry::store_status()` at start-up) and maps to the `0600` file fallback (risk 21); optional step between: `keyring-core` + `linux-keyutils-keyring-store`. Tests use a fake behind a small own trait." | R3 |
| Tests (server) | `wiremock` | "`httpmock` 0.9 (`wiremock` 0.6 verified as fallback). Mock mounting code in one `testkit` module." | R4 |
| Dates (new row) | none | "`jiff` 0.2 (ts-rs feature `jiff-impl`), not `chrono`: RUSTSEC-2026-0543, unmaintained, fails `cargo deny`. `jiff` passes `cargo deny`. Fallback: `time`." | L1.4, R5 |
| Diff viewer | `@pierre/diffs` + Shiki | Add: "Shiki trimmed to a fixed language and theme set with Vite aliases (28 languages, 2 themes: `dist` 11.8 MB to 3.5 MB). Depends on library internals of 1.7.x: re-check on upgrade. Wrap behind own `DiffView` (unlisted languages, shadow DOM styling via CSS variables). Annotations render for every item, not windowed: render lazily (untested for thousands)." | D1.3, D1.8 |
| CI | clippy, test, UI build, Linux and macOS | Add: "`cargo deny check licenses advisories bans sources` with the committed `deny.toml` (licenses, bans, sources blocking; advisories also weekly) and `pnpm licenses list --prod --json` + `jq` allow-list (case-insensitive)." | L3.1, L3.2 |
| Packaging (self-update part) | "self-update from GitHub releases" | "`self_update` 1.3 (GitHub backend, `checksums` and `signatures` features). Assets `prr-<version>-<target-triple>.tar.gz` + `SHA256SUMS`. No `cargo install`, no crates.io publishing (decision 64). Name `prr` stays (decision 63)." | R6 |
| License paragraph (plan.md:805) | "**M0 checks every crate license** (crate picks are unverified)" | "Checked in M0: 265 crates, all AGPL-compatible. `aws-lc-sys` carries OpenSSL-lineage code that is Apache-2.0, not the old advertising license." | L1.1, L1.2 |
| Section 4.1 (plan.md:515) | "build and embed setup is new here (M0 spike)" | "Proven in M0: see row UI embedding." | P1 |

## 7. Section 7 risks (plan.md:836-875)

| # | Current marker | New status and handling (short) | Source |
| --- | --- | --- | --- |
| 1 | Basic-auth format, scopes unverified | Answered from docs: email + API token, Bearer also documented, 5 scopes match 4.4. One real-token run left (M4) | B1 |
| 2 | `q=` reviewers unverified | Answered: `q=reviewers.account_id` works (anon). Per-repo fan-out confirmed. No client-side filter needed. Add repo cap | B2 |
| 5 | file comments, outdated, reopen, update branch unverified | Reopen false, update branch false, outdated none from API. Left: path-only inline comment, outdated signal (token) | B3 |
| 8 | GitHub search limits, point cost unverified | Measured: inbox 5 pts, detail 1 pt, 1,000-result cap, GraphQL search separate from REST bucket | G1, G2 |
| 9 | Fine-grained PAT gaps unverified | Still open: docs only. Contents W for merge. Six items to test with a real fine-grained PAT | G3 |
| 11 | Read-only enforcement not strict | Confirmed real: both CLIs read outside the dir with planned flags. Fixed by Claude settings (verified by running, incl. absolute and `~` paths) and a Codex permission profile (via `codex sandbox` only, not yet verified by `codex exec`; needs `--ignore-user-config`). Re-test after 2026-12-10 | A4.1, A4.2 |
| 12 | Usage limits, terms | Decision 65: go ahead, AI runs only when the user starts them, on their own CLI and login. Terms risk recorded in plan and README. Codex limit error observed, Claude shape unverified | A5, A6 |
| 17 | `@pierre/diffs` React bindings unverified | Verified in a browser: bindings, annotations, virtualization. Bundle trimmed with Vite aliases. Left: young library, internals, real-world diffs | D1 |
| 19 | Huge diffs, limits unverified | GitHub: 300-file `.diff` limit, 3,000-file list cap, per-file patch gone at 3,000 lines or 100-150 KB. Bitbucket: 555 on timeout, no size number | G5, B6 |
| 24 | Rust crate licenses unverified | Checked: 265 crates all compatible. CI gate `cargo deny` + `pnpm licenses`. Use `jiff` not `chrono` | L1-L3 |
| 26 | Two toolchains, setup unproven | Proven in packaging spike. Left: release built without web build ships no UI; smoke test in release workflow | P1, P2 |
| 30 | ts-rs or specta unverified | `ts-rs` 12 chosen. Drift check works. Forge ids are opaque strings on the wire | R5 |
| 31 | Rust client libraries, cost support unverified | Decided: hand-written `reqwest` clients for both forges. `progenitor` fails | G4, B5 |
| 33 | Replacement crates missing | Picked: `rusqlite_migration`, `keyring` 4.x, `httpmock` (all maintained) | R1, R3, R4 |
| 36 | Self-update crate not chosen | `self_update` 1.3.4. Real update on a real release still to run (M10) | R6 |
| 38 | `cargo install` may not work | Closed by decision 64: `cargo install` dropped (it worked only with conditions: UI in cli crate, all crates published) | P3 |
| 1, 21 | Bitbucket token expiry, keyring fallback | Decision 66: no expiry warning, report when the token stops working. Risk 21: `keyring` 4.x has no silent mock, `NoDefaultStore` maps to the `0600` file fallback | B1.2, R3 |

## 8. Owner decisions applied (63-66) and pending (67)

| Decision | Applied to |
| --- | --- |
| 63 Name stays `prr`, clash accepted | Decisions 9 and 47 text stays. One-line note on the clash where install and name are described |
| 64 `cargo install` dropped | Section 4.1, 4.2 Install bullet, Packaging row, M10 row, risk 38. Install script, downloads, self-update only. No crates.io publishing |
| 65 AI goes ahead, user-started runs only | Risk 12, README "Risk: AI CLI terms" |
| 66 No Bitbucket expiry warning | Section 4.4 (remove "show expiry, warn 14 days before"), 4.6 `account.token expiry` column, risks 1 and 21. Report when the token stops working |

| Pending | Affects |
| --- | --- |
| Open question 67 (GitHub "Contents: write" for merge) | Section 4.4 GitHub scopes, merge from M3. Write "pending open question 67", never as fact |

## 9. Smaller edits (no owner question)

| Where | Current | Proposed | Source |
| --- | --- | --- | --- |
| 4.1 (after plan.md:515) | no UI build text | Add one paragraph: UI built by Vite into `crates/cli/ui-dist` (gitignored), embedded with `rust-embed`, `build.rs` rerun, `allow_missing`, release workflow builds `web/` first. Also repo-layout row for `web/`: "Builds into `crates/cli/ui-dist`" | P1, P2 |
| 4.4 Bitbucket (plan.md:593) | "Tokens expire: show expiry, warn 14 days before" | Replace: "Max token life 1 year. The API cannot tell the expiry date: no warning, prr reports when the token stops working (decision 66). `Authorization: Bearer <token>` is documented without email (not tried). Create tokens with both read and write scopes: whether read alone may comment is unclear." | B1.1, B1.3 |
| 4.5 Bitbucket inbox (plan.md:616) | per-repo fan-out | Add: draft PRs may be missing from the default list: use `q=state="OPEN" AND (draft=true OR draft=false)` (re-check with a token). Pass `fields=values.reviewers.account_id` if the UI shows reviewers | B2.2 |
| 4.7 Claude resume | "`--resume <session_id>`" | `total_cost_usd` is the whole-conversation total: subtract the previous value for per-turn cost | A1 |
