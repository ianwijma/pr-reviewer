# 03 - Open-source and self-hostable building blocks

Date: 2026-12-07. Stars, license, last push, release: from GitHub API (`gh api`) and npm registry today, unless marked.
Legend: [V] verified today, [U] unverified / from memory or a single secondary source.

## 1. Table

### AI reviewers

| Tool | What | License | Health [V] | GitHub | Bitbucket Cloud | BYO model | Reuse for us |
|---|---|---|---|---|---|---|---|
| PR-Agent (The-PR-Agent/pr-agent, ex Qodo, donated to community) | Slash-command PR review/describe/improve bot. CLI, Action, Docker, webhook | MIT | 16.9k stars, pushed 2026-12-05, v0.51.0 (2026-11-30) | Yes | Yes (matrix: Cloud and Server near-identical; Bitbucket Pipelines supported on Cloud only) | Yes: Claude direct, anything via LiteLLM (Bedrock, Vertex, OpenRouter, Ollama) | HIGH as the per-PR review engine. CLI `pr-agent --pr_url <URL> review` works on both forges. Posts comments itself. |
| Kodus (kodustech/kodus-ai) | Self-hosted AI review platform, rules, Docker | AGPLv3 + `license_ee.md` (exact split unclear) [V partial] | 1.7k stars, pushed 2026-12-07 | Yes | README says "Bitbucket", Cloud vs DC not stated [U] | Yes, BYOK, OpenAI-compatible | MEDIUM. Heavy (2 CPU, 8 GB, 60 GB), AGPL, telemetry. Look at, do not fork. |
| bugbot (ccyrene/bugbot) | Rust webhook reviewer, runs `codex exec` or Claude CLI, secret scan before LLM | MIT | 1 star, 48 commits, pushed 2026-09-02 | Yes | Yes (webhook + app password) | Via CLI agents | LOW as dependency (tiny, single maintainer). GOOD reference design for "agent CLI per PR, webhook, both forges". |
| Bito (gitbito/bitoai) | Vendor agent repo | Non-standard (NOASSERTION) | 298 stars, last push 2025-08-22 (stale) | Yes | Yes | Vendor service [U] | NO. Commercial wrapper. |
| CodeRabbit, Qodo 2.0 (hosted) | SaaS | Closed | n/a | Yes | CodeRabbit: Cloud yes [U, secondary source] | No | Out of scope (not OSS). Benchmark only. |

### Agent CLIs / per-PR driving

| Tool | What | License | Health [V] | GitHub | Bitbucket Cloud | Reuse |
|---|---|---|---|---|---|---|
| Claude Code (`claude -p`, SDK) | Headless agent, JSON output, subagents, skills, `/code-review` | Proprietary CLI | n/a | Yes | No official integration. Self-build: Pipelines PR trigger + `claude -p` + Bitbucket PR comments API (third-party guide [U]). Atlassian blog says Pipelines "supports Claude Code" (fix-flaky-test example, not review) [V search snippet] | HIGH as the deep-review brain, driven by our own orchestrator on a local checkout. Works with API key. |
| Anthropic managed Code Review | Multi-agent + verify step, inline comments, check run | Service | docs [V] | GitHub only (incl. GHES). Team/Enterprise plan. No ZDR | No | Benchmark and optional GitHub-side complement. Not Bitbucket, no model choice. |
| anthropics/claude-code-action | GitHub Action for Claude | MIT | 10.2k stars, pushed 2026-12-05, latest tag `v1` (2025-08-26 release) | Yes | No | MEDIUM: GitHub-only CI path. Same prompts reusable. |
| anthropics/claude-code-security-review | Security-review Action | MIT | 7.3k stars, last push 2026-02-11 (slow) | Yes | No | Prompt reference only. |
| GitLab CI doc for Claude | Official | n/a | [V] | n/a | n/a | Shows pattern, Bitbucket is DIY. |
| OpenAI Codex CLI | Agent CLI, `codex exec` | Apache-2.0 | 137k stars, pushed 2026-12-07 | Yes (openai/codex-action, Apache-2.0, 1.3k stars) | No official | MEDIUM: alternate engine, headless via `codex exec`. |
| OpenCode (anomalyco/opencode) | Provider-agnostic agent CLI/server, has `.opencode`, SDKs dir | MIT | 231k stars, pushed 2026-12-07 | Has GitHub agent [U] | No official [U] | MEDIUM-HIGH if we want model-agnostic agent runner with server/SDK. |
| Kilo Code, Cline, Continue, Aider | Coding agents | MIT / Apache-2.0 | active (Aider last push 2026-05-22) | partial | no | LOW: editor/coding focus, not PR review. |

### PR dashboards, TUIs, editors

