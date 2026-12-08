# M0 spike: GitHub API (G1-G7)

Date: 2026-12-08. Token: existing `gh` OAuth login (classic-style OAuth token, scopes `gist, read:org, repo, workflow`). Token never printed or stored.
"Ran" = executed against the live API. "Docs" = read from official docs.github.com via fetch. "Source" = read from crate source.

## Sandbox repo (created by this spike)

`ianwijma/prr-sandbox` (private, not deleted). Please keep or delete it yourself.

| PR | Branch | Content |
| --- | --- | --- |
| #1 | `small` | 2 files (modify + add), 2 commits, commit status `ci/sandbox` = success; used for viewed-state round trip |
| #2 | `threads` | 2 files, 1 inline review thread (src/t.txt line 5), 1 issue comment, 1 review (COMMENT) |
| #3 | `manyfiles` | 3,100 added files (`big/file_N.txt`) |
| #4 | `biglines` | 1 file, 30,000 added lines |
| (no PR) | `sz300`..`sz20000`, `w50`..`w220`, `wide`, `long` | probe branches used with `compare/main...X` to find patch-omission thresholds |

## Summary

| id | question | answer (one line) | confidence |
| --- | --- | --- | --- |
| G1 | GraphQL cost of inbox query | 3 searches x 50 with PrSummary fields = cost 5 (nodeCount 3,300); one search = 1; PR detail (reviews, 50 threads x 20 comments, rollup+50 contexts, 100 files) = cost 1 (nodeCount 1,271) | verified by running |
| G1 | Primary limits | GraphQL 5,000 pts/h, REST core 5,000/h, search 30/min (separate bucket); headers `X-RateLimit-*` present on both | verified by running |
| G1 | Secondary limits | 100 concurrent; 2,000 pts/min GraphQL, 900 pts/min REST; 80 content-creating req/min, 500/h; mutation = 5 pts; `retry-after` rule | verified from official docs |
| G2 | Search result cap | 1,000 results, REST and GraphQL (REST page 11 = HTTP 422; GraphQL cursor beyond 1000 returns no nodes) | verified by running |
| G2 | Search rate | REST search 30 req/min (code search 10). GraphQL `search` does NOT use the REST search bucket (bucket stayed at used=1 after many GraphQL searches); it costs normal GraphQL points | verified by running (limit number also docs) |
| G3 | Fine-grained PAT coverage | REST PR actions map to Pull requests R/W (merge needs Contents W, statuses need Commit statuses). Check-runs, GraphQL-only actions, merge queue, cross-org search: not confirmed | verified from official docs (partial) |
| G3 | Fine-grained limits | One resource owner per token, no multi-org search; pending-approval token sees public only | verified from official docs |
| G4 | Rust client | Recommend thin hand-written `reqwest` wrapper; octocrab not needed | verified from source + docs (no compile proof) |
| G5 | REST files max | 3,000 files (30 pages x 100), `compare`/files list silent beyond that; GraphQL `files` also stops at 3,000 | verified by running |
| G5 | Patch omitted | per-file `patch` missing at >= 3,000 changed lines or somewhere between 100 KB and 150 KB of patch | verified by running |
| G5 | `.diff` media type | 406 "exceeded the maximum number of files (300)" on 3,100-file PR; full diff (30,006 lines, 199 KB) OK on 1-file PR | verified by running |
| G6 | Org policy detection | `X-GitHub-SSO: required; url=...` (403/404) and `partial-results; organizations=ids`; PAT-approval pending has no documented signal | verified from official docs |
| G7 | Viewed state | `markFileAsViewed`/`unmarkFileAsViewed` + `viewerViewedState` (UNVIEWED/VIEWED/DISMISSED) round trip works; push after VIEWED -> DISMISSED | verified by running |

## G1 GraphQL point cost

Files: `spikes/github-api/inbox.graphql`, `spikes/github-api/detail.graphql`.

Commands (run):
```
gh api graphql -F query=@spikes/github-api/inbox.graphql \
  -f qReview='is:pr is:open review-requested:@me' \
  -f qAuthor='is:pr is:open author:@me' \
  -f qRepo='is:pr is:open repo:ianwijma/prr-sandbox'
gh api graphql -F query=@spikes/github-api/detail.graphql -f owner=ianwijma -f name=prr-sandbox -F number=N
```

Results (ran):

| Query | cost | nodeCount |
| --- | --- | --- |
| Inbox: 3 sections, first:50, full PrSummary fragment (labels 10, latestReviews 10, last commit rollup) | 5 | 3,300 |
| Single `search` first:50, `number` only | 1 | 50 |
| `search` first:100 with `labels(first:100)` and `files(first:100)` nested (stress) | 2 | 20,100 |
| PR detail, PR #1/#2/#3/#4 (reviews 50, threads 50 x 20 comments, rollup + 50 contexts incl. `isRequired`, files 100) | 1 each | 1,271 |
| `markFileAsViewed` / read query | (read: 1) | |

