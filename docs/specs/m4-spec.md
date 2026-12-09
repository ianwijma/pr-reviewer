# M4 spec: Bitbucket parity

Status: built on fixtures, incl. tags UI and tasks UI (decisions 101, 102); M4 merges without the live Bitbucket check, which Ian runs after all milestones (decision 107). Date: 2026-12-09.
Sources (binding): `docs/plan.md` section 6 row M4 and what it relies on (2.1-2.4, 3.1-3.5, 3.13, 3.14, 4.3, 4.4, 4.5, 4.6, 4.8, risks 1-6, 19-21, section 8 parity table, "Still to verify" row "Bitbucket real-token checks"), `docs/decisions.md` (esp. 5, 10, 11, 24, 25, 45, 46, 60, 66, 77, 85, 87, 88-93), `docs/spikes/bitbucket-api.md`, `docs/designs/confirm.html` (Bitbucket submit, approved mockup), `docs/designs/connect.html`, `connect-repos.html`, `banners.html`, `docs/specs/m1-spec.md` and `m2-spec.md` (conventions).
Every coder brief names this file and `docs/decisions.md`. Rules for every agent: create and change files only with the Read/Edit/Write tools, never via shell redirection, `sed`, heredocs or scripts; commands with long output go to the scratchpad; no live Bitbucket token in CI, fixtures only; a choice not covered here or in the decisions: stop and report `QUESTION:`.

## 1. Goal

A user connects Bitbucket Cloud next to GitHub. Bitbucket PRs appear in the same inbox sections, open in the same review screen, and every action that works on GitHub works on Bitbucket, or is hidden through `caps` where Bitbucket has no API (reopen, update branch, one-click suggestion apply). Gaps are filled locally (decision 5): viewed files, tags, the draft batch. Bitbucket tasks can be listed, created, resolved, reopened, edited and deleted. Local tags work on both forges.

## 2. Acceptance criteria

| # | Criterion | Source |
| --- | --- | --- |
| C1 | Connect: the Bitbucket card on Connect step 1 and in Settings > Accounts is live: Atlassian email + API token, link to the token page with the 5 scopes listed, Test shows display name, nickname and workspaces found; a failure says which call failed. One Bitbucket account (decision 95). Token stored in the keychain (file fallback as M1), never sent to the browser or logs | 2.1, 3.1, 4.4, decision 66 |
| C2 | `prr auth add bitbucket` reads email (prompt or `--email`) and token (hidden prompt or one stdin line); `prr doctor` checks the Bitbucket account (auth, scopes as far as calls show them, workspaces, watched repos, budget state) | 4.2 |
| C3 | Repos: Connect step 2 and Settings > Repos list Bitbucket repos grouped by workspace (mockup `connect-repos.html`); watched Bitbucket repos are saved per account; rows show the real Bitbucket logo (decision 25) | 3.1, 3.13 |
| C4 | Inbox: Bitbucket PRs fill Review requested, Changes since my review, Mine, Watched; Done and Snoozed work the same as GitHub. Forge filter is live. Rows show the Bitbucket logo. Newest activity first across both forges (decision 54) | 2.2, 3.2, 4.5 |
| C5 | Sync budget: own token bucket (1,000/h, 10 % margin), `X-RateLimit-NearLimit` brakes, 429 with or without `Retry-After` or JSON body backs off in minutes; inbox poll 120 s adaptive, open PR 30 s; inbox polling pauses below 15 %; repos polled per cycle capped (section 5.4) and the cap shown to the user; one rate-budget chip per connected forge in the top bar (decision 100) and Bitbucket-worded banners (`banners.html`) | 4.5, risk 3 |
| C6 | Review screen header, Overview, Files, Conversation, Checks work for a Bitbucket PR: description (markdown, sanitized), branches, reviewers with state (approved / changes requested / requested), commits, comments, threads, statuses | 2.3, 3.3 |
| C7 | Files: diffstat paged first, per-file diff fetched when the file is opened (lazy); a 555 shows "Diff too large to show here" + Open on Bitbucket; binary notice; noise rules as M2 | 4.5, risk 19 |
| C8 | Local viewed (`file_viewed`): same keys and UI as GitHub; a file changed since it was viewed shows "changed since viewed" | 2.3, 4.6, parity |
| C9 | Threads: inline and file comments shown at their line and side; outdated computed locally (section 6.4) and listed above the file like M2; resolved collapsed | B3 of spike, parity |
| C10 | Interdiff "since my review" uses `pr_local.last_reviewed_head_sha` (written on submit, decision 87) and a two-commit diffstat; disabled without one | parity |
| C11 | All writes of section 7 work on Bitbucket, each with the disclosure note (decision 10) and an audit log row | 2.4, 4.8 |
| C12 | Submit review on Bitbucket follows `confirm.html`: post order list (line comments, summary as PR comment, verdict, verdict note), "Approve and post N comments"; posts one by one; on a failure the rest stop, the dialog shows what was posted and Retry posts only the rest, never a duplicate | 3.4, decisions 5, 11, 24, risk 4 |
| C13 | Merge dialog on Bitbucket: only the strategies the destination branch allows, default preselected, close source branch, message; blockers listed (decision 59); no merge queue switch (decision 61 is GitHub only) | 3.5 |
| C14 | Tasks: a fifth review tab "Tasks" with the open count as badge (decision 102, variant B of `review-tasks.html`): list per PR (open first), create on the PR or on a comment ("Create task" in the comment actions, "New task" on the tab, key `g t`, decision 105), resolve / reopen, edit, delete; empty state; task events in the Conversation timeline. Hidden on GitHub (`caps.tasks`). No disclosure note on tasks (decision 99) | 2.4, 3.3, parity, section 9 |
| C15 | Local tags on any PR, both forges, as `tags.html` (decision 101): chips on inbox rows next to native labels, popover with `l` on the inbox row (also bulk) and from "+ Tag" in the review header tag row, inbox filter "Tag", rename and delete a tag on all PRs (decision 106) | 2.2, parity, section 8 |
| C16 | The UI reads `caps` everywhere a feature differs: reopen, update branch, suggestion apply, merge queue, tasks, native viewed, file comments | 4.3 rules |
| C17 | Every new element has a `data-prr` hook; new hooks in `docs/designs/theming/hooks.md` | decision 31 |
| C18 | Built on fixtures. The plan's "Bitbucket real-token checks" run with a scoped token on a throwaway workspace after all milestones (decision 107 replaces the timing of 94; not part of the build); the spike and caps table are updated with the result then | plan 6, decisions 94, 107 |

