# Plan: bulk PR review tool

Date: 2026-12-07. Status: plan only, no code yet.
Fixed input: `docs/decisions.md` (decisions 1-85). This plan does not reopen them.
Server language: Rust (decision 56). UI: React + TypeScript.
Design base: the 11 themes and the theming system are locked (decision 42).
Research input: `docs/research/01` to `04`.
Theming detail: `docs/designs/THEMING.md` and `docs/designs/theming/` (hooks, tokens, tools, tips). This plan only summarizes them.

Working product name and CLI command: **`prr`** (decision 9). This plan uses `prr` for both.

---

## 1. Product summary

### What it is
- One person reviews many PRs fast, without losing quality.
- Works on **GitHub** and **Bitbucket Cloud**. Private repos first, public too.
- A CLI (`prr`), one small Rust binary with the web UI embedded, starts a local server and opens the UI on `localhost` (decisions 2, 56).
- The forge is the source of truth. Local storage is small (decision 2).
- AI runs through the user's own **Claude Code CLI** or **Codex CLI** (decision 4).
- AI advises and drafts. The human posts. Every posted comment carries a disclosure note (decisions 8, 10).
- Open source from the start, license AGPL-3.0 (decisions 20, 23). No telemetry (decision 21).
- v1 runs on Linux and macOS; Windows through WSL (decision 19). Native Windows binaries get their own milestone after M10 (decision 206).

### Core loop
1. Inbox shows all PRs that need me, across both forges, newest activity first (ranked by risk and age from M6, decision 54).
2. I start an AI review on selected PRs, or on all PRs in a list. It never starts by itself (decision 14). It drafts findings.
3. I open the next PR (one key), read a de-noised, guided diff with findings inline.
4. I accept, edit or dismiss findings, add my own comments, then approve or request changes.
5. For look-alike PRs (bots, codemods, agent batches) I review one, the tool checks the rest are equivalent, and I act on the group.
6. Metrics show my speed and depth. They inform only; there is no warning on a fast approve (decision 17).

### Non-goals
| Not doing | Why |
| --- | --- |
| Hosted service or shared server | Decision 2 and 3: each user runs their own copy |
| Sharing state between users in the tool | Decision 3: the PR itself is the only shared thing |
| API-key AI, hosted AI, PR-Agent | Decision 4 |
| AI posting, approving or merging by itself | Decision 8 |
| Auto-approve without a human click | Follows from decision 8 |
| Bulk merge | Decision 12: merge exists only on a single PR |
| AI reviews that start by themselves | Decision 14: the user starts every AI review |
| Telemetry or crash reports | Decision 21 |
| Native Windows | Decision 19: Linux and macOS; Windows through WSL |
| Running PR code (build, tests, scripts) | Security: PR code is untrusted |
| Creating PRs, editing code, committing | It is a review tool, not an IDE |
| GitLab, Azure DevOps, Bitbucket Data Center | Out of scope for now; adapter layer keeps the door open |
| Browser extension | Possible later add-on for Bitbucket gaps; not in this plan |
| Mobile layout | Desktop browser only; must not break below 1024 px but not designed for phones |

---

## 2. Feature list

Priority: **M** = must (v1), **S** = should (v1 if time, else v1.1), **L** = later.

### 2.1 Accounts and setup
| Feature | Prio |
| --- | --- |
| Connect GitHub with a fine-grained or classic PAT | M |
| Connect Bitbucket Cloud with an Atlassian API token (email + token) | M |
| Several accounts per forge (work and personal) | S |
| GitHub OAuth device flow (no PAT copy-paste) | L |
| Bitbucket OAuth consumer flow | L |
| Pick repos and workspaces to watch; auto-suggest from "my recent PRs" | M |
| Tokens stored in OS keychain | M |
| Detect installed AI CLIs, version and login state | M |
| Map a watched repo to a local checkout path (optional) | S |

### 2.2 Inbox and triage (both forges)
| Feature | Prio |
| --- | --- |
| One unified list across both forges and all watched repos | M |
| Default inbox: review requested, my own PRs, all open PRs in watched repos (decision 16) | M |
| Sections: Review requested, Changes since my review, Mine, Watched repos, Done, Snoozed | M |
| Custom sections from saved filters (gh-dash style) | S |
| Filters: forge, repo, author, bot vs human, size, risk tier, CI state, draft, age, local tag | M |
| Sort: newest activity first (default in M1 to M5); from M6 risk + age (default), updated, size, oldest waiting (decision 54) | M |
| Row shows: forge icon, repo, title, author, size, risk tier, CI, review state, my state, AI state, age, comments count | M |
| Preview pane: summary, risk reasons, top findings, checks, without opening the PR | M |
| Risk score (heuristic) with tier Low / Medium / High and the reasons | M |
| "Next reviewable" queue: one key opens the best next PR | M |
| Mark done (hide until PR changes) and snooze (until time or until update) | M |
| Local tags (labels) on any PR, both forges | S |
| Show native GitHub labels next to local tags | S |
| Changes-since-my-review badge (new commits after my last review) | M |
| Stale PR indicator (waiting on me > N hours) | S |
| Desktop notification for new review requests. Built: OS notification from the local server, click opens the PR (Linux only), setting review requests / all new PRs / off (decisions 224, 225, `docs/specs/desktop-notifications.md`) | L |

### 2.3 Single-PR review screen
| Feature | Prio |
| --- | --- |
| Header: title, repo, branches, author, state, CI, mergeability, reviewers, risk | M |
| Overview tab: description (rendered, sanitized), AI summary, intent check, risk reasons | M |
| Files tab: file tree + diff viewer (split and unified) | M |
| Syntax highlighting, virtualized large diffs | M |
| Mark file viewed (native on GitHub, local on Bitbucket) | M |
| Viewed resets per file when that file changes (both forges) | M |
| Hide noise: generated files, lockfiles, vendored, whitespace, pure renames; one click to reveal | M |
| Moved-code detection (show as "moved", not as delete + add) | S |
| Guided file order: grouped by concern, dependency order, tests next to code | S |
| Interdiff: "changes since my last review" view | M |
| Pick any commit or commit range | S |
| Existing threads shown inline and in a Conversation tab | M |
| Outdated threads shown, with original position | M |
| Checks panel: CI status, failing jobs with links | M |
| Test-evidence panel: which changed code has test changes | S |
| Semantic diff (difftastic) toggle | L |
| Expand context lines (from API, no checkout needed) | M |
| Full-file view of any changed file | M |
| Open in forge (browser) for anything we lack | M |

### 2.4 PR actions (per forge detail in section 8)
| Feature | Prio |
| --- | --- |
| Comment on a line, a line range, a whole file, or the PR | M |
| Reply to a thread | M |
| Resolve / unresolve a thread | M |
| Suggested change (GitHub native; Bitbucket as a code block) | M |
| Draft batch: collect comments locally, submit together | M |
| Submit review: Comment / Approve / Request changes, with a summary | M |
| Withdraw approval or request-changes | M |
| Edit and delete my own comments | M |
| Add / remove reviewers | S |
| Merge with strategy (shows only strategies the repo allows) | M |
| GitHub merge queue: "Add to the merge queue" switch in the merge dialog, GitHub only, user-triggered (decision 61). Separate from decision 59: no auto-merge and no admin override, a PR that cannot be merged yet keeps the Merge button disabled | S |
| Decline / close; reopen (GitHub only) | M |
| Convert to draft / ready for review | S |
| Edit title and description | S |
| Bitbucket tasks: list, create, resolve | S |
| GitHub reactions | L |
| Update branch (GitHub) | L |

### 2.5 AI features
| Feature | Prio |
| --- | --- |
| Engine selector: Claude Code or Codex. Default Claude Code. Last choice saved and reused | M |
| AI review started by the user, on selected PRs or on all PRs in a list. Never automatic. Always asks for a confirm first, also for one PR (decision 27) | M |
| PR summary: what changed, grouped by concern | M |
| Intent check: does the diff do what the title, description and linked issue say, and only that | S |
| Findings: file, line, severity, category, explanation, evidence, confidence | M |
| Verify pass: a second run re-checks each finding; unverified ones are hidden or marked | S |
| Accept finding into a draft comment, edit before posting | M |
| Dismiss finding with a reason (feeds precision metric) | M |
| Chat about the PR (ask questions, multi-turn) | M |
| Ask about a selected line or range ("why", "what calls this") | M |
| Draft a review summary from accepted findings and my comments | S |
| Draft a reply to an existing thread | S |
| Suggested fix as a suggestion block (human accepts) | S |
| Per-repo review rules file (what to look for, what to ignore) | S |
| Cluster summary: describe the common pattern of a PR group | S |
| Live stream of AI progress in the UI | M |
| Cost and usage per run, concurrency cap (no daily cap) | M |
| Cancel a running job | M |
| Model choice per engine | S |
| Hand-over to the other engine at a usage limit: a switch in Settings > AI, off by default (decision 55) | S |

### 2.6 Bulk methods
| Feature | Prio |
| --- | --- |
| Multi-select in inbox (range, all visible) | M |
| Bulk actions: done, snooze, tag, run AI, approve, request changes, comment. No bulk merge (decision 12) | M |
| Bulk approve safety checks (CI green, equivalent to representative, sample done, sensitive paths held). No override | M |
| Sensitive paths: editable default list shipped (auth and permissions code, CI and deploy config, database migrations, secrets and env files, lockfiles); users change it in Settings (decision 52) | M |
| Bulk confirm screen listing every PR, its CI, risk and what will happen | M |
| Partial failure handling: per-PR result, retry failed | M |
| Auto clusters: same bot or author, same title template, same file pattern, same normalized diff | S |
| Cluster review: review one representative in full | S |
| Equivalence check: each member diff compared to the representative; deviations drop out | S |
| Sampling: the user sets the sample per group; the tool suggests one, no fixed rate. Sensitive-path members are always included | S |
| Dependency-bump view: package, version jump class (patch/minor/major), changelog link | S |
| Audit log of every bulk action | M |

### 2.7 Keyboard power use
| Feature | Prio |
| --- | --- |
| Every action reachable by keyboard | M |
| Command palette (`Mod+K`) with fuzzy search over actions, PRs, repos, themes | M |
| Shortcut overview overlay (`?`). A separate overlay from the palette (decision 26) | M |
| Chords with `g` prefix for navigation | M |
| Dangerous actions need `Shift` plus a confirm | M |
| Remappable shortcuts | L |

### 2.8 Light and dark mode
| Feature | Prio |
| --- | --- |
| Light, dark, follow system | M |
| Diff and syntax themes matched to the mode | M |
| High-contrast check (WCAG AA) on both modes, for every built-in theme | M |
| Dyslexia-friendly options: font choice, line spacing | S |

### 2.8a Theming (decisions 28-38, 41-43)
Detail lives in `docs/designs/THEMING.md` and `docs/designs/theming/`. Not repeated here.
The 11 themes and the theming system are locked as the design base (decision 42).

