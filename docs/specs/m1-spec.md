# M1 spec: Skeleton + GitHub inbox

Status: decided (decisions 67-85), ready to build. Date: 2026-12-08.
Sources (binding): `docs/plan.md` section 6 row M1 and the sections it relies on (2.1, 2.2, 2.7, 2.8, 2.8a, 3.0-3.2, 3.8, 3.9, 3.13, 3.14, 4.1-4.6, 4.9, 4.10, 5), `docs/decisions.md`, `docs/spikes/` (M0 answers).
Every coder brief names this file and `docs/decisions.md`. Rule for every agent: create and change files only with the Read/Edit/Write tools; never via shell redirection, `sed`, heredocs or scripts.

## 1. Goal

One `prr` binary. Running it opens the UI in the browser. The user connects GitHub, picks repos, and sees one unified inbox, newest activity first, with sections, filters, light/dark, keyboard core, command palette, shortcut overview, and the theme system (Raycast default, picker, user themes folder).

## 2. Acceptance criteria (from the plan M1 row)

| # | Criterion | Source |
| --- | --- | --- |
| A1 | Cargo workspace with several crates plus `web/` (Vite, pnpm, React 19, TS) | M1 row, decision 48, 4.1 |
| A2 | `web/` builds into `crates/cli/ui-dist`, embedded with `rust-embed` (`allow_missing = true`, `mime-guess`), `build.rs` with `rerun-if-changed=ui-dist` | 4.1, 5, spikes/packaging |
| A3 | CI on Linux and macOS: clippy (`-D warnings`), `cargo test`, UI build and tests, type drift check, `cargo deny check licenses advisories bans sources`, `pnpm licenses` allow-list | M1 row, decision 49, 5 |
| A4 | TS types generated from Rust with `ts-rs` 12 into `web/src/generated/`; CI regenerates to a temp dir and `diff -r` fails on drift. Forge ids are strings on the wire | 5, spikes/rust-stack R5 |
| A5 | `prr` starts the server on `127.0.0.1`, random free port, opens the browser; if already running, opens the running one. `prr --no-open` prints the URL. Lock file holds port and PID | 4.2 |
| A6 | Security: session token once in the URL, then `HttpOnly SameSite=Strict` cookie; `Host` and `Origin` checked on every request; no CORS; tokens never reach the browser after entry, logs or errors | 4.9 |
| A7 | Connect GitHub with fine-grained or classic PAT: Test shows login, scopes found, missing scopes. Token stored in OS keychain (`keyring` 4.x), `0600` file fallback with a warning on `NoDefaultStore` | 2.1, 3.1, 4.4, risk 21 |
| A8 | Pick repos to watch from the repos the token can see, suggested repos on top | 2.1, 3.1 step 2 |
| A9 | Unified inbox: review requested, my own PRs, all open PRs in watched repos (decision 16), newest activity first (decision 54) | 2.2, 3.2 |
| A10 | All six sections working with counts: Review requested, Changes since my review, Mine, Watched, Done, Snoozed (decision 71); repo list with counts; filters repo, author, bot, size, CI, draft, age; sorts newest activity (default), oldest, size, repo (decision 72); search `/` | 2.2, 3.2 |
| A10b | Done (`e`): hidden until the head sha changes. Snooze (`s`, picker): until a time or until the PR updates. Both reversible, stored locally in `pr_local` | 2.2, decision 71 |
| A11 | Rows show forge logo (real GitHub logo, decision 25), repo, `#id`, title, author + bot badge, size, CI, review state, my state, age, comments count. Later-milestone fields (risk, AI state, cluster) shown as empty/disabled per rule 85 | 3.2 |
| A11b | Rule 85 (decisions 70, 75, 77): later UI is built now when cheap. Buttons render disabled with no function (bulk actions, Start AI review, Approve, Merge, risk/AI/tag/forge filters, group-by cluster/risk, add-account); larger pieces get an empty box (connect step 3, nav pages Bulk, AI jobs, Metrics, Audit log, settings tabs AI, Review, Disclosure, Data). `Enter` / `o` do nothing (decision 73). No preview pane (decision 74) | decisions 70-77, 85 |
| A12 | Sync: GraphQL search only, 60 s poll, `rateLimit` in every query, lowest `remaining` used, polling pauses below 15%, warn when `issueCount > 1000`. Sync status and budget dot in the top bar. `g r` refreshes | 4.5, spikes/github-api |
| A13 | States and banners: first sync skeleton, empty section, rate-limited, token invalid, offline, stale marker, SSO required | 3.2 states, 3.14 |
| A14 | Light / dark / system, remembered per theme (decision 78); `Shift+T` cycles the current theme's mode | 2.8, 3.0 |
| A14b | CLI: `prr`, `--no-open`, `stop`, `--version`, `auth add github`, `doctor` (decision 76). `doctor` checks token, scopes, keychain, DB, config dir, and (with `PRR_LIVE_GITHUB_TOKEN`) the fine-grained token checks | decision 76, 83 |
| A15 | Keyboard core: global keys of 3.0 and the inbox keys that have M1 meaning (section 6.4) | 2.7, 3.0, 3.2 |
| A16 | Command palette (`Mod+K`) and shortcut overview (`?`) are two separate overlays (decision 26). Palette covers actions, PRs, repos, sections, settings pages, themes (theme step) | 3.8, 3.9 |
| A17 | Theme system: structure layer, base skin, tokens, `data-prr` hooks on every element, one CSS file per theme, Raycast default on first start (decision 38), picker in Settings > Appearance and in the palette | 2.8a, 4.10, THEMING.md |
| A18 | User themes: each `.css` in `~/.config/prr/themes/` (also on macOS, decision 81) becomes a theme named by its file name only (decisions 35, 43, 80). All 11 built-ins in the picker (decision 79) | 2.8a, 4.10 |
| A18b | `check-hooks` has a `--url` option and runs against the real app in CI (decision 82) | decision 82 |
| A19 | Top nav identical on every screen (decision 58) | 3 design rules |
| A20 | M0 items due in M1 are run and written down: fine-grained PAT checks (6 items, G3; live run needs Ian's token, decision 83, read only from env `PRR_LIVE_GITHUB_TOKEN`), SSO behaviour where possible, build times (P4), `ts-rs` 64-bit counters. `@pierre/diffs` on real diffs moved to M2 (decision 84) | plan 6 "Still to verify" |

## 3. Out of scope for M1

Function of: review screen, diff viewer (M2); any write to GitHub (M3); Bitbucket (M4); AI (M5); risk, next-reviewable queue (M6); bulk, selection, clusters (M7); checkout mode (M8); metrics, audit log (M9); packaging, install script, self-update, `prr theme check` (M10). Several accounts, local tags, dyslexia options. Their UI may still appear disabled or as an empty box (rule 85, A11b).

## 4. Module layout

Crates per decision 68:

| Path | Crate | Holds |
| --- | --- | --- |
| `Cargo.toml` | workspace | members, shared `[workspace.dependencies]`, release profile with thin LTO (risk 32) |
| `rust-toolchain.toml` | - | pinned stable toolchain |
| `deny.toml` | - | from `spikes/licenses/deny.toml` |
| `crates/core` | `prr-core` | unified model types (ts-rs), `paths` (config dir), `db` (rusqlite 0.43 bundled, `rusqlite_migration` 2.9, `tokio-rusqlite` 0.10, WAL, `synchronous=NORMAL`, one writer one reader), `settings`, `secrets` (trait + keyring impl + `0600` file impl + fake) |
| `crates/forge` | `prr-forge` | `ForgeAdapter` trait, `Caps`, `ForgeError`, `RateBudget` |
| `crates/github` | `prr-github` | thin `reqwest` client (configurable base URL), GraphQL query files, header parsing (`X-RateLimit-*`, `X-OAuth-Scopes`, `X-GitHub-SSO`, `X-Accepted-GitHub-Permissions`), `GitHubAdapter` |
| `crates/server` | `prr-server` | axum app, security middleware, routes, SSE, sync scheduler, theme endpoints, static handler over an `AssetSource` trait |
| `crates/cli` | `prr-cli`, bin `prr` | clap commands, lock file, browser open, `rust-embed` of `ui-dist`, `build.rs` |
| `crates/testkit` | `prr-testkit` (dev only) | `httpmock` 0.9 mounting code, recorded GitHub fixtures |
| `web/` | - | Vite + React 19 + TS, pnpm. TanStack Router, Query, Virtual; Radix; `cmdk`; `tinykeys`; Tailwind CSS for layout, spacing and utilities; the mockup CSS stays for styling and theming (decision 69) |
| `web/src/generated/` | - | ts-rs output, committed |
| `web/src/theme/` | - | structure CSS, `base.css`, built-in theme CSS files, switch logic |
| `scripts/check-types.sh` | - | regenerate types into a temp dir, `diff -r` |
| `.github/workflows/ci.yml` | - | CI |

Runtime files (config dir `~/.config/prr/` on Linux and macOS, decision 81; `XDG_CONFIG_HOME` honoured): `prr.db` (`0600`), `prr.lock` (`0600`: port, pid, session token), `tokens` (`0600`, fallback only), `themes/*.css`.

Dev and test only env vars (documented, not user features): `PRR_CONFIG_DIR`, `PRR_GITHUB_API_URL`, `PRR_SECRETS=file|memory`.

## 5. Server design

### 5.1 Process and security
- `prr`: read lock file; if the PID lives and `GET /api/health` answers, open `http://127.0.0.1:<port>/?t=<token>` and exit. Else start: bind `127.0.0.1:0`, new random token (32 bytes, base64url), write lock, open browser (unless `--no-open`, then print URL). Remove lock on clean exit and on SIGINT/SIGTERM.
- `GET /?t=<token>`: valid token sets cookie `prr_session` (`HttpOnly; SameSite=Strict; Path=/`) and redirects to `/`.
- Middleware on every request: `Host` must be `127.0.0.1:<port>` or `localhost:<port>`; `Origin`, when present, must match; `/api/*` and `/themes/user/*` need the cookie (403 otherwise). No CORS headers.
- `Content-Security-Policy` on HTML: `default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https://avatars.githubusercontent.com; font-src 'self' data:; connect-src 'self'; frame-ancestors 'none'`. This also stops user theme CSS from loading remote files (no data leaves the machine, decision 21).
- `prr stop`: `POST /api/shutdown` with the token from the lock file; fall back to SIGTERM on the PID.
- Errors: redact tokens; `anyhow` in CLI, typed errors in libraries.

### 5.2 DB (migration V1)
`account` (id, forge, host, login, user_id, token_kind, keychain_ref, created_at), `watched_repo` (id, account_id, owner, repo, enabled, sync_cursor, last_activity), `pr_cache` (pr_key, account_id, head_sha, summary_json, sections_json, fetched_at), `pr_local` (pr_key, done_until_sha, snoozed_until, snooze_until_update_at, last_reviewed_head_sha, last_opened_at), `setting` (key, value).
Done: row hidden from other sections and shown in Done while `head_sha == done_until_sha`; a new head clears it. Snoozed: shown only in Snoozed while `now < snoozed_until`, or (until-update kind) while `updatedAt <= snooze_until_update_at`. Snooze picker presets: 1 hour, tomorrow 9:00 local, next Monday 9:00, until the PR updates. Later tables come in later milestones.

### 5.3 GitHub client and sync
- Viewer: `GET /user` gives login, id and `X-OAuth-Scopes` (classic). Fine-grained tokens list no scopes: show "fine-grained" and check access by probe (GraphQL `viewer`, one search).
- Required scopes shown on connect: per plan 4.4 (fine-grained: Pull requests R/W, Contents R, Metadata R, Checks R, Commit statuses R; classic: `repo`), plus Contents W listed as an optional extra "for merging" (decision 67; not counted as missing).
- Repo list: `GET /user/repos?per_page=100&sort=pushed` paged, grouped by owner. Suggested: repos of the viewer's PRs and review requests from the last 30 days (one GraphQL search).
- Inbox: one GraphQL request per cycle with aliased searches (fragment from `spikes/github-api/inbox.graphql`, plus `url`, `totalCommentsCount`, `latestReviews { author { login } state commit { oid } submittedAt }`, `reviewRequests`):
  - `is:pr is:open review-requested:@me`
  - `is:pr is:open author:@me`
  - `is:pr is:open reviewed-by:@me` (feeds "Changes since my review": my latest review commit != `headRefOid`)
  - `is:pr is:open repo:a repo:b ...` for watched repos, chunked so each query stays under 256 characters.
  Page each search until done or 1,000; flag `truncated` when `issueCount > 1000`.
- Budget: parse `X-RateLimit-*` and `rateLimit { cost remaining limit resetAt }`; keep the lowest `remaining` per reset window. Dot: green > 50%, amber 15-50%, red < 15% (thresholds of colour are a spec choice; the 15% pause is the plan's).
- Errors: 401 gives `TokenInvalid`; 403/429 secondary: wait `retry-after`, else until reset, else 60 s, then back off with jitter; 5xx retry with jitter; `X-GitHub-SSO: required` gives `SsoRequired { url }`; `partial-results` gives a warning listing org ids; network error gives `Offline`.
- Scheduler: inbox poll every 60 s, interval grows as budget falls, paused below 15%; `POST /api/sync` runs now. Results go to `pr_cache` and out via SSE.
- Mapping to `PrSummary` (plan 4.3 fields) plus `url`, `repo` (`owner/name`), `sections[]`, `commentsCount`, `myState` (`new` / `reviewed` / `changedSinceReview`; all wire enums are camelCase), `ciState` from `statusCheckRollup.state` (`null` = none), `isBot` = author `__typename == "Bot"` or login ends `[bot]`.

### 5.4 HTTP API (JSON; all types from ts-rs)
| Method | Path | Does |
| --- | --- | --- |
| GET | `/api/health` | liveness (no cookie needed, no data) |
| GET | `/api/state` | accounts (no tokens), watched repo count, settings, secret-store kind (keychain / file fallback warning) |
| POST | `/api/accounts/github/test` | body `{token}`: login, token kind, scopes found, missing, warnings. Nothing stored |
| POST | `/api/accounts/github` | body `{token}`: test, then store in secrets and `account` |
| DELETE | `/api/accounts/:id` | remove account and its secret |
| GET | `/api/github/repos` | visible repos, grouped, `suggested` flag |
| GET | `/api/watched-repos` | the watched set: `[{owner, name, enabled}]` (empty without account) |
| PUT | `/api/watched-repos` | replace the watched set |
| GET | `/api/inbox` | all cached PRs with sections, counts per section and repo, `syncedAt`, budget, truncation flags |
| POST | `/api/sync` | refresh now |
| GET | `/api/events` | SSE: `sync` (started / done / error), `inbox` (changed), `budget`, `banner` (token-invalid, rate-limited, offline, sso-required, cleared) |
| PUT | `/api/prs/:key/local` | body `{done: bool}` or `{snooze: {until?: time, untilUpdate?: bool} \| null}` |
| GET / PUT | `/api/settings` | `theme`, `modes` (map theme id to light/dark/system, decision 78), inbox sort |
| GET | `/api/themes` | built-ins (id, name) plus user themes (id `user:<file>`, name = file name without `.css`, decision 80), themes folder path |
| GET | `/themes/user/:file` | serves a user theme; file must match `^[A-Za-z0-9._ -]+\.css$`, no path parts, `text/css` |
| POST | `/api/shutdown` | token-guarded stop |

Static: everything else from `AssetSource`; unknown non-API paths fall back to `index.html` (SPA). ETag from rust-embed sha256. When serving `index.html` the server sets `data-theme` (if mode is not system) and the theme `<link>` href, so the first paint has the right theme (no flash). Settings live server-side because the random port changes the origin, which would wipe `localStorage`.

## 6. UI design

### 6.1 Theme system port
- Copy from `docs/designs/`: structure CSS (`prr.css`, `settings.css` and the page-level structure rules), `themes/base.css`, the 11 built-in theme files (decision 79), `_starter.css` stays a doc asset. Keep the four layers and load order of THEMING.md: structure, base, then exactly one theme `<link id="prr-theme">` last.
- Light/dark: tokens use `light-dark()`; `<html data-theme="light|dark">` only when mode is not system (same as `switch.js`).
- Built-in theme files are separate assets (not in the main bundle), loaded by URL.
- Every element carries the same `data-prr` hook name as in the mockup for that element (`<screen>.<region>.<part>`), plus `data-ui` / `data-surface` where the mockup has them. New elements follow the same scheme and are added to `docs/designs/theming/hooks.md`.
- Layout tokens `--app-inset`, `--pane-gap` honoured by the structure layer.
- Tailwind (decision 69): use it for layout, spacing and utilities in new React markup. Colours, surfaces, borders, radii, shadows, fonts come only from the mockup CSS and tokens, never from Tailwind colour classes. Tailwind preflight must not override the mockup base rules (load order: Tailwind base, structure, base skin, theme). Theming must look exactly as in the mockups.

### 6.2 Screens and mockups
| Screen | Mockup(s) | M1 content |
| --- | --- | --- |
| Shell | all | top nav (decision 58), status bar: sync status, budget dot (click: details popover), "Theme ⇧T" chip; banners area |
| Connect | `connect.html`, `connect-repos.html`, `connect-ai.html` | step 1 GitHub card: token field, link to create a token with scopes listed (Contents W as optional extra "for merging", decision 67), Test, result; Bitbucket card shown disabled (rule 85); step 2 repo picker: search, groups, checkboxes, suggested on top; step 3 AI engines: empty step box, no function (decision 75); Back / Next / Finish |
| Inbox | `inbox.html` | sidebar: six sections + repos with counts; toolbar: filters, sort, search, disabled later filters; virtual list; disabled bulk bar and Start AI review; no preview pane (decision 74); states |
| Palette | `palette.html`, `palette-theme.html` | groups Actions, Pull requests, Repos, Sections, Go to, Themes step, Mode |
| Shortcuts | `shortcuts.html` | Global and Inbox groups only, search box |
| Placeholder pages | - | Bulk, AI jobs, Metrics, Audit log: shell + empty box "Comes in a later version" (rule 85) |
| Settings | `settings.html`, `settings-appearance.html`, `settings-repos.html`, `settings-keyboard.html` | all 8 tabs present; AI, Review, Disclosure, Data are empty boxes (rule 85). Accounts (one GitHub account; "add account" shown without function, decision 77), Repos (watched list, add/remove via the picker), Appearance (theme cards with Light / Dark / System per theme, remembered per theme (decision 78), themes folder path), Keyboard (read-only list from the shortcut registry) |
| Banners, states | `banners.html`, `states.html` | token invalid, rate-limited, offline, SSO required, stale marker; loading, empty, error, focus, scrollbars |

### 6.3 Inbox data rules
- All cached PRs load once; filter, search and counts run client-side (TanStack Virtual for the list).
- Sorts (decision 72): newest activity (`updatedAt` desc, default, decision 54), oldest (`createdAt` asc), size (additions + deletions desc), repo (name asc, then newest). Choice saved in settings.
- Sections (decision 71): Review requested, Changes since my review, Mine, Watched, Done, Snoozed. A done or snoozed PR shows only in Done or Snoozed.
- Filters (decision 72): repo, author, bot, size (S < 50, M < 250, L < 1000, XL lines changed), CI, draft, age (< 1 day, < 1 week, older).

### 6.4 Shortcuts (one registry feeds the overlay, the palette hints and Settings > Keyboard)
Global: `?`, `Mod+K`, `/`, all six `g` chords (later pages are empty boxes), `g r`, `Shift+T`, `Esc`. Inbox: `j` / `k`, `e` (done / undone), `s` (snooze picker), `f`, `1`-`6`. `Enter` / `o` do nothing in M1 (decision 73); later keys (`x`, `Space`, `Shift+I`, `Shift+A`, `Shift+R`, `Shift+M`, `c`, `l`, `p`) are listed in the overlay as "later" and do nothing. Overlays and dialogs push their own scope; keys do not fire while typing in a field (except `Esc`, and `Mod+K`).

## 7. Tasks (ordered, coder-sized)

Dependencies in brackets. Each task ends with `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and (if `web/` touched) `pnpm -C web build && pnpm -C web test` green.

| # | Task | Tests |
| --- | --- | --- |
| T1 | Workspace scaffold: root `Cargo.toml`, `rust-toolchain.toml`, empty crates of section 4, `deny.toml`, `.gitignore` (`crates/cli/ui-dist/`), `prr --version` | clippy, test, `cargo deny check` pass on a clean checkout |
| T2 [T1] | `web/` scaffold (Vite, React 19, TS strict, pnpm, Vitest, Router, Query), `outDir ../crates/cli/ui-dist`; `rust-embed` in cli with `allow_missing`, `build.rs`; `AssetSource` trait in server with SPA fallback and ETag | Rust test with a fake `AssetSource` (index, asset, fallback, 404 for `/api/x`); Rust-only build passes without `ui-dist`; one Vitest smoke test |
| T3 [T1] | core: `paths`, `db` with V1 migration, `settings`, `secrets` (keyring 4.x with `store_status()` check, `0600` file fallback, memory fake) | migration up on a temp DB; settings round trip; file store creates `0600`; `NoDefaultStore` selects the file store and reports the warning |
| T4 [T1] | model types in core and forge with ts-rs export to `web/src/generated/`; `scripts/check-types.sh` | JSON shape tests (id above 2^53 stays a string; `i64` counters typed `number`); drift script fails on a hand edit |
| T5 [T2] | server foundation and CLI: bind, token, cookie exchange, Host/Origin middleware, CSP, lock file, already-running path, `--no-open`, `stop`, `/api/health`, `/api/shutdown`, browser open | integration: start on port 0; request without cookie gets 403; bad `Host` 403; bad `Origin` 403; `/?t=` sets cookie and redirects; second start finds the lock; stop removes the lock |
| T6 [T3,T4] | github crate: client, header parsing, error mapping, viewer + scopes, repo list, inbox searches with chunking and paging; testkit with hand-written fixtures shaped like the M0 spike queries and the sandbox PRs (no real token needed) | contract tests on `httpmock`: viewer classic and fine-grained, repo paging, inbox mapping, chunking under 256 chars, `issueCount > 1000` flag, 401, secondary 403 with `retry-after`, SSO header, lowest `remaining` kept |
| T7 [T6] | `ForgeAdapter` trait and `GitHubAdapter`: section membership, `myState`, `ciState`, `isBot` | unit tests on mapping, including changed-since-review and bot logins |
| T8 [T5,T7] | sync scheduler, `pr_cache`, `pr_local` (done / snooze rules of 5.2), all `/api/*` routes of 5.4 except themes, SSE events, `prr auth add github` (no echo), `prr doctor` (token, scopes, keychain, DB, config dir; live fine-grained checks G3 1-6 only when env `PRR_LIVE_GITHUB_TOKEN` is set, never printing it) | server integration against testkit: connect, watch, inbox ordered by `updatedAt` desc with right sections; done hides until head changes; snooze until time and until update; 401 emits `token-invalid`; budget < 15% pauses polling; `/api/sync` triggers a cycle; token never in any response body or log line; doctor against testkit |
| T9 [T2,T8] | themes: port CSS per 6.1, `/api/themes`, `/themes/user/:file`, theme and mode injection into `index.html`, settings persistence; web switch module | Rust: listing, name from file, traversal and bad names rejected, CSS content type; Vitest: switching sets the `<link>` and `data-theme`, system mode removes the attribute, mode is kept per theme |
| T10 [T9] | app shell: routes, top nav (all six), status bar, banners from SSE, shortcut registry and scope manager (tinykeys, chords), empty-box pages for Bulk, AI jobs, Metrics, Audit log | Vitest: chord `g i` navigates; keys ignored in inputs; `Shift+T` cycles the current theme's mode; every rendered element has `data-prr` (DOM walk test) |
| T11 [T10] | connect flow: step 1 (GitHub, disabled Bitbucket card, Contents W optional), step 2, step 3 empty box; first-run redirect when no account | Vitest with mocked API: Test result shows login and missing scopes; Contents W not counted missing; Finish saves watched repos |
| T12 [T10] | inbox: six sections, sidebar repos, filters, sorts, search, virtual list rows, done / snooze (`e`, `s` picker), disabled later controls, states, inbox keys | Vitest: each sort, each filter, section counts, done and snooze move rows, `Enter` does nothing, `j`/`k` focus, `1`-`6`, empty and skeleton states |
| T13 [T10] | palette (with theme step), shortcut overlay, all 8 settings tabs (Accounts with inert add-account, Repos, Appearance, Keyboard working; the rest empty boxes) | Vitest: palette fuzzy finds PR by `#id` and repo; theme step applies a theme; overlay lists Global + Inbox; Keyboard tab equals the registry |
| T14 [T2-T4] | CI workflow: matrix `ubuntu-latest`, `macos-latest`: fmt check, clippy, test, `check-types.sh`, `pnpm install --frozen-lockfile`, web build, Vitest, `cargo deny`, `pnpm licenses` allow-list (from spikes/licenses), full build + smoke (`/` returns index); Playwright job on Linux (after T15) | workflow green on the M1 PR |
| T15 [T11-T13] | Playwright e2e: start the built binary with `PRR_CONFIG_DIR` temp, `PRR_SECRETS=file`, `PRR_GITHUB_API_URL` at a fake GitHub serving testkit fixtures (a `prr-testkit` bin `fake-github`); flow connect, pick repos, inbox, filter, sort, done, palette theme switch, `?` overlay, `Shift+T` | e2e green locally and in CI |
| T15b [T15] | `check-hooks --url <app url> --screen <name>` in `docs/designs/themes/tools/check-hooks.mjs`; run against the running app (fake GitHub) for connect, inbox, settings; CI job (decision 82) | check passes on the app; fails when a hook is removed |
| T16 [T15b] | verification and docs: section 8 run with the fake GitHub, M0 items of A20 written into `docs/spikes/` (P4 build times, ts-rs counters; fine-grained PAT live run "pending live token", decision 83), README "Build from source and run" | written results; screenshots |

Parallel after T1: T2, T3, T4. After T5 + T7: T8. UI tasks T11-T13 can run in parallel after T10.

## 8. End-to-end verification

1. Clean checkout: `pnpm -C web install && pnpm -C web build && cargo build --release -p prr-cli`. One binary at `target/release/prr`; record its size and build times (P4).
2. Rust-only check: delete `crates/cli/ui-dist`, `cargo clippy` and `cargo test` still pass.
3. `target/release/prr --no-open` prints a URL; open it in Playwright: inbox or connect screen renders, Raycast theme, no console errors, no request to any non-local host except `avatars.githubusercontent.com`.
4. Security probes with `curl`: no cookie 403, wrong `Host` 403, foreign `Origin` 403, no CORS header.
5. Connect against the fake GitHub (`fake-github` from testkit, fixtures shaped like `ianwijma/prr-sandbox`): PRs show, newest activity first, correct sections, CI state; done and snooze work; other sorts work. A live run against real GitHub and the fine-grained checks wait for Ian's token (decision 83, env `PRR_LIVE_GITHUB_TOKEN`).
6. Second `prr` opens the same server; `prr stop` stops it and removes the lock.
7. Themes: switch to each built-in theme and to a dropped-in `<config>/themes/twitch.css` (copy of `docs/designs/themes/user/twitch.css`); restart keeps the choice; `Shift+T` cycles mode; each theme keeps its own mode. `check-hooks --url` passes.
8. Keyboard: every key of 6.4 works; `?` and `Mod+K` open different overlays.
9. Visual: Raycast light and dark screenshots of connect, inbox, palette, palette-theme, shortcuts, settings-appearance, each side by side with the matching mockup screenshot in `docs/designs/screenshots/themes/raycast/`.
10. CI green on Linux and macOS; reviewer agent passes the PR (decision 46).

## 9. Decided

All open questions of the first draft are decided: decisions 67-85 in `docs/decisions.md` (2026-12-08). They are binding and written into this spec. A coder who hits a choice not covered here or there stops and reports `QUESTION:`.
