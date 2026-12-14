# Decisions

Append only. Confirmed by Ian on 2026-12-07.

| # | Decision | Written into |
| --- | --- | --- |
| 1 | Build our own bulk PR review tool. No existing product covers bulk review UI, AI and full PR actions on both GitHub and Bitbucket Cloud. | `docs/plan.md` |
| 2 | Form: a CLI command that opens a local web UI on localhost. The forge is the source of truth; state such as existing comments is fetched from the server. Local storage is kept small. | `docs/plan.md` |
| 3 | Users: individuals (Ian and team members), each running their own copy. No sharing between users inside the tool. The only shared thing is what is posted on the PR itself, which others see through any client. | `docs/plan.md` |
| 4 | AI engines: Claude Code CLI and Codex CLI, both supported from day one, run locally under the user's own subscription. No API keys required, no hosted AI service. PR-Agent is dropped. | `docs/plan.md` |
| 5 | Features the forge API lacks (for example viewed files, labels, draft comment batches on Bitbucket Cloud) are provided by our tool and stored in a local SQLite database. | `docs/plan.md` |
| 6 | Private code goes only to the user's own Claude Code or Codex CLI. Settled by decision 4. | `docs/plan.md` |
| 7 | Before any build: a full plan covering everything, a report, and designs. Must have: light and dark mode, power use through keyboard shortcuts, AI features including chat and questions about a PR. Optional mode: when run inside a checkout of the repo, the tool can check out the PR and read surrounding code. It must work fully without a checkout, because repos can be massive. | `docs/plan.md` |
| 8 | AI only advises and drafts comments. The human posts them. Every comment posted through the tool carries a visible note that it was made with this tool and AI. | `docs/plan.md` |
| 9 | Working product name and CLI command: `prr`. | `docs/plan.md` |
| 10 | Disclosure note on every comment posted through the tool: "Posted with prr · AI-assisted review". | `docs/plan.md` |
| 11 | An approve on Bitbucket always also posts a short comment with the disclosure note. | `docs/plan.md` |
| 12 | No bulk merging at all. Merge exists only on a single PR. Lead's reading, not stated by Ian: bulk approve stays, behind its safety checks, with no override. | `docs/plan.md` |
| 13 | Sampling for a group of similar PRs is set by the user per group. The tool suggests a sample; there is no fixed rate. | `docs/plan.md` |
| 14 | AI reviews never start by themselves. The user starts them, for selected PRs or for all PRs in a list. | `docs/plan.md` |
| 15 | The AI engine is a selector (Claude Code or Codex). Default is Claude Code. The last choice is saved and used next time. | `docs/plan.md` |
| 16 | Default inbox: PRs where review is requested, the user's own PRs, and all open PRs in watched repos. | `docs/plan.md` |
| 17 | No check or warning on a very fast approve. | `docs/plan.md` |
| 18 | No reminder comment drafts for stale PRs. | `docs/plan.md` |
| 19 | v1 runs on Linux and macOS; Windows through WSL. | `docs/plan.md` |
| 20 | Open source from the start. | `docs/plan.md` |
| 21 | No telemetry. | `docs/plan.md` |
| 22 | Bulk approve stays, only when the safety checks pass, with no override. Confirms the reading in decision 12. | `docs/plan.md` |
| 23 | License: AGPL-3.0. | `docs/plan.md` |
| 24 | On Bitbucket, "request changes" without text also posts the disclosure comment, same as approve. | `docs/plan.md` |
| 25 | The build uses the real GitHub and Bitbucket logos, not text badges. | `docs/plan.md` |
| 26 | Command palette and keyboard shortcut overview are two separate overlays. | `docs/designs/`, `docs/plan.md` |
| 27 | Starting an AI review always asks for a confirm, also for one PR. | `docs/designs/`, `docs/plan.md` |
| 36 | All 11 styles are kept as built-in themes: Raycast, Linear, Gmail, Arc, Cursor, ChatGPT, Discord, Windows 95, Mac OS X Aqua (2001-2007 era), GNOME, KDE. | `docs/designs/themes/` |
| 37 | Raycast direction: calmer. Keep the glossy panels and key caps; tone down or remove the red streaks. | `docs/designs/themes/raycast.css` (pending) |
| 38 | Raycast is the default theme on first start. Liquid Glass is removed as default. | `docs/designs/themes/` (pending) |
| 42 | The 11 themes and the theming system are locked as the design base (confirmed 2026-12-08). | `docs/designs/`, `docs/plan.md` |
| 43 | In the real app, user themes live in a `themes/` folder in the prr config directory (for example `~/.config/prr/themes/`). They work in every repo. No per-repo theme folder. | `docs/plan.md` |
| 39 | The five colour conventions (AI colour only on AI content; red never for selection; one main button per view; Approve looks neutral; AI buttons only lightly tinted) are advice in the theming guide, not hard rules. Custom themes may break them. | `docs/designs/THEMING.md` (pending) |
| 40 | "Start AI review" is the main (solid) button on the inbox, in the theme's accent, with a small AI badge instead of a purple fill. | `docs/designs/` (pending) |
| 41 | Every style gets the same in-depth treatment as Raycast: themed on all main screens and refined until it looks finished. Findings from building themes go into THEMING.md or into the theme system; when the system changes, all themes are updated. THEMING.md must hold the latest tips and tricks for an AI to build a great theme. | `docs/designs/THEMING.md`, `docs/designs/themes/findings/` |
| 32 | Of the 8 styles Ian picked 7: Gmail, Raycast, Arc, Cursor, ChatGPT, Discord, Linear. The Liquid Glass style is dropped. The 7 get a couple of refinement rounds: closer to the real product, more polish and depth (typography, states), so each looks finished. More screens for them is welcome but not required. | `docs/designs/themes/` |
| 33 | New styles to explore, each in light and dark: Windows 95 (retro, playful), old-school Apple, modern GNOME, modern KDE. | `docs/designs/themes/` |
| 34 | Raycast is the in-depth style (Ian likes it). It gets themed properly on 8 to 10 screens. Goal: every element has a clear hook, THEMING.md is complete, and the custom CSS file is proven to work. | `docs/designs/` |
| 35 | Multiple user themes: a themes folder where each dropped-in file becomes a theme named after the file (for example `twitch.css` gives a theme called Twitch). | `docs/designs/`, `docs/plan.md` |
| 30 | Styling is not locked on Liquid Glass. Ian wants to compare 8 styles on the inbox only (light and dark): Gmail, Liquid Glass without rounded corners and with proper dark colours, Raycast, Arc, Cursor, ChatGPT, Discord, plus one picked by the lead (Linear). His complaint about the current glass version: the dark mode colours. | `docs/designs/` |
| 31 | The UI must be easy to style. Every element gets a clear, stable, easy to target hook that says where it is. Users can add their own custom style. A Markdown guide lets an AI agent create a style on request ("make it look like <site or app>"). | `docs/designs/`, `docs/plan.md` |
| 29 | Design styling target, refining decision 28: the newest Apple look with glossy glass (Liquid Glass, macOS 26 / iOS 26 era), not the older flat Mac look. The glass and gloss effect matters; real see-through is not required. Ian rejected round 3b as "old Mac". | `docs/designs/` |
| 28 | Design: layout, spacing, density and buttons of the round 2 mockups are approved. The visual styling is not: it looks dated. Restyle with Apple's design as the example, without taking over Apple's large spacing. | `docs/designs/` |
| 44 | Designs approved (2026-12-08, closes the old open question numbered 29, not decision 29). The design gate before M1 (decision 7) is met; M1 may start after M0. | `docs/open-questions.md` |
| 45 | Test access: agents use the GitHub, Claude Code and Codex logins already set up on Ian's machine, and make a throwaway test repo under his GitHub account. Ian gives a Bitbucket token when M0 needs it. | `docs/plan.md` |
| 46 | Delivery: one branch and PR per milestone, checked by a reviewer agent. The lead merges when checks and review pass and carries on; Ian gets a short report per milestone. | `docs/plan.md` |
| 56 | Server language: the CLI and local API are built in Rust (axum), following the pattern of Ian's `visualize-prs` (`vpr`): one process, the web UI embedded in a single small binary. The UI stays React + TypeScript with the same theming. Reason: binary size (vpr is 3.3 to 3.7 MB; Node, Bun and Deno single binaries are about 100 MB). Replaces the TypeScript/Node/Hono server in plan section 5. | `docs/plan.md` |
| 47 | Name and install: the command is `prr`. No npm package. Installed like vpr: install script, download or `cargo install`, with self-update from GitHub releases. M0 checks the name is free as a command and on crates.io. | `docs/plan.md` |
| 48 | Repo layout: a Cargo workspace with several crates (core, forge clients, server, CLI) plus `web/` for the React + TypeScript UI (Vite, pnpm), embedded in the binary. TypeScript types are generated from the Rust types. | `docs/plan.md` |
| 49 | CI runs unit and contract tests against fake Claude and Codex CLIs, on Linux and macOS. Tests with the real CLIs are run by hand before each milestone closes. | `docs/plan.md` |
| 50 | Screens without a mockup are designed up front, before M1 starts, in the default theme (Raycast) only, light and dark. Not in the other themes. | `docs/designs/`, `docs/plan.md` |
| 51 | The theme checker stays a repo tool until M10; M10 ships it as `prr theme check`. | `docs/plan.md` |
| 52 | Sensitive paths: ship an editable default list (auth and permissions code, CI and deploy config, database migrations, secrets and env files, lockfiles). Users change it in Settings. | `docs/plan.md` |
| 53 | The trademark review of the look-alike themes is dropped. The themes keep their names. If a company objects, that theme is removed. | `docs/plan.md` |
| 54 | Inbox order in M1 to M5: newest activity first. Ranking by risk replaces it in M6. | `docs/plan.md` |
| 55 | AI engine hand-over at a limit: a switch in Settings > AI, off by default. | `docs/plan.md` |
| 57 | `prr theme check` (M10): contrast, states and hook coverage are built into the binary. The layout compare needs a browser and stays a repo tool. | `docs/plan.md` |
| 58 | The audit log is an item in the top nav on every screen (shortcut `g l`). | `docs/designs/`, `docs/plan.md` |
| 59 | Merge dialog for a PR that cannot be merged yet: the Merge button is disabled and the blocking reasons are listed. No auto-merge and no admin override in prr. | `docs/designs/`, `docs/plan.md` |
| 60 | The mockups for the screens that had none (19 screens, default Raycast theme, light and dark) are approved (2026-12-08). The design gate of decision 50 is met. | `docs/designs/` |
| 61 | The merge dialog keeps the "Add to the merge queue" switch (GitHub only), because some repos require the queue. This is not auto-merge in the sense of decision 59. | `docs/designs/merge.html`, `docs/plan.md` 2.4 and 3.5 |
| 62 | Metrics export: the Export menu offers CSV and JSON. | `docs/designs/metrics.html`, `docs/plan.md` 2.10 and 3.11 |
| 63 | The name stays `prr`, although another PR review tool (`danobi/prr`, on crates.io, Homebrew and Debian) uses the same command name. Ian accepts the clash (2026-12-08). | `docs/plan.md` |
| 64 | `cargo install` is dropped as an install route (it would need every workspace crate published). Install is by script or download, with self-update. Changes decision 47 on this point. | `docs/plan.md` |
| 65 | AI CLI terms for scripted use on a personal subscription are unclear for both vendors. We go ahead: AI runs only when the user starts them, on their own CLI and login. The risk is recorded in the plan and the README. | `docs/plan.md` |
| 66 | Bitbucket token expiry cannot be read from the API. prr gives no expiry warning; it reports the problem when the token stops working. | `docs/plan.md` |
| 67 | "Contents: write" is not asked by default. The connect screen lists it from M1 as an optional extra "for merging". Without it, merge (M3) is disabled with an explanation. | `docs/plan.md`, `docs/specs/m1-spec.md` |
| 68 | Crates: `prr-core`, `prr-forge`, `prr-github`, `prr-server`, `prr-cli` (binary `prr`), and dev-only `prr-testkit`. | `docs/specs/m1-spec.md` |
| 69 | Styling: Tailwind for most things (layout, spacing, utilities); the mockup CSS stays for styling and theming (tokens, theme hooks, themed components). Theming is a core feature and must keep working exactly as in the mockups. | `docs/plan.md`, `docs/specs/m1-spec.md` |
| 70 | UI for later milestones is shown in M1, disabled. See 85 for the general rule. | `docs/specs/m1-spec.md` |
| 71 | M1 has all six inbox sections, working: Review requested, Changes since my review, Mine, Watched, Done, Snoozed. | `docs/plan.md`, `docs/specs/m1-spec.md` |
| 72 | M1 filters: repo, author, bot, size, CI, draft, age. Sorts: newest activity, oldest, size, repo. | `docs/specs/m1-spec.md` |
| 73 | Until the review view exists (M2), `Enter` and `o` on an inbox row do nothing. | `docs/specs/m1-spec.md` |
| 74 | No inbox preview pane in M1. | `docs/specs/m1-spec.md` |
| 75 | Connect step 3 (AI engine check) is shown in M1 as an empty step without function, filled in M5 (rule 85). | `docs/specs/m1-spec.md` |
| 76 | M1 CLI: `prr`, `--no-open`, `stop`, `--version`, `auth add github`, `doctor`. | `docs/specs/m1-spec.md` |
| 77 | One GitHub account in M1. An "add account" control is shown without function (rule 85). Lead's reading of rule 85, not asked separately. | `docs/specs/m1-spec.md` |
| 78 | Light/dark mode is remembered per theme, not as one global setting. | `docs/plan.md`, `docs/specs/m1-spec.md` |
| 79 | All 11 built-in themes are in the M1 picker; only Raycast is checked by hand in M1. | `docs/specs/m1-spec.md` |
| 80 | A user theme is named by its file name only; no `@name` override. | `docs/specs/m1-spec.md` |
| 81 | The config folder is `~/.config/prr` on macOS too. | `docs/plan.md`, `docs/specs/m1-spec.md` |
| 82 | The theme hook checker gets a `--url` option and runs against the real app, also in CI. | `docs/specs/m1-spec.md` |
| 83 | Ian creates a fine-grained token for `prr-sandbox` when asked, for the live token checks. | `docs/specs/m1-spec.md` |
| 84 | "`@pierre/diffs` on real diffs" moves from M1 to M2. | `docs/plan.md`, `docs/specs/m1-spec.md` |
| 85 | General rule (Ian, 2026-12-08): UI that needs a later milestone is still built now when it is cheap. A button gets no function yet; a larger piece gets an empty box where it will appear. It is filled in later. | `docs/plan.md`, `docs/specs/m1-spec.md` |
| 86 | The live fine-grained token check (`prr doctor` with `PRR_LIVE_GITHUB_TOKEN`) is not part of finishing M1. Ian runs it himself on his own machine once all milestones are done (2026-12-08). Changes decision 83 on timing. | `docs/decisions.md` only; the M1 spec still lists it as "pending live token" |
| 87 | `pr_local.last_reviewed_head_sha` is written when a review is submitted from prr, so with the write milestone. M2 only reads it; until then interdiff uses the viewer's latest submitted review on GitHub (Ian, 2026-12-09). | `docs/specs/m2-spec.md`, `docs/plan.md` |
| 88 | Expand context and full-file view in the diff are part of M3. M2 shipped without them and no milestone covered them (Ian, 2026-12-09). | `docs/plan.md` |
| 89 | Two M2 diff defects are fixed in M3: no separator row between hunks, and about 30px blank space above the first diff line. The M2 review screen is otherwise accepted as built (Ian, 2026-12-09). | `docs/plan.md` |
| 90 | GitHub has no replies on PR-level comments. "Reply" on such a comment focuses the PR comment box at the bottom of Conversation (Ian, 2026-12-09). | code (M3) |
| 91 | Line, range and file comments have two buttons: "Add to drafts" (default) and "Post now". PR comments and replies post at once (Ian, 2026-12-09). | code (M3) |
| 92 | When the PR head changes while drafts exist, the drafts become stale and are not posted. A banner lets the user move them to the new head (only where the line still exists) or discard them; the rest stay marked stale (Ian, 2026-12-09). | code (M3) |
| 93 | Withdraw approval or request-changes on GitHub is built in M3 by dismissing the user's own review. It is hidden when the token has no write access to the repo (Ian, 2026-12-09). | code (M3) |
| 94 | M4 is built on test data. A live Bitbucket check with a scoped token and a throwaway workspace must pass before the M4 PR merges (Ian, 2026-12-09). | `docs/specs/m4-spec.md` |
| 95 | M4 supports one Bitbucket account, like GitHub in decision 77 (Ian, 2026-12-09). | `docs/specs/m4-spec.md` |
| 96 | Bitbucket PR-level comments get native reply threads. GitHub stays as in decision 90 (Ian, 2026-12-09). | `docs/specs/m4-spec.md` |
| 97 | The local tags UI gets a mockup round before it is built (Ian, 2026-12-09). | `docs/specs/m4-spec.md` |
| 98 | The Bitbucket tasks UI gets a mockup round before its place on the review screen is chosen (Ian, 2026-12-09). | `docs/specs/m4-spec.md` |
| 99 | Tasks do not get the disclosure note of decision 10 (Ian, 2026-12-09). | `docs/specs/m4-spec.md` |
| 100 | The top bar shows one rate-budget chip per connected forge (Ian, 2026-12-09). | `docs/specs/m4-spec.md` |
| 101 | The tags mockup `docs/designs/tags.html` is accepted and built as shown (Ian, 2026-12-09). | `docs/designs/tags.html`, code (M4) |
| 102 | Bitbucket tasks get their own fifth "Tasks" tab on the review screen: variant B in `docs/designs/review-tasks.html` (Ian, 2026-12-09). | `docs/designs/review-tasks.html`, code (M4) |
| 103 | `prr doctor` keeps FAIL on the row of a forge that is not connected, also when the other forge is connected (Ian, 2026-12-09). | code (M4) |
| 104 | When prr cannot check which files changed, a file marked viewed shows as "changed since viewed" (Ian, 2026-12-09). | code (M4) |
| 105 | The key for a new task is `g t` (Ian, 2026-12-09). | code (M4) |
| 106 | M4 includes renaming and deleting a local tag across all PRs (Ian, 2026-12-09). | `docs/designs/tags.html`, code (M4) |
| 107 | Replaces the timing in decision 94: M4 merges on test data without the live Bitbucket check. Ian runs the live Bitbucket check after all milestones, like the GitHub one in decision 86 (Ian, 2026-12-09). | `docs/specs/m4-spec.md`, `docs/plan.md` |
| 108 | `prr doctor` shows FAIL for every forge that is not connected, Bitbucket too (extends decision 103). The tags and tasks screens are accepted as built (Ian, 2026-12-09). | code (M4) |
| 109 | M5 storage: tables `ai_run`, `ai_finding`, `chat_session`, `chat_message` in migration V5 as in `m5-spec.md` section 13, with five changes: engine, kind and error kind are checked in Rust, not SQL; a deleted draft sets its finding back to open; deleting a chat or pruning keeps runs and findings; one queued or running review per PR head (unique index); file findings store no line number (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 110 | Engine code lives in a new crate `prr-ai`; queue and context builder stay in `server` (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, `docs/plan.md`, code (M5) |
| 111 | The AI confirm shows a plain count of today's runs, without a cap ("of 60" is dropped). No daily cap (decision 14 stands) (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 112 | The PR summary shows on the Overview tab in M5, from the same review run. The intent check is M6 (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 113 | No size limits on the context sent to the AI in M5: everything is sent. No split into file groups in M5 (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 114 | The findings rail is open by default; the collapse state is remembered (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 115 | Dismiss reasons: Not a real issue, Not important, Handled elsewhere, Duplicate, Out of scope for this PR, Other (note) (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 116 | Finding categories: security, correctness, concurrency, performance, error-handling, tests, maintainability, docs (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 117 | A finding outside the shown diff is kept only when it relates to the PR's changes: it then shows in the rail marked "not in diff" and at the top of its file. A finding not related to the changes is not shown (Ian, 2026-12-10). Lead's reading of how: the engine must name the changed lines an out-of-diff finding relates to; without that it is dropped and counted in the job detail. | `docs/specs/m5-spec.md`, code (M5) |
| 118 | Outdated findings (older head) can be accepted into a draft, with a warning that the line may have moved (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 119 | Model choice is a dropdown of the models each engine has, listed through the CLI where the CLI can do that (Ian, 2026-12-10). Lead's reading: where a CLI cannot list models, the dropdown falls back to default plus known aliases. | `docs/specs/m5-spec.md`, code (M5) |
| 120 | Hand-over to the other engine at a usage limit (decision 55) is built in M5, switch and behaviour, off by default (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 121 | `prr doctor` shows WARN per missing or logged-out AI engine, and FAIL only when no engine is usable (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 122 | The chat context dir is kept while the chat lives; it is deleted when the PR gets a new head, the chat is cleared, or after 7 days (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, `docs/plan.md`, code (M5) |
| 123 | "Turn AI text into a draft" from chat: with a selection it becomes a line draft on that range; without, it is appended to the review summary draft (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 124 | On prr restart, queued and running AI jobs become cancelled ("prr restarted"); the user retries (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 125 | The stream log of an AI run is not stored after the run ends; only the redacted error line and error kind stay. No `log_tail` column (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 126 | The per-repo AI rules file is off by default and can be switched on per repo in M5 (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 127 | Obvious secrets (AWS, GitHub, Slack keys, private key blocks) are masked before the context goes to the AI, and prr raises a clear warning on the PR that it seems to contain committed credentials (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 128 | No DB prune of old AI runs in M5; it comes with metrics in M9 (Ian, 2026-12-10). | `docs/specs/m5-spec.md` |
| 129 | A finished review can be run again at the same head, after a confirm (for example with another engine or model). Changes plan 4.7 (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, `docs/plan.md`, code (M5) |
| 130 | Claude runs use `--strict-mcp-config` by default. It is a saved setting the user can switch off (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, `docs/plan.md`, code (M5) |
| 131 | Run limits: review 60 turns and 20 minutes, chat turn 30 turns and 10 minutes, no budget cap. The limits are configurable and saved in prr's settings (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 132 | Codex is enabled in M5 on the assumption that it works; the live `codex exec` re-test is skipped and does not block M5. Ian does not use Codex himself but wants it supported. Accepts risk 11 for Codex until someone runs the test (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, `docs/plan.md`, code (M5) |
| 133 | Switching engine in an open chat starts a new chat session; the old one stays readable (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 134 | A draft made by Accept has the title, the body and a line with category and severity (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 135 | When a review is run again at the same head, the open findings of the earlier run are hidden; only the newest run's findings show. Accepted and dismissed ones keep their state (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 136 | The per-repo AI rules file is read from the PR head, so rules changes in a PR apply to its own review (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 137 | Accepting a finding outside the diff makes a file comment draft that starts with "Lines X-Y:" (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 138 | The Overview AI summary shows a numbered list of concerns, as in the mockup; the engine output gets a `concerns` list, stored with the summary in `ai_run.summary` (no new column) (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 139 | The findings rail folds away while the chat is open and comes back when the chat closes (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 140 | Adds to decision 109: columns `ai_run.summary` and `ai_finding.in_diff` are part of the M5 storage. The M5 screens are accepted as built (Ian, 2026-12-10). | `docs/specs/m5-spec.md`, code (M5) |
| 141 | Inbox sync fetches each PR's file paths and the first-time-author flag for risk and stores them in the existing `pr_cache.summary_json` (no SQL migration). Paths are cleared before the inbox response, carried forward while the head is unchanged, and old rows count as "no paths yet" (Ian, 2026-12-10). | `docs/specs/m6-spec.md`, code (M6) |
| 142 | Editable sensitive paths (decision 52) live in a new `setting` key `risk` with per-repo globs, edited in Settings > Repos. Only user edits are stored. Lockfiles are part of the editable default list (Ian, 2026-12-10). | `docs/specs/m6-spec.md`, code (M6) |
| 143 | Verify evidence is stored: migration V6 adds nullable `ai_finding.verify_note TEXT`, written together with the verdict (Ian, 2026-12-10). | `docs/specs/m6-spec.md`, code (M6) |
| 144 | Guided order: `concerns` stays a string list (decision 138); each concern's files and the intent check go into new `concern_files` and `intent` fields of the `ai_run.summary` JSON. No new column (Ian, 2026-12-10). | `docs/specs/m6-spec.md`, code (M6) |
| 145 | Default risk points and tiers are as in `docs/specs/m6-spec.md` section 4, with two fixes: "auth" and "permission" match whole words only, and lockfile lines do not count toward size (Ian, 2026-12-10). | `docs/specs/m6-spec.md`, code (M6) |
| 146 | "Next reviewable" skips drafts, my own PRs, and PRs I reviewed at the current head. A PR with new commits since my review is reviewable again, on Bitbucket too (Ian, 2026-12-10). | `docs/specs/m6-spec.md`, code (M6) |
| 147 | Adds to decisions 141 and 145: inbox sync also stores `lockfile_lines` in `pr_cache.summary_json`, so the inbox leaves lockfile lines out of the risk size like the review screen does (Ian, 2026-12-10). | `docs/specs/m6-spec.md`, code (M6) |
| 148 | A first-time contributor adds 1 risk point, with the reason "First-time contributor" (Ian, 2026-12-10). | `docs/specs/m6-spec.md`, code (M6) |
| 149 | Adds to decision 146: for Bitbucket, sync fetches the head commit date once per new head (with the file list) and stores `head_committed_at` in `pr_cache.summary_json`, so a verdict given outside prr stops counting as reviewed after new commits (Ian, 2026-12-10). | `docs/specs/m6-spec.md`, code (M6) |
| 150 | The M6 screens are accepted as built (Ian, 2026-12-10). | code (M6) |
| 151 | Replaces the method in decision 149: the Bitbucket review status comes from Bitbucket itself, not from commit dates (the commit date is the author date). prr reads the PR activity feed and compares the head my verdict applied to with the current head. The cache JSON holds that reviewed head instead of `head_committed_at` (Ian, 2026-12-10: "we should be able to get the review status of a PR from Bitbucket"; the activity feed is the lead's reading of how). | `docs/specs/m6-spec.md`, code (M6) |
| 152 | New feature "watched people": PRs raised by people in a group show in the inbox, also when Ian is not a reviewer. It is its own small step right after M6 (M6b) (Ian, 2026-12-10). | `docs/plan.md` |
| 153 | Watched people are kept in named groups from the start. A group can be switched on and off; when on, all open PRs of its people show in the inbox (Ian, 2026-12-10). | `docs/plan.md` |
| 154 | Groups belong to one forge account (Bitbucket or GitHub), not shared across forges (Ian, 2026-12-10). | `docs/plan.md` |
| 155 | A group applies to all repos the account can reach. There is no per-repo setting on the group; the inbox gets a repo filter instead (Ian, 2026-12-10). | `docs/plan.md` |
| 156 | Storage is own tables (a `watched_author` table plus a group table), not the settings table. Exact columns are confirmed with the M6b spec (Ian, 2026-12-10). | `docs/plan.md` |
| 157 | Bitbucket: add a person by workspace member search, pasted ID, or "Watch author" on a PR (Ian, 2026-12-10). | `docs/plan.md` |
| 158 | GitHub: add a person by typed login or "Watch author" on a PR (Ian, 2026-12-10). | `docs/plan.md` |
| 159 | Inbox shows these PRs in an own "People" section, each row with a chip that says why it is there (Ian, 2026-12-10). | `docs/plan.md` |
| 160 | A PR that is both review-requested and from a watched person is one row with both chips, listed in both sections (Ian, 2026-12-10). | `docs/plan.md` |
| 161 | Bitbucket polls each watched person every 10 minutes, using at most 25% of the spare rate budget (Ian, 2026-12-10). | `docs/plan.md` |
| 162 | Exception to decision 107: one live check with a real token of the Bitbucket per-author PR call is the first task of M6b. If it fails, fall back to a per-repo author filter (Ian, 2026-12-10). | `docs/plan.md` |
| 163 | Draft PRs of watched people are included; the inbox gets a drafts filter (Ian, 2026-12-10). | `docs/plan.md` |
| 164 | GitHub: PRs in archived repos are skipped (Ian, 2026-12-10). | `docs/plan.md` |
| 165 | Bitbucket review requests in repos that are not watched stay out of M6b; noted as a follow-up (Ian, 2026-12-10). | `docs/plan.md` |
| 166 | Watched people storage (confirms decision 156): two tables in migration V7. `watched_group` (account, name, enabled) and `watched_author` (group, user id, login, display name, avatar). Last-poll time and the Bitbucket members cache stay in memory (Ian, 2026-12-11). | `crates/core/migrations/V7__watched_people.sql` |
| 167 | Bitbucket: each watched person is polled in every workspace that holds one of the account's watched repos. No workspace is stored per person (Ian, 2026-12-11). | `crates/bitbucket/src/inbox.rs` |
| 168 | The M6b live check (decision 162) ran without a token on a public workspace; Ian declined to give a token on 2026-12-11. The call works; behaviour with a real token (repos the user cannot see, scopes) is not verified. A person who errors is skipped and never fails the inbox. | `docs/spikes/bitbucket-api.md` |
| 169 | M7 cluster storage: migration V8 with `cluster` and `cluster_member`. `sample_viewed` is derived from the viewed state, not stored (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 170 | M7 bulk runs get their own tables (`bulk_run`, `bulk_item`), not memory plus `action_log` only (Ian, 2026-12-12). The exact columns are confirmed separately. | `docs/specs/m7-bulk.md` |
| 171 | M7: the bulk hold ignores lockfile globs, so bot bump clusters can be bulk approved. Risk still counts lockfiles and the equivalence check still compares them. Other sensitive paths (decision 142) keep holding (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 172 | M7: no bulk approve from the inbox for PRs that are not in a cluster. They are left out with the reason "not in a cluster" (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 173 | M7 suggested sample size: 10 % of the group, minimum 2 (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 174 | M7: a PR can be in more than one cluster (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 175 | M7: every inbox row is clustered, including drafts, my own PRs and Done or Snoozed ones. Minimum cluster size 2 (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 176 | M7 builds the AI pattern summary for a cluster now, as a job I start by hand (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 177 | M7 automatic representative: smallest diff, then oldest (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 178 | M7 author batch without a known head branch: same author + same title template within 72 hours. Ian wants this configurable later (for example "all PRs of one author in the last two days"); that is a follow-up, not M7 (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 179 | M7 local bulk actions (Done, Snooze, Tag) act at once without a confirm dialog and are logged in `action_log` as `local.*` (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 180 | M7 equivalence compares lockfiles by exact normalized lines (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 181 | M7 schema (completes 169 and 170): migration V8 with five tables as in spec 4.1: `cluster` (with `summary_run_id`), `cluster_member`, `bulk_run`, `bulk_item`, `bulk_step`. Bulk has its own write path and never touches `submit_step`, `draft_review` or `draft_comment` (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 182 | M7: drafts are left out of bulk approve and bulk request changes on both forges, reason `draft` (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 183 | M7: Done or Snoozed cluster members stay eligible for bulk approve and are marked with a note in the confirm dialog (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 184 | M7: a PR in several clusters is eligible for bulk approve when any one of its clusters passes the checks (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 185 | M7: a PR that touches a lockfile is still forced into the sample. Decision 171 only lifts the bulk hold, not the forced sampling (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 186 | M7 AI pattern summary: one run per cluster, on the representative (Ian, 2026-12-12). | `docs/specs/m7-bulk.md` |
| 187 | M8 Start AI dialog: when the selected PRs are a mix of checkout and API-only, show one line, "Checkout for N of M" (Ian, 2026-12-12). | `docs/specs/m8-checkout.md` |
| 188 | M9: "time in review" is focused time only: the sum of the time the PR was visible and focused in prr, for PRs I gave a verdict on. Waiting time does not count. The scatter's speed axis uses the same number (Ian, 2026-12-12). | `docs/specs/m9-metrics.md`, code (M9) |
| 189 | M9: "time to first action" runs from the moment the PR was first seen in my prr inbox to my first posted comment or verdict (Ian, 2026-12-12). Lead's reading, not stated by Ian: a PR first seen before M9 has no inbox time and starts at my first open. | `docs/specs/m9-metrics.md`, code (M9) |
| 190 | M9: "PRs reviewed" counts PRs with at least one verdict from me in the period, bulk approvals included. PRs I never opened stay out of the time metrics and the scatter (Ian, 2026-12-12). | `docs/specs/m9-metrics.md`, code (M9) |
| 191 | M9: follow-up detection for PRs I approved, within 14 days of the merge, same repo. Revert: title starts with "Revert" and names the original. Fix-up: links the original (`#N` or URL) and has "fix" in the title (Ian, 2026-12-12). | `docs/specs/m9-metrics.md`, code (M9) |
| 192 | M9 storage: migration V10 adds a `detail` column to `metric_event` and the tables `metric_pr` and `metric_followup` (Ian, 2026-12-12). | `docs/specs/m9-metrics.md`, code (M9) |
| 193 | M9: when over 70 % of the findings on an AI precision row are dismissed, the row shows a note in the warning colour (risk 14) (Ian, 2026-12-12). | `docs/specs/m9-metrics.md`, code (M9) |
| 194 | M9: "comments per 100 lines" shows in the "Median depth" tile subtext and in the scatter tooltip (Ian, 2026-12-12). | `docs/specs/m9-metrics.md`, code (M9) |
| 195 | M9: the Export menu (decision 62) is not built in M9 and the button is left out until it works (Ian, 2026-12-12). | `docs/specs/m9-metrics.md`, code (M9) |
| 196 | M10: prr checks GitHub releases for an update by itself, on by default. It tracks full releases only; pre-releases are ignored by default. When an update exists the UI shows a notice with three choices: Install, Skip this version, Later (asks again at the next start). After an install it asks: restart now or later. This adds github.com releases to the allowed network calls of plan 4.9 (Ian, 2026-12-13). Lead's reading, not stated by Ian: the check runs at start, and Settings has an off switch. | `docs/specs/m10-hardening.md`, `docs/plan.md`, code (M10) |
| 197 | M10: releases are GitHub releases with a SHA256SUMS checksum file. No own signing key and no signatures; self-update verifies the checksum (Ian, 2026-12-13). | `docs/specs/m10-hardening.md`, code (M10) |
| 198 | M10: no code signing step for the release binaries, macOS included. An update replaces the binary and first makes a backup of the database (Ian, 2026-12-13). | `docs/specs/m10-hardening.md`, code (M10) |
| 199 | M10: first version is `v0.1.0`, stable channel. Release notes live on GitHub; no CHANGELOG file (Ian, 2026-12-13). | `docs/specs/m10-hardening.md` |
| 200 | M10: `install.sh` lives in the GitHub repository and is run from there; the README has an Install section. The script downloads the latest GitHub release and installs prr on the PATH (Ian, 2026-12-13). Lead's reading, not stated by Ian: install dir `~/.local/bin`, and it adds a PATH line when needed, like vpr (decision 47). | `docs/specs/m10-hardening.md`, `README.md`, code (M10) |
| 201 | M10: release targets are Linux x86_64 + aarch64 and macOS x86_64 + aarch64. Linux builds are static musl, with glibc as fallback if the keyring does not build on musl (Ian, 2026-12-13). | `docs/specs/m10-hardening.md`, release workflow (M10) |
| 202 | M10: the theme checks run in full on every PR if they are fast. Lead's reading of "fast": the full matrix takes under about 3 minutes of CI. If slower: full matrix on PRs that touch theme or UI files, nightly otherwise (Ian, 2026-12-13). | `docs/specs/m10-hardening.md`, CI (M10) |
| 203 | M10: the "external contributor" badge is a chip next to the author on the inbox row and in the review header, in the style of the existing reason chips (Ian, 2026-12-13). | `docs/specs/m10-hardening.md`, code (M10) |
| 204 | M10: security issues are reported through GitHub private vulnerability reporting; `SECURITY.md` says so. No email address (Ian, 2026-12-13). | `SECURITY.md` |
| 205 | M10: decision 53 stands, no trademark review. M10 only checks that the themes ship no vendor logos, fonts or images. The M10 row in the plan is corrected (Ian, 2026-12-13). | `docs/specs/m10-hardening.md`, `docs/plan.md` |
| 206 | Native Windows binaries (x64 and ARM) are wanted, but as their own milestone after M10. M10 ships Linux and macOS only; Windows runs through WSL until then. Decision 19 stays for now (Ian, 2026-12-13). | `docs/plan.md` |
| 207 | M10: bots do not get the external contributor chip. A bot is marked as a bot, with its own chip (Ian, 2026-12-13). Stretch, not a requirement: a chip for PRs that are AI-assisted or made by an AI, if it can be detected. | `docs/specs/m10-notes.md`, code (M10) |
| 208 | M10: author chips on the inbox row are icons, not text. Hovering shows the name of the chip. The same icon is used everywhere, so it becomes a pattern to recognise (Ian, 2026-12-13). Lead's reading, not stated by Ian: the review header shows the icon plus the full text. | `docs/specs/m10-notes.md`, code (M10) |
| 209 | M10: the browser may load images from Atlassian's avatar server, so Bitbucket avatars show. Only that image host is added (Ian, 2026-12-13). | `docs/plan.md` 4.9, code (M10) |
| 210 | M10: the update notice is a bar at the top that pushes the content down while it shows. Approved from the before/after image (Ian, 2026-12-13). | code (M10) |
| 211 | GitHub setup has no "optional extras": every permission the app uses is in the one required set, and the token link pre-fills them (Ian, 2026-12-13). Replaces decision 67. | `docs/specs/setup-review-ux-fixes.md`, code |
| 212 | GitHub setup shows the classic token and the fine-grained token side by side, each with its own pre-filled link and a short note on the trade-off (Ian, 2026-12-13). | `docs/specs/setup-review-ux-fixes.md`, code |
| 213 | The Claude CLI is started straight from its binary, never through a shell or alias. The binary path and the config folder (`CLAUDE_CONFIG_DIR`) are settings (Ian, 2026-12-13). | `docs/specs/setup-review-ux-fixes.md`, code |
| 214 | The app is used in whatever browser the user has, so theme previews and the enlarged preview must work in every major browser, not only Chromium. The enlarged preview opens inside the app, in the same browser (Ian, 2026-12-13). Lead's reading of Ian's answer. | code |
| 215 | The setup repo picker does not fetch every repo at once. The list loads in pages, so a large account (many workspaces and repos) shows repos quickly (Ian, 2026-12-14). Lead's reading of Ian's answer "can we do something paginated instead of fetching it all at once"; the exact design is still to be shown to Ian. | code |
| 216 | When one Bitbucket workspace fails while listing repos, that workspace is skipped and a warning names it. The rest of the list still shows (Ian, 2026-12-14). | code |
| 217 | There is a scripted live end-to-end test for both forges, GitHub and Bitbucket, on one shared harness. Credentials come from env vars and the test is skipped when they are unset (Ian, 2026-12-14). | code |
| 218 | Bitbucket live write tests (PR, comments, review, re-sync) run only in Ian's test repo `iwijma/prr-test-repo`. Every other repo stays read-only (Ian, 2026-12-14). | code |
| 219 | "Watch all my repos" shows its repo count up front, also with the paged picker (Ian, 2026-12-14). Lead's reading, not stated by Ian: the count is fetched in the background so it does not slow the first page. | `docs/specs/paged-repo-picker.md`, code |
| 220 | Bitbucket repo search also matches workspace names, so the placeholder "Search repos, owners and workspaces" is true for Bitbucket (Ian, 2026-12-14). | `docs/specs/paged-repo-picker.md`, code |
| 221 | A workspace that fails while listing repos is retried two or three times. If it still fails, loading skips ahead and a warning names it (Ian, 2026-12-14). Refines decision 216. | `docs/specs/paged-repo-picker.md`, code |
| 222 | The paged picker look is approved from the before/after image: new search placeholder and an "All repos loaded" line (Ian, 2026-12-14). | code |
| 223 | For live Bitbucket tests the lead may create extra test repos or a test project in Ian's personal workspace `iwijma`, with a token Ian makes for it. Existing repos other than `iwijma/prr-test-repo` stay read-only (Ian, 2026-12-14). Extends decision 218. | code |
| 224 | Desktop notifications for new PRs are sent by the local server as OS notifications, not by the browser tab. They work with the tab closed and need no browser permission. Clicking one opens the PR page in the browser, in a new tab (Ian, 2026-12-14). | `docs/specs/desktop-notifications.md`, code |
| 225 | A setting chooses what triggers a notification: only PRs where my review is newly requested, or every new PR in a watched repo (Ian, 2026-12-14). Lead's reading, not stated by Ian: the setting also has an off choice, and the default is review requests only. | `docs/specs/desktop-notifications.md`, code |
| 226 | The Notifications card on the Review settings tab is approved from the before/after image: choices in the order Review requests, All new PRs, Off (Ian, 2026-12-14). Also confirms the off choice and the default from decision 225, since both are shown in that image. | code |
| 227 | A draft PR notifies only when my review is requested on it. In "All new PRs" mode a draft stays silent until it is marked ready for review (Ian, 2026-12-14). Lead's reading, not stated by Ian: marking a draft ready then notifies once as a new PR. | `docs/specs/desktop-notifications.md`, code |
