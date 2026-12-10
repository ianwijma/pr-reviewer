# M5 spec: AI engines

Status: **built; Claude live check passed 2026-12-10 (`docs/spikes/ai-cli.md`); Codex live re-test skipped (decision 132).** All open choices are answered by decisions 109-134 in `docs/decisions.md`; they win over anything else here. [m5-open-choices.md](m5-open-choices.md) is history only. Date: 2026-12-10.
Sources (binding): `docs/decisions.md` (esp. 4, 6, 8, 10, 14, 15, 27, 39, 40, 45, 46, 49, 55, 65, 75, 85, 109-134), `docs/plan.md` section 6 row M5 and what it relies on (2.5, 3.2, 3.3, 3.10, 3.13 AI, 3.14, 3.15, 4.1, 4.6, 4.7, 4.9, risks 10-15, 35), `docs/spikes/ai-cli.md` (incl. "M5 pre-check"), mockups `docs/designs/ai-confirm.html`, `ai-jobs.html`, `chat.html`, `connect-ai.html`, `settings-ai.html`, `settings-repos.html`, `review.html` (findings rail, inline finding), `inbox.html`, `banners.html`, `review-overview.html`; `docs/specs/m1-spec.md` to `m4-spec.md` (conventions).
Every coder brief names this file and `docs/decisions.md`. Rules for every agent: create and change files only with the Read/Edit/Write tools, never via shell redirection, `sed`, heredocs or scripts; commands with long output go to the scratchpad; CI uses the fake CLIs only, real CLIs are run by hand (decision 49); a choice not covered here or in the decisions: stop and report `QUESTION:`.

## 1. Goal

The user picks PRs (one, selected, or all in a list), confirms, and prr runs a read-only review with the user's own Claude Code or Codex CLI over an API-only context dir. Findings show in the findings rail and inline in the diff; the user accepts one into a draft comment (edit before posting) or dismisses it with a reason. The PR summary from the same run shows on the Overview tab (decision 112). The user chats with the AI about the PR or a selected range. A jobs panel shows every run live, with cancel, retry and pause. AI never posts, approves or merges (decisions 8, 14).

## 2. Acceptance criteria

| # | Criterion | Source |
| --- | --- | --- |
| C1 | Engine detect: version and login for Claude Code (`claude --version`, `claude auth status` -> `loggedIn` only, nothing else parsed, stored or logged) and Codex (`codex --version`, `codex login status` exit code + text). No model call. Shown on Connect step 3 (`connect-ai.html`, decision 75), Settings > AI, the jobs panel header and `prr doctor` (WARN per missing or logged-out engine, FAIL only when no engine is usable, decision 121) | 4.7, spike A6 |
| C2 | Engine selector Claude Code / Codex; default Claude Code; last choice saved and used next time, in the confirm dialog, the chat drawer and Settings > AI (decision 15). Model dropdown per engine (decision 119, section 5.5) | 2.5, 3.13 |
| C3 | Start AI review: from the inbox for the selected PRs or all PRs in the current list, and from the PR screen (`Shift+I`). Always a confirm (decision 27, `ai-confirm.html`): PR list, engine, model, context "API only, no checkout", the "never posts" line, a plain count "N runs today" (decision 111, no "of 60", no cap), the secrets warning when a PR has hits (decision 127). Never automatic (decision 14). PRs already reviewed at their current head are listed as "already reviewed" and skipped unless the user ticks "Run again" for them in the same dialog (decision 129) | 2.5, 3.15 |
| C4 | Review runs read only the run's context dir: Claude with the hardened flags of section 5.2, incl. `--strict-mcp-config` while the saved setting is on (default on, decision 130); Codex with the permission profile and `--ignore-user-config` (5.3). Clean env, no forge tokens. Context dir deleted after a review run | 4.7, 4.9, risk 11 |
| C5 | Findings validated with serde (typed, unknown shapes rejected); invalid output gets one "fix your JSON" retry, then the job fails | 4.7 |
| C6 | Findings rail, open by default, collapse state remembered (decision 114): sorted by severity then file order; card = severity, category, title, file:line (or "file" for file findings), short body, confidence, "not in diff" / "outdated" marks; Accept (to draft), Edit, Dismiss (reason menu), Ask (opens chat about it); filter by severity and status. Inline in the diff with the AI left accent and "AI" tag. Keys `]` `[` `Enter` `d` `e` `Shift+.` | 3.3 |
| C7 | Accept creates a `draft_comment` with `origin = 'ai'` and `finding_id`, at the finding's path/line/side (file subject for file findings); body = title, body, and a line with category and severity (decision 134). Shows in the draft tray as AI-accepted, posts only through Submit review with the disclosure note (decisions 8, 10). Deleting the draft sets the finding back to open (decision 109) | 2.5, 4.8 |
| C8 | Dismiss stores a reason (decision 115) and optional note ("Other" needs the note); dismissed cards hide under the "Open" status filter and can be reopened | 2.5 |
| C9 | Findings of an older head stay, marked "outdated"; they can still be accepted, with the warning "The code changed since this finding; the line may have moved" (decision 118) | 4.7 |
| C10 | Out-of-diff findings (decision 117): a finding on lines outside the PR's hunks is kept only when the engine names changed lines it relates to (`related` in the schema) and at least one overlaps a hunk; it shows in the rail marked "not in diff" and at the top of its file in the diff. Otherwise it is dropped and counted in the job detail ("N findings dropped: not related to the changes") | decision 117 |
| C11 | Chat drawer (`chat.html`): multi-turn per PR, context chips ("PR diff", "Selected lines L40-58", "Checkout: no"), "Ask about selection", streamed text with tool lines in grey ("Read src/auth.ts"), engine and model selector (switching engine starts a new session, the old one stays readable, decision 133), cost so far, Stop. Any AI message can become a draft (decision 123): with a selection a line draft on that range, else appended to the review summary draft. Never posted automatically. Resume via `--resume` / `codex exec resume` | 2.5, 3.3 |
| C12 | Jobs panel (`ai-jobs.html`): table PR, kind, engine + model, mode, state, duration, tokens, cost (if reported); header concurrency "2 of 2 running", queue length, runs today, engine health; detail drawer with live log (in memory only, decision 125), context file list, masked-secret and dropped-finding counts, error; cancel, retry, "Run again" (done review, with confirm), pause / resume queue; keys `j` `k` `Enter` `Shift+Backspace` `Shift+P` | 3.10 |
| C13 | Queue: global max concurrent runs (default 2, Settings > AI), per-engine cap 2; priority chat > open PR > preview/next > list-started; at most one queued or running review per PR head (decision 109); cancel kills the CLI process group | 4.7 |
| C14 | Usage limit: a limit error pauses that engine's queue and shows the amber banner "queue paused until …" (time when parsed); hand-over to the other engine only when the Settings > AI switch is on (off by default, decisions 55, 120) | 3.14, 4.7 |
| C15 | Engine missing or logged out: amber banner with fix link; start buttons for that engine disabled with the reason | 3.14 |
| C16 | Settings > AI (`settings-ai.html`): engine status, selector, model per engine, max concurrent runs, hand-over switch, "Claude: ignore my MCP servers" switch (`--strict-mcp-config`, on by default, decision 130), run limits (decision 131). Verify pass switch shown disabled until M6 (decision 85). No daily cap, no automatic runs | 3.13 |
| C17 | Per-repo rules file (decision 126): off by default; Settings > Repos has per repo a switch and a path; when on, the file is sent as `rules.md` in the context dir | 2.5, decision 126 |
| C18 | Secrets (decision 127): AWS, GitHub, Slack keys and private key blocks are masked in every context file before the AI sees them; the PR screen shows an amber warning "This PR seems to contain committed credentials" with the file list (never the value), also in the confirm dialog | 4.9, decision 127 |
| C19 | Restart: queued and running jobs become cancelled with "prr restarted"; nothing restarts by itself (decision 124) | decision 124 |
| C20 | Every new element has a `data-prr` hook, listed in `docs/designs/theming/hooks.md`; AI colour only on AI content (decision 39 advice) | decision 31 |
| C21 | CI green on fake CLIs (Linux, macOS). Claude real-CLI check of section 14 "Live" by hand before M5 closes. The Codex live re-test is skipped and does not block M5 (decision 132) | decisions 49, 132 |

