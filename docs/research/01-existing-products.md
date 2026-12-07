# 01 - Existing products for bulk PR review (GitHub + Bitbucket Cloud)

Date: 2026-12-07. Method: web search plus a few vendor-doc fetches. Many sources are vendor-authored comparison blogs (Qodo, Bito, Git AutoReview, Gitar, CodeAnt), which are biased. Items marked **[UNVERIFIED]** rest on those or on conflicting sources. Prices change often; confirm on vendor pages.

## 1. Verdict (short)

- No single product gives: a human review UI + AI + full PR actions + bulk triage across BOTH GitHub and Bitbucket Cloud.
- Closest on "AI + review UI + write actions on both forges": **Devin Review** (docs say GitHub and Bitbucket Cloud; Bitbucket write actions are incomplete) and **Git AutoReview** (VS Code, human-approves-AI-comments, both forges, small vendor).
- Closest on "AI bot that comments on both forges, private repos, enterprise data handling": **CodeRabbit** and **Qodo Merge / PR-Agent** (open source, self-hostable, Bitbucket Cloud via Pipelines).
- Closest on "inbox across both forges": **GitKraken Launchpad** (commercial, broad), plus small tools (Pullwalla, PR Radar, prlens, Unblockd). All are thin on review actions and bulk AI.
- GitHub-only (ruled out for the core requirement): Graphite, Reviewable, cubic, Ellipsis, Copilot code review, Claude Code Review, Mergify, Trunk, Aviator (last three: docs/pages indicate GitHub only, not fully verified).
- Best realistic combo today: **CodeRabbit or Qodo Merge (AI first pass on both forges) + a multi-forge inbox (GitKraken Launchpad or similar) + Devin Review or native UIs for the human step.** The human bulk-review layer is the gap.

## 2. Comparison table

Legend: Y = supported, N = not supported, ? = unverified/conflicting.

