import { QueryClient } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { render } from "@testing-library/react";
import { act } from "react";
import { vi } from "vitest";
import { LiveStore } from "../api/events";
import { App } from "../App";
import type { AppState } from "../generated/AppState";
import type { InboxResponse } from "../generated/InboxResponse";
import type { ServerEvent } from "../generated/ServerEvent";
import type { Settings } from "../generated/Settings";
import { makeRouter } from "../router";

/** The server defaults of `settings.ai`. */
export const baseAi: Settings["ai"] = {
  engine: "claude-code",
  models: {},
  maxConcurrent: 2,
  handOver: false,
  verify: true,
  claudeStrictMcp: true,
  limits: { reviewTurns: 60, reviewMinutes: 20, chatTurns: 30, chatMinutes: 10 },
  rules: {},
  claude: { binaryPath: null, configDir: null },
  codex: { binaryPath: null, configDir: null },
};

export const baseSettings: Settings = {
  theme: "raycast",
  modes: { raycast: "light", aqua: "dark" },
  sort: "newestActivity",
  diffLayout: "unified",
  diffContinuous: false,
  hideNoise: true,
  hideWhitespace: false,
  fileOrder: "concern",
  notify: "reviewRequests",
  ai: baseAi,
  risk: { repos: {} },
  riskDefaults: ["word:auth", "infra/**", "**/go.sum"],
  checkout: { enabled: true, cleanupDays: 7, scanRoots: [] },
  update: { check: true },
};

/** Default answers of the checkout routes (M8): no clones, no worktrees, every PR API-only. */
export function checkoutDefaults(method: string, path: string): unknown {
  if (method !== "GET") return undefined;
  if (path === "/api/checkout/repos") return [];
  if (path === "/api/worktrees") return { count: 0, bytes: 0, root: "/cache/prr/worktrees" };
  if (/^\/api\/prs\/[^/]+\/checkout$/.test(path)) {
    return { mode: "api", reason: "no local checkout set for acme/web", sparse: false, path: null };
  }
  return undefined;
}

export const baseState: AppState = {
  accounts: [{ id: 1, forge: "github", host: "github.com", login: "octo", tokenKind: "classic", createdAt: "2026-01-01T00:00:00Z" }],
  watchedRepoCount: 1,
  settings: baseSettings,
  secretStore: "keychain",
  disclosureNote: "_Posted with prr · AI-assisted review_",
};

export const emptyInbox: InboxResponse = {
  prs: [],
  sectionCounts: {},
  repoCounts: {},
  budget: null,
  budgets: [],
  repoCaps: [],
  truncated: [],
};

/** Stands in for the browser EventSource; tests call `emit`. */
export class FakeEventSource {
  static instances: FakeEventSource[] = [];
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onmessage: ((e: MessageEvent) => void) | null = null;
  closed = false;
  constructor(public url: string) {
    FakeEventSource.instances.push(this);
  }
  addEventListener() {}
  close() {
    this.closed = true;
  }
}

export interface Harness {
  live: LiveStore;
  queryClient: QueryClient;
  calls: Array<{ method: string; path: string; body: unknown }>;
  emit: (ev: ServerEvent) => void;
  utils: ReturnType<typeof render>;
}

export function renderApp(opts: {
  path?: string;
  state?: AppState;
  inbox?: InboxResponse;
}): Harness {
  const calls: Harness["calls"] = [];
  FakeEventSource.instances = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, path, body });
      let data: unknown = checkoutDefaults(method, path) ?? {};
      if (method === "GET" && path === "/api/state") data = opts.state ?? baseState;
      else if (method === "GET" && path === "/api/inbox") data = opts.inbox ?? emptyInbox;
      else if (method === "PUT" && path === "/api/settings") data = body;
      return new Response(JSON.stringify(data), { status: 200, headers: { "content-type": "application/json" } });
    }),
  );
  const live = new LiveStore();
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = makeRouter(createMemoryHistory({ initialEntries: [opts.path ?? "/inbox"] }));
  const utils = render(<App router={router} queryClient={queryClient} live={live} />);
  return {
    live,
    queryClient,
    calls,
    utils,
    emit: (ev) => {
      const src = FakeEventSource.instances.at(-1);
      act(() => {
        src?.onmessage?.(new MessageEvent("message", { data: JSON.stringify(ev) }));
      });
    },
  };
}