| Feature | Prio |
| --- | --- |
| 11 built-in themes: Raycast (default on first start), Linear, Gmail, Arc, Cursor, ChatGPT, Discord, Windows 95, Mac OS X Aqua, GNOME, KDE | M |
| Every theme in light and dark. Dark is its own design, not an inversion | M |
| Structure layer (layout, spacing, sizes, density) that themes never touch | M |
| One CSS file per theme. Themes set colours, surfaces, borders, radii, shadows, fonts | M |
| Stable `data-prr` hook on every element, so any element is easy to target | M |
| Design tokens as the main styling input; hooks only for what tokens cannot do | M |
| User themes: drop a CSS file in the `themes/` folder of the prr config directory (for example `~/.config/prr/themes/`). Works in every repo; no per-repo theme folder (decision 43). The theme is named after the file (`twitch.css` gives "Twitch") | M |
| Theme picker in Settings > Appearance and in the command palette | M |
| AI theming guide (`THEMING.md`): an AI agent can build a theme from "make it look like <app>" | M |
| Five colour conventions (AI colour only on AI content, red never for selection, one main button per view, Approve neutral, AI buttons lightly tinted) are advice in the guide, not hard rules (decision 39) | M |
| Theme check tools: contrast, states, layout compare, clipping, hook coverage | M |
| Each theme finished to the same depth as Raycast on all main screens (decision 41) | M |
| Findings from theme work go into the guide or the theme system; a system change updates all 11 themes | M |
| Liquid Glass is not a styling target and not a theme | - |