## 3. Out of scope for M4

Bitbucket OAuth consumer flow, Bitbucket Data Center, more than one Bitbucket account, webhooks, native Bitbucket pending review (decision 5 keeps local drafts), reopen and update branch on Bitbucket (no API), merge queue on Bitbucket, AI (M5), bulk (M7), checkout (M8).

## 4. Provider abstraction changes

### 4.1 Core model (`crates/core/src/model.rs`, ts-rs, camelCase)
- `PrRef` and `pr_key` stay; Bitbucket keys look like `bitbucket:bitbucket.org/<workspace>/<repo_slug>#<id>`. `owner` = workspace slug.
- `Author`: keep `login` (Bitbucket `nickname`), add `displayName: Option<String>`; `id` = Bitbucket `account_id`.
- `PrDetail`: add `caps: Caps` (moved from `prr-forge` into `prr-core`, re-exported by `prr-forge` so existing imports keep working), `tasks: Vec<Task>` (empty on GitHub), `taskCount: u32`, `localTags: Vec<String>`, `forgeUrl` already exists as `url`. `nodeId` holds the Bitbucket PR id as a string.
- `Task`: `id`, `body`, `state` (`open` / `resolved`), `author: Author`, `createdAt`, `resolvedBy: Option<Author>`, `resolvedAt: Option`, `commentId: Option<String>`.
- `FileDiff`: add `lazy: bool` (patch must be fetched per file) and `tooLarge: bool` (Bitbucket 555). `blobSha` stays `None` on Bitbucket.
- `MergeMethod`: add `FastForward`, `SquashFastForward`, `RebaseFastForward`, `RebaseMerge` (Bitbucket strategy names `fast_forward`, `squash_fast_forward`, `rebase_fast_forward`, `rebase_merge`; `merge_commit` = `Merge`, `squash` = `Squash`). GitHub never returns the new ones. `MergeTexts` stays; Bitbucket uses the field of the chosen method as the commit message (headline + body joined).
- `WatchedRepoView` and `RepoGroup`: add `forge`.
- `RateBudget`: add `forge` and `estimated: bool` (Bitbucket remaining is our own count).
- `PrSummary`: add `localTags: Vec<String>`.

### 4.2 Errors (`crates/forge/src/lib.rs`)
- `RateLimited { forge, reset_at: Option<Timestamp> }`, `SecondaryLimit { forge, retry_after }`: messages name the forge ("Bitbucket rate limit, retry in 300 s").
- New `DiffTooLarge` (Bitbucket 555). `PendingReview` and `SsoRequired` stay GitHub only.
- `TokenInvalid` on Bitbucket 401; `TokenPermission` on 403 with the scope from `x-accepted-oauth-scopes` when present.

