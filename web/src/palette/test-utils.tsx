import { QueryClient } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { render } from "@testing-library/react";
import { vi } from "vitest";
import { LiveStore } from "../api/events";
import { App } from "../App";
import type { AppState } from "../generated/AppState";
import type { Forge } from "../generated/Forge";
import type { InboxResponse } from "../generated/InboxResponse";
import type { PrSummary } from "../generated/PrSummary";
import type { RepoGroup } from "../generated/RepoGroup";
import type { RepoOption } from "../generated/RepoOption";
import type { ThemeList } from "../generated/ThemeList";
import { makeRouter } from "../router";
import { baseState, checkoutDefaults, FakeEventSource } from "../test/harness";

export const themeList: ThemeList = {
  userFolder: "/home/me/.config/prr/themes",
  themes: [
    { id: "aqua", name: "Aqua", builtin: true },
    { id: "gmail", name: "Gmail", builtin: true },
    { id: "linear", name: "Linear", builtin: true },
    { id: "raycast", name: "Raycast", builtin: true },
    { id: "user:twitch.css", name: "twitch", builtin: false, file: "twitch.css" },
  ],
};

export function pr(n: number, repo: string, title: string): PrSummary {
  const [owner, name] = repo.split("/");
  return {
    prKey: `github:github.com:${repo}#${n}`,
    ref: { forge: "github", host: "github.com", owner, repo: name, number: n },
    id: `PR_${n}`,
    url: `https://github.com/${repo}/pull/${n}`,
    repo,
    title,
    author: { login: "octo", isBot: false, avatarUrl: null },
    state: "open",
    draft: false,
    createdAt: "2026-12-01T00:00:00Z",
    updatedAt: "2026-12-02T00:00:00Z",
    headSha: "abc",
    baseSha: "def",
    additions: 1,
    deletions: 1,
    filesCount: 1,
    commentsCount: 0,
    ciState: "none",
    reviewDecision: "none",
    myState: "new",
    labels: [],
    localTags: [],
    watchedBy: [],
    externalContributor: false,
    sections: ["reviewRequested"],
  } as unknown as PrSummary;
}

export const inboxWithPrs: InboxResponse = {
  prs: [
    pr(4412, "acme/api", "Fix flaky retry loop"),
    pr(301, "acme/infra", "Reverse proxy timeout fix"),
    pr(2277, "acme/web", "Bump reviewdog to v0.20"),
  ],
  sectionCounts: { reviewRequested: 3 },
  repoCounts: { "acme/api": 1, "acme/infra": 1, "acme/web": 1 },
  budget: null,
  budgets: [],
  repoCaps: [],
  truncated: [],
};

export const repoGroups: RepoGroup[] = [
  { forge: "github", owner: "acme", repos: [{ owner: "acme", name: "api", private: true, suggested: true }, { owner: "acme", name: "docs", private: false, suggested: false }] },
];

export interface Rendered {
  calls: Array<{ method: string; path: string; body: unknown }>;
  utils: ReturnType<typeof render>;
}

/** Like renderApp, but also answers /api/themes, /api/github/repos and the inbox with data. */
export function renderWithData(
  opts: {
    path?: string;
    inbox?: InboxResponse;
    state?: AppState;
    watched?: Array<{ forge?: Forge; owner: string; name: string }>;
    /** GitHub repo pages for `/repos/page`, and the warnings of the first one. */
    repoPages?: RepoOption[][];
    repoWarnings?: string[];
    /** The GitHub repo page with this index fails once (502). */
    repoFailOnce?: number;
    /** The GitHub repo page with this index answers 400 badCursor once. */
    repoBadCursorOnce?: number;
    /** The full GitHub repo list (`/repos`) fails (502). */
    repoFullFails?: boolean;
    /** The full GitHub repo list (`/repos`) answers only after this many ms. */
    repoFullDelayMs?: number;
  } = {},
): Rendered {
  let repoFailed = false;
  let repoBadCursor = false;
  const calls: Rendered["calls"] = [];
  FakeEventSource.instances = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, path, body });
      let data: unknown = checkoutDefaults(method, path) ?? {};
      let status = 200;
      if (method === "POST" && path === "/api/accounts/bitbucket/test") {
        // The token "FAIL" stands for a failing call; any other token works.
        if ((body as { token?: string }).token === "FAIL") {
          status = 502;
          data = { message: "GET /user/workspaces failed: missing read:workspace:bitbucket" };
        } else data = { login: "ianw", displayName: "Ian W", tokenKind: "apiToken", scopesFound: [], missingScopes: [],warnings: [], workspaces: ["prr-sandbox"] };
      } else if (method === "GET" && path === "/api/state") data = opts.state ?? baseState;
      else if (method === "GET" && path === "/api/inbox") data = opts.inbox ?? inboxWithPrs;
      else if (method === "GET" && path === "/api/watched-repos") {
        const fromInbox = Object.keys((opts.inbox ?? inboxWithPrs).repoCounts).map((full) => {
          const [owner, name] = full.split("/");
          return { owner, name };
        });
        data = (opts.watched ?? fromInbox).map((r) => ({ forge: "github", ...r, enabled: true }));
      } else if (method === "GET" && path === "/api/themes") data = themeList;
      else if (method === "GET" && path === "/api/forges/github/repos") {
        if (opts.repoFullDelayMs) await new Promise((r) => setTimeout(r, opts.repoFullDelayMs));
        if (opts.repoFullFails) {
          status = 502;
          data = { message: "GitHub unreachable" };
        } else data = repoGroups;
      }
      else if (method === "GET" && path.startsWith("/api/forges/github/repos/page")) {
        // Optional pages (cursor `c<n>` = index n); default is one page with every repo.
        const cursor = new URL(path, "http://x").searchParams.get("cursor");
        const i = cursor ? Number(cursor.slice(1)) : 0;
        const pages = opts.repoPages ?? [repoGroups.flatMap((g) => g.repos)];
        if (opts.repoBadCursorOnce === i && !repoBadCursor) {
          repoBadCursor = true;
          status = 400;
          data = { error: "bad cursor", code: "badCursor" };
        } else if (opts.repoFailOnce === i && !repoFailed) {
          repoFailed = true;
          status = 502;
          data = { message: "GitHub unreachable" };
        } else data = { forge: "github", repos: pages[i] ?? [], nextCursor: i + 1 < pages.length ? `c${i + 1}` : null, warnings: i === 0 ? (opts.repoWarnings ?? []) : [] };
      }
      else if (method === "PUT" && path === "/api/settings") data = body;
      return new Response(JSON.stringify(data), { status, headers: { "content-type": "application/json" } });
    }),
  );
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = makeRouter(createMemoryHistory({ initialEntries: [opts.path ?? "/inbox"] }));
  const utils = render(<App router={router} queryClient={queryClient} live={new LiveStore()} />);
  return { calls, utils };
}
