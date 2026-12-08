# M2 spec: GitHub PR read

Status: ready to build. Date: 2026-12-09.
Sources (binding): `docs/plan.md` section 6 row M2 and the sections it relies on (2.3, 3.3, 4.3, 4.5, 4.6, 5, risks 17 and 19, "Still to verify"), `docs/decisions.md` (esp. 25, 31, 46, 69, 73, 84, 85, 86), `docs/spikes/diff-viewer.md`, `docs/spikes/github-api.md`, `spikes/github-api/{detail,viewed,files-page}.graphql`, `docs/specs/m1-spec.md` (conventions, module layout).
Every coder brief names this file and `docs/decisions.md`. Rules for every agent: create and change files only with the Read/Edit/Write tools, never via shell redirection, `sed`, heredocs or scripts; commands with long output go to the scratchpad; no live GitHub token (decision 86), fixtures only; a choice not covered here or in the decisions: stop and report `QUESTION:`.

## 1. Goal

From the inbox, `Enter` / `o` opens a PR in the review screen. The screen shows the header, four tabs (Overview, Files, Conversation, Checks), a file tree, a diff (`@pierre/diffs` behind our own `DiffView`, split and unified, highlighted, virtualized), native GitHub viewed state, existing threads inline and in the Conversation tab (outdated ones with their original position), checks, hidden noise, and an interdiff "since my review". Metric events are recorded locally from now on.

## 2. Acceptance criteria

