# M7 spec: Bulk

Status: **in build. All choices decided (decisions 169-186, sections 12 and 13).** Date: 2026-12-12.
Sources (binding): `docs/decisions.md` (esp. 8, 10, 11, 12, 13, 14, 15, 22, 31, 39, 52, 85, 87, 109, 113, 124, 142, 145, 160, 169-186; they win over anything here), `docs/plan.md` section 6 row M7 and 1 (core loop 5), 2.6, 3.2, 3.6, 3.7, 3.10, 3.12, 4.5 (pacing), 4.6 (`cluster`, `cluster_member`, `action_log`), 4.7 (`cluster-summary` kind), 4.8, 4.9, risk 16, parity row "Bulk actions"; mockups `docs/designs/bulk.html`, `bulk-confirm.html`, `bulk-run.html`, `inbox.html`, `ai-jobs.html`; hooks in `docs/designs/theming/hooks.md`; earlier specs `docs/specs/m5-spec.md`, `m6-spec.md` (conventions, AI job layer).
Every coder brief names this file and `docs/decisions.md`. Rules for every agent: create and change files only with the Read/Edit/Write tools, never via shell redirection, `sed`, heredocs or scripts; commands with long output go to the scratchpad; run only the affected tests, one at a time; CI uses fakes only (decision 49); a choice not covered here or in the decisions: stop and report `QUESTION:`. The V8 schema is fixed by decision 181: no column changes. No bulk merge anywhere: no endpoint, button or code path (decision 12).

## 1. Goal

Select many PRs in the inbox and act on them at once: Done, Snooze, Tag, Start AI review, Approve, Request changes, Comment. Never merge in bulk (decision 12). Look-alike PRs (bot bumps, codemod and agent batches, same-title chores) are grouped into clusters; a PR can be in several (decision 174). I review one representative in full, the tool checks every other member's diff against it, I open a sample I choose, and then act on the group. Bulk approve runs only from a cluster and only when the safety checks pass, with no override (decisions 22, 172). An AI pattern summary of a cluster runs when I start it (decision 176). Every bulk run is paced, stored, shows a per-PR result, can retry failures (also after a restart) and is written to the audit log.

## 2. Acceptance criteria

| # | Criterion | Source |
| --- | --- | --- |
| A1 | Inbox multi-select: checkbox, `x` toggles focused row, `Shift`+click range, "select all visible" in the header checkbox. Selection keeps only still-visible rows after a filter change | 2.6, 3.2 |
| A2 | Sticky bulk bar: count + Done, Snooze, Tag, Start AI review (exists), Approve…, Request changes…, Comment…. No Merge. Done / Snooze / Tag act at once, no confirm, logged as `local.*` (decision 179). The three forge actions open the bulk confirm dialog (A6) when more than one PR is selected; one PR opens the existing single-PR submit dialog | 2.6, 3.2 |
| A3 | Inbox approve: only PRs that are eligible through a cluster (section 7); others are left out "not in a cluster" (decision 172) or with their cluster reason | decision 172 |
| A4 | Inbox cluster badge: first cluster's short title plus `+N` when in more; group-by `Cluster` lists the row under each of its clusters (as decision 160 does for sections); key `c` opens the first cluster; from the cluster screen, `c` again opens the row's next cluster | 3.2, decision 174 |
| A5 | Auto clusters (section 5) over every inbox row, drafts, mine, Done and Snoozed included, minimum 2 members (decision 175); kinds bot bump, author batch, same title, same diff shape; a PR may match several kinds and appear in each (decision 174); recomputed after each sync; user state kept across recomputes | 2.6, 3.6 |
| A6 | Bulk confirm dialog (`bulk-confirm.html`): every target with forge, repo, title, CI, risk, action, note; "Left out (N) · cannot be forced in" with reason; shared comment box with disclosure preview; "What will be posted" per forge; typed confirm `approve N` above 10 PRs (server checks it too); run id `bulk-NNNN`; `Mod+Enter` run, `Esc` cancel | 3.7 |
| A7 | Bulk run (`bulk-run.html`): progress `k of n processed · t s`, chips posted / needs a retry, per-PR result, Retry (`r`) that redoes only the missing steps, held-back line, "Open audit entry" filtered on the run. A run survives a restart in `bulk_run` / `bulk_item` (decision 170) and can be retried from the audit entry | 2.6, 3.7 |
| A8 | Pacing: GitHub writes in a run at most 80 per minute (min gap 750 ms), `retry-after` and reset honoured. Bitbucket: sequential, existing 429 handling | 4.5 |
| A9 | Eligibility (section 7) computed on the server at preview, at run start and at retry; a PR whose head moved since preview is left out "changed since check". No override path in API or UI | 2.6, decisions 12, 22 |
| A10 | Equivalence per member against its cluster's representative: `Same` or `Deviates` with a one-line reason; lockfiles compared by exact normalized lines (decision 180) | 2.6, 3.6 |
| A11 | Bulk / clusters screen (`bulk.html`) replaces the `/bulk` placeholder: cluster list, step bar, pattern box (signature + AI summary), representative card, sampling panel, members table, safety checks, "Will happen", group actions, keys of 3.6 | 3.6 |
| A12 | Sampling (section 6): size mine per cluster; suggestion 10 %, min 2 (decision 173) with "Use suggested"; random pick plus forced sensitive members, lockfiles included (decision 185); Re-pick; tick green when all files viewed at the member's current head | 2.6, decision 13 |
| A13 | AI pattern summary (section 8): "Summarize with AI" button in the pattern box, user-started, saved engine and model, shown in the jobs panel as kind `Cluster`; never starts by itself; output never posted | decisions 14, 15, 176 |
| A14 | Review screen cluster mode: `?cluster=<id>` shows "Cluster: <title> · Back to cluster", returns to `/bulk/<id>` | 3.6 |
| A15 | Dependency-bump header for bot-bump clusters: package, `from → to`, Patch / Minor / Major, changelog link when found | 2.6 |
| A16 | Every bulk run writes `action_log` rows with `bulk_id = "bulk-NNNN"`; audit filters on it | 2.6, 3.12 |
| A17 | Every new element has a `data-prr` hook listed in `hooks.md`; Approve looks neutral; AI colour only on the AI summary | decisions 31, 39 |

