import { QueryClient } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LiveStore } from "../../api/events";
import { App } from "../../App";
import type { MetricsReport } from "../../generated/MetricsReport";
import type { MetricsTiles } from "../../generated/MetricsTiles";
import { shortcuts } from "../../keys/registry";
import { uiStore } from "../../keys/ui";
import { makeRouter } from "../../router";
import { baseSettings, baseState, emptyInbox, FakeEventSource } from "../../test/harness";
import { expectAllHooked } from "../../test/hooks";
import { deltaText, formatDuration, parsePrKey, timeAxis, windowText } from "./format";

const press = (key: string, target: Element = document.body) => {
  const code = key.length === 1 && /[a-z]/i.test(key) ? `Key${key.toUpperCase()}` : key;
  fireEvent.keyDown(target, { key, code });
};

const tiles = (over: Partial<MetricsTiles> = {}): MetricsTiles => ({
  p75ReviewMs: 7 * 3_600_000 + 40 * 60_000,
  p50ReviewMs: 3 * 3_600_000 + 24 * 60_000,
  p75FirstActionMs: 2 * 3_600_000 + 5 * 60_000,
  prsReviewed: 143,
  prsReviewedByForge: { github: 96, bitbucket: 47 },
  medianDepth: 0.86,
  commentsPer100Lines: 2.5,
  ...over,
});

const report = (over: Partial<MetricsReport> = {}): MetricsReport => ({
  range: { from: "2026-11-08T00:00:00Z", to: "2026-12-08T00:00:00Z" },
  tiles: tiles(),
  previous: tiles({ p75ReviewMs: 8 * 3_600_000 + 40 * 60_000, p75FirstActionMs: 2 * 3_600_000 - 3 * 60_000 }),
  timeInReview: [
    { day: "2026-11-08", p50Ms: 3_600_000, p75Ms: 7_200_000 },
    { day: "2026-11-09", p50Ms: null, p75Ms: null },
  ],
  depthSpeed: [{ prKey: "github:github.com/acme/api#1", repo: "github.com/acme/api", number: 1, title: "A PR", focusMs: 600_000, depth: 0.5, commentsPer100Lines: 3 }],
  precision: [
    { category: "correctness", engine: "claude-code", accepted: 50, dismissed: 11, precision: 0.82, alarm: false },
    { category: "style", engine: "codex", accepted: 5, dismissed: 20, precision: 0.2, alarm: true },
  ],
  reverts: {
    approvedMerged: 118,
    approvedNotMerged: 25,
    followups: [
      { prKey: "github:github.com/acme/api#4120", title: "Cache session lookups", kind: "revert", mergedAt: "2026-11-22T10:00:00Z", otherTitle: "Revert cache", otherUrl: "https://github.com/acme/api/pull/4151", otherCreatedAt: "2026-12-01T10:00:00Z" },
      { prKey: "bitbucket:bitbucket.org/payco/billing#874", title: "Prorate", kind: "fixup", mergedAt: "2026-11-29T10:00:00Z", otherTitle: "Fix proration", otherUrl: null, otherCreatedAt: "2026-12-02T10:00:00Z" },
    ],
    // Seven open windows, listed out of order: the screen shows the five with the fewest days left.
    inWindow: [6, 0, 3, 1, 5, 2, 4].map((ago) => ({
      prKey: `github:github.com/acme/api#${4370 + ago}`,
      title: `Window PR ${ago}`,
      mergedAt: new Date(Date.now() - ago * 86_400_000).toISOString(),
      windowEnds: new Date(Date.now() + (14 - ago) * 86_400_000).toISOString(),
    })),
  },
  repos: [
    { forge: "github", repo: "github.com/acme/api" },
    { forge: "bitbucket", repo: "bitbucket.org/payco/billing" },
  ],
  ...over,
});

type Responder = (q: URLSearchParams) => { status?: number; body: unknown } | Promise<{ status?: number; body: unknown }>;

