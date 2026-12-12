# M10 Hardening: spec

Sources: plan 4.1, 4.2, 4.9, 4.10, 5 (Packaging, Theme checks, CI), 6 (M10 row, "Still to verify"), 7 (risks 11, 19, 23, 26, 27, 28, 32, 36, 37); decisions 6, 19, 20, 21, 23, 25, 39, 42, 47, 51, 53, 57, 63, 64, 65, 82, 127, 132; `docs/designs/THEMING.md`, `docs/designs/theming/`, `docs/designs/states.html`, `docs/designs/banners.html`; vpr reference at `/home/ian/visualize-prs` (`install.sh`, `.github/workflows/release.yml`, `src/update.rs`).

Rules for every worker: create and change files only with Read/Edit/Write tools, never through the shell (no sed, awk, heredocs, redirects, scripts). Command output over ~50 lines goes to a file in the scratchpad given in your brief, then search it. Run only the tests you touch. Do not edit `docs/plan.md` or `docs/decisions.md`. Visual changes: before and after images, light and dark.

The open choices were answered as decisions 196-206 (Ian, 2026-12-13); they are the source of truth for this spec.

## 1. Goal
A release-ready prr: the code audited against every row of plan 4.9 with fixes and regression tests; large inputs tested; all shared error states present; all 11 themes checked on every shipped screen, in CI; `prr theme check` in the binary; a tagged GitHub release per target with install script and `prr update`; README, LICENSE, CONTRIBUTING, SECURITY and third-party notices.

## 2. What exists (2026-12-13)
- **CI** `.github/workflows/ci.yml`: fmt, clippy, `cargo test`, type drift (Linux + macOS); `cargo deny` (also weekly); web build + Vitest + npm license allow-list; release-build smoke test of `/`; Playwright e2e (no `@shots`); `scripts/check-hooks-app.sh` (hook coverage on connect, inbox, review files, audit, metrics, settings appearance). No release workflow. No contrast, states, clipping or layout check in CI.
- **CLI** (`crates/cli/src/main.rs`): `prr`, `--no-open`, `--version`, `stop`, `auth add github|bitbucket`, `doctor`. Missing from plan 4.2: `open <pr-url>`, `update`, `theme check`.
- **Packaging**: workspace version `0.0.1`, release profile thin LTO + strip. `self_update` 1.3 proven only in `spikes/self-update` (placeholder repo, no signing key). vpr ships 5 targets (musl Linux x64/arm64, macOS x64/arm64, Windows), `install.sh` with SHA256 check to `~/.local/bin`, own update code with an automatic 6-hourly check.
- **Release files**: none (no LICENSE, CONTRIBUTING, SECURITY, CHANGELOG, NOTICE). `Cargo.toml` says `AGPL-3.0-only`. README is 26 lines, build-from-source only. Nothing generates third-party license notices.
- **Security**: `crates/server/src/security.rs` (Host/Origin guard, cookie, CSP, headers), tests `crates/server/tests/security.rs`, `web/e2e/security.spec.ts`. Markdown: `react-markdown` with `skipHtml`, no `rehype-sanitize` (`web/src/pages/review/Markdown.tsx`). Secret masking `crates/server/src/ai/secrets.rs`. Git runner `crates/server/src/checkout/git.rs` (`core.hooksPath=/dev/null`, LFS smudge off).
- **Theming**: `docs/designs/themes/tools/check-theme.mjs` (contrast, states, layout, clipping) runs on mockups only; `check-hooks.mjs` runs on mockups or the app (`--url`). App-side theme specs cover raycast, linear, aqua only (`web/e2e/themes.spec.ts`); `compare.spec.ts` is manual (`COMPARE=1`). No Rust CSS or contrast code. THEMING.md and `theming/*.md` describe the mockups, not the shipped app; `base.css` differs between `docs/designs/themes/` and `web/` by 2 lines. M9 known gap: Metrics screen contrast/clipping checked on the mockup only.
- **Error states**: banners for token, rate limit, offline, AI missing, AI limit, SSO, checkout, stale drafts exist (`web/src/shell/Banners.tsx`). Partial: stale-data marker (inbox only), sync error (text only).
- **Large inputs**: GitHub 3,000-file cap with "N of M shown" (`crates/github/src/review.rs`), Bitbucket 555 notice, virtualized inbox, search cap 1,000. No test with thousands of rows or a 3,000-file PR.