## 3. Out of scope

Bulk merge (decision 12; `MergeDialog` text stays). Configurable author-batch rule (decision 178 follow-up). Bulk audit metric "sample miss rate" (M9). Checkout mode (M8). No new inbox section.

## 4. Data model and storage

### 4.1 Migration V8 (`crates/core/migrations/V8__bulk.sql`). Confirmed as written by decision 181

```sql
-- One row per look-alike group. Personal state the forge lacks (plan 4.6, decision 169).
CREATE TABLE cluster (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,  -- ids live in URLs (/bulk/:id) and bulk_run; never reused
    signature      TEXT NOT NULL UNIQUE,   -- kind + grouping key; a recompute finds the same row again
    kind           TEXT NOT NULL,          -- bot_bump | author_batch | same_title | diff_shape, checked in Rust (as decision 109)
    title          TEXT NOT NULL,          -- e.g. "Bump lodash 4.17.x → 4.17.21"
    representative TEXT,                   -- pr_key I chose; NULL = automatic (decision 177)
    sample_size    INTEGER,                -- mine; NULL = not set yet, suggestion shown
    summary_run_id INTEGER REFERENCES ai_run(id) ON DELETE SET NULL,  -- latest AI pattern summary (section 8)
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL
);

-- Membership per cluster. Composite key allows one PR in many clusters (decision 174);
-- equivalence, pick and removal are per cluster because each has its own representative.
CREATE TABLE cluster_member (
    cluster_id  INTEGER NOT NULL REFERENCES cluster(id) ON DELETE CASCADE,
    pr_key      TEXT NOT NULL,
    head_sha    TEXT,                      -- member head the equivalence result is for
    rep_head    TEXT,                      -- representative head it was compared against
    equivalence TEXT CHECK (equivalence IN ('same', 'deviates')),  -- NULL = not checked
    reason      TEXT,                      -- deviation reason, one line
    sampled     INTEGER NOT NULL DEFAULT 0,
    removed     INTEGER NOT NULL DEFAULT 0, -- I removed it; a recompute must not re-add it
    PRIMARY KEY (cluster_id, pr_key)
);
CREATE INDEX cluster_member_pr ON cluster_member(pr_key);  -- inbox badges, all clusters of a PR

-- One row per bulk run, local or forge (decision 170). Shown as bulk-NNNN (id, zero-padded).
-- AUTOINCREMENT: an id is never reused, so an old action_log.bulk_id never points at a new run.
CREATE TABLE bulk_run (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    action      TEXT NOT NULL,             -- approve | request_changes | comment | done | snooze | tag, checked in Rust
    cluster_id  INTEGER REFERENCES cluster(id) ON DELETE SET NULL,
    cluster_title TEXT,                    -- snapshot, the cluster may be gone later
    body        TEXT,                      -- shared comment as typed, before the disclosure footer
    params      TEXT,                      -- JSON for local actions (snooze until, tags added/removed)
    state       TEXT NOT NULL CHECK (state IN ('running', 'finished', 'interrupted')),
    created_at  TEXT NOT NULL,
    finished_at TEXT
);
CREATE INDEX bulk_run_created ON bulk_run(created_at);

-- One row per target or left-out PR of a run: what was targeted and what was held back.
CREATE TABLE bulk_item (
    run_id     INTEGER NOT NULL REFERENCES bulk_run(id) ON DELETE CASCADE,
    pr_key     TEXT NOT NULL,
    position   INTEGER NOT NULL,           -- order shown and processed
    head_sha   TEXT,                       -- head checked at preview; writes target it
    left_out   TEXT,                       -- ExcludeReason code; NULL = a target. Item state is derived from its steps
    updated_at TEXT NOT NULL,
    PRIMARY KEY (run_id, pr_key)
);

-- One row per forge call of a target. Own table, not submit_step: the bulk path never
-- reads or deletes submit_step, draft_review or draft_comment (my per-PR review stays untouched).
CREATE TABLE bulk_step (
    run_id     INTEGER NOT NULL,
    pr_key     TEXT NOT NULL,
    kind       TEXT NOT NULL CHECK (kind IN ('review', 'verdict', 'comment', 'note')),
    state      TEXT NOT NULL DEFAULT 'pending'
               CHECK (state IN ('pending', 'posting', 'posted', 'failed', 'unknown')),
    remote_id  TEXT,                       -- review / comment id once posted or confirmed
    error      TEXT,                       -- redacted one line
    started_at TEXT,                       -- set when it goes to posting; lower bound for the confirm read
    updated_at TEXT NOT NULL,
    PRIMARY KEY (run_id, pr_key, kind),
    FOREIGN KEY (run_id, pr_key) REFERENCES bulk_item(run_id, pr_key) ON DELETE CASCADE
);
CREATE INDEX bulk_step_state ON bulk_step(state);
```

