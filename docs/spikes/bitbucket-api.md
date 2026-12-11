# Spike: Bitbucket Cloud API (M0, items B1-B7)

Date: 2026-12-08. No Bitbucket token was available. Evidence labels used below:

- **docs** = verified from official Atlassian documentation or the official swagger.
- **ran (anon)** = verified by running, unauthenticated, against the public repo `atlassian/aui` on `api.bitbucket.org`. Valid for that exact shape only.
- **unverified** = needs a real token (see "Re-check with a real token").

Nothing here is "verified by running" with a token.

## Summary

| id | question | answer (one line) | confidence |
| --- | --- | --- | --- |
| B1 | Basic-auth username for API token | Atlassian account email as username, API token as password (docs). `Authorization: Bearer <token>` with no email is also documented | High (docs) |
| B1 | Token expiry | Required at creation, 1-365 days, default 1 year. No documented way to read expiry afterwards (UI only) | Medium (docs); API read unverified |
| B1 | Scopes prr needs | `read:user`, `read:workspace`, `read:repository`, `read:pullrequest`, `write:pullrequest` (all `...:bitbucket`). Matches plan 4.4 | Medium (docs, one conflict on comment scope) |
| B1 | App password end | Creation off 2025-09-09; all stop 2026-06-09. Already past | High (docs) |
| B2 | `q=reviewers.uuid=...` on repo PR list | Works. `reviewers.account_id` works too | High (ran anon) |
| B2 | Cross-repo "I am reviewer" feed | None. Only `/workspaces/{ws}/pullrequests/{user}` = PRs authored by user, across the workspace | High (docs + ran anon) |
| B3 | File-level comment | Schema allows `inline` with only `path`; UI has it. API create unverified | Low |
| B3 | Outdated flag | No `outdated` field in swagger or in ~130 observed comments | Medium (ran anon) |
| B3 | Reopen declined PR | No endpoint. Feature request closed "Won't Fix" | High |
| B3 | Update branch | No endpoint in swagger | Medium |
| B3 | Tasks API | Full CRUD on `/pullrequests/{id}/tasks`; GET shape seen | High |
| B3 | Pending comments | `pending` boolean exists on comments and tasks; no public batch-submit endpoint found | Medium |
| B3 | Comment resolve | `POST/DELETE .../comments/{id}/resolve`; `resolution` object on comment | Medium (docs) |
| B4 | 1,000 req/h | Docs: "1,000 to 10,000" for `/2.0/repositories/*`. Personal token = 1,000 flat; scaling needs 100+ paid users plus workspace/repo/Forge tokens | High (docs) |
| B4 | Raw file 5,000/h | Yes, authenticated "raw file requests" (mapping to `/src/` unverified) | Medium |
| B4 | Headers | Docs: `X-RateLimit-Limit`, `-Resource`, `-NearLimit`. No remaining/reset header. None seen on anon calls | High |
| B4 | 429 | Anon 429 seen: text body, no `Retry-After`, no `X-RateLimit-*`. Authenticated shape unverified | High for anon only (ran anon) |
| B5 | Spec format | Two files: Swagger 2.0 (0.9 MB) and OpenAPI 3.0.0 (1.4 MB), both API version 2.0, 173 paths, 297 operations | High |
| B5 | Generator works? | progenitor 0.17.1 fails on the 3.0 file (missing operationIds, duplicate `Link` types). Recommend hand-written structs | High (ran) |
| B6 | Diff limits | No pagination on `/diff`; HTTP 555 on timeout. Diffstat is paginated. No size number documented | Medium |
| B7 | `fields=` and `pagelen` | `fields` works as documented. PR list max `pagelen` is **50** (not 100) | High (ran anon) |

Four things the plan must change (details per item):

1. PR list `pagelen` max is 50, not 100 (B7).
2. Reviewer filter works per repo, so the inbox is a per-repo fan-out. No shortcut (B2).
3. Scaled rate limits do not apply to personal API tokens (B4).
4. Token expiry cannot be read from the API as far as documented (B1). See QUESTION in the report.

---

## B1 Auth

