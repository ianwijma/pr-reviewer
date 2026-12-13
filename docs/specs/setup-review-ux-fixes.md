# Setup and review UX fixes (first-run feedback)

Branch `t3/setup-review-ux-fixes`. One PR. Ten issues from Ian's first run. Decisions file checked: 16 (default inbox), 71 (six sections), 138/144 (concerns), 43 (user themes) apply; nothing contradicts this spec.

## Rules for every worker

- Edit files only with Read/Edit/Write. No sed, awk, perl, python, node, tee, heredocs or `>` into project files.
- Run only the tests you touch, one command at a time; long output to the scratchpad, then grep.
- UI: use existing `data-ui` primitives and add `data-prr` hooks in the existing naming style. Keep theming working (CONTRIBUTING.md "Themes"). New layout CSS goes in `web/src/index.css` (or the existing app CSS file the component already uses), using theme tokens (`var(--...)`), never hard-coded colours.
- Rust types exported with ts-rs: regenerate `web/src/generated` the way `scripts/check-types.sh` expects.
- Commit only your own files (`git add <paths>`), message ends with `Co-Authored-By: Claude Fable 5.2 <noreply@anthropic.com>`.

## 1-3. Token setup (worker A)

Files: `web/src/pages/connect/StepGithub.tsx`, `web/src/components/BitbucketForm.tsx`, `web/src/pages/settings/AccountsTab.tsx`, `crates/github/src/adapter.rs` (`OPTIONAL_CONTENTS_WRITE`, `test_token`), `crates/core` `TokenTestResult`, tests `web/src/pages/connect/connect.test.tsx`, `web/e2e/flow.spec.ts`, `crates/github/tests/contract.rs`, `crates/cli/src/doctor.rs` tests.

Verified (docs.github.com, managing-your-personal-access-tokens): fine-grained creation URL takes `name`, `description`, `expires_in`, and one param per permission (`metadata`, `contents`, `pull_requests`, `statuses`, values `read`/`write`). Fine-grained tokens have **no Checks permission** (the Checks API is not available to them). "Checks: read" is wrong.

- One required set, no optional split. GitHub fine-grained: **Metadata: read, Contents: read and write, Pull requests: read and write, Commit statuses: read.** (Contents write: merge and delete branch.)
- Fine-grained link: `https://github.com/settings/personal-access-tokens/new?name=prr&description=prr%20pull%20request%20reviewer&expires_in=90&metadata=read&contents=write&pull_requests=write&statuses=read`.
- Classic link stays `https://github.com/settings/tokens/new?scopes=repo&description=prr` (repo covers all).
- Remove the "Optional extra" block and the `optionalScopes` concept: Contents write becomes part of the required list. For fine-grained tokens prr cannot read permissions, so do not invent a "missing" claim; keep the current access probe. Remove `optionalScopes` from `TokenTestResult` (Rust + TS + tests) and the doubled "(optional, for merging)" suffix.
- Clearer links: replace the run-on link line with a short numbered how-to in both cards:
  - GitHub: 1. "Create a fine-grained token on GitHub ↗" (main link, pre-filled; says "permissions are pre-filled") 2. "Under Repository access pick All repositories (or the ones to review)" 3. "Generate, copy, paste below". Secondary: "Prefer a classic token? Create one with scope repo ↗".
  - Bitbucket: 1. "Open Atlassian API tokens ↗" 2. "Create API token with scopes, app Bitbucket" 3. "Tick these scopes:" (existing scope chips) 4. paste. Atlassian has no documented pre-fill, so the link cannot pre-fill.
- Keep the same in Settings > Accounts where the GitHub needed list is shown.

## 4. Repo picker (worker B)

File: `web/src/pages/settings/RepoPicker.tsx` (+ `settings.test.tsx`, a new pure helper module with unit tests).

- Toolbar above the list: "Select all" and "Select none". Both act on the rows currently shown by the filter text (all rows when no filter). Show "N of M selected".
- Per owner group header: a tri-state checkbox that ticks/unticks the whole group.
- "Watch all my repos (N)" button per forge: ticks every repo whose owner equals the connected account's login (GitHub) — get the login from the accounts query already used in Settings. Hide the button when the login is unknown. Bitbucket: skip (workspaces are not personal); assumption.
- Keyboard: Arrow Up/Down move focus between repo checkboxes (roving focus over the flat visible list, crossing group borders), Home/End jump to first/last, Space ticks (native). Arrow Down from the filter input focuses the first row. Arrow Up on the first row goes back to the filter input.
- Shift-click (and Shift+Space) range select: ticking a row with Shift sets every visible row between the last clicked row (anchor) and this row to the new state of this row.
- Put range and select-all logic in a pure helper (`repoSelection.ts`) with unit tests (range forward/backward, anchor after filter change, select all respects filter, mine-only).
- Must stay fast with 255+ repos.

## 5. AI engines Recheck (worker C)

