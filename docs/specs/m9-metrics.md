# M9 Metrics: spec

Sources: plan 2.10, 3.0, 3.11, 4.6, 6 (M9), risk 14; decisions 17, 21, 42, 62, 115, 116, 128, 188-195; `docs/designs/metrics.html`, `docs/designs/THEMING.md`, `docs/designs/theming/hooks.md`.

Rules for every worker: create and change files only with Read/Edit/Write tools, never through the shell (no sed, awk, heredocs, redirects, scripts). Command output over ~50 lines goes to a file in the scratchpad given in your brief, then search it. Run only the tests you touch. Do not edit `docs/plan.md` or `docs/decisions.md`.

## 1. Goal
Local-only metrics screen (`/metrics`, `g m`, nav, palette) with period 7/30/90 days, forge and repo filters, 4 tiles, time-in-review line chart, depth vs speed scatter (no warning zone, decision 17), AI precision bars by category x engine, reverts and fix-ups within 14 days of a merge I approved, and the AI run prune with counts kept (128). No telemetry (21). No Export button (195). No bulk sample miss rate.

## 2. What exists
- `metric_event` (V2): `open`, `focus` (visible_ms), `fileView` (path), written by `web/src/metrics/useMetrics.ts` through `POST /api/metrics/events` (`crates/server/src/metrics.rs`). `list_metric_events` in `crates/core/src/db.rs`.
- `action_log` (V3, `crates/core/src/write.rs`, `AuditAction` ~line 140): one row per write with `forge`, `pr_key`, `repo`, `number`, `action`, `result`, `at`. Actions: `review.approve`, `review.request_changes`, `review.comment`, `comment.file|pr|reply`, `pr.merge`, `pr.close`, ...
- `ai_finding.status` open/accepted/dismissed, `category`, `updated_at`; engine via `ai_run.engine` (`run_id` FK, no cascade).
- `pr_cache` is a 7-day cache; nothing persistent per PR.
- Web: placeholder `MetricsPage` (`web/src/pages/LaterPage.tsx:18`), route `web/src/router.tsx:75`, nav `web/src/.../TopBar.tsx:19`, `g m` in `web/src/keys/registry.ts:67`; Shell tests assert the placeholder (`Shell.test.tsx`). Recharts not installed. Chart tokens `web/src/theme/base.css:57-63`. Audit screen (`web/src/pages/audit/AuditPage.tsx`, `web/src/api/audit.ts`, `crates/server/src/audit.rs`, test `crates/server/tests/write.rs:1050`) is the pattern to copy.

## 3. Decided (188-195, 128)
- **188 Time in review** = focused time only: sum of `focus.visible_ms` of a PR, for PRs with a verdict from me. Counted: focus events with `at` <= that PR's last verdict in the period. The PR falls on the day of that verdict. Tile P75, chart P50/P75, scatter x-axis all use this number.
- **189 Time to first action** = from `metric_pr.first_seen_at` (first time sync put it in my inbox) to my first `comment` or `verdict` event after it. No `first_seen_at` (seen before M9): start at my first `open`. Neither: left out. Falls on the day of the action.
- **190 PRs reviewed** = PRs with >= 1 verdict event from me in the period, bulk approvals included. PRs with no `open` event stay out of time metrics, depth and the scatter.
- **191 Follow-ups**, for PRs I approved and that merged: a PR in the same repo created at or after `merged_at` and before `merged_at + 14 days` (strict). **Revert**: title starts with `Revert` (case-insensitive) and names the original (original title in its title, or `#N` / PR URL in title or body). **Fix-up**: links the original (`#N` or URL in title or body) and title contains `fix` (case-insensitive). A PR that is a revert is not also a fix-up. "Still inside the window" = merged PRs whose window has not ended.
- **192 Storage**: migration V10, section 4.1.
- **193** A precision row with dismissed / (accepted + dismissed) > 70 % shows a note in the existing warning colour token (must pass contrast).
- **194** Comments per 100 lines in the "Median depth" tile subtext and the scatter tooltip.
- **195** No Export button.
- **128 Prune**: section 4.4.

