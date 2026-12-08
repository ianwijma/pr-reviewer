import { Outlet, useRouterState } from "@tanstack/react-router";
import { useServerEvents } from "../api/events";
import { KeysProvider } from "../keys/KeysProvider";
import { ShortcutOverlay } from "../overlay/ShortcutOverlay";
import { Palette } from "../palette/Palette";
import { Banners } from "./Banners";
import { HintBar } from "./HintBar";
import { TopBar } from "./TopBar";

const SCREENS: Record<string, string> = { jobs: "ai-jobs", pr: "review" };

function ShellBody() {
  const first = useRouterState({ select: (s) => s.location.pathname.split("/")[1] ?? "" });
  useServerEvents();
  return (
    <>
      <div data-prr="app.backdrop" aria-hidden="true" />
      <div className="app" data-prr="app.shell" data-screen={SCREENS[first] ?? (first || "inbox")}>
        <div data-prr="app.header">
          <TopBar />
          <Banners />
        </div>
        <div className="main" data-prr="app.main">
          <Outlet />
        </div>
        <HintBar />
      </div>
      <Palette />
      <ShortcutOverlay />
    </>
  );
}

/** Root route component: identical top nav on every screen (decision 58). */
export function Shell() {
  return (
    <KeysProvider>
      <ShellBody />
    </KeysProvider>
  );
}