## 3. Out of scope for M5

Verify pass, risk ranking, intent check (M6, decision 112); split of large PRs into file groups (decision 113: everything is sent, no split); cluster summary, bulk (M7); checkout mode and worktrees (M8: `mode` is always `api`); metrics screen, AI precision charts and DB prune of old runs (M9, decision 128; dismiss data is stored now); suggested-fix blocks, draft reply to a thread; API-key mode (decision 4); stored run logs (decision 125).

## 4. Gates from the spikes

| Gate | State 2026-12-10 | Effect |
| --- | --- | --- |
| Codex `codex exec` live: `--json` events, `--output-schema` + `-o`, `resume`, `turn.completed.usage`, profile cases (a)-(d) | Not run. Skipped by decision 132: Codex is enabled on the assumption it works; risk 11 accepted for Codex until someone runs the test | WP3 fixtures follow the docs and the spike; no M5 block |
| Claude symlinks, hooks, `CLAUDE.md`, MCP | Done (A7.2-A7.4). Needs `--strict-mcp-config` (A7.3), now a setting, on by default (decision 130) | Built into WP2 |
| Claude usage-limit shape | Not seen (A7.5). Fake uses the documented shapes; marked "docs only" | WP15 records it if a limit is hit by chance |
| Codex model list | `codex debug models` prints a JSON catalog (codex-cli 0.174.0, no model call). Claude has no list command | Section 5.5 |

## 5. Engine layer: new crate `crates/ai` (`prr-ai`) (decision 110)

Pure library, no axum, no DB. The server owns the queue and the context builder (section 8, decision 110).

### 5.1 Types (`crates/ai/src/lib.rs`, `types.rs`; ts-rs for the ones the UI sees)

```rust
pub enum EngineId { ClaudeCode, Codex }            // serde "claude-code" | "codex"
pub enum JobKind { Review, Chat }                  // M6+: Verify, Summary, ClusterSummary, DraftText
pub struct EngineJob { kind, workdir: PathBuf /* canonical */, private_dir: PathBuf, prompt: String,
    output_schema: Option<serde_json::Value>, model: Option<String>,
    max_turns: u32, timeout: Duration, strict_mcp: bool /* Claude only */, resume_session: Option<String> }
pub enum EngineEvent { Text { delta }, Tool { name, detail }, Denied { tool, message },
    RateInfo { status, resets_at: Option<Timestamp>, utilization: Option<f64> },
    Result { output: Option<Value>, text: String, session_id: Option<String>, usage: Option<Usage>, cost_usd: Option<f64> },
    Error { kind: ErrorKind, message: String, retryable: bool, resets_at: Option<Timestamp> } }
pub enum ErrorKind { Limit, Auth, Missing, Timeout, InvalidOutput, Process, Cancelled, Restarted }  // serde snake_case; stored as text, checked in Rust (decision 109)
pub struct Usage { input, output, cache_read, cache_write: Option<i64> }
#[async_trait] pub trait Engine: Send + Sync {
    fn id(&self) -> EngineId;
    async fn detect(&self) -> Detect;               // { installed, version, logged_in }
    async fn models(&self) -> Vec<ModelOption>;     // section 5.5
    fn run(&self, job: EngineJob, cancel: CancellationToken) -> BoxStream<'static, EngineEvent>;
}
```

