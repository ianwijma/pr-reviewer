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
import { AuditPage, BulkPage, JobsPage, MetricsPage } from "./pages/LaterPage";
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

const routeTree = rootRoute.addChildren([
  page("/", IndexRedirect),
  page("/connect", ConnectPage),
  page("/inbox", InboxPage),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/settings",
    beforeLoad: () => {
      throw redirect({ to: "/settings/$tab", params: { tab: "accounts" } });
    },
  }),
  settingsTabRoute,
  page("/bulk", BulkPage),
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