Steps per item: GitHub approve / request changes = one `review` step (verdict and shared body in one `submit_review` call, `commitOID` = stored head); GitHub comment = one `comment` step. Bitbucket approve = `verdict` (+ `comment` when a body is given) + `note` (decision 11); Bitbucket request changes = `comment` + `verdict`; Bitbucket comment = `comment`. A step is posted at most once per run.

Why each table: `cluster` keeps my representative, sample size and AI summary across recomputes via `signature`. `cluster_member` holds per-cluster results; the composite key lets a PR sit in many clusters. `bulk_run` gives the run id, action and shared text for the confirm, run dialog and audit entry, and survives a restart. `bulk_item` records the target list and left-outs as previewed. `bulk_step` is the per-call state machine that makes retry idempotent without sharing state with the single-PR submit.

Not stored (derived on read): `sample_viewed` (decision 169), cluster status, member CI / risk / sensitive / draft / mine / Done / Snoozed (from `pr_cache`, `pr_local`).

### 4.2 Bulk write path and retry (`bulk_step`, `action_log`; not `submit_step`)

- **Own write path.** The bulk engine does not call the single-PR submit (`submit_sequenced`, `POST /api/prs/{key}/review`): that path claims my pending line drafts, keeps one `submit_step` run per PR that it deletes on success, on a changed verdict / summary or after 24 h, and deletes my review draft on success (`crates/server/src/submit.rs:716-728, 785-792`). Bulk calls the forge adapter directly (`ForgeAdapter::submit_review`, `set_verdict`, `post_comment`) per `bulk_step`, adds the disclosure footer itself (`disclosure.rs`), and writes `action_log` through `audit::record_in` with `bulk_id`. It never reads or writes `submit_step`, `draft_review` or `draft_comment`. It does set `last_reviewed_head_sha` after a posted verdict (decision 87), as the single-PR path does.
- **Roles.** `bulk_step` = what is left to do; `action_log` = audit record, one row per posted or failed step, `bulk_id = "bulk-NNNN"`; `submit_step` is unrelated.
- **Run.** Per step: `pending` → `posting` (with `started_at`, written before the call) → `posted` (+ `remote_id`) / `failed` (+ `error`). Steps of one item run in the order of 4.1; a failed step stops that item's later steps.
- **Start-up.** Runs still `running` become `interrupted`; their `posting` steps become `unknown` (the call may have reached the forge). Nothing runs by itself (like decision 124).
- **Confirming `unknown`.** Never re-sent blind. "Check" in the run dialog (and automatically at the start of a retry) reads the PR once and decides per step:
  - GitHub `review`: my reviews on the PR; one with the wanted state at `commitOID = head_sha`, submitted at or after `started_at` → `posted` with its id, else `failed`.
  - `comment` / `note` (both forges): my PR-level comments created at or after `started_at` whose body equals the sent body (body + footer are deterministic from `bulk_run.body`) → `posted`, else `failed`.
  - Bitbucket `verdict`: my participant state (approved / changes requested) on the PR → `posted` if it matches, else `failed`.
  - The read fails → stays `unknown`, row shows "may have been posted, check the PR". If the adapter lacks a read needed here, the coder reports `QUESTION:`.