- Detail query with rollup returned `StatusContext` with `isRequired` correctly (`SUCCESS`). `statusCheckRollup` is `null` when a PR has no checks.
- GraphQL answers showed two different `resetAt` windows / `remaining` counters across calls (02:57 and 03:21, remaining 4,586 vs 4,904). Docs confirm "values can vary between responses because requests are handled in multiple regions". Treat `remaining` as approximate; take the lowest seen.
- REST headers (ran, `gh api -i`): `X-Ratelimit-Limit: 5000`, `-Remaining`, `-Reset` (epoch s), `-Used`, `-Resource: core`. GraphQL responses carry the same headers with `Resource: graphql`. `rate_limit` endpoint lists `core 5000, graphql 5000, search 30, code_search 10`.
- Secondary limits (docs): 100 concurrent requests (REST+GraphQL), 2,000 pts/min GraphQL endpoint, 900 pts/min REST, 90 s CPU / 60 s (max 60 s GraphQL), 80 content-creating requests/min and 500/h. Query = 1 pt, anything with a mutation = 5 pts. Secondary errors are 403/429: wait `retry-after`; else if `x-ratelimit-remaining: 0` wait until reset; else wait >= 60 s; then exponential backoff.

Consequence for plan 4.5:
- Budget math: inbox poll every 60 s = 5 pts => 300/h; open PR every 20 s = 1 pt => 180/h. About 480 of 5,000 points/h (10%). The "pause inbox below 15% budget" rule is easily met. Sections can stay as separate searches (cost 1 each when trimmed) or be aliased in one request.
- Detail needs a second page query when `files.pageInfo.hasNextPage` or threads > 50 (cost 1 each).
- Writes are cheap in points but limited by the 80/min content-creation rule (mutation = 5 secondary pts). The plan's "max 80 content writes per minute" is confirmed by docs.
- Keep `rateLimit { cost remaining resetAt }` in every query; the reset window can differ per response.

## G2 Search limits

Ran:
- `gh api "search/issues?q=is:pr+is:public+created:2026-12-07&per_page=100&page=11"` -> HTTP 422 `Only the first 1000 search results are available`.
- GraphQL `search(first:20, after:"cursor:980")` returns 20 nodes; `after:"cursor:990"` (990+20 > 1000) and `cursor:1000` return 0 nodes with no error. `issueCount` still reports the real total (1,570,319), so `issueCount > 1000` signals truncation.
- `gh api rate_limit`: search bucket limit 30, remaining 29 after one REST search; it did not move after 6+ GraphQL search queries (GraphQL searches only consume GraphQL points).

Docs: 30 req/min authenticated for all search endpoints except code search (10/min); query max 256 characters (excluding operators) and max 5 AND/OR/NOT; timeouts return `incomplete_results: true` (REST).

Consequence: inbox sections are far below 1,000 for one reviewer, but a very busy `repo:x` section must warn when `issueCount > 1000` and narrow with `updated:>T` windows (the `updatedAt` cursor in plan 4.5 does that). Use GraphQL search only; the 30/min REST search limit is then irrelevant. No limit on number of searches beyond GraphQL points.

## G3 Fine-grained PAT gaps (verified from official docs, not tested with a real token)

Source: docs.github.com "Permissions required for fine-grained personal access tokens", "Managing your personal access tokens", "Setting a personal access token policy for your organization". The fetched page excerpt was incomplete past ~20k characters, so rows marked ? need re-check.

M1: `prr doctor` runs the six checks when `PRR_LIVE_GITHUB_TOKEN` is set; live run pending Ian's token (decision 83).

| prr action | Endpoint | Fine-grained permission | Status |
| --- | --- | --- | --- |
| list PRs | `GET /repos/.../pulls` | Pull requests: read | listed |
| PR detail | `GET .../pulls/{n}` | Pull requests: read (+ additional for some fields) | listed |
| files | `GET .../pulls/{n}/files` | Pull requests: read | listed |
| diff | `GET .../pulls/{n}` with diff media type; `compare/{basehead}` | Pull requests read / Contents read | listed |
| search PRs | `GET /search/issues`; GraphQL `search` | not on the page (only `/search/labels`, Metadata) | ? unconfirmed |
| review threads (read) | GraphQL `reviewThreads` | Pull requests: read (GraphQL maps to same permissions) | ? not stated |
| resolve thread | GraphQL `resolveReviewThread` | Pull requests: write | ? not stated |
| mark file viewed | GraphQL `markFileAsViewed` | Pull requests: write | ? not stated |
| submit review | `POST .../pulls/{n}/reviews` | Pull requests: write | listed |
| comment (inline) | `POST .../pulls/{n}/comments` | Pull requests: write | listed |
| comment (conversation) | `POST .../issues/{n}/comments` | Pull requests: write (+ additional) | listed |
| merge | `PUT .../pulls/{n}/merge` | Contents: write (not Pull requests) | listed |
| merge queue enqueue | GraphQL `enqueuePullRequest` | not on the page | ? unconfirmed |
| close / reopen / draft toggle | `PATCH .../pulls/{n}` (close/reopen); draft toggle is GraphQL `markPullRequestReadyForReview` / `convertPullRequestToDraft` | Pull requests: write | PATCH listed; GraphQL ? |
| request reviewers | `POST/DELETE .../requested_reviewers` | Pull requests: write | listed |
| commit statuses | `GET .../commits/{ref}/status(es)` | Commit statuses: read | listed |
| check runs | `GET .../commits/{ref}/check-runs` | Checks: read | not in fetched excerpt; "Managing PATs" fetch said fine-grained tokens cannot use the Checks API (? re-check) |