| Tool | What | License | Health [V] | GitHub | Bitbucket Cloud | Reuse |
|---|---|---|---|---|---|---|
| gh-dash (dlvhdr) | TUI PR/issue inbox, YAML sections, custom actions, Go/Bubble Tea | MIT | 12.8k stars, v4.27.0 (2026-11-30) | Yes (via `gh`) | No | Pattern to copy (sections + keybinds). Cannot cover Bitbucket. No bulk actions listed. |
| Octo.nvim | Review GitHub PRs in Neovim | MIT | 3.4k, pushed 2026-11-25 | Yes | No | Low (Neovim only). |
| diffview.nvim | Diff UI for nvim | NOASSERTION | last push 2024-08-02 (stale) | n/a | n/a | No. |
| lazygit / gitui / tig | Local git TUIs | MIT / MIT / GPL-2.0 | lazygit 84k, active | local only | local only | No PR layer. |
| diffnav (dlvhdr) | Delta-based diff pager with file tree | MIT | 1.7k, pushed 2026-12-04 | n/a | n/a | Nice reference UX. |
| GitButler | Branch/stack GUI, has forge integration | NOASSERTION (Fair Source-like) [U] | 22k, pushed 2026-12-07 | Yes | Not verified [U] | Do not build on (license). |
| GitLens | VS Code, PR + "launchpad" inbox | NOASSERTION (source-available) | 10k, active | Yes | Bitbucket Cloud integration exists [U] | Use as-is by humans, not fork. |
| VS Code GitHub Pull Requests (microsoft/vscode-pull-request-github) | Full PR review in VS Code | MIT | 2.6k, pushed 2026-12-06 | Yes | No | Good user-side tool for GitHub. Reuse parts of its comment-thread model. |
| Atlassian atlascode | VS Code Jira + Bitbucket (Cloud) | Apache-2.0 | 135 stars, 4.3k commits, pushed 2026-12-05 | n/a | PR browse/view/approve/decline/merge [V]; diff + inline comments not confirmed [U] | Reference for Bitbucket API usage and UX. |
| Reviewable | Per-file-revision review UI | Closed (repo is support only) | n/a | Yes | No | Idea source only. No OSS Reviewable-like found. |
| Multi-forge PR inbox (OSS) | none found | | | | | Search of GitHub for "bitbucket pull request" shows only stale/minor repos. Gap = our opportunity. |

### Diff and code-view libraries

| Library | What | License | Health [V] | Fit |
|---|---|---|---|---|
| @pierre/diffs (pierrecomputer/pierre, v1.7.2, 2026-11-26) | Shiki-based diff and file viewer: split/unified, line annotations (for comments, CI results), virtualization, `FileDiff`/`File` components. React support and worker pool not confirmed [U] | Apache-2.0 | 6.7k stars, pushed 2026-12-07 | BEST candidate: annotation API fits AI findings inline. Also has `trees` (file tree) package. Young, API may move. |
| @git-diff-view/react (v0.1.8) | GitHub-style React diff, split/unified, widgets, Shiki option | MIT | 744 stars, pushed 2026-12-02 | Good fallback. Pre-1.0. |
| react-diff-view (otakustay) v3.3.3 | Mature React diff, widgets, tokenize | MIT | 1k, pushed 2026-03-30 | Solid, less active. |
| react-diff-viewer-continued v4.4.0 (Aeolun) | Text-diff oriented | MIT | modified 2026-07 | Weaker for unified-patch + comments. |
| diff2html v3.8.1 | Patch to HTML | MIT | modified 2026-12-06 | Cheap read-only rendering. |
| @codemirror/merge v6.13.0 | CM6 merge view | MIT | repo moved to code.haverbeke.berlin; GitHub mirror archived | OK if editable merge needed. |
| Monaco diff editor | VS Code's diff | MIT | 47k, active | Heavy, good for full-file context. |
| Shiki v4.6.1 | TextMate highlighter | MIT | 14k, pushed 2026-12-07 | Standard choice, already used by pierre/diffs. |
| difftastic | Structural diff CLI (tree-sitter) | MIT | 26k, pushed 2026-12-03 | Use for "semantic changes" view via JSON output (experimental, [U]). Not embeddable as library. |
| delta, diff-so-fancy | Terminal diff pagers | MIT | active | Terminal only. |
| GumTree | AST diff (Java) | LGPL-3.0 | 1.3k, active | Research-grade. Skip. |
| tree-sitter | Parser | MIT | 27.8k, active | Basis for own move/rename detection and chunking. |
| mergiraf | Syntax-aware merge driver | GPL-3 [U], hosted on Codeberg [U] | not verified | Only for conflict help. Skip. |

### Findings-to-comments

| Tool | What | License | Health [V] | GitHub | Bitbucket Cloud |
|---|---|---|---|---|---|
| reviewdog | Reads tool output (rdjson/diagnostic format) and posts as PR review comments | MIT | 9.8k, pushed 2026-12-07, v0.21.3 (2026-11-07) | Yes | Yes via Bitbucket Code Insights reporter [U, from memory; README grep today did not confirm] and Pipelines |
| Own thin adapter | `postFinding(forge, pr, file, line, body)` | n/a | | GitHub review API | Bitbucket 2.0 `pullrequests/{id}/comments` with `inline` | ~200 lines per forge. Probably simpler than adopting reviewdog if the findings come from our own pipeline. |

