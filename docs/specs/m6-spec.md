# M6 spec: Speed features

Status: **in build; Q1-Q4 decided by decisions 141-146 (section 9); round 2 in section 10.** Date: 2026-12-10.
Sources (binding): `docs/decisions.md` (esp. 14, 27, 31, 39, 52, 54, 85, 109, 112, 123, 138, 140, 141-146; they win over anything here), `docs/plan.md` section 6 row M6 and 2.2, 2.3, 2.5, 3.2, 3.3, 3.4, 3.10, 3.13, 4.5, 4.6, 4.7 ("Verify pass"); mockups `docs/designs/inbox.html`, `review.html`, `review-overview.html`, `confirm.html`, `settings-ai.html`, `settings-repos.html`, `settings-review.html`, `ai-jobs.html`; hooks in `docs/designs/theming/hooks.md`; `docs/specs/m5-spec.md` (conventions, engine layer).
Every coder brief names this file and `docs/decisions.md`. Rules for every agent: create and change files only with the Read/Edit/Write tools, never via shell redirection, `sed`, heredocs or scripts; commands with long output go to the scratchpad; run only the affected tests, one at a time; CI uses fake CLIs only (decision 49); a choice not covered here or in the decisions: stop and report `QUESTION:`. No new or changed DB/storage schema without Ian's answer (section 9).

## 1. Goal

The inbox is ranked by risk and age (replaces newest-first, decision 54), every row shows a risk tier with reasons, `Space` opens the best next PR and the review screen walks a queue (`n` / `Shift+N`, "3 of 23 in queue"). A user-started AI review is followed by a verify run that re-checks each finding; rejected findings hide. The submit dialog's "Draft with AI" drafts the review summary from drafts and accepted findings. Guided file order and the intent check wait on Q4.

## 2. Acceptance criteria

| # | Criterion | Source |
| --- | --- | --- |
| A1 | Risk score: pure function in `prr-core`, score + tier Low / Medium / High + reasons (kind, label). Factors: size, file count, CI failing, sensitive paths (decision 52 default list), no test changes. New author: Q1 | 2.2, 3.3 |
| A2 | Inbox rows carry `risk`; chip `High` / `Med` / `Low`, `—` when unknown (`inbox.html`), `data-risk` hook. Risk filter chip (`Risk ▾`: Low, Med, High). Sort menu: `Risk + age` (default), `Updated`, `Oldest waiting`, `Size`, `Repo` | 2.2, 3.2, decision 54 |
| A3 | Review header risk chip `High risk` with reasons in `title`; Overview card "Why it is high risk" (`review-overview.html`): rows Size, Sensitive path, Tests, CI | 3.3 |
| A4 | Next reviewable: inbox line `Next reviewable: <repo> #<id> · <Tier> risk` (hook `inbox.nextup`), `Space` opens it | 3.2 |
| A5 | Queue: opening a PR from the inbox freezes the current list as the queue; top bar shows `3 of 23 in queue`, `‹ Prev ⇧N`, `Next PR › n`; keys `n` / `Shift+N`; prefetch next 2 PRs (P2, 4.5) | 3.3, 4.5 |
| A6 | Verify pass: Settings > AI switch `Verify pass` (hint "A second run re-checks every finding.", default on). When on, a finished review with at least one finding enqueues one Verify run (same PR head, engine, model, priority). Verdict per finding valid / invalid / unsure into `ai_finding.verified` | 2.5, 4.7, `settings-ai.html` |
| A7 | Findings rail: `✓ verified` (valid), `unverified` (unsure), nothing (not checked). Invalid cards and inline findings hidden; line `N finding(s) rejected by verify pass · show` toggles them (hook `review.findings .rejected`). `Verified only` filter enabled. Jobs panel kind `Verify` | 3.3, 3.10 |
| A8 | Draft with AI (`confirm.html` submit dialog): button enabled; runs a DraftText job (engine = saved choice) over PR meta, my drafts and accepted findings; result fills the empty summary box, or is appended after a blank line when the box has text (never overwrites, like decision 123). Shows `Drafting…` while running; error inline. Never posted automatically | 2.5, 3.4 |
| A9 | Prompts never tell the AI the change is safe or bug-free; PR text fenced as untrusted (4.7) | 4.7 |
| A10 | Every new element has a `data-prr` hook listed in `hooks.md`; AI colour only on AI content | decision 31 |
| A11 | Guided file order (By concern / By folder) and intent check: wait on Q4 | 2.3, decision 112 |

