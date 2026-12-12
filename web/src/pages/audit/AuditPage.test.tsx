import { QueryClient } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LiveStore } from "../../api/events";
import { App } from "../../App";
import type { AuditEntry } from "../../generated/AuditEntry";
import type { BulkRun } from "../../generated/BulkRun";
import { uiStore } from "../../keys/ui";
import { makeRouter } from "../../router";
import { baseSettings, baseState, emptyInbox, FakeEventSource } from "../../test/harness";
import { expectAllHooked } from "../../test/hooks";
import { formatAuditTime } from "./AuditPage";

const press = (key: string, target: Element = document.body) => {
  const code = key.length === 1 && /[a-z]/i.test(key) ? `Key${key.toUpperCase()}` : key;
  fireEvent.keyDown(target, { key, code });
};

const entry = (id: number, over: Partial<AuditEntry> = {}): AuditEntry => ({
  id,
  at: "2026-12-08T10:42:18",
  forge: "github",
  prKey: `github:github.com/acme/api#${4400 + id}`,
  repo: "acme/api",
  number: 4400 + id,
  action: "comment.line",
  summary: `Summary ${id}`,
  result: "ok",
  url: `https://github.com/acme/api/pull/${4400 + id}`,
  ...over,
});

function renderAudit(entries: AuditEntry[], opts: { path?: string; runs?: BulkRun[] } = {}) {
  const calls: string[] = [];
  FakeEventSource.instances = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => {
      calls.push(path);
      let data: unknown = {};
      if (path === "/api/state") data = baseState;
      else if (path === "/api/settings") data = baseSettings;
      else if (path === "/api/inbox") data = emptyInbox;
      else if (path.startsWith("/api/bulk/runs/")) data = opts.runs?.find((r) => path.startsWith(`/api/bulk/runs/${r.id}`)) ?? {};
      else if (path.startsWith("/api/bulk/runs")) data = opts.runs ?? [];
      else if (path.startsWith("/api/audit")) {
        const q = new URL(path, "http://x").searchParams;
        const rows = entries.filter(
          (e) =>
            (!q.get("action") || e.action === q.get("action")) &&
            (!q.get("result") || e.result === q.get("result")) &&
            (!q.get("bulk_id") || e.bulkId === q.get("bulk_id")),
        );
        data = { entries: rows, total: rows.length };
      }
      return new Response(JSON.stringify(data), { status: 200, headers: { "content-type": "application/json" } });
    }),
  );
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = makeRouter(createMemoryHistory({ initialEntries: [opts.path ?? "/audit"] }));
  const utils = render(<App router={router} queryClient={queryClient} live={new LiveStore()} />);
  return { calls, utils, router };
}

const rowEls = () => Array.from(document.querySelectorAll<HTMLElement>('[data-prr="audit.table.row"]'));
const summaries = () => rowEls().map((r) => r.querySelectorAll('[data-prr="audit.table.cell"]')[2]?.textContent);
const current = () => document.querySelector('[data-prr="audit.table.row"][data-current] [data-prr="audit.table.ref"]')?.textContent;