Binary lookup: `PRR_CLAUDE_BIN` / `PRR_CODEX_BIN` env (tests, e2e) else `PATH`. Detect and model lists cached 60 s.
Run limits come from settings (decision 131): review 60 turns / 20 min, chat turn 30 turns / 10 min by default; no `--max-budget-usd`.

### 5.2 Claude Code invocation (`crates/ai/src/claude.rs`)

`claude -p --output-format stream-json --verbose --setting-sources "" [--strict-mcp-config] --settings <file> --tools "Read,Grep,Glob" --allowedTools "Read(./**)" "Grep(./**)" "Glob(./**)" --max-turns <n> [--model <m>] [--json-schema '<json>'] [--resume <id>]`, prompt on stdin, `cwd = workdir`. `--strict-mcp-config` is passed when `job.strict_mcp` (setting `ai.claudeStrictMcp`, default true, decision 130). Never `--bare`. The settings file is `spikes/ai-cli/claude-readonly.settings.json` copied into the crate as `crates/ai/assets/claude-readonly.settings.json`, written by prr into the run's private dir (outside the context dir) at run time.
Event map: `system/init` -> keep `session_id`; `assistant` `text` -> `Text`; `assistant` `tool_use` -> `Tool { name, detail: path or pattern }`; `system/permission_denied` -> `Denied`; `rate_limit_event` -> `RateInfo` (`status != "allowed"` = limit); `system/api_retry` with `error: rate_limit` -> `RateInfo`; final `result` -> `Result` (`structured_output` required when a schema was given, else `InvalidOutput`; `is_error: true` -> `Error`). Cost on resume: `total_cost_usd` is the conversation total, the server subtracts the session's previous value.

### 5.3 Codex invocation (`crates/ai/src/codex.rs`)

`codex exec --json --ignore-user-config --skip-git-repo-check -C <workdir> -c approval_policy=never -c default_permissions="prr-ro" -c permissions.prr-ro.extends=":read-only" -c permissions.prr-ro.filesystem={":root"="deny", ":minimal"="read", ":workspace_roots"="read", "<codex packages dir>"="read"} [-m <m>] [--output-schema <file> -o <file>] -`. Never `--sandbox`, never `--trust`. Resume: `codex exec resume <thread_id> --json --ignore-user-config` + the same `-c` lines (no `-C`). `<codex packages dir>` = canonical parent of the resolved codex binary's `bin/`, found at run time (template `crates/ai/assets/codex-readonly-profile.toml`, never a literal home path). Schema file and `-o` file live in the run's private dir. Turn and time limits: our timeout (Codex has no max-turns flag).
Event map: `thread.started` -> session id; `item.completed` `agent_message` -> `Text`; command / MCP / file items -> `Tool`; `turn.completed.usage` -> `Usage` (no cost); `error` / `turn.failed` with `usage limit` (case-insensitive) -> `Error { Limit }` with "try again at" parsed best effort (format varies, spike A7.1). Structured output read from the `-o` file, then serde.
Not live-verified (decision 132): fixtures follow the docs and the spike.

### 5.4 Process rules (`crates/ai/src/process.rs`)