### 4.3 Trait (`ForgeAdapter`) additions, all with default `Unsupported`
| Method | Why |
| --- | --- |
| `file_patch(&PrRef, head_sha, base_sha, path) -> FileDiff` | lazy per-file diff (Bitbucket); GitHub keeps patches inline and does not implement it |
| `set_verdict(&PrRef, verdict: ReviewVerdict, on: bool)` | Bitbucket approve / request changes / their withdraw as separate calls; GitHub keeps `submit_review` + `dismiss_review` |
| `list_tasks`, `create_task(&PrRef, body, comment_id: Option)`, `set_task_state(&PrRef, id, resolved)`, `edit_task`, `delete_task` | Bitbucket tasks |
| `head_sha(&PrRef) -> String` | cheap head check before merge and before each sequenced post |
| `changed_paths(&PrRef, from_sha, to_sha) -> Vec<String>` | local viewed reset and local outdated (one diffstat call, cached) |
- `reply`, `set_thread_resolved`, `edit_comment`, `delete_comment`, `set_pr_state` take `&PrRef` as first argument (Bitbucket URLs need repo and PR id; GitHub ignores it). One mechanical change across GitHub adapter, server and tests.
- `set_pr_state(close: false)` on Bitbucket stays `Unsupported` (`caps.reopen = false`).

### 4.4 Caps
| Cap | GitHub | Bitbucket |
| --- | --- | --- |
| `viewedFiles` (native) | true | false (local) |
| `pendingReview` | true | false |
| `suggestions` | true | false (code block, 7.3) |
| `labels` (native) | true | false |
| `tasks` | false | true |
| `reopen` | true | false |
| `fileComments` | true | set by the token check; default false with the fallback of 7.2 |
| `crossRepoSearch` | true | false |
| `autoMerge` | false | false |
| `updateBranch` | false | false |
| `reactions` | false | false |
New caps: `prCommentReplies` (GitHub false, decision 90; Bitbucket true, decision 96), `mergeQueue` (GitHub true, Bitbucket false), `atomicReview` (GitHub true, Bitbucket false).

### 4.5 Server state
`AppState.adapters` becomes a map `Forge -> Arc<dyn ForgeAdapter>` (one account per forge). The factory picks the adapter by `account.forge`. The direct `prr_github` use in `crates/server/src/sync.rs:16,33-34` moves into a factory module that knows both crates. Hard-coded `"github"` in `accounts.rs:76`, `api.rs:172`, `sync.rs` `run_cycle` is replaced by the account's forge.

## 5. Bitbucket client, auth and sync

### 5.1 New crate `crates/bitbucket` (`prr-bitbucket`)
Hand-written, thin `reqwest` (decision 68 list gains `prr-bitbucket`; record as a decision when M4 lands). Note: `prr-bitbucket` joins the decision 68 crate list; `docs/decisions.md` is not edited here. Files: `client.rs` (auth, paging, budget, errors), `wire.rs` (all-`Option` structs, `#[serde(default)]`, `Page<T> { values, next, size }`), `inbox.rs`, `review.rs`, `write.rs`, `tasks.rs`, `mapping.rs`, `adapter.rs`.
- Base URL `https://api.bitbucket.org/2.0`, overridable for tests (same as GitHub client).
- Auth: Basic `email:token` (plan 4.4). Bearer is not used in M4 (documented, unverified).
- Paging: follow `next` only, never build page URLs. `pagelen` table: PR list 50, comments 100, tasks 100, statuses 100, diffstat 500 (fallback to 50 on 400 "Invalid pagelen", logged once).
- `fields=` allow-lists per call (spike B7), with `values.reviewers.account_id` and `values.participants.*` where sections need them.
- Redirects: follow PR `/diff` and `/diffstat` 302 with the `Location` as is; after the first resolve, call the repo-level URL directly. Count a redirect as 2 calls.
- Send `Cache-Control: no-cache` on reads (spike B4 saw `max-age=900`).
- 555 → `DiffTooLarge`. 429 → back off: `Retry-After` if present, else 5 min doubling to 60 min; body may be text.

### 5.2 Budget (`client.rs`)
Token bucket: capacity 900 per rolling hour (1,000 minus 10 %), refilled continuously. Every request takes one token (redirect two). `X-RateLimit-NearLimit: true` sets level red. Exposed as `RateBudget { forge: bitbucket, estimated: true }`. Priorities as plan 4.5: P0 writes never wait for the bucket; P1 open PR; P2 prefetch; P3 inbox. Below 15 % only P0 and P1 run.

