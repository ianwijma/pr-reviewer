# Paged repo picker, workspace skip, live e2e harness

Branch `t3/fix-bitbucket-repo-setup`. Decisions 215, 216, 217, 218 (docs/decisions.md). Cause: on a work Bitbucket account with many workspaces and repos, the picker fetched every repo of every workspace before showing anything.

## Rules for every worker

- Edit files only with Read/Edit/Write. No sed, awk, perl, python, node, tee, heredocs or `>` into project files.
- Run only the tests you touch, one command at a time; long output to the scratchpad
  `/workspace/build-cache/ian/claude-tmp/claude-1000/-home-ian--t3-worktrees-pr-reviewer-t3-1809884d-2c42a8dc53591b22/a31d960d-2f32-47b5-91e2-131b0633c89f/scratchpad`, then grep. Never the full suite.
- No commits. Never print, log or write credentials.
- Rust types exported with ts-rs land in `web/src/generated` (`.cargo/config.toml`); `cargo test -p prr-core` regenerates them.
- UI: existing `data-ui` primitives, `data-prr` hooks in the existing naming style, theme tokens only.
- A product choice not covered here: stop and report `QUESTION:`.

## 1. API (worker A builds; worker B and C code against it)

`GET /api/forges/{forge}/repos/page?cursor=<opaque>&q=<text>` -> `RepoPage` (camelCase JSON):

```rust
// crates/core/src/model.rs, #[ts(export)]
pub struct RepoPage {
    pub forge: Forge,
    /// Repos of this page, in display order. `owner` is the GitHub owner / Bitbucket workspace.
    pub repos: Vec<RepoOption>,
    /// Pass back as `cursor` for the next page; None = no more.
    pub next_cursor: Option<String>,
    /// e.g. "Bitbucket workspace acme-legacy skipped: <message>" (decision 216). Shown to the user.
    pub warnings: Vec<String>,
}
```

- No `cursor` = first page. `q` empty or missing = no filter. `q` is trimmed, max 100 chars, else 400.
- `cursor` is opaque to the web (server encodes it, e.g. base64url of a small JSON); a bad cursor is 400.
- First page without `q`: GitHub suggested repos come first with `suggested: true` (same rule as today). Bitbucket has no suggested repos.
- Errors as today (409 no account, forge errors mapped as in `forge_repos`).
- Keep `GET /api/forges/{forge}/repos` and `/api/github/repos` unchanged (full list; used by "Watch all my repos" in Settings).

### Adapter

`crates/forge/src/lib.rs` trait gets
`async fn list_repos_page(&self, cursor: Option<&str>, query: Option<&str>) -> ForgeResult<RepoPage>`
with a default body: `list_repos()` flattened into one page (`next_cursor: None`), filtered by `query` (case-insensitive substring of `owner/name`). Test doubles need no change.