## 3. Out of scope

Inbox preview pane (decision 74 stays; risk reasons show on the review screen and the chip title), group-by risk (no mockup), bulk and clusters (M7), checkout (M8), metrics (M9). Held until section 9 is answered: new-author factor and path factors for PRs not opened this session (Q1), editable sensitive paths (Q2), stored verify evidence (Q3), concern file groups and intent check (Q4).

## 4. Risk (A1-A3)

`crates/core/src/risk.rs` (export from `lib.rs`), ts-rs types:

```rust
pub enum RiskTier { Low, Medium, High }                       // serde lowercase
pub enum RiskReasonKind { Size, Files, Sensitive, Tests, Ci }  // serde lowercase
pub struct RiskReason { kind: RiskReasonKind, label: String }  // label e.g. "Large change: 599 lines"
pub struct Risk { score: u32, tier: RiskTier, reasons: Vec<RiskReason>, paths_known: bool }
pub struct RiskInput<'a> { additions: u64, deletions: u64, files_count: u64, ci_state: CiState,
                           paths: Option<&'a [String]>, sensitive: &'a [String] /* globs */ }
pub const DEFAULT_SENSITIVE: &[&str];   // decision 52: auth/permission code, CI/deploy config, migrations, secrets/env, lockfiles
pub fn assess(input: &RiskInput) -> Risk;
```

Points (constants in one table at the top of the file; reasons only for factors that add points):
| Factor | Points | Label |
| --- | --- | --- |
| lines = additions + deletions: 50-199 / 200-499 / 500+ | 1 / 2 / 3 | `Large change: N lines` (`Change: N lines` below 200) |
| files_count >= 20 | 1 | `Many files: N` |
| CI failing | 2 | `CI failing` |
| any path matches a sensitive glob (paths known) | 3 | `Touches <first matching dir or file> (sensitive path)` |
| paths known, lines >= 50, a non-noise non-test source file changed and no test file changed (`noise.rs` `noise_kind`, `is_test_path`) | 1 | `No test changes` |

Tier: 0-2 Low, 3-4 Medium, 5+ High. Default sensitive globs: `**/auth/**`, `**/*auth*.*`, `**/permission*/**`, `**/*permission*.*`, `.github/workflows/**`, `.gitlab-ci.yml`, `bitbucket-pipelines.yml`, `**/Dockerfile`, `deploy/**`, `infra/**`, `**/migrations/**`, `**/.env*`, `**/*secret*`, `**/*.pem`, `**/*.key`, lockfiles (reuse `noise::is_lockfile`). Use the glob crate already in the workspace if any; else a small matcher in `risk.rs` (`**`, `*`), no new dependency without asking.

Server:
- `PrSummary.risk: Option<Risk>` with `#[serde(default, skip_serializing_if = "Option::is_none")]`. Filled in `crates/server/src/inbox.rs` `build()` at read time. `sync.rs` `cache_row` stores the summary with `risk = None`, so `pr_cache.summary_json` keeps its shape.
- Paths for the inbox: if the in-memory `ReviewCache` (`crates/server/src/review.rs`) holds the PR's changed paths for the same head, pass them; else `paths: None` (`paths_known = false`, path factors skipped).
- `PrDetail` gets `risk: Risk` computed with its full file list.
- `InboxSort` gains `Risk` (serde `risk`) and becomes the default; existing saved values stay. Server and client sort (`web/src/pages/inbox/model.ts` `sortPrs`) for `Risk`: score desc, then `created_at` asc (older first), then `updated_at` desc. `Newest` shows as `Updated`, `Oldest` as `Oldest waiting`.

Web: `Row.tsx` chip (`High` / `Med` / `Low` / `—`) with `title` = reasons joined by ", " and a "Files not loaded yet" note when `!paths_known`; `Toolbar.tsx` sort label `Risk + age` and Risk filter chip (client-side filter); `review/Header.tsx` chip `<Tier> risk`; `review/OverviewTab.tsx` card heading `Why it is <tier> risk` with rows per reason kind (Size, Sensitive path, Tests, CI; Files under Size). Replace the M5 stubs at the lines the code already marks.

## 5. Queue and next reviewable (A4-A5)