### 5.3 Auth flow (`crates/server/src/accounts.rs`, `connect_bitbucket`)
1. `GET /user` → `uuid`, `account_id`, `nickname`, `display_name`. 401 → "email or token wrong"; 403 → missing `read:user:bitbucket`.
2. `GET /user/workspaces` → workspaces (403 → missing `read:workspace:bitbucket`).
3. `GET /repositories/{first ws}?pagelen=1&role=member` (403 → missing `read:repository:bitbucket`).
4. Write scope cannot be probed without a write; Test lists the 5 scopes and says write is checked on the first write. A 403 on a write later names `write:pullrequest:bitbucket`.
Secret stored as JSON `{"email": ..., "token": ...}` under keychain ref `bitbucket.org/<account_id>` (alternating `#2` slot on swap, as GitHub). DB `account`: `forge = bitbucket`, `host = bitbucket.org`, `login = nickname`, `user_id = account_id`, `token_kind = api_token`. Token expiry: no warning (decision 66); a 401 during sync shows the token banner with "Bitbucket token stopped working".

### 5.4 Sync (`crates/server/src/sync.rs`)
One sync loop per account. Bitbucket cycle:
- Per watched repo (one call each): `GET /repositories/{ws}/{repo}/pullrequests?state=OPEN&q=updated_on>"<cursor>"&sort=-updated_on&pagelen=50&fields=…` including `values.reviewers.account_id`, `values.participants.user.account_id`, `values.participants.state`, `values.draft`. Drafts: add `AND (draft=true OR draft=false)` if the token check shows drafts missing. First cycle has no `updated_on` filter.
- Mine: `GET /workspaces/{ws}/pullrequests/{account_id}?state=OPEN` once per workspace.
- Sections from those rows: Review requested = I am in `reviewers` and have not approved or requested changes at this head; Changes since my review = I approved or requested changes (participant state) or `last_reviewed_head_sha` is set, and the head differs from `last_reviewed_head_sha`; Mine; Watched = all rows of watched repos. Done and Snoozed as M1.
- Repo cap: at most `floor(0.5 × bucket remaining per cycle)` repos per cycle, hard max 30; round-robin by `last_activity`, quiet repos (no update in 7 days) every 4th cycle. The status bar shows "Bitbucket: 30 of 45 repos per cycle".
- Review requested only covers watched repos (plan 4.5). The Bitbucket section header says so when the user has workspaces with unwatched repos.
- Detail (P1) on open: PR, diffstat, comments (paged), statuses, tasks; activity is not fetched in M4 (commits come from `/commits`, first page).

## 6. Review screen on Bitbucket

### 6.1 Mapping
| Our field | Bitbucket |
| --- | --- |
| state | `OPEN` open, `MERGED` merged, `DECLINED` / `SUPERSEDED` closed |
| draft | `draft` |
| headSha / baseSha | `source.commit.hash` / `destination.commit.hash` (short hashes: expand with `GET .../commit/{hash}` once, cached) |
| reviewers | `participants` with role `REVIEWER` + `reviewers`; state `approved` → approved, `changes_requested` → changesRequested, none → requested |
| comments | top-level comments without `inline` → PR comments; with `inline` → thread roots; `parent.id` → replies |
| thread line / side | `inline.to` → right side line, `inline.from` only → left side; `start_to` / `start_from` → range; path only → file comment |
| resolved | `resolution` present |
| checks | `statuses`: `SUCCESSFUL` pass, `FAILED` fail, `INPROGRESS` pending, `STOPPED` neutral; `required` false (Bitbucket has no flag in this call) |
| mergeable | `unknown` unless diffstat has `merge conflict` entries → `conflicting` |
| myLastReviewSha | `pr_local.last_reviewed_head_sha` only |
| linkedIssues | empty (Bitbucket has no field) |
| deleted comments | `deleted: true` → hidden |

### 6.2 Files and diff
`list_files` = diffstat (paged) → `FileDiff { lazy: true, patch: None }`. The UI asks `GET /api/prs/:key/files/patch?path=` when a file is shown (and prefetches the next 2 at P2). Server calls `GET /repositories/{ws}/{repo}/diff/{head}..{base}?path=<p>&topic=true` (topic = three-dot like the PR view). Cache per `(key, head, path)`. Continuous scroll mode fetches files as they scroll into view.

### 6.3 Local viewed
Table `file_viewed (pr_key, path, head_sha_at_view, viewed_at, PRIMARY KEY (pr_key, path))`. Viewed when a row exists; when `head_sha_at_view != head`, one `changed_paths(head_sha_at_view, head)` call (diffstat, `topic=false`, cached per sha pair) decides: path changed → `dismissed` ("changed since viewed"), else still viewed. Plan 4.6 named `blob_sha_at_view`; Bitbucket gives no blob sha, so the head sha plus a diffstat replaces it (same user result).