Sources:
- https://developer.atlassian.com/cloud/bitbucket/rest/intro/ (section "API tokens"; page is JS-rendered, text is in the HTML)
- https://support.atlassian.com/bitbucket-cloud/docs/using-api-tokens/
- https://support.atlassian.com/bitbucket-cloud/docs/create-an-api-token/
- https://support.atlassian.com/atlassian-account/docs/manage-api-tokens-for-your-atlassian-account/
- https://support.atlassian.com/bitbucket-cloud/docs/api-token-permissions/
- https://support.atlassian.com/bitbucket-cloud/docs/access-tokens/
- https://support.atlassian.com/bitbucket-cloud/docs/workspace-access-token-permissions/
- https://www.atlassian.com/blog/bitbucket/bitbucket-cloud-transitions-to-api-tokens-enhancing-security-with-app-password-deprecation
- https://dac-static.atlassian.com/cloud/bitbucket/swagger.v3.json (`x-atlassian-oauth2-scopes` per operation)

Quotes:
- "To authenticate with an API token, use Basic HTTP Authentication as per RFC-2617, where the username is your Atlassian email and password is the API token." (intro)
- Using-api-tokens page: for Git use the Bitbucket username (or static `x-token-auth`); for REST "Use your Atlassian account email with the API token as the password"; "Bearer authentication (`Authorization: Bearer {api_token}`) doesn't require the email."
- "API token require an expiry date at creation, with a maximum duration of 1 year." (intro)
- "Token expiration is 1 to 365 days." / "By default we set tokens to expire in one year." (Atlassian account page)
- "API tokens created to access Bitbucket APIs or perform Git commands must have scopes." / "The token is only displayed once and can't be retrieved later."
- "Unlike OAuth 2.0 scopes, Forge app and API token scopes do not implicitly grant access to other scopes" (intro)
- "Integrations with app passwords will stop working entirely on June 9, 2026." (Atlassian blog); creation disabled September 9th 2025.

Result:

| Topic | Finding |
| --- | --- |
| Username | Atlassian email (REST). Not the Bitbucket username. Bitbucket username is for Git only |
| Bearer | `Authorization: Bearer <token>` is documented as not needing the email. Unverified with a real token. If it works, setup needs only the token |
| Token types | (a) personal API token with scopes: acts as the user, right for prr. (b) repository access token: any plan, bot identity. (c) project/workspace access token: **Premium only**, bot identity. Bot tokens cannot approve "as me" |
| Scope names for prr | See table below |
| Token expiry | 1-365 days, default 1 year, chosen at creation |
| Read expiry | Not documented for personal API tokens (UI at id.atlassian.com only). **unverified** whether any endpoint or header shows it |
| App password end | Creation disabled 2025-09-09. All stop 2026-06-09 (blog). Already past on 2026-12-08. A community mention of 2026-07-28 stays unverified and is moot |
| Swagger `securitySchemes.basic` text | Still says "available only with username and app password". Stale, ignore |

Scopes per operation (from `x-atlassian-oauth2-scopes` in the 3.0 swagger):

| prr action | Method + path | Scopes in swagger |
| --- | --- | --- |
| whoami | GET `/user` | `read:user:bitbucket` |
| list workspaces | GET `/user/workspaces` | `read:workspace:bitbucket` |
| list repos | GET `/repositories/{ws}` | `read:repository:bitbucket` |
| list/get PR, comments, tasks, statuses, activity, commits | GET `/repositories/{ws}/{repo}/pullrequests...` | `read:pullrequest:bitbucket` |
| diff/diffstat/patch (PR and repo spec) | GET `.../pullrequests/{id}/diff`, `.../diff/{spec}` | PR form `read:pullrequest`; repo form `read:repository` (PR form redirects to repo form, so both) |
| file content | GET `.../src/{commit}/{path}` | `read:repository:bitbucket` |
| post/edit/delete comment, resolve, tasks | POST/PUT/DELETE `.../comments...`, `.../tasks...` | `read:pullrequest:bitbucket` only |
| approve, request-changes, decline, merge, edit PR, create PR | POST `.../approve`, `/request-changes`, `/decline`, `/merge`; PUT PR | `read:pullrequest` + `write:pullrequest` |
| un-approve, withdraw request-changes | DELETE `.../approve`, `.../request-changes` | `write:pullrequest:bitbucket` |

**Conflict to resolve with a token:** the swagger and the API-token-permissions page say `read:pullrequest` allows commenting ("Viewing pull requests and commenting on them"). The workspace-token page says Write "provides access to create, comment, approve...". Create the token with both read and write anyway; test whether a read-only token can comment.

