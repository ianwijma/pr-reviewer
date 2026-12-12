import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { render } from "@testing-library/react";
import { vi } from "vitest";
import { LiveProvider, LiveStore } from "../../api/events";
import type { ClusterDetail } from "../../generated/ClusterDetail";
import type { ClusterMemberView } from "../../generated/ClusterMemberView";
import type { ClusterSummary } from "../../generated/ClusterSummary";
import type { JobDetail } from "../../generated/JobDetail";
import { KeysProvider } from "../../keys/KeysProvider";
import { ThemeBridge } from "../../shell/ThemeBridge";
import { baseSettings, baseState, FakeEventSource } from "../../test/harness";
import { BulkPage } from "./BulkPage";

export const memberKey = (n: number) => `github:github.com/acme/web#${n}`;

export const member = (n: number, over: Partial<ClusterMemberView> = {}): ClusterMemberView => ({
  prKey: memberKey(n),
  forge: "github",
  repo: "acme/web",
  number: n,
  title: "Bump lodash from 4.17.20 to 4.17.21",
  author: "dependabot[bot]",
  url: `https://github.com/acme/web/pull/${n}`,
  headSha: `head${n}`,
  ci: "success",
  risk: "low",
  sensitive: false,
  draft: false,
  mine: false,
  done: false,
  snoozed: false,
  isRepresentative: false,
  equivalence: "same",
  stale: false,
  sampled: false,
  sample: "notPicked",
  otherClusters: [],
  eligible: false,
  ...over,
});

export const summary = (over: Partial<ClusterSummary> = {}): ClusterSummary => ({
  id: 5,
  kind: "bot_bump",
  signature: "bot_bump:lodash@4.17.21",
  title: "Bump lodash 4.17.20 → 4.17.21",
  memberCount: 3,
  eligibleCount: 0,
  forges: ["github"],
  riskMix: { low: 3 },
  ciMix: { success: 2, failure: 1 },
  status: "not_started",
  ...over,
});

export const detail = (over: Partial<ClusterDetail> = {}): ClusterDetail => ({
  summary: summary(),
  representative: memberKey(1),
  representativeProgress: { viewed: 2, total: 2 },
  sampleSize: 1,
  suggestedSample: 2,
  samplePool: 2,
  sampleForced: 0,
  sampleDone: false,
  pattern: { files: ["*lock", "package.json"], title: "bump lodash from * to *", diffShape: "±3 lines" },
  safety: [
    { id: "representative", ok: true, detail: "2 of 2 files viewed" },
    { id: "equivalence", ok: true },
    { id: "sample", ok: false, detail: "0 of 1 viewed" },
    { id: "ci", ok: true },
    { id: "sensitive", ok: true },
  ],
  members: [
    member(1, { isRepresentative: true, eligible: true }),
    member(2, { sampled: true, sample: "viewed", eligible: true }),
    member(3, { sampled: false, sample: "notPicked", draft: true, exclude: "draft" }),
  ],
  ...over,
});

export const job = (over: Partial<JobDetail["run"]> = {}): JobDetail => ({
  run: {
    id: 9,
    prKey: memberKey(1),
    headSha: "head1",
    engine: "claude-code",
    kind: "cluster-summary",
    priority: 1,
    state: "done",
    queuedAt: "2026-12-12T09:00:00Z",
    finishedAt: "2026-12-12T09:00:30Z",
    usage: { inputTokens: 0, outputTokens: 0, cachedTokens: 0, costUsd: 0 } as never,
    summary: JSON.stringify({ summary: "Every PR bumps lodash.", differences: [{ pr: "acme/web#3", note: "adds a postinstall script" }] }),
    ...over,
  } as JobDetail["run"],
  maskedSecrets: 0,
  droppedFindings: null,
  log: [],
});

export interface ClusterServer {
  clusters?: ClusterSummary[];
  detail?: ClusterDetail;
  job?: JobDetail;
  /** Extra routes: return undefined to fall through. */
  extra?: (method: string, path: string, body: unknown) => unknown | undefined;
}

export type Call = { method: string; path: string; body: unknown };

/** Mounts BulkPage with a fake server and a small router (`/bulk`, `/bulk/$id`, `/pr/$key`). */
export function renderClusters(server: ClusterServer = {}, path = "/bulk/5") {
  const calls: Call[] = [];
  FakeEventSource.instances = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (p: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, path: p, body });
      let data: unknown = {};
      const extra = server.extra?.(method, p, body);
      const d = server.detail ?? detail();
      if (extra !== undefined) data = extra;
      else if (p === "/api/state") data = baseState;
      else if (p === "/api/settings") data = baseSettings;
      else if (p === "/api/inbox") data = { prs: [], sectionCounts: {}, repoCounts: {}, budget: null, budgets: [], repoCaps: [], truncated: [] };
      else if (p === "/api/clusters") data = server.clusters ?? [d.summary];
      else if (method === "GET" && /^\/api\/clusters\/\d+$/.test(p)) data = d;
      else if (method === "PUT" && /^\/api\/clusters\/\d+$/.test(p)) data = { ...d, sampleSize: (body as { sampleSize?: number }).sampleSize };
      else if (method === "POST" && p.startsWith("/api/bulk/preview")) data = { targets: [], excluded: [], posting: { github: 0, bitbucket: 0 } };
      else if (p.startsWith("/api/ai/jobs/") && server.job) data = server.job;
      return new Response(JSON.stringify(data), { status: 200, headers: { "content-type": "application/json" } });
    }),
  );
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const root = createRootRoute({ component: () => <KeysProvider><div data-screen="bulk" data-prr="test.root"><Outlet /></div></KeysProvider> });
  const bulk = createRoute({ getParentRoute: () => root, path: "/bulk", component: () => <BulkPage /> });
  const one = createRoute({
    getParentRoute: () => root,
    path: "/bulk/$id",
    component: function One() {
      return <BulkPage id={Number(one.useParams().id)} />;
    },
  });
  const pr = createRoute({
    getParentRoute: () => root,
    path: "/pr/$key",
    validateSearch: (s: Record<string, unknown>) => ({ cluster: Number(s.cluster) || undefined }),
    component: () => <div data-prr="test.review">review</div>,
  });
  const router = createRouter({ routeTree: root.addChildren([bulk, one, pr]), history: createMemoryHistory({ initialEntries: [path] }) });
  const utils = render(
    <QueryClientProvider client={queryClient}>
      <ThemeBridge>
        <LiveProvider store={new LiveStore()}>
          <RouterProvider router={router as never} />
        </LiveProvider>
      </ThemeBridge>
    </QueryClientProvider>,
  );
  return { calls, utils, router, queryClient };
}