beforeEach(() => {
  while (uiStore.closeTop());
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("audit screen", () => {
  it("formats the time like the mockup", () => {
    const d = new Date(2026, 11, 8, 10, 42, 18);
    expect(formatAuditTime(d.toISOString())).toBe("Dec 8 · 10:42:18");
  });

  it("renders rows with ref, bulk dash, result chip, detail and link", async () => {
    renderAudit([
      entry(1),
      entry(2, { result: "failed", detail: "GitHub answered 403", bulkId: "bulk-0007", url: undefined }),
    ]);
    await screen.findByText("Summary 1");
    expect(document.querySelector('[data-prr="audit.header.count"]')?.textContent).toBe("2 entries");
    const [a, b] = rowEls();
    expect(a!.querySelector('[data-prr="audit.table.ref"]')?.textContent).toBe("acme/api #4401");
    expect(a!.textContent).toContain("–");
    expect(a!.querySelector('[data-prr="audit.table.result.chip"]')?.textContent).toBe("Posted");
    expect(a!.querySelector('[data-prr="audit.table.link"]')).toHaveAttribute("href", "https://github.com/acme/api/pull/4401");
    expect(b!.querySelector('[data-prr="audit.table.bulk"]')?.textContent).toBe("bulk-0007");
    expect(b!.querySelector('[data-prr="audit.table.result.chip"]')?.textContent).toBe("Failed");
    expect(b!.querySelector('[data-prr="audit.table.result.detail"]')?.textContent).toBe("GitHub answered 403");
    expect(b!.querySelector('[data-prr="audit.table.link"]')).toBeNull();
    expectAllHooked(document.querySelector('[data-prr="audit.panel"]')!);
  });

  it("shows the empty state", async () => {
    renderAudit([]);
    expect(await screen.findByText("No actions yet. Everything prr posts for you shows up here.")).toBeInTheDocument();
    expect(document.querySelector('[data-prr="audit.header.count"]')?.textContent).toBe("0 entries");
  });

  it("filters change the query", async () => {
    const { calls } = renderAudit([entry(1), entry(2, { action: "pr.merge", result: "failed" })]);
    await screen.findByText("Summary 2");
    fireEvent.change(document.querySelector('[data-prr="audit.header.filter-action.select"]')!, { target: { value: "pr.merge" } });
    await waitFor(() => expect(summaries()).toEqual(["Summary 2"]));
    expect(calls.some((c) => c.includes("action=pr.merge"))).toBe(true);
    fireEvent.change(document.querySelector('[data-prr="audit.header.filter-result"] select')!, { target: { value: "ok" } });
    expect(await screen.findByText(/No entries match/)).toBeInTheDocument();
    expect(calls.some((c) => c.includes("result=ok"))).toBe(true);
  });

  describe("bulk runs", () => {
    const ghKey = (n: number) => `github:github.com/acme/api#${n}`;
    const run = (id: number, failed: boolean): BulkRun => ({
      id,
      bulkId: `bulk-000${id}`,
      action: "approve",
      state: "finished",
      createdAt: "2026-12-12T10:00:00Z",
      finishedAt: "2026-12-12T10:00:05Z",
      items: [
        {
          prKey: ghKey(1),
          position: 1,
          state: failed ? "failed" : "posted",
          steps: [{ kind: "verdict", state: failed ? "failed" : "posted", error: failed ? "429" : undefined, updatedAt: "2026-12-12T10:00:05Z" }],
          updatedAt: "2026-12-12T10:00:05Z",
        },
      ],
    });
    const options = () =>
      Array.from(document.querySelectorAll<HTMLOptionElement>('[data-prr="audit.header.filter-bulk.option"]')).map((o) => o.value);

    it("lists the bulk run filter from the server's run list, not only the loaded rows", async () => {
      renderAudit([entry(1)], { runs: [run(7, false), run(6, false), run(5, false)] });
      await screen.findByText("Summary 1");
      await waitFor(() => expect(options()).toEqual(["", "bulk-0007", "bulk-0006", "bulk-0005"]));
    });

    it("honours ?bulk=<id> and filters on it", async () => {
      const { calls } = renderAudit([entry(1), entry(2, { bulkId: "bulk-0007" })], { path: "/audit?bulk=bulk-0007", runs: [run(7, false)] });
      await waitFor(() => expect(summaries()).toEqual(["Summary 2"]));
      expect(calls.some((c) => c.includes("bulk_id=bulk-0007"))).toBe(true);
      const select = document.querySelector<HTMLSelectElement>('[data-prr="audit.header.filter-bulk.select"]')!;
      expect(select.value).toBe("bulk-0007");
    });

    it("shows Retry on a filtered run with failed items and opens the dialog in the result phase", async () => {
      const { calls } = renderAudit([entry(2, { bulkId: "bulk-0007" })], { path: "/audit?bulk=bulk-0007", runs: [run(7, true)] });
      const retry = await screen.findByRole("button", { name: "Retry bulk-0007" });
      fireEvent.click(retry);
      const d = await screen.findByRole("dialog");
      await within(d).findByText(/Approve 1 pull request · finished/);
      expect(d.querySelector('[data-prr="bulk-run.header.failed"]')?.textContent).toBe("1 needs a retry");
      fireEvent.click(await within(d).findByRole("button", { name: /^Retry/ }));
      await waitFor(() => expect(calls.some((c) => c.includes("/api/bulk/runs/7/retry"))).toBe(true));
    });

    it("has no Retry on a run without failed items", async () => {
      renderAudit([entry(2, { bulkId: "bulk-0007" })], { path: "/audit?bulk=bulk-0007", runs: [run(7, false)] });
      await waitFor(() => expect(summaries()).toEqual(["Summary 2"]));
      await waitFor(() => expect(document.querySelector('[data-prr="audit.header.filter-bulk.option"][value="bulk-0007"]')).not.toBeNull());
      expect(document.querySelector('[data-prr="audit.header.retry"]')).toBeNull();
    });
  });

  it("j and k move, Enter opens the PR, / focuses the action filter", async () => {
    const { router } = renderAudit([entry(1), entry(2), entry(3)]);
    await screen.findByText("Summary 1");
    expect(current()).toBe("acme/api #4401");
    press("j");
    await waitFor(() => expect(current()).toBe("acme/api #4402"));
    press("j");
    press("j");
    await waitFor(() => expect(current()).toBe("acme/api #4403"));
    press("k");
    await waitFor(() => expect(current()).toBe("acme/api #4402"));
    press("/");
    expect(document.activeElement).toBe(document.querySelector('[data-prr="audit.header.filter-action.select"]'));
    // Typing in the select does not move the row.
    press("j", document.activeElement!);
    expect(current()).toBe("acme/api #4402");
    (document.activeElement as HTMLElement).blur();
    press("Enter");
    await waitFor(() => expect(router.state.location.pathname).toBe(`/pr/${encodeURIComponent("github:github.com/acme/api#4402")}`));
  });
});