Consequence for plan:
- Plan 4.4 scope list is correct and complete for the actions above. No pipeline scope needed: PR build statuses are `GET .../pullrequests/{id}/statuses` (`read:pullrequest`).
- Add to 4.4: max token life 1 year; Bearer option; app password end date is already past (reword "stopped 2026-06-09").
- "Show expiry, warn 14 days before" (plan 4.4) needs a source for the date. See QUESTION.
- Risk 1 can drop to "Basic format documented, scopes documented, needs one token run".

---

## B2 Reviewer filter and cross-repo feeds

Sources:
- https://developer.atlassian.com/cloud/bitbucket/rest/intro/ ("Filter and sort API objects")
- https://developer.atlassian.com/cloud/bitbucket/bitbucket-api-changes-gdpr
- https://jira.atlassian.com/browse/BCLOUD-21950
- https://jira.atlassian.com/browse/BCLOUD-23659
- Swagger: `/workspaces/{workspace}/pullrequests/{selected_user}`
- ran (anon): `GET https://api.bitbucket.org/2.0/repositories/atlassian/aui/pullrequests` with `q=` variants, 2026-12-08

Quotes:
- Official example: `source.repository.full_name != "main/repo" AND state = "OPEN" AND reviewers.nickname = "evzijst" AND destination.branch.name = "master"` (intro).
- "Note that filtering and querying by username has been deprecated" (intro). GDPR page: "you can query against the existing `account_id` and `uuid` fields."
- Swagger, workspace endpoint: "Returns all workspace pull requests authored by the specified user."
- BCLOUD-21950 "View all PR's where a specific username is a reviewer": status Gathering Interest, 28 votes, updated 2025-10-27.

Result (ran anon):