function renderMetrics(respond: Responder) {
  const calls: string[] = [];
  FakeEventSource.instances = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => {
      calls.push(path);
      if (path.startsWith("/api/metrics")) {
        const { status = 200, body } = await respond(new URL(path, "http://x").searchParams);
        return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
      }
      let data: unknown = {};
      if (path === "/api/state") data = baseState;
      else if (path === "/api/settings") data = baseSettings;
      else if (path === "/api/inbox") data = emptyInbox;
      return new Response(JSON.stringify(data), { status: 200, headers: { "content-type": "application/json" } });
    }),
  );
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = makeRouter(createMemoryHistory({ initialEntries: ["/metrics"] }));
  render(<App router={router} queryClient={queryClient} live={new LiveStore()} />);
  return { calls: () => calls.filter((c) => c.startsWith("/api/metrics")) };
}

const q = (sel: string) => document.querySelector<HTMLElement>(`[data-prr="${sel}"]`);
const qa = (sel: string) => Array.from(document.querySelectorAll<HTMLElement>(`[data-prr="${sel}"]`));
const selected = () => qa("metrics.toolbar.period.option").find((e) => e.hasAttribute("data-selected"))?.textContent;

beforeEach(() => {
  while (uiStore.closeTop());
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("metrics screen", () => {
  it("renders tiles, subtexts, cards, reverts and the range text", async () => {
    renderMetrics(() => ({ body: report() }));
    await waitFor(() => expect(qa("metrics.tile")).toHaveLength(4));
    const vals = qa("metrics.tile.value").map((e) => e.textContent);
    expect(vals).toEqual(["7 h 40 m", "2 h 05 m", "143", "86%"]);
    const subs = qa("metrics.tile.delta").map((e) => e.textContent);
    expect(subs[0]).toBe("12% faster than the 30 days before");
    expect(subs[1]).toBe("8 min slower than the 30 days before");
    expect(subs[2]).toBe("96 GitHub · 47 Bitbucket");
    expect(subs[3]).toBe("of files viewed per PR · 2.5 comments / 100 lines");
    expect(q("metrics.toolbar.range")?.textContent).toBe("Nov 8 – Dec 8, 2026 · local data only");
    expect(selected()).toBe("30 days");
    expect(q("metrics.reverts.summary.value")?.textContent).toBe("2 of 118");
    expect(q("metrics.reverts.summary.pending")?.textContent?.trim()).toBe("25 approved PRs are not merged yet.");
    expect(qa("metrics.reverts.list.item")).toHaveLength(2);
    expect(qa("metrics.reverts.list.item.kind").map((e) => e.textContent)).toEqual(["Reverted", "Fix-up"]);
    expect(q("metrics.reverts.window-title")?.textContent).toBe("Still inside the 14-day window (7)");
    expect(qa("metrics.reverts.window.item.title").map((e) => e.textContent)).toEqual(
      ["Window PR 6", "Window PR 5", "Window PR 4", "Window PR 3", "Window PR 2"],
    );
    expect(q("metrics.reverts.window.more")?.textContent).toBe("+2 more");
    expect(qa("metrics.reverts.list.item.when").map((e) => e.textContent)).toEqual(["9 days after", "3 days after"]);
    expect(q("metrics.trend.legend")?.textContent).toContain("P75 · 7 h 40 m");
    expect(q("metrics.trend.legend")?.textContent).toContain("P50 · 3 h 24 m");
    expect(q("metrics.depth.chart")).not.toBeNull();
    expect(q("metrics.trend.chart")).not.toBeNull();
    expect(q("metrics.content")).not.toHaveAttribute("data-state");
    expectAllHooked(q("metrics.content")!);
  });

  it("has no Export button and no warning zone", async () => {
    renderMetrics(() => ({ body: report() }));
    await waitFor(() => expect(qa("metrics.tile")).toHaveLength(4));
    expect(q("metrics.toolbar.export")).toBeNull();
    expect(screen.queryByText(/export/i)).toBeNull();
    expect(document.querySelector("[data-prr^='metrics.depth'] [data-ui='warning-zone']")).toBeNull();
  });

  it("shows the alarm note only on rows with over 70% dismissed", async () => {
    renderMetrics(() => ({ body: report() }));
    await waitFor(() => expect(qa("metrics.precision.bar")).toHaveLength(2));
    const notes = qa("metrics.precision.alarm");
    expect(notes).toHaveLength(1);
    expect(notes[0]).toHaveAttribute("data-ui", "warn-text");
    expect(notes[0]!.textContent).toBe("Over 70% of these findings were dismissed");
    expect(qa("metrics.precision.value").map((e) => e.textContent)).toEqual(["82% n 61", "20% n 25"]);
    expect(qa("metrics.precision.engine").map((e) => e.textContent)).toEqual(["Claude Code", "Codex"]);
  });

  it("shows the loading skeleton first", async () => {
    let release: (v: { body: unknown }) => void = () => {};
    renderMetrics(() => new Promise((r) => (release = r)));
    await waitFor(() => expect(qa("metrics.loading.tile")).toHaveLength(4));
    expect(qa("metrics.loading.card")).toHaveLength(4);
    expect(q("metrics.state.empty")).toBeNull();
    release({ body: report() });
    await waitFor(() => expect(qa("metrics.tile")).toHaveLength(4));
    expect(qa("metrics.loading.tile")).toHaveLength(0);
  });

  it("shows the empty box when nothing was reviewed", async () => {
    renderMetrics(() => ({
      body: report({
        tiles: tiles({ prsReviewed: 0, p75ReviewMs: null, p75FirstActionMs: null, medianDepth: null, commentsPer100Lines: null }),
        timeInReview: [],
        depthSpeed: [],
        precision: [],
        reverts: { approvedMerged: 0, approvedNotMerged: 0, followups: [], inWindow: [] },
      }),
    }));
    await waitFor(() => expect(q("metrics.state.empty")).not.toBeNull());
    expect(q("metrics.state.empty")).toHaveAttribute("data-ui", "empty");
    expect(q("metrics.state.empty.title")?.textContent).toBe("No reviews in this period");
    expect(qa("metrics.tile")).toHaveLength(0);
    expect(q("metrics.toolbar.title")).not.toBeNull();
    expectAllHooked(q("metrics.content")!);
  });

  it("shows an error notice with a retry that refetches", async () => {
    let fail = true;
    const h = renderMetrics(() => (fail ? { status: 500, body: { error: "boom" } } : { body: report() }));
    await waitFor(() => expect(q("metrics.state.error")).not.toBeNull());
    expect(q("metrics.state.error")).toHaveAttribute("data-ui", "notice");
    expect(q("metrics.state.error.message")?.textContent).toBe("boom");
    fail = false;
    fireEvent.click(q("metrics.state.error.action")!);
    await waitFor(() => expect(qa("metrics.tile")).toHaveLength(4));
    expect(h.calls().length).toBe(2);
    expect(q("metrics.state.error")).toBeNull();
  });

  it("keeps the old data and marks the root stale while a new period loads", async () => {
    let hold: ((v: { body: unknown }) => void) | null = null;
    renderMetrics((qs) =>
      qs.get("days") === "7" ? new Promise((r) => (hold = r)) : { body: report() },
    );
    await waitFor(() => expect(qa("metrics.tile")).toHaveLength(4));
    fireEvent.click(qa("metrics.toolbar.period.option")[0]!);
    await waitFor(() => expect(q("metrics.content")).toHaveAttribute("data-state", "stale"));
    expect(qa("metrics.tile")).toHaveLength(4);
    expect(selected()).toBe("7 days");
    hold!({ body: report() });
    await waitFor(() => expect(q("metrics.content")).not.toHaveAttribute("data-state"));
  });

  it("`[` and `]` change the period and the query, clamped at the ends", async () => {
    const h = renderMetrics(() => ({ body: report() }));
    await waitFor(() => expect(qa("metrics.tile")).toHaveLength(4));
    press("[");
    await waitFor(() => expect(selected()).toBe("7 days"));
    await waitFor(() => expect(h.calls().at(-1)).toBe("/api/metrics?days=7"));
    press("[");
    expect(selected()).toBe("7 days");
    press("]");
    press("]");
    await waitFor(() => expect(selected()).toBe("90 days"));
    await waitFor(() => expect(h.calls().at(-1)).toBe("/api/metrics?days=90"));
    press("]");
    expect(selected()).toBe("90 days");
  });

  it("forge and repo filters change the query, and the forge narrows the repo list", async () => {
    const h = renderMetrics(() => ({ body: report() }));
    await waitFor(() => expect(qa("metrics.tile")).toHaveLength(4));
    const repo = q("metrics.toolbar.repo.select") as HTMLSelectElement;
    expect(qa("metrics.toolbar.repo.option").map((o) => o.textContent)).toEqual(["all 2", "acme/api", "payco/billing"]);
    fireEvent.change(repo, { target: { value: "github.com/acme/api" } });
    await waitFor(() => expect(h.calls().at(-1)).toBe("/api/metrics?days=30&repo=github.com%2Facme%2Fapi"));
    fireEvent.change(q("metrics.toolbar.forge.select")!, { target: { value: "bitbucket" } });
    // The chosen repo is not a Bitbucket repo: it is cleared, only the forge stays.
    await waitFor(() => expect(h.calls().at(-1)).toBe("/api/metrics?days=30&forge=bitbucket"));
    expect(qa("metrics.toolbar.repo.option").map((o) => o.textContent)).toEqual(["all 1", "payco/billing"]);
  });

  it("registers the metrics scope keys for help and the palette", () => {
    const keys = shortcuts.filter((s) => s.scope === "metrics").map((s) => [s.id, s.keys]);
    expect(keys).toEqual([["metrics.prev", "["], ["metrics.next", "]"]]);
  });
});

describe("metrics format", () => {
  it("formats durations", () => {
    expect(formatDuration(null)).toBe("–");
    expect(formatDuration(30_000)).toBe("<1 m");
    expect(formatDuration(42 * 60_000)).toBe("42 m");
    expect(formatDuration(125 * 60_000)).toBe("2 h 05 m");
  });

  it("words the change against the previous period, nothing without data", () => {
    expect(deltaText(null, 5, 7)).toBeNull();
    expect(deltaText(5, null, 7)).toBeNull();
    expect(deltaText(3_600_000 * 2, 3_600_000 * 4, 90)).toBe("50% faster than the 90 days before");
    expect(deltaText(40 * 60_000, 30 * 60_000, 30)).toBe("10 min slower than the 30 days before");
    expect(deltaText(1000, 1000, 7)).toBe("same as the 7 days before");
  });

  it("parses PR keys and words the window", () => {
    expect(parsePrKey("github:github.com/acme/api#4120")).toEqual({ forge: "github", ref: "acme/api #4120" });
    expect(parsePrKey("bitbucket:bitbucket.org/payco/billing#874").forge).toBe("bitbucket");
    const now = Date.parse("2026-12-10T12:00:00Z");
    expect(windowText("2026-12-10T08:00:00Z", "2026-12-24T08:00:00Z", now)).toBe("merged today · 14 days left");
    expect(windowText("2026-12-08T08:00:00Z", "2026-12-22T08:00:00Z", now)).toBe("merged 2 days ago · 12 days left");
  });

  it("builds an even time axis: minutes below an hour, hours above", () => {
    const min = 60_000;
    const a = timeAxis(34 * min);
    expect(a.ticks.map((t) => a.format(t))).toEqual(["0 m", "10 m", "20 m", "30 m", "40 m"]);
    expect(a.top).toBe(40 * min);
    const b = timeAxis(7.7 * 3_600_000);
    expect(b.ticks.map((t) => b.format(t))).toEqual(["0 h", "2 h", "4 h", "6 h", "8 h"]);
    expect(timeAxis(0).ticks.length).toBeGreaterThan(1);
  });
});
