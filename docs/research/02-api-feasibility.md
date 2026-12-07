# 02 - API feasibility and parity: GitHub vs Bitbucket Cloud

Date: 2026-12-07. Track: API feasibility. Web research only.

Legend: yes / partial / no / ? (unverified). "Verified" = read in official schema or docs fetched this session. Where I could only get secondary sources it is marked **UNVERIFIED**.

How verified: GitHub GraphQL = official `schema.docs.graphql` (docs.github.com/public/fpt/schema.docs.graphql), grepped. Bitbucket REST = official `https://api.bitbucket.org/swagger.json` (the developer.atlassian.com pages are JS-rendered and did not fetch), parsed. Limits/auth = official docs pages.

## Verdict (short)

- Full-featured **GitHub** client: feasible. GraphQL covers nearly every web-UI PR action (pending reviews, threads, resolve, viewed, suggestions-in-markdown, draft, auto-merge, merge queue).
- Full-featured **Bitbucket Cloud** client: feasible for ~80%, with hard gaps (below). The REST 2.0 API is thinner and has no PR search, no reactions, no viewed state, no documented suggestions or batch-review write API.
- Dual-forge client at full UI parity is **not** achievable on Bitbucket. Target "parity for review core + GitHub extras".
- Best form factor: **local-first desktop app (or local web app with a thin local server) with user-supplied tokens**. Browser extension is a good complement/fallback for the gaps (viewed, reactions, suggestions) but weak for cross-repo dashboard and AI.

## Parity table