### 6.4 Local outdated
A thread is outdated when its comment was made at an older commit (`links.code.href` range, or `inline` anchor commit when present) and its path is in `changed_paths(anchor, head)`. When the anchor cannot be read, `outdated = false`. Outdated threads keep their line as `originalLine` and have `line = None`, like M2.

### 6.5 Differences shown in the UI
- No native viewed sync: tooltip "Saved in prr only".
- Suggestion button on Bitbucket inserts a fenced block labelled "Suggested change" (7.3), with no "apply" action.
- Reopen hidden; merge queue switch hidden; update branch hidden.
- "Open on Bitbucket" (`f`) uses the PR `links.html.href`.

## 7. Write actions and Bitbucket API mapping

All paths are under `/repositories/{ws}/{repo}/pullrequests/{id}`. Every comment body ends with the disclosure note (decision 10, `core/src/disclosure.rs`). Every action writes `action_log` with `forge = bitbucket`.

| Action | Bitbucket call | Notes |
| --- | --- | --- |
| PR comment | POST `/comments` `{content:{raw}}` | |
| Line comment | POST `/comments` `{content, inline:{path, to}}` (right) or `{path, from}` (left) | |
| Range comment | adds `start_to` / `start_from` | same hunk rule as M3 |
| File comment | POST `/comments` `{content, inline:{path}}` if the token check accepts it; else first line of the file with body prefixed "(file) " (parity table) | `caps.fileComments` |
| Reply | POST `/comments` `{content, parent:{id}}` | also on PR-level comments: native reply threads (decision 96, `caps.prCommentReplies`) |
| Edit / delete comment | PUT / DELETE `/comments/{cid}` | |
| Resolve / unresolve | POST / DELETE `/comments/{root}/resolve` | thread id = root comment id |
| Approve | POST `/approve` | then the verdict note comment (decision 11) |
| Request changes | POST `/request-changes` | verdict note comment when there is no summary text (decision 24); with text, see 7.1 |
| Withdraw approval / changes | DELETE `/approve` / DELETE `/request-changes` | shown when my participant state is approved / changes requested |
| Decline (close) | POST `/decline` | reopen hidden |
| Merge | POST `/merge?async=true` `{merge_strategy, close_source_branch, message}`; 202 → poll `Location` (`/merge/task-status/{tid}`) every 2 s up to 2 min | head re-check first (7.4) |
| Merge options | PR `destination.branch.merge_strategies`, `default_merge_strategy`; blockers from state, draft, conflicts, failing statuses (warning), open tasks (warning) | |
| Draft PR toggle, edit title / description | (PUT PR) | not built: M3 did not ship them for GitHub either, so parity does not need them |
| Tasks | GET / POST `/tasks` `{content:{raw}, comment:{id}?}`; PUT `/tasks/{tid}` `{state: RESOLVED / UNRESOLVED}` or `{content}`; DELETE `/tasks/{tid}` | no disclosure note on tasks (decision 99) |
| Viewed | local only (6.3) | |
| Tags | local only (both forges) | |

### 7.1 Sequenced submit (server `write.rs`, Bitbucket path)
Order as `confirm.html`: (1) each draft line / file comment, (2) summary as a PR comment if not empty, (3) verdict call (approve / request changes), (4) verdict note "Posted with prr · AI-assisted review" as a short PR comment for approve always (decision 11, mockup shows it next to a summary) and for request changes without summary (decision 24).
- Uses the M3 claim and lease, stale-draft and head checks. Before step 1 and before step 3 the server calls `head_sha`; a moved head stops with the M3 stale banner.
- Each draft row goes `draft → posting → posted (remote_id)` or `failed (error)`. The summary, verdict and note are rows of a new table `submit_step (pr_key, run_id, kind, state, remote_id, error)` so a retry knows what is done.
- On failure: stop, return `{posted: n, failedAt: step, error}`. Retry starts at the first not-posted step.
- No duplicates: a step in `posting` state at retry (crash or timeout) is checked first: fetch my comments since the run started and match on body hash and anchor; found → mark posted.
- On success: drafts posted, `last_reviewed_head_sha` set (decision 87), audit rows per step plus one summary row.

### 7.2 File comment fallback
If path-only `inline` is refused (400) at runtime, the adapter retries once on line 1 of the new side with "(file) " prefix and sets a per-session flag so later file comments go straight to the fallback.

### 7.3 Suggestions on Bitbucket
Body: `**Suggested change**` newline, then a fenced block with the language of the file, then the disclosure note. The M3 suggestion editor is reused; only the serializer differs (`caps.suggestions`).