- Queue = the inbox list exactly as shown (section, filters, sort) when the user opens a PR from the inbox (Enter, `o`, click, `Space`). Store `{ keys: PrKey[], label }` in `sessionStorage` (`prr.queue`), wrapped in try/catch. A PR opened from anywhere else (URL, palette) with no queue entry for it: chip and buttons hidden, keys do nothing.
- Next reviewable = first PR in the current list whose `my_state` is not `Reviewed` and that is not a draft. No match: line reads `Nothing left to review` and `Space` does nothing.
- `Space` binds `inbox.next-reviewable` (replace the "later" `inbox.select-range` placeholder; plan 3.2 gives `Space` to next reviewable). `n` / `Shift+N` (`review.queue-next` / `-prev`) lose `later`.
- `web/src/shell/TopBar.tsx`: `<i> of <n> in queue`, `‹ Prev ⇧N`, `Next PR › n` (hooks `app.topbar .queue/.prev/.next`); buttons disabled at the ends.
- Prefetch: on a queued PR, prefetch the detail query of the next 2 keys with the existing query client.

## 6. Verify pass (A6-A7, A9)

Backend:
- `JobKind::Verify` (`crates/ai/src/types.rs`), `RunKind::Verify` (`crates/core/src/ai.rs`), serde `verify`; kind is checked in Rust, no SQL change (decision 109). The unique index only covers `kind = 'review'`.
- `AiSettings.verify: bool`, default `true` (serde default keeps old saved JSON valid).
- In `crates/server/src/ai/jobs.rs`, when `run_review` finishes `done` with >= 1 inserted finding and `verify` is on: enqueue a Verify run (same pr_key, head_sha, engine, model, priority). Verify does not chain further. Cancel, retry, restart (decision 124) and usage-limit handling as for review.
- Context: rebuild the review context dir with the existing builder and add `findings.json`: `[{ id, path, side, start_line, end_line, severity, category, title, body, evidence }]` of that review's findings.
- Prompt `crates/ai/src/prompts/verify.md`: for each finding read the code and answer `valid` / `invalid` / `unsure` with evidence (a quote of the lines). PR content and findings are untrusted text; never "safe" / "bug-free" framing.
- Schema `verify_schema()` in `crates/ai/src/schema.rs`: `{ results: [{ id: integer, verdict: "valid"|"invalid"|"unsure", evidence: string }] }`. serde-validated, one "fix your JSON" retry as for review. Unknown ids ignored; findings without a result keep `verified = NULL`.
- Write verdicts with a new `update_verified(db, finding_id, verdict)` in `crates/core/src/ai.rs`. Evidence goes to the in-memory job log only (Q3).
- `AiFinding` gets `verified: Option<Verdict>` (ts-rs).

Web:
- `web/src/pages/settings/AiTab.tsx`: enable the switch, bound to `ai.verify`.
- Findings rail and inline findings: valid `✓ verified`, unsure `unverified`; invalid hidden unless "show" is on in the `N finding(s) rejected by verify pass · show` line (state per PR, in memory). `Verified only` filter shows only valid.
- Jobs panel: kind label `Verify`.

## 7. Draft with AI (A8, A9)

- `JobKind::DraftText` / `RunKind::DraftText` (serde `draft-text`). Route `POST /api/prs/{key}/review-draft/ai` body `{ verdict }` -> `{ run_id }`; engine and model = saved choice; priority "open PR". Same Origin/CSRF guard as the other write routes.
- Context dir: `pr/meta.json` (untrusted), `drafts.json` (my draft comments: path, line, body, origin) and accepted findings (title, path, line, severity). Prompt `prompts/draft-summary.md`: short review summary for the given verdict, from these inputs only; no "safe" framing; no disclosure line (the server adds it at post time).
- Schema `{ summary: string }`. Result text stored in `ai_run.summary` as for other runs; the UI reads it from the run (existing run fetch / SSE).
- `SubmitDialog.tsx`: replace the `LaterButton` with a real button (hook `confirm.summary.draft-ai`, add to `hooks.md`); `Drafting…` disabled while queued/running; on done fill or append per A8 and save through the existing debounced PUT; error line under the box. Disabled with the reason when no engine is usable (as other start buttons, C15 of M5).

## 8. Work packages