Fine-grained token limits (docs): one resource owner (user or one org) per token, so a single token cannot span several orgs; no access to repos where you are only an outside collaborator; no write to public repos you are not a member of; org may require owner approval and until then the token reads public resources only; default expiry 30 days (1-366, or none if policy allows). The docs do not state anything about GraphQL on fine-grained PATs.

Must be re-checked with a real fine-grained PAT:
1. GraphQL `search` for PRs: does it return results, and only for the token's resource owner? Cross-org inbox needs one token per org (or classic PAT).
2. GraphQL mutations: `resolveReviewThread`, `markFileAsViewed`/`unmarkFileAsViewed`, `enqueuePullRequest`, `markPullRequestReadyForReview`, `convertPullRequestToDraft`, `addPullRequestReview` (+ threads).
3. `statusCheckRollup` and `contexts` (check runs) via GraphQL and REST check-runs with the Checks permission.
4. `isRequired` field and merge queue / auto-merge (`enablePullRequestAutoMerge`).
5. Behavior of a pending-approval token (status code and message on private repos).
6. Whether `X-Accepted-GitHub-Permissions` is returned (docs mention it) - use it in `prr doctor` to list missing permissions.

Consequence: plan 4.4 permission list (Pull requests R/W, Contents R, Metadata R, Checks R, Commit statuses R) is incomplete: merge needs **Contents: write**. Multi-org users need one token per org, or a classic PAT. Risk 9 stays open until the six items above are tested.

## G4 Rust client: octocrab vs hand-written reqwest

Source read: octocrab 0.55.2 (crates.io, `cargo` tarball unpacked in scratch, not compiled). No `cargo check` proof needed to settle it.

| Aspect | octocrab 0.55.2 |
| --- | --- |
| License | MIT OR Apache-2.0 |
| Maintenance | Releases 0.55.0 2026-12-02, 0.55.1 and 0.55.2 2026-12-07; 20.9M downloads; created 2020. Active |
| MSRV | Rust 1.85 |
| Rate-limit headers | Not exposed on typed responses. `GitHubError` keeps `rate_limit_reset` + headers, and `_get_with_headers`/`execute` return raw `http::Response`, so headers are reachable on the low-level path only |
| Retry/backoff | Feature `retry`: `RetryConfig::HandleRateLimits` (honours 403/429 headers, 5xx immediate retry, optional retry on bare 403). No jitter; immediate retry on 5xx; no per-priority budget |
| GraphQL | `Octocrab::graphql(payload)` returns only `data` as `R`; on `errors` it returns `Error::Graphql` and drops partial data; `rateLimit.cost` only if we put it in our own `R`; no cost tracking |
| Coverage | REST models for PRs; no typed GraphQL for threads/viewed; our GraphQL needs custom types anyway |

Recommendation: **hand-written thin client over `reqwest`** behind the adapter trait (matches decision in plan risk 31). Reasons: we need every response's `X-RateLimit-*` headers and `rateLimit` block in one place for the scheduler (P0-P4 priorities, adaptive polling), custom jitter/backoff, partial GraphQL data with errors, and `X-GitHub-SSO` header reading. Most of our traffic is GraphQL with our own query files, which octocrab does not type. octocrab remains usable for later REST-only helpers but adds a large dependency tree for little gain. Confidence: moderate; no compile test was run.

## G5 Diff limits (risk 19)

Ran on sandbox PR #3 (3,100 files), PR #4 (30,000-line file), probe branches via `compare`:

| Test | Result |
| --- | --- |
| REST `pulls/3/files?per_page=100`, `--paginate` | 3,000 files total; `page=31` returns `[]`; PR `changedFiles` = 3,100 |
| GraphQL `files(first:100)` paginated (`files-page.graphql`) | 3,000 nodes, then ends (`changedFiles` still 3,100) |
| `Accept: application/vnd.github.diff` on PR #3 | HTTP 406: "the diff exceeded the maximum number of files (300)" |
| `.diff` on PR #4 (1 file, 30,000 lines, 199 KB) | OK, 30,006 lines |
| `pulls/4/files` patch field | absent (`patch` null) for the 30,000-line file; `additions: 30000` still present |
| Patch present by size (compare files) | 300, 1,000, 2,000, 2,500, 2,999 lines: patch present. 3,000, 10,000, 20,000 lines: omitted |
| Patch present by bytes (2 KB lines) | 50 lines (100 KB): present. 75 lines (150 KB), 100, 150, 220, 300 lines: omitted. A single 800 KB line: omitted |
| Raw file content for a patch-less file | `contents/...?ref=` with `Accept: application/vnd.github.raw` returned all 30,000 lines |

Consequences:
- Per-file patch is omitted at >= 3,000 changed lines or roughly 100-150 KB of diff (threshold between 100,050 and 150,075 bytes found; not narrowed further). Handle `patch == null && changes > 0 && !binary` as "diff truncated".
- Fallback for a truncated file: fetch both blobs (`getFile` at base and head sha, raw media type) and diff locally. This works because the raw endpoint has no such limit (ran for the head side).
- Files beyond 3,000 cannot be listed through the API at all; for those, `prr` must show "N of M files shown" using `changedFiles`, and offer `git diff` via a local clone (plan 4.5 says "open on forge"; the forge also truncates, so say so).
- Whole-PR `.diff` is unusable above 300 files; always use the files list plus per-file patches.
- Plan wording "diff truncated, open on forge" needs the two cases: per-file patch missing, and file list capped at 3,000.

## G6 Org policy detection (risk 7), docs only, not run

- Classic PAT/OAuth token not SSO-authorized: 403 (or 404) with header `X-GitHub-SSO: required; url=https://github.com/orgs/ORG/sso?authorization_request=...` (URL valid 1 hour). Multi-org requests (including search) instead succeed but omit those orgs and set `X-GitHub-SSO: partial-results; organizations=ID1,ID2`.
- `X-GitHub-SSO` is in the CORS expose list of every response (seen in `Access-Control-Expose-Headers`), so check it on every response, including GraphQL.
- Fine-grained PAT: authorized to the org at creation; org may require approval: until approved the token only reads public resources of that org, so private repos look like 404 "Not Found" (not documented as a distinct error).
- Org restricting classic PATs: classic tokens cannot access the org's private resources; docs give no error code.
- 404 on existing private repo is generic. Docs list checks for it: permissions, resource owner match, private repo access, expiry. `X-Accepted-GitHub-Permissions` header names the permissions an endpoint needs.
- `prr doctor` plan: (1) `GET /user` for scopes (`X-OAuth-Scopes`); (2) per watched repo, a cheap `GET /repos/{o}/{r}`; on 403/404 read `X-GitHub-SSO` and `X-Accepted-GitHub-Permissions`, else report "repo not visible: token owner/approval/permissions"; (3) inspect `partial-results` on search.
- Re-check with a real SSO org and an approval-required org; the sandbox user has no such org here (not tested).

## G7 Viewed state (ran, sandbox PR #1)

File: `spikes/github-api/viewed.graphql` (operations `ViewedState`, `MarkViewed`, `UnmarkViewed`).

| Step | Result |
| --- | --- |
| initial | `viewerViewedState: UNVIEWED` for both files |
| `markFileAsViewed(pullRequestId, path: "src/f1.txt")` | returned PR with `src/f1.txt: VIEWED` |
| re-read via query | `VIEWED` (persisted), cost 1 |
| `unmarkFileAsViewed` | `UNVIEWED` |
| mark with path not in PR | error `UNPROCESSABLE`: "Filepath must be part of pull request" |
| mark, then push a new commit changing that file | `DISMISSED` (other file stays `UNVIEWED`) |

Enum values seen: `UNVIEWED`, `VIEWED`, `DISMISSED`. Mutation takes the PR node `id` (get it from the detail query), not number. State is per user, and shows in the GitHub UI too.

Consequence: caps.viewedFiles = true works as planned; map `DISMISSED` to "changed since viewed" in the UI. Mutations have secondary cost 5. Fine-grained PAT permission for this mutation is unverified (G3).

## Plan changes suggested (for owner)

1. Plan 4.4: add Contents: write for merge; note one-token-per-org for fine-grained PATs.
2. Plan 4.5: replace "diff truncated" line with the G5 two cases; add "warn when search `issueCount` > 1000".
3. Risks 8, 19, 31: status can move from "unverified" to "measured" (8, 19) and "decided: hand-written reqwest" (31). Risk 7 and 9 remain open until re-checked with real tokens.