## 3. Scope
1. Security audit of every row of plan 4.9, findings fixed, a regression test per fix (WP1, WP2).
2. External contributor badge (plan 4.9 row "Fork PRs"; not built) (WP2).
3. Large-repo and large-diff tests and the fixes they force (WP3).
4. Error states: every item of plan 3.14 present on every screen where it applies (WP4).
5. `prr theme check <file>`: contrast, states, hook coverage in Rust (decisions 51, 57) (WP5).
6. App theme matrix: 11 themes x light/dark x every shipped screen, contrast + clipping + layout + hooks, in CI; failures fixed (WP6, WP7).
7. Theming guide current for the shipped app (WP8).
8. Release workflow, install script, `prr update`, `prr open <pr-url>` (plan 4.2) (WP9).
9. macOS signing check and a real self-update run (risk 36, 37; plan 6 "Still to verify") (WP10).
10. Release files and docs: LICENSE (AGPL-3.0 text), CONTRIBUTING, SECURITY, README for users, third-party notices in each release asset (WP11).
11. Milestone notes for plan 6 (WP12).

## 4. Work packages

### WP1 Security audit: server, AI, checkout (Rust)
Files: `crates/server/src/security.rs`, `crates/server/src/ai/*`, `crates/server/src/checkout/*`, `crates/ai/src/*`, `crates/core/src/{secrets,paths,db}.rs`, `crates/*/src/client.rs`, tests in `crates/server/tests/security.rs` (+ new files as needed).
Method: go row by row through plan 4.9; for each row write the verdict (holds / fixed / accepted risk with decision number) in a table appended to this spec as section 8. Read the code; do not trust this list. Pre-scan leads to verify first:
- Row 1: AI child env cleared (`crates/ai/src/process.rs`); git child gets the full user env, and git stderr reaches the browser unredacted (`checkout/git.rs`): clear env to an allow-list (PATH, HOME, LANG, `GIT_*` set by us) and pass stderr through the existing redaction. Check every error string sent to the browser and every `tracing` call for tokens (Authorization headers, `x-token-auth`, URLs with credentials).
- Row 2: Host/Origin checks on every route incl. SSE and static assets (add tests for both); 403 responses currently skip the hardening headers; CSP lacks `base-uri 'none'` and `form-action 'self'`; drop the `avatars.githubusercontent.com` allowance if unused (if avatars are used, keep and note it). Token compare constant time (exists, test it). Port bind `127.0.0.1` only (test).
- Row 3: prompts fence and label all PR text as untrusted (title, body, comments, file names, commit messages); Codex profile sets no network and read-only (decision 132 accepts that `codex exec` is not live-tested, not that the config may be missing); output only through serde-validated types.
- Row 4: no call path from engine output to any forge write (grep the call graph from `ai` results to `write`/`submit`/`bulk`); write routes require the session cookie and a JSON body (no GET writes).
- Row 6: git runs with `core.hooksPath=/dev/null`, plus `core.fsmonitor=false`, `protocol.allow` limited to the forge transport, no `filter.*`/`diff.external`/`core.sshCommand` from repo config; symlinks as plain files (M8). Never run build or test commands.
- Row 7: decision 127 says secrets are masked before the context goes to the AI. In checkout mode the engine reads the prr-owned worktree unmasked (`server/src/ai/jobs.rs` ~2021). Fix: apply the same masking to the changed files in the prr-owned worktree (never in the user's own checkout) and keep the warning. Widen the patterns: Atlassian `ATATT`, Google `AIza`, Stripe `sk_live_`, OpenAI/Anthropic `sk-`, JWT, generic `password=`/`secret=` assignments with long values. Unit tests per pattern, with negatives.
- Row 9: config dir `0700`, DB, WAL/SHM, lock file, secrets fallback file `0600` (test with umask 022); worktree cache dirs `0700`. DB holds no tokens (test: grep the DB file after auth add with the fake store).
- Row 10: list every outbound host; redirects must not carry the Authorization header to another host (reqwest default strips on cross-host; test it with httpmock); no fetch of URLs taken from PR content on the server side.
Acceptance: section 8 table complete; every fix has a failing-before test; `cargo test --workspace`, `cargo clippy --workspace --all-targets -D warnings` pass.

### WP2 Security audit: web
Files: `web/src/pages/review/Markdown.tsx`, any `dangerouslySetInnerHTML` or `innerHTML` use, `web/src/theme/*` (user theme loading), inbox row and review header components, `web/e2e/security.spec.ts`, Vitest files, `.github/workflows/ci.yml` (web job only).
- Row 5: keep `skipHtml` (safe without `rehype-raw`) or add `rehype-sanitize`; either way add Vitest cases: `<script>`, `<img onerror>`, `javascript:`/`data:`/`vbscript:` links, autolinks, HTML in titles, file names and branch names, diff lines with HTML. User theme CSS: served as `text/css` from the theme route only, cannot load remote URLs past the CSP; test a theme with `@import url(https://...)` and `url(javascript:...)`.
- Row 8: external contributor chip (decision 203: next to the author on the inbox row and in the review header, style of the existing reason chips): GitHub `authorAssociation` in (`FIRST_TIME_CONTRIBUTOR`, `FIRST_TIMER`, `CONTRIBUTOR`, `NONE`) or `isCrossRepository`; Bitbucket source repo != destination repo. Field on the unified PR model (ts-rs), `data-prr` hook, both forges, fixture tests, images light/dark.
- CI: add `pnpm -C web audit --prod` (fail on high) to the web job.
Acceptance: Vitest and `web/e2e/security.spec.ts` pass; hook check passes; badge images delivered.

### WP3 Large-repo and large-diff tests
Files: `crates/testkit` (generated fixtures, not committed blobs), `crates/github`, `crates/bitbucket`, `crates/server/tests/`, `web/e2e/large.spec.ts` (new).
Cases: inbox with 5,000 PRs across 200 repos (sync completes within the rate budget, inbox route < 1 s on the fake, UI scrolls virtualized: DOM rows < 200); GitHub PR with 3,001 files (cap notice), a file whose patch is missing (> 3,000 lines), `.diff` over 300 files (falls back to per-file); Bitbucket 555 on the diff and on diffstat paging; one 20,000-line file in the diff viewer (opens, scrolls, annotations lazy); 500 review threads; checkout mode on a repo with 100,000 files (sparse checkout only touches changed paths; size threshold degrades to API-only); AI context build for 3,000 files (decision 113: no limit; check it finishes and memory stays bounded, record the time).
Fix what breaks; record measured numbers in section 9 of this spec.
Acceptance: new tests pass in CI time limits (each Rust test < 30 s, e2e < 2 min).

### WP4 Error states
Files: `web/src/shell/Banners.tsx`, review/metrics/bulk/audit pages, `crates/server/src/sync.rs` (status fields), e2e `web/e2e/states.spec.ts` (new).
- Stale-data marker on every panel with a refresh interval (review panels, checks, metrics, clusters), not only the inbox (plan 3.14).
- Sync error: banner with forge, reason and Retry, not text only; "forge down" (5xx, timeouts) distinct from offline.
- CLI error states: port in use, lock held by a dead PID, keychain missing (`0600` fallback warning), DB from a newer prr version (refuse with a clear message, no downgrade migration), embed missing in the binary (clear error instead of blank page).
- Every state uses existing tokens and `data-prr` hooks; layout as `docs/designs/states.html`/`banners.html`.
Acceptance: one e2e per state on the fake forge; Rust tests for the CLI cases; images light/dark.

### WP5 `prr theme check <file>` (Rust, decisions 51, 57)
Files: new module `crates/cli/src/theme_check/` (or a small `prr-theme` crate if it is cleaner), `crates/cli/src/main.rs`, test fixtures under `crates/cli/tests/fixtures/themes/`.
- Port the static parts of `docs/designs/themes/tools/check-theme.mjs`: resolve the theme's tokens over `base.css` for light and dark; contrast WCAG AA on every text/surface pair the JS tool checks; states (hover, focus, selected, disabled defined and visible against their surface); hook coverage (selectors only target known `data-prr` hooks; list unknown hooks; the known-hook list is generated at build time from the app, not hand-kept). Same pass/fail results as the JS tool on all 11 built-in themes and `docs/designs/themes/user/twitch.css` (test asserts this).
- CSS parsing crate must pass `cargo deny` (MPL-2.0 is allowed only if `deny.toml` already allows it; else write a small token parser).
- Output: one line per failure, exit 1 on any hard-rule failure (contrast, layout tokens misuse), warnings for advice (decision 39).
- Layout compare and clipping stay a repo tool (decision 57).
Acceptance: `cargo test -p prr-cli`, parity test with the JS tool, `prr theme check web/public/themes/*.css` passes in CI (`rust` job).

### WP6 App theme matrix in CI
Files: `docs/designs/themes/tools/check-theme.mjs` (add `--url` mode for contrast, states, clipping), `scripts/check-themes-app.sh` (new, like `check-hooks-app.sh`), `web/e2e/themes.spec.ts`, `.github/workflows/ci.yml` (new `themes` job).
- Screens: every route in `web/src/router.tsx` plus overlays and dialogs (palette, shortcuts, submit review, merge, bulk confirm, AI confirm, AI jobs panel, chat, settings tabs, states/banners), seeded on the fake forges (reuse e2e seeding).
- Matrix: 11 themes x light/dark x every screen: contrast, clipping (0 and 12 px for `--app-inset`/`--pane-gap` themes), layout compare against Raycast (no moves), hook coverage. Decision 202: measure the full matrix in CI terms; under about 3 minutes it runs on every PR, else in full on PRs touching theme/UI files (`web/**`, `docs/designs/themes/**`) and nightly. Record the measured time in section 9.
- Asset check (decision 205): theme files reference no vendor logos, fonts or images (no `url(...)` to images or font files, no `@font-face` with vendor fonts); a failing fixture proves the check.
- Output a failure list per theme/screen to the job summary and as an artifact.
Acceptance: job runs green on `main` after WP7; a deliberately broken theme fixture makes it fail (test of the test).

### WP7 Theme fixes
Files: `web/public/themes/*.css`, `docs/designs/themes/*.css` (keep both copies equal; fix the 2-line `base.css` drift), `web/src/theme/base.css`.
Fix every hard-rule failure from WP6 (contrast, clipping, layout). Advice-level findings (decision 39) are logged in `docs/designs/themes/findings/<theme>.md`, not forced. Split by theme group across coders if the list is long (no shared files except `base.css`; `base.css` changes go through one coder).
Acceptance: WP6 job green; before/after images per changed theme, light and dark.

### WP8 Theming guide current
Files: `docs/designs/THEMING.md`, `docs/designs/theming/{hooks,tokens,tools,tips}.md`, `docs/designs/themes/findings/MIGRATION.md`.
- Describe the shipped app: user themes in `~/.config/prr/themes/`, `prr theme check`, the repo tools and the CI job, the two layout tokens.
- Hook list regenerated from the app (all hooks added M2-M9: review, AI, bulk, clusters, people, tags, tasks, metrics, audit, states); a CI step fails when the doc list and the app differ (extend `scripts/check-hooks-app.sh`).
- A test run: one agent builds a new theme from the guide only and passes `prr theme check`; gaps go back into the guide (plan 4.10).
Acceptance: guide-vs-app hook diff is empty in CI.

### WP9a Release workflow and install script (decisions 197, 199, 200, 201)
Files: `.github/workflows/release.yml` (new, modelled on vpr), `install.sh` (repo root), `scripts/release/` (targets list, packaging, notices), `Cargo.toml` (version `0.1.0`), `.github/workflows/ci.yml` (shellcheck step only).
- Release: tag `vX.Y.Z` -> build web first, build each target (`x86_64`/`aarch64-unknown-linux-musl`, glibc fallback only if `keyring` fails on musl, `x86_64`/`aarch64-apple-darwin`), smoke-test `/` and `prr --version` on each native runner, package `prr-<version>-<target>.tar.gz` (binary, LICENSE, THIRD-PARTY-NOTICES, README), write `SHA256SUMS`, create the GitHub release (full release, not pre-release). No signing (197, 198). Fail if the embed is empty.
- `install.sh` (200): run from the repo (`curl -fsSL https://raw.githubusercontent.com/ianwijma/pr-reviewer/main/install.sh | bash`); detect OS/arch, download the latest release over https only (`--proto '=https'`), verify SHA256, install to `~/.local/bin` (flag/env to override, and a version flag), add one PATH line when needed, clear message for unsupported targets (Windows: use WSL). Shellcheck in CI.
- No real tag or release is made in this milestone run.
Acceptance: workflow passes `actionlint` if available (else reviewed by hand); `install.sh` tested against a local fake release (file server with a tarball and SHA256SUMS), including a bad checksum.

### WP9b `prr update`, update check, `prr open` (decisions 196, 197, 198)
Files: `crates/cli/src/update.rs` (new), `crates/cli/src/main.rs`, `crates/cli/Cargo.toml` (`self_update` with `checksums` only, or own code like vpr's `src/update.rs` if `self_update` cannot verify `SHA256SUMS`), `crates/server` (update routes, restart), `crates/core/src/settings.rs`, web: update notice in `web/src/shell/Banners.tsx` (or beside it), Settings > Data switch.
- Check (196): at start, in the background, `GET api.github.com/repos/ianwijma/pr-reviewer/releases/latest` (full releases only), no token, no user data; failure is silent (logged). Setting `update_check` on by default; off switch in Settings > Data. Skipped version stored in settings.
- UI notice: "prr X.Y.Z is available" with Install / Skip this version / Later (Later = ask again next start). After Install: "Restart now" / "Later". Restart keeps the open tab working (new process takes the same port and session). `data-prr` hooks, tokens only, all 11 themes.
- Install (197, 198): download the asset for the running target, verify against `SHA256SUMS`, back up the DB first (SQLite backup / `VACUUM INTO` to `prr-backup-<old version>.db`, `0600`, keep the last 3), replace the binary atomically; refuse when the binary dir is not writable and say how to update instead.
- `prr update [--check]` does the same from the terminal.
- `prr open <pr-url>` (plan 4.2): parse GitHub and Bitbucket PR URLs, start or reuse the server, open the review route, clear error for unknown URLs.
Acceptance: unit tests (URL parsing, asset name per target, version compare, skip/later logic, checksum mismatch refused, DB backup made before replace, unwritable dir); server route tests with a fake releases server (`PRR_RELEASES_API_URL` test override); Vitest for the notice; before/after screenshots Raycast light and dark.

### WP10 Real update run (risk 36, 37)
Needs two real releases, so it cannot run in this milestone run (no tags). Steps written into `docs/spikes/packaging.md` "M10 release runs" for the first real releases: install `v0.1.0`, store a token in the keychain, update to the next release on Linux and macOS, record whether macOS asks for keychain access again (risk 37; no signing per 198). Status in plan 6 "Still to verify" stays open.

### WP11 Release files and docs (decisions 199, 200, 204, 205)
Files: `LICENSE` (full AGPL-3.0 text, unmodified), `CONTRIBUTING.md` (two toolchains, build order web then Rust, tests and checks to run, theme rules: hooks stable, all 11 themes updated with any structure change, spec conventions), `SECURITY.md` (GitHub private vulnerability reporting, no email (204); supported versions: latest release; threat model summary from plan 4.9), `README.md` (what prr is, Install section with `install.sh` (200), update and the update check with its off switch (196), first run, `prr` commands, AI CLI terms risk (65), no telemetry and where network goes (21, plan 4.9), name clash with `danobi/prr` (63), logo trademark note (risk 25), unsigned macOS binary note (198), theming pointer, build from source, Windows through WSL (206)), `THIRD-PARTY-NOTICES` generated by the release workflow (Rust: `cargo about` or equivalent that passes `cargo deny`; npm: from `pnpm licenses list --prod --json`). No CHANGELOG (199).
Acceptance: links resolve; README commands match the CLI.

### WP12 Milestone notes (lead)
Block for plan 6 "M10 Hardening" in the same style as M9 (built, differs from plan, follow-ups), plan 6 "Still to verify" rows closed or moved, decisions 196+ written by the lead.

## 5. Order
All work packages share one worktree, so packages that touch the same files run one after the other.
1. Wave 1 (parallel, disjoint files): WP1 (server security, AI, checkout), WP2 (web security + chip), WP5 (`prr theme check`), WP9a (release workflow, install script).
2. Wave 2: WP3 (large inputs), WP4 (error states), WP6 (theme matrix + CI job).
3. Wave 3: WP7 (theme fixes), WP9b (update, `prr open`), WP11 (release files).
4. Wave 4: WP8 (guide), then one full-suite run, reviewer pass, WP12 notes.

## 6. Out of scope
- Trademark review of the look-alike themes (decisions 53, 205); only the asset check in WP6.
- Code signing and notarization (198). Signatures (197). CHANGELOG (199).
- Windows native build: own milestone after M10 (206); WSL until then. `cargo install` and crates.io (decision 64). npm package (plan 4.2).
- Real tags, releases and the real update run (WP10): not in this run.
- Live forge-token checks: Ian runs them after all milestones (decisions 86, 107). Live `codex exec` test (decision 132).
- Metrics Export (decision 195) and other M7/M9 follow-ups.
- New features beyond plan 4.2 and 4.9.

## 7. Done when
Section 3 items done except the real update run (WP10); section 8 table complete with no open "fix" rows; full suite, lints and build green locally; new CI jobs written (themes, shellcheck, release); install script and `prr update` tested against fakes; release files present; notes in `docs/specs/m10-notes.md`.

## 8. Security audit results (filled by WP1/WP2)
| 4.9 row | Verdict | Evidence / fix | Test |
| --- | --- | --- | --- |
| 1 Token theft | Fixed (git env, git stderr). Rest holds | Git child had the full user env and returned stderr unredacted. Now `env_clear` plus allow-list (`PATH HOME USER LOGNAME LANG LANGUAGE LC_ALL LC_CTYPE TMPDIR XDG_CONFIG_HOME SSH_AUTH_SOCK`) and our `GIT_*`; `GIT_CONFIG_NOSYSTEM=1`; stderr line and `args` pass `git::redact` (URL credentials `user:tok@` become `***@`, then the secret masker). AI child env already cleared (`ai/process.rs`, allow-list, no forge tokens). Forge clients: token only in the Authorization header, `Secret` Debug redacted, transport errors dropped to `Offline` (no URL or header in messages). All 67 `tracing` calls read: none logs a header, URL or token. Held back: `SSH_AUTH_SOCK` is passed so an ssh remote can use the user's agent (socket path, not a secret) | `checkout/git.rs`: `redact_*`, `child_env_*`, `child_does_not_see_the_parent_env`, `git_errors_do_not_carry_url_credentials`; existing `tests/api.rs` log/body token scan; `ai/tests/contract.rs` child env |
| 2 CSRF / DNS rebinding | Fixed (403 headers, CSP). Rest holds | 403 answers skipped `harden()`: now every 403 carries nosniff and no-referrer. CSP gained `base-uri 'none'` and `form-action 'self'`. `avatars.githubusercontent.com` kept: avatars are shown (inbox row, review header, tasks, conversation). Host and Origin are checked first on every route (API, SSE `/api/events`, `/`, assets, user themes). Bind is `127.0.0.1` only. Token compare is constant time. Write routes all sit under `/api` and need the cookie | `tests/security.rs`: `host_and_origin_are_checked_on_every_kind_of_route`, `cross_site_writes_with_the_cookie_are_refused`, `forbidden_answers_carry_the_hardening_headers`, `token_compare_rejects_near_misses`, `server_listens_on_loopback_only`, `html_has_csp_and_hardening_headers`; `security.rs` unit `ct_eq_*`, `csp_closes_*` |
| 3 Prompt injection | Holds. Codex: accepted risk, decision 132 | All five prompt templates carry the "Untrusted data" section, the fence word, "no commands, no network". Builders fence title, author, branches, description, labels, selection and finding text, and strip the fence word from them. Comments, commit messages, file names and code reach the engine as files in the context dir, not in the prompt body: the template names them untrusted. Output only through serde structs and `validate`. Claude: read-only tools, no Web*. Codex: profile `:read-only`, `approval_policy=never`, `:root` deny, `--ignore-user-config`, no `--sandbox`; no network key (network off comes from `:read-only`, seen only with `codex sandbox`, not `codex exec`: decision 132) | `ai/schema.rs`: `every_prompt_marks_pr_content_untrusted`, `all_pr_text_fields_are_fenced_and_defanged`; `ai/codex.rs`: `profile_is_read_only_with_no_network_or_write_access` |
| 4 AI posting | Holds | Engine modules (`server/src/ai/*`, `crates/ai`) call only `get_pr`, `list_files`, `get_file`, `file_patch` on the adapter; `prr-ai` has no forge or HTTP dependency. AI routes: findings accept/dismiss and `review-draft/ai` write local drafts only. All forge writes come from `write.rs`, `submit.rs`, `bulk.rs` routes (POST/PUT/DELETE, cookie, JSON body; Json extractor gives 415 otherwise). No GET handler writes | `tests/ai_no_writes.rs` (source rule, dependency rule, route names); `tests/security.rs::writes_need_the_cookie_and_a_json_body_and_never_come_from_get` |
| 5 XSS from PR markdown | Holds | `Markdown.tsx` is `react-markdown` with `skipHtml` and no `rehype-raw`: raw HTML is dropped, links use the library protocol allow-list and open with `noopener noreferrer`, images are shown as links (no pixel loads). The only `srcDoc` is the Appearance theme preview: `sandbox=""` (no scripts), the theme href is a validated file name (`[A-Za-z0-9._ -]+.css`). Titles, branch names, file names and diff lines are React text or library-escaped, never parsed as HTML. User theme CSS: served only from `/themes/user/{file}` as `text/css` with nosniff, traversal and non-css names are 404; the page CSP (`style-src 'self'`, `img-src 'self' data:` + avatar host, `font-src 'self' data:`, `connect-src 'self'`) refuses remote `@import`, `url()`, fonts and cursors, and `url(javascript:)` never runs. No change needed; tests added | `web/src/pages/review/Markdown.test.tsx` (script, img onerror, iframe/object/style/svg/form, `javascript:` `data:` `vbscript:` `file:` links incl. entity and reference tricks, autolinks, code spans); `web/e2e/security.spec.ts`: user theme with `@import url(https://...)`, `url(javascript:...)` (CSP refuses, no foreign request, `text/css`, traversal 404), HTML in title, branch, file name and diff line |

| 6 Untrusted code | Fixed (transport, ssh command, `filter.*` drivers) | Added per call: `protocol.allow=never`, `https` and `ssh` always (`file` only when a test sets `allow_local_remotes`), `core.sshCommand=ssh` (repo config cannot pick the ssh program). Already there: `core.hooksPath=/dev/null`, `core.fsmonitor=false`, `submodule.recurse=false`, `gc.auto=0`, LFS smudge off, symlinks written as plain files (M8). prr runs only `fetch`, `worktree add/remove`, `read-tree`, `rev-parse`, `cat-file`, `config --get-regexp`, `remote -v` and similar reads: never a build, test or script. Fixed: a `filter.<name>` driver in the user's own git config would run when the PR's `.gitattributes` names it; now every git call (except `config`) first lists the drivers of that repo (`git config --name-only --get-regexp '^filter\.'`, all scopes) and passes `-c filter.<name>.smudge= -c filter.<name>.clean= -c filter.<name>.process= -c filter.<name>.required=false` (an empty command is a no-op in git) | `checkout/git.rs`: `only_forge_transports_are_allowed`; `checkout/tests.rs`: `hooks_of_the_user_clone_never_run` (hooks, `core.fsmonitor`, `core.sshCommand` in the clone's config), `filter_drivers_of_the_user_config_never_run` (smudge, clean, process writing a marker; fails without the fix) |
| 7 Secrets in diffs | Fixed | Checkout mode read the worktree unmasked. `wiring::mask_changed_files` masks the changed files of the prr-owned worktree (regular UTF-8 files inside it only, no symlinks, no path outside; a file that cannot be rewritten is removed) in `place` and `reacquire`, logs "N secret(s) masked in the checkout"; the PR warning of decision 127 is unchanged. Patterns added: Atlassian `ATATT`, Google `AIza`, Stripe `sk_live_`/`rk_live_`, OpenAI/Anthropic `sk-` (20+ chars with a digit), JWT, `password`/`passwd`/`secret` assignments (12+ chars with a digit, no `$`/`%`/`*` placeholder, no env read) | `ai/secrets.rs`: `masks_m10_patterns`, `m10_patterns_leave_ordinary_text_alone` (16 negatives), `m10_patterns_show_up_in_added_diff_lines`; `checkout/wiring.rs`: `changed_files_are_masked_in_place_and_others_are_left`; `tests/ai_jobs.rs`: `checkout_run_masks_secrets_in_the_changed_worktree_files` |
| 8 Fork PRs | Fixed (badge was not built; decision 203) | PR model field `externalContributor` (ts-rs, always sent, default false for old cache rows). GitHub: `authorAssociation` in FIRST_TIME_CONTRIBUTOR, FIRST_TIMER, CONTRIBUTOR, NONE, or `isCrossRepository`; both fields added to the inbox and detail queries. Bitbucket: source repo full name known and different from the destination repo (case-insensitive; missing source repo, e.g. deleted fork, is not flagged). A bot is never external (decision 207; GitHub server-side in `is_external`, plus the UI guard in `authorChips`). UI (decisions 203, 207, 208): author chips are icons in the Author cell of the inbox row (`inbox.list.row.author.external|bot|ai`, name in a hover tooltip and in `aria-label`, no tab stop; the 128px column; the full author name shows in a hover tooltip, `inbox.list.row.author.name.tooltip`) and icon plus text next to the author in the review header (`review.header.author.external|bot|ai`), `chip outline` like the reason chips, `chip ai` for the AI chip. Fork code already runs only as the prr-owned worktree with the row 6 limits. Images: `shots/chip/` (before and after, raycast light and dark, discord dark, win95) | `crates/github/src/mapping.rs`: `external_contributor_from_association_or_fork`; `crates/github/tests/contract.rs` (fixtures #1-#5, #12); `crates/bitbucket/src/mapping.rs`: `fork_pr_is_external_same_repo_is_not`, `mapped_summary_carries_the_external_flag`; `crates/bitbucket/tests/contract.rs` (api#2 fork fixture); Vitest `InboxPage.test.tsx`, `ReviewPage.test.tsx`; `web/e2e/security.spec.ts` chip on the fake forge |
| 9 Local data | Fixed (worktree cache dirs). Rest holds | Worktree cache root and repo dirs were `create_dir_all` (umask): now `paths::ensure_dir` (0700). Config dir 0700, DB, WAL, SHM, tokens fallback file 0600 (verified under umask 022). Lock file 0600 (`cli/src/lock.rs`; the config dir is created before by `paths.ensure()`). AI run dirs 0700/0600 (existing). DB holds no token: byte scan of DB, WAL, SHM after `POST /api/accounts/github` | `tests/local_data.rs`; `checkout/tests.rs::cache_dirs_are_0700_under_a_permissive_umask`; `core/db.rs` existing 0600 test |
| 10 Data leaving | Holds (update check added by decision 196, WP9b) | Outbound: forge APIs (`api.github.com` or the configured GHE base, `api.bitbucket.org`), `git` to the user's own remotes (https/ssh only), the user's AI CLI (its own network), the browser loading GitHub and Atlassian avatars (CSP, decision 209), and from WP9b `api.github.com/.../releases/latest` (decision 196). No telemetry. GitHub follows redirects with reqwest defaults, which drop `Authorization` on a changed origin; Bitbucket follows by hand and adds auth only to its own host. Paging links are followed only when `is_own_url`. The server holds no HTTP client (reqwest is a dev dependency), so it cannot fetch URLs from PR content. Bitbucket avatars load from Atlassian's avatar host, added to the CSP `img-src` by decision 209 | `crates/github/tests/security.rs`, `crates/bitbucket/tests/security.rs` (cross-host redirect, httpmock); existing `own_url_*` unit tests |

## 9. Large-input measurements (filled by WP3)

Fixtures are generated in `crates/testkit/src/large.rs` (no committed blobs). Times: laptop, debug build unless noted, fake forges on loopback. Print them with `cargo test ... -- --nocapture` (lines start with `LARGE`).

| Case | Test | Measured | Result |
|---|---|---|---|
| Inbox 5,000 PRs, 200 repos | `crates/server/tests/large.rs::inbox_of_5000_prs_over_200_repos_syncs_and_lists_fast` | sync 1.1 s (release 0.64 s), 7 GraphQL requests (16 repo chunks of at most 256 chars page together, 50 PRs per page), cache read 54 ms, `/api/inbox` 0.85 s debug / 0.32 s release (5.8 MB body) | Holds. Budget in the test: under 1 s release, under 2 s debug (an unoptimised serializer is about 3x slower; the spec's 1 s is met in release) |
| Inbox in the browser | `web/e2e/large.spec.ts` | first row and full count 2.1 s, DOM rows under 200, scroll to the end 68 ms | Holds (virtualized) |
| GitHub PR 3,001 files | `large.rs::pr_with_3001_files_lists_the_first_3000_and_says_so`, e2e | files route 0.33 s (30 REST pages), UI "3,000 of 3,001 files shown", screen ready 1.4 s | Holds. Note: the file tree is not virtualized, 3,000 rows are in the DOM (no jank measured; candidate for a later change) |
| File without patch (diff too large) | `large.rs::file_without_patch_*`, e2e | n/a | Holds: `truncated` set, other files keep their patch, notice shown |
| 350 files (past the 300 compare cap) | `large.rs::pr_with_350_files_*` | n/a | Holds. The adapter reads files from REST `/pulls/N/files` pages, never from `.diff`, so there is no `.diff` fallback to test; the 300 cap only applies to compare and has its own notice (`PR1_CAPPED_SHA`) |
| Bitbucket 555 and diffstat paging | existing: `crates/bitbucket/tests/contract.rs` (520 files over two pages at `pagelen=500`, `file_patch_returns_hunks_and_maps_555`), `crates/server/tests/bitbucket_review.rs` ("555 cached") | n/a | Holds, no new test needed |
| One 20,000-line file (1.2 MB patch) | `large.rs::one_20000_line_file_*`, e2e | files route 70 ms, first lines 0.44 s, under 200 line elements, scroll to the end 40 ms | Holds |
| 500 review threads | `large.rs::detail_with_500_review_threads`, e2e | detail route 62 ms, first thread in the UI 0.7 s, all 500 thread elements in the DOM (annotations are not lazy) | Holds |
| Checkout, 100,000 files | `crates/server/src/checkout/tests.rs::sparse_checkout_of_a_100000_file_repo_*` | fixture (generate, commit, push) 6.5 s, sparse acquire 0.13 s, 251 files written (the one changed dir plus root files). 5,000 file variant: 0.06 s, 101 files | Holds. Runs with the normal tests (7 s), no env gate needed. Disk-too-small degrading to API-only has its own test (`not enough disk space`) |
| AI context, 3,000 files (decision 113) | `crates/server/src/ai/context.rs::a_3000_file_pr_builds_the_whole_context` | 2.4 s (debug), 6,001 forge calls, every file written, RSS grew 6 MiB beside 24 MiB of fake file text | Holds, no limit added |
| e2e `large.spec.ts` total | | 8 s (5 tests) | Under the 2 min limit |

Found and fixed while writing these: the first draft of the 3,001 file fixture used `generated/` paths, which the noise rules hide (all 3,000 files became "hidden as noise"); fixture paths moved to `modules/`. Nothing in product code needed a fix.

### Theme matrix time (WP6, decision 202)

Command: `bash scripts/check-themes-app.sh` (built debug binary, fake GitHub with clusters, fake claude; one node process, one Chromium, no parallelism, like a CI runner step). Matrix: 11 themes x light/dark x 31 screens and overlays (connect, inbox x4, review x5, submit, merge, AI confirm x2, chat, palette x2, shortcuts, 9 settings tabs, bulk x2, jobs, metrics, audit), each with contrast, clipping (0 and 12 px for the two themes that set `--app-inset` or `--pane-gap`, arc and raycast), layout against Raycast and hook coverage. Forced hover/focus states are not in the matrix (the mockup tool still has `--states`).

| Where | Time |
|---|---|
| Matrix only, this machine (16 cores, 5 busy with other agents) | 641 s (10.7 min); 42 s for most themes, 65 to 113 s for arc and raycast (clipping measured twice) and the first themes (aqua, chatgpt, browser warm-up) |
| Plus asset check | under 1 s |
| Estimate on a GitHub runner | 17 to 22 min matrix (2 to 4 vCPU, Chromium about 1.5 to 2 times slower than here) plus 6 to 9 min for web build, cargo build and Chromium install: about 25 to 30 min per run |

Over the 3 minute line of decision 202, so the CI `themes` job runs the full matrix only on PRs (and pushes to main) that touch `web/**` or `docs/designs/themes/**`, and nightly at 03:00 UTC. Other PRs run the job's first step (a few seconds) and skip the rest. The deliberately broken fixture (`docs/designs/themes/tools/fixtures/broken.css`) is checked first by `check-themes-app.sh --self-test` and must fail the asset check, contrast, clipping and layout. The first run found 1,508 failures (theme, mode, screen, check, element rows); about half are the same app-level problems in all 11 themes (for example `settings.content` has `overflow: hidden` and cuts the Repos and Keyboard tabs), the rest are theme contrast. The list is in the WP6 hand-off.
