import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { useState } from "react";
import { LiveProvider, LiveStore } from "./api/events";
import type { makeRouter } from "./router";
import { ThemeBridge } from "./shell/ThemeBridge";

export function App({
  router,
  queryClient,
  live,
}: {
  router: ReturnType<typeof makeRouter>;
  queryClient: QueryClient;
  /** Tests pass their own store to push server events. */
  live?: LiveStore;
}) {
  const [own] = useState(() => new LiveStore());
  return (
    <QueryClientProvider client={queryClient}>
      <ThemeBridge>
        <LiveProvider store={live ?? own}>
          <RouterProvider router={router} />
        </LiveProvider>
      </ThemeBridge>
    </QueryClientProvider>
  );
}