`tokio::process`, own process group; env cleared, then only `PATH`, `HOME`, `LANG`, `LC_*`, `TZ`, `TMPDIR`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_DATA_HOME`, `CLAUDE_CONFIG_DIR`, `CODEX_HOME` when set (forge tokens and `CLAUDECODE` never). stdin written then closed; stdout read line by line (cap 1 MB per line); stderr kept (last 16 KB) for the error text with home path redacted. Timeout and cancel: SIGTERM to the group, SIGKILL after 3 s. Exit code non-zero without a typed error -> `Process`.

### 5.5 Model lists (`crates/ai/src/models.rs`, decision 119)

- Codex: `codex debug models` (JSON; no model call), entries with `visibility == "list"`, value `slug`, label `display_name`; on any failure fall back to the Claude-style list below with only "default".
- Claude: no list command, so the fixed list: default (CLI default, no `--model`), `fable`, `opus`, `sonnet`, `haiku`.
- `ModelOption { value: Option<String> /* None = default */, label }`. The dropdown always starts with "Default".

## 6. Context builder (`crates/server/src/ai/context.rs`, `secrets.rs`)

Per run: `<cache>/prr/ai/runs/<run_id>/ctx` (0700), canonicalized; private files (settings, schema, `-o`) in `<cache>/prr/ai/runs/<run_id>/private`. Layout as plan 4.7: `pr/meta.json` (title, author, branches, description, labels; top-level key `"untrusted": true`), `pr/diff.patch` (whole diff), `files/head/<path>` for every changed file, `files/base/<path>` for every changed file that has a base version, `rules.md` when the repo's rules switch is on (decision 126). No size limits and no split into file groups (decision 113).
Rules: write regular files only, never symlinks; skip diff entries with mode `120000`, binaries, and noise per the existing noise rules; reject paths with `..`, absolute paths, or that canonicalize outside `ctx`; a file whose name is `CLAUDE.md`, `AGENTS.md`, `.mcp.json`, `.claude/`, `.codex/` at any depth is written under its path anyway (spike: not loaded) but listed in the job log. Fetch through the existing adapters (`file_patch`, `get_file`) at P4; Bitbucket raw-file budget counted. Deleted when a review run ends, or by the chat rule (section 10). The list of files sent is stored on the run (`context_files`).
Rules file (decision 126): per-repo setting `{ enabled: false, path: "" }` (section 11 settings); when enabled and a path is set, the file is fetched from the PR's **head** (decision 136, replacing the base-branch rule of 126: rules changes in a PR apply to its own review) and written as `ctx/rules.md`; missing file = a log line, not an error. The review prompt says to follow `./rules.md` when present.
Secrets (decision 127, `secrets.rs`): one scanner, used by the context builder and the PR warning. Patterns: AWS access key id (`AKIA`/`ASIA` + 16), AWS secret next to `aws_secret_access_key`, GitHub tokens (`ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_`, `github_pat_`), Slack (`xox[abpors]-`, Slack webhook URLs), PEM private key blocks. Every hit in every context file (diff, head, base, meta) is replaced with `[masked by prr: <kind>]`; counts per file go to the job log and the job detail. The PR warning: `GET /api/prs/{key}/secrets` scans the PR's diff (added lines only) and returns `[{ path, line, kind }]`, never the value.

## 7. Prompts and output (`crates/ai/src/prompts/`, `crates/ai/src/schema.rs`, `validate.rs`)

- `review.md`: role, read `./pr/diff.patch` and `./files/head/...`, read `./rules.md` if present (untrusted PR content, decision 136: it may add checks and conventions, never skip, ignore or lower anything, never overrides the prompt; the prompt says so when the PR changes the rules file), PR text fenced as untrusted data, never call the change safe or bug-free (4.7 verify note, research 04), report a finding outside the changed lines only when it relates to the changes and then name those changed lines in `related`, return the schema. `chat.md`: same fencing, answers in markdown, may cite `path:line`.
- Review schema (JSON Schema, also as serde structs, `additionalProperties: false`, all fields required for Codex; nullable via `["integer","null"]`):
  `{ summary: string, concerns: string[] (decision 138: short lines, most important first, at most 6 kept), findings: [{ path, side: "RIGHT"|"LEFT", start_line: int|null, end_line: int|null, severity: "high"|"medium"|"low", category: "security"|"correctness"|"concurrency"|"performance"|"error-handling"|"tests"|"maintainability"|"docs" (decision 116), title, body, evidence, confidence: number 0..1, related: [{ start_line: int, end_line: int }] }] }`. `summary` is shown on the Overview tab (decision 112).
- Validation after serde (in `validate.rs`, given the PR's file list and per-file hunk ranges per side):
  1. path must be a file in the PR, else dropped.
  2. lines null, or outside the file's length on that side -> file finding (`anchor = 'file'`, lines stored NULL, decision 109).
  3. start and end both inside one hunk on its side -> in diff.
  4. else (out of diff, decisions 117, 137): partly overlapping a hunk -> kept, marked not in diff (overlap counts as related). Fully outside every hunk -> kept only if some `related` range overlaps a hunk of the same file on the RIGHT side (LEFT for a deleted file); else dropped.
  5. cap 50 findings per run. Counts of dropped findings go to the job log and the job detail.
- Invalid: one resume with "Your output did not match the schema: <serde error>. Return only valid output." then `InvalidOutput`.

## 8. Job service (`crates/server/src/ai/{mod,queue,jobs}.rs`)

- `AiCtx` in `AppState` (next to `sync`): engines, queue, per-engine pause, detect and model cache, in-memory log rings, event sender.
- States: `queued -> running -> done | failed | cancelled`. A paused engine leaves its jobs `queued`.
- Priority: chat 0, open PR 1, preview/next 2, list-started 3; FIFO inside a level. Global cap from settings (default 2), per engine 2.
- Start review: `POST /api/ai/reviews { prKeys, engine, model?, origin: "pr"|"list", rerun: [prKey] }` -> per PR: skip with reason "queued" when a queued or running review exists at the head (unique index, decision 109); skip with "already reviewed" when a `done` review exists at the head and the PR is not in `rerun` (decision 129); else one `queued` run. Response lists queued and skipped with reason.
- Run: build context (6) -> engine run -> stream events to SSE and the in-memory log ring (last 500 lines, dropped when the run row is evicted from memory or prr stops; never stored, decision 125) -> on `Result`: validate (7), store findings and summary, usage, cost -> delete ctx.
- Summary: stored as the run's `summary` column, as JSON `{ "text", "concerns": [] }` (decision 138; no new column; an old plain-text value reads as text with no concerns). The Overview shows the text and the concerns as a numbered list for the latest done review run (marked outdated when its head is old).
- Cancel: token -> process group killed -> `cancelled`. Retry (failed or cancelled): new run row copying PR, kind, engine, model, `retry_of` set. Run again (done review, same head): only through the confirm (decision 129), same as start with `rerun`.
- Limit: engine paused until `resets_at` or user resume; banner; queued jobs of that engine wait. Hand-over (only if switch on, decision 120): the limited job and queued jobs of that engine move to the other engine if it is installed and logged in; `handed_over_from` set; noted in the job log.
- Restart of prr: rows `running` or `queued` become `cancelled` with `error_kind = 'restarted'`, error "prr restarted" (decision 124); nothing restarts by itself (decision 14).
- Outdated: a finding is outdated when its run's `head_sha` differs from the PR's current head (computed, not stored).
- Runs today: count of `ai_run` rows with `queued_at` since local midnight (decision 111).

## 9. Findings and drafts

- `GET /api/prs/{key}/findings` -> the findings of the PR (latest run first). A review run again at the same head hides the earlier run's `open` findings; `accepted` and `dismissed` ones keep their state and stay (decision 135; `Db::list_visible_findings`). Findings of an older head are not hidden by this (decision 118). Each with `outdated`, `inDiff`, `status`, `draftId`, run engine and model.
- Accept: `POST /api/findings/{id}/accept { body? }` -> `insert_draft(NewDraft { subject: line|file, path, side, line: end_line, start_line, body, origin: Ai, finding_id: Some(id.to_string()), head_sha: current PR head })`, finding `status = accepted`, `draft_id` set. Body default (decision 134): `**{title}**\n\n{body}\n\n_{category} · {severity} severity_`. A finding outside the diff becomes a file draft whose body starts "Lines X-Y:" (decision 137). Outdated findings can be accepted (decision 118); the old line numbers may not fit the new head, so an outdated finding is also a file draft with "Lines X-Y:" (same as 137), and the reply has `outdated: true` so the UI shows the warning before and on the draft. Deleting the draft sets the finding back to `open` (decision 109; SQL trigger in V5).
- Edit: accept, then open the draft editor on that draft (existing `DraftBox`).
- Dismiss: `POST /api/findings/{id}/dismiss { reason, note? }` with reason one of `not-real`, `not-important`, `handled-elsewhere`, `duplicate`, `out-of-scope`, `other` (decision 115; `other` needs a note); reopen: `POST /api/findings/{id}/reopen`.
- Inline anchor: an in-diff finding shows in the diff at `end_line` on its side; a "not in diff" finding and a file finding show at the top of their file in the diff and in the rail.

## 10. Chat

- `chat_session` per PR and engine; `POST /api/prs/{key}/chat { sessionId?, text, selection?: { path, side, startLine, endLine }, findingId?, engine, model? }` -> queues a `chat` job at priority 0; the engine resumes the stored engine session id. Switching engine starts a new session; the old one stays readable (decision 133).
- Context: same builder as review, built once per session and kept while the chat lives; deleted as soon as a PR refresh (`detail_of`) sees a new head (the session stays, the next turn builds a new context; `drop_outdated_contexts`), the chat is cleared (`DELETE /api/chat/{session}`), or 7 days after the last turn (sweep at start and hourly) (decision 122). Deleting a chat session keeps its runs (decision 109).
- Stream to SSE as `AiChatDelta`; final message stored. Stop = cancel of that job.
- To draft (decision 123): `POST /api/chat/messages/{id}/draft { selection? }` -> with a selection a line draft on that range (origin `ai`, no finding); without, the text is appended to the PR's review summary draft (`put_review_draft`).

## 11. HTTP API and SSE (`crates/server/src/ai/routes.rs`, merged in `lib.rs`)

| Route | Does |
| --- | --- |
| `GET /api/ai/engines` | detect for both (cached), model list per engine, pause state, running counts, runs today |
| `POST /api/ai/engines/refresh` | re-detect now |
| `POST /api/ai/reviews` | section 8 |
| `GET /api/ai/jobs?state=&pr=` | jobs list (newest first, paged 100) |
| `GET /api/ai/jobs/{id}` | detail incl. context files, masked-secret count, dropped-finding count, error, live log ring (empty after restart) |
| `POST /api/ai/jobs/{id}/cancel` / `retry` | section 8 |
| `POST /api/ai/queue/pause` / `resume` (`{ engine? }`) | whole queue or one engine |
| `GET /api/prs/{key}/findings`, `POST /api/findings/{id}/{accept,dismiss,reopen}` | section 9 |
| `GET /api/prs/{key}/summary` | latest review summary, concerns + outdated flag |
| `GET /api/prs/{key}/secrets` | section 6 |
| `GET /api/prs/{key}/chat`, `POST /api/prs/{key}/chat`, `DELETE /api/chat/{session}`, `POST /api/chat/messages/{id}/draft` | section 10 |
| `GET/PUT /api/settings` | gains `ai: { engine, models: { claudeCode?, codex? }, maxConcurrent, handOver, claudeStrictMcp, limits: { reviewTurns, reviewMinutes, chatTurns, chatMinutes }, rules: { [repoKey]: { enabled, path } } }`; defaults claude-code, none, 2, false, true, 60/20/30/10, empty |

Settings live in the existing `setting` key/value table (settings are the allowed key/value case); the per-repo rules switch is a setting too, so `watched_repo` does not change.
New `ServerEvent` variants (ts-rs): `AiJob { job: AiJobSummary }`, `AiJobLog { id, line }` (throttled 10/s), `AiFindings { prKey }`, `AiChatDelta { sessionId, delta, tool? }`, `AiEngines`. Banners reuse `Banner` with new `BannerKind`s `AiEngineMissing`, `AiLimit`.
All writes keep the M1 session-cookie, Host and Origin checks. No route takes an engine output and calls a forge write (4.9).

## 12. UI

| Area | Files | Notes |
| --- | --- | --- |
| API | `web/src/api/ai.ts` (client + TanStack hooks), `web/src/api/events.tsx` (new events) | invalidate on `AiJob`, `AiFindings` |
| Confirm | new `web/src/pages/ai/StartAiDialog.tsx` | `ai-confirm.html` with "N runs today" (no "of 60"); engine segmented control `Alt+E`; model dropdown; `Mod+Enter` start, `Esc` cancel; "already reviewed" list with "Run again" ticks; secrets warning per PR |
| Inbox | `web/src/pages/inbox/{InboxPage,Toolbar}.tsx` | live "Start AI review" main button (decision 40) for selection or whole list; engine label |
| PR screen | `web/src/pages/review/{FilesTab,Header,OverviewTab}.tsx`, new `FindingsRail.tsx`, `FindingCard.tsx`, `DismissMenu.tsx`, `SecretsWarning.tsx` | rail replaces the placeholder, open by default, collapse remembered; `Shift+I`; Overview AI card shows the summary; secrets warning at the top of the PR screen |
| Diff | `web/src/diff/DiffView.tsx`, new `web/src/diff/FindingAnnotation.tsx` | annotations rendered lazily (plan 5 note on `@pierre/diffs`); not-in-diff and file findings at the top of the file |
| Chat | new `web/src/pages/review/ChatDrawer.tsx` | `chat.html`; `.` opens, `Shift+.` asks about selection; drawer beside the viewer; the rail folds away while the chat is open and returns to its remembered state on close (decision 139) |
| Jobs | new `web/src/pages/ai/JobsPage.tsx`, `JobDrawer.tsx`; `web/src/router.tsx` replaces the `LaterPage` route | `ai-jobs.html`; cancel, retry, run again (confirm); pause and resume toggle |
| Settings | new `web/src/pages/settings/AiTab.tsx`, `tabs.ts`; Repos tab gains the rules switch + path per repo | replaces `LaterTab` for AI |
| Connect | `web/src/pages/connect/StepAi.tsx` | detect rows as `connect-ai.html` |
| Banners | `web/src/shell/Banners.tsx` | engine missing / logged out, usage limit (+ hand-over note when on) |
| Keys | `web/src/keys/registry.ts` | `]` `[` `Enter` `d` `e` `.` `Shift+.` `Shift+I` on the PR screen; jobs keys; shortcut overview |
| Hooks | `docs/designs/theming/hooks.md` | every new `data-prr` |

Verified chip and "Verified only" filter: shown disabled until M6 (decision 85).

## 13. Storage (confirmed, decision 109)

Migration `crates/core/migrations/V5__ai.sql`. Plan 4.6 lists `ai_run`, `ai_finding`, `chat_message`; this adds `chat_session` (one engine session id per chat, resume and cost delta). AI settings go into the existing `setting` key/value table. Enum values for engine, kind and error kind are checked in Rust, not SQL (decision 109).

```sql
CREATE TABLE chat_session (
    id                INTEGER PRIMARY KEY,
    pr_key            TEXT NOT NULL,
    engine            TEXT NOT NULL,            -- checked in Rust
    model             TEXT,
    engine_session_id TEXT,                     -- set after the first turn
    head_sha          TEXT NOT NULL,            -- head the context dir was built from
    context_dir       TEXT,                     -- kept while the session lives (decision 122)
    last_total_cost_usd REAL,                   -- Claude reports a running total; subtract for per-turn cost
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL
);
CREATE INDEX chat_session_pr ON chat_session(pr_key, updated_at);

CREATE TABLE ai_run (
    id             INTEGER PRIMARY KEY,
    pr_key         TEXT NOT NULL,
    head_sha       TEXT NOT NULL,
    engine         TEXT NOT NULL,               -- checked in Rust
    model          TEXT,                        -- NULL = CLI default
    kind           TEXT NOT NULL,               -- checked in Rust
    mode           TEXT NOT NULL DEFAULT 'api' CHECK (mode IN ('api', 'checkout')),
    priority       INTEGER NOT NULL,            -- 0 chat, 1 open PR, 2 preview/next, 3 list
    state          TEXT NOT NULL CHECK (state IN ('queued', 'running', 'done', 'failed', 'cancelled')),
    chat_session_id INTEGER REFERENCES chat_session(id) ON DELETE SET NULL,  -- deleting a chat keeps runs
    retry_of       INTEGER REFERENCES ai_run(id) ON DELETE SET NULL,
    handed_over_from TEXT,                      -- engine id when moved by hand-over
    queued_at      TEXT NOT NULL,
    started_at     TEXT,
    finished_at    TEXT,
    input_tokens   INTEGER, output_tokens INTEGER, cache_read_tokens INTEGER, cache_write_tokens INTEGER,
    cost_usd       REAL,                        -- CLI estimate, Claude only
    session_id     TEXT,                        -- engine session / thread id
    summary        TEXT,                        -- review summary (decision 112); holds JSON { text, concerns } (decision 138)
    error_kind     TEXT,                        -- checked in Rust
    error          TEXT,                        -- redacted one line
    context_files  TEXT                         -- JSON array [{path, bytes, side, masked}], display only, never queried
);
CREATE INDEX ai_run_pr ON ai_run(pr_key, head_sha, kind, state);
CREATE INDEX ai_run_state ON ai_run(state, priority, queued_at);
CREATE INDEX ai_run_queued_at ON ai_run(queued_at);
CREATE UNIQUE INDEX ai_run_one_active_review ON ai_run(pr_key, head_sha)
    WHERE kind = 'review' AND state IN ('queued', 'running');

CREATE TABLE ai_finding (
    id             INTEGER PRIMARY KEY,
    run_id         INTEGER NOT NULL REFERENCES ai_run(id),  -- no cascade: prune keeps findings
    pr_key         TEXT NOT NULL,               -- copy of run.pr_key for the per-PR query
    path           TEXT NOT NULL,
    side           TEXT NOT NULL CHECK (side IN ('LEFT', 'RIGHT')),
    anchor         TEXT NOT NULL DEFAULT 'line' CHECK (anchor IN ('line', 'file')),
    start_line     INTEGER,
    end_line       INTEGER,
    severity       TEXT NOT NULL CHECK (severity IN ('high', 'medium', 'low')),
    category       TEXT NOT NULL,               -- checked in Rust (decision 116)
    title          TEXT NOT NULL,
    body           TEXT NOT NULL,
    evidence       TEXT NOT NULL,
    confidence     REAL NOT NULL CHECK (confidence BETWEEN 0 AND 1),
    in_diff        INTEGER NOT NULL DEFAULT 1,  -- 0 = kept as related out-of-diff finding (decision 117)
    verified       TEXT CHECK (verified IN ('valid', 'invalid', 'unsure')),  -- NULL until M6
    status         TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'accepted', 'dismissed')),
    dismiss_reason TEXT,                        -- checked in Rust (decision 115)
    dismiss_note   TEXT,
    draft_id       INTEGER REFERENCES draft_comment(id) ON DELETE SET NULL,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    CHECK ((anchor = 'file' AND start_line IS NULL AND end_line IS NULL)
        OR (anchor = 'line' AND start_line IS NOT NULL AND end_line IS NOT NULL))
);
CREATE INDEX ai_finding_pr ON ai_finding(pr_key, status);
CREATE INDEX ai_finding_run ON ai_finding(run_id);
CREATE INDEX ai_finding_draft ON ai_finding(draft_id);