## 4. Backend (crates/core, crates/server)
### 4.1 Migration `crates/core/migrations/V10__metrics.sql`
- `ALTER TABLE metric_event ADD COLUMN detail TEXT;` (verdict: `approve` / `request_changes` / `comment`). New kinds `comment`, `verdict`, `merge`. Add index `metric_event_kind_at ON metric_event(kind, at)`.
- `metric_pr`: `pr_key TEXT PRIMARY KEY`, `forge TEXT NOT NULL`, `repo TEXT NOT NULL` (host/owner/repo as in pr_key), `number INTEGER NOT NULL`, `title TEXT NOT NULL`, `url TEXT`, `files_total INTEGER`, `lines_changed INTEGER` (additions + deletions, last known), `first_seen_at TEXT`, `approved_at TEXT` (my last approve), `merged_at TEXT`, `closed_at TEXT` (closed without merge; needed by the prune), `merge_checked_at TEXT`, `followup_checked_at TEXT`. Indexes `(repo)`, `(merged_at)`.
- `metric_followup`: `id INTEGER PRIMARY KEY`, `pr_key TEXT NOT NULL REFERENCES metric_pr(pr_key) ON DELETE CASCADE`, `kind TEXT NOT NULL CHECK (kind IN ('revert','fixup'))`, `other_pr_key TEXT NOT NULL`, `other_title TEXT NOT NULL`, `other_url TEXT`, `other_created_at TEXT NOT NULL`, `found_at TEXT NOT NULL`, `UNIQUE (pr_key, other_pr_key)`. Index `(pr_key)`.
- Backfill: `INSERT INTO metric_event (pr_key, kind, detail, at) SELECT ...` from `action_log` rows with `result = 'ok'` and `pr_key` not null: `review.approve|request_changes|comment` -> `verdict` + detail; `comment.file|pr|reply` -> `comment`; `pr.merge` -> `merge`. Insert `metric_pr` rows (forge, repo, number from action_log; title = '' if unknown; `approved_at` = last ok approve; `merged_at` = ok `pr.merge` time) for PRs with an ok approve.
- Update the doctor/migration-version test that expects version 9.

### 4.2 Recording
- Wherever an ok `action_log` row is written (`crates/core/src/write.rs` ~722, or its server caller), also write the matching `metric_event` (same mapping as the backfill, same `at`). Bulk approvals go through the same path; check it.
- On ok approve: upsert `metric_pr` (forge, repo, number, title, url from the PR summary if at hand) and set `approved_at`. On ok `pr.merge` by me: set `merged_at`. On ok `pr.close`: `closed_at`.
- Sync (`crates/server/src/sync.rs`): for each PR in the inbox result, upsert `metric_pr` with `first_seen_at` set only when NULL (`COALESCE`), and refresh title/url; set `files_total`/`lines_changed` when the summary has them.
- On `POST /api/metrics/events` with an `open` event: upsert `metric_pr` and fill `files_total`/`lines_changed` from `pr_cache` / the detail fetch if known (best effort; GitHub and Bitbucket).
- Merge watch (in the sync loop, at most hourly per PR via `merge_checked_at`): PRs with `approved_at` set, `merged_at` and `closed_at` NULL and not in the open inbox: fetch the PR state from the forge; set `merged_at` (forge merge time) or `closed_at`.
- Follow-up scan (at most hourly per PR via `followup_checked_at`, only while `now < merged_at + 14 d`, plus one final scan after the window ends): list PRs of the repo created since `merged_at` (GitHub: pulls `state=all`, sort created desc, stop at older; Bitbucket: pullrequests with `q=created_on>=...`, all states), classify with the pure function in 4.3, insert into `metric_followup` (ignore duplicates). Add the calls to the forge traits and the e2e fakes. Use the existing pacer/rate rules.

### 4.3 Pure calculations: `crates/core/src/metrics.rs` (unit tested)
- `percentile(samples, p)`: nearest-rank on sorted copy (rank = ceil(p/100 * n), 1-based); empty -> None.
- `classify_followup(original: {number, title, url}, other: {title, body}) -> Option<Revert|Fixup>` per 191.
- `in_window(merged_at, created_at)`: `merged_at <= created_at < merged_at + 14 d`.
- Precision row: accepted, dismissed, `precision = accepted / (accepted + dismissed)` (None if 0), `over_dismiss_alarm = dismissed / (a + d) > 0.7`.
- Depth per PR = distinct `fileView` paths (at <= verdict) / `files_total`, capped at 1.0; None if `files_total` null or 0. Tile = median over PRs reviewed that were opened.
- Comments per 100 lines: per PR = comment events / lines_changed * 100 (None if 0 or null); tile = sum comments / sum lines * 100 over PRs reviewed with lines known.
- Series buckets: 7 and 30 days -> one point per day, 90 days -> one per ISO week; a bucket with no samples has null values (gap).
- Previous period = same length right before; tiles carry previous values for the subtexts.
- Everything in UTC.

### 4.4 Prune (decision 128, plan 4.6 "keep counts")
Daily (on start and every 24 h in the existing background loop): for PRs with `metric_pr.merged_at` or `closed_at` older than 30 days, slim their AI data instead of deleting rows: `ai_run` set `summary`, `error`, `context_files`, `session_id` to NULL; `ai_finding` set `body = ''`, `evidence = ''`, `verify_note = NULL`, `dismiss_note = NULL`; delete their `chat_message` rows. Rows, `status`, `category`, engine, tokens and cost stay, so precision and counts survive. Test: precision before == after prune.