### 7.4 Merge head guard
Bitbucket merge has no expected-head parameter. Right before POST `/merge` the server calls `head_sha`; if it differs from `expected_head_sha` the merge is refused with the M3 "head moved" error. The small race window is accepted and written in a code comment.

## 8. Local tags (both forges)
Table `pr_tag (pr_key, tag, created_at, PRIMARY KEY (pr_key, tag))`. Tag text: 1-32 chars, trimmed, case kept, compared case-insensitively. API: `GET /api/tags` (all tags with counts), `PUT /api/prs/:key/tags` `{tags: []}`. `PrSummary.localTags` filled from the table on every inbox read. Inbox filter "tag" (multi-select): server accepts `tag` (repeatable) on the inbox query.

Manage (decision 106): `PATCH /api/tags/:tag` `{name}` renames the tag on every PR (match case-insensitive; a case-only change of the same tag is allowed; 409 `tag_exists` when the new name is another existing tag; 400 on an invalid name; 404 unknown). `DELETE /api/tags/:tag` removes it from every PR (200; 404 unknown). One transaction each; the reply carries the number of PRs touched.

UI, built as `docs/designs/tags.html` (decision 101) with existing components and tokens:
- Inbox rows: local tag chips after the native labels, overflow chip as the legend shows.
- `l` on the current inbox row (or the selection: mixed state) opens the tag popover: filter-or-create input, list with counts, states create / exists (case-insensitive) / too long (32) / empty / mixed. Changes apply at once, no Save button.
- Review header: one extra tag row with chips and "+ Tag" opening the same popover; `l` works on every review tab.
- Inbox filter "Tag" (multi-select) in the Toolbar, and the sidebar as frame 1 shows.
- Manage (section 4 of the mockup): a popover row shows "⋯" on hover or when current, `→` opens the same menu: Rename (inline edit, error when the name exists) and Delete (inline confirm with the PR count).

## 9. Tasks
UI, built as variant B of `docs/designs/review-tasks.html` (decision 102; variant A is not built), only when `caps.tasks`: a fifth review tab "Tasks" with the open count as badge; tab header with open / resolved chips and "New task `g t`"; new-task form; rows open first, each with "On comment" (quote + link to the comment) or "On the PR"; resolve / reopen (`⇧X`), edit (`e`, save `⌘⏎`), delete; empty state; task states as the mockup's "Task states" section. "Create task" in the comment actions (pre-linked) and on the PR. `g t` (decision 105) opens the new-task form on the Tasks tab, pre-linked when a comment is focused. The Conversation timeline shows task events (created, resolved) built from `PrDetail.tasks`. No disclosure note (decision 99). Data: `PrDetail.tasks`, routes `POST /api/prs/:key/tasks`, `PATCH /api/prs/:key/tasks/:id` (`state` or `body`), `DELETE /api/prs/:key/tasks/:id`. Audit row per action. Web API client functions and hooks (optimistic update, rollback on error) are built now so the UI only adds components.

## 10. Tests (no live credentials)

| Layer | How |
| --- | --- |
| Client (`prr-bitbucket` unit) | `httpmock`: Basic header, paging by `next`, pagelen fallback on 400, redirect following, 555, 429 text body with and without `Retry-After`, `NearLimit`, token bucket refill (fake `Clock`, same trait as GitHub) |
| Testkit | `FakeBitbucket` (`crates/testkit/src/bitbucket/`), on `httpmock`, mirrors `FakeGitHub`: canned tokens (valid, invalid, read-only), `/user`, `/user/workspaces`, repos, PR lists with `q` and `fields` matched loosely, workspace PRs, PR detail, diffstat pages, per-file diffs, comments, tasks, statuses, writes with in-memory state (comments, resolve, approve, tasks, decline, merge task-status), a switch to fail the Nth write (resume tests), a 555 file, a 429 mode. Bin `fake-bitbucket` for e2e. `start_on(port)` as GitHub |
| Fixtures | `crates/testkit/fixtures/bitbucket/`: shapes built from the swagger and the spike's observed keys (comment keys, task keys, `inline` shapes `{to}`, `{from}`, `{from,to}`, `from: null`, `resolution` absent and null, short commit hashes). Synthetic data only, workspace `prr-sandbox`. When the live check runs, real recordings (scrubbed) replace or extend them |
| Contract (`crates/bitbucket/tests/contract.rs`) | adapter against `FakeBitbucket`: mapping of 6.1, sections of 5.4, lazy files, outdated rule, viewed reset, every write of section 7, sequenced submit and resume, merge async poll, head guard, caps |
| Server integration | both forges connected at once; per-forge routes; budget banners; tags and tasks routes; audit rows; token never in bodies or logs |
| Web (Vitest, stubbed `fetch`) | caps gating table (each cap off hides its control), Bitbucket submit dialog post order and counts, retry after partial failure, merge strategies list, tasks list and actions, tag editor and filter, lazy diff loading and 555 notice |
| e2e (Playwright) | app started with `fake-github` and `fake-bitbucket`: connect Bitbucket, pick repos, inbox shows both forges, open a Bitbucket PR, comment, draft batch submit with one forced failure then Retry, merge, resolve a task on the Tasks tab; screenshots Raycast light and dark |
| Live (manual, not CI) | `crates/cli/src/live.rs` gains read-only Bitbucket probes behind `PRR_LIVE_BITBUCKET_EMAIL` + `PRR_LIVE_BITBUCKET_TOKEN` + `PRR_LIVE_BITBUCKET_REPO`; the write checks of the spike's re-check list run by hand on a throwaway workspace after all milestones (decision 107) |

