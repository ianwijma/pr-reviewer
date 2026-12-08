import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
} from "@tanstack/react-router";

function Placeholder() {
  return (
    <main data-prr="app.root" className="p-4">
      prr
    </main>
  );
}

const rootRoute = createRootRoute({ component: Outlet });
const indexRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/",
  component: Placeholder,
});

const routeTree = rootRoute.addChildren([indexRoute]);

/** Browser router by default; tests pass a memory history. */
export function makeRouter(history?: ReturnType<typeof createMemoryHistory>) {
  return createRouter({ routeTree, history });
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof makeRouter>;
  }
}