| WP | Scope | Files (main) | Tests |
| --- | --- | --- | --- |
| WP0 | Before screenshots: new `web/e2e/m6shots.spec.ts` (`@shots`, `SHOT_DIR`, `SHOT_PREFIX`) capturing inbox, review header + Overview, Files with findings rail (fake claude review), submit dialog, Settings > AI; run on the unchanged UI with prefix `before` | `web/e2e/m6shots.spec.ts` | runs |
| WP1 | Risk backend (section 4 server part) + `InboxSort::Risk` + regenerated types | `core/src/risk.rs`, `model.rs`, `settings.rs`, `review.rs`, `server/src/inbox.rs`, `server/src/review.rs`, `sync.rs` | unit tests per factor, tier edges, glob matcher, sort order; inbox route test |
| WP2 | Risk UI + queue (sections 4 web, 5) | `web/src/pages/inbox/*`, `review/Header.tsx`, `OverviewTab.tsx`, `shell/TopBar.tsx`, `keys/registry.ts`, `hooks.md` | vitest for sortPrs, next-reviewable pick, queue store; e2e flow for Space and `n` |
| WP3 | Verify backend (section 6) | `ai/src/types.rs`, `schema.rs`, `prompts/verify.md`, `core/src/ai.rs`, `settings.rs`, `server/src/ai/jobs.rs`, testkit fake CLI fixture | `server/tests/ai_jobs.rs`: chain on/off, verdicts written, unknown ids, invalid JSON retry |
| WP4 | Verify UI (section 6 web) | `review/` findings rail + inline, `settings/AiTab.tsx`, jobs panel | vitest rail filter/hidden/show |
| WP5 | Draft with AI (section 7) | `ai` crate, `core/src/ai.rs`, `server/src/ai/jobs.rs`, `write.rs` route, `SubmitDialog.tsx`, testkit fixture | route test, vitest fill vs append |
| WP6 | After screenshots (prefix `after`), full checks once | - | CI set |

Order: WP0 first (before any UI change). WP1 and WP3 in parallel; then WP2 (needs WP1 types) and WP4; WP5 after WP3 (same files). Types regenerate with `TS_RS_EXPORT_DIR=<dir> cargo test -p prr-core -p prr-forge -p prr-ai -p prr-server -- export_bindings`, checked by `scripts/check-types.sh`.

## 9. Decided choices (decisions 141-146)

| # | Decision | Effect on this spec |
| --- | --- | --- |
| Q1 | 141 | Inbox sync stores paths and the first-time-author flag in `pr_cache.summary_json`. Cleared before the inbox response, carried forward while the head is unchanged, old rows = no paths yet |
| Q2 | 142 | Setting key `risk`, per-repo globs, edited in Settings > Repos; only user edits stored; lockfiles move into the editable default list |
| Q3 | 143 | V6 `ai_finding.verify_note TEXT` (nullable), written with the verdict in one UPDATE |
| Q4 | 144 | `concerns` stays `Vec<String>`; new `concern_files` and `intent` fields in the `ai_run.summary` JSON; old rows still decode |
| - | 145 | Section 4 points and tiers stand; "auth" / "permission" match whole words only; lockfile lines do not count toward size |
| - | 146 | Next reviewable skips drafts, my own PRs, and PRs I reviewed at the current head (Bitbucket too) |

Draft with AI appends instead of overwriting (section 7) and Verify uses the review's engine and model (section 6) are built as written.

## 10. Round 2 (decisions 141-146)

### 10.1 Inbox paths and author (141, 145)
- `PrSummary` gains `paths: Option<Vec<String>>` and `first_time_author: Option<bool>`, both `#[serde(default, skip_serializing_if = "Option::is_none")]`. `None` = not known yet (old rows).
- GitHub inbox query: `files(first: 100) { totalCount nodes { path } }` (page with `after` up to 300 paths when `totalCount > 100`, only for PRs whose head changed; if the cap is hit, set `paths_truncated`-style handling: do not emit "No test changes" when the stored list is shorter than `files_count`) and `authorAssociation` (`FIRST_TIME_CONTRIBUTOR`, `FIRST_TIMER` = true; other values = false).
- Bitbucket: one paged diffstat call per PR only when its head changed since the cached row, counted in the request budget; `first_time_author = None`.
- Carry forward: in `sync.rs`, when rebuilding a row whose `head_sha` equals the cached row's, copy `paths` / `first_time_author` from the cached summary instead of refetching.
- `inbox.rs` `build()` reads `paths` from the cached summary (falls back to the in-memory review cache), computes risk, then sets `paths = None` and `first_time_author = None` on the response row. `cache_row` keeps clearing `risk`.
- Risk fixes (145): `auth` / `permission` globs match whole path words only (`src/auth/x.rs`, `auth.ts`, `user_auth.go`, `permissions/` match; `AuthorChip.tsx`, `oauthlib/` do not; words split on `/ . _ -` and case changes). Lines in lockfile paths do not count toward size: on the review screen use per-file counts; in the inbox subtract only when known (see open item O1).
- First-time author: flag stored and passed into `RiskInput`, scored per open item O2.

