import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useFindings } from "../../api/ai";
import type { FindingItem } from "../../generated/FindingItem";
import { expectAllHooked } from "../../test/hooks";
import { DEFAULT_FILTERS, filterFindings, sortFindings, type FindingFilters } from "./findingsModel";
import { finding, KEY } from "./findingsTestkit";
import { setChatOpen } from "./chatContext";
import { FindingsRail, useRailOpen } from "./FindingsRail";
import { useFindingActions } from "./useFindingActions";

interface Call {
  method: string;
  url: string;
  body: unknown;
}

let calls: Call[];
let list: FindingItem[];

function stubFetch(over: { acceptOutdated?: boolean } = {}) {
  calls = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
      const json = (v: unknown) => new Response(JSON.stringify(v), { status: 200 });
      if (method === "GET" && url.endsWith("/findings")) return json(list);
      const id = Number(/findings\/(\d+)\//.exec(url)?.[1]);
      const f = (list.find((x) => x.id === id) ?? list[0]) as FindingItem;
      if (url.endsWith("/accept")) return json({ finding: f, draft: { id: 99 }, outdated: over.acceptOutdated ?? f.outdated });
      return json(f);
    }),
  );
}

function Harness({ onAsk }: { onAsk?: (f: FindingItem) => void }) {
  const q = useFindings(KEY);
  const all = q.data ?? [];
  const [filters, setFilters] = useState<FindingFilters>(DEFAULT_FILTERS);
  const shown = sortFindings(filterFindings(all, filters), ["a.ts", "b.ts"]);
  const actions = useFindingActions(KEY, onAsk);
  const [open, toggle] = useRailOpen();
  const [cur, setCur] = useState<number | null>(null);
  return (
    <>
      <FindingsRail
        all={all}
        shown={shown}
        filters={filters}
        onFilters={setFilters}
        currentId={cur}
        onSelect={(f) => setCur(f.id)}
        actions={actions}
        onAsk={onAsk}
        state={q.isPending ? "loading" : "ready"}
        open={open}
        onToggle={toggle}
        startSlot={<span data-prr="t.start">start</span>}
      />
      <output data-prr="t.edit-draft">{String(actions.editDraftId)}</output>
    </>
  );
}

function mount(onAsk?: (f: FindingItem) => void) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <Harness onAsk={onAsk} />
    </QueryClientProvider>,
  );
}

const titles = () => Array.from(document.querySelectorAll('[data-prr="review.findings.item.title"]')).map((e) => e.textContent);
const card = (title: string) => screen.getByText(title).closest<HTMLElement>('[data-prr="review.findings.item"]')!;
const posts = () => calls.filter((c) => c.method === "POST");

