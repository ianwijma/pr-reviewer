import type { AccountView } from "../generated/AccountView";
import type { AppState } from "../generated/AppState";
import type { DiffRangeKind } from "../generated/DiffRangeKind";
import type { FileContent } from "../generated/FileContent";
import type { FileDiff } from "../generated/FileDiff";
import type { FilesResponse } from "../generated/FilesResponse";
import type { Forge } from "../generated/Forge";
import type { InboxResponse } from "../generated/InboxResponse";
import type { LocalUpdate } from "../generated/LocalUpdate";
import type { MetricEventIn } from "../generated/MetricEventIn";
import type { PrDetail } from "../generated/PrDetail";
import type { RepoGroup } from "../generated/RepoGroup";
import type { RepoPage } from "../generated/RepoPage";
import type { Settings } from "../generated/Settings";
import type { ThemeList } from "../generated/ThemeList";
import type { TokenTestResult } from "../generated/TokenTestResult";
import type { ViewedState } from "../generated/ViewedState";
import type { WatchedRepoView } from "../generated/WatchedRepoView";

/** Answer of PUT /api/prs/:key/viewed (spec 5.5; the spec names no type). */
export interface ViewedResponse {
  path: string;
  viewed: ViewedState;
}

/**
 * Body of PUT /api/watched-repos (the spec names no type). Replaces the whole watched set,
 * all forges at once; `owner` is the GitHub owner or the Bitbucket workspace slug.
 */
export interface WatchedReposBody {
  repos: Array<{ forge: Forge; owner: string; name: string }>;
}

/** Body of POST /api/accounts/bitbucket and /api/accounts/bitbucket/test (spec 5.3). Never echoed back. */
export interface BitbucketCredentials {
  email: string;
  token: string;
}

/**
 * Answer of POST /api/accounts/bitbucket/test: the generated TokenTestResult, where `login` is the
 * Bitbucket nickname, `displayName` the display name and `workspaces` the workspaces found.
 * A failure is an error answer whose message names the failing call.
 */
export type BitbucketTestResult = TokenTestResult;

/** Any non-2xx answer, or a network failure (status 0). Never carries a token. */
export class ApiError extends Error {
  readonly status: number;
  readonly body: unknown;

  constructor(status: number, message: string, body?: unknown) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.body = body;
  }
}

/** A write refused with 409 because the PR got new commits since the UI loaded it. */
export function isHeadChanged(e: unknown): boolean {
  if (!(e instanceof ApiError) || e.status !== 409) return false;
  const body = e.body;
  return !!body && typeof body === "object" && (body as Record<string, unknown>).code === "headChanged";
}

/** A repo-page cursor the server no longer understands (400 `badCursor`): restart from page 1. */
export function isBadCursor(e: unknown): boolean {
  if (!(e instanceof ApiError) || e.status !== 400) return false;
  return !!e.body && typeof e.body === "object" && (e.body as Record<string, unknown>).code === "badCursor";
}

/** The forge refused to show a file's diff as too large (422 `diffTooLarge`). */
export function isDiffTooLarge(e: unknown): boolean {
  if (!(e instanceof ApiError) || e.status !== 422) return false;
  const code = e.body && typeof e.body === "object" ? (e.body as Record<string, unknown>).code : undefined;
  return code === undefined || code === "diffTooLarge" || code === "tooLarge";
}

function messageFrom(body: unknown, fallback: string): string {
  if (body && typeof body === "object") {
    const o = body as Record<string, unknown>;
    if (typeof o.message === "string") return o.message;
    if (typeof o.error === "string") return o.error;
  }
  return typeof body === "string" && body ? body : fallback;
}