## 2. Key findings

1. No OSS multi-forge PR inbox or bulk-review UI exists. gh-dash is GitHub-only, no bulk actions. This part is ours to write.
2. PR-Agent is the only mature MIT reviewer with Bitbucket Cloud and BYO Claude. Active, community-owned now (donated by Qodo). Caveat: its "ask on code lines" and tagging are not supported on Bitbucket.
3. Anthropic managed Code Review and the official Action are GitHub-only. For Bitbucket, Claude Code must be driven by us (`claude -p` on a checkout, own comment posting). bugbot proves the pattern but is a 1-star project.
4. Best UI building block: `@pierre/diffs` (Apache-2.0, Shiki, annotations, virtualization). Fallback `@git-diff-view/react`.
5. Licenses to avoid forking: GitButler, GitLens, Kodus (AGPL/EE), diffview.nvim (unclear).

## 3. Verdict - recommended stack

| Layer | Pick | Notes |
|---|---|---|
| Forge access | Own thin adapter over GitHub (Octokit/GraphQL) + Bitbucket Cloud REST 2.0 | Common model: PR, files, hunks, threads, status |
| Triage / first pass | PR-Agent CLI (MIT), Claude via LiteLLM | Cheap describe + review on every PR, both forges |
| Deep review | Claude Code headless (`claude -p`, JSON) per PR on local checkout; optional OpenCode/Codex as alternative engine | Orchestrator writes findings to our own store, not straight to the PR |
| Quality gate | Own verify pass (second agent re-checks each finding), as Anthropic does | Reduces false positives |
| Rendering | `@pierre/diffs` + Shiki, tree-sitter for grouping | Findings as annotations |
| Optional semantic view | difftastic JSON output | Experimental |
| Write-back | Own adapter (or reviewdog if CI-only) | Post only approved findings |
| Dashboard | Web app (own), UX borrowed from gh-dash sections + diffnav tree | |

Still to write by us:
- Unified PR model + sync for GitHub and Bitbucket Cloud (private repos, auth, rate limits, webhooks/polling).
- Bulk inbox: triage queue, risk/size scoring, grouping similar PRs, batch approve/comment/request-changes.
- Orchestrator: checkout cache, job queue, per-PR agent runs, cost caps, prompt/rules per repo.
- Findings store, dedupe, verify step, human accept/reject flow, write-back.
- Review UI shell (keyboard-driven, per-file reviewed state) around the diff component.
- Security: no fork/untrusted code execution, secrets scrubbing before LLM (bugbot idea).

## 4. Unverified items to check before committing
- @pierre/diffs React bindings and worker pool; stability of API.
- reviewdog Bitbucket reporter coverage today.
- OpenCode and Codex GitHub integrations and any Bitbucket path.
- Kodus Bitbucket Cloud and license split.
- GitLens/GitButler Bitbucket support and licenses.
- difftastic JSON output stability; mergiraf license/host.
- Anthropic ZDR / account requirements for headless use on Bitbucket (single third-party source).

## 5. Sources
- https://github.com/The-PR-Agent/pr-agent
- https://docs.pr-agent.ai/overview/supported_platforms/
- https://github.com/kodustech/kodus-ai
- https://github.com/ccyrene/bugbot
- https://github.com/gitbito/bitoai
- https://code.claude.com/docs/en/code-review
- https://github.com/anthropics/claude-code-action
- https://github.com/anthropics/claude-code-security-review
- https://www.atlassian.com/blog/bitbucket/agentic-pipelines-now-supports-claude-code
- https://gitautoreview.com/blog/claude-code-bitbucket-pull-request-review
- https://github.com/openai/codex , https://github.com/openai/codex-action
- https://github.com/anomalyco/opencode
- https://github.com/dlvhdr/gh-dash , https://github.com/dlvhdr/diffnav
- https://github.com/pwntester/octo.nvim , https://github.com/sindrets/diffview.nvim
- https://github.com/microsoft/vscode-pull-request-github
- https://github.com/atlassian/atlascode
- https://github.com/gitkraken/vscode-gitlens , https://github.com/gitbutlerapp/gitbutler
- https://github.com/pierrecomputer/pierre , https://diffs.com
- https://github.com/MrWangJustToDo/git-diff-view , https://github.com/otakustay/react-diff-view
- https://github.com/shikijs/shiki , https://github.com/Wilfred/difftastic , https://github.com/tree-sitter/tree-sitter
- https://github.com/reviewdog/reviewdog
- https://www.npmjs.com/package/@pierre/diffs (versions via `npm view`)
