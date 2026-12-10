import { cleanup, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { EnginesStatus } from "../generated/EnginesStatus";
import { enginesOk, renderAi } from "../test/aiHarness";
import { baseAi } from "../test/harness";
import { expectAllHooked } from "../test/hooks";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const limited = (until: string | null): EnginesStatus => ({
  ...enginesOk,
  engines: enginesOk.engines.map((e) =>
    e.engine === "claude-code" ? { ...e, paused: true, pausedUntil: until, pauseReason: "limit", queued: 2 } : e,
  ),
});

describe("AI banners", () => {
  it("engine missing: amber banner with a fix link and Re-check", async () => {
    const user = userEvent.setup();
    const h = renderAi({ path: "/inbox" });
    await screen.findByText("Not synced yet");
    h.emit({ type: "banner", kind: "aiEngineMissing", message: "Claude Code is not logged in" });
    const title = await screen.findByText("Claude Code is not logged in");
    const el = title.closest('[data-ui="banner"]') as HTMLElement;
    expect(el).toHaveAttribute("data-tone", "warn");
    expect(el).toHaveAttribute("data-kind", "aiEngineMissing");
    expect(screen.getByRole("link", { name: "AI engines" })).toHaveAttribute("href", "/settings/ai");
    expectAllHooked(document.querySelector('[data-prr="app.banners"]')!);
    await user.click(screen.getByRole("button", { name: "Re-check" }));
    await waitFor(() => expect(h.calls.some((c) => c.method === "POST" && c.path === "/api/ai/engines/refresh")).toBe(true));
  });

  it("usage limit: queue paused until the reset time, hand-over off", async () => {
    const until = new Date(Date.now() + 72 * 60_000).toISOString();
    const h = renderAi({ path: "/inbox", engines: limited(until) });
    await screen.findByText("Not synced yet");
    h.emit({ type: "banner", kind: "aiLimit", message: "Claude Code reached its usage limit, paused until 16:00" });
    const title = await screen.findByText(/Queue paused until \d\d:\d\d \(in 1 h 1[23] min\)/);
    expect(title.closest('[data-ui="banner"]')).toHaveAttribute("data-tone", "warn");
    expect(title).toHaveTextContent("Claude Code reached its usage limit.");
    expect(screen.getByText(/Hand-over to the other engine is off/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Open AI jobs" })).toHaveAttribute("href", "/jobs");
  });

  it("usage limit with hand-over on adds the hand-over note", async () => {
    const until = new Date(Date.now() + 30 * 60_000).toISOString();
    const h = renderAi({ path: "/inbox", engines: limited(until), settings: { ai: { ...baseAi, handOver: true } } });
    await screen.findByText("Not synced yet");
    h.emit({ type: "banner", kind: "aiLimit", message: "Claude Code reached its usage limit, paused until 16:00" });
    expect(await screen.findByText(/Hand-over is on/)).toBeInTheDocument();
  });

  it("usage limit without a parsed time shows the server text", async () => {
    const h = renderAi({ path: "/inbox", engines: limited(null) });
    await screen.findByText("Not synced yet");
    h.emit({ type: "banner", kind: "aiLimit", message: "Claude Code reached its usage limit, paused until you resume it" });
    expect(await screen.findByText("Claude Code reached its usage limit, paused until you resume it")).toBeInTheDocument();
  });
});