- **Retry** (`POST /api/bulk/runs/{id}/retry`, from the run dialog or the audit entry): first confirms `unknown` steps, then re-sends only `failed` steps; `posted` steps are skipped, so a retry never posts twice. Approve and request changes re-run eligibility first (head moved → the item gets `left_out = changed_since_check`, its unsent steps are dropped). New `action_log` rows carry the same `bulk_id`.
- **Prune:** none in M7 (decision 128 puts pruning in M9).

### 4.3 Other model changes (no SQL)

- `InboxRow` gets `clusters: Vec<ClusterBadge { id, title, kind }>`, ordered by kind precedence (bot bump, author batch, same title, diff shape), then size.
- `AuditAction`: `local.done`, `local.snooze`, `local.tag` (decision 179).
- `JobKind::ClusterSummary` / `RunKind::ClusterSummary`, serde `cluster-summary` (plan 4.7).
- New ts-rs types: `ClusterKind`, `ClusterSummary`, `ClusterDetail`, `ClusterMember`, `ClusterBadge`, `Equivalence`, `BumpInfo`, `JumpClass`, `BulkAction`, `BulkPreview`, `BulkTarget`, `BulkExcluded`, `ExcludeReason`, `BulkRun`, `BulkItem`, `BulkStep`, `BulkStepState`, `ClusterSummaryOutput`. Regenerate with `TS_RS_EXPORT_DIR=<dir> cargo test -p prr-core -p prr-forge -p prr-ai -p prr-server -- export_bindings`, checked by `scripts/check-types.sh`.

## 5. Clustering (`crates/core/src/cluster.rs`, pure functions)

Input: every inbox row in `pr_cache` (decision 175): title, author + `is_bot`, repo, forge, paths, additions, deletions, created, head sha, head branch if present. Every kind is evaluated for every PR; a PR joins each group it matches (decision 174).

1. **Bot bump** (`bot_bump`): author is a bot (`Author.is_bot`, or login / display name in `dependabot`, `renovate`, `renovate-bot`, `snyk-bot`, `depfu`; Bitbucket always sets `is_bot = false`) and the title parses as a bump: `(?i)^(?:[\w()!:-]+:\s*)?(?:bump|update|upgrade)\s+(\S+)\s+(?:from\s+(\S+)\s+)?to\s+(\S+)`. Key: `package + to-version`.
2. **Author batch** (`author_batch`): same non-bot author, PRs in at least 2 repos, same head branch name; without a head branch: same title template within 72 h (decision 178). Key: `author + branch` or `author + template`, never a time, so the key stays when a member closes. Window rule: a PR joins when it was opened within 72 h of another open member (chained). If one key yields several separate groups, the group that holds the most members already in the stored cluster keeps the key (else the largest); the others are not clustered under this kind (they can still match same title).
3. **Same title** (`same_title`): same title template: lower-case, trim, versions (`\d+(\.\d+)+[\w.-]*`), hex runs of 7+, numbers, `#123` refs and quoted text replaced with `*`. Key: template.
4. **Same diff shape** (`diff_shape`): same sorted set of path patterns (last two segments, digits replaced) and the same additions / deletions. Key: hash.

Minimum 2 active (open, not removed) members; smaller groups are hidden, not deleted. Two groups with exactly the same member set keep only the one of the higher-precedence kind (avoids duplicate clusters, e.g. a bot bump that is also same title). Recompute after each sync (`crates/server/src/sync.rs`): upsert by signature, add new members, drop closed PRs, never re-add `removed` members.