## 11. Decisions (were open choices Q1-Q7)
| Q | Decision | Effect |
| --- | --- | --- |
| Q1 | 94: build on fixtures; live Bitbucket check with a scoped token and throwaway workspace; timing replaced by 107 (after all milestones) | C18, step 0 is a later manual check, not a build step |
| Q2 | 95: one Bitbucket account | C1 |
| Q3 | 96: native reply threads on Bitbucket PR-level comments; GitHub as decision 90 | 4.4 `prCommentReplies` Bitbucket true, section 7 reply row |
| Q4 | 97: tags UI gets a mockup round first | section 8, step 12 builds no tags UI |
| Q5 | 98: tasks UI gets a mockup round first | section 9, step 12 builds no tasks UI, step 14 e2e skips task resolve |
| Q6 | 99: no disclosure note on tasks | section 7 tasks row |
| Q7 | 100: one rate-budget chip per connected forge in the top bar | C5, step 11 |
| - | 101: tags mockup accepted, built as shown | C15, section 8, step 17 |
| - | 102: tasks get a fifth "Tasks" tab (variant B) | C14, section 9, step 16 |
| - | 103: `prr doctor` keeps FAIL on the row of a forge that is not connected, also when the other forge is connected | C2 |
| - | 104: when prr cannot check which files changed, a viewed file shows "changed since viewed" | C8, 6.3 |
| - | 105: new-task key `g t` | C14, section 9 |
| - | 106: rename and delete a local tag on all PRs is in M4 | C15, section 8, step 15 |
| - | 107: M4 merges on test data; the live Bitbucket check runs after all milestones | C18, step 0 |
| - | 108: `prr doctor` shows FAIL for every forge that is not connected, Bitbucket too (extends 103) | C2 |

## 12. Work breakdown

Each step ends with its own checks (`cargo clippy -p <crate> --all-targets -- -D warnings`, `cargo test -p <crate>`, `pnpm -C web typecheck && pnpm -C web test -- <files>`, `scripts/check-types.sh` when types change). Full suite in the last step. `[n]` = depends on step n.