beforeEach(() => {
  localStorage.clear();
  list = [
    finding({ id: 1, title: "Low in b", severity: "low", path: "b.ts", category: "docs" }),
    finding({ id: 2, title: "High in b", severity: "high", path: "b.ts" }),
    finding({ id: 3, title: "High in a", severity: "high", path: "a.ts" }),
    finding({ id: 4, title: "Medium in a", severity: "medium", path: "a.ts", category: "tests" }),
    finding({ id: 5, title: "Gone", severity: "high", path: "a.ts", status: "dismissed", dismissReason: "duplicate" }),
  ];
  stubFetch();
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("FindingsRail", () => {
  it("lists open findings by severity, then file order", async () => {
    mount();
    await screen.findByText("High in a");
    expect(titles()).toEqual(["High in a", "High in b", "Medium in a", "Low in b"]);
    expect(screen.getByText("4 open")).toBeInTheDocument();
  });

  it("filters by severity and status (Open is the default)", async () => {
    mount();
    await screen.findByText("High in a");
    expect(screen.queryByText("Gone")).not.toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Severity"), { target: { value: "high" } });
    expect(titles()).toEqual(["High in a", "High in b"]);
    fireEvent.change(screen.getByLabelText("Status"), { target: { value: "dismissed" } });
    expect(titles()).toEqual(["Gone"]);
    expect(screen.getByText(/Dismissed · Duplicate/)).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Status"), { target: { value: "all" } });
    expect(titles()).toEqual(["High in a", "Gone", "High in b"]);
  });

  it("shows an empty state when the filters hide everything", async () => {
    mount();
    await screen.findByText("High in a");
    fireEvent.change(screen.getByLabelText("Status"), { target: { value: "accepted" } });
    expect(screen.getByText("No findings match the filters")).toBeInTheDocument();
  });

  it("is open by default and remembers the collapse", async () => {
    mount();
    await screen.findByText("High in a");
    expect(screen.getByRole("button", { name: "Collapse AI findings" })).toHaveAttribute("aria-expanded", "true");
    fireEvent.click(screen.getByRole("button", { name: "Collapse AI findings" }));
    expect(screen.queryByText("High in a")).not.toBeInTheDocument();
    expect(document.querySelector('[data-prr="review.findings"]')).toHaveAttribute("data-collapsed");
    cleanup();
    // A new visit keeps it collapsed; expanding is remembered too.
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Expand AI findings" }));
    await screen.findByText("High in a");
    cleanup();
    mount();
    expect(await screen.findByRole("button", { name: "Collapse AI findings" })).toBeInTheDocument();
  });

  it("folds away while the chat is open and returns to the remembered state (decision 139)", async () => {
    mount();
    await screen.findByText("High in a");
    act(() => setChatOpen(true));
    expect(screen.queryByText("High in a")).not.toBeInTheDocument();
    expect(document.querySelector('[data-prr="review.findings"]')).toHaveAttribute("data-collapsed");
    // The toggle does nothing while the chat is open.
    fireEvent.click(screen.getByRole("button", { name: "Expand AI findings" }));
    expect(screen.queryByText("High in a")).not.toBeInTheDocument();
    act(() => setChatOpen(false));
    expect(await screen.findByText("High in a")).toBeInTheDocument();
    expect(localStorage.length).toBe(0);
    // A rail the reader collapsed stays collapsed after the chat closes.
    fireEvent.click(screen.getByRole("button", { name: "Collapse AI findings" }));
    act(() => setChatOpen(true));
    act(() => setChatOpen(false));
    expect(await screen.findByRole("button", { name: "Expand AI findings" })).toBeInTheDocument();
  });

  it("verify marks, hidden rejected findings with a show toggle, and Verified only", async () => {
    list = [
      finding({ id: 1, title: "Valid one", verified: "valid" }),
      finding({ id: 2, title: "Unsure one", verified: "unsure" }),
      finding({ id: 3, title: "Rejected one", verified: "invalid" }),
      finding({ id: 4, title: "Unchecked one" }),
    ];
    mount();
    await screen.findByText("Valid one");
    expect(within(card("Valid one")).getByText("✓ verified")).toBeInTheDocument();
    expect(within(card("Unsure one")).getByText("unverified")).toBeInTheDocument();
    expect(within(card("Unchecked one")).queryByText(/verified/)).not.toBeInTheDocument();
    expect(screen.queryByText("Rejected one")).not.toBeInTheDocument();
    expect(screen.getByText(/1 finding rejected by verify pass/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "show" }));
    expect(await screen.findByText("Rejected one")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "hide" }));
    expect(screen.queryByText("Rejected one")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Verified only" }));
    expect(screen.queryByText("Unsure one")).not.toBeInTheDocument();
    expect(screen.getByText("Valid one")).toBeInTheDocument();
  });

  it("shows the marks and hooks on everything", async () => {
    list = [
      finding({ id: 1, title: "Outside", inDiff: false, outdated: true }),
      finding({ id: 2, title: "Whole file", anchor: "file", startLine: undefined, endLine: undefined, severity: "low" }),
    ];
    const { container } = mount();
    await screen.findByText("Outside");
    const outside = within(card("Outside"));
    expect(outside.getByText("not in diff")).toBeInTheDocument();
    expect(outside.getByText("outdated")).toBeInTheDocument();
    expect(outside.queryByText("file")).not.toBeInTheDocument();
    const whole = within(card("Whole file"));
    expect(whole.getByText("file")).toBeInTheDocument();
    expect(whole.getByText("a.ts")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Verified only" })).toBeEnabled();
    expectAllHooked(container);
  });

  it("Accept posts to the accept route", async () => {
    mount();
    await screen.findByText("High in a");
    fireEvent.click(within(card("High in a")).getByRole("button", { name: /^Accept/ }));
    await waitFor(() => expect(posts().map((c) => c.url)).toEqual(["/api/findings/3/accept"]));
  });

  it("Edit accepts, then hands over the new draft to open the editor on", async () => {
    mount();
    await screen.findByText("High in a");
    fireEvent.click(within(card("High in a")).getByRole("button", { name: /^Edit/ }));
    await waitFor(() => expect(screen.getByText("99")).toBeInTheDocument());
    expect(posts().map((c) => c.url)).toEqual(["/api/findings/3/accept"]);
  });

  it("an outdated finding asks first and accepts on Accept anyway", async () => {
    list = [finding({ id: 7, title: "Old one", outdated: true })];
    mount();
    await screen.findByText("Old one");
    fireEvent.click(within(card("Old one")).getByRole("button", { name: /^Accept/ }));
    expect(screen.getByText(/The code changed since this finding; the line may have moved/)).toBeInTheDocument();
    expect(posts()).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Accept anyway" }));
    await waitFor(() => expect(posts().map((c) => c.url)).toEqual(["/api/findings/7/accept"]));
    expect(screen.queryByText(/the line may have moved/)).not.toBeInTheDocument();
  });

  it("Cancel on the outdated warning accepts nothing", async () => {
    list = [finding({ id: 7, title: "Old one", outdated: true })];
    mount();
    await screen.findByText("Old one");
    fireEvent.click(within(card("Old one")).getByRole("button", { name: /^Accept/ }));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByText(/the line may have moved/)).not.toBeInTheDocument();
    expect(posts()).toEqual([]);
  });

  it("Ask calls onAsk with the finding", async () => {
    const onAsk = vi.fn();
    mount(onAsk);
    await screen.findByText("High in a");
    fireEvent.click(within(card("High in a")).getByRole("button", { name: /^Ask/ }));
    expect(onAsk).toHaveBeenCalledTimes(1);
    expect(onAsk.mock.calls[0]?.[0]).toMatchObject({ id: 3, title: "High in a" });
  });

  it("Reopen on a dismissed finding posts to the reopen route", async () => {
    mount();
    await screen.findByText("High in a");
    fireEvent.change(screen.getByLabelText("Status"), { target: { value: "dismissed" } });
    fireEvent.click(within(card("Gone")).getByRole("button", { name: "Reopen" }));
    await waitFor(() => expect(posts().map((c) => c.url)).toEqual(["/api/findings/5/reopen"]));
  });
});