**Representative:** `cluster.representative` if set and open, else smallest diff (additions + deletions), then oldest (decision 177). Drafts and my own PRs can be the representative (it is a diff reference); they are still never approved (section 7). Changing it clears that cluster's equivalence and picks.

**Bump info** (`bot_bump` only): package, lowest `from` and the `to`, jump class by semver (major / minor / patch; unparsable = "Version change"), changelog link = first URL in the representative's PR body containing `releases` or `changelog` (case-insensitive), from the existing PR detail call; hidden when none.

## 6. Equivalence and sampling

### 6.1 Equivalence (`crates/core/src/equivalence.rs`, pure; fetch in server)

Runs when I press "Check equivalence" or open a cluster whose results are stale (a head moved); never on sync. A PR in several clusters is compared once per cluster, but its patches are fetched once (existing review LRU cache). Fetch: `list_files` + `file_patch` for the representative and each member, sequential per forge. Cap: more than 300 files or 20 000 changed lines → `Deviates` "too large to compare".

Normalize per file: key = path; lines = `+` / `-` lines only, whitespace trimmed; tokens: versions → `<ver>`, hex 7+ → `<sha>`, `sha\d+-[A-Za-z0-9+/=]+` → `<hash>`, URLs containing a version → `<url>`. Lockfiles get the same normalization and the same exact multiset compare as every other file, no extra filtering (decision 180). Same = same set of file keys and, per file, the same multiset of normalized `+` lines and of `-` lines.

Reason (first difference, at most 100 chars): `adds <path> (not in representative)`, `misses <path>`, `extra line in <path>: <line>`, `line missing in <path>: <line>`, `too large to compare`, `could not load diff: <error>`.

### 6.2 Sampling (per cluster)

- Pool = active `Same` members of this cluster, minus the representative, minus members that can never be approved (`your own PR`, `draft`, decision 182). These are the PRs the sample vouches for.
- Forced picks: pool members with a sensitive path (decision 52/142 globs, lockfiles included, decision 185) are always picked, on top of the chosen size. The bulk hold ignores lockfiles (171); the forced pick does not.
- Suggested size: `max(2, ceil(0.10 × pool))`, capped at the pool size (decision 173); shown "Suggested: N (10 %, min 2)" with "Use suggested". Size is mine (`cluster.sample_size`), stepper `−` / `+`, keys `[` / `]`, range 0..pool.
- Pick: random among non-forced pool members when the size is set or changed, stored in `cluster_member.sampled`. Re-pick redraws only unviewed picks. Lowering the size drops unviewed picks first.
- Tick: green when every file of the member is viewed at its current head (GitHub native viewed via `pr_viewed_files`, Bitbucket `file_viewed`; same source as the review screen). Viewing a PR counts in every cluster it is in. States `✓ viewed`, `to open`, `not picked`.
- Sample done = every pick viewed.

## 7. Eligibility and safety checks (`cluster.rs`, pure `eligibility(...)`)

Approve is judged per cluster. From the cluster screen: the open cluster. From the inbox: a PR is eligible if it is eligible in at least one of its clusters (decision 184); the reason shown otherwise comes from the cluster where it got furthest; no cluster → `not in a cluster` (decision 172). Checks in order, first failure wins:

| Check | `ExcludeReason` text | Why |
| --- | --- | --- |
| Open | `not open` | |
| Not my own PR | `your own PR` | forges do not allow approving or requesting changes on your own PR; mine are clustered (decision 175) but never targets |
| Not a draft | `draft` | decision 182, both forges |
| Head unchanged since preview | `changed since check` | |
| In a cluster | `not in a cluster` | decision 172 |
| Equivalence `Same` at current heads, or is the representative | `deviates from its cluster` / `not checked` | |
| Representative reviewed in full (all files viewed at its head) | `representative not reviewed` | |
| Sample done | `not sampled yet` | |
| CI green (`CiState` success; pending and none fail) | `CI failing` / `CI pending` / `no CI` | |
| No sensitive path, lockfile globs ignored (decision 171); paths known | `sensitive path: <glob>` / `paths not known yet` | |

Done / Snoozed members are not left out for that (decision 183): they are eligible when every check passes, and the confirm dialog's Note column says `Done` / `Snoozed`. Request changes: open, not mine, head unchanged; body required. Comment: open, head unchanged; body required (mine allowed). Done / Snooze / Tag: no checks.

## 8. AI pattern summary (`cluster-summary` job, decision 176)

Built on the M5/M6 job layer exactly like DraftText (`start_draft_text` in `crates/server/src/ai/jobs.rs`):