File: `web/src/pages/settings/AiTab.tsx` (and `StepAi.tsx` if the same button exists there).
- While pending: button shows a spinner glyph plus "Checking…", `aria-busy`, stays enabled-looking (not the disabled "stop" cursor); per engine card show "Checking…".
- After: an inline result line next to the button, `role="status"`: "Checked just now: Claude Code ready (v…) · Codex not logged in" built from the response, or the error message on failure (`recheck.isError`). It stays until the next check. Keep a minimum visible pending time of about 400 ms so the state is seen.

## 8. Claude CLI selection (worker C)

Files: `crates/core/src/settings.rs` (`AiSettings`), `crates/ai/src/detect.rs` (`find_binary`), `crates/ai/src/process.rs` (env), `crates/server/src/ai/jobs.rs` (`make_engines`), every spawn site (probes, models, runs), `crates/cli/src/doctor.rs`, `web/src/pages/settings/AiTab.tsx`, generated TS.

- New per-engine settings (Claude and Codex): `binaryPath: Option<String>` and `configDir: Option<String>`. Claude's config dir is passed as env `CLAUDE_CONFIG_DIR`, Codex's as `CODEX_HOME`. Empty = today's behaviour.
- Resolution order: env `PRR_CLAUDE_BIN`/`PRR_CODEX_BIN` (tests) > setting > first `claude`/`codex` on PATH. Setting value: absolute path (expand leading `~`); if it is a bare name, look it up on PATH. Spawn the resolved absolute path with `Command::new` directly; never a shell. Aliases cannot be used; the UI says so.
- Config dir from the setting overrides the inherited env var; expand `~`; it must be an existing directory, else the engine shows an error "Config folder not found".
- A detect endpoint (or a field on engines status) lists executables on PATH whose file name starts with `claude` / `codex` (e.g. `claude`, `claude2`) with their resolved path, for a dropdown "Detected on PATH". Plus a text field for a custom path, and a text field for the config folder (with the folder picker from item 9 if available; otherwise text only).
- Saving these settings rebuilds the engines (as Recheck does) and the status shows the binary path in use.
- Unit tests: resolution order, bare-name lookup, `~` expansion, env set on the spawned command, PATH listing with prefix.

## 6. Inbox (worker D)

Files: `web/src/pages/inbox/InboxPage.tsx`, `web/src/index.css`, `web/src/api/hooks.ts` (`useSync`), inbox tests; `crates/server/src/sync.rs` only if needed.

Cause (a): the page always opens on "Review requested". The user's own PRs are in Mine and watched-repo PRs in Watched, so the first screen says "Inbox zero" while other sections hold PRs (decision 16 says the default inbox includes all three). Also: when the first sync fails the page shows a skeleton forever.
- On first load, when the user has not picked a section yet (this page visit and no saved choice), and Review requested is empty after data arrives, switch to the first non-empty section in sidebar order. Pure helper `pickInitialSection(counts)` with unit tests.
- Empty state when other sections have PRs: add a line with links, e.g. "3 in Mine · 12 in Watched" that switch section.
- First sync failed (no `syncedAt`, sync error event/banner known): show the error state with the message and Retry instead of the skeleton.
- (b) Layout: `.emp` gets a centred vertical stack with gap (title, hint, actions each on their own line, padding). Check `docs/designs/` mockups for the intended look of `data-ui="empty"`.
- (c) Refresh: button shows "Refreshing…" with busy state until the sync cycle finishes (use the live sync event / `syncedAt` change; time out after 60 s), then a `role="status"` line "Updated just now · N pull requests" or the sync error. Apply the same feedback to any other inbox refresh control that calls `sync.mutate()`.

## 7. Concerns (worker E)

Files: `web/src/pages/review/OverviewTab.tsx`, `ReviewPage.tsx`, `FileTree.tsx`, review tests.
- Overview concern rows (mockup `docs/designs/review-overview.html`: each concern has a "N files →" link): each row is a button; when concern files exist it shows "N files →" (hook `review.overview.summary.concern.files`). Click or Enter: go to the Files tab, set file order to Concern, select the first file of that concern. Without concern files: the row is not clickable (no pointer cursor).
- File tree group headers (folders or concerns): click / Enter / Space toggles collapse of that group (chevron ▸/▾), collapsed state kept per PR view in memory. j/k next-file navigation skips collapsed groups' files? No: navigation still visits them and expands the group of the current file.
- Unit tests for the jump target (first file of concern N) and collapse toggle.

## 9. Local clone discovery and folder picker (worker F)