### 4.5 Route `GET /api/metrics`
Query (snake or camel as the audit route; fix nothing else): `days` (7 | 30 | 90, else 400), `forge` (optional `github` | `bitbucket`), `repo` (optional, `host/owner/repo`). Filters apply by parsing `pr_key`. Response `MetricsReport` (ts-rs, exported to `web/src/generated`):
- `range {from, to}`, `tiles {p75ReviewMs, p75FirstActionMs, prsReviewed, prsReviewedByForge {github, bitbucket}, medianDepth, commentsPer100Lines}` and `previous` with the same numbers for the period before.
- `timeInReview: [{day, p50Ms, p75Ms}]`.
- `depthSpeed: [{prKey, repo, number, title, focusMs, depth, commentsPer100Lines}]`.
- `precision: [{category, engine, accepted, dismissed, precision, alarm}]` (rows with n > 0; decided = status accepted/dismissed with `updated_at` in period).
- `reverts {approvedMerged, followups: [{prKey, title, kind, otherTitle, otherUrl, otherCreatedAt}], inWindow: [{prKey, title, mergedAt, windowEnds}]}` (approvedMerged = my approved PRs with `merged_at` in period).
- `repos: [{forge, repo}]` for the filter (all known, not filtered).
Route tests in `crates/server/tests/` (seed via db helpers): filters, 400 on bad days, 403 without cookie, empty DB gives zeros/empty lists.

## 5. Web
- `pnpm -C web add recharts`. `web/src/api/metrics.ts` (TanStack Query, like audit), `web/src/pages/metrics/MetricsPage.tsx` (+ small components), replace the placeholder route, keep nav/`g m`; add a palette command if the registry does not already give one.
- Layout, labels and `data-prr` names as `docs/designs/metrics.html` (`metrics.*`, `data-ui` tile/card/chart/segmented/chip/meter/list...). Toolbar: title, 7/30/90 segmented, `[` `]` keycaps, Forge chip select, Repo chip select, range text "... · local data only". No Export button.
- Tiles subtexts: change vs previous period ("12% faster than the 30 days before" / "8 min slower ..."; none when no previous data), "96 GitHub · 47 Bitbucket", "of files viewed per PR · N comments / 100 lines".
- Charts in Recharts, all colours via CSS vars from `base.css:57-63` (`var(--...)`, never hex): line P75 solid accent, P50 dashed muted; scatter dots, x focused minutes, y % files viewed, tooltip with title, focused time, depth, comments/100 lines. No reference areas or warning zones. Precision as meters per category x engine with % and n; alarm note (193) uses the warning token. Reverts as list (count of total, items with kind, "Still inside the 14-day window (N)").
- Keys: new `metrics` scope, `[` previous period / `]` next in `registry.ts` (shows in help and palette).
- States: loading skeleton (same tiles/cards with placeholder), empty (`data-ui="empty"` box: "No reviews in this period" when prsReviewed = 0 and no precision/reverts data), error (`data-ui="notice"` with retry), stale (keep previous data while refetching, `data-state="stale"` on the root, subtle).
- Every element gets a `data-prr`; add a block to `scripts/check-hooks-app.sh`; update `web/src/.../theming/hooks.md` equivalent if app hooks are listed there (not `docs/plan.md`).
- Vitest: states, period keys, filters change the query, alarm note, no Export button. Update `Shell.test.tsx` placeholder asserts.

## 6. E2E and shots
Playwright spec `web/e2e/m9shots.spec.ts` like `m8shots.spec.ts`: seed data through APIs or a test-only seed path the e2e setup already uses; Raycast theme, light and dark, plus empty state; `SHOTS=1` writes PNGs. Run the existing theme checks (contrast, clipping, hook coverage) for the metrics screen in light and dark.

## 7. M9 notes (block for plan.md section 6, to paste when M9 is marked done)
**M9 Metrics (decisions 188-195)**
Status: built on `t3/m9-metrics-screen-1`, not merged. Next milestone: M10 Hardening.
- **Built, differs from the plan text above:** time in review is focused time only (188); time to first action starts at first seen in the inbox, else first open (189). No Export button (195). The AI run prune (128) slims closed PRs' AI rows after 30 days (text, transcripts) and keeps the rows, so precision and counts survive. Line comments (`comment.line`) count as comments; Bitbucket merge time is the date of the `MERGED` update in the PR's activity feed (one call), with `updated_on` only as the fallback. The reverts panel lists 5 PRs still inside the 14-day window, then "+N more". Recharts draws the two charts; precision and reverts are plain panels as in the mockup. E2E seeds metrics straight into SQLite with `node:sqlite`; there is no seed route.
- **Follow-ups:** Export (CSV / JSON, decision 62); bulk audit sample miss rate; app-screen contrast check (the theme tools check the mockup).

## 8. Done when
All of section 3 visible on `/metrics`; `cargo test`, clippy, `scripts/check-types.sh`, `pnpm -C web typecheck`, `pnpm -C web test`, `pnpm -C web build`, theme/hook checks and the m9 e2e pass; shots delivered.