- **Start**: button "Summarize with AI" in the pattern box, then the existing AI confirm (plan 3.15) with count 1. `POST /api/clusters/{id}/summary` → `{ runId }`. Never started by sync, by opening the screen, or by a bulk run (decision 14). Engine and model = saved choice (decision 15); priority `Origin::Pr` (open screen). One queued or running summary per cluster (409 like a duplicate draft-text); "Run again" after done (decision 129 pattern).
- **Run row**: `ai_run` with `kind = 'cluster-summary'`, `pr_key` / `head_sha` = the representative's (columns are NOT NULL); `cluster.summary_run_id` points at the newest run. The jobs panel shows it as kind `Cluster` on the representative row (`ai-jobs.html`; N6).
- **Context** (`crates/server/src/ai/context.rs`, new `cluster` builder): `cluster.json` with kind, signature, bump info, and per member repo, number, title, author, CI, equivalence and reason; `pr/meta.json` and the representative's diff files as in the review context. Secrets masked (decision 127); no size limit (decision 113). PR text fenced as untrusted.
- **Prompt** `crates/ai/src/prompts/cluster-summary.md`: describe the shared change in 1-3 sentences and list notable member differences from the given reasons. Never says the change is safe or ready to approve (M6 A9).
- **Output schema** (`crates/ai/src/schema.rs`): `{ summary: string, differences: [{ pr: string, note: string }] }`, validated like DraftText, stored in `ai_run.summary` as JSON.
- **Shown**: pattern box text with AI colour, "AI · <engine> · <age>", stale marker when the representative head moved. Never posted; not prefilled into the shared comment.
- **Restart**: queued/running → cancelled "prr restarted" (decision 124).
- **Testkit**: fake CLI recognises `cluster.json` in the working dir and returns a canned summary; env `PRR_FAKE_AI_CLUSTER_FILE` overrides it (as `PRR_FAKE_AI_DRAFT_FILE`).

## 9. Server API (`crates/server/src/clusters.rs`, `bulk.rs`, `pacer.rs`)

| Route | Purpose |
| --- | --- |
| `GET /api/clusters` | list: id, kind, title, member count, eligible count, risk mix, CI mix, forges, status (not started / representative reviewed / sampled / done) |
| `GET /api/clusters/{id}` | detail: signature, bump info, AI summary, representative + viewed progress, members (equivalence, reason, CI, risk, sensitive, sampled, viewed, draft, mine, Done/Snoozed, other clusters), safety checks, suggested sample |
| `PUT /api/clusters/{id}` | `{ representative?, sampleSize? }` |
| `POST /api/clusters/{id}/check` | run equivalence; SSE `cluster.check` progress |
| `POST /api/clusters/{id}/repick` | redraw unviewed picks |
| `POST /api/clusters/{id}/summary` | start AI summary (section 8) |
| `DELETE /api/clusters/{id}/members/{prKey}` | remove member from this cluster only |
| `POST /api/bulk/local` | `{ prKeys, done? , snoozeUntil?, tags? { add, remove } }`, max 200, one transaction, writes `bulk_run` (state finished) + `bulk_item` + `local.*` audit rows |
| `POST /api/bulk/preview` | `{ action: approve | request_changes | comment, prKeys, clusterId? }` → `{ targets[{prKey, headSha, forge, repo, title, ci, risk, note}], excluded[{prKey, reason}], posting {github, bitbucket}, confirmPhrase? }`. No row written |
| `POST /api/bulk/runs` | `{ action, clusterId?, targets[{prKey, headSha}], body?, confirm? }`; re-runs eligibility; 400 on missing/wrong `confirm` above 10; writes `bulk_run` + `bulk_item` (targets and left-outs); 202 `{ runId }` |
| `GET /api/bulk/runs/{id}` | run + items; SSE `bulk.progress` per item |
| `POST /api/bulk/runs/{id}/check` | confirm `unknown` steps by reading the PRs (4.2) |
| `POST /api/bulk/runs/{id}/retry` | confirm `unknown`, then re-send `failed` steps only (4.2) |

Run engine: one forge run at a time (409 `bulk_busy`). Items in `position` order, steps through the bulk write path of 4.2 (adapter calls, never the single-PR submit or my drafts); GitHub with `commitOID` = stored head. Shared body gets the disclosure footer (decisions 8, 10); Bitbucket approve also posts the note comment (decision 11). `POST /api/bulk/runs/{id}/check` confirms `unknown` steps (4.2). Pacer per account: GitHub min gap 750 ms, honours `retry-after` / reset (4.5). No code path from AI output to a bulk write (4.9).

