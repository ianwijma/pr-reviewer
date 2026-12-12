import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { render } from "@testing-library/react";
import { vi } from "vitest";
import { LiveProvider, LiveStore } from "../../api/events";
import type { BulkItem } from "../../generated/BulkItem";
import type { BulkPreview } from "../../generated/BulkPreview";
import type { BulkRun } from "../../generated/BulkRun";
import type { BulkStep } from "../../generated/BulkStep";
import type { BulkTarget } from "../../generated/BulkTarget";
import { KeysProvider } from "../../keys/KeysProvider";
import { ThemeBridge } from "../../shell/ThemeBridge";
import { baseSettings, baseState, FakeEventSource } from "../../test/harness";
import { BulkDialog, type BulkDialogProps } from "./BulkDialog";

export const ghKey = (n: number) => `github:github.com/acme/web#${n}`;
export const bbKey = (n: number) => `bitbucket:bitbucket.org/payco/mobile#${n}`;

export const target = (n: number, over: Partial<BulkTarget> = {}): BulkTarget => ({
  prKey: ghKey(n),
  headSha: `sha${n}`,
  forge: "github",
  repo: "acme/web",
  title: `chore(deps): bump lodash ${n}`,
  ci: "success",
  risk: "low",
  ...over,
});

export const preview = (over: Partial<BulkPreview> = {}): BulkPreview => ({
  targets: [target(1), target(2)],
  excluded: [],
  posting: { github: 2, bitbucket: 0 },
  ...over,
});

export const step = (kind: BulkStep["kind"], state: BulkStep["state"], over: Partial<BulkStep> = {}): BulkStep => ({
  kind,
  state,
  updatedAt: "2026-12-12T10:00:05Z",
  ...over,
});

export const item = (n: number, state: BulkItem["state"], steps: BulkStep[], over: Partial<BulkItem> = {}): BulkItem => ({
  prKey: ghKey(n),
  position: n,
  headSha: `sha${n}`,
  state,
  steps,
  updatedAt: "2026-12-12T10:00:05Z",
  ...over,
});

export const bulkRun = (items: BulkItem[], over: Partial<BulkRun> = {}): BulkRun => ({
  id: 7,
  bulkId: "bulk-0007",
  action: "approve",
  state: "finished",
  createdAt: "2026-12-12T10:00:00Z",
  finishedAt: "2026-12-12T10:00:11Z",
  items,
  ...over,
});

export interface BulkServer {
  preview?: BulkPreview;
  /** Runs by id; the list route answers all of them. */
  runs?: BulkRun[] | (() => BulkRun[]);
  /** Answer of POST /api/bulk/runs (default 202 with the first run id). */
  start?: { status: number; body: unknown };
  /** Answer of POST /api/bulk/runs/{id}/check. */
  check?: (id: number) => BulkRun;
  /** Extra routes: return undefined to fall through. */
  extra?: (method: string, path: string, body: unknown) => unknown | undefined;
}

export type Call = { method: string; path: string; body: unknown };

/** Mounts a BulkDialog (or any element) with a fake server; `/audit` is a stub page for navigation checks. */
export function renderBulk(props: Partial<BulkDialogProps>, server: BulkServer = {}, element?: React.ReactNode) {
  const calls: Call[] = [];
  const onClose = vi.fn();
  FakeEventSource.instances = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, path, body });
      let status = 200;
      let data: unknown = {};
      const extra = server.extra?.(method, path, body);
      const runs = (typeof server.runs === "function" ? server.runs() : server.runs) ?? [];
      const runId = /^\/api\/bulk\/runs\/(\d+)/.exec(path)?.[1];
      if (extra !== undefined) data = extra;
      else if (path === "/api/state") data = baseState;
      else if (path === "/api/settings") data = baseSettings;
      else if (path === "/api/inbox") data = { prs: [], sectionCounts: {}, repoCounts: {}, budget: null, budgets: [], repoCaps: [], truncated: [] };
      else if (path === "/api/bulk/preview") data = server.preview ?? preview();
      else if (method === "POST" && path === "/api/bulk/runs") {
        status = server.start?.status ?? 202;
        data = server.start?.body ?? { runId: runs[0]?.id ?? 7 };
      } else if (method === "GET" && path.startsWith("/api/bulk/runs?")) data = runs;
      else if (method === "POST" && path.endsWith("/check") && runId) data = server.check?.(Number(runId)) ?? runs.find((r) => r.id === Number(runId));
      else if (method === "POST" && path.endsWith("/retry") && runId) {
        status = 202;
        data = { runId: Number(runId) };
      } else if (method === "GET" && runId) data = runs.find((r) => r.id === Number(runId)) ?? {};
      return new Response(JSON.stringify(data), { status, headers: { "content-type": "application/json" } });
    }),
  );
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const root = createRootRoute({
    component: () => (
      <KeysProvider>{element ?? <BulkDialog action="approve" prKeys={[]} {...props} onClose={onClose} />}</KeysProvider>
    ),
  });
  const audit = createRoute({ getParentRoute: () => root, path: "/audit", component: () => <div data-prr="test.audit">audit</div> });
  const home = createRoute({ getParentRoute: () => root, path: "/", component: () => null });
  const router = createRouter({ routeTree: root.addChildren([home, audit]), history: createMemoryHistory({ initialEntries: ["/"] }) });
  const utils = render(
    <QueryClientProvider client={queryClient}>
      <ThemeBridge>
        <LiveProvider store={new LiveStore()}>
          <RouterProvider router={router as never} />
        </LiveProvider>
      </ThemeBridge>
    </QueryClientProvider>,
  );
  return { calls, onClose, utils, router, queryClient };
}