### 2.9 Optional checkout mode
| Feature | Prio |
| --- | --- |
| Detect that `prr` runs inside a checkout of a watched repo | S |
| Check out the PR head into a separate worktree (never touch the user's working tree) | S |
| Sparse checkout of changed dirs for massive repos | S |
| AI can read and search surrounding code in the worktree | S |
| Clean degrade: no checkout, failed fetch, or too big means API-only mode with a visible banner | M |
| Clean up worktrees on PR close or after N days | S |

"Clean degrade" is **M** even though checkout mode is **S**: the tool must work fully without it (decision 7).

### 2.10 Quality metrics (local, per user, no telemetry)
| Feature | Prio |
| --- | --- |
| P75 time in review, time to first action, per forge and repo | M |
| Depth guardrail: time viewing diff, files viewed %, comments per 100 lines | M |
| AI precision: accepted vs dismissed findings, by category and engine | M |
| Reverts or fix-up PRs within 14 days of a merge I approved | S |
| Bulk audit: sample miss rate for clusters | S |
| Export metrics (Export menu: CSV or JSON, decision 62) | L |

---

## 3. Screen inventory

Design rules for all screens:
- Desktop first, min width 1024 px. Dense but calm.
- Keyboard focus is always visible (2 px ring).
- Every list row and panel has: loading, empty, error and stale states.
- Forge shown by the real GitHub or Bitbucket logo (decision 25), small, on every PR reference. No text badges.
- Light and dark for every screen.
- Every screen is themable (section 4.10). Mockups exist for the theme picker (`settings-appearance`, `palette-theme`) and for shared states (`states`).
- Colour conventions (decision 39): AI colour only on AI content, red never for selection, one main button per view, Approve neutral, AI buttons lightly tinted. Advice for themes, not hard rules.
- Shortcut hints shown as small key caps next to buttons.
- The top nav is identical on every screen: Inbox `g i`, Bulk `g b`, AI jobs `g j`, Metrics `g m`, Audit log `g l`, Settings `g s` (decision 58).

`Mod` = `Cmd` on macOS, `Ctrl` elsewhere.

### 3.0 Global shortcuts (all screens)
| Key | Action |
| --- | --- |
| `?` | Shortcut overview overlay (separate from the palette, decision 26) |
| `Mod+K` | Command palette (separate from the shortcut overview, decision 26) |
| `/` | Focus search or filter |
| `g i` | Go to Inbox |
| `g b` | Go to Bulk / clusters |
| `g j` | Go to AI jobs |
| `g m` | Go to Metrics |
| `g l` | Go to Audit log |
| `g s` | Go to Settings |
| `g r` | Refresh now |
| `Shift+T` | Cycle mode (light / dark / system) of the current theme; mode is remembered per theme (decision 78). Picking a theme is in Settings or the palette |
| `Esc` | Close dialog, drawer or clear selection |

### 3.1 First run: Connect
- **Shows:** welcome, 3 steps: connect forge(s), pick repos, check AI engines.
- **Step 1 Connect:** cards for GitHub and Bitbucket Cloud. Each: token field, link to create the token with the right scopes pre-listed, "Test" button, result (login, scopes found, missing scopes in red).
- **Step 2 Repos:** searchable list of repos and workspaces the token can see, grouped by org/workspace, checkboxes. Suggested repos on top (recent activity).
- **Step 3 AI:** two rows, Claude Code and Codex: installed? version, logged in? Buttons "Re-check", link to install docs. Engine selector, default Claude Code.
- **Actions:** Test, Skip forge, Back, Finish.
- **Keys:** `Tab` moves, `Enter` next step, `Mod+Enter` finish.

### 3.2 Inbox (home)
Layout: left sidebar (sections) | centre list | right preview pane (toggle).

**Top bar**
- Search/filter field, filter chips (forge, repo, author, risk, CI, size, bot, draft, tag).
- Sync status: "Synced 40 s ago", per-forge rate budget dot (green / amber / red), click for details.
- AI status: running jobs count.
- Theme toggle. The main nav (Inbox, Bulk, AI jobs, Metrics, Audit log, Settings) sits in the same bar on every screen (decision 58).

**Left sidebar: sections**
- Review requested (count), Changes since my review, Mine, Watched, Saved filters, Snoozed, Done.
- Repos list below, grouped by forge, with counts.

**Centre list: PR rows**
- Checkbox, forge icon, repo, `#id`, title, author avatar + bot badge, size (`+120 −30`, files), risk chip (Low / Med / High), CI icon, review state (approved by N, changes requested), my state (new / seen / reviewed / changed since review), AI state (none / queued / running / N findings, highest severity), age, comments count, cluster badge if in a cluster.
- Group-by toggle: none / repo / cluster / risk.
- Selected rows show a sticky bulk bar at the bottom: count, actions (Done, Snooze, Tag, Start AI review, Approve, Request changes, Comment). No Merge.
- **Start AI review** is the main (solid) button on the inbox, in the theme's accent, with a small AI badge instead of a purple fill (decision 40). It always asks for a confirm, also for one PR (decision 27).

**Right preview pane**
- Title, description excerpt, AI summary (3 lines), risk reasons (bullets), top 3 findings, checks, reviewers.
- Buttons: Open, Approve, Request changes, Done.

**States:** first sync (skeleton rows + progress per repo), empty section ("Inbox zero" illustration), rate-limited (amber banner with reset time), token expired (red banner, "Fix" link).

**Keys**
| Key | Action |
| --- | --- |
| `j` / `k` | Next / previous row |
| `Enter` or `o` | Open PR |
| `Space` | Open next reviewable PR (top of queue) |
| `x` | Toggle select row |
| `Shift+j` / `Shift+k` | Extend selection |
| `Mod+A` | Select all visible |
| `1`-`9` | Jump to section |
| `p` | Toggle preview pane |
| `e` | Mark done |
| `s` | Snooze (opens picker) |
| `l` | Tag (opens picker) |
| `Shift+I` | Start AI review on selection (or on all PRs in the list). Always asks for a confirm, also for one PR (decision 27) |
| `Shift+A` | Approve (selection; opens bulk confirm if > 1) |
| `Shift+R` | Request changes |
| `Shift+M` | Merge the focused PR (single PR only, always confirm; disabled with a multi-selection) |
| `c` | Open cluster of this PR |
| `f` | Open forge page in browser |

### 3.3 PR review screen
Layout: header bar | tab strip | main area. Files tab main area = file tree (left) | diff (centre) | findings rail (right, collapsible). Chat drawer slides from the right over the rail. Draft tray docked at the bottom.

**Header**
- Forge icon, repo, `#id`, title (editable on click), state badge, draft badge.
- Branches `source → target`, author, age, size, risk chip with reasons on hover.
- CI summary, mergeability (conflicts, required approvals, blocking checks).
- Reviewers with their state.
- Position in queue: "3 of 27", prev / next arrows.
- Buttons: Approve, Request changes, Merge, More (close, draft, edit, reviewers, open in forge).
- Mode chip: "Checkout" or "API only" (with tooltip why).

**Tab: Overview**
- Rendered description (sanitized markdown).
- AI summary grouped by concern, each concern links to its files.
- Intent check: "Matches description" / "Does more than described: …" / "Unclear".
- Risk reasons list (size, sensitive paths, no tests, new author, CI red).
- Linked issue if found.

**Tab: Files (main work area)**
- *File tree panel:* grouped by concern (default) or folder. Each file: status icon (added / changed / deleted / renamed / moved), `+/−`, viewed check, findings count dot, thread count. Hidden-noise group collapsed at bottom ("12 generated files hidden").
- *Diff panel:* one file at a time or continuous scroll (toggle). Split / unified. Inline threads and inline AI findings (distinct style: AI findings have a left accent and an "AI" tag). Line gutter "+" to comment. Expand-context arrows. Interdiff toggle at top ("All changes" / "Since my review at abc123" / pick range).
- *Findings rail:* list of AI findings for the PR, sorted by severity then file order. Each card: severity, title, file:line, short body, confidence, verified tick. Buttons: Accept (to draft), Edit, Dismiss (with reason menu), Ask (opens chat about it). Filter: severity, status.
- *Diff toolbar:* split/unified, whitespace, hide noise, interdiff picker, file order, theme of diff.

**Tab: Conversation**
- Timeline: description, commits, reviews, threads (resolved collapsed), status changes, Bitbucket tasks.
- Reply, resolve, edit, delete inline.

**Tab: Checks**
- List of checks/statuses with state, duration, link out. Failing first.
- Test-evidence block: changed source files vs changed test files.

**Chat drawer**
- Thread of messages with the AI about this PR. Context chips at top: "PR diff", "Selected lines L40-58", "Checkout: yes/no".
- Input with "Ask about selection" when lines are selected.
- Stream shows tool use in small grey lines ("Read src/auth.ts").
- Any AI text can be turned into a draft comment with one click (never posted automatically).
- Engine selector (last choice remembered), cost of this chat so far, Stop button.

**Draft tray (bottom)**
- Count of draft comments, expandable list (file:line, first line of body, origin: me / AI-accepted).
- Disclosure preview line shown under each draft (read-only).
- Buttons: Submit review (opens 3.4), Discard all.

**Keys (PR screen)**
| Key | Action |
| --- | --- |
| `j` / `k` | Next / previous hunk |
| `Shift+j` / `Shift+k` | Next / previous file |
| `]` / `[` | Next / previous AI finding |
| `n` / `Shift+N` | Next / previous PR in queue |
| `b` | Back to inbox |
| `1`-`4` | Tabs: Overview, Files, Conversation, Checks |
| `v` | Mark file viewed and jump to next unviewed file |
| `c` | Comment on current line (or selection) |
| `Shift+C` | Comment on whole file |
| `g c` | Comment on the PR |
| `s` | Suggested change on selection |
| `Enter` | On a finding: accept to draft |
| `d` | On a finding: dismiss |
| `e` | On a finding or draft: edit |
| `r` | Reply on focused thread |
| `Shift+X` | Resolve / unresolve focused thread |
| `i` | Toggle interdiff (since my review / all) |
| `u` | Toggle split / unified |
| `w` | Toggle whitespace |
| `h` | Toggle hidden noise |
| `t` | Focus file tree (type to filter) |
| `.` | Open chat drawer |
| `Shift+.` | Ask about current selection |
| `Shift+I` | Start / re-run AI review on this PR. Always asks for a confirm (decision 27) |
| `Shift+S` | Submit review |
| `Shift+A` | Approve (opens submit with Approve preselected) |
| `Shift+R` | Request changes (same) |
| `Shift+M` | Merge dialog |
| `f` | Open on forge in browser |
| `Mod+Enter` | Send / save in any text box |

### 3.4 Submit review dialog
- Verdict radio: Comment / Approve / Request changes.
- Summary text box, "Draft with AI" button (fills box, human edits).
- List of drafts to post with checkboxes (default all on).
- Disclosure preview (exact text that will be added).
- Forge note: GitHub "posted as one review"; Bitbucket "posted as N comments, then approve / request changes". On Bitbucket, Approve and Request changes without text also post a short comment with the disclosure note (decisions 11, 24).
- No depth hint or warning on a fast approve (decision 17).
- Progress list while posting; per-item result; retry failed.
- **Keys:** `a` / `r` / `m` (comment) pick verdict, `Mod+Enter` submit, `Esc` cancel.

### 3.5 Merge dialog
- Strategy picker (only allowed ones), commit message (prefilled per strategy), delete source branch toggle.
- Blocking items list (checks, approvals, conflicts), each blocking row clearly marked red. While anything blocks, the Merge button is disabled. No auto-merge and no admin override in prr (decision 59); resolve the items on the forge.
- GitHub only: "Add to the merge queue" switch (decision 61), for repos that require the queue. The PR is only queued after you press the button; it is not auto-merge. It is separate from the "no auto-merge" rule of decision 59, which forbids merging by itself once checks pass.
- **Keys:** `Mod+Enter` merge, `Esc` cancel.

### 3.6 Bulk / clusters screen
Layout: cluster list (left) | cluster detail (right).
- **Cluster list:** each cluster: kind (bot bump, same title, same diff shape, same author batch), member count, risk mix, CI mix, status (not started / representative reviewed / sampled / done).
- **Cluster detail:**
  - Pattern summary (AI cluster summary + signature: files pattern, title template).
  - Representative PR with "Review" button (opens PR screen in cluster mode; returns here after).
  - Member table: PR, equivalence (Same / Deviates, with reason), CI, risk, sensitive-path flag, sampled flag, my state.
  - Sample panel: sample size set by the user for this group; the tool suggests a sample (random + all sensitive). Each picked PR must be opened (tick turns green when files viewed).
  - Group actions: Approve all eligible, Request changes on all, Comment on all, Mark done, Remove from cluster. No merge action.
  - "Eligible" = Same + CI green + representative reviewed + sample done. Others listed as "held" with reason. No override.
- **Keys:** `j`/`k` move, `Enter` open, `x` select, `Shift+A` approve eligible, `Shift+R` request changes, `o` open representative, `Delete` remove member.

### 3.7 Bulk confirm dialog
- Table of every target PR: forge, repo, title, CI, risk, action, warnings.
- Excluded PRs with reason (CI red, deviates, not sampled, blocked). They cannot be forced in.
- One shared comment or summary box (optional), disclosure preview. On Bitbucket, approve also posts the disclosure comment (decision 11).
- Typed confirm for > 10 PRs ("approve 14").
- Run: progress bar, per-PR result, retry failed, open audit entry.
- **Keys:** `Mod+Enter` run, `Esc` cancel.

### 3.8 Command palette
- Its own overlay, not shared with the shortcut overview (decision 26). Opens with `Mod+K`.
- Fuzzy list: actions (with key hints), PRs (by title/#id/repo), repos, sections, settings pages, themes.
- Theme step (mockup `palette-theme`): pick a theme from the palette.
- Context aware: in PR screen, PR actions rank first.
- **Keys:** type to filter, `↑`/`↓`, `Enter` run, `Esc` close.

### 3.9 Shortcut overview overlay
- Its own overlay, not shared with the palette (decision 26). Opens with `?`.
- Grid of shortcuts for the current screen plus global ones. Search box.
- **Keys:** `?` or `Esc` closes.

### 3.10 AI jobs panel
- Table: PR, kind (review, verify, chat, summary, cluster), engine + model, mode (checkout / API), state, duration, tokens, cost (if reported).
- Top: concurrency (2 of 2 running), queue length, engine health.
- Detail drawer: live stream log, prompt context list (files sent), error text.
- Actions: cancel, retry, pause queue, resume.
- **Keys:** `j`/`k`, `Enter` details, `Shift+Backspace` cancel, `Shift+P` pause/resume queue.

### 3.11 Metrics screen
- Period picker (7 / 30 / 90 days), forge and repo filters.
- Tiles: P75 time in review, P75 time to first action, PRs reviewed, median depth (files viewed %).
- Charts: time in review over time (P50/P75 lines), depth vs speed scatter per PR (no warning zone), AI precision by category and engine (bars), reverts within 14 days after my approval.
- **Export** (button with a menu, "Export ▾"): CSV or JSON, for the selected period and filters (decision 62).
- **Keys:** `[`/`]` change period.

### 3.12 Audit log
- Reached from the top nav (`g l`, decision 58).
- Every write action done through the tool: time, forge, PR, action, bulk id, result, link.
- Filter by action, bulk run, result.
- **Keys:** `j`/`k`, `Enter` open PR, `/` filter.

### 3.13 Settings
Tabs:
- **Accounts:** list, add, test, remove, scopes check. No expiry date: the Bitbucket API cannot give it (decision 66).
- **Repos:** watched list, add/remove, checkout path per repo, per-repo rules file path, sensitive path globs (editable default list, decision 52), noise globs.
- **AI:** engines status, engine selector (default Claude Code, last choice remembered), model per engine, max concurrent runs, verify pass on/off, switch "hand over to the other engine at a usage limit" (off by default, decision 55). No daily cap, no automatic runs.
- **Review:** default diff view, file order, hide-noise defaults. Sampling is set per group, not here.
- **Appearance:** theme picker (mockup `settings-appearance`: 11 built-in themes plus user themes), light / dark / system remembered per theme (decision 78), font, font size, line height, diff theme.
- **Keyboard:** list of shortcuts (read-only in v1).
- **Disclosure:** preview of the note (fixed text "Posted with prr · AI-assisted review", not removable; decision 10).
- **Data:** local DB size, clear cache, clear worktrees, export metrics.

### 3.14 Shared banners and states
- No checkout / API-only banner (info, dismissible per PR).
- Rate-limited banner (amber, reset time, what is paused).
- Token invalid or expired (red, fix link).
- AI engine missing or logged out (amber, fix link).
- AI usage limit hit (amber, "queue paused until …").
- Offline / forge down (grey, retry).
- Stale data marker on any panel older than its refresh interval.
- Mockup `states` shows these shared states (disabled, empty, loading, error, focus, scrollbars). It is also the screen the theme tools check.

### 3.15 Start AI review confirm
- Shown every time an AI review is started, also for one PR (decision 27). Mockup `ai-confirm`.

---

## 4. Architecture

### 4.1 Overview
```
 browser (React UI, embedded in the binary)
     │  HTTP + SSE (127.0.0.1, session token)
 `prr` binary: local server (Rust, axum)
     ├── forge layer ── GitHubAdapter (GraphQL + REST)
     │                └ BitbucketAdapter (REST 2.0)
     ├── sync scheduler + rate budget
     ├── review service (drafts, submit, bulk, clusters, risk)
     ├── AI engine layer ── ClaudeCodeEngine (claude -p)
     │                    └ CodexEngine (codex exec)
     ├── context builder (API-only dir | git worktree)
     ├── metrics recorder
     └── SQLite (local state + small cache)
 OS keychain (tokens)
```

One process, one small binary (decision 56). The server, the CLI and the embedded UI ship together. `visualize-prs` (`vpr`) is the model for the single binary with embedded UI, release assets per target, install script and self-update. vpr is one crate with plain JS under `web/` (no Vite build, no workspace), so the build and embed setup is new here. Proven in M0 ([spikes/packaging](spikes/packaging.md)): Vite builds the UI into `crates/cli/ui-dist` (gitignored), `rust-embed` embeds it with `#[allow_missing = true]` (Rust-only CI jobs need no UI build), and a `build.rs` with `cargo:rerun-if-changed=ui-dist` makes a new UI build get picked up. The release workflow builds `web/` first and smoke-tests `/`.

**Repo layout (decision 48)**
| Path | Holds |
| --- | --- |
| Cargo workspace (root) | Several crates, one build |
| `core` crate | Unified PR model, risk, clusters, review service, SQLite |
| forge crates | GitHub and Bitbucket clients behind the adapter trait |
| `ai` crate (`prr-ai`) | AI engines (Claude Code, Codex), prompts, output schema; no axum, no DB (decision 110) |
| `server` crate | axum routes, SSE, sync scheduler, AI job queue and context builder |
| `cli` crate | The `prr` binary: commands, self-update, embeds `web/dist` |
| `web/` | React + TypeScript UI (Vite, pnpm). Builds into `crates/cli/ui-dist`, then embedded with `rust-embed` |

- Exact crate names and split are set in M1.
- TypeScript types for the API are generated from the Rust types (see section 5).

### 4.2 CLI
| Command | Does |
| --- | --- |
| `prr` | Start server (random free port), open browser. If already running, open it |
| `prr --no-open` | Start only, print URL |
| `prr auth add github|bitbucket` | Add token from terminal (no echo) |
| `prr doctor` | Check tokens, scopes, AI CLIs, keychain, DB |
| `prr stop` | Stop running server |
| `prr open <pr-url>` | Open a PR directly in the UI |
| `prr update` | Self-update from GitHub releases |
| `prr theme check <file>` | Check a theme file: contrast, states and hook coverage, built into the binary. Ships in M10 (decisions 51, 57). The layout compare needs a browser and stays a repo tool |

- Install like vpr (decision 47): install script, release download per target, self-update. No `cargo install`, no crates.io publishing (decision 64). No npm package.
- Name: `prr` stays, although `danobi/prr` (crates.io, Homebrew, Debian) uses the same command name. The clash is accepted (decision 63; [spikes/names](spikes/names.md)).
- Run inside a git checkout: CLI records the repo remote, so checkout mode is offered for that repo.
- One server per user. A lock file holds port and PID.

### 4.3 Forge adapter layer
One interface, two adapters, capability flags.

Sketched in TypeScript for readability. In code it is a Rust trait; the types below are Rust structs with TypeScript types generated from them.

```ts
interface ForgeAdapter {
  forge: 'github' | 'bitbucket';
  caps: {
    viewedFiles: boolean; pendingReview: boolean; suggestions: boolean;
    labels: boolean; reactions: boolean; tasks: boolean; reopen: boolean;
    fileComments: boolean; crossRepoSearch: boolean; autoMerge: boolean;
    updateBranch: boolean;
  };
  listInbox(q: InboxQuery, since?: Cursor): Promise<Page<PrSummary>>;
  getPr(ref: PrRef): Promise<PrDetail>;
  getDiff(ref: PrRef, range?: CommitRange): Promise<FileDiff[]>;
  getFile(ref: PrRef, path: string, sha: string): Promise<string>;
  getThreads(ref: PrRef): Promise<Thread[]>;
  getChecks(ref: PrRef): Promise<Check[]>;
  postComment(ref, c: NewComment): Promise<Comment>;
  submitReview(ref, r: ReviewSubmit): Promise<SubmitResult>; // atomic on GH, sequenced on BB
  resolveThread(ref, id, resolved: boolean): Promise<void>;
  approve / requestChanges / withdraw / merge / decline / reopen / setDraft /
  setReviewers / editPr / markViewed? / tasks? ...
}
```

Unified model (main types):
| Type | Key fields |
| --- | --- |
| `PrRef` | forge, host, owner/workspace, repo, number |
| `PrSummary` | ref, title, author (login, isBot), state, draft, createdAt, updatedAt, headSha, baseSha, additions, deletions, filesCount, ciState, reviewDecision, myReviewState, labels (native) |
| `PrDetail` | summary + description, branches, reviewers[], mergeability, allowedMergeStrategies, commits[] |
| `FileDiff` | path, oldPath, status, hunks[], binary, generatedHint, blobShaOld, blobShaNew |
| `Thread` | id, path?, line range, side, outdated, originalLine, resolved, comments[] |
| `Comment` | id, author, body, createdAt, editedAt, isMine, hasDisclosure |
| `Check` | name, state, url, required |

Rules:
- UI reads `caps` and hides or swaps features. It never calls a missing capability.
- Gaps filled locally (decision 5): viewed files, labels/tags, draft batch on Bitbucket.
- Bitbucket client is hand-written (structs with all-`Option` fields, `#[serde(default)]`, `Page<T>`). The swagger is a field reference only: `progenitor` fails on the spec and strict generated types break on real data (M0: answered, see [spikes/bitbucket-api](spikes/bitbucket-api.md)).
- Bitbucket caps (M0, [spikes/bitbucket-api](spikes/bitbucket-api.md)):

| Cap / feature | Bitbucket | Note |
| --- | --- | --- |
| `reopen` | false | No endpoint (Won't Fix). Hide the action |
| `updateBranch` | false | No endpoint |
| `Thread.outdated` | none from API | Compute locally (commit range vs head) or hide. Not verified |
| `tasks` | true | Full CRUD |
| resolve thread | true | `POST/DELETE .../resolve`. Confirm response with a token |
| `pendingReview` | false | No public batch submit. Local drafts stay (decision 5) |
| `fileComments` | not yet verified | Needs a token |
| suggestions | false | Risk 6 stands |
| `prCommentReplies` | true | Native reply threads on PR-level comments (decision 96, M4 spec 4.4). GitHub false (decision 90) |
| `mergeQueue` | false | No merge queue on Bitbucket (M4 spec 4.4). GitHub true |
| `atomicReview` | false | Drafts post one by one with Retry (M4 spec 4.4, 7.1). GitHub true |

### 4.4 Auth per forge
| Forge | v1 method | Scopes / notes |
| --- | --- | --- |
| GitHub | Fine-grained PAT (preferred) or classic PAT | Fine-grained: Pull requests R/W, Contents R, Metadata R, Checks R, Commit statuses R. Merge needs Contents W (it also lets the token push code): not asked by default; the connect screen lists it from M1 as an optional extra "for merging"; without it merge (M3) is disabled with an explanation (decision 67). One fine-grained token covers one owner (user or one org): several orgs need one token each, or a classic PAT. Not yet confirmed on fine-grained tokens: GraphQL search, GraphQL-only actions, check runs ([spikes/github-api](spikes/github-api.md)). Classic: `repo`. Org may require PAT approval or SSO authorization; `prr doctor` detects and explains |
| Bitbucket Cloud | Atlassian API token, Basic auth with Atlassian email | `read:repository:bitbucket`, `read:pullrequest:bitbucket`, `write:pullrequest:bitbucket`, `read:workspace:bitbucket`, `read:user:bitbucket`. App passwords are dead (stopped 2026-06-09). Tokens live 1 to 365 days (default 1 year). The API cannot tell the expiry date: no warning; prr reports when the token stops working (decision 66). `Authorization: Bearer <token>` without email is documented (not tried). Create tokens with read and write scopes: whether read alone may comment is unclear |
| Later | GitHub device flow, Bitbucket OAuth consumer | Avoids copy-paste; needs a registered app |

- Config directory: `~/.config/prr` on Linux and macOS (decision 81).
- Tokens live in the OS keychain. Fallback: file `~/.config/prr/tokens` with `0600` and a clear warning (Linux without a keyring).
- Tokens never go to the browser, never to the AI process, never into logs.

### 4.5 Sync and rate-limit strategy
Principles:
- Forge is truth. Local cache is short-lived and disposable.
- User actions first. Background sync uses only spare budget.

Scheduler:
| Priority | Work |
| --- | --- |
| P0 | Writes (comments, approve, merge) - never queued behind reads |
| P1 | Data for the open PR screen |
| P2 | Preview pane and next items in queue (prefetch 2) |
| P3 | Inbox polling |
| P4 | Background AI context fetch, metrics backfill |

Per forge:
| | GitHub | Bitbucket Cloud |
| --- | --- | --- |
| Inbox query | GraphQL `search` per section (`is:pr is:open review-requested:@me`, `author:@me`, `repo:x`). GraphQL only (REST search is a separate 30/min bucket). Search returns at most 1,000 results: warn when `issueCount > 1000` and narrow with `updated:>T` | Fan out per watched repo: `GET /repositories/{ws}/{repo}/pullrequests?state=OPEN&q=updated_on>"T"&sort=-updated_on&pagelen=50&fields=…` (max `pagelen` is 50; on 400 fall back to 50). Review-requested: add `q=reviewers.account_id="<me>"`. Authored by me: one call per workspace `/workspaces/{ws}/pullrequests/{me}`. Cap repos polled per cycle and tell the user (about 33 repos at 1,000 req/h and 120 s polls). Draft PRs may be missing from the default list: re-check with a token |
| Detail | One GraphQL query: PR, reviews, threads, checks rollup, viewed state | Separate calls: PR, diffstat, diff, comments (paged), statuses, tasks, activity. Fetch lazily on open |
| Incremental | `updatedAt` cursor; skip unchanged `headSha` | `updated_on` filter; `fields=` to trim payloads |
| Poll interval | 60 s inbox, 20 s open PR | 120 s inbox (adaptive), 30 s open PR |
| Budget | Read `X-RateLimit-*` and GraphQL `rateLimit { cost remaining }` in every query. Measured: inbox (3 sections x 50) = 5 pts, PR detail = 1 pt; planned polling is about 480 of 5,000 pts/h. `remaining` varies between responses: use the lowest seen | 1,000 req/h per user, flat for personal tokens. No remaining or reset header, only `X-RateLimit-Limit` and `-NearLimit` (brake when true). Count own calls (token bucket). On 429 honour `Retry-After` if present, else back off in minutes; do not assume a JSON body (shape seen on anon calls only: plain text, no `Retry-After`; authenticated shape not yet verified) |
| Webhooks | Not used in v1 (needs public endpoint) | Not used (needs repo admin) |

- Adaptive polling: interval grows as budget falls; inbox polling pauses below 15% budget; UI shows it.
- Bitbucket with many repos: round-robin repos by last-activity; quiet repos polled less often.
- Retries with jitter on 5xx and secondary limits. GitHub secondary limit: max 80 content writes per minute (a mutation counts 5 secondary points), so bulk posting is paced. On 403/429 wait `retry-after`, else until reset, else at least 60 s, then back off.
- Diff size: large diffs are fetched per file and virtualized ([spikes/github-api](spikes/github-api.md), [spikes/bitbucket-api](spikes/bitbucket-api.md)).
  - GitHub: never use the whole-PR `.diff` (HTTP 406 above 300 files). Use the files list and per-file patches. The list stops at 3,000 files: show "N of M files shown" from `changedFiles`. A file's `patch` is missing at 3,000 or more changed lines or about 100-150 KB: treat `patch == null && changes > 0 && !binary` as truncated, then fetch both blobs and diff locally, or link to the forge.
  - Bitbucket: does not truncate. `/diff` is one document and fails with HTTP 555 on timeout. Call diffstat first (paged), then fetch per file with `?path=` when the file is opened. On 555 show "diff too large, open on forge".

### 4.6 SQLite schema outline
Rule: **local** = things the forge lacks or that are personal; **cache** = copies of forge data, safe to delete.

| Table | Kind | Purpose |
| --- | --- | --- |
| `account` | local | forge, host, login, user uuid, keychain ref |
| `watched_repo` | local | account, owner/workspace, repo, enabled, checkout_path, rules_path, sync cursor, last_activity |
| `pr_cache` | cache | pr key, head_sha, summary JSON, risk score + reasons, etag, fetched_at (TTL) |
| `pr_local` | local | pr key, done_until_sha, snoozed_until, last_reviewed_head_sha, last_opened_at |
| `file_viewed` | local | pr key, path, blob_sha_at_view, viewed_at (Bitbucket always; GitHub only as interdiff helper) |
| `tag` / `pr_tag` | local | local labels, colours, assignments |
| `draft_comment` | local | pr key, path, line range, side, body, origin (human / ai), finding_id, state (draft / posting / posted / failed), remote_id |
| `draft_review` | local | pr key, verdict, summary, state |
| `ai_run` | local | pr key, head_sha, engine, model, kind, mode (checkout / api), state, timings, tokens, cost, session_id, error |
| `ai_finding` | local | run, path, line range, severity, category, title, body, evidence, confidence, verified, status (open / accepted / dismissed), dismiss_reason |
| `chat_session` | local | pr key, engine, model, engine session id, head_sha, context dir, cost baseline (M5, decision 109) |
| `chat_message` | local | session, role, content, selection, finding, run |
| `cluster` / `cluster_member` | local | signature, kind, representative; member equivalence, reason, sampled, sample_viewed |
| `action_log` | local | time, pr key, action, bulk_id, request summary (no secrets), result |
| `metric_event` | local | pr key, type (open, focus, file_view, comment, verdict, merge), visible_ms, at |
| `setting` | local | key / value |

- Prune: cache rows older than 7 days, AI runs for closed PRs after 30 days (keep counts for metrics; built with metrics in M9, decision 128), worktrees per setting.
- Exact M5 AI tables: `docs/specs/m5-spec.md` section 13 (decision 109).
- Migrations versioned in code and run at start-up.

### 4.7 AI engine layer
One interface, two engines. In code it is a Rust trait; sketched in TypeScript for readability.

```ts
interface ReviewEngine {
  id: 'claude-code' | 'codex';
  detect(): Promise<{ installed: boolean; version?: string; loggedIn?: boolean }>;
  run(job: EngineJob, signal: AbortSignal): AsyncIterable<EngineEvent>;
}
type EngineJob = {
  kind: 'first-pass' | 'verify' | 'summary' | 'chat' | 'cluster-summary' | 'draft-text';
  workdir: string;            // context dir or worktree
  prompt: string;             // built by us, PR text fenced as untrusted
  outputSchema?: JSONSchema;  // for findings / summary
  model?: string; maxTurns: number; timeoutMs: number;
  resumeSessionId?: string;   // chat
};
type EngineEvent =
  | { type: 'text'; delta: string }
  | { type: 'tool'; name: string; detail: string }
  | { type: 'result'; output: unknown; sessionId?: string; usage?: Usage; costUsd?: number }
  | { type: 'error'; message: string; retryable: boolean; limitHit?: boolean };
```

**Headless invocation** (flags checked in M0 with Claude Code 2.1.337 and codex-cli 0.174.0; M0: answered, see [spikes/ai-cli](spikes/ai-cli.md)). Codex cells are not verified with `codex exec`; M5 enables Codex without that re-test (decision 132), the test stays open.
| | Claude Code | Codex |
| --- | --- | --- |
| Command | `claude -p` (prompt on stdin) | `codex exec -` (prompt on stdin) (not yet verified with `codex exec`; re-test after 2026-12-10) |
| Streaming | `--output-format stream-json --verbose` (JSON lines) | `--json` (JSON lines events) (not yet verified with `codex exec`; re-test after 2026-12-10) |
| Read-only tools | `--tools "Read,Grep,Glob" --allowedTools "Read(./**)" "Grep(./**)" "Glob(./**)" --setting-sources "" --settings <readonly.settings.json>` (settings: `defaultMode dontAsk`, deny Bash/Edit/Write/Web*), plus `--strict-mcp-config` so the user's MCP servers stay out (spike A7.3; a saved setting, on by default, decision 130). A plain `--allowedTools "Read"` allows reads outside the dir. Never `--bare` (API key only) | `-c approval_policy=never --ignore-user-config` and a permission profile via `-c default_permissions=...` (`:root` deny, `:minimal` + `:workspace_roots` read). No `--sandbox` with the profile. Seen only through `codex sandbox` (not yet verified with `codex exec`; re-test after 2026-12-10) |
| Working dir | spawn with `cwd = workdir` | `-C workdir --skip-git-repo-check` (not yet verified with `codex exec`; re-test after 2026-12-10) |
| Structured output | `--json-schema '<json>'`, read `structured_output` on the final `result` event; check it is present | `--output-schema <file>` (+ `-o`) (not yet verified with `codex exec`; re-test after 2026-12-10) |
| Chat resume | `--resume <session_id>` | `codex exec resume <thread_id> -c ...` (no `-C` or `--sandbox`: repeat the profile with `-c`) (not yet verified with `codex exec`; re-test after 2026-12-10) |
| Limits | `--max-turns` (works but not in `--help`; cap not proven) and our timeout; no budget cap. Review 60 turns / 20 min, chat turn 30 turns / 10 min, configurable in settings (decision 131) | our timeout (same values) |
| Usage | `result` event: `usage`, `total_cost_usd` (whole-conversation total on resume: subtract the previous value) | `turn.completed.usage` (docs only, not observed) |
| Limit detect | `rate_limit_event`, `system/api_retry`, error text (error shape not yet seen) | `error` / `turn.failed` message text `usage limit` (seen once) |

- **Paths are runtime values.** The Codex profile file in the repo is a template with placeholders (`{{CODEX_PACKAGES_DIR}}`, `{{CONTEXT_DIR}}`). prr fills them at run time: the canonical absolute context dir and the codex install dir found from the executable. Never a literal home path in code, config or repo.
- **Codex ignores the profile when `sandbox_mode` is set** (user config, project config or `--sandbox`). So prr passes `--ignore-user-config` and never trusts the context dir. Not yet confirmed with `codex exec`; test cases are in [spikes/ai-cli](spikes/ai-cli.md#codex-re-test-after-2026-12-10).
- Claude: the same flags also blocked absolute and `~` paths (verified by running).
- Review runs use `--setting-sources ""`, so the user's `~/.claude` settings and CLAUDE.md stay out.

- Spawned with `tokio::process`, clean env (only `PATH`, `HOME`, locale, CLI's own config vars). No forge tokens.
- Output parsed and validated with serde (typed structs, unknown shapes rejected). Invalid output: one retry with "fix your JSON", then fail the job.
- Both CLIs use the user's own subscription login (decision 4). No API keys.

**Cost and concurrency**
- Global max concurrent runs: default 2. Per-engine cap: 2.
- Queue priority: chat > open PR > preview/next > list-started AI review.
- No daily cap and no automatic runs: every run is started by the user (decision 14).
- Usage-limit errors from a CLI pause that engine's queue and show the banner. Hand-over to the other engine happens only if the switch in Settings > AI is on (off by default, decision 55).
- A new head gets a new run; a finished review can be run again at the same head after a confirm, for example with another engine or model (decision 129). At most one queued or running review per PR head. Findings of old runs are kept and marked "outdated"; they can still be accepted, with a warning (decision 118).
- Large PRs: M5 sends everything, no size limits and no split (decision 113). A split into file groups (by concern) under a token budget is for later.

**Context: without a checkout (default, always works)**
- Build a temp context dir per run (deleted after a review run; a chat keeps its dir while the chat lives and deletes it on a new PR head, when the chat is cleared, or after 7 days, decision 122):
  - `pr/meta.json` (title, author, branches, linked issue text): marked untrusted.
  - `pr/diff.patch` (whole diff, decision 113).
  - `files/head/<path>` for changed files (head version), `files/base/<path>` for their base version.
  - `rules.md` from the repo rules file, only when the per-repo switch is on (off by default, decision 126).
  - Obvious secrets (AWS, GitHub, Slack keys, private key blocks) masked in every file; the PR shows a warning that it seems to contain committed credentials (decision 127).
- Fetched via the API at P4 priority. Bitbucket raw-file limit (5,000/h) counted.
- Engine can Read / Grep only inside this dir, **but only with the read-only flags and settings in the table above**. With the first-planned flags both CLIs could read files outside the dir (M0). For Codex this holds only once verified with `codex exec` (re-test after 2026-12-10). Not tested yet: symlinks in the dir, MCP servers and hooks (M5).

**Context: with a checkout (optional)**
- Only when the repo has a mapped local checkout and the remote matches the PR repo.
- `git fetch` the PR head (GitHub `pull/N/head`; Bitbucket source branch, fork remote if needed).
- `git worktree add` into `~/.cache/prr/worktrees/<repo>/<pr>` at the head sha. Sparse checkout (cone mode) of changed dirs plus their parents if the repo is over a size threshold.
- Engine cwd = worktree. Same read-only tools, now over real surrounding code.
- Never touches the user's working tree or branches. Never runs code.
- Degrade: any failure (no remote match, fetch error, timeout, disk limit) means API-only mode for that run, with the reason in the job log and the banner.

**Verify pass (S)**
- Second run gets each finding plus the code, must answer: valid / invalid / unsure, with evidence (quote of lines).
- Invalid findings hidden by default (toggle "show rejected"). Unsure shown with a mark.
- Prompts never tell the AI the change is safe or "bug-free" (research 04: framing cuts detection).

### 4.8 Comment disclosure (decisions 8, 10, 11)
- Server appends the note at post time. The UI shows it as a read-only preview; it cannot be removed.
- Applies to: line comments, file comments, PR comments, replies, review summary bodies, suggestion comments, bulk comments.
- Format: one italic line under a separator, plain markdown so both forges render it. Wording is fixed (decision 10):
  `---`
  `_Posted with prr · AI-assisted review_`
- On Bitbucket, an approve and a request changes without text always also post a short comment with the note (decisions 11, 24).
- Our own comments are recognized by the footer, so the UI can show "posted via prr".

### 4.9 Security
| Threat | Handling |
| --- | --- |
| Token theft | OS keychain; tokens stay in server process; never sent to browser, AI process or logs; redaction in error messages |
| Other local sites calling our server (CSRF, DNS rebinding) | Bind `127.0.0.1` only; random port; random session token passed once in the opened URL, then an `HttpOnly SameSite=Strict` cookie; check `Host` and `Origin` on every request; no CORS |
| Prompt injection from PR title, body, comments, code | PR content fenced and labelled untrusted in prompts; engine has read-only tools in a sandboxed dir; no network tools; no forge tokens in env; output is data (serde-validated JSON), never commands; AI output cannot trigger any action |
| AI posting by itself | No code path from engine output to a write call. All writes come from a UI action with a user gesture. Bulk writes need a confirm screen |
| XSS from PR markdown | Render with a sanitizer (no raw HTML, safe links, no inline scripts); diff text always escaped |
| Running untrusted code | Never build, test or run hooks. Worktrees created with hooks disabled (`core.hooksPath=/dev/null`) |
| Secrets in diffs sent to AI | Code goes only to the user's own CLI (decision 6). Still mask obvious secrets (key patterns) in the context dir as a should-have |
| Fork PRs / outside contributors | Same read-only rules; "external contributor" badge in UI |
| Local data | DB in user config dir with `0600`; holds no tokens |
| Data leaving the machine | No telemetry or crash reports (decision 21). Network calls go only to the forges, to the user's own AI CLI, and to github.com releases for the update check (on by default, off switch in Settings, no token and no user data; decision 196). The browser also loads avatar images (the page's `img-src`) from `avatars.githubusercontent.com` (GitHub) and Atlassian's avatar host `avatar-management--avatars.us-west-2.prod.public.atl-paas.net` (Bitbucket; decision 209); those requests carry no token and no prr data, and no other image host is allowed |

### 4.10 Theming (decisions 28-38, 41-43)
The 11 themes and the theming system are locked as the design base (decision 42).
Full rules: `docs/designs/THEMING.md`. Reference pages: `docs/designs/theming/` (`hooks.md`, `tokens.md`, `tools.md`, `tips.md`). Not repeated here.

| Layer | Owns | Themes may edit |
| --- | --- | --- |
| Structure | Layout, spacing, sizes, density, type scale | Never |
| Base skin | Token-driven default look for every hook | Never (override it) |
| Theme | Tokens plus hook rules, one CSS file | Yes |
| Switch | Loads the one chosen theme file last | No |

- 11 built-in themes, each in light and dark: Raycast (default), Linear, Gmail, Arc, Cursor, ChatGPT, Discord, Windows 95, Mac OS X Aqua, GNOME, KDE.
- The look-alike themes keep their names (decision 53). A theme is removed if its company objects.
- Liquid Glass is not a target. It is only an archived layout reference in the mockups.
- Every element has a stable `data-prr` hook that says where it is. Hooks do not change between releases without a migration note.
- Design tokens give most of the look. Hook rules cover the rest.
- A theme never changes layout. It sets colour, surface, border, radius, shadow, font.
- User themes: a CSS file dropped in `themes/` in the prr config directory (`~/.config/prr/themes/`, on macOS too, decision 81). Global, not per repo (decision 43). The file name is the theme name.
- Two layout tokens, set by a theme and applied by the structure layer: `--app-inset` (space from the window edge to every outer edge of the app) and `--pane-gap` (space between adjacent panes). Unset = classic layout. Set = uniform. Set both to float the panes evenly.
- Theme tools: besides contrast, states, layout compare and hook coverage, a clipping check fails any text or control cut off by an ancestor (on by default, both modes, every screen). A theme that sets the two tokens must show no clipping at 0 to 12 px.
- Theme picker: Settings > Appearance and the command palette. Light / dark / system is a separate choice, remembered per theme (decision 78).
- The colour conventions are advice in the guide. Contrast and "never change layout" are hard rules, and the check tools enforce them.
- An AI agent builds a theme from the guide (`THEMING.md`). Findings go back into the guide or the system.
- When the structure changes, all 11 built-in themes are updated in the same change.

---

## 5. Tech stack

| Layer | Pick | Why (one line) |
| --- | --- | --- |
| Language (CLI + server) | Rust (stable), `clap` for the CLI, `anyhow` for errors | One small single binary (vpr is 3.3 to 3.7 MB; Node, Bun and Deno binaries are about 100 MB), decision 56 |
| Language (UI) | TypeScript | Unchanged; the UI keeps the React ecosystem |
| Runtime | `tokio` | Standard async runtime for axum, child processes and timers |
| Server | `axum` | Small, typed routes, built-in SSE; same as vpr |
| Streaming to UI | Server-Sent Events (axum) | One-way streams for AI output and sync status; simpler than WebSockets |
| UI embedding | `rust-embed` with `mime-guess`, `#[folder = "ui-dist"]` and `#[allow_missing = true]`; `build.rs` with `cargo:rerun-if-changed=ui-dist` (M0: answered, see [spikes/packaging](spikes/packaging.md)) | UI files built by Vite are compiled into the binary; Rust-only CI needs no UI build. The release workflow builds `web/` first and smoke-tests `/` |
| DB | SQLite via `rusqlite` 0.43 (bundled) + `rusqlite_migration` 2.9 (version in `user_version`); `tokio-rusqlite` 0.10 for async (one writer, one reader, WAL, `synchronous=NORMAL`). Behind a small own `Db` module (M0: answered, see [spikes/rust-stack](spikes/rust-stack.md)) | Local DB with no system SQLite needed; migrations run at start-up. Versions move together (shared `libsqlite3-sys`); `refinery` stops at rusqlite 0.40 |
| GitHub client | Hand-written thin `reqwest` client behind the adapter trait (M0: answered, see [spikes/github-api](spikes/github-api.md)) | Needs every response's rate-limit headers, partial GraphQL data and `X-GitHub-SSO`; `octocrab` does not expose them on typed paths |
| Bitbucket client | Hand-written structs on `reqwest` (M0: answered, see [spikes/bitbucket-api](spikes/bitbucket-api.md)) | `progenitor` fails on the spec; the swagger is a field reference only |
| Validation | `serde` (+ `serde_json`) typed structs | Validates AI output and API input at the edge |
| Type sharing | TypeScript types generated from Rust with `ts-rs` 12 into `web/src/generated/` (M0: answered, see [spikes/rust-stack](spikes/rust-stack.md)) | One source of truth for the unified PR model; CI regenerates into a temp dir and `diff -r` fails on drift. Forge ids are opaque strings on the wire; local counters are `i64` with `#[ts(type = "number")]` only below 2^53 |
| Dates | `jiff` 0.2 with ts-rs feature `jiff-impl` (M0: answered, see [spikes/rust-stack](spikes/rust-stack.md), [spikes/licenses](spikes/licenses.md)) | Not `chrono`: RUSTSEC-2026-0543, fails `cargo deny`. `jiff` passes. Fallback: `time` |
| UI framework | React 19 + Vite (pnpm, in `web/`) | Largest ecosystem; diff libraries target React |
| Routing and data | TanStack Router + TanStack Query | Typed routes, cache, background refresh, prefetch for "next PR" |
| Virtual lists | TanStack Virtual | Inbox with thousands of rows and long diffs |
| Diff viewer | `@pierre/diffs` + Shiki, wrapped behind our own `DiffView` (M0: answered, see [spikes/diff-viewer](spikes/diff-viewer.md)) | Line annotations fit AI findings and threads; virtualized (fallback `@git-diff-view/react`). Shiki trimmed with Vite aliases to a fixed set (28 languages, 2 themes: `dist` 11.8 MB to 3.5 MB); relies on 1.7.x internals, re-check on upgrade. Annotations are not windowed: render lazily |
| Styling and themes | Tailwind CSS for layout, spacing and utilities; the mockup CSS stays for styling and theming (tokens, theme hooks, themed components), one plain CSS file per theme (section 4.10, decision 69). Theming must work exactly as in the mockups | Light and dark from one token set; themes swap without touching layout |
| UI primitives | Radix UI | Accessible dialogs, menus, popovers |
| Command palette | `cmdk` | Proven palette component |
| Shortcuts | `tinykeys` + own scope manager | Small, supports chords like `g i` |
| Markdown | `react-markdown` + `rehype-sanitize` | Safe rendering of PR text |
| Charts | Recharts | Enough for metrics, themeable |
| Keychain | `keyring` 4.x, default `v1` feature (macOS Keychain, Windows, Linux Secret Service) (M0: answered, see [spikes/rust-stack](spikes/rust-stack.md)) | No silent mock in 4.x: a missing store gives `NoDefaultStore` (check `Entry::store_status()` at start-up) and maps to the `0600` file fallback (risk 21). Tests use a fake behind a small own trait. macOS: docs only, not yet run |
| Git | system `git` via `tokio::process` | Worktrees and sparse checkout need real git |
| Tests (server) | `cargo test`, recorded forge fixtures served by a mock HTTP server (`httpmock` 0.9, `wiremock` 0.6 as fallback; M0: answered, see [spikes/rust-stack](spikes/rust-stack.md)), fake Claude and Codex CLIs | Offline forge mocks and contract tests without real logins; mock mounting code in one `testkit` module |
| Tests (UI) | Vitest, Playwright | Unit and end-to-end; unchanged |
| CI | GitHub Actions: `cargo clippy`, `cargo test`, UI build and tests, Linux and macOS (decision 49); `cargo deny check licenses advisories bans sources` with a committed `deny.toml` (advisories also weekly); `pnpm licenses list --prod --json` + `jq` allow-list (M0: answered, see [spikes/licenses](spikes/licenses.md)) | Same shape as vpr, plus license and advisory gates |
| Theme checks | Own scripts from `docs/designs/themes/tools/` (`check-theme`, `check-hooks`, `build-manifest`), run in CI. Repo tool until M10; then contrast, states and hook coverage ship inside the binary as `prr theme check` (decisions 51, 57). The layout compare needs a browser and stays a repo tool | Contrast (WCAG AA), states, layout compare (no moves, no clipping), hook coverage, theme list in sync |
| Packaging | One binary per target as GitHub release assets (`prr-<version>-<target-triple>.tar.gz` + `SHA256SUMS`), install script, self-update with `self_update` 1.3 (GitHub backend, `checksums` feature; no signatures and no code signing, decisions 197, 198) (decisions 47, 64; M0: answered, see [spikes/rust-stack](spikes/rust-stack.md), [spikes/packaging](spikes/packaging.md)) | Release assets, install script and self-update follow vpr. No `cargo install`, no crates.io publishing (decision 64); no npm package. Name `prr` stays, clash with `danobi/prr` accepted (decision 63). A real update on a real release is not yet run (M10) |

License check (decision 23, AGPL-3.0): the UI picks are MIT or Apache-2.0 (for example the Apache-2.0 diff library `@pierre/diffs`, Playwright). Checked in M0 ([spikes/licenses](spikes/licenses.md)): 265 Rust crates, all AGPL-compatible; `aws-lc-sys` carries OpenSSL-lineage code that is Apache-2.0, not the old advertising license. CI checks new dependencies with `cargo deny` and `pnpm licenses`. The GitHub and Bitbucket logos are trademarks and are not covered by the AGPL; follow each brand guideline.

---

## 6. Milestones (build order)

Size for one developer: **S** ≈ 1 week, **M** ≈ 2 weeks, **L** ≈ 3-4 weeks.
Before M1: designs from section 3 approved (decision 7). Met: decisions 44 and 60.

| # | Milestone | Usable result | Size | Status |
| --- | --- | --- | --- | --- |
| M0 | Spikes. **Done (2026-12-08): [docs/spikes/README.md](spikes/README.md), 75 items** (43 run, 27 docs, 5 unverified) | Written answers for every "verify" item in section 7 (BB auth, BB reviewer filter, CLI flags, read-only enforcement, diff lib), the Rust picks (GitHub and Bitbucket clients, migrations crate, `keyring`, mock server, type generation, self-update crate, async `rusqlite`), crate licenses against AGPL-3.0, the packaging spike (`rust-embed` of Vite output, Rust-only CI) and the name check. Outcomes: `cargo install` dropped (decision 64), name `prr` kept (decision 63). Test access set up (decision 45) | M | Done ([PR #3](https://github.com/ianwijma/pr-reviewer/pull/3)) |
| M1 | Skeleton + GitHub inbox | Rust workspace, `web/` UI embedded in one binary, CI (clippy, tests, Linux and macOS), generated types. `prr` opens UI; connect GitHub; unified inbox, newest activity first (decision 54), with all six sections working incl. Done and Snoozed (decision 71), filters, light/dark, keyboard core, palette and shortcut overview (two overlays). Theme system: structure layer, tokens, `data-prr` hooks, Raycast default, theme picker, user themes folder | L | Done ([PR #4](https://github.com/ianwijma/pr-reviewer/pull/4)) |
| M2 | GitHub PR read | Review screen: diff, file tree, native viewed, threads, checks, hide noise, interdiff | M | Done ([PR #6](https://github.com/ianwijma/pr-reviewer/pull/6)) |
| M3 | GitHub write | Comments, replies, resolve, suggestions, draft batch, submit review, single-PR merge, close, disclosure note, audit log. Diff: expand context and full-file view (decision 88), hunk separator row and the blank space above the first diff line (decision 89) | M | Done (2026-12-09, [PR #9](https://github.com/ianwijma/pr-reviewer/pull/9)) |
| M4 | Bitbucket parity | BB auth, fan-out sync with budget, review screen, all BB actions, local viewed / tags / draft batch, tasks | L | Done (2026-12-09, [PR #11](https://github.com/ianwijma/pr-reviewer/pull/11)) |
| M5 | AI engines | Claude + Codex engines, API-only context, user-started AI review (selected or all in list), engine selector, findings in diff, accept/dismiss, chat, jobs panel | L | Done (2026-12-10, [PR #13](https://github.com/ianwijma/pr-reviewer/pull/13)) |
| M6 | Speed features | Risk score and risk-ranked inbox order (replaces newest-first, decision 54), next-reviewable queue, guided order (done/snooze already in M1, decision 71), verify pass, review-summary draft | M | Done (2026-12-10, [PR #15](https://github.com/ianwijma/pr-reviewer/pull/15)) |
| M6b | Watched people | Named groups of people per forge account, with an on/off switch. PRs raised by people in an enabled group show in the inbox "People" section, also when I am not a reviewer. Details below (decisions 152-165) | M | Done (2026-12-11, [PR #18](https://github.com/ianwijma/pr-reviewer/pull/18)) |
| M7 | Bulk | Multi-select bulk actions (no bulk merge), confirm screen, clusters, equivalence check, per-group sampling, cluster screen | L | Done (2026-12-12, [PR #20](https://github.com/ianwijma/pr-reviewer/pull/20)) |
| M8 | Checkout mode | Worktree + sparse checkout, AI reads surrounding code, clean degrade, cleanup | M | Done (2026-12-12, [PR #23](https://github.com/ianwijma/pr-reviewer/pull/23)) |
| M9 | Metrics | Event recording (from M2 on), metrics screen, AI precision, reverts | M | Done (2026-12-13, [PR #25](https://github.com/ianwijma/pr-reviewer/pull/25)) |
| M10 | Hardening | Security review, large-repo and large-diff tests, error states, packaging (release assets per target, install script, self-update; no `cargo install` and no crates.io publishing, decisions 47 and 64; Linux and macOS, SHA256SUMS, no code signing, update check on by default, decisions 196-201), docs, open-source release files (license, contributing, security). Theming: all 11 themes checked on every shipped screen, theme checks in CI, theming guide current, `prr theme check` shipped in the binary with contrast, states and hook coverage (decisions 51, 57); the layout compare stays a repo tool. No trademark review of the look-alike themes (decisions 53, 205); only a check that themes ship no vendor logos, fonts or images. Spec: [specs/m10-hardening.md](specs/m10-hardening.md) | M | Done (2026-12-13, [PR #27](https://github.com/ianwijma/pr-reviewer/pull/27)) |

**M6b Watched people (decisions 152-165)**
Own small step right after M6 (decision 152). Status: done (2026-12-11, [PR #18](https://github.com/ianwijma/pr-reviewer/pull/18)). Next milestone: M7 Bulk.
- **Built (decisions 166-168):** storage is two tables in V7; Bitbucket polls each person in every workspace of the account's watched repos.
- **Live check (task 1):** ran without a token on a public workspace (168). The call works; behaviour with a real token (repos I cannot see, scopes) is not verified.
- **Follow-ups:** no call cap on GitHub people searches. `e2e:shots` fails in a full run (`ai.spec.ts:264`); this failure was there before M6b.
- **Groups:** people are kept in named groups; a group can be switched on and off. When on, all open PRs of its people show in the inbox (decision 153).
- **Scope:** a group belongs to one forge account, not shared across forges (154). It applies to all repos the account can reach; no per-repo setting on the group, the inbox gets a repo filter instead (155).
- **Storage:** own tables, a `watched_author` table plus a group table, new migration (V7; M6 took V6). Not the settings table. Exact columns are confirmed with the M6b spec (156).
- **Adding people:** Bitbucket by workspace member search (`GET /workspaces/{ws}/members`, cached), pasted ID, or "Watch author" on a PR (157). GitHub by typed login (checked with GraphQL `user(login:)`) or "Watch author" on a PR (158).
- **Inbox:** own "People" section; each row has a chip that says why it is there (159). A PR that is review-requested and from a watched person is one row with both chips, listed in both sections (160; `merge_row` already merges by PR key). Drafts of watched people are included, the inbox gets a drafts filter (163).
- **Bitbucket sync:** PRs in watched repos match for free. Cross-repo uses `GET /workspaces/{ws}/pullrequests/{author_account_id}?state=OPEN`. Each person is polled every 10 minutes, at most 25% of the spare rate budget (161). Task 1 is a live check of this call (below).
- **GitHub sync:** one aliased `search(type: ISSUE, query: "is:pr is:open archived:false author:LOGIN")` per person, added to the existing GraphQL inbox request. Archived repos are skipped (164).
- **Out of scope:** Bitbucket review requests in repos that are not watched; follow-up (165).

| # | Task | Size |
| --- | --- | --- |
| 1 | Live check with a real Bitbucket token: per-author call for another user, and whether PRs in repos I cannot see are left out. Exception to decision 107 (162). If it fails, fall back to a per-repo author filter (`q=author.account_id IN (...)`, one call per repo) | S |
| 2 | Migration, core model (groups, people), `Section::WatchedAuthor` (People), generated TS types | S |
| 3 | Server API: groups and people (list, add, remove, enable); Bitbucket members proxy with cache; GitHub login check | M |
| 4 | Bitbucket sync: free match in the repo fan-out, per-person round-robin with the budget share (161) | M |
| 5 | GitHub sync: aliased author searches in the inbox query | S |
| 6 | Settings screen for groups and people; "Watch author" on the inbox row and the PR screen | M |
| 7 | Inbox: People section, reason chip, repo filter, drafts filter, keys for the new section | S |
| 8 | Tests (mock Bitbucket/GitHub, budget, dedupe), docs: plan, decisions, M6b spec | S |

**M7 Bulk (decisions 169-186)**
Status: done (2026-12-12, [PR #20](https://github.com/ianwijma/pr-reviewer/pull/20)). Next milestone: M8 Checkout mode.
- **Built, differs from the plan text above:** the suggested sample is 10 % of the group, minimum 2 (173). A PR can be in many clusters (174, 184). Every inbox row is clustered, minimum size 2 (175). The AI pattern summary is built, one run per cluster on the representative (176, 186). Lockfiles do not hold bulk approve, but a PR touching one is still forced into the sample (171, 185). Bulk runs are stored in `bulk_run`, `bulk_item` and `bulk_step` (170, 181).
- **Follow-ups:** author-batch rule configurable (178); run id in the confirm dialog; bulk snooze "until it updates"; repo field in the cluster filter.

**M8 Checkout mode (decision 187)**
Status: done (2026-12-12, [PR #23](https://github.com/ianwijma/pr-reviewer/pull/23)). Next milestone: M9 Metrics.
- **Built, differs from the plan text above:** a worktree that is in use is never replaced; a run that needs another head goes API-only instead. Worktree folder names carry a hash so two repos cannot collide; old-style folders are swept, never reused. PR symlinks are checked out as plain files; fetch runs with auto gc and maintenance off in the user's clone. Cleanup runs on PR merge/close, hourly, and after each sync cycle. The Start AI dialog shows "Checkout for N of M" for a mixed selection (187).

**M9 Metrics (decisions 188-195)**
Status: done (2026-12-13, [PR #25](https://github.com/ianwijma/pr-reviewer/pull/25)). Next milestone: M10 Hardening.
- **Built, differs from the plan text above:** time in review is focused time only (188); time to first action starts at first seen in the inbox, else first open (189). No Export button (195). The AI run prune (128) slims closed PRs' AI rows after 30 days and keeps the rows, so precision and counts survive. Line comments count as comments; Bitbucket merge time comes from the `MERGED` update in the PR's activity feed, with `updated_on` as fallback. The reverts panel lists 5 PRs still inside the 14-day window, then "+N more".
- **Known gap:** theme contrast and clipping checks ran on the mockup, not on the app's Metrics screen (candidate for M10).
- **Follow-ups:** Export (CSV / JSON, decision 62); bulk audit sample miss rate.

**M10 Hardening (decisions 196-210)**
Status: done (2026-12-13, [PR #27](https://github.com/ianwijma/pr-reviewer/pull/27)). All planned milestones are done; native Windows is a later milestone (decision 206).
- **Built, differs from the plan text above:** update check on by default at start, full releases only, off switch in Settings > Data ("Check for updates"); notice with Install / Skip this version / Later, then Restart now / Later (196). The restart keeps the tab: the new binary takes the same port, the session token goes over stdin. Own update code modelled on vpr, not the `self_update` crate; SHA256SUMS only, no signatures, no code signing (197, 198). DB backup `prr-backup-<old version>.db` (0600, last 3) before each binary replace. Release pipeline copied from vpr: manual dispatch with `version_bump`, `release_type`, `dry_run` (199). `install.sh` like vpr (200). Linux musl + macOS, 4 targets (201). The full theme matrix (about 18 min) runs only on PRs touching UI/theme files (`web/**`, `docs/designs/themes/**`) and nightly (202). `prr theme check` treats unknown hooks as warnings. Plan 4.9 Markdown: `skipHtml` without `rehype-raw` instead of `rehype-sanitize`. Inbox author chips (Bot, External contributor, AI-assisted) are icons with a hover tooltip (207, 208).
- **Known gaps:** no real release and no real self-update run yet (no tag made); musl build not run; macOS keychain prompts after an unsigned update not checked (risk 37); Bitbucket avatar host taken from Atlassian's swagger, not seen live (avatars served from gravatar stay blocked); Bitbucket bots are not detected (no bot chip there); the AI chip detects known AI agent bot accounts only (detection from PR text deferred, needs a schema change).
- **Follow-ups:** file tree on the review screen is not virtualized (3,000 rows in the DOM, ready in 1.4 s); `LaterPage.tsx` dead code; "agent builds a theme from the guide" test run not done; matrix does not yet cover forced hover/focus, the Tasks tab, bulk-confirm/run and `/connect` without an account.

**When a milestone is done**
A milestone counts as done only when all three are true:
1. Its PR is merged.
2. This file marks the milestone as done, with the PR link (Status column).
3. The build plan board ([claude.ai/artifact/3M7SsCLmnaMRDLgCrS5Qv4](https://claude.ai/artifact/3M7SsCLmnaMRDLgCrS5Qv4)) is updated: the finished milestone is marked done and the next one is marked Next.

The thread that builds a milestone does 2 and 3 itself, right after the merge, before it stops.

**Still to verify (from M0, [spikes/README.md](spikes/README.md))**
| What | When |
| --- | --- |
| Codex `codex exec` live run (`--json`, `--output-schema`, `resume`, permission profile) and the config-override test (`sandbox_mode` in user config, `--ignore-user-config`) | Open; does not block M5 (decision 132). Whoever uses Codex runs it |
| Bitbucket real-token checks: scopes, authenticated 429 shape, file-level comments, drafts, diffstat `pagelen` (scopes and test data in [spikes/bitbucket-api](spikes/bitbucket-api.md#re-check-with-a-real-token)) | After all milestones (decision 107) |
| macOS: keyring, keychain prompts after an update of an unsigned binary (decision 198), a real self-update run | First real releases after M10 (no tags in the M10 build) |
| Fine-grained GitHub PAT checks; SSO and PAT-approval org behaviour | M1 |
| Claude usage-limit error shape; symlinks, MCP servers and hooks in the context dir | M5 |
| Build times | M1 |
| `@pierre/diffs` on real diffs (decision 84) | M2 |

Total: about 6-7 months for one developer; parallel work (UI vs adapters vs engines) after M1 can cut it. The Rust switch adds about 2 weeks (M0 and M1 grew one step each).
Metric events are recorded from M2, so the metrics screen in M9 has data.
UI for a later milestone is built early when it is cheap: a button without function, or an empty box where a larger piece will appear; it is filled in its own milestone (decision 85). M1 spec: [specs/m1-spec.md](specs/m1-spec.md).
The screens that had no mockup are now designed and approved (decisions 44, 60), in the default theme (Raycast) only, light and dark (decision 50). Delivery is one branch and PR per milestone, checked by a reviewer agent (decision 46).

---

## 7. Risks

| # | Risk | Impact | Handling |
| --- | --- | --- | --- |
| 1 | Bitbucket API token Basic-auth format and exact scopes (answered from docs; one real-token run left, M4). Token expiry cannot be read from the API | Can't connect BB; token stops working without notice | Email + API token, Bearer also documented, 5 scopes match 4.4; fallback OAuth consumer. No expiry warning: prr reports when the token stops working (decision 66). M0: answered, see [spikes/bitbucket-api](spikes/bitbucket-api.md). M4: built on fixtures (Basic email + API token, 5 scopes); live token run after all milestones (decision 107). |
| 2 | Bitbucket has no "review requested of me" feed (answered) | BB inbox slow or incomplete | `q=reviewers.account_id` works (anon run), so fan out per watched repo with that filter; no client-side filter needed. Cap repos polled per cycle. M0: answered, see [spikes/bitbucket-api](spikes/bitbucket-api.md). M4: built and tested on fixtures; the per-repo fan-out and the repo cap per cycle are in the sync loop. |
| 3 | Bitbucket 1,000 req/h limit with many repos | Stale inbox | Priority scheduler, lazy detail, `fields=`, adaptive polling, visible budget. M4: built (own token bucket, repo cap, budget chip per forge, decision 100); real-rate behaviour is checked in the live run (decision 94). |
| 4 | Bitbucket `pending` comments and batch submit not public | No native draft review | Local drafts, sequenced posting with resume on failure (decision 5). M4: built (sequenced submit, Retry without duplicates, e2e with a forced failure). |
| 5 | Bitbucket file-level comments, outdated flag, reopen, update branch | Feature gaps | Answered: reopen false, update branch false, no `outdated` from the API (compute locally or hide). Left: path-only inline comment and outdated signal (need a token, before M4). Hide via `caps`. M0: answered, see [spikes/bitbucket-api](spikes/bitbucket-api.md). M4: built (reopen and update branch hidden, local outdated, file-comment fallback); path-only inline comment still to verify with a token (decision 94). |
| 6 | Bitbucket suggestions not in Cloud API | No one-click apply | Post as fenced code block labelled "Suggested change". M4: built (`caps.suggestions` false on Bitbucket, no apply action). |
| 7 | GitHub org policies (PAT approval, SSO) block private repos | Can't read repos | `prr doctor` detects and explains what the org owner must do |
| 8 | GitHub search limits and GraphQL point cost | Throttling | Measured: inbox 5 pts, detail 1 pt, 1,000-result cap, GraphQL search separate from the REST search bucket. Cache; budget-aware polling. M0: answered, see [spikes/github-api](spikes/github-api.md). |
| 9 | Fine-grained PAT endpoint gaps (docs only; not tested with a real token) | Some actions fail | Merge needs Contents W, offered as an optional extra (decision 67). Six items to test with a real fine-grained PAT (M1; Ian provides the token, decision 83); classic PAT fallback. M0: see [spikes/github-api](spikes/github-api.md). |
| 10 | Claude Code / Codex CLI flags change between versions | Engine breaks | Version detect, adapter per CLI, contract tests in CI against fake Claude and Codex CLIs (decision 49), real CLIs run by hand before each milestone closes, clear error |
| 11 | Read-only enforcement in CLIs not as strict as hoped (confirmed real: both CLIs read outside the dir with the first-planned flags) | AI could read files outside the context dir | Claude: settings file and flags in 4.7, verified by running (relative, absolute and `~` paths blocked). Codex: permission profile plus `--ignore-user-config`, seen only through `codex sandbox`, not verified with `codex exec`; M5 enables Codex anyway and accepts this risk for Codex until someone runs the re-test (decision 132). Claude: symlinks, hooks and `CLAUDE.md` checked (spike A7.2-A7.4); MCP kept out with `--strict-mcp-config` (decision 130). Context dir with no secrets; clean env; worktree hooks off. M0: answered, see [spikes/ai-cli](spikes/ai-cli.md). |
| 12 | Subscription usage limits; terms for scripted CLI use on a personal subscription are unclear for both vendors (both steer automation to API keys) | Runs fail; a vendor may object to bulk use | Decision 65: go ahead. AI runs only when the user starts them, on their own CLI and login; prr runs the unmodified CLI and never touches tokens. The risk is accepted and recorded here and in the README. Respect limits, pause queue, conservative defaults. M0: see [spikes/ai-cli](spikes/ai-cli.md#a5-terms). |
| 13 | Prompt injection in PR content | Misleading findings | Untrusted fencing, read-only tools, no action from output, human posts |
| 14 | AI false positives | Reviewers ignore AI | Verify pass, severity ranking, dismiss reasons, precision metric; alarm if dismissal > 70% |
| 15 | Anchoring: reviewers only look where AI points | Missed severe bugs | Findings rail collapsible; files-viewed metric; AI never says "safe"; seeded-bug test later |
| 16 | Bulk approve hides a bad PR | Quality loss | Equivalence check, per-group user-set sampling, sensitive paths always held, CI green required, no override, no bulk merge, audit log |
| 17 | `@pierre/diffs` is young (React bindings, annotations and virtualization verified in a browser) | Rework of diff view | Wrap behind our own `DiffView` component; fallback `@git-diff-view/react`; Shiki trimmed with Vite aliases (relies on library internals). Left: real-world diffs (M2, decision 84). M0: answered, see [spikes/diff-viewer](spikes/diff-viewer.md). |
| 18 | Massive repos make checkout slow | Mode unusable | Sparse worktree, size threshold, API-only default, clean degrade |
| 19 | Huge diffs truncated by forge | Incomplete review | GitHub: `.diff` fails above 300 files, files list stops at 3,000, per-file patch gone at 3,000 lines or 100-150 KB. Bitbucket: HTTP 555 on timeout, no size number. Per-file fetch, truncation notice, link to forge (4.5). M0: answered, see [spikes/github-api](spikes/github-api.md), [spikes/bitbucket-api](spikes/bitbucket-api.md). |
| 20 | Disclosure footers add noise on Bitbucket (one per comment, plus one per approve or request changes) | Annoys colleagues | Short one-line note; batch fewer comments via summary |
| 21 | Linux without a keyring (`keyring` 4.x gives `NoDefaultStore`, no silent mock) | Token storage weaker | `0600` file fallback with warning. A Bitbucket token that expired is reported when it fails (decision 66) |
| 22 | Research items from 2026 arXiv and vendor claims **unverified** | Wrong feature bets | Measure our own metrics; features are low-risk even if gains are smaller |
| 23 | Local server attacked by a web page | Token misuse | Host/Origin checks, session cookie, localhost bind |
| 24 | A dependency license conflicts with AGPL-3.0 | Cannot ship | UI picks are MIT or Apache-2.0 (compatible); Rust crate licenses checked in M0: 265 crates, all compatible. CI gate `cargo deny` + `pnpm licenses`. Use `jiff`, not `chrono`. M0: answered, see [spikes/licenses](spikes/licenses.md). |
| 25 | Forge logos are trademarks, not AGPL | Brand misuse | Use official logo files unmodified, follow brand guidelines, keep them out of the AGPL grant |
| 26 | Two toolchains (Rust and Node/pnpm for the UI) in one build | Slow or fragile setup and CI | Cargo workspace builds `web/` first and embeds it (proven in M0). Left: a release built without the web build ships no UI, so the release workflow smoke-tests `/`. One CI job per toolchain; documented in contributing; M0: answered, see [spikes/packaging](spikes/packaging.md). |
| 27 | Eleven themes drift when the structure or a hook changes | Broken or half-updated themes | Hooks are stable; a system change updates all built-in themes in the same change and adds a migration note; theme checks in CI |
| 28 | A user or AI-made theme breaks layout or contrast | Unreadable UI | Hard rules (contrast, no layout change) checked by the theme tools; a broken user theme can be switched off in the picker |
| 29 | Theme work is large (11 themes, light and dark, every screen) | Schedule slip | Shared tokens and base skin do most of the work; Raycast first; findings feed the guide so later themes go faster |
| 30 | TypeScript types generated from Rust drift or the generator is limited (`ts-rs` 12 chosen; drift check works) | UI and server disagree | Generate in the build; CI fails if generated files are out of date. Forge ids are opaque strings on the wire. M0: answered, see [spikes/rust-stack](spikes/rust-stack.md). |
| 31 | Rust forge client libraries are younger than the TypeScript ones (GitHub, Bitbucket) | More hand-written client code | Decided: hand-written thin `reqwest` clients behind the adapter trait for both forges (`progenitor` fails on the Bitbucket spec); recorded fixtures; M0: answered, see [spikes/github-api](spikes/github-api.md), [spikes/bitbucket-api](spikes/bitbucket-api.md). |
| 32 | Rust build times and cross-target release builds (Linux, macOS) | Slow CI and slow dev loop | Thin LTO only for releases, cached CI builds, build per target in the release workflow |
| 33 | Crate to replace the old TypeScript pieces is missing or unmaintained (keychain, migrations, mock server) | Rework | Picked in M0: `rusqlite_migration`, `keyring` 4.x, `httpmock` (all maintained); each sits behind a small own interface; M0: answered, see [spikes/rust-stack](spikes/rust-stack.md). |
| 34 | Test access: agents need real logins and a test repo | Tests blocked | Agents use the GitHub, Claude Code and Codex logins already on Ian's machine and a throwaway test repo under his GitHub account; he gives a Bitbucket token when M0 needs it (decision 45) |
| 35 | Without real CLIs in CI, fake CLIs drift from the real ones | Engine breaks unseen | Real-CLI runs by hand before each milestone closes; contract tests pinned to recorded output (decision 49) |
| 36 | Self-update crate (`self_update` 1.3.4 picked) | A real update on a real release is not yet run | Run it on the first real release (M10); `axoupdater` rejected (needs cargo-dist). M0: answered, see [spikes/rust-stack](spikes/rust-stack.md). |
| 37 | An unsigned macOS binary may trigger keychain access prompts after every update | Annoying prompts, user distrust | No code signing in M10 (decision 198); the first real update run records whether prompts appear |
| 38 | `cargo install` may not work (UI outside the crate folder, several crates to publish) | No crates.io install | **Closed** by decision 64: `cargo install` is dropped; install script, downloads and self-update only. M0: answered, see [spikes/packaging](spikes/packaging.md). |

---

## 8. Parity table

| Feature | GitHub | Bitbucket Cloud | How we fill the gap |
| --- | --- | --- | --- |
| Cross-repo inbox / "review requested" | Yes (search) | Partial | Fan out per watched repo; local filter |
| Rich filters | Yes | Partial (`q=`) | Filter locally on cached summaries |
| Read diff / files | Yes | Yes | - |
| Line and multi-line comment | Yes | Yes | - |
| File-level comment | Yes | Not yet verified (needs a token) | If missing: comment on first line with "(file)" prefix |
| Outdated comments | Yes | Partial | Compare comment commit to head; mark outdated ourselves |
| Replies / threads | Yes | Yes | - |
| Resolve / unresolve | Yes | Yes | - |
| Suggested change | Yes | No | Fenced code block "Suggested change"; no one-click apply |
| Draft / pending review | Yes | No public API | Local draft batch, posted in sequence on submit |
| Approve / request changes / withdraw | Yes | Yes | Bitbucket approve and text-less request changes also post a short disclosure comment |
| Review summary text | Yes (review body) | No | Post as a PR comment before the verdict |
| Reviewers add / remove | Yes | Yes | - |
| Merge strategies | Yes | Yes | Show only allowed ones |
| Merge queue (no auto-merge, decision 59) | Yes | Partial | GitHub only in v1; hide on BB |
| Decline / close | Yes | Yes | - |
| Reopen | Yes | No | Hidden on BB; link to forge |
| Draft PR toggle | Yes | Yes | - |
| Edit title / description | Yes | Yes | - |
| Checks / statuses | Yes | Partial | Show BB commit statuses + mergeability checks |
| Viewed files | Yes | No | Local `file_viewed`, reset per file blob change |
| Labels | Yes | No | Local tags on both forges |
| Reactions | Yes | No | Later on GitHub; none on BB |
| Tasks | No | Yes | Show BB tasks; no GitHub equivalent |
| Update branch | Yes | No (no endpoint) | GitHub later; BB hidden |
| Interdiff since my review | Partial | No | Local `last_reviewed_head_sha` (written on review submit in M3, decision 87) + compare API on both |
| Webhooks | Needs public URL | Needs repo admin | Polling on both |
| Bulk actions | No | No | Our bulk layer, paced writes. No bulk merge |
| AI review | Not ours | Not ours | Our engine layer, both forges same |

---

## 9. Open questions

All open questions are decided. See decisions 1 to 85 in `docs/decisions.md`. The design gate before M1 is met (decision 44).

Nothing is open now. The name `prr` stays the working name.