## 10. UI

- **Inbox** (`web/src/pages/inbox/*`): A1-A4. Enable the bulk bar buttons (`InboxPage.tsx`; update `InboxPage.test.tsx:258-272`). Tag uses `TagPopover` with many targets; Snooze reuses the inline popover. `x` goes live in `keys/registry.ts`. `Cluster ▾` chip in `Toolbar.tsx` enables group-by cluster.
- **Bulk confirm / run** `web/src/pages/bulk/BulkDialog.tsx`: phases form → running → result like `review/SubmitDialog.tsx`; used from inbox, cluster screen and audit (retry). Rows with an `unknown` step show "may have been posted, check the PR" and a Check button (4.2); Retry is enabled only for `failed` steps.
- **Bulk screen** `web/src/pages/bulk/BulkPage.tsx` (+ `ClusterList.tsx`, `ClusterDetail.tsx`, `PatternBox.tsx`, `SamplePanel.tsx`, `MemberTable.tsx`): routes `/bulk`, `/bulk/:id` in `router.tsx`, replaces `LaterPage` for bulk (update `Shell.test.tsx`). Member table adds a "Note" for draft / mine / Done / Snoozed and an "also in N clusters" hint. Keys: `j`/`k`, `Enter`, `x`, `o`, `[`/`]`, `Shift+A`, `Shift+R`, `Shift+C`, `e`, `Delete`.
- **AI**: pattern box button and text; jobs panel label `Cluster` for the new kind (`web/src/pages/ai/*`).
- **Review cluster mode**: `?cluster=<id>` (`review/Header.tsx`, `ReviewPage.tsx`).
- **Audit**: bulk filter from server run list (`GET /api/bulk/runs?limit=`), not only loaded rows (`AuditPage.tsx:67-72`); entry shows Retry when the run has failed items.
- API module `web/src/api/bulk.ts`, `api/clusters.ts`; hooks in `hooks.md`; CSS hooks already in `theme/base.css:161-274`.

## 11. Test plan

- **Core unit**: bump parse (dependabot, renovate, Bitbucket bot names), jump class, title template, author batch by branch and by 72 h window, one PR in several clusters, identical member sets deduped, min 2, removed not re-added, signature stability, representative pick; normalization, lockfile exact compare (decision 180), each reason, size cap; sample pool excludes mine/draft, 10 % min 2 suggestion, forced sensitive picks incl. lockfiles (185), lockfiles not sensitive for hold (171); eligibility one test per reason, any-cluster rule; V8 migration on `Db::open_in_memory()`, `bulk_item` state transitions, start-up marks `interrupted`.
- **Server** (`tests/clusters.rs`, `tests/bulk.rs`, `tests/ai_jobs.rs`; `httpmock` + `prr_testkit::FakeGitHub`, fake Bitbucket): clusters after sync incl. drafts and mine; check Same + Deviates; preview left-outs (mine, draft, not in a cluster, CI, deviates); typed confirm; head moved; pacing gap with paused tokio clock; GitHub 429 then success; Bitbucket note 429 → retry posts only the note; retry twice never posts a step twice; restart mid-run → run `interrupted`, `posting` step → `unknown`; check finds the review (GitHub, matching `commitOID` and time) / comment by body / Bitbucket participant state → `posted`, not found → `failed`, read error → stays `unknown`; retry confirms `unknown` before sending; a bulk approve with my own draft review and pending line drafts on the same PR leaves `draft_review`, `draft_comment` and `submit_step` untouched and posts none of my drafts; author-batch cluster keeps its id, representative and removals after its oldest member closes; audit rows share `bulk_id`; one run at a time; local bulk writes `local.*`; cluster summary start, duplicate refused, fake output stored, never auto-started on sync.
- **Web unit** (vitest + Testing Library): range select, `x`, select all; badge `+N` and `c` cycling; confirm typed confirm, left-out list, Mod+Enter; run retry and interrupted warning; sample panel; pattern box states.
- **E2E**: `web/e2e/bulk.spec.ts` flow (select 3 → Done; cluster → representative → sample → approve eligible → result; summarize with fake AI); `web/e2e/m7shots.spec.ts` (`@shots`, before/after, light and dark).

### 11.1 Work packages

