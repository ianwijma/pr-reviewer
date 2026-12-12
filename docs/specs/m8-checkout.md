# M8 spec: Checkout mode

Status: in build. Date: 2026-12-12.
Sources (binding, they win over this file): `docs/decisions.md` (decision 7), `docs/plan.md` 2.9 (rows L214-224), 3.3 (L333 mode chip), 3.10 (L451 jobs mode column), 3.13 (L473, L479), 3.14 (L482 banner), 4.2 (L545), 4.6 (L655, L662, L671), 4.7 (L729-745), 4.9 (L769), risk 18 (L932). Mockups: `docs/designs/settings-repos.html` (L39-51), `settings-data.html` (L60-75), `banners.html` (L44-49), `review.html` (mode chip), `ai-jobs.html` (mode column, log line), `ai-confirm.html` (L55), `chat.html` (L91). Theming: `docs/designs/THEMING.md`, hooks list `docs/designs/theming/hooks.md`.

Rules for every agent: create and change files only with the Read/Edit/Write tools, never via shell (`sed`, `awk`, heredocs, redirection into source files, scripts). Commands with more than ~50 lines of output go to a file in the scratchpad given in your brief, then search it. Run only the affected tests. Never run PR code. Do not edit `docs/decisions.md` or the milestone table in `docs/plan.md`. Any product choice not settled here: stop and report `QUESTION:`. Schema: only `watched_repo.checkout_path` (new) and `ai_run.mode` (exists) plus `setting` rows. No other schema change.

## 1. Goal

When a watched repo is mapped to a local clone, an AI run (review and chat) gets a separate git worktree of the PR head under `~/.cache/prr/worktrees/<repo>/<pr>` as its cwd, so it can read and search surrounding code with the same read-only tools. Any failure degrades to API-only for that run, with the reason in the job log, the mode chip tooltip and a per-PR dismissible banner. The user's working tree, branches, HEAD and config are never changed. Hooks never run.

## 2. Settled values (from designs, or technical constants)

| Item | Value | Source |
| --- | --- | --- |
| Global switch | setting `checkout.enabled`, bool, default `true` (mockup shows On). Off = API-only, reason "Checkout mode is off" | settings-repos.html L40 |
| Cleanup age | setting `checkout.cleanup_days`, int, default `7`, options 1, 3, 7, 14, 30 | settings-repos.html L49 |
| Sparse threshold | repo size (`git count-objects -v`: `size-pack` + `size`, KiB) over 4 GiB means sparse cone checkout. Constant, overridable in tests | settings-repos.html L47 |
| Fetch timeout | 120 s; every other git call 60 s. Constants, overridable in tests | technical |
| Disk limit | estimated checkout bytes (`git ls-tree -r -l <sha>` sum, limited to the sparse dirs when sparse) + 1 GiB must be <= free bytes on the cache filesystem (`libc::statvfs`, injected for tests) | technical |
| Banner dismissal | per PR in `localStorage` key `prr.checkoutBanner.dismissed:<pr_key>` | banners.html L48 |

Follow the repo's settings conventions (`crates/core/src/settings.rs`, nested struct like `ai`): e.g. `Settings.checkout: CheckoutSettings { enabled, cleanup_days }`.

## 3. Backend part A: git + worktree manager (`crates/server/src/checkout/`)

Files: `mod.rs`, `git.rs`, `remote.rs`, `worktree.rs`. Register in `crates/server/src/lib.rs`. Use `tokio::process::Command` with `kill_on_drop(true)` and `tokio::time::timeout`.