| # | Step | Files | Tests |
| --- | --- | --- | --- |
| 0 | Live re-check after all milestones (decisions 94, 107; not part of the build): run the spike's 22 calls with Ian's token, save scrubbed fixtures, update caps table and spike | `docs/spikes/bitbucket-api.md`, `crates/testkit/fixtures/bitbucket/` | n/a |
| 1 | Generalise model and trait: 4.1, 4.2, 4.3 (incl. `&PrRef` on writes), caps move and new caps, GitHub adapter updated to the new signatures and caps, migration `V4__bitbucket.sql` (`file_viewed`, `pr_tag`, `submit_step`), regenerate types | `crates/core/src/model.rs`, `crates/core/migrations/V4__bitbucket.sql`, `crates/core/src/db.rs`, `crates/forge/src/lib.rs`, `crates/github/src/{adapter,write}.rs`, `crates/server/src/*.rs` (call sites), `web/src/generated/` | JSON shapes, migration up, GitHub tests still green |
| 2 [1] | `prr-bitbucket` client: auth, paging, pagelen table, redirects, budget, errors (5.1, 5.2) | `crates/bitbucket/{Cargo.toml,src/client.rs,src/wire.rs,src/lib.rs}`, `Cargo.toml` | client unit tests |
| 3 [1] | Testkit `FakeBitbucket`, fixtures, `fake-bitbucket` bin (section 10) | `crates/testkit/src/bitbucket/*`, `crates/testkit/src/bin/fake-bitbucket.rs`, `crates/testkit/fixtures/bitbucket/*` | testkit self-tests |
| 4 [1] | Server multi-forge: adapter map and factory, `connect_bitbucket` (5.3), routes `/api/accounts/:forge`, `/api/forges/:forge/repos`, watched repos per forge, caps on responses, forge-neutral banners | `crates/server/src/{state,lib,accounts,api,sync}.rs`, new `crates/server/src/factory.rs` | integration with a fake adapter |
| 5 [4] | CLI: `prr auth add bitbucket`, doctor checks, live probes | `crates/cli/src/{main,auth,doctor,live}.rs` | CLI unit tests, doctor output has no token |
| 6 [2,3] | Bitbucket adapter read: viewer, test_token, list_repos, inbox fan-out and sections (5.4), get_pr mapping (6.1), list_files, file_patch, compare, changed_paths, get_file, head_sha, tasks read, outdated (6.4) | `crates/bitbucket/src/{adapter,inbox,review,mapping,tasks}.rs` | contract tests (read) |
| 7 [4,6] | Sync loop per account, Bitbucket scheduler, repo cap, priorities, budget chip data | `crates/server/src/sync.rs`, `crates/server/src/inbox.rs` | sync tests with fake clock |
| 8 [6] | Bitbucket adapter writes: section 7 table, 7.2, 7.3, merge async | `crates/bitbucket/src/write.rs`, `tasks.rs` | contract tests (write) |
| 9 [4,6] | Server review routes for Bitbucket: lazy patch route + cache, local viewed (6.3), tags (8), tasks routes (9) | `crates/server/src/{review,write}.rs`, new `crates/server/src/tags.rs`, `crates/core/src/review.rs` | integration |
| 10 [8,9] | Server sequenced submit with resume and dedupe (7.1), merge head guard (7.4), decline, withdraw, audit | `crates/server/src/write.rs`, `crates/core/src/write.rs`, `crates/server/src/audit.rs` | integration incl. forced failure + retry, crash mid-step |
| 11 [4] | Web shell: Bitbucket logo in `ForgeLogo`, forge-aware copy, Connect card live + repos step, Settings accounts and repos per forge, inbox forge filter and Bitbucket section, budget chips, banners | `web/src/shell/*`, `web/src/pages/connect/*`, `web/src/pages/settings/*`, `web/src/pages/inbox/*`, `web/src/api/{client,hooks}.ts` | Vitest |
| 12 [9,11] | Web review read: caps gating everywhere (C16), lazy diff + 555 notice, local viewed tooltip, `prCommentReplies` reply on Bitbucket PR comments; API client + hooks for tags and tasks (no tags or tasks components: decisions 97, 98) | `web/src/pages/review/*`, `web/src/api/*`, `docs/designs/theming/hooks.md` | Vitest |
| 13 [10,12] | Web writes: Bitbucket submit dialog (`confirm.html`), partial failure + Retry, merge dialog strategies, decline, withdraw, suggestion as code block | `web/src/pages/review/{SubmitDialog,MergeDialog,MoreMenu,DraftTray,writeModel}.tsx` | Vitest |
| 14 [all] | e2e on both fakes, screenshots side by side, docs (plan caps table 4.3, risks 1-6 status, this spec status), full CI commands | `web/e2e/*`, `docs/plan.md`, `docs/specs/m4-spec.md` | all green |
| 15 | Tag rename and delete: core fns, routes, API client + hooks | `crates/core/src/review.rs`, `crates/server/src/tags.rs`, `web/src/api/tagsTasks.ts` | integration, Vitest |
| 16 | Tasks UI (section 9), `g t`, timeline events, e2e task resolve | `web/src/pages/review/*`, `web/src/keys/registry.ts`, `web/e2e/zbitbucket.spec.ts` | Vitest, e2e |
| 17 [15,16] | Tags UI (section 8): rows, popover, `l`, header row, filter, manage | `web/src/pages/inbox/*`, `web/src/pages/review/Header.tsx`, new tags components | Vitest |
| 18 [17] | App screenshots before / after, hooks doc, shortcuts help, full CI | `web/e2e/*`, `docs/designs/theming/hooks.md` | all green |

Parallel lanes:
- After 1: steps 2, 3, 4 and 11 run in parallel (11 only needs the API shapes of this spec and step 1 types).
- After 4: step 5 runs alongside everything else.
- After 2+3: step 6; then 7 and 8 and 9 in parallel (7 and 9 also need 4).
- 12 after 9 and 11; 10 after 8 and 9; 13 after 10 and 12; 14 last.
- Step 0 runs any time; its fixtures feed 3, 6 and 8 when they arrive.

Rough size: 15 steps (0-14), plan size L.