| WP | Scope | Files (main) | Tests | Needs |
| --- | --- | --- | --- | --- |
| WP0 | Before screenshots: `m7shots.spec.ts` on the unchanged UI (inbox with selection, `/bulk` placeholder, audit, jobs panel), prefix `before` | `web/e2e/m7shots.spec.ts` | runs | - |
| WP1 | V8 migration, `cluster.rs` (grouping, representative, bump info, sample suggestion, eligibility), `equivalence.rs`, `bulk_run` / `bulk_item` / `bulk_step` store functions (step transitions, start-up `posting` → `unknown`), `AuditAction` `local.*`, types | `core/migrations/V8__bulk.sql`, `core/src/db.rs`, `cluster.rs`, `equivalence.rs`, `bulk.rs`, `write.rs`, `model.rs` | core unit | - |
| WP2 | Server clusters: recompute after sync, cluster routes, equivalence fetch, viewed progress, `InboxRow.clusters` | `server/src/clusters.rs`, `sync.rs`, `inbox.rs`, `lib.rs` | `tests/clusters.rs` | WP1 |
| WP3 | Server bulk: pacer, `bulk/local`, preview, runs, own write path per `bulk_step` (4.2), check of `unknown` steps, retry, start-up `interrupted`, SSE, audit `bulk_id`. Does not change `submit.rs` | `server/src/bulk.rs`, `pacer.rs`, `audit.rs`, forge adapter reads if missing (QUESTION first) | `tests/bulk.rs` | WP1 |
| WP4 | AI cluster summary: job kind, context builder, prompt, schema, route, testkit fake | `ai/src/types.rs`, `schema.rs`, `prompts/cluster-summary.md`, `server/src/ai/{jobs,context,routes}.rs`, `testkit/src/ai.rs` | `tests/ai_jobs.rs`, `ai_routes.rs` | WP1 |
| WP5 | Inbox UI: select, bulk bar, badges, group-by, `c` | `web/src/pages/inbox/*`, `keys/registry.ts`, `api/bulk.ts` | vitest | WP2, WP3 types |
| WP6 | Bulk confirm / run dialog, audit filter and retry | `web/src/pages/bulk/BulkDialog.tsx`, `audit/AuditPage.tsx` | vitest | WP3 |
| WP7 | Bulk screen, pattern box with AI summary, sample panel, bump header, review cluster mode, jobs label | `web/src/pages/bulk/*`, `router.tsx`, `review/*`, `pages/ai/*`, `hooks.md` | vitest, `bulk.spec.ts` | WP2, WP4, WP6 |
| WP8 | After screenshots, full checks once, docs (plan status, this spec) | - | CI set | all |

Order: WP0 first. WP1. Then WP2, WP3 and WP4 in parallel (separate files; WP3 gets cluster data through the eligibility function of WP1 and a small lookup trait, so it does not wait on WP2). Then WP5 and WP6 in parallel. Then WP7. Then WP8.

## 12. Decided (round 1)

| Spec Q | Decision | Effect |
| --- | --- | --- |
| Q1 | 169 | V8 `cluster` + `cluster_member`; `sample_viewed` derived |
| Q2 | 170 | Own `bulk_run` + `bulk_item` tables (plus `bulk_step`, review fix); columns confirmed by 181 |
| Q3 | 171 | Bulk hold ignores lockfile globs; risk and equivalence still use them |
| Q4 | 172 | No inbox approve outside a cluster; reason `not in a cluster` |
| Q5 | 173 | Suggested sample 10 %, min 2 |
| Q6 | 174 | A PR can be in many clusters |
| Q7 | 175 | Every inbox row clustered, min 2 |
| Q8 | 176 | AI pattern summary built now, user-started |
| Q9 | 177 | Representative: smallest diff, then oldest |
| Q10 | 178 | Author batch fallback: same author + title template within 72 h; configurable later |
| Q11 | 179 | Local bulk actions at once, no confirm, `local.*` in `action_log` |
| Q12 | 180 | Lockfiles compared by exact normalized lines |

## 13. Decided (round 2)

| Spec N | Decision | Effect |
| --- | --- | --- |
| N1 | 181 | V8 with five tables exactly as in 4.1; bulk has its own write path (4.2) |
| N2 | 182 | Drafts left out of bulk approve and request changes on both forges, reason `draft` |
| N3 | 183 | Done / Snoozed members stay eligible, Note column says so |
| N4 | 184 | Inbox approve: eligible when any one of the PR's clusters passes |
| N5 | 185 | Every sensitive path, lockfiles included, forces a pick; 171 only lifts the hold |
| N6 | 186 | One AI summary run per cluster, on the representative |