### 3.1 `git.rs`: one runner for every git call
- `Git { timeout: Duration, fetch_timeout: Duration }`; `async fn run(&self, dir: &Path, args: &[&str], kind: Kind) -> Result<String, GitError>`.
- Every call prepends `-c core.hooksPath=/dev/null -c core.fsmonitor=false -c submodule.recurse=false -c gc.auto=0 -c maintenance.auto=false` (a fetch must not start gc or maintenance in the user's clone; `-c` works on every git version, so no minimum git version is needed) and sets env `GIT_TERMINAL_PROMPT=0`, `GIT_LFS_SKIP_SMUDGE=1`, `GIT_OPTIONAL_LOCKS=0`. stdin null.
- `GitError` variants: `NotFound` (git binary missing), `Timeout(secs)`, `Failed { args, stderr_first_line }`. `Display` gives the user-facing reason text of section 3.5.

### 3.2 `remote.rs`
- `parse_remote_url(url) -> Option<(host, owner, repo)>`: https (`https://[user@]host[:port]/owner/repo[.git][/]`), scp-like (`git@host:owner/repo[.git]`), `ssh://git@host[:port]/owner/repo[.git]`. Compare case-insensitively; strip `.git`.
- `find_matching_remote(git, checkout_dir, host, owner, repo) -> Option<(remote_name, url)>` from `git remote -v` (fetch lines). For Bitbucket the host is `bitbucket.org`; for GitHub the `PrRef.host`.
- `fork_url(matched_url, fork_owner, fork_repo)`: same scheme and host as the matched remote, path swapped.
- `detect_checkout(dir) -> Option<DetectedCheckout { toplevel: PathBuf, remotes: Vec<(String, String)> }>` via `rev-parse --show-toplevel` and `remote -v`. Never errors (None on any failure).

### 3.3 `worktree.rs`: `WorktreeManager`
Holds: cache root (`<cache>/prr/worktrees`, from the same cache dir helper the AI runs use), `Git`, sparse threshold bytes, a `FreeSpace` fn (`Arc<dyn Fn(&Path) -> io::Result<u64> + Send + Sync>`), per-PR async mutex, in-use refcounts, and `last_reason: Mutex<HashMap<pr_key, String>>` (in memory; not stored).

Layout: `<root>/<repo_dir>/<pr_number>/` is the worktree. `<repo_dir>` = `<forge>-<host>-<owner>-<repo>` with any char outside `[A-Za-z0-9._-]` replaced by `_`, plus `-<16 hex>` (FNV-1a 64 of the exact forge, host, owner and repo), so `acme/x-y` and `acme-x/y` never share a folder. Folders in the old naming (no hash) are still found through their `.repo-key` for sweep, clear and usage, but never reused by `acquire`. Sidecars: `<root>/<repo_dir>/.repo-key` (text: the pr_key prefix before `#`, written once) and `<root>/<repo_dir>/<pr_number>.used` (touched on every acquire; its mtime is "last used").

`async fn acquire(&self, req: CheckoutRequest) -> Result<CheckoutLease, String /*reason*/>` where `CheckoutRequest { pr_key, forge, host, owner, repo, number, head_sha, head_branch, source_repo: Option<(owner, repo)> /*Bitbucket fork*/, checkout_path: PathBuf, changed_paths: Vec<String> }`. Steps (each failure returns the reason; `last_reason` set for the pr_key; success clears it):
1. `checkout_path` must exist and be a git work tree (`rev-parse --show-toplevel`). Reason: `checkout path <p> is not a git repository`.
2. `find_matching_remote`; none: `no remote in <p> matches <host>/<owner>/<repo>`.
3. If `cat-file -e <sha>^{commit}` fails, fetch with `fetch --no-tags --no-write-fetch-head --no-recurse-submodules <remote-or-url> <refspec>` (fetch timeout). GitHub refspec `refs/pull/<n>/head`. Bitbucket: `refs/heads/<head_branch>` from the matched remote, or from `fork_url(...)` when `source_repo` differs from the PR repo. Never `git remote add`, never write refs or config. After fetch the sha must exist, else `PR head <short sha> not found after fetch`. Fetch failure reason: `fetch failed: <stderr first line>`; timeout: `timed out after <n> s`.
4. Size: `count-objects -v`; over threshold means sparse. Sparse dirs = parent dirs of `changed_paths` (cone mode includes their parents and top-level files).
5. Disk: estimate via `ls-tree -r -l <sha> [-- <dirs>]`; if `estimate + 1 GiB > free`: `not enough disk space (need <X>, free <Y>)` (human sizes).
6. If the worktree dir exists, holds HEAD == sha and the same sparse set (store the set in `<pr_number>.used` content), reuse it. Otherwise, when a run still holds that worktree (in-use count > 0), do not touch it: reason `worktree in use by another run at <short sha>` (the new run goes API-only; this passing reason is logged but not recorded as the PR's lasting reason). Otherwise remove it (3.4) and create: `git -C <checkout> worktree add --detach --no-checkout <dir> <sha>`; when sparse, write the cone file to `<worktree git-dir>/info/sparse-checkout` (find with `rev-parse --git-dir` in the worktree) and run `git -c core.sparseCheckout=true -c core.sparseCheckoutCone=true -C <dir> read-tree -mu HEAD`; when not sparse, `git -C <dir> read-tree -mu HEAD`. Both read-tree calls pass `-c core.symlinks=false`, so a symlink of the PR becomes a plain file holding the link text (it cannot point the AI outside the worktree); the user's config is not changed. Never run `git sparse-checkout` (it writes the shared config). If a tracked path `.prr-context` exists at head: reason `repo contains .prr-context; cannot add context`.
7. Return `CheckoutLease { dir, sparse: bool, sparse_dirs, guard }`; the guard decrements the in-use count on drop.

`async fn remove_pr(&self, pr_key)`, `async fn sweep(&self, is_closed: impl Fn(&str)->bool, max_age: Duration) -> SweepStats`, `async fn clear_all(&self) -> SweepStats { removed, skipped_in_use, bytes_freed }`, `fn usage(&self) -> { count, bytes, root }`, `fn reason(&self, pr_key) -> Option<String>`, `fn exists(&self, pr_key) -> bool`. Never remove a worktree whose in-use count > 0.

### 3.4 Remove one worktree
Read `<dir>/.git` (file `gitdir: <admin>`) and `git rev-parse --git-common-dir`. Run `git -C <dir> worktree remove --force --force <dir>`. If that fails or the dir is half gone: `rm -rf <dir>`, then delete `<admin>` only if it is under `<common>/worktrees/` and its `gitdir` file points to `<dir>/.git`. Never `git worktree prune` (would touch the user's other worktrees). Delete the `.used` sidecar.

### 3.5 Reason strings (shown verbatim in job log, tooltip, banner)
`Checkout mode is off`; `no local checkout set for <owner>/<repo>`; plus those in 3.3; `git not found`. Log lines: `Checkout: preparing worktree`, `Checkout ready (<full|sparse: N dirs>) at <dir>`, `API only: <reason>`.

### 3.6 Tests (`crates/server/src/checkout/` unit tests or `crates/server/tests/checkout.rs`), real git in temp dirs
Fixture: bare "origin" repo with a commit on `main` and `refs/pull/7/head` (and a branch `feature` for Bitbucket, and a second bare "fork" repo); a "user clone" with remote `origin` = `https://github.com/acme/api.git` plus local config `url.<file origin>.insteadOf=https://github.com/acme/api.git` (and same for bitbucket.org / fork). Cover: URL parsing table; match and mismatch; full checkout content at head; sparse (threshold 0) has only changed dirs + parents + root files; reuse; head change recreates; hooks not run (install a `post-checkout` hook in the user clone that writes a marker file, assert absent); user clone unchanged (`config --local --list`, `status --porcelain`, branches, HEAD, `FETCH_HEAD` mtime/absence identical before and after create and remove); fetch failure, timeout (fetch timeout ~1 ms), disk limit (FreeSpace returns 0), not a repo, no mapping; remove_pr; sweep by closed state and by age (set `.used` mtime back); in-use worktree not removed; clear_all.

## 4. Backend part B: wiring

1. Migration `crates/core/migrations/V9__checkout.sql`: `ALTER TABLE watched_repo ADD COLUMN checkout_path TEXT;` Add the field to `WatchedRepo`, its read fns and `WatchedRepoView` (TS). `replace_watched_repos` must keep existing `checkout_path` values. Db fn `set_checkout_path(repo_id, Option<&str>)`.
2. Settings: `checkout.enabled`, `checkout.cleanup_days` per section 2 (typed, TS-exported, round-trip through `GET/PUT /api/settings`).
3. `ai_run.mode`: add `mode` to `NewRun`, `AiRun`, `AiJobSummary` (`crates/core/src/ai.rs`), SELECTs and INSERT (default `"api"`); `update_run_mode(run_id, mode)`; set it when the run's context is prepared.
4. Engine: in `prepare_context` (`crates/server/src/ai/jobs.rs`) for review and chat runs: if enabled and the repo has `checkout_path`, `acquire` a lease (log lines of 3.5). On success: engine `workdir` = worktree dir, and `context::build` writes its tree into `<worktree>/.prr-context/<ctx_key>/` instead of `runs/<key>/ctx`; `private` stays where it is. Prompts (`crates/server/src/ai/schema.rs` `review_prompt`, `chat_prompt`) take the context prefix (`./` in API mode, `./.prr-context/<key>/` in checkout mode) and, in checkout mode, add one line: the rest of `./` is the repository at the PR head (sparse: only these dirs: ...), read-only, never run anything. Tools and permission files unchanged. Keep the lease alive for the run; after a review run delete `<worktree>/.prr-context/<key>/`; chat contexts follow the chat sweeper. A chat turn whose working dir differs from the previous turn (API and checkout mode switched, or the worktree moved; compared as canonical paths, the previous dir derived from the stored context dir) starts a new engine session: no `--resume`, full prompt with a note that earlier messages are not visible, cost baseline reset, job log line `Chat: working directory changed since the last turn; starting a new engine session`. The old engine session id is dropped (stored empty) before that turn, so a failed turn is not followed by a resume from the wrong dir. A queued chat turn holds no worktree lease: it takes the lease when it starts (`WorktreeManager::retake`) and releases it when it ends or is cancelled; if the worktree was rebuilt or removed while the turn waited, the turn prepares its context again when it starts, like a new turn would (a worktree for the current head, else API-only with the usual `API only: <reason>` log line); a changed working dir then means a new engine session with the full prompt. The turn fails only when the PR head changed meanwhile (or the chat was cleared). Claude Code keeps sessions per working dir, so resuming from another cwd would not find the session. On failure: API-only exactly as today. Bitbucket fork source repo: fetch it live from the Bitbucket PR API (`source.repository.full_name`) at acquire time; do not store it (no schema change). If PrDetail is not persisted in a column, adding an optional field is fine.
5. Status: `GET /api/prs/{key}/checkout` -> TS `CheckoutStatus { mode: "checkout" | "api", reason: string | null, sparse: boolean, path: string | null }`. `checkout` when enabled, path set, remote matches and no failure reason is recorded (a worktree on disk reports its shape); else `api` with the reason. A recorded runtime reason wins over cheap prediction and over an existing worktree. Saving a repo's checkout path (PUT) forgets the recorded reasons of that repo's PRs. Cheap checks only (no fetch).
6. Repos: `GET /api/checkout/repos` -> list `{ repo_id, forge, owner, repo, checkout_path, detected_path, mode, reason, sparse }`; `PUT /api/watched-repos/{id}/checkout-path { path: string | null }` validates (git work tree + remote match), stores the toplevel, 400 with the reason text on failure.
7. Detection (plan 4.2): `crates/cli/src/main.rs` `start` calls `detect_checkout(current_dir)` and passes it to `AppState` (`detected_checkout: Option<DetectedCheckout>`). A watched repo whose remote matches and has no path gets `detected_path` (offered, never auto-set). Log one info line when detected.
8. Cleanup: `write.rs` merge success and close success call `remove_pr`. A sweeper (pattern of `chat.rs` `spawn_sweeper`, started in `lib.rs`) runs hourly and after each sync cycle: `sweep` with `is_closed` from the DB PR state (closed, merged, or unknown PR) and `max_age = cleanup_days`. 
9. Data: `GET /api/worktrees` -> `{ count, bytes, root }`; `DELETE /api/worktrees` -> `{ removed, skipped_in_use, bytes_freed }`.
10. Regenerate TS types the repo's way (`scripts/check-types.sh`, ts-rs). Route tests for 5, 6, 9 and migration; a jobs test with fake AI CLI showing a checkout-mode run gets cwd = worktree and `mode = "checkout"`, and a degrade test showing `mode = "api"` and the `API only:` log line.

## 5. Web part

Use hooks from the mockups and add any new ones to `docs/designs/theming/hooks.md`. Only tokens and existing component classes; must pass in all 11 built-in themes (THEMING.md hard rules). Every new element has `data-prr`.

1. API client + query hooks for 4.5, 4.6, 4.9 and the settings fields.
2. Mode chip: `web/src/pages/review/Header.tsx` (`review.header.mode`): "Checkout" or "API only", tooltip `Checkout: AI reads code around the change in a worktree` (+ ` (sparse)`) or `API only: <reason>`. Same data for `ChatDrawer.tsx` chip ("Checkout: yes" / "Checkout: no", tooltip = reason) and `StartAiDialog.tsx` fact ("Checkout (worktree)" / "API only, no checkout"; for a selection of several PRs that mixes both: "Checkout for N of M", decision 187).
3. Jobs: `JobsPage.tsx` mode cell and `JobDrawer.tsx` meta from `AiJobSummary.mode` ("Checkout" / "API only").
4. Banner (banners.html L49 markup and hooks) on the review page when status `mode == "api"` and not dismissed for this PR: title "Reading from the API only", text `<reason>. Whole-file context and project tools are off.`, buttons Dismiss (sets the localStorage key) and Set up checkout (navigates to `/settings/repos`).
5. Settings > Repos: replace the "Checkout mode" `LaterTab` stub with the card of settings-repos.html L39-51: header switch (`checkout.enabled`), help text, per-repo list (forge, name, path input like the AI rules path input in `ReposTab.tsx`, "no path set" placeholder, "(sparse)" when sparse, status chip "Checkout" / "API only" with reason tooltip, "Use <detected_path>" button when offered, server validation error shown inline), and "Clean up worktrees" select (1, 3, 7, 14, 30 days).
6. Settings > Data: replace the `LaterTab` stub with only the worktree parts of settings-data.html: usage row "Checkouts (worktrees)" with size, path line `Checkouts: <root>`, row "Clear worktrees" with "Deletes N worktrees (X). Your own clones are never touched." and button (disabled when 0); after clearing, refetch. Other Data rows stay out of scope.
7. Vitest tests for chip, banner (shows, dismiss persists per PR, hidden in checkout mode), settings card (switch, path save + error, detected button, cleanup select), data tab (clear), jobs mode cell. `check-hooks` passes.

## 6. Done when
All tests above pass; full `cargo test`, `cargo clippy`, `cargo fmt --check`, web `typecheck`, `lint`, `test`, hooks check and types check pass; before/after PNG screenshots of header chip + banner, Settings > Repos, Settings > Data, jobs panel saved in the scratchpad.
