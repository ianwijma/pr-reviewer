import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { enginesOk, renderAi } from "../test/aiHarness";
import { expectAllHooked } from "../test/hooks";
import { StaleMarker, type Freshness } from "./StaleMarker";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("sync banners", () => {
  it("forge down: names the forge, says it is not the network, and retries", async () => {
    const user = userEvent.setup();
    const h = renderAi({ path: "/inbox", engines: enginesOk });
    await screen.findByText("Not synced yet");
    h.emit({ type: "banner", kind: "forgeDown", message: "Bitbucket answered with an error (503). Showing the last synced data.", forge: "bitbucket" } as never);
    const title = await screen.findByText(/Bitbucket is down/);
    const el = title.closest('[data-ui="banner"]') as HTMLElement;
    expect(el).toHaveAttribute("data-kind", "forgeDown");
    expect(el).toHaveAttribute("data-tone", "muted");
    expect(el).toHaveTextContent("503");
    expectAllHooked(document.querySelector('[data-prr="app.banners"]')!);
    await user.click(screen.getByRole("button", { name: "Retry now" }));
    await waitFor(() => expect(h.calls.some((c) => c.method === "POST" && c.path === "/api/sync")).toBe(true));
  });

  it("sync failed: red banner with the forge, the reason and Retry", async () => {
    const h = renderAi({ path: "/inbox", engines: enginesOk });
    await screen.findByText("Not synced yet");
    h.emit({ type: "banner", kind: "syncFailed", message: "Sync with GitHub failed: http 422: bad query", forge: "github" } as never);
    const title = await screen.findByText("Sync with GitHub failed");
    const el = title.closest('[data-ui="banner"]') as HTMLElement;
    expect(el).toHaveAttribute("role", "alert");
    expect(el).toHaveAttribute("data-tone", "bad");
    expect(el).toHaveTextContent("http 422: bad query");
    // The title shows once: the body is only the detail.
    expect(el.textContent?.match(/Sync with GitHub failed/g)).toHaveLength(1);
    expect(screen.getByRole("button", { name: "Retry now" })).toBeInTheDocument();
  });
});

const fresh = (over: Partial<Freshness>): Freshness => ({ updatedAt: Date.now(), intervalMs: 20_000, failures: 0, onRefresh: () => {}, ...over });

describe("StaleMarker", () => {
  it("shows nothing while the data is younger than two refresh intervals", () => {
    const { container } = render(<StaleMarker fresh={fresh({ updatedAt: Date.now() - 30_000 })} prr="x.stale" />);
    expect(container).toBeEmptyDOMElement();
  });

  it("shows nothing before the first load", () => {
    const { container } = render(<StaleMarker fresh={fresh({ updatedAt: 0 })} prr="x.stale" />);
    expect(container).toBeEmptyDOMElement();
  });

  it("old data: warn chip with the age and a Refresh button", async () => {
    const user = userEvent.setup();
    const onRefresh = vi.fn();
    const { container } = render(<StaleMarker fresh={fresh({ updatedAt: Date.now() - 14 * 60_000, onRefresh })} prr="x.stale" />);
    const chip = screen.getByRole("status");
    expect(chip).toHaveTextContent("Stale · last synced 14 min ago");
    expect(chip).toHaveAttribute("data-tone", "warn");
    await user.click(screen.getByRole("button", { name: "Refresh" }));
    expect(onRefresh).toHaveBeenCalledOnce();
    for (const el of Array.from(container.children)) expect(el).toHaveAttribute("data-prr");
  });

  it("failed refreshes: bad chip with the count and Retry", () => {
    render(<StaleMarker fresh={fresh({ updatedAt: Date.now() - 5 * 60_000, failures: 3 })} prr="x.stale" />);
    const chip = screen.getByRole("status");
    expect(chip).toHaveTextContent("Stale · refresh failed 3 times");
    expect(chip).toHaveAttribute("data-tone", "bad");
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });
});