export async function request<T>(method: string, path: string, body?: unknown, keepalive = false): Promise<T> {
  let res: Response;
  try {
    res = await fetch(path, {
      method,
      credentials: "include",
      headers: body === undefined ? { accept: "application/json" } : { accept: "application/json", "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
      ...(keepalive ? { keepalive: true } : {}),
    });
  } catch (e) {
    throw new ApiError(0, e instanceof Error ? e.message : "Network error");
  }
  const text = await res.text();
  let parsed: unknown = undefined;
  if (text) {
    try {
      parsed = JSON.parse(text);
    } catch {
      parsed = text;
    }
  }
  if (!res.ok) throw new ApiError(res.status, messageFrom(parsed, `HTTP ${res.status}`), parsed);
  return parsed as T;
}

export const api = {
  state: () => request<AppState>("GET", "/api/state"),
  testGithubToken: (token: string) => request<TokenTestResult>("POST", "/api/accounts/github/test", { token }),
  addGithubAccount: (token: string) => request<AccountView>("POST", "/api/accounts/github", { token }),
  testBitbucket: (c: BitbucketCredentials) => request<BitbucketTestResult>("POST", "/api/accounts/bitbucket/test", c),
  addBitbucketAccount: (c: BitbucketCredentials) => request<AccountView>("POST", "/api/accounts/bitbucket", c),
  removeAccount: (id: number) => request<void>("DELETE", `/api/accounts/${id}`),
  forgeRepos: (forge: Forge) => request<Array<RepoGroup>>("GET", `/api/forges/${forge}/repos`),
  /** One page of the repo picker; `cursor` is opaque (decision 215). */
  forgeReposPage: (forge: Forge, cursor: string | null, q: string) => {
    const params = new URLSearchParams();
    if (cursor) params.set("cursor", cursor);
    if (q) params.set("q", q);
    const qs = params.toString();
    return request<RepoPage>("GET", `/api/forges/${forge}/repos/page${qs ? `?${qs}` : ""}`);
  },
  watchedRepos: () => request<Array<WatchedRepoView>>("GET", "/api/watched-repos"),
  setWatchedRepos: (body: WatchedReposBody) => request<void>("PUT", "/api/watched-repos", body),
  /** `tags` narrows the inbox to PRs carrying all of them (repeated `?tag=`). */
  inbox: (tags: readonly string[] = []) =>
    request<InboxResponse>("GET", `/api/inbox${tags.length ? `?${tags.map((t) => `tag=${encodeURIComponent(t)}`).join("&")}` : ""}`),
  sync: () => request<void>("POST", "/api/sync"),
  updateLocal: (prKey: string, body: LocalUpdate) =>
    request<void>("PUT", `/api/prs/${encodeURIComponent(prKey)}/local`, body),
  settings: () => request<Settings>("GET", "/api/settings"),
  saveSettings: (settings: Settings) => request<Settings>("PUT", "/api/settings", settings),
  themes: () => request<ThemeList>("GET", "/api/themes"),
  pr: (prKey: string) => request<PrDetail>("GET", `/api/prs/${encodeURIComponent(prKey)}`),
  prFiles: (prKey: string, range: DiffRangeKind) =>
    request<FilesResponse>("GET", `/api/prs/${encodeURIComponent(prKey)}/files?range=${range}`),
  /** The patch of one file of a forge that lists files without patches (`FileDiff.lazy`). */
  /** With `from`, the two-commit diff `from..head` (the "since my review" range). */
  filePatch: (prKey: string, path: string, from?: string) =>
    request<FileDiff>(
      "GET",
      `/api/prs/${encodeURIComponent(prKey)}/files/patch?path=${encodeURIComponent(path)}${from ? `&from=${encodeURIComponent(from)}` : ""}`,
    ),
  fileContent: (prKey: string, path: string, sha: string) =>
    request<FileContent>(
      "GET",
      `/api/prs/${encodeURIComponent(prKey)}/file?path=${encodeURIComponent(path)}&sha=${encodeURIComponent(sha)}`,
    ),
  setViewed: (prKey: string, path: string, viewed: boolean) =>
    request<ViewedResponse>("PUT", `/api/prs/${encodeURIComponent(prKey)}/viewed`, { path, viewed }),
  /** `keepalive` lets the request outlive the page when it is sent while leaving. */
  postMetrics: (events: MetricEventIn[], keepalive = false) =>
    request<void>("POST", "/api/metrics/events", { events }, keepalive),
  shutdown: () => request<void>("POST", "/api/shutdown"),
};