| # | Criterion | Source |
| --- | --- | --- |
| B1 | `Enter` / `o` on an inbox row (and click on the row title) open `/pr/<encoded prKey>`; `b` and the Inbox nav go back with focus kept on that row. Decision 73 ends here | 3.2, 3.3, decision 73 |
| B2 | Header: real GitHub logo, repo, `#id`, title, state and draft badge, branches `head → base`, author + age, `+/−` and file count, CI summary, mergeability line (from `mergeable`, `mergeStateStatus`, `reviewDecision`), reviewers with their state | 2.3, 3.3 |
| B3 | Tabs Overview, Files (with file count), Conversation (with count), Checks; keys `1`-`4`; tab kept in the URL (`?tab=`); Files is the default tab (the plan's "main work area") | 3.3 |
| B4 | Overview: description rendered as sanitized markdown (no raw HTML), linked issues (`closingIssuesReferences`). AI summary, intent check and risk reasons are empty boxes (rule 85, M5/M6) | 2.3, 3.3, decision 85 |
| B5 | File tree: grouped by folder; each file: status letter (A/M/D/R), name, `+/−`, viewed check, thread count; current file marked; "Type to filter" (`t`); hidden-noise notice at the bottom ("N generated and lock files hidden (M files in total)" + Show). Group-by-concern shown disabled (rule 85, M5) | 3.3 |
| B6 | Diff: one file at a time (default) or continuous scroll (toggle, saved); unified / split (`u`, saved); syntax highlighting; word-level marks; virtualized (a 5,000-line file keeps under 200 row elements in the DOM); file header with status, path, `+/−`, "File n of m"; hunk position "Hunk n/m" and `j` / `k`; `Shift+J` / `Shift+K` next / previous file | 2.3, 3.3, risk 17 |
| B7 | `DiffView` is our own component (`web/src/diff/`); nothing outside it imports `@pierre/diffs`. Shiki trimmed with the Vite aliases of the spike. Theming reaches inside the shadow root (section 6.3) | risk 17, decisions 31, 69 |
| B8 | Native viewed (GitHub): viewed check per file in the tree, "Viewed n of m" progress, `v` marks the current file viewed and jumps to the next unviewed file; clicking the check toggles. Uses `markFileAsViewed` / `unmarkFileAsViewed`. A file GitHub reports as `DISMISSED` (changed since viewed) shows as not viewed with the note "changed since viewed" | 2.3, 4.3 caps.viewedFiles |
| B9 | Hide noise (`h`, default on): lockfiles, vendored and generated paths (list in 5.4), pure renames (renamed, 0 changes), and, while whitespace is hidden, whitespace-only files go to the collapsed noise group; one click (Show, or `h`) reveals them | 2.3 |
| B10 | Whitespace (`w`, default: shown): when hidden, change blocks whose lines differ only in whitespace render as context (client-side, 6.4) | 2.3, 3.3 |
| B11 | Interdiff (`i`): range "All" / "Since my review at abc1234". Base sha = the viewer's latest submitted review commit on GitHub, else `pr_local.last_reviewed_head_sha` (M2 only reads it; it is written on review submit in the write milestone, decision 87). Uses the compare API. Disabled with a tooltip when there is no earlier review or it equals the head. Notice when the compare status is not `ahead` (force-push or base merge: "changes may include commits from the base branch") | 2.3, 3.3, plan 8 parity row |
| B12 | Threads: shown inline at their line and side (annotations), with author, time, body (sanitized markdown), replies, state (open / resolved); resolved threads collapsed. Outdated threads (no current line) are listed above the file's diff with "outdated · originally line N". Reply / Resolve buttons shown disabled (M3, rule 85) | 2.3, 3.3 |
| B13 | Conversation tab: timeline in time order of description, commits, reviews (with state), PR comments, threads (resolved collapsed, outdated marked). Reply / resolve / edit / delete disabled (M3) | 3.3 |
| B14 | Checks tab: checks and statuses of the head commit with state, required flag, duration, link out; failing first, then pending, then passing; summary counts. Test-evidence block: changed source files vs changed test files (path rule in 5.4), "no test changes" warning when source changed and no test did | 2.3, 3.3 |
| B15 | Large diffs (risk 19): files list paged up to 3,000; "N of M files shown" when `changedFiles` is larger; a file with `patch == null && changes > 0 && !binary` shows "Diff too large to show here" + Open on GitHub; binary files show a notice | 4.5, risk 19 |
| B16 | Open PR polling: detail every 20 s while the screen is open (P1, plan 4.5); files refetch only when the head sha changes. A new head shows a small "updated" notice | 4.5 |
| B17 | Metric events (local only, decision 21): `open` when the screen opens, `focus` with `visibleMs` (visible + focused time, flushed on hide, leave and every 60 s), `fileView` when a file is marked viewed. Stored in `metric_event` | plan 6 line 872, 4.6 |
| B18 | Later UI per rule 85: Approve, Request changes, Merge, More (disabled); findings rail as a collapsible empty box ("AI review comes in a later version") with Start AI review disabled; draft tray with "Drafts 0" and Submit disabled; risk chip, AI status chip and queue position / Prev / Next disabled or empty; mode chip "API only" static; Expand context and full-file view not built (no milestone in the plan names them; shown nowhere) | decision 85 |
| B19 | Keys (3.3) with M2 meaning work: `j` `k` `Shift+J` `Shift+K` `b` `1`-`4` `v` `i` `u` `w` `h` `t` `f` (open on GitHub) `Esc`. All other 3.3 keys are listed in the overlay as "later" and do nothing. Shortcut overlay gets a "PR review" group; keys do not fire while typing | 3.3, 2.7 |
| B20 | States: loading skeleton, error with Retry (and the M1 banners for token-invalid, rate-limited, offline, SSO), PR not found, empty PR (0 files), all files hidden as noise | 3.14, `states.html` |
| B21 | Every element has a `data-prr` hook named as in the mockups (`review.*`); new hooks are added to `docs/designs/theming/hooks.md` | decision 31 |
| B22 | "`@pierre/diffs` on real diffs" is run and written into `docs/spikes/diff-viewer.md` (wide lines, renames, lockfile, binary, split view, many annotations, unlisted language, 5,000-line file) | plan 6 "Still to verify", decision 84 |

## 3. Out of scope for M2

Any write except mark viewed: comments, replies, resolve, drafts, submit, approve, merge (M3). Bitbucket (M4). AI findings, summary, chat (M5). Risk, queue, guided order (M6). Bulk (M7). Checkout (M8). Metrics screen (M9). Also not built: moved-code detection, pick any commit range, semantic diff, expand context, full-file view (2.3 items not named in the M2 row).

## 4. Module layout (additions)

| Path | Adds |
| --- | --- |
| `crates/core/src/model.rs` (or a new `review.rs` re-exported) | review model types of 5.1 (ts-rs, camelCase) |
| `crates/core/src/noise.rs` | noise and test-file path rules (5.4) |
| `crates/core/migrations/V2__review.sql` (next to V1) | `metric_event` |
| `crates/forge/src/lib.rs` | trait methods of 5.2 |
| `crates/github/src/queries/pr_detail.graphql`, `set_viewed.graphql` | GraphQL from the spike, extended (5.3) |
| `crates/github/src/review.rs` | detail, files, compare, viewed + mapping |
| `crates/server/src/review.rs`, `metrics.rs` | routes of 5.5 |
| `crates/testkit/fixtures/review/` | fixtures (5.6) |
| `web/src/diff/` | `DiffView`, theme bridge, whitespace transform, Shiki trim files |
| `web/src/pages/review/` | review screen, tabs, tree, panels |

## 5. Server design

### 5.1 Model (all `#[ts(export)]`, camelCase on the wire, forge ids are strings)
- `PrDetail`: `summary: PrSummary`, `nodeId`, `body` (markdown), `headRef`, `baseRef`, `headSha`, `baseSha`, `mergeable: Mergeable` (`mergeable` / `conflicting` / `unknown`), `mergeState: String` (GitHub `mergeStateStatus` lowercased), `reviewDecision` (existing enum, optional), `reviewers: Vec<Reviewer>` (`login`, `isBot`, `state`: `requested` / `approved` / `changesRequested` / `commented` / `dismissed`, `isMe`), `commits: Vec<CommitInfo>` (`oid`, `headline`, `author`, `committedAt`), `reviews: Vec<ReviewInfo>` (`id`, `author`, `state`, `body`, `submittedAt`, `commitOid`), `comments: Vec<Comment>` (PR-level), `threads: Vec<Thread>`, `checks: Vec<Check>`, `linkedIssues: Vec<LinkedIssue>` (`number`, `title`, `url`, `state`), `myLastReviewSha: Option<String>`, `changedFiles: u32`, `url`, `viewer: String`.
- `Thread`: `id`, `path`, `line: Option<u32>`, `startLine`, `originalLine`, `originalStartLine`, `side: DiffSide` (`left` / `right`), `outdated`, `resolved`, `comments: Vec<Comment>`.
- `Comment`: `id`, `author: Author`, `body`, `createdAt`, `editedAt: Option`, `isMine`, `hasDisclosure` (body contains "Posted with prr"), `url`.
- `Check`: `name`, `kind` (`checkRun` / `status`), `state: CheckState` (`pass` / `fail` / `pending` / `skipped` / `neutral`), `required`, `url: Option`, `startedAt`, `completedAt`, `workflow: Option<String>`.
- `FileDiff`: `path`, `oldPath: Option`, `status: FileStatus` (`added` / `modified` / `removed` / `renamed` / `copied` / `changed`), `additions`, `deletions`, `patch: Option<String>`, `binary`, `truncated` (rule of 4.5), `noise: Option<NoiseKind>` (`lockfile` / `vendored` / `generated` / `rename`), `isTest`, `viewed: ViewedState` (`viewed` / `unviewed` / `dismissed`), `blobSha: Option`.
- `FilesResponse`: `files`, `changedFiles` (total from the PR), `shown` (count returned), `headSha`, `range: DiffRange` (`kind`: `all` / `sinceReview`, `fromSha: Option`, `compareStatus: Option<String>`).
- `MetricEventIn`: `prKey`, `kind` (`open` / `focus` / `fileView`), `visibleMs: Option<u64>` (typed `number`), `path: Option`, `at` (RFC 3339).
- `Settings` gains `diffLayout` (`unified` / `split`, default unified), `diffContinuous` (bool, default false), `hideNoise` (bool, default true), `hideWhitespace` (bool, default false). Old settings JSON without them still loads (serde defaults).

### 5.2 Forge trait (additions to `ForgeAdapter`)
`get_pr(&PrRef) -> ForgeResult<PrDetail>`, `list_files(&PrRef, head_sha) -> ForgeResult<Vec<FileDiff>>` (viewed and noise filled), `compare(&PrRef, from_sha, to_sha) -> ForgeResult<(Vec<FileDiff>, String /*status*/)>`, `set_viewed(&PrRef, pr_node_id, path, viewed: bool) -> ForgeResult<ViewedState>`. Caps stay as they are (`viewed_files: true` on GitHub).

### 5.3 GitHub
- Detail: one GraphQL query `PrDetail` (op name used by testkit matching), from `spikes/github-api/detail.graphql` plus: `url`, `closingIssuesReferences(first: 10) { nodes { number title url state } }`, `latestReviews(first: 50) { nodes { author { login } state commit { oid } submittedAt } }`, reviews with `commit { oid }`, `comments(first: 100)` (PR-level, `url`, `author { login __typename }`), `commits(first: 100)` (oid, messageHeadline, committedDate, author name/user login) plus the existing `commits(last: 1)` rollup (alias it), thread fields `originalStartLine`, comment `url`, CheckRun `startedAt completedAt checkSuite { workflowRun { workflow { name } } }`, `viewer { login }` at the top, `rateLimit` (budget updated as in M1). Paging: `reviewThreads` and `files` (viewed state) paged by cursor until done; others take the first page (note it in code).
- Viewed state: from GraphQL `files { path viewerViewedState }` (paged), merged into the REST list by path.
- Files: REST `GET /repos/{o}/{r}/pulls/{n}/files?per_page=100&page=N` until a short page or 30 pages (3,000). `binary` = no `patch` and `changes == 0` or status not `renamed`-only and GitHub omits patch for a binary; `truncated` = `patch == null && changes > 0`. Do not use `.diff`.
- Compare: `GET /repos/{o}/{r}/compare/{from}...{to}` → `files` (same mapping, viewed = `unviewed`), `status`. 404 on an unknown sha → `ForgeError::NotFound` (UI: "Your review commit no longer exists; showing all changes" and falls back to All).
- Viewed write: `markFileAsViewed` / `unmarkFileAsViewed` (GraphQL, `pullRequestId` = node id), result state read back.
- Mapping: CheckRun `status != COMPLETED` → pending; conclusion `SUCCESS` pass, `FAILURE` / `TIMED_OUT` / `CANCELLED` / `ACTION_REQUIRED` / `STARTUP_FAILURE` fail, `SKIPPED` skipped, `NEUTRAL` / `STALE` neutral. StatusContext `SUCCESS` pass, `FAILURE` / `ERROR` fail, `PENDING` / `EXPECTED` pending. Reviewer state: requested reviewers that have no review → `requested`; else latest review state.
- Errors and budget exactly as M1 (`execute`).

### 5.4 Noise and tests (core, pure functions, unit-tested)
- Lockfiles (basename): `Cargo.lock`, `package-lock.json`, `npm-shrinkwrap.json`, `pnpm-lock.yaml`, `yarn.lock`, `bun.lockb`, `bun.lock`, `Gemfile.lock`, `poetry.lock`, `Pipfile.lock`, `uv.lock`, `composer.lock`, `go.sum`, `flake.lock`, `mix.lock`, `Podfile.lock`, `pubspec.lock`, `packages.lock.json`.
- Vendored (any path segment): `vendor/`, `vendors/`, `third_party/`, `third-party/`, `node_modules/`.
- Generated: `*.min.js`, `*.min.css`, `*.map`, `*.pb.go`, `*_pb2.py`, `*.pb.h`, `*.pb.cc`, `*.generated.*`, `*.g.dart`, `*.designer.cs`, any segment `__generated__/` or `generated/`, and `web/src/generated/`-style paths are covered by that rule.
- Rename: status renamed and `additions + deletions == 0`.
- Test files: segment `test/`, `tests/`, `__tests__/`, `spec/`, `e2e/`, or basename matching `*_test.*`, `*.test.*`, `*.spec.*`, `test_*.py`, `*Test.java`, `*Tests.cs`.
- The default list is a constant in M2 (editable in Settings later; not in M2).

### 5.5 HTTP API (additions; all `/api/*` behind the M1 guard)
| Method | Path | Does |
| --- | --- | --- |
| GET | `/api/prs/:key` | `PrDetail` (fresh GraphQL each call; P1). Sets `pr_local.last_opened_at`. 404 when the key is unknown to the account / repo |
| GET | `/api/prs/:key/files?range=all\|sinceReview` | `FilesResponse`. In-memory cache per `(key, headSha, range)` (small LRU, 32 entries) |
| PUT | `/api/prs/:key/viewed` | body `{path, viewed}` → `{path, viewed: ViewedState}`; updates the cache entry |
| POST | `/api/metrics/events` | body `{events: MetricEventIn[]}` (max 100) → 204; stored in `metric_event` |
`:key` is the M1 `pr_key` (`github:<host>/<owner>/<repo>#<n>`), URL-encoded; the server parses it back to a `PrRef` and uses the account's adapter.

### 5.6 DB (migration V2)
`metric_event (id INTEGER PRIMARY KEY, pr_key TEXT NOT NULL, kind TEXT NOT NULL, visible_ms INTEGER, path TEXT, at TEXT NOT NULL)`, index on `(pr_key, at)`. No other tables (GitHub viewed is native; `file_viewed` comes with M4).

### 5.7 Testkit
- Fixture PR `ianwijma/prr-sandbox#1` (already in the inbox fixtures) gets: detail JSON (op `PrDetail`), files pages, a compare response from a "my review" sha to head, viewed mutation responses. Content is **real**: patches taken from this repository's own git history (pick commits that give: a wide-line markdown change, a Rust change, a TS/TSX change, a rename with and without changes, `Cargo.lock` / `pnpm-lock.yaml` change, a file under `web/src/generated/`, a binary (PNG, no patch), a whitespace-only change). Plus: 2 open threads (one multi-line), 1 resolved, 1 outdated (line null, originalLine set); 2 reviews (one by the viewer at an older commit = interdiff base); 3 PR comments; checks: 1 failing required CheckRun, 1 pending, 3 passing, 1 skipped, 1 StatusContext; 1 linked issue.
- Fixture PR `ianwijma/prr-sandbox#2`: a generated 5,000-line single-file patch (built in Rust at mount time, not committed as a file), one thread at line 4,000, plus a truncated file (`patch` absent, `changes` 4,000) and `changedFiles` 3,200 with 3 files returned (for "N of M shown").
- Mounted by `FakeGitHub::start` (so the `fake-github` bin and e2e get them): GraphQL by op name (`PrDetail`, `MarkViewed`, `UnmarkViewed`), REST files and compare paths. Viewed mutations flip an in-memory state so a second detail call reflects it (httpmock cannot hold state: use a custom handler or two mocks with `delete` + remount; coder's choice, keep it simple).

## 6. UI design

### 6.1 Screens and mockups
| Tab | Mockup | M2 content |
| --- | --- | --- |
| Files | `review.html` | header, tabs, tree, toolbar, file header, diff with threads, findings rail empty box, draft tray (rule 85), hint bar |
| Overview | `review-overview.html` | description, linked issue; AI summary, intent, risk as empty boxes |
| Conversation | `review-conversation.html` | timeline of B13 |
| Checks | `review-checks.html` | checks table + summary, test evidence |
States from `states.html`. Top bar and status bar as M1 (decision 58); queue chip and Prev / Next disabled.

### 6.2 `DiffView` (`web/src/diff/DiffView.tsx`)
- Props (ours, no library types leak): `files: DiffFile[]` (path, patch text, status, lang hint), `layout`, `continuous`, `currentPath`, `annotations: {path, side, line, node}[]`, `onVisibleFileChange`, ref API `{scrollToHunk(i), scrollToFile(path), hunkCount(path)}`.
- Built on `CodeView` from `@pierre/diffs/react` with `parsePatchFiles` (virtualized; one item in single-file mode, all items in continuous mode). `lineDiffType: 'word'`, `overflow: 'scroll'`, `diffStyle` from layout. Threads via `lineAnnotations` / `renderAnnotation` (React nodes in light DOM, so thread hooks and theme rules apply as normal).
- Shiki trim: copy `spikes/diff-viewer/src/trim/*` and the `TRIM` aliases from `spikes/diff-viewer/vite.config.ts` into `web/` (always on). Unlisted languages render as plain text (catch `resolveLanguage` errors).
- Pin `@pierre/diffs` `1.7.3`, `shiki` and `@pierre/theme` to the versions the spike used. License check script must pass.

### 6.3 Theming inside the shadow root
`@pierre/diffs` always renders rows in a shadow root, so light-DOM theme selectors cannot reach them. Custom properties do inherit into it. The bridge (`web/src/diff/themeBridge.ts`), passed as `unsafeCSS`:
1. A `prr` Shiki theme whose token colours are CSS variables (`var(--syn-kw)`, `var(--syn-str)`, `var(--syn-fn)`, `var(--syn-cm)`, default `var(--text)`), registered in the trimmed themes module, so syntax colours follow the active theme and mode with no re-highlight.
2. A base sheet that maps the library's row and gutter attributes (`data-line-type="change-addition|change-deletion|context|context-expanded"`, `data-gutter`, `data-column-number`, `data-separator`, `data-diff-span`, selected lines) onto the same tokens `web/src/theme/base.css` uses for `[data-prr$="diff.line"]` (`--diff-add`, `--diff-del`, `--diff-hunk`, `--gutter`, `--gutter-text`, `--gutter-text-on-tint`, `--gutter-add`, `--gutter-del`, `--ok`, `--bad`, `--diff-sel*`, `--mono`), with the mockup metrics (12px mono, line-height 1.55, gutter widths of `prr.css` `.dl`).
3. A translator: reads the active theme stylesheet (`#prr-theme`, same origin) and rewrites the rules whose selectors use the diff vocabulary (`[data-prr$="diff.line"]` + `[data-kind=add|del|hunk|context]`, `[data-current]`, `[data-selected]`, `diff.line.old-number|new-number|sign|code`, `[data-ui="gutter"]`, `[data-ui="syn"][data-syn=…]`, `diff.mark`) into the library's attributes; rules it cannot translate are dropped. Re-run on theme and mode change. Unit-tested against every distinct diff selector in the 11 built-in themes (each translates or is listed as a known drop).
`docs/designs/theming/hooks.md` and `THEMING.md` get a short note: diff rows are themed through these hooks and tokens; the bridge translates them.

### 6.4 Whitespace transform (`web/src/diff/whitespace.ts`, pure)
Per hunk: a run of `-` lines followed directly by a run of `+` lines of equal length whose texts are pairwise equal after removing all whitespace becomes context lines (new text); hunk header counts recomputed. A file with no changes left is whitespace-only (goes to noise while hidden). Unit tests.

### 6.5 Data flow
TanStack Query: `["pr", key]` (detail, `refetchInterval` 20 s while mounted, paused when the document is hidden), `["prFiles", key, headSha, range]`. Viewed toggle: optimistic update, rollback on error. Settings via the M1 settings API. SSE banners as M1.

### 6.6 Keys
Registry gets scope `review` with the keys of B19 (live) and the rest of plan 3.3 as `later`. Inbox `Enter` / `o` become live. The overlay shows Global, Inbox, PR review.

### 6.7 Metrics
`web/src/metrics/useMetrics.ts`: batches events, `POST /api/metrics/events`, uses `navigator.sendBeacon`-free `fetch(keepalive)` on leave. Visible time counts only while `document.visibilityState === "visible"` and the window has focus.

## 7. Tasks

Each task ends with only its affected checks (`cargo clippy -p <crate> --all-targets -- -D warnings`, `cargo test -p <crate>`, `pnpm -C web typecheck && pnpm -C web test -- <files>`); the full suite runs once at the end (T6).

| # | Task | Tests |
| --- | --- | --- |
| T1 | Model types (5.1), trait methods (5.2, GitHub adapter stubs `todo!()`-free: return `ForgeError::Http` "not built" until T2), settings fields, regenerate `web/src/generated/` | JSON shape tests; settings without new fields load; `scripts/check-types.sh` clean |
| T2 [T1] | GitHub: queries, detail / files / compare / viewed, mapping, noise + test rules (5.4); testkit fixtures and mounts (5.7) | contract tests on testkit: detail mapping (threads incl. outdated, reviewers, checks states, myLastReviewSha), files paging and 3,000 cap, truncated + binary flags, noise kinds, compare + 404, viewed round trip, budget updated |
| T3 [T2] | Server routes 5.5, cache, migration V2, metrics insert, `last_opened_at` | integration: detail, files all / sinceReview, viewed PUT reflects in next files call, metrics stored, 403 without cookie, bad key 404, token never in bodies |
| T4 [T1] | Web: `DiffView` + Shiki trim + theme bridge + whitespace transform; review screen, tabs, tree, panels, states, keys, metrics hook, inbox `Enter` / `o`, hooks.md | Vitest with mocked API: open from inbox, tree groups and counts, noise hidden / shown, whitespace transform, viewed toggle and `v` jump, interdiff toggle disabled without review, outdated thread listed, checks order, keys `1`-`4` `u` `w` `h` `i`, later keys inert, theme-bridge translation table, DOM-walk hook test (outside the shadow root) |
| T5 [T3,T4] | Playwright: open PR from inbox, files render (pierce the shadow root), split toggle, viewed, interdiff, threads, conversation, checks, large-file virtualization (< 200 rows), no console errors; extend `shots.spec.ts` and `compare.spec.ts` with `review`, `review-overview`, `review-conversation`, `review-checks` (Raycast light and dark for `review`); spike write-up (B22) | e2e green |
| T6 | Full checks (CI commands), screenshots side by side, commits | all green |

## 8. End-to-end verification
1. `pnpm -C web build && cargo build -p prr-cli`; start with the fake GitHub; open the inbox, `Enter` on sandbox #1.
2. Files tab: tree by folder, lockfile / generated / rename / binary in the noise group, `h` reveals; diff highlighted in Raycast light and dark; `u` split; `w` hides the whitespace-only change; `i` shows only the interdiff files; `v` marks viewed and moves on; reload keeps viewed (fake state).
3. Threads inline at the right lines; outdated thread above the diff; resolved collapsed.
4. Conversation, Checks, Overview tabs match their mockups in layout (side-by-side images).
5. Sandbox #2: 5,000-line file scrolls smoothly, under 200 rows in the DOM; "3 of 3,200 files shown"; truncated file notice.
6. `metric_event` has `open`, `focus` and `fileView` rows after the run.
7. Theme switch to Linear and back: diff colours follow without reload.
