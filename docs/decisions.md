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
| 26 | Command palette and keyboard shortcut overview are two separate overlays. | `docs/designs/`, `docs/plan.md` (pending) |
| 27 | Starting an AI review always asks for a confirm, also for one PR. | `docs/designs/`, `docs/plan.md` (pending) |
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
| 35 | Multiple user themes: a themes folder where each dropped-in file becomes a theme named after the file (for example `twitch.css` gives a theme called Twitch). | `docs/designs/`, `docs/plan.md` (pending) |
| 30 | Styling is not locked on Liquid Glass. Ian wants to compare 8 styles on the inbox only (light and dark): Gmail, Liquid Glass without rounded corners and with proper dark colours, Raycast, Arc, Cursor, ChatGPT, Discord, plus one picked by the lead (Linear). His complaint about the current glass version: the dark mode colours. | `docs/designs/` |
| 31 | The UI must be easy to style. Every element gets a clear, stable, easy to target hook that says where it is. Users can add their own custom style. A Markdown guide lets an AI agent create a style on request ("make it look like <site or app>"). | `docs/designs/`, `docs/plan.md` (pending) |
| 29 | Design styling target, refining decision 28: the newest Apple look with glossy glass (Liquid Glass, macOS 26 / iOS 26 era), not the older flat Mac look. The glass and gloss effect matters; real see-through is not required. Ian rejected round 3b as "old Mac". | `docs/designs/` |
| 28 | Design: layout, spacing, density and buttons of the round 2 mockups are approved. The visual styling is not: it looks dated. Restyle with Apple's design as the example, without taking over Apple's large spacing. | `docs/designs/` |