| Product | Type | GitHub | Bitbucket Cloud | Private repos / data | Bulk / multi-repo | Pricing (as found) | Main weakness |
|---|---|---|---|---|---|---|---|
| CodeRabbit | AI bot (comments, summaries) | Y | Y (marketplace app; announced as beta 2025; one rival claims webhook-based) | SOC 2 Type II, zero retention with LLM vendors; self-hosted only for Enterprise 500+ seats | Org-wide config, cross-repo context; no human triage UI | Free; Pro ~$24/dev/mo; Pro Plus ~$48; Enterprise custom (third-party sources) | Bot only; Bitbucket feature parity unclear; self-host gated |
| Qodo Merge / PR-Agent | AI bot; OSS agent | Y | Y (wizard, single/multi-tenant; PR-Agent via Pipelines image) | PR-Agent OSS self-host with own LLM keys; hosted has zero-retention claims | Cross-repo review announced; auto-approval workflows (pricing page) | PR-Agent free + LLM cost; hosted Teams/Enterprise, exact price ? | Bot only; commands-based UX; price unclear |
| Devin Review | Alternative review UI + AI bug catcher | Y (full, incl. stacked PRs on GitHub.com) | Y, partial (review + comments; docs say some write actions missing; no auto-wake on comments) | Repo must be connected; data handling not in docs (?) | Guide view groups changes; mark-all-viewed; enrol whole org/group in auto-review | ACU credits, 14-day trial, Enterprise via sales | Bitbucket write gaps; credits cost; privacy terms unverified |
| Rovo Dev code review (Atlassian) | AI bot inside Bitbucket | Y | Y (native) | Atlassian cloud; details thin | None noted; no merge-check yet (BCLOUD-24186 request) | Requires Rovo Dev subscription / paid Jira site; ~$24/user/mo in one comparison (?) | Atlassian-centric; no bulk; GitHub support new |
| Bito | AI bot + AI Architect | Y | Y (Marketplace app) | Self-host/on-prem via Enterprise | Org-level agent | Free = summaries only; Team ~$12-15/seat; Pro ~$20-25/seat | Line-level comments need paid; bot only |
| Git AutoReview | VS Code extension, human approves AI drafts | Y | Y | Code goes to your own LLM key (Claude/Gemini/OpenAI) | Per-PR in editor | ~$14.99/mo team + own LLM cost (vendor-stated) | Small vendor, mostly self-sourced info; one PR at a time |
| Codacy | Static analysis + AI reviewer | Y | Y (Marketplace app) | Cloud; on-prem option (?) | Org dashboards | ~$18-21/dev/mo (?) | Mostly quality gates, not review UX |
| SonarQube Cloud | Static analysis, PR decoration | Y | Y (Marketplace app) | Cloud/Server | Portfolio views | Team from ~$32-34/mo (conflicting) | AI CodeFix is IDE-oriented; not a reviewer |
| Greptile | AI bot with codebase graph | Y | ? Official pricing page lists only Bitbucket Data Center (Enterprise); Cloud not mentioned. Third-party claims conflict | Self-host on Enterprise; retention not documented | Unlimited repos | Free Starter (50 credits); Pro $1/credit; Enterprise custom | Bitbucket Cloud unconfirmed |
| Sourcery | AI bot | Y | N (own docs: GitHub and GitLab only) | n/a | n/a | n/a | No Bitbucket |
| Graphite (Diamond renamed Graphite Agent; joined Cursor) | Review UI + stacking + AI | Y | N (GitHub only; current 2026 status not found) | n/a | Strong stacked-PR / inbox on GitHub | n/a | GitHub only |
| Reviewable | Alternative review UI | Y | N | Free public; paid private orgs (sources conflict) | Per-PR dashboards | Per-contributor for private | GitHub only; no AI per sources |
| cubic | AI bot | Y | N (own docs: GitHub only) | n/a | n/a | Team $30/dev/mo | GitHub only |
| Ellipsis | AI bot | Y | N found (no evidence) | n/a | n/a | n/a | GitHub only (?) |
| Korbit | AI bot | ? | Marketplace app last updated Oct 2024 | n/a | n/a | n/a | Shutdown reported Sep 2025 by competitor only **[UNVERIFIED]**; treat as dead |
| GitHub Copilot code review | AI reviewer | Y | N | GitHub terms | n/a | Usage-based AI credits + Actions minutes (~$0.25 / $1.50 / $10 per review tiers, GitHub docs estimate) | GitHub only |
| Claude Code Review (Anthropic) | AI multi-agent review | Y | N found (GitHub-based setup) | Not available with zero data retention orgs (per third-party) | Spend caps, trigger modes | Team/Enterprise; ~$15-25 per PR (third-party) | GitHub only; expensive per PR |
| GitKraken Launchpad | Multi-forge PR/issue inbox | Y | Y | Via account sign-in; on-prem variant exists | Workspaces group repos across forges | GitKraken subscription (price not checked) | Review actions (GitHub/GitLab/Azure) not Bitbucket; no AI review |
| LinearB / gitStream | Workflow automation + metrics | Y | Y, beta (via Pipelines) | Read-oriented OAuth | Rules apply org-wide | ? | Beta on Bitbucket; rules, not review |
| Mergify | Merge automation | Y | N (own llms.txt: GitHub only) | n/a | n/a | n/a | GitHub only |
| Trunk / Aviator | Merge queue | Y | N found | n/a | n/a | n/a | GitHub only (?) |
| Bitbucket native merge queue | Merge queue | N | Y (paid plan + Pipelines) | n/a | n/a | Included in paid plans | Bitbucket only |
| Axolo | Slack PR threads | Y | N (GitHub, GitLab only) | n/a | n/a | n/a | No Bitbucket |
| Swarmia, Pullpo | Metrics / nudges | ? | ? not verified | n/a | n/a | n/a | **[UNVERIFIED]** |
| PullPro / Code Dog | Slack reminders | ? | Y (listed, GitLab + Bitbucket) | n/a | Reminders only | n/a | Reminders only, GitHub **[UNVERIFIED]** |
| Pullwalla (Apple), PR Radar (DeployHQ), prlens (CLI), Unblockd (macOS) | Small multi-forge PR inboxes | Y | Y | Local tokens | One unified list | Free/small (?) | Little review depth, no AI; maturity unknown |

## 3. Notes per product

### CodeRabbit
- AI bot. GitHub, GitLab, Azure DevOps, Bitbucket Cloud. Bitbucket launch post called it beta; Marketplace app exists.
- Trust centre: SOC 2 Type II, zero data retention agreements with model providers. Self-hosted option limited to Enterprise with 500+ seats.
- Weakness: no human triage or bulk review UI. Free tier capped.

