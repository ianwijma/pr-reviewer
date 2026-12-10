# M6 spec: Speed features

Status: **in build; open choices Q1-Q4 (section 9) wait for Ian.** Date: 2026-12-10.
Sources (binding): `docs/decisions.md` (esp. 14, 27, 31, 39, 52, 54, 85, 109, 112, 123, 138, 140), `docs/plan.md` section 6 row M6 and 2.2, 2.3, 2.5, 3.2, 3.3, 3.4, 3.10, 3.13, 4.5, 4.6, 4.7 ("Verify pass"); mockups `docs/designs/inbox.html`, `review.html`, `review-overview.html`, `confirm.html`, `settings-ai.html`, `settings-repos.html`, `settings-review.html`, `ai-jobs.html`; hooks in `docs/designs/theming/hooks.md`; `docs/specs/m5-spec.md` (conventions, engine layer).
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

## 9. Open choices (QUESTION, not built)

| # | Choice | Options | Recommendation |
| --- | --- | --- | --- |
| Q1 | Path and author data for inbox risk | a) add `paths: Vec<String>` (cap 300) and `first_time_author: Option<bool>` to `PrSummary`, stored inside the existing `pr_cache.summary_json` (no SQL migration); GitHub: `files(first:100){nodes{path}}` and `authorAssociation` in the inbox query; Bitbucket: one diffstat call per PR only when its head changes, counted in the budget. b) path factors only for PRs opened this session (as built now) | a: the mockup's inbox reasons need paths; cost is small on GitHub, one call per new head on Bitbucket |
| Q2 | Editable sensitive paths (decision 52) | a) per repo in Settings > Repos as in `settings-repos.html` ("Sensitive paths (always held in bulk, raise risk)"), stored as a new `setting` key `risk` = `{ default: [globs], repos: { <repo key>: [globs] } }`; b) a `sensitive_paths TEXT` (JSON) column on `watched_repo` (migration V6) | a: settings JSON, same pattern as per-repo AI rules (`AiRepoRules`); no migration |
| Q3 | Store verify evidence | a) migration V6: `ALTER TABLE ai_finding ADD COLUMN verify_note TEXT` (evidence quote, shown under the verified mark); b) keep evidence in the in-memory job log only (as built now) | a: the user can see why a finding was rejected after a restart |
| Q4 | Concern file groups + intent check (decisions 112, 138) | a) extend the review output and the stored `ai_run.summary` JSON (backward compatible): `concerns: [{ title, files: [path] }]` (old string lists still decode) and `intent: { verdict: "matches"|"more"|"unclear", note }`; enables "By concern" tree (`review.html`, `settings-review.html` File order By concern / By folder, new pref key `file_order`), dependency order and tests next to code inside a group, and the Overview intent card. b) defer to a later milestone | a: no new column (same rule as decision 138); runs before M6 keep the folder view |

Also to confirm (built with these defaults, one table each, easy to change): risk points and tier edges (section 4); "next reviewable" skips drafts and PRs I reviewed at the current head (section 5); Draft with AI appends instead of overwriting (section 7); Verify uses the review's engine and model (section 6).