describe("DismissMenu", () => {
  const open = async () => {
    mount();
    await screen.findByText("High in a");
    fireEvent.click(within(card("High in a")).getByRole("button", { name: /^Dismiss/ }));
  };

  it("lists the six reasons", async () => {
    await open();
    const items = screen.getAllByRole("menuitem").map((e) => e.textContent);
    expect(items).toEqual([
      "Not a real issue",
      "Not important",
      "Handled elsewhere",
      "Duplicate",
      "Out of scope for this PR",
      "Other (note)",
    ]);
  });

  it("a reason dismisses at once", async () => {
    await open();
    fireEvent.click(screen.getByRole("menuitem", { name: "Handled elsewhere" }));
    await waitFor(() => expect(posts()).toEqual([{ method: "POST", url: "/api/findings/3/dismiss", body: { reason: "handled-elsewhere" } }]));
  });

  it("Other needs a note", async () => {
    await open();
    fireEvent.click(screen.getByRole("menuitem", { name: "Other (note)" }));
    const confirm = screen.getByRole("button", { name: "Dismiss" });
    expect(confirm).toBeDisabled();
    fireEvent.change(screen.getByLabelText("Why dismiss this finding"), { target: { value: "   " } });
    expect(confirm).toBeDisabled();
    fireEvent.change(screen.getByLabelText("Why dismiss this finding"), { target: { value: "covered by the e2e suite" } });
    expect(confirm).toBeEnabled();
    fireEvent.click(confirm);
    await waitFor(() =>
      expect(posts()).toEqual([{ method: "POST", url: "/api/findings/3/dismiss", body: { reason: "other", note: "covered by the e2e suite" } }]),
    );
  });

  it("Escape closes the menu", async () => {
    await open();
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  });
});
