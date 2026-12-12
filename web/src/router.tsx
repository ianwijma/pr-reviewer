import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  redirect,
} from "@tanstack/react-router";
import { ConnectPage } from "./pages/ConnectPage";
import { IndexRedirect } from "./pages/IndexRedirect";
import { InboxPage } from "./pages/InboxPage";
import { AuditPage } from "./pages/audit/AuditPage";
import { JobsPage } from "./pages/ai/JobsPage";
import { BulkPage } from "./pages/bulk/BulkPage";
import { MetricsPage } from "./pages/metrics/MetricsPage";
import { ReviewPage } from "./pages/review/ReviewPage";
import { REVIEW_TABS, type ReviewTab } from "./pages/review/model";
import { SettingsPage } from "./pages/SettingsPage";
import { Shell } from "./shell/Shell";

const rootRoute = createRootRoute({ component: Shell });

const page = (path: string, component: () => React.ReactNode) =>
  createRoute({ getParentRoute: () => rootRoute, path, component });

const settingsTabRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/settings/$tab",
  component: function SettingsTab() {
    const { tab } = settingsTabRoute.useParams();
    return <SettingsPage tab={tab} />;
  },
});

const reviewRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/pr/$key",
  validateSearch: (search: Record<string, unknown>): { tab?: ReviewTab; cluster?: number } => {
    const tab = REVIEW_TABS.find((t) => t === search.tab);
    // Cluster mode (M7): `?cluster=<id>` comes from the Bulk screen.
    const cluster = Number(search.cluster);
    return { ...(tab ? { tab } : {}), ...(Number.isInteger(cluster) && cluster > 0 ? { cluster } : {}) };
  },
  component: function Review() {
    const { key } = reviewRoute.useParams();
    return <ReviewPage prKey={key} />;
  },
});

const bulkClusterRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/bulk/$id",
  component: function BulkCluster() {
    const { id } = bulkClusterRoute.useParams();
    const n = Number(id);
    return <BulkPage id={Number.isInteger(n) && n > 0 ? n : undefined} />;
  },
});

const routeTree = rootRoute.addChildren([
  page("/", IndexRedirect),
  page("/connect", ConnectPage),
  page("/inbox", InboxPage),
  reviewRoute,
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/settings",
    beforeLoad: () => {
      throw redirect({ to: "/settings/$tab", params: { tab: "accounts" } });
    },
  }),
  settingsTabRoute,
  page("/bulk", () => <BulkPage />),
  bulkClusterRoute,
  page("/jobs", JobsPage),
  page("/metrics", MetricsPage),
  page("/audit", AuditPage),
]);

/** Browser router by default; tests pass a memory history. */
export function makeRouter(history?: ReturnType<typeof createMemoryHistory>) {
  return createRouter({ routeTree, history });
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof makeRouter>;
  }
}