Bitbucket (`crates/bitbucket/src/adapter.rs`):
- Cursor = (workspace index, page number). Workspaces from the cached `workspace_slugs` (plain slugs only).
- One page = one call `GET /repositories/{ws}?role=member&sort=slug&fields=next,values.slug,values.is_private&pagelen=50&page={n}`; with `q`: add `q=name ~ "<text>"` (BBQL, `"` and `\` escaped, whole query URL-encoded).
- `next` present -> (ws, n+1); else next workspace page 1; none left -> `None`.
- A workspace page with 0 repos (empty workspace or no match): move on to the next workspace within the same request, up to 10 calls per request; then return what there is with a cursor (the web may ask again).
- Search (decision 220): with `q`, a workspace whose slug contains `q` (case-insensitive) lists ALL its repos (no BBQL filter); other workspaces use `q=name ~ "<q>"`. Each repo appears once.
- A 5xx workspace answer is tried 3 times by the client (its own backoff, no second retry layer); other per-workspace HTTP failures (403, 404, decode, ...) are skipped at once, decision 221. Failing: skip ahead with a warning naming it and go on to the next workspace; the cursor moves past it, so the next request or a UI Retry never starts at the same failing workspace again. A request that hits the 10-call bound returns Ok with its warnings and a cursor.
- Only a genuine per-workspace failure (HTTP 403/404/other 4xx-5xx answer for that one workspace) is skipped with a warning naming it (decisions 216, 221). `Offline`, `Timeout`, `TokenInvalid`, `RateLimited` fail the whole request as ONE error (the web shows it with Retry). If EVERY workspace of the account fails (the listing reaches its end without one success), that is one error, never `Ok` with only warnings or an empty list. Same rules in the full `list_repos` (never `Ok([])` when the network is down).
- Sort is stable: `sort=slug` (not `-updated_on`), so a repo updated between two page calls is neither skipped nor repeated.

GitHub (`crates/github/src/adapter.rs`):
- Cursor = `/user/repos` page number. One page = `GET /user/repos?per_page=50&sort=full_name&direction=asc&page={n}` (stable sort, so nothing is skipped between pages).
- Suggested repos (same rule as the old `list_repos`) are all on the first page without `q`, flagged `suggested: true`, sorted first, whatever `/user/repos` page they live on; later pages leave them out so they are not repeated. With `q`, nothing is flagged suggested (the suggestion search runs on the first plain page only). Suggested = from the `involves:@me` search, kept only if the viewer owns the repo or has ADMIN/MAINTAIN/WRITE/TRIAGE (approximation of `/user/repos` membership without listing it all).
- Offline / timeout / token / rate errors fail the request as one error.
- With `q`: walk pages from the cursor, keep repos whose `owner/name` contains `q` (case-insensitive), stop when 50 matches are collected or after 10 GitHub pages; cursor = next GitHub page to read. (GitHub has no "search my accessible repos by name" endpoint.)
- Suggested on the first page without `q` as today; suggested repos are not repeated later.

### Fakes and tests (worker A)

- `crates/testkit` FakeBitbucket: knobs `add_workspaces(n_workspaces, repos_per_workspace)` (synthetic `ws-01..`, `repo-001..`), `fail_workspace(slug)` (500 for that workspace's repos), and `q=name ~ "x"` support on `/repositories/{ws}`. FakeGitHub: `/user/repos` honours `per_page`/`page` for a synthetic knob `set_repo_count(n)` if needed.
- Tests: Bitbucket 30 workspaces x 120 repos: first page answers with 50 repos and one repo call, following cursors reaches all 3600 once each, no duplicates; search `repo-11` filtered server-side; failing workspace skipped with warning naming it (paged and full list); empty workspaces skipped. GitHub: paging, suggested first page, search across pages. Server route: cursor round-trip, bad cursor 400, `q` too long 400.

## 2. Web (worker B)

- `web/src/api/hooks.ts`: `useForgeRepoPages(forge, q, enabled)` = `useInfiniteQuery`, key `["forge-repos-page", forge, q]`, `retry: false`.
- `ConnectPage.tsx` / `StepRepos.tsx`:
  - Search input debounced 250 ms, sent as `q` to every connected forge.
  - Shows repos as soon as the first page of any forge arrives. Skeleton only while no page has arrived yet.
  - Loads the next page when a sentinel at the end of the list scrolls into view (IntersectionObserver), plus a "Load more" button as fallback. A small "Loading more…" row while a next page loads. "All repos loaded" text when every forge is done.
  - Grouping by owner/workspace as today, from all loaded pages. The header chip shows the loaded count and `+` while more pages exist (e.g. `50+`).
  - Selection: the `forge:owner/name` Set stays as is, independent of loaded pages and searches. Pre-tick: watched repos as soon as `/api/watched-repos` answers; if none are watched, the suggested repos of the first GitHub page. Do not wait for all pages.
  - Warnings from pages are shown as a quiet notice above the list ("Skipped workspace X: …").
  - Error on one forge does not hide the other forge's repos; Retry refetches only failed, enabled forges.
- `web/src/pages/settings/RepoPicker.tsx`: same paging and search. "Watch all my repos" shows its count up front again (decision 219): the full list is fetched in the background after the first page has arrived (never before it, never blocking it); until it arrives the button shows its label without a count; on error the label stays without a count and the click still works (fetches on click as before). No other visual change (decision 222).
- Tests: vitest for connect and settings pickers (first page shown, load more, search sends `q`, ticks kept across search and pages, warnings shown). Update `web/e2e/zbitbucket.spec.ts` / `flow.spec.ts` only if selectors break.

## 3. Live e2e harness (worker C, decisions 217, 218)

`crates/server/tests/live_e2e.rs`, one harness for both forges, in-process server like the other server tests but on the real APIs (no base URL override), `MemoryStore` secrets.

- Env: GitHub `PRR_LIVE_GITHUB_TOKEN`, `PRR_LIVE_GITHUB_WRITE_REPO` (default `ianwijma/prr-sandbox`); Bitbucket `PRR_LIVE_BITBUCKET_EMAIL`, `PRR_LIVE_BITBUCKET_TOKEN`, write repo fixed to `iwijma/prr-test-repo` (decision 218; refuse any other value of `PRR_LIVE_BITBUCKET_WRITE_REPO`). Optional `PRR_LIVE_*_PR` = PR number to use.
- One `#[tokio::test]` per forge; returns early with an `eprintln!("live e2e skipped: set ...")` when credentials are unset. Never prints credentials.
- Steps, each recorded as pass / fail / skip with a reason, printed as a table at the end; the test fails if any step fails:
  1. connect (POST `/api/accounts/{forge}`), 2. first repo page (`/repos/page`, timing), 3. search the write repo by name, 4. watch only the write repo + sync, 5. inbox lists an open PR of the write repo, 6. PR detail, files, patch of the first file, 7. AI review: only with `PRR_LIVE_AI=1`, else skip, 8. post a PR comment, reply to it, delete both, 9. verdict "comment" review (GitHub) / request-changes then withdraw (Bitbucket), 10. re-sync after a new commit.
- Open PR source: use `PRR_LIVE_*_PR` or the newest open PR in the write repo. If none: try to create branch `prr-e2e-<timestamp>` with one commit and a PR via the forge API (Bitbucket `POST /src` + `POST /pullrequests`; needs `write:repository:bitbucket`); a 403 marks steps 5-10 skip with the reason "token lacks write:repository; open a PR in the write repo by hand or add the scope". Step 10 pushes a commit the same way, else skip with the same reason.
- All writes only in the write repo; read steps never touch other repos except listing.
- Step 3 follows `nextCursor` until the write repo is found or the list ends.
- Clean up what the run made, at the end, also when a step failed or panicked: comments (incl. the step 9 verdict comment/summary), a PR it created (declined/closed), a branch it created (tracked as soon as it exists, so it is deleted even when PR creation fails). Where GitHub cannot delete a submitted review, the review body is minimal and the step table says so.
- Run: `cargo test -p prr-server --test live_e2e -- --nocapture --test-threads=1`.