| Query on repo PR list | Result |
| --- | --- |
| `q=reviewers.uuid="{2c58fd4f-...}"` (real reviewer) | 200, size 1005 of 4511 merged PRs |
| `q=reviewers.uuid="{b8ceb65c-...}"` (other real reviewer) | 200, size 381 |
| `q=reviewers.account_id="5c355119b393bf4ce9561ec3"` (same user as first, from the PR's `reviewers[].account_id`) | 200, size 1005, same PR ids as the uuid query |
| `q=reviewers.account_id="712020:55b7c8c6-..."` (new-style id with colon) | 200, size 381 |
| fake uuid / fake nickname | 200, size 0, no error |
| `q=reviewers.account_id="..." AND updated_on > 2026-11-01T00:00:00Z`, `sort=-updated_on`, `state=OPEN`+`state=MERGED` | 200, size 72, filters combine |
| `GET /workspaces/atlassian/pullrequests/{uuid-url-encoded}?fields=...` (anon) | 200, `size` 5, PRs from several repos |

- Values must be quoted. UUID keeps its braces. `curl --data-urlencode` handles encoding.
- The reviewers list is **not in the list response by default** (observed: no `reviewers` or `participants` key). It appears when asked: `fields=values.reviewers.uuid` returned it. The filter works without requesting the field.
- `GET /pullrequests/{id}` returns `reviewers` and `participants` (role `REVIEWER`/`PARTICIPANT`, `approved`, `state`: `approved|changes_requested|null`). Seen on PR 5647.
- No `/workspaces/{ws}/pullrequests` without user, no search endpoint, no reviewer feed (swagger has no such path; only `/repositories/{ws}/{repo}/pullrequests/activity` per repo).
- Drafts: BCLOUD-23659 (closed, Fixed 2025-04-15) says the list excluded drafts and gives `q=state="OPEN" AND (draft=true OR draft=false)`. Whether the default still excludes drafts is **unverified**.

Consequence for plan:
- "Review requested of me" = per-repo call with `q=reviewers.account_id="<me>"` (or uuid). Use `GET /user` once to get both ids. Confirms plan 4.5 fan-out and settles risk 2: the `q` filter works, no client-side filtering needed.
- "Authored by me" = one call per workspace: `/workspaces/{ws}/pullrequests/{me}`.
- Cost: the reviewer inbox costs 1 call per watched repo per poll. At 1,000 req/h and a 120 s poll, 30 polls/h means about 33 repos before detail calls get nothing. Plan 4.5 already says round-robin and adaptive; add a hard cap on repos polled per cycle and tell the user.
- Always pass `fields=` with `values.reviewers.account_id` if the UI needs the reviewer list in the inbox.
- Add draft handling to the list query (re-check).

---

## B3 Feature checks (risk 5)

Sources:
- Swagger 3.0 `components.schemas.comment`, `pullrequest_comment`, `comment_resolution`, `pullrequest_task_create`, `task`, `participant`, and the `paths` list (no `rebase`/`sync`/`update-branch`/`reopen` path)
- https://support.atlassian.com/bitbucket-cloud/docs/review-code-in-a-pull-request/
- https://jira.atlassian.com/browse/BCLOUD-4954
- ran (anon): comments of PRs 1, 5557, 5628, 5630, 5647 of `atlassian/aui` (about 130 comments), tasks and statuses of 5647

| Feature | Evidence | caps value now |
| --- | --- | --- |
| **File-level comment** | Swagger `inline` has `path` required, `from`/`to`/`start_*` optional. UI: "To comment on an entire file, select the Add comment button on the right side of the file's header". Observed `inline` shapes: `{to}` only, `{from}` only, `{from,to}`; all with `path`. No path-only comment in the sample. Whether POST accepts `inline:{path}` alone: **unverified** | `fileComments`: pending, test with token |
| **Outdated flag** | Docs: "When the content of a line gets removed, the comment becomes outdated... labeled as such within the comments list" (UI). No `outdated` key in swagger or in ~130 observed comments (keys: content, created_on, deleted, id, inline, links, parent, pending, pullrequest, type, updated_on, user). `links.code.href` points at the diff for the commit range where the comment was made (observed). Inference only: prr can compare that range to the current head to mark "anchored to older commit". Not verified | `outdated` from API: false. Local inference possible |
| **Reopen declined PR** | No reopen endpoint. PUT PR: "Only open pull requests can be mutated". PR `state` enum `OPEN, MERGED, DECLINED, SUPERSEDED`. BCLOUD-4954 "Ability to reopen a declined pull request": Closed, Won't Fix (2025-05-15) | `reopen`: false |
| **Update branch** | No path with rebase, sync, update-branch or similar. Docs page does not mention it. Merge supports strategies and merge queue (202 + `merge/task-status/{id}`) | `updateBranch`: false (UI-only feature may exist, not in API) |
| **Tasks** | `GET/POST /pullrequests/{id}/tasks`, `GET/PUT/DELETE .../tasks/{task_id}`. Create body: `content.raw` (required), `comment`, `pending`. Observed task keys: comment, content, created_on, creator, id, links, pending, resolved_by, resolved_on, state (`UNRESOLVED`), updated_on. Scope `read:pullrequest`. `task_count` on PR | `tasks`: true |
| **Pending (draft) comments** | `pending` boolean on `pullrequest_comment` and task create; observed `pending:false` on every comment. UI has "Start review / Finish review" batching. No public submit endpoint found; a community thread names an internal endpoint (not supported). Secondary source says pending comments are visible only to their author through the API (not verified) | `pendingReview`: false. Keep local drafts (decision 5) |
| **Comment resolve** | `POST/DELETE .../comments/{id}/resolve`, `resolution` object (`type`, `user`, `created_on`). Observed `resolution` null/absent on unresolved comments. Scope `read:pullrequest` | `resolveThread`: true (confirm POST response) |
| **Request changes** | `POST/DELETE .../request-changes`; participant `state: changes_requested`. Needed for decisions 11/24 | true |
| **Suggestions** | Not in swagger (risk 6 stands) | false |

Consequence for plan:
- Plan caps `reopen` and `updateBranch` can be set false now, not "unverified". `tasks` true. Risks 4 and 6 stand. Risk 5 reduces to two token checks: path-only inline comment, and any outdated indicator.
- Thread model (`Thread.outdated`, `originalLine`): on Bitbucket fill `outdated` locally or leave null.

---

## B4 Rate limits

Sources:
- https://support.atlassian.com/bitbucket-cloud/docs/api-request-limits/
- ran (anon): response headers of 200 and 429 responses from `api.bitbucket.org`, 2026-12-08

Quotes:
- "Rate limits are divided into a one-hour rolling window." Authenticated calls are measured against the user ID; unauthenticated against the IP.
- Anonymous: "60 requests per hour". Raw file requests, authenticated: 5,000 per hour. Archive files: 1,500 per hour. Webhook data 1,000 per hour.
- Repository data `/2.0/repositories/*`: "1,000 to 10,000 per hour", "Scaled rate limits apply."
- Scaled: needs a Standard or Premium plan, 100 or more paid users, and workspace, project or repository access tokens (or Forge `asApp`). "an additional 10 API requests per hour per paid user", capped at 10,000. Example 500 seats = 5,000.
- Headers: `X-RateLimit-Limit` ("total number of requests permitted per hour"), `X-RateLimit-Resource`, `X-RateLimit-NearLimit` (true when less than 20% remains).
- "...are not considered part of the API and are subject to change (possibly dynamically)."
- The page does not describe 429 behaviour or `Retry-After`.

Result:
- Personal API token = 1,000 req/h on the repositories bucket, **no scaling** (scaling is for bot/Forge tokens). Plan 4.5 number is right for prr's default auth.
- No "remaining" or "reset" header is documented. Only limit and a 20% near-limit flag. prr must count its own calls (plan 4.5 already says so) and use `X-RateLimit-NearLimit` as a brake.
- 200 responses (anon) carry no `X-RateLimit-*` headers. Seen instead: `x-accepted-oauth-scopes: pullrequest`, `x-request-count`, `x-credential-type: unauthenticated_identity`, and `cache-control: max-age=900` (**check this on authed calls**: a 15-minute cache hint could make polling return stale data; send `Cache-Control: no-cache` if so).
- 429 (anon, after about 50-60 requests in a few minutes, redirects included): `HTTP/2 429`, `content-type: text/plain`, `cache-control: no-cache, no-store`, body `Rate limit for this resource has been exceeded`. No `Retry-After`, no `X-RateLimit-*`. It is not JSON. This shape was seen **only on unauthenticated calls**; the authenticated 429 shape is **unverified** (re-check item 20). The client must accept a 429 with or without a JSON body and with or without `Retry-After`.
- The PR `/diff` and `/diffstat` URLs answer 302 to the repo-level URL. Whether the redirect counts as 2 requests is **unverified**; assume 2 and call the repo-level URL directly after the first resolve.
- "Raw file requests" = 5,000/h. Which URL shape counts (`/2.0/.../src/...` or `bitbucket.org/.../raw/...`) is **unverified**.

Consequence for plan:
- Plan 4.5 holds. Add: local token bucket sized 1,000/h minus a safety margin; on 429 honour `Retry-After` if present, else assume the window is rolling and back off in minutes, not seconds; do not assume the 429 body is JSON (anon calls returned plain text; the authenticated shape is unverified).
- Workspace/repo tokens with scaling are a later option (Premium for workspace tokens, 100+ paid users).
- Risk 3 stays Medium.

---

## B5 Typed Rust client

Sources:
- https://api.bitbucket.org/swagger.json (Swagger 2.0, 893,564 bytes)
- https://dac-static.atlassian.com/cloud/bitbucket/swagger.v3.json (OpenAPI 3.0.0, 1,386,968 bytes)
- ran: `cargo install cargo-progenitor` (v0.17.1, installed under the scratchpad, no system packages), then `cargo progenitor -i <spec>`

Facts:

| | swagger.json | swagger.v3.json |
| --- | --- | --- |
| Format | Swagger 2.0 | OpenAPI 3.0.0 |
| `info.version` | 2.0 | 2.0 |
| Paths / operations / schemas | 173 / 297 / 206 | 173 / 297 / 206 |
| Per-operation scopes | no | yes (`x-atlassian-oauth2-scopes`) |
| `allOf` uses | many | 119 |

Generator run on the 3.0 file:
1. First run: `Error: unexpected or unhandled format in the OpenAPI document path /addon is missing operation ID`. 183 of 297 operations have no `operationId`.
2. Second run with synthetic operation ids injected (via `jq`, in memory only): `Error: type error the types with ids 120 and 243 are both named Link`. The spec has 65 inline objects titled "Link".
3. Stopped there. Fixing needs a spec patch step (operation ids, title de-duplication) kept in the build.

Other problems for a typed client:
- Schemas are stricter than reality. Example: `inline.from` has `minimum: 1` and no null, but real comments return `"from": null`. `resolution` is absent or null. A generated strict model would fail on real data.
- The swagger lacks parameters that exist: PR list documents only `state`; `q`, `sort`, `pagelen`, `fields` are missing. `diffstat` has `pagelen`/`next` only in generic form.
- prr needs about 25 operations (list below), not 297.

Needed operations (about 25): GET `/user`, `/user/workspaces`, `/repositories/{ws}`, PR list (repo), `/workspaces/{ws}/pullrequests/{user}`, PR get, PR diffstat, PR diff, PR comments (GET/POST/PUT/DELETE), comment resolve (POST/DELETE), PR tasks (GET/POST/PUT), PR statuses, PR commits, PR activity, approve (POST/DELETE), request-changes (POST/DELETE), decline, merge (+ task-status), PR PUT, src file, mergeability checks, conflicts.

**Recommendation: hand-written structs and a thin `reqwest` wrapper** (plan risk 31 already leans there). Use all-`Option` fields, `#[serde(default)]`, a `Page<T>` with `next`. Use the swagger only as a field reference. Keep recorded fixtures from the re-check run. Generated: not worth the patch pipeline, and strict generated types would break on null fields.

---

## B6 Diff limits

Sources:
- Swagger descriptions for `GET /repositories/{ws}/{repo}/diff/{spec}` and `.../diffstat/{spec}`, and PR-level `diff`/`diffstat`
- ran (anon): PR diffstat redirect and one diffstat page

Quotes (swagger, status 555 on `/diff`): "Since this endpoint does not employ any form of pagination, but instead returns the diff as a single document, it can run into trouble on very large diffs. If Bitbucket times out in cases like these, a 555 status code is returned." Diffstat: "555: If generating the diffstat timed out."

Result:
- `/diff` is one document, not paged, errors with **HTTP 555** on timeout. No byte or file-count limit documented. No truncation marker documented.
- Params: `context`, `path` (repeatable, per-file diff), `ignore_whitespace`, `binary`, `renames`, `topic` (default true = three-dot), `merge` (deprecated).
- Diffstat is JSON, one record per path (`status`, `lines_added`, `lines_removed`, `old`, `new`, `type`), with the standard paged wrapper (`pagelen`, `next`). Seen: `size`, `pagelen`, `next: null`.
- Max diffstat `pagelen`: **unverified**. The anon test PR had one file, so `pagelen` 500/501/1000 all echoed back without an error and proved nothing.
- PR URLs `GET /pullrequests/{id}/diff` and `/diffstat` answer 302 to `/repositories/{ws}/{repo}/diff(stat)/{src_hash}%0D{dest_hash}?from_pullrequest_id=ID&topic=true&exclude_files=...`. The `%0D` is a carriage return inside the spec string. A client must follow the redirect with the `Location` value as is.
- The `/diff` call itself got HTTP 429 (my anon budget ran out), so no diff was fetched. Diff body size and content-type: **unverified**.

Consequence for plan:
- Plan 4.5 "if the forge truncates, show 'diff truncated'" is wrong for Bitbucket. Failure is a 555 on the whole diff, not truncation. Strategy: call diffstat first (paged), then fetch per file with `?path=` (one call per file, costs budget), and on 555 per file show "diff too large, open on forge". Risk 19: set to "555 on timeout, no size limit documented".
- For huge PRs, per-file fetching is expensive against 1,000 req/h. Fetch lazily when the file is opened.

---

## B7 `fields=` and pagination

Sources:
- https://developer.atlassian.com/cloud/bitbucket/rest/intro/ ("Pagination", "Partial responses")
- ran (anon): `atlassian/aui` PR list, comments, tasks, statuses

Quotes:
- "Globally, the minimum length is 10 and the maximum is 100. Some APIs may specify a different default." (intro) Swagger: "The default value is 10 with 100 being the maximum allowed value. Individual APIs may enforce different values."
- "Lack of a next link in the response indicates the end of the collection." Clients must not build page URLs.
- `fields` modes: removal (`-links`), additive (`+reviewers`), allow-list (`owner.display_name`). Comma separated, the parameter is not repeated. "the `+` must be URL encoded as `%2B`". `*` wildcard: `-links.*`, `-*,+foo,+bar`. "To discover any additional fields... `fields=*` can be used."
- Doc: reviewers and participants "are included from the self URL, but not from the /pullrequests collections resource".

Result (ran anon):

| Endpoint | Max `pagelen` observed |
| --- | --- |
| `/repositories/{ws}/{repo}/pullrequests` | **50** (51 and 100 give HTTP 400 `{"type":"error","error":{"message":"Invalid pagelen"}}`) |
| `.../pullrequests/{id}/comments` | 100 (101 gives 400) |
| `.../tasks` | accepted 101 (no error); max not found |
| `.../statuses` | 100 accepted; 101 not tested |
| `.../diffstat` | unverified (see B6) |

- Trim effect on PR list, 50 PRs: 434,098 bytes default vs 17,276 bytes with `fields=next,values.id,values.updated_on,values.state,values.draft,values.title,values.author.account_id,values.source.commit.hash,values.destination.commit.hash`. About 25x smaller.
- PR list responses include `size` (total) and `next`; `page` and `previous` not relied on.
- `sort=-updated_on` works with `q=updated_on > <ISO datetime>` (`Z` suffix accepted). Only one sort key.
- Comments: PR 1 had 79 comments, returned in one page at `pagelen=100`. Order is oldest first (by id).
- Observed `x-accepted-oauth-scopes` header exists on responses.

Consequence for plan:
- Plan 4.5 Bitbucket inbox query: set `pagelen=50` (not 100). Keep `fields=` allow-list, and add `values.reviewers.account_id` when needed.
- Page size per endpoint is a table in the adapter, with a 400 "Invalid pagelen" fallback to 50.
- Comments: one call per 100 comments.

---

## Re-check with a real token

### Create the token

Atlassian account > Security > API tokens > Create API token with scopes > app "Bitbucket". Expiry: any (record the date you chose). Scopes, exactly:

- `read:user:bitbucket`
- `read:workspace:bitbucket`
- `read:repository:bitbucket`
- `read:pullrequest:bitbucket`
- `write:pullrequest:bitbucket`

Auth to test: `curl -u <atlassian-email>:<token>`, and separately `-H "Authorization: Bearer <token>"`.

Second run: a token with `read:*` only (no `write:pullrequest`) to settle the commenting-scope conflict (B1).

### Test data the workspace needs

- Two or more repos, with the token user as reviewer on an open PR in at least two of them, and a third repo where the user is not reviewer.
- One open PR where the token user is **author**.
- One open **draft** PR.
- One **declined** PR.
- One PR with inline comments (single-line, multi-line, on the old side) and one comment on a line that was then changed by a new commit (to see any outdated signal).
- One **file-level** comment made in the UI (button in the file header).
- One resolved and one unresolved comment thread.
- One PR with a task (on a comment) and one PR-level task.
- One PR with a pipeline or build status.
- One PR with 100+ comments and one with 100+ changed files, if possible; otherwise a very large single-file diff.
- A started but unsubmitted review (pending comments) on a PR, made in the UI, by the token user.
- A second user who can comment, for the "pending visible only to author" check.

### Calls to run (record status, headers, body shape; save as fixtures)

| # | Method + path | Checks |
| --- | --- | --- |
| 1 | GET `/user` | email+token Basic works; Bearer works; get `uuid`, `account_id`; list response headers incl. `X-RateLimit-*`, `cache-control`, `x-oauth-scopes` |
| 2 | GET `/user/workspaces` | scope `read:workspace` |
| 3 | GET `/repositories/{ws}?pagelen=100` | scope, max pagelen |
| 4 | GET `/repositories/{ws}/{repo}/pullrequests?state=OPEN&q=reviewers.account_id="<me>"&pagelen=50&fields=...` and the `uuid` variant | B2 with a real user; compare with the unfiltered list |
| 5 | Same list without `state`, and with `q=state="OPEN" AND (draft=true OR draft=false)` | whether drafts are in the default list |
| 6 | GET `/workspaces/{ws}/pullrequests/{account_id}` and with `{uuid}` | which id form works; `q=` support; pagelen max |
| 7 | GET `.../pullrequests/{id}` | `reviewers`, `participants`, `draft`, `task_count`, `comment_count` |
| 8 | GET `.../pullrequests/{id}/comments?pagelen=100` (and `101`) | `inline` shapes, any `outdated`, `resolution`, `pending`; file-level comment shape |
| 9 | POST `.../pullrequests/{id}/comments` body `{"content":{"raw":"prr spike"},"inline":{"path":"<file>"}}` | file-level create; then DELETE the comment |
| 10 | POST same with `"pending":true` | whether pending is accepted; GET as author and as second user; DELETE |
| 11 | POST `.../comments/{id}/resolve`, then DELETE same | resolve; response shape |
| 12 | GET/POST/PUT/DELETE `.../tasks` | create with and without `comment`; resolve via PUT `state` |
| 13 | GET `.../pullrequests/{id}/statuses`, `/mergeability/checks`, `/conflicts`, `/commits`, `/activity` | shapes, scopes |
| 14 | GET `.../pullrequests/{id}/diffstat?pagelen=500`, then `pagelen=501`, `1000` | max `pagelen`; paging on the 100+ files PR |
| 15 | GET `.../pullrequests/{id}/diff`, then `?path=<file>`, then repo-level `.../diff/{spec}` | content type; redirect cost; 555 on the huge PR; truncation |
| 16 | GET `.../src/{commit}/{path}` | scope; whether it counts toward the 5,000 raw-file bucket |
| 17 | POST `.../approve`, DELETE `.../approve`; POST `.../request-changes`, DELETE | write scope; participant `state` |
| 18 | PUT `.../pullrequests/{id}` on a declined PR with `{"state":"OPEN"}` and on an open PR with `{"title":...}` | confirm no reopen |
| 19 | POST `.../decline` on a throwaway PR | response shape (then create a new PR; no reopen) |
| 20 | Loop GET `/user` until 429 (token bucket test, on a throwaway token) | 429 body, `Retry-After`, `X-RateLimit-*`, rolling window length |
| 21 | Any call with a read-only token, then `POST comments` | commenting scope conflict |
| 22 | Look for expiry: response headers on call 1, `GET /user`, and the token page | whether prr can read expiry at all |

### Outputs to bring back

- Fixture JSON for calls 4, 7, 8, 12, 14, 15 (public data replaced by throwaway data).
- Updated caps for `fileComments`, `pendingReview`, `outdated`, `resolveThread`, `reopen`, `updateBranch`.
- Max `pagelen` table (B7) and the diffstat max (B6).
- Whether any expiry source exists (B1).

---

## M6b live check: per-author PR call (2026-12-11, anonymous)

Task 1 of M6b (decision 162). Run **without a token** (no Bitbucket credentials on the machine; a token was not given). Workspace `atlassian`, public repos with real open PRs. Call: `GET /2.0/workspaces/atlassian/pullrequests/{author}?state=OPEN&pagelen=50`.

| Author form | Result |
| --- | --- |
| UUID with braces, URL-encoded (`%7B...%7D`) | 200, size 8 (Simon H.), size 513 (Renovate bot) |
| UUID without braces | 404 `No user with username "..."` |
| `account_id` new style (`712020:...`, raw or `%3A`-encoded) | 200, same result as UUID |
| `account_id` old style (`5d5355e8...`) | 200, same as UUID |
| `nickname` without spaces (`psre-renovate-bot`) | 200, same as UUID |
| `nickname` with a space / display name | 404 |
| unknown UUID or id | 404 `No user with username` (not an empty 200) |
| unknown workspace | 404 |

- Pagination: standard `{pagelen, size, page, next, values}`. `pagelen=50` is the max (`pagelen=100` gives 400 `Invalid pagelen`).
- Only `state=OPEN` returned with the filter; default without `state` also gave only OPEN. `q=draft=true` works on this call.
- **Drafts are included by default** (6 of 8 PRs of one author had `draft: true`).
- PRs come from many repos: `destination.repository.full_name` per PR (21 repos for the bot).
- Fields per PR by default: `id, title, state, draft, author{uuid, account_id, nickname, display_name}, created_on, updated_on, source, destination, comment_count, task_count, links, ...`. **No `reviewers` or `participants`** by default; they come back when asked with `fields=values.reviewers.account_id,values.participants.role`.
- Use UUID with braces (URL-encoded) or `account_id` as the path id; never display name.

**Not verified (needs a real token, after all milestones, decision 107):**
- Whether PRs in repos the token user cannot see are left out, or the call returns 403 for the whole author.
- Which token scopes the call needs (expected `read:pullrequest:bitbucket`), and 401/403 shapes.
- The code must treat a 401/403/404 for one person as "skip this person this round" and never fail the inbox; drop PRs whose repo is not readable.
