**Answered: all choices below are settled by decisions 109-134 in `docs/decisions.md` (2026-12-10); several answers differ from these proposals. History only.**

# M5 open choices

Choices for [m5-spec.md](m5-spec.md) that `docs/plan.md` and `docs/decisions.md` do not settle. Proposed answers only: nothing here is decided. The lead turns answers into decisions. Date: 2026-12-10.

| # | Question | Proposed answer | Why (one line) |
| --- | --- | --- | --- |
| O1 | Where does the engine code live: a new crate `crates/ai` (`prr-ai`) or a module in `server` (plan 4.1 table says "server crate")? | New crate `prr-ai` (engines, prompts, schema); queue and context builder stay in `server` | Testable without axum and the DB; plan says crate split is set by the build |
| O2 | The approved `ai-confirm.html` shows "Uses today 3 runs · 31 of 60 → 34 of 60", which reads as a daily cap. Keep it? | Drop the line; show "Runs two at a time" and the queue length instead | Plan 2.5, 3.13, 4.7 and decision 14 say no daily cap |
| O3 | Show the PR summary (2.5, M) on the Overview tab in M5, from the same review run? Intent check (S) too? | Summary yes (same run, `summary` field); intent check later (M6) | Costs no extra run; the Overview AI card is already a placeholder |
| O4 | Context budget and large PRs: limits, and split into file groups (4.7) now or later? | Diff 400 KB, one head file 200 KB, total 2 MB; files over budget listed as "not sent" in the job log and confirm; split into groups in M6 | Keeps M5 small; the user sees what was left out |
| O5 | Findings rail default: open or collapsed (risk 15, anchoring)? | Open, collapse state remembered per user | Findings are the point of a run; risk 15 is handled by the collapse and metrics |
| O6 | Dismiss reasons (mockup has a menu but no items)? | Not a real issue · Not important · Handled elsewhere · Duplicate · Out of scope for this PR · Other (note) | Short list that maps onto the precision metric (M9) |
| O7 | Fixed category list (mockup shows security, concurrency, cleanup)? | security, correctness, concurrency, performance, error-handling, tests, maintainability, docs | Covers the mockup and common review topics; enum in Rust only, so it can grow |
| O8 | A finding on a line outside the shown hunks: where does it show? | In the rail with "not in diff" and at the top of its file in the diff; never dropped | Line-exact anchoring fails often on API-only context |
| O9 | Outdated findings (older head): can they be accepted into a draft? | No: read-only, dismiss allowed, "Re-run on new head" offered | A draft on old line numbers would land on the wrong line |
| O10 | Model choice per engine (2.5, S): which options? | Claude: default, sonnet, opus, haiku. Codex: default plus free text. Passed as `--model` / `-m` | Aliases stay valid across releases; free text for Codex names that change |
| O11 | Hand-over at a usage limit (decision 55, S): build the behaviour in M5 or only the switch? | Build both (switch off by default) | Small once limit detection exists; the switch without behaviour would mislead |
| O12 | `prr doctor` for a missing or logged-out AI CLI: FAIL or WARN? | WARN per missing engine; FAIL only when no engine is usable | AI is optional for reviewing; decision 108 is about forges only |
| O13 | Chat context dir lifetime (plan says context dirs are deleted after each run, but `codex exec resume` reuses the saved cwd) | Keep the chat dir while the chat session lives; delete when the PR head changes, the user clears the chat, or after 7 days | Resume breaks if the dir is gone; a new head needs a new context anyway |
| O14 | "Turn AI text into a draft" from chat: where does the draft go? | With a selection: line draft on that range. Without: appended to the review summary draft | Drafts need an anchor; PR-level comments are not drafts today (V3 `subject` is line or file) |
| O15 | On prr restart, what happens to `queued` and `running` jobs? | Both become `cancelled` ("prr restarted"); the user retries | Decision 14: runs never start by themselves |
| O16 | Keep the stream log after a run ends? | Store the last 32 KB on the run row (`log_tail`) | Lets the user read why a run failed after a restart; small |
| O17 | Per-repo rules file (`rules.md`, 2.5 S) in M5? | No; context has no `rules.md` until the rules-path setting is built | No UI for the path exists yet |
| O18 | Mask obvious secrets in the context dir (4.9, should-have) in M5? | Yes, simple key patterns (AWS, GitHub, Slack, private key blocks), noted in the job log | Cheap; the context goes to a third-party model |
| O19 | DB prune (4.6: AI runs of closed PRs after 30 days, keep counts) in M5? | Not in M5; build with metrics in M9 where "keep counts" gets its design | Counts need the metric model first |
| O20 | Retry or re-run at the same head after a `done` run (plan: re-run only when `head_sha` changes)? | Retry only for `failed` or `cancelled`; a `done` run at the same head cannot be re-run | Follows plan 4.7 strictly; saves usage |
| O21 | Add `--strict-mcp-config` to Claude runs (spike A7.3: connector MCP tools leak into hardened runs)? Plan 4.7 row changes | Yes, and update the plan row | Removes write-capable tools the run must never see |
| O22 | Run limits: `--max-turns` and timeouts? | Review: 30 turns, 10 min. Chat turn: 15 turns, 5 min. No `--max-budget-usd` | Generous for one PR; a stuck run frees its slot |
| O23 | If the Codex live re-test (spike A7.1) is still not done, or case (c) fails, when M5 is ready? | Ship with Codex shown "not verified" and disabled; Claude only; M5 does not close until (c) passes | Risk 11: no engine runs without proven read-only limits |
| O24 | Switching engine in an open chat | Starts a new chat session on the other engine; the old one stays readable | Engine sessions cannot move between CLIs |
| O25 | Text of a draft made by Accept | `**{title}**` blank line `{body}`; confidence and category left out | Reads like a human comment; the disclosure note is added at post time |