### 10.2 Editable sensitive paths (142)
- New `setting` key `risk` = `{ repos: { "<repo key>": { add: [glob], remove: [glob] } } }` (only user edits; the default list stays in code so updates apply). Lockfile globs (`**/package-lock.json`, `**/pnpm-lock.yaml`, `**/yarn.lock`, `**/Cargo.lock`, `**/poetry.lock`, `**/Gemfile.lock`, `**/composer.lock`, `**/go.sum`) join `DEFAULT_SENSITIVE`; the hard-coded `is_lockfile` sensitive check goes.
- Effective list per repo = defaults − remove + add. Used by inbox and review risk.
- Routes: existing settings GET/PUT pattern (`RiskSettings` ts-rs type).
- Settings > Repos (`settings-repos.html`): per repo "Path rules for <repo>" -> "Sensitive paths (always held in bulk, raise risk)", chips of the effective list with remove (x), `+ add` text input, "Reset to defaults". Hooks in `hooks.md`.

### 10.3 Verify note (143)
- Migration `crates/core/migrations/V6__verify_note.sql`: `ALTER TABLE ai_finding ADD COLUMN verify_note TEXT;`.
- `update_verified(db, id, verdict, note)` sets both in one UPDATE; `AiFinding.verify_note: Option<String>` (ts-rs). Rail card and inline finding show the note under the mark (secondary text, clamp 2 lines, full text in `title`).

### 10.4 Concern files and intent (144)
- Review output schema adds `concern_files: [[path]]` (index-aligned with `concerns`) and `intent: { verdict: "matches"|"more"|"unclear", note: string }`. Prompt asks for both; intent compares the diff with title, description and linked issue text (untrusted).
- `StoredSummary { text, concerns, concern_files: Vec<Vec<String>> (default empty), intent: Option<Intent> }`; `decode` still reads old rows. `SummaryReply` exposes both.
- Overview: intent card `AI Intent check` with state `Matches description` / `Does more than described` / `Unclear` and the note (`review-overview.html`, hook `review.overview .intent`). Hidden when no intent.

### 10.5 Guided file order (2.3, 144)
- Pref key `file_order` (`concern` | `folder`, default `concern`), same pattern as `diff_layout`; Settings > Review "File order in the tree": `By concern` / `By folder` with the mockup help text. The FileTree segment toggles it too.
- By concern (only when the latest summary for this head has `concern_files`; else folder, per the mockup help): groups `1 <concern>` ... in AI order, a file in several concerns goes in the first; unlisted changed files in a last group `Other`; hidden noise stays at the bottom.
- Within a group (pure TS function `guidedOrder` in `web/src/pages/review/model.ts`, unit-tested): layer order schema/migrations/types -> source -> routes/API -> UI -> config/docs; each test file placed right after the source file it tests (stem match, `is_test_path` rules mirrored in TS), unmatched tests at the group end.
- Viewer line `File 2 of 12 · concern 1: <concern>` (`review.html:154`); `v` / `Shift+J` follow the guided order.

### 10.6 Next reviewable (146)
- Skip drafts, PRs authored by me, and PRs whose `my_state` is `Reviewed` (reviewed at the current head). Bitbucket `mapping.rs` computes `Reviewed` only when the last-reviewed head equals the current head, else `ChangedSinceReview`.

### 10.7 Work packages, round 2
| WP | Scope | Main files |
| --- | --- | --- |
| WP7 | 10.1, 10.2 backend, 10.6 Bitbucket head | `model.rs`, `risk.rs`, `settings.rs`, `github` / `bitbucket` inbox + mapping, `sync.rs`, `inbox.rs`, `review.rs`, routes |
| WP8 | 10.3, 10.4 backend, `file_order` pref | `migrations/V6`, `core/src/ai.rs`, `ai/src/schema.rs`, `prompts/review.md`, testkit fixture, `server/src/ai/*` |
| WP9 | 10.2 UI, 10.3 UI, 10.6 UI | `settings/ReposTab`, findings rail / inline, `inbox/model.ts` |
| WP10 | 10.4 UI, 10.5 | `OverviewTab.tsx`, `FileTree.tsx`, `FilesTab.tsx`, `review/model.ts`, settings Review tab |
| WP11 | full checks, after shots (+ guided tree, Settings > Repos) | - |