### Qodo Merge / PR-Agent
- PR-Agent is the open-source core. It runs in Bitbucket Pipelines (codiumai/pr-agent image) or Docker, so private code stays with you plus the LLM provider you pick. Licence reported as Apache 2.0 or MIT in different sources.
- Hosted Qodo documents Bitbucket Cloud install wizard. Pricing page mentions per-review averages and auto-approval workflows; exact plan prices not confirmed.
- Good building block if we build our own tool (commands: describe, review, improve).

### Devin Review
- Closest to a real review UI with AI. Guide view groups related changes across files, move detection, whitespace hiding, bulk "mark viewed", org-wide auto-review enrolment.
- Bitbucket Cloud: connects with a workspace access token (Repositories Admin, Pull requests Write, Webhooks R/W) or a dedicated account. Review and comments work, but docs say some write actions are missing and Devin does not wake on comments in Bitbucket Cloud. Approve/decline from the UI needs a linked Bitbucket account (documented for Data Center; Cloud level not confirmed).
- Cost: ACUs shared with Devin sessions. Data handling not covered in the fetched docs.

### Rovo Dev code review (Atlassian)
- Native in Bitbucket Cloud, also GitHub. Checks Jira acceptance criteria. Needs Rovo Dev subscription. No merge-check enforcement yet (open request BCLOUD-24186).
- Atlassian-reported cycle-time gains (30.8% / 45%) are vendor claims.

### Bito, Codacy, SonarQube Cloud
- All have Bitbucket Cloud Marketplace apps. Bito is the most reviewer-like. Codacy and Sonar are quality gates that comment on PRs.

### Git AutoReview
- Human-in-the-loop in VS Code: AI drafts, you edit/approve, then it publishes. Fits "without losing quality". Small vendor; nearly all info is self-published. One PR at a time, so not bulk.

### Greptile
- Strong on codebase-aware review. Official pricing page lists GitHub Enterprise, GitLab Self-Managed, Bitbucket Data Center, Gitea, Perforce for Enterprise; Bitbucket Cloud absent. Treat Bitbucket Cloud as **not supported until confirmed**.
- Pricing: Starter free (50 credits), Pro $1/credit, Enterprise custom with self-host.

### GitHub-only products
- Graphite (stacked PRs, strongest GitHub review inbox; AI now "Graphite Agent"; company joined Cursor), Reviewable, cubic (docs: "We currently only support GitHub"), Ellipsis, Copilot code review, Claude Code Review, Mergify. Useful only for the GitHub half.

### Inbox / triage
- GitKraken Launchpad: GitHub, GitLab, Bitbucket, Azure DevOps in one Workspace view with filters. Review action in Desktop not available for Bitbucket per help text. No AI review.
- Small tools (Pullwalla, PR Radar, prlens, Unblockd) cover GitHub + Bitbucket Cloud lists; Pullwalla claims approve from the app. Maturity, security and licence not checked.
- Native dashboards (GitHub pull requests dashboard GA July 2026, Bitbucket dashboard) are single-forge.

### Workflow automation
- gitStream (LinearB) supports Bitbucket Cloud in beta via Pipelines; rules for labels/approvals/routing. Merge queues: Bitbucket native (paid), Mergify/Trunk/Aviator GitHub only.

## 4. Data handling summary (private repos)

| Option | Best privacy path |
|---|---|
| PR-Agent OSS | Self-run; only your chosen LLM sees code. Bring your own provider (incl. zero-retention enterprise APIs or local models) |
| CodeRabbit | Cloud with zero-retention provider deals, SOC 2; self-host only 500+ seats |
| Greptile | Enterprise self-host |
| Bito | Enterprise self-host/on-prem option |
| Qodo | Single-tenant option; zero-retention claims |
| Devin Review, Rovo Dev | Not verified in sources read |
| Claude Code Review | Not available for zero-retention orgs (third-party claim) |

## 5. Gaps none fill

1. A **human-first bulk review surface** across GitHub and Bitbucket Cloud: grouped/queued PRs, risk ranking, batch approve/request-changes with one AI pass, keyboard-driven.
2. **Full write actions on Bitbucket Cloud** (inline comment, approve, request changes, merge, decline) inside a third-party UI. Devin Review is partial; GitKraken lacks it.
3. **Cross-PR triage**: cluster similar PRs (same author, same refactor), dedupe findings, "approve all low-risk" with audit trail. Nobody offers this on both forges.
4. **Unified policy** (what the AI may auto-approve) spanning both forges. Qodo auto-approval exists, GitHub-centric tooling does not cover Bitbucket.
5. **Own-LLM / zero-retention control** in a single product with a review UI. Only PR-Agent (no UI) offers this.
6. Visual features (diff graph, change maps, screenshots of UI diffs): only Devin's guide view and Graphite (GitHub only) come close.