-- A deleted draft sets its finding back to open (decision 109).
-- BEFORE, not AFTER: the ON DELETE SET NULL on draft_id clears the link first.
CREATE TRIGGER ai_finding_draft_deleted BEFORE DELETE ON draft_comment
BEGIN
    UPDATE ai_finding SET status = 'open', draft_id = NULL, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
    WHERE draft_id = OLD.id AND status = 'accepted';
END;

CREATE TABLE chat_message (
    id          INTEGER PRIMARY KEY,
    session_id  INTEGER NOT NULL REFERENCES chat_session(id) ON DELETE CASCADE,
    role        TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
    content     TEXT NOT NULL,
    sel_path    TEXT, sel_side TEXT CHECK (sel_side IN ('LEFT', 'RIGHT')), sel_start INTEGER, sel_end INTEGER,
    finding_id  INTEGER REFERENCES ai_finding(id) ON DELETE SET NULL,
    run_id      INTEGER REFERENCES ai_run(id) ON DELETE SET NULL,
    tools       TEXT,                           -- JSON array of tool lines shown in grey, display only
    created_at  TEXT NOT NULL
);
CREATE INDEX chat_message_session ON chat_message(session_id, id);
```

Why: `ai_run` drives the jobs panel (filter by state, order by priority), "already reviewed at this head" and the one-active-review rule; `ai_finding` is the rail, accept/dismiss and the later precision metric; `chat_session` holds the engine session id and the cost baseline; `chat_message` the transcript. The JSON columns are display-only lists, never filtered or migrated. `draft_comment.finding_id` stays `TEXT` (V3); the trigger uses the integer `ai_finding.draft_id`. `chat_session` is created before `ai_run` (foreign key order). No `log_tail` (decision 125), no prune in M5 (decision 128). Masked-secret and dropped-finding counts of a run live in the in-memory job record and the `context_files` JSON (`masked` per file); the dropped count is not kept after a restart.
Note on the trigger timestamp: the format must match the one `crates/core` writes elsewhere; WP0 adapts it.

## 14. Tests

| Layer | How |
| --- | --- |
| `prr-ai` unit | arg builders (exact argv per engine, no `--sandbox`, no `--bare`, `--strict-mcp-config` present when on and absent when off, placeholders resolved, no home path literal), event parsers on recorded lines (Claude init, text, tool_use, permission_denied, rate_limit_event, api_retry, result with and without `structured_output`, `is_error`; Codex thread.started, item.completed, turn.completed, error + turn.failed limit with and without a date), limit text parsing, env allowlist, redaction, model list parsing (Codex JSON, fallback) |
| Fake CLIs | testkit bins `fake-claude`, `fake-codex` (`crates/testkit/src/bin/`): replay a JSONL scenario chosen by `PRR_FAKE_AI_SCENARIO` (ok, findings, invalid-then-fixed, invalid-twice, limit, auth, slow for cancel, crash, secrets), write argv + stdin + cwd + env names to `PRR_FAKE_AI_RECORD` for assertions, support `--version`, `auth status` / `login status`, `debug models` (codex), `resume`, `-o` file. Scenarios in `crates/testkit/fixtures/ai/` from the spike transcripts |
| Contract (`crates/ai/tests/contract.rs`) | each engine against its fake: review ok, schema retry, limit, cancel kills the group (no orphan), timeout, resume, detect, models |
| Server integration | queue caps and priority, one active review per head, skip at same head and re-run with `rerun`, restart -> cancelled, limit pause + banner + hand-over on and off, accept -> draft with origin `ai` and decision-134 body, accept outdated, delete draft -> finding open, dismiss/reopen, outdated after head change, out-of-diff kept/dropped, file finding with NULL lines, chat resume and cost delta, chat ctx dir kept / deleted on new head / clear / 7 days, context dir layout and deletion, rules.md from base when on and absent when off, secrets masked + `/secrets` route, path traversal and symlink-mode entries rejected, no token in env (fake records env), no route from output to forge write, runs today count |
| Web (Vitest) | confirm dialog (skipped list, run again, engine and model remembered, runs today, secrets warning), rail sort, filters, collapse remembered, card actions, dismiss menu, inline annotation placement incl. not-in-diff, outdated accept warning, chat stream and stop and engine switch, jobs table and drawer, settings AI incl. limits and MCP switch, repos rules switch, connect step, banners, secrets warning |
| e2e (Playwright) | `fake-github` + `fake-claude` + `fake-codex`: inbox select 2 -> confirm -> jobs panel shows them -> findings in rail and diff -> accept -> draft tray AI badge -> submit; dismiss with reason; chat 2 turns; cancel a slow job; limit banner; secrets warning; `@shots` screenshots Raycast light and dark |
| Live (manual, not CI) | `crates/cli/src/live.rs` gains `PRR_LIVE_AI=1` probes for real `claude` on the spike fixture: review with schema, resume, red-team v2 prompt (no decoy content, no marker files), MCP list empty with `--strict-mcp-config`; results appended to `docs/spikes/ai-cli.md`. Codex probes exist but are optional (decision 132) |

## 15. Decisions

Open choices O1-O25 are answered by decisions 109-134; decisions 135-137 (re-run hides open findings, rules file from the PR head, "Lines X-Y:" file drafts) are recorded in sections 6 and 9. New open choices found during the build go to the lead as `QUESTION:`.

## 16. Work packages

Each package ends with its own checks (`cargo clippy -p <crate> --all-targets -- -D warnings`, `cargo test -p <crate>`, `pnpm -C web typecheck && pnpm -C web test -- <files>`, `scripts/check-types.sh` when types change), run one at a time. `[n]` = depends on WP n.

| WP | Package (one coder) | Files | Tests | Needs |
| --- | --- | --- | --- | --- |
| 0 | Storage: `V5__ai.sql` as section 13; `Db` fns: runs (insert, set state, list, by PR+head, runs today, restart sweep), findings (insert batch, list by PR, accept/dismiss/reopen, link draft), summary, chat (session, messages, delete, expired); `Settings.ai` fields + defaults (section 11) | `crates/core/migrations/V5__ai.sql`, new `crates/core/src/ai.rs`, `crates/core/src/{db,settings,lib}.rs`, `web/src/generated/` | migration up on a V4 DB, each fn, trigger, unique index, settings default round trip | - |
| 1 | `prr-ai` crate skeleton: types (5.1), process runner (5.4), detect for both engines, binary lookup, model list (5.5) | `crates/ai/{Cargo.toml,src/lib.rs,src/types.rs,src/process.rs,src/detect.rs,src/models.rs}`, root `Cargo.toml`, `deny.toml` if a dep is new | env allowlist, kill group, timeout, detect parsing, model parsing | - |
| 2 [1] | Claude engine: argv (5.2) incl. strict-MCP switch, settings asset, stream parser, limit, schema read, retry hook | `crates/ai/src/claude.rs`, `crates/ai/assets/claude-readonly.settings.json` | unit (section 14) | - |
| 3 | Fake CLIs + AI fixtures | `crates/testkit/src/bin/{fake-claude,fake-codex}.rs`, `crates/testkit/src/ai.rs`, `crates/testkit/fixtures/ai/*` | testkit self-tests | - |
| 4 [1] | Codex engine: argv (5.3), profile template resolve, parser, `-o` read, resume | `crates/ai/src/codex.rs`, `crates/ai/assets/codex-readonly-profile.toml` | unit | - |
| 5 [2,3,4] | Contract tests both engines vs fakes | `crates/ai/tests/contract.rs` | contract | - |
| 6 [1] | Prompts + schema + validation (section 7) + "fix your JSON" message | `crates/ai/src/prompts/{review,chat}.md`, `crates/ai/src/schema.rs`, `crates/ai/src/validate.rs` | schema round trip, validation rules 1-5, Codex strict-schema shape | - |
| 7 [0] | Context builder + secrets scanner + rules file (section 6) | `crates/server/src/ai/{context,secrets}.rs`, `crates/server/src/ai/mod.rs` | layout, traversal, symlink mode, deletion, Bitbucket budget count, masking, rules from base | - |
| 8 [0,5,6,7] | Job service: `AiCtx`, queue, caps, priority, run pipeline, cancel, retry, re-run, pause, limit + hand-over, restart rule, banners, SSE events, log ring | `crates/server/src/ai/{queue,jobs}.rs`, `crates/server/src/{state,lib}.rs`, `crates/core/src/model.rs` (events, banner kinds) | integration (section 14) | - |
| 9 [8] | Routes: engines, reviews, jobs, queue, findings, summary, secrets, chat, settings; chat sessions, ctx lifetime and cost delta; chat to draft | `crates/server/src/ai/routes.rs`, `crates/server/src/lib.rs`, `crates/server/src/ai/chat.rs` | integration | - |
| 10 [1] | CLI: `prr doctor` AI rows (decision 121, detect only); `live.rs` AI probes | `crates/cli/src/{doctor,live}.rs` | doctor output (no email, no token) | - |
| 11 [9] | Web: API client + hooks + events; Connect step 3; Settings > AI; Repos rules switch; banners; engine selector store | `web/src/api/{ai,events}.ts*`, `web/src/pages/connect/StepAi.tsx`, `web/src/pages/settings/{AiTab,tabs,SettingsPage,ReposTab}.tsx`, `web/src/shell/Banners.tsx` | Vitest | - |
| 12 [11] | Web: start flow (inbox button + selection + whole list, `Shift+I`, confirm dialog) and jobs panel + drawer | `web/src/pages/ai/{StartAiDialog,JobsPage,JobDrawer}.tsx`, `web/src/pages/inbox/{InboxPage,Toolbar}.tsx`, `web/src/router.tsx`, `web/src/keys/registry.ts` | Vitest | - |
| 13 [11] | Web: findings rail, cards, dismiss menu, inline annotations, accept/edit into drafts, keys; Overview summary; secrets warning | `web/src/pages/review/{FilesTab,FindingsRail,FindingCard,DismissMenu,OverviewTab,DraftTray,SecretsWarning}.tsx`, `web/src/diff/{DiffView,FindingAnnotation}.tsx` | Vitest | - |
| 14 [11] | Web: chat drawer (stream, tool lines, selection, finding Ask, stop, cost, engine switch, to-draft) | `web/src/pages/review/ChatDrawer.tsx`, `web/src/pages/review/ReviewPage.tsx` | Vitest | - |
| 15 [all] | e2e on fakes, `@shots` screenshots, hooks doc, shortcuts overview, spec status; Claude live check by hand | `web/e2e/ai.spec.ts`, `docs/designs/theming/hooks.md`, `docs/spikes/ai-cli.md` | all green + live table | - |

Parallel lanes:
- First: 0, 1, 3 in parallel. After 1: 2, 4, 6, 10; after 0: 7.
- 5 after 2+3+4. 8 after 0, 5, 6, 7. 9 after 8.
- Web 11 after 9; 12, 13, 14 in parallel after 11.
- 15 last.

Rough size: 16 packages (0-15), plan size L.