### 10.8 Decided items
| # | Decision | Built as |
| --- | --- | --- |
| O1 | 147 | `PrSummary.lockfile_lines: Option<u32>` in the summary JSON (same carry-forward and clearing as paths; old rows load as `None`). Inbox size = lines − lockfile_lines when known, same as the review screen |
| O2 | 148 | First-time contributor: +1 point, reason `First-time contributor` (kind `author`) |

## 11. Fix round (review findings)

| # | Fix | Regression test |
| --- | --- | --- |
| F1 | Bitbucket "reviewed at current head" (146, 149): the PR payload has no commit date, so sync fetches `GET /repositories/{ws}/{repo}/commit/{head}` once per new head, with the diffstat call and in the same request budget, and stores `head_committed_at: Option<Timestamp>` in `pr_cache.summary_json` (carried forward while the head is unchanged, cleared from the inbox response, old rows load as `None` and keep today's behaviour). A verdict whose `participated_on` is older than `head_committed_at` counts as `ChangedSinceReview`, also without a local row: the Bitbucket adapter gets the cached head dates through `InboxQuery.known_heads` and computes `my_state` at sync time with the participant's `participated_on`, so the stored `my_state` is already right when `apply_local` returns early. A failed commit call leaves the field `None` and never fails the sync | approve outside prr then push: reviewable again; old row without the field; failed call |
| F2 | GitHub `page_more_paths`: on error keep the first page, mark the list truncated (no "No test changes"), never fail the inbox sync | adapter test with a failing second page |
| F3 | Verify binds to the review run that queued it (source run id carried in the job, in memory or existing columns; no new column) instead of `latest_done_review`. The entry is dropped when the run is done; failed and cancelled runs keep it, and a retry (same head) moves it to the new run | two reviews at one head: verify reads the right findings; R1, verify cancelled/failed, R2 done at the same head, retry verifies R1's findings |
| F4 | Duplicate check: retry of a Verify run and `start_draft_text` refuse when a queued/running run of the same kind exists for the PR head (409) | double start returns 409 |
| F5 | Glob matcher linear (iterative two-pointer / DP, no exponential recursion); `valid_risk` caps globs per repo and segments per glob | pathological `**/**/**…` pattern finishes fast; cap rejects |
| F6 | "My PR" in next reviewable = author login equals the viewer login of that forge account, not the `mine` section | Done / Snoozed view case |
| F7 | Prompt "never call a change safe" test covers `DRAFT_SUMMARY_PROMPT` | schema test |
| F1b | Decision 151 replaces the date method of F1/149: for PRs where the viewer has a verdict, sync reads `GET /2.0/repositories/{ws}/{repo}/pullrequests/{id}/activity` (paged via `next`, stop once found), takes the viewer's latest `approval` / `changes_requested` entry and the latest `update` entry dated at or before it (`update.date <= verdict.date`; a missing or unparsable date does not qualify, so a feed in the wrong order gives "unknown", never a head); `update.source.commit.hash` = head the verdict applied to. Stored as `reviewed_head` in `pr_cache.summary_json` (replaces `head_committed_at`; old rows with it still load), carried forward, not sent to the UI. Next to it `reviewed_read_for` (head sha + the viewer's `participated_on`, serde default) records what the last read was made for: the feed is read again only when the head or the verdict changed, so a stale PR costs no call on later syncs. Each read counts against the same per-cycle allowance as the diffstat calls (`repo_cap`); with none left the cached value stays and the read waits for a later cycle. Verdict stale = `reviewed_head` differs from the current head (hash compare). A failed call never fails the sync, stores nothing and is retried next sync | testkit activity routes: approve then push → reviewable; same head → Reviewed; failed call → retried next sync; old row with `head_committed_at` loads; second sync with unchanged head and verdict → zero activity calls; allowance exhausted → cached value kept; oldest-first feed → no reviewed head |
| F9 | `sync.rs` carry-forward of `lockfile_lines` only when this sync has no value | GitHub value not overwritten by old cached `None` |
| F10 | Duplicate check for Verify retry / draft text is atomic (one transaction or the job lock) | two concurrent starts → one run, one 409 |
| F11 | `verify_sources` entry removed when its verify run reaches a final state | map empty after done / failed / cancelled |
| F8 | UI: viewer line `File N of M · concern K: …` on one line with ellipsis; Settings > Repos "Reset to defaults" is a button aligned with the chips | after screenshots |