## 6. Open items to verify

- Greptile Bitbucket Cloud (ask vendor).
- Devin Review: exact Bitbucket Cloud write actions (approve, request changes, merge) and data handling.
- CodeRabbit Bitbucket: beta status now, and whether it supports approve/request-changes there.
- Qodo hosted pricing; Rovo Dev pricing; GitKraken price and Bitbucket PR actions.
- Swarmia, Pullpo, Trunk, Aviator Bitbucket status; Graphite Agent post-Cursor platform support.
- Korbit status.

## 7. Sources

- CodeRabbit Bitbucket Cloud announcement: https://coderabbit.ai/blog/coderabbit-now-supports-ai-code-reviews-with-bitbucket-cloud
- CodeRabbit trust centre / self-hosted: https://coderabbit.ai/coderabbit-trust-center ; https://docs.coderabbit.ai/self-hosted/overview
- CodeRabbit pricing (third party): https://dev.to/rahulxsingh/coderabbit-pricing-in-2026-free-tier-pro-plans-and-enterprise-costs-1pc4
- Qodo Bitbucket Cloud install: https://docs.qodo.ai/code-review/get-started/install/bitbucket
- Qodo pricing: https://www.qodo.ai/pricing/
- Qodo Bitbucket roundup (vendor): https://www.qodo.ai/academy/best-ai-code-review-tools-for-bitbucket/
- Devin Review docs: https://docs.devin.ai/work-with-devin/devin-review ; https://docs.devin.ai/integrations/bitbucket
- Rovo Dev code review: https://www.atlassian.com/software/rovo-dev/code-review ; https://jira.atlassian.com/browse/BCLOUD-24186
- Bito Bitbucket: https://docs.bito.ai/ai-code-review-agent/install-run-using-bito-cloud/guide-for-bitbucket ; https://bito.ai/pricing/
- Git AutoReview: https://gitautoreview.com/bitbucket-ai-code-review ; https://gitautoreview.com/pricing
- Greptile pricing: https://www.greptile.com/pricing.md
- Sourcery integrations: https://docs.sourcery.ai/Code-Review/Integrations/
- cubic docs: https://docs.cubic.dev/
- Graphite Diamond to Agent: https://graphite.com/blog/series-b-diamond-launch (rename noted on https://graphite.dev/blog/making-ai-code-review-accessible)
- Reviewable (third party): https://subscribed.fyi/reviewable/reviews/ ; https://toolradar.com/tools/reviewable/pricing
- Copilot code review docs: https://docs.github.com/en/copilot/concepts/agents/code-review ; billing https://docs.github.com/en/copilot/reference/copilot-billing/models-and-pricing
- Claude Code Review: https://code.claude.com/docs/en/code-review-costs
- Codacy Bitbucket: https://docs.codacy.com/repositories-configure/integrations/bitbucket-integration
- SonarQube Cloud for Bitbucket Cloud: https://marketplace.atlassian.com/apps/1219262
- GitKraken Launchpad: https://gitkraken.com/solutions/launchpad ; https://help.gitkraken.com/gitkraken-desktop/gitkraken-launchpad/
- gitStream for Bitbucket: https://linearb.helpdocs.io/article/mndqcwssbb-git-stream-for-bitbucket
- Mergify llms.txt: https://mergify.com/llms.txt ; Bitbucket merge queues: https://support.atlassian.com/bitbucket-cloud/docs/manage-pull-requests-with-merge-queues/
- Axolo: https://slack.com/apps/A01RP0R62N7-axolo-for-github
- Multi-forge inboxes: https://apps.apple.com/app/id1447158795 (Pullwalla) ; https://www.deployhq.com/support/pr-radar ; https://docs.rs/crate/prlens/0.1.1
- Korbit shutdown claim (competitor): https://www.codeant.ai/blogs/migrate-from-korbit-ai-to-codeant-ai
- Bitbucket tools roundup: https://dev.to/rahulxsingh/bitbucket-code-review-best-ai-tools-and-practices-2026-1989