| Feature | GitHub | Bitbucket Cloud | Notes |
|---|---|---|---|
| List PRs across many repos/orgs | yes | partial | GH: Search API / GraphQL `search(type:ISSUE)` with `is:pr review-requested:@me org:x`. BB: only `GET /workspaces/{ws}/pullrequests/{user}` (PRs *authored by* a user, per workspace) and per-repo `/pullrequests`; no "review requested of me" cross-repo query (**UNVERIFIED** beyond swagger; swagger has no search for PRs). Must fan out per repo/workspace |
| Filter PRs | yes | partial | GH: rich search qualifiers. BB: `state` param plus generic `q=` filter language and `sort` on list endpoints |
| Read diff | yes | yes | GH: REST diff media type, files list, GraphQL. BB: `/pullrequests/{id}/diff`, `/diffstat`, `/patch`. Both paginate or truncate very large diffs (**limits UNVERIFIED**) |
| Read file contents | yes | yes | GH contents/blobs API. BB `/src/{commit}/{path}` (counts toward 5,000/h raw-file limit) |
| Inline comment, single line | yes | yes | BB: `inline.{to,from,path}` |
| Multi-line comment | yes | yes | GH `startLine/startSide/line/side`. BB: `inline.start_to/start_from` present in schema |
| Comment on whole file | yes | ? | GH: `subjectType: FILE` (verified in schema). BB: inline with path and no line is probably possible, **UNVERIFIED** |
| Comments on outdated diff | yes | partial | GH: `isOutdated`, `originalLine/originalCommit`. BB: comments tied to commits; outdated flag exposure **UNVERIFIED** |
| Replies / threads | yes | yes | GH `addPullRequestReviewThreadReply`, REST `in_reply_to`. BB: `parent.id` |
| Resolve / unresolve thread | yes | yes | GH `resolveReviewThread`/`unresolveReviewThread`. BB `POST/DELETE .../comments/{id}/resolve` (swagger) |
| Suggested changes (create) | yes | ? | GH: ```` ```suggestion ```` block in comment body. BB Cloud: no API doc found; Data Center has it. **UNVERIFIED for Cloud** |
| Apply suggestion | partial | no? | GH: `viewerCanApplySuggestion` field exists but no public apply mutation found in schema; you can emulate by committing the change yourself. BB Cloud: none found |
| Pending / draft review batch | yes | partial | GH: `addPullRequestReview` (pending) then `submitPullRequestReview` (COMMENT/APPROVE/REQUEST_CHANGES). BB: comment schema has `pending` boolean and UI has "batched comments", but Atlassian staff say API only shows pending comments to the author and no documented batch submit; internal endpoint only. **Treat as gap** |
| Approve | yes | yes | BB `POST /approve` |
| Request changes | yes | yes | BB `POST /request-changes` (swagger) |
| Unapprove / withdraw | yes | yes | BB `DELETE /approve`, `DELETE /request-changes`. GH `dismissPullRequestReview` (needs rights) or new review |
| Reviewers add/remove | yes | yes | GH `requestReviews`. BB `PUT` PR with `reviewers` |
| Tasks | no (no native) | yes | BB `/tasks` CRUD. GH has no PR tasks (task lists in markdown only) |
| Labels | yes | no | BB Cloud PRs have no labels (schema: no labels field) |
| Draft PRs | yes | yes | GH `convertPullRequestToDraft`, `markPullRequestReadyForReview`. BB: `draft` boolean in schema |
| Merge with strategy | yes | yes | GH merge/squash/rebase, auto-merge, merge queue (`enqueuePullRequest`). BB: `merge_commit, squash, fast_forward, squash_fast_forward, rebase_fast_forward, rebase_merge`; async via task-status; merge queues supported |
| Decline / close | yes | yes | GH `closePullRequest`/`reopenPullRequest`. BB `/decline` (no reopen of declined PR found) |
| Edit title/description | yes | yes | GH `updatePullRequest`. BB `PUT /pullrequests/{id}` |
| Build / check status | yes | partial | GH: `statusCheckRollup`, Checks API. BB: `/statuses` (commit statuses incl. Pipelines), `/mergeability/checks` |
| Merge-blocking info | yes | yes | GH `reviewDecision`, branch protection via GraphQL. BB `/mergeability/checks`, `/conflicts` |
| Mark files viewed | yes | no | GH `markFileAsViewed`/`unmarkFileAsViewed`, `viewerViewedState`. BB: UI has Viewed checkbox, **no API found** (swagger grep) |
| Reactions | yes | no | GH `addReaction`/`removeReaction`, REST reactions. BB Cloud: none in swagger |
| Activity / timeline | yes | yes | BB `/activity`. GH timeline items |
| Update branch / rebase | yes | partial | GH `updatePullRequestBranch`. BB: **UNVERIFIED** |
| Webhooks for PR events | yes | yes | See below |

## What the web UI can do that the API cannot

GitHub
- Applying a suggestion in one click (no mutation found; emulate with commit). Verified only by absence in schema grep.
- Some secondary-limit-sensitive actions behave differently for UI vs API (content creation limits count web UI too).
- Copilot features (GitHub Copilot code review, PR summaries): product features, not general API. **UNVERIFIED** detail.

Bitbucket Cloud (hard gaps)
- Mark files as Viewed (UI only; resets on new commits).
- Reactions and suggested changes: no Cloud API found.
- Pending/batched review submit: no documented public write API; pending comments visible only to author.
- Cross-repo "PRs where I'm a reviewer" dashboard: no public endpoint found; UI uses internal APIs.
- Labels: not a Cloud PR feature at all.
- Merge-queue and some admin settings: partial.

## Auth options (private repos, third-party client)

### GitHub

| Option | Fit | Org approval? | Notes |
|---|---|---|---|
| GitHub App (user-to-server tokens) | Best for a distributed product | Org owner must install/approve the app; user tokens limited to what both app and user can access | Higher, scalable limits for installation tokens; webhooks built in; fine-grained perms; user tokens count against user's limit |
| GitHub App (installation tokens) | Best for server-side sync + webhooks | Owner installs | 5,000/h min, scales up to 12,500/h; 15,000 on GHEC |
| OAuth App | Simple, but coarse scopes (`repo` = full write on all repos) | Org may restrict third-party OAuth apps; owner approval | Not recommended for new builds |
| Fine-grained PAT | Best for single-user/self-hosted local client | Org can require owner approval (default policy: admin approval); owners skip it | Per-repo selection; some endpoints unsupported (**check per endpoint**) |
| Classic PAT | Works everywhere, but broad | Subject to org restrictions if enabled | Simple fallback |

Sources: rate-limit page, PAT approval docs (below).

### Bitbucket Cloud

| Option | Status | Notes |
|---|---|---|
| App passwords | **Dead.** Creation disabled 2025-09-09; all app passwords stop working 2026-06-09 (Atlassian blog). A community thread mentions a 2026-07-28 phase, **UNVERIFIED** | Do not build on this |
| API tokens (user-scoped) | Current replacement for scripts | Per-user, scoped (`read:pullrequest:bitbucket`, `write:pullrequest:bitbucket`; neither implies repository access, so also need repo read scopes), have expiry. Created in Atlassian account settings. Basic auth with Atlassian email + token for REST (per search summary, **confirm in "Using API tokens" doc**) |
| OAuth 2 consumer | Right choice for a multi-user client | Authorization-code flow, scopes set on the consumer (`pullrequest`, `pullrequest:write`, `webhook`, ...); consumer is created in a workspace, but any user can authorize it with callback URL (**UNVERIFIED**). No per-request scope param |
| Workspace / project / repo access tokens | Bot-style, not tied to a user | Admin creates; workspace tokens Premium (**UNVERIFIED**). Get **scaled rate limits** on large workspaces. Acts as a bot, so approvals/comments are not as the human reviewer |
| Forge app | Runs inside Atlassian | UI modules (PR card, overview panel, PR action, merge check) are limited; not a full replacement UI. `asApp` requests get scaled limits |
| Connect apps | Legacy (Atlassian is moving off Connect to Forge; **status UNVERIFIED**) | Skip |

Org-admin approval: Bitbucket OAuth consumers are workspace-scoped and a user authorizes them themselves; installing Forge apps or creating workspace tokens needs workspace admin. For a personal API token, no admin needed.

## Rate limits and sync

| | GitHub | Bitbucket Cloud |
|---|---|---|
| Authed primary | 5,000/h per user (PAT/OAuth); App installs 5,000-12,500/h (15,000 GHEC) | Per user ID, rolling hour. `/2.0/repositories/*` 1,000 (scaled up to 10,000 for 100+ paid users with access tokens/Forge). Raw files 5,000/h. Webhook mgmt 1,000/h |
| Secondary | 100 concurrent, 900 pts/min per REST endpoint, 2,000 pts/min GraphQL, 80 content-creation req/min | not documented |
| Anonymous | 60/h per IP | 60/h per IP |

Implications for hundreds of PRs
- GitHub: use GraphQL. One query can fetch a PR with reviews, threads, comments, check rollup, files viewed state. GraphQL cost is points-based (**rate-limit node cost formula not re-verified**). Conditional requests (ETag/304) help REST (**UNVERIFIED this session**). 5,000/h is fine for a few hundred PRs with incremental sync.
- Bitbucket: **no GraphQL, no batching**. One PR needs separate calls: PR, diffstat, comments (paginated), statuses, tasks, activity. At about 6-10 calls per PR, 300 PRs = 2,000-3,000 calls; the 1,000/h `repositories` bucket (non-scaled) is the binding constraint. Need incremental sync (`updated_on` sort/filter, `q=updated_on>...`), caching, and lazy detail loading. Use webhooks to avoid polling.

Webhooks vs polling
- GitHub: App webhooks (pull_request, pull_request_review, pull_request_review_thread, pull_request_review_comment, check_run, status). Needs a public endpoint (or smee/relay) so a pure local app must poll or use a relay.
- Bitbucket: repo and workspace webhooks (`/hooks`, `/workspaces/{ws}/hooks`). Events seen in docs: `pullrequest:created/updated/approved/unapproved/fulfilled/rejected/comment_created/updated/deleted/resolved/reopened`, `changes_request_created/removed`. Retries: 2 more attempts; payload cap 256 KB (Atlassian); 10s timeout and no resend (Hookdeck, secondary source). Creating webhooks needs admin on repo/workspace, which a plain reviewer often lacks, so polling is the realistic default for a client.

Bulk/search
- GitHub: search API (separate limit, 30/min authed, **UNVERIFIED**) and GraphQL search. Good for "my review queue".
- Bitbucket: `codesearch` exists (workspace code search), no PR search. Use per-workspace `/workspaces/{ws}/pullrequests/{user}` plus per-repo listing.

## Abstraction libraries

| Library | Scope | Verdict |
|---|---|---|
| drone/go-scm (and jenkins-x fork) | Go; unified SCM interface for GitHub, Bitbucket Cloud/Server, GitLab, Gitea. Has PRs, comments, reviews | Coverage of review threads/resolve/pending is weak; **UNVERIFIED depth**. Lowest common denominator |
| froggit-go (JFrog) | Go; PR create and review comments | GitHub-centered, **UNVERIFIED** for Bitbucket |
| Octokit / `gh` GraphQL | GitHub only | Use directly |
| Bitbucket: `atlassian-python-api`, generated clients from swagger.json | Bitbucket only | Generate a typed client from the official swagger |

Conclusion: no library gives full-featured dual-forge review parity. Plan to write your own `Forge` interface with capability flags (e.g. `supportsViewed`, `supportsReactions`, `supportsPendingReview`, `supportsSuggestions`, `supportsLabels`, `supportsTasks`) and per-forge adapters.

## Extend instead of replace

| Option | GitHub | Bitbucket Cloud | Assessment |
|---|---|---|---|
| Browser extension over native UI | Strong precedent (Refined GitHub etc.) | Possible | Inherits all native features (viewed, reactions, suggestions) and the user's session. Fragile to DOM changes; limited cross-repo dashboard; private-repo content handled in user's browser. Good for AI side panel. Review/ToS risk low if no scraping at scale |
| GitHub App surfaces (checks, annotations, PR comments) | Yes | n/a | Good for AI findings shown inside native UI; no custom UI |
| Forge app modules | n/a | `bitbucket:repoPullRequestCard`, PR overview panel, PR action, `bitbucket:mergeCheck` | Adds AI panels inside the Bitbucket PR page; Forge is Atlassian-hosted, review/approval for Marketplace |
| VS Code extension | GitHub Pull Requests extension exists | Atlassian Bitbucket extension exists (has resolve comments) | Good for code context + AI; two separate ecosystems, not a unified dashboard |
| CLI / TUI | `gh` + extensions | no official CLI | Cheap, scriptable; poor for rich diff review |

## Hard gaps summary

1. Bitbucket Cloud: no PR search or "review requested" feed, no viewed state, no reactions, no labels, no documented suggestions, no public batched-review API.
2. Bitbucket Cloud: no GraphQL/batching, low rate limits on non-scaled workspaces, per-user hourly buckets.
3. Bitbucket app passwords are gone; only API tokens (per-user, expiring) or OAuth consumers remain.
4. GitHub org policies (PAT approval, third-party OAuth restrictions, SSO authorization) can block private-repo access until an org owner acts.
5. Webhooks need a reachable endpoint; a local-only app polls.

## Recommended form factor

1. **Desktop app (Electron/Tauri) or local web app**, local-first with a local cache (SQLite), user's own tokens (GitHub fine-grained PAT or GitHub App user token; Bitbucket OAuth consumer or API token), polling with incremental sync, optional relay for webhooks. Reason: private-repo data stays local, no org-admin install required for personal use, full control of AI integration.
2. Add a thin **browser extension** later to cover Bitbucket-only gaps (viewed, reactions, suggestions) and in-place AI assistance.
3. A hosted multi-user web app is feasible on GitHub (GitHub App) but needs a server holding private-repo tokens, org-approval flows, and on Bitbucket hits rate limits harder.

## Unverified items to confirm before committing

- Bitbucket API token basic-auth format and exact scope list (page: support.atlassian.com/bitbucket-cloud/docs/api-token-permissions/ read; auth format not seen).
- Whether Bitbucket OAuth consumers can be authorized by users outside the owning workspace.
- Bitbucket: file-level comments, outdated indicator, suggestions, reopen declined PR, rebase/update branch, `pending` as a writable field on POST comments.
- GitHub: GraphQL rate-limit node cost; search API limits; fine-grained PAT endpoint gaps; Copilot features.
- Whether Atlassian added any batched-review or viewed endpoint in 2026 (swagger as fetched 2026-12-07 shows none).
- Bitbucket Connect deprecation status.

## Sources

- GitHub GraphQL schema: https://docs.github.com/public/fpt/schema.docs.graphql (grepped mutations/fields)
- GitHub GraphQL reference: https://docs.github.com/en/graphql/reference/mutations
- GitHub REST review comments: https://docs.github.com/en/rest/pulls/comments
- GitHub REST rate limits: https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api
- GitHub org PAT approval: https://docs.github.com/en/organizations/managing-programmatic-access-to-your-organization/managing-requests-for-personal-access-tokens-in-your-organization
- Bitbucket Cloud OpenAPI (swagger): https://api.bitbucket.org/swagger.json
- Bitbucket REST docs: https://developer.atlassian.com/cloud/bitbucket/rest/api-group-pullrequests/
- Bitbucket rate limits: https://support.atlassian.com/bitbucket-cloud/docs/api-request-limits/
- App password deprecation: https://www.atlassian.com/blog/bitbucket/bitbucket-cloud-transitions-to-api-tokens-enhancing-security-with-app-password-deprecation
- API token permissions: https://support.atlassian.com/bitbucket-cloud/docs/api-token-permissions/
- Access tokens: https://support.atlassian.com/bitbucket-cloud/docs/access-tokens
- Workspace token permissions: https://support.atlassian.com/bitbucket-cloud/docs/workspace-access-token-permissions/
- OAuth on Bitbucket Cloud: https://developer.atlassian.com/cloud/bitbucket/oauth-2/
- Forge Bitbucket modules: https://developer.atlassian.com/platform/forge/manifest-reference/modules/index-bitbucket/ , https://developer.atlassian.com/platform/forge/manifest-reference/modules/bitbucket-merge-check
- Resolve comments ticket: https://jira.atlassian.com/browse/BCLOUD-23664 , https://jira.atlassian.com/browse/BCLOUD-24184
- Batched comments: https://community.atlassian.com/t5/Bitbucket-articles/New-in-pull-requests-Batched-comments/ba-p/2534448
- Bitbucket webhook payloads/troubleshooting: https://support.atlassian.com/bitbucket-cloud/docs/event-payloads/ , https://support.atlassian.com/bitbucket-cloud/kb/troubleshoot-webhooks/ ; secondary: https://hookdeck.com/webhooks/bitbucket
- Review PR in Bitbucket (Viewed checkbox): https://support.atlassian.com/bitbucket-cloud/docs/review-code-in-a-pull-request
- go-scm: https://github.com/drone/go-scm