Files: `web/src/pages/settings/CheckoutCard.tsx`, `crates/server/src/checkout/` (routes, remote matching in `remote.rs`, `git.rs`), `crates/core/src/settings.rs` (new key), tests `crates/server/tests/checkout.rs`.
- Setting `checkout.scanRoots: Vec<String>` (settings key, user edited; default empty; UI suggests `~/code`, `~/src`, `~/projects`, `~/dev` that exist).
- `POST /api/checkout/discover` → scans each root to depth 4, skipping hidden dirs, `node_modules`, `target`, `vendor`, and not descending into a found repo. For each git repo read remotes (`git config --get-regexp ^remote\..*\.url` through the existing git runner, no shell) and match against watched repos with the existing host/owner/repo matcher. Returns `{watchedRepoId, path}` suggestions (several paths per repo possible) plus counts. Cap at 5000 dirs visited and 20 s.
- UI: a "Find local clones" card/button with the root list (add/remove root). Results pre-fill empty path fields as suggestions with a "Use" button per repo and a "Use all" button; existing paths are never overwritten without a click. Saving still goes through the existing validated `PUT .../checkout-path`.
- Folder browser: `GET /api/fs/dirs?path=<abs>` returns `{path, parent, dirs:[{name, isGit}]}` (directories only, hidden ones excluded unless `hidden=1`; default path = home). A "Browse…" button next to each path field (and next to scan roots) opens a small dialog: breadcrumb, list of folders (git repos marked), Up, "Choose this folder". Keyboard: arrows + Enter.
- Tests: discovery matching (https, ssh, `git@host:owner/repo.git`, case, `.git` suffix), skip rules, depth limit; dirs endpoint (hidden filtering, non-dir errors).

## 10. Theme previews (worker G)

Files: `web/src/pages/settings/AppearanceTab.tsx`, maybe `crates/server/src/security.rs`.
- Find the real reason the `sandbox=""` + `srcDoc` iframes render broken (check the browser console in Playwright: CSP, Origin `null` rejected by `origin_ok`, `/themes/user/*` needing the cookie). Fix it without weakening security for normal requests: e.g. allow `allow-same-origin` without scripts (no `allow-scripts`), or a same-origin preview route; explain the choice in a code comment.
- Clicking a preview opens a larger preview in a dialog (about 80% of the viewport, same theme and mode, Escape closes, "Use this theme" button). The card's mode switch still works.
- Test: preview frames load the theme stylesheet (e2e or unit asserting attributes).

## Fix round (decisions 211-214)

- **P. GitHub setup side by side (212).** Two equal-weight panels inside the GitHub card: "Classic token" and "Fine-grained token", each with its own pre-filled link, its permission chips placed inside its own numbered step (chips read in step order), and a one-line trade-off note.
  - Classic: `https://github.com/settings/tokens/new?scopes=repo,workflow,read:org&description=prr`. Note: "Works for your own and org repos, shows check runs, can merge."
  - Fine-grained: current link plus `&workflows=write`; chips gain "Workflows: read and write". Note: "One owner per token: for org repos pick the org as Resource owner. GitHub shows no check runs to these tokens."
  - Bitbucket how-to: all steps in one aligned ordered list (step 4 aligned with 1-3), chips inside step 3.
  - Classic token test: missing `repo` stays required; also report missing `workflow`/`read:org` from `X-OAuth-Scopes` as missing.
- **Q. Theme previews in all browsers (214).** Reproduce in Playwright Firefox and WebKit, find the real cause, fix, verify in all three. Enlarged preview stays in-app.
- **R. Rust review findings.** codex packages_dir never home or an ancestor; invalid configured binary shows an error naming the path and falls back to PATH; PATH dropdown only absolute dirs; sync `last_error` cleared when no accounts remain; `rebuild_engines` reads settings inside the lock; checkout auth test asserts exact status.
- **S. Inbox + AI layout.** Empty state explains likely causes (token covers one owner, no repos watched yet, first sync still running) with links to Settings > Accounts / Repos; confirm the first sync starts right after setup; Re-check result line laid out on its own row below the button, no awkward wrap.

## Screenshots

`web/e2e/ux-shots.spec.ts` (SHOTS gated) writes `NN-before.png` / `NN-after.png` into the scratchpad `shots/` folder.

## Assumptions (not decided by Ian)

1. Fine-grained permission set: Metadata read, Contents read+write, Pull requests read+write, Commit statuses read. No Actions permission: GitHub has no Checks permission for fine-grained tokens; whether check runs appear in `statusCheckRollup` with a fine-grained token is unverified.
2. Token link pre-fills name `prr`, 90-day expiry.
3. Bitbucket token link cannot pre-fill scopes (no documented params); clearer steps instead.
4. "Watch all my repos" = repos whose owner is the connected GitHub login; not offered for Bitbucket.
5. Select all / none act on the filtered rows.
6. Inbox opens on the first non-empty section when Review requested is empty, until the user picks a section.
7. Concern click goes to the Files tab at the concern's first file; tree group headers collapse/expand.
8. Engine binary precedence: `PRR_*_BIN` env > setting > PATH. Config dir setting overrides the inherited env var. Codex gets the same two settings (`CODEX_HOME`).
9. Clone scan depth 4, skip hidden/node_modules/target/vendor, roots chosen by the user.
10. Theme preview enlarged in a dialog with a "Use this theme" button.
