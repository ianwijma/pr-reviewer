import { QueryClient } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { LiveStore } from "../../api/events";
import { App } from "../../App";
import type { InboxResponse } from "../../generated/InboxResponse";
import type { LocalUpdate } from "../../generated/LocalUpdate";
import type { PrSummary } from "../../generated/PrSummary";
import { uiStore } from "../../keys/ui";
import { makeRouter } from "../../router";
import { baseSettings, baseState, FakeEventSource } from "../../test/harness";
import { expectAllHooked } from "../../test/hooks";
import { applyLocal, sectionCounts } from "./model";
import { HOUR, makePr } from "./testkit";

beforeAll(() => {
  // jsdom has no layout: give every element a size so the virtual list renders rows.
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 600 });
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 1000 });
});

const press = (key: string, target: Element = document.body) => {
  const code = key.length === 1 && /[a-z]/i.test(key) ? `Key${key.toUpperCase()}` : key;
  fireEvent.keyDown(target, { key, code });
};

const fresh = () => new Date().toISOString();

interface Opts {
  prs?: PrSummary[];
  syncedAt?: string | null;
  inboxStatus?: number;
  truncated?: string[];
  live?: LiveStore;
  watchedRepoCount?: number;
  tokenKind?: "classic" | "fineGrained";
}

function renderInbox(opts: Opts & { path?: string } = {}) {
  const db = { prs: opts.prs ?? [] };
  const calls: Array<{ method: string; path: string; body: unknown }> = [];
  FakeEventSource.instances = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, path, body });
      let data: unknown = {};
      let status = 200;
      if (method === "GET" && path === "/api/state") data = {
        ...baseState,
        watchedRepoCount: opts.watchedRepoCount ?? baseState.watchedRepoCount,
        accounts: baseState.accounts.map((a) => ({ ...a, tokenKind: opts.tokenKind ?? a.tokenKind })),
      };
      else if (method === "GET" && path === "/api/settings") data = baseSettings;
      else if (method === "PUT" && path === "/api/settings") data = body;
      else if (method === "GET" && path === "/api/inbox") {
        if (opts.inboxStatus) {
          status = opts.inboxStatus;
          data = { message: "boom" };
        } else {
          const res: InboxResponse = {
            prs: db.prs,
            sectionCounts: {},
            repoCounts: {},
            budget: null,
            budgets: [],
            repoCaps: [],
            truncated: opts.truncated ?? [],
            ...(opts.syncedAt === null ? {} : { syncedAt: opts.syncedAt ?? fresh() }),
          };
          data = res;
        }
      } else if (method === "POST" && path === "/api/bulk/local") {
        const req = body as { prKeys: string[]; done?: boolean };
        if (req.done !== undefined) for (const k of req.prKeys) db.prs = applyLocal(db.prs, k, { done: req.done });
      } else if (method === "PUT" && path.endsWith("/local")) {
        const key = decodeURIComponent(path.slice("/api/prs/".length, -"/local".length));
        db.prs = applyLocal(db.prs, key, body as LocalUpdate);
      }
      return new Response(JSON.stringify(data), { status, headers: { "content-type": "application/json" } });
    }),
  );
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = makeRouter(createMemoryHistory({ initialEntries: [opts.path ?? "/inbox"] }));
  const utils = render(<App router={router} queryClient={queryClient} live={opts.live ?? new LiveStore()} />);
  return { calls, utils, db, router };
}

const rowEls = () => Array.from(document.querySelectorAll<HTMLElement>('[data-prr="inbox.list.row"]'));
const rowTitles = () => rowEls().map((r) => r.querySelector('[data-prr="inbox.list.row.title.text"]')?.textContent);
const focusedTitle = () =>
  document.querySelector('[data-prr="inbox.list.row"][data-current] [data-prr="inbox.list.row.title.text"]')?.textContent;
const sidebarItem = (label: string) =>
  Array.from(document.querySelectorAll<HTMLElement>('[data-prr="app.sidebar.item"]')).find(
    (a) => a.querySelector('[data-prr="app.sidebar.item.label"]')?.textContent === label,
  )!;

const three = () => [
  makePr(1, { title: "Oldest activity", updatedAt: new Date(Date.now() - 9 * HOUR).toISOString() }),
  makePr(2, { title: "Newest activity", updatedAt: new Date(Date.now() - 1 * HOUR).toISOString() }),
  makePr(3, { title: "Middle activity", updatedAt: new Date(Date.now() - 5 * HOUR).toISOString() }),
];

/** The signed-in test account is `octo`; PRs authored by someone else can be next reviewable. */
const byOthers = (prs: PrSummary[]): PrSummary[] =>
  prs.map((p) => ({ ...p, author: { login: "alice", isBot: false, avatarUrl: null } }));

beforeEach(() => {
  document.documentElement.setAttribute("data-prr-theme", "raycast");
  document.documentElement.removeAttribute("data-theme");
  vi.spyOn(window, "open").mockImplementation(() => null);
});

afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("inbox rows and list", () => {
  it("renders a row per PR in newest-activity order with the mockup fields", async () => {
    renderInbox({ prs: three() });
    await screen.findByText("Newest activity");
    expect(rowTitles()).toEqual(["Newest activity", "Middle activity", "Oldest activity"]);
    const first = rowEls()[0]!;
    const q = (s: string) => first.querySelector(`[data-prr="inbox.list.row.${s}"]`);
    expect(q("title.repo")?.textContent).toBe("acme/web #2");
    expect(q("forge.logo")).not.toBeNull();
    expect(q("author.name")?.textContent).toBe("octo");
    expect(q("size.added")?.textContent).toBe("+10");
    expect(q("size.removed")?.textContent).toBe("−5");
    expect(q("risk")?.textContent).toBe("—");
    expect(q("ci")?.textContent).toBe("✓");
    expect(q("ai.unreviewed")?.textContent).toBe("not reviewed by AI yet");
    expect(q("comments")?.textContent).toBe("💬 3");
    // M5: the checkbox ticks the PR for a bulk AI review.
    expect(q("checkbox")).toHaveAttribute("role", "checkbox");
    expect(q("checkbox")).toHaveAttribute("aria-checked", "false");
  });

  it("marks bots with the bot avatar", async () => {
    renderInbox({ prs: [makePr(1, { author: { login: "dependabot", isBot: true, avatarUrl: null } })] });
    await screen.findByText("PR number 1");
    expect(rowEls()[0]).toHaveAttribute("data-author-kind", "bot");
    expect(rowEls()[0]!.querySelector('[data-ui="avatar"]')).toHaveAttribute("data-kind", "bot");
  });

  it("every rendered element has data-prr", async () => {
    const { utils } = renderInbox({ prs: three() });
    await screen.findByText("Newest activity");
    expectAllHooked(utils.container);
  });
});

describe("sidebar and sections", () => {
  const mixed = () => [
    makePr(1, { section: "reviewRequested", repo: "acme/web" }),
    makePr(2, { section: "reviewRequested", repo: "acme/api" }),
    makePr(3, { section: "mine", title: "My own", repo: "acme/web" }),
    makePr(4, { section: "done", title: "Finished" }),
    makePr(5, { section: "snoozed", title: "Sleeping" }),
    makePr(6, {
      section: "watchedAuthor",
      title: "Their PR",
      watchedBy: [{ group: "Platform", person: "Ada", personId: "{u1}" }],
    }),
  ];

  it("shows seven sections with counts and the repo list with counts", async () => {
    const prs = mixed();
    renderInbox({ prs });
    await screen.findByText("PR number 1");
    const counts = sectionCounts(prs);
    for (const [label, n] of [
      ["Review requested", counts.reviewRequested],
      ["Changes since my review", 0],
      ["Mine", 1],
      ["Watched", 0],
      ["People", 1],
      ["Done", 1],
      ["Snoozed", 1],
    ] as const) {
      expect(sidebarItem(label).querySelector('[data-prr="app.sidebar.item.count"]')?.textContent).toBe(String(n));
    }
    expect(sidebarItem("acme/web").querySelector('[data-prr="app.sidebar.item.count"]')?.textContent).toBe("1");
    expect(sidebarItem("Saved filters")).toHaveAttribute("data-disabled");
    expect(sidebarItem("No repos yet")).toHaveAttribute("data-disabled");
  });

  it("keys 1-7 jump to the sections", async () => {
    renderInbox({ prs: mixed() });
    await screen.findByText("PR number 1");
    press("3");
    await waitFor(() => expect(rowTitles()).toEqual(["My own"]));
    expect(sidebarItem("Mine")).toHaveAttribute("aria-current", "true");
    press("6");
    await waitFor(() => expect(rowTitles()).toEqual(["Finished"]));
    press("7");
    await waitFor(() => expect(rowTitles()).toEqual(["Sleeping"]));
    press("5");
    await waitFor(() => expect(rowTitles()).toEqual(["Their PR"]));
    expect(document.querySelector('[data-prr="inbox.list.row.title.watched"]')).toHaveAttribute("aria-label", "Platform: Ada");
    press("1");
    await waitFor(() => expect(rowTitles()).toEqual(["PR number 2", "PR number 1"]));
  });

  it("an external contributor gets a chip in the author cell, others do not", async () => {
    const utils = renderInbox({ prs: [makePr(1, { externalContributor: true }), makePr(2)] });
    await screen.findByText("PR number 1");
    const chips = document.querySelectorAll('[data-prr="inbox.list.row.author.external"]');
    expect(chips).toHaveLength(1);
    expect(chips[0]).toHaveAttribute("aria-label", "External contributor");
    expect(chips[0]).toHaveTextContent("");
    expect(chips[0]?.closest('[data-prr="inbox.list.row"]')).toHaveAttribute("data-key", makePr(1).prKey);
    expectAllHooked(utils.utils.container);
  });

  it("a bot gets the Bot icon chip and never the external chip; a known AI agent also gets the AI chip", async () => {
    const bot = { login: "dependabot[bot]", isBot: true, avatarUrl: null };
    const ai = { login: "copilot-swe-agent[bot]", isBot: true, avatarUrl: null };
    const utils = renderInbox({ prs: [makePr(1, { author: bot, externalContributor: true }), makePr(2, { author: ai })] });
    await screen.findByText("PR number 1");
    const row = (n: number) => document.querySelector(`[data-key="${makePr(n).prKey}"]`)!;
    expect(row(1).querySelector('[data-prr="inbox.list.row.author.bot"]')).toHaveAttribute("aria-label", "Bot");
    expect(row(1).querySelector('[data-prr="inbox.list.row.author.external"]')).toBeNull();
    expect(row(2).querySelector('[data-prr="inbox.list.row.author.ai"]')).toHaveAttribute("aria-label", "AI-assisted (detected)");
    expectAllHooked(utils.utils.container);
  });

  it("icon chips add no tab stop; their names are part of the row's accessible name; hover shows the name", async () => {
    renderInbox({ prs: [makePr(1, { externalContributor: true })] });
    await screen.findByText("PR number 1");
    const chip = document.querySelector<HTMLElement>('[data-prr="inbox.list.row.author.external"]')!;
    expect(chip.hasAttribute("tabindex")).toBe(false);
    expect(screen.getByRole("option", { name: /External contributor/ })).toBeInTheDocument();
    fireEvent.pointerMove(chip, { pointerType: "mouse" });
    expect(await screen.findByRole("tooltip")).toHaveTextContent("External contributor");
  });

  it("the full author name shows in a tooltip on hover (the cell cuts long names)", async () => {
    const author = { login: "a-very-long-author-login-name", isBot: false, avatarUrl: null };
    renderInbox({ prs: [makePr(1, { author })] });
    await screen.findByText("PR number 1");
    fireEvent.pointerMove(document.querySelector('[data-prr="inbox.list.row.author.name"]')!, { pointerType: "mouse" });
    expect(await screen.findByRole("tooltip")).toHaveTextContent("a-very-long-author-login-name");
  });

  it("clicking a repo filters the list", async () => {
    renderInbox({ prs: mixed() });
    await screen.findByText("PR number 2");
    fireEvent.click(sidebarItem("acme/api"));
    await waitFor(() => expect(rowTitles()).toEqual(["PR number 2"]));
    fireEvent.click(sidebarItem("acme/api"));
    await waitFor(() => expect(rowTitles()).toHaveLength(2));
  });
});

describe("toolbar", () => {
  it("search field is focused by / and filters rows", async () => {
    renderInbox({ prs: three() });
    await screen.findByText("Newest activity");
    press("/");
    const input = document.querySelector<HTMLInputElement>('[data-prr-focus="search"]')!;
    expect(document.activeElement).toBe(input);
    fireEvent.change(input, { target: { value: "middle" } });
    await waitFor(() => expect(rowTitles()).toEqual(["Middle activity"]));
  });

  it("keys do not fire while typing in the search field", async () => {
    const { calls } = renderInbox({ prs: three() });
    await screen.findByText("Newest activity");
    const input = document.querySelector<HTMLInputElement>('[data-prr-focus="search"]')!;
    input.focus();
    press("e", input);
    press("j", input);
    expect(calls.some((c) => c.method === "PUT" && c.path.endsWith("/local"))).toBe(false);
  });

  it("filters by size through the chip menu", async () => {
    renderInbox({ prs: [makePr(1, { title: "Tiny" }), makePr(2, { title: "Huge", additions: 2000 })] });
    await screen.findByText("Tiny");
    fireEvent.click(screen.getByRole("button", { name: /^Size/ }));
    fireEvent.click(await screen.findByRole("menuitemradio", { name: /^XL/ }));
    await waitFor(() => expect(rowTitles()).toEqual(["Huge"]));
  });

  it("sort menu saves the choice in settings and re-orders", async () => {
    const { calls } = renderInbox({
      prs: [
        makePr(1, { title: "Small", additions: 1, updatedAt: new Date(Date.now() - HOUR).toISOString() }),
        makePr(2, { title: "Big", additions: 900, updatedAt: new Date(Date.now() - 5 * HOUR).toISOString() }),
      ],
    });
    await screen.findByText("Small");
    expect(rowTitles()).toEqual(["Small", "Big"]);
    await waitFor(() => expect(screen.getByRole("button", { name: /Updated/ })).toBeInTheDocument());
    fireEvent.click(screen.getByRole("button", { name: /Updated/ }));
    fireEvent.click(await screen.findByRole("menuitemradio", { name: "Size" }));
    await waitFor(() => expect(rowTitles()).toEqual(["Big", "Small"]));
    const put = calls.find((c) => c.method === "PUT" && c.path === "/api/settings");
    expect(put?.body).toMatchObject({ sort: "size", theme: "raycast" });
  });

  it("later filters, group-by and bulk controls are disabled", async () => {
    renderInbox({ prs: byOthers(three()) });
    await screen.findByText("Newest activity");
    const chips = Array.from(document.querySelectorAll('[data-prr="inbox.toolbar.filter"]'));
    expect(chips.find((c) => c.textContent?.startsWith("AI review"))).toHaveAttribute("data-disabled");
    // M6: the Risk filter is live.
    expect(chips.find((c) => c.textContent?.startsWith("Risk"))).not.toHaveAttribute("data-disabled");
    // M4: the Tag filter is live (decision 101).
    expect(document.querySelector('[data-prr="inbox.toolbar.filter-tag"]')).not.toHaveAttribute("data-disabled");
    // M7: group by Cluster is live; Risk grouping stays disabled.
    const groups = Array.from(document.querySelectorAll('[data-prr="inbox.toolbar.group-value"]'));
    expect(groups.find((g) => g.textContent?.startsWith("Cluster"))).not.toHaveAttribute("data-disabled");
    expect(groups.find((g) => g.textContent?.startsWith("Risk"))).toHaveAttribute("data-disabled");
    // M5: Start AI review is live; M7: the other bulk actions are live but need ticked rows (no Merge, decision 12).
    const ai = document.querySelector('[data-prr="inbox.bulkbar.action.ai-review"]');
    expect(ai).not.toBeDisabled();
    const others = document.querySelectorAll(
      '[data-prr^="inbox.bulkbar.action."][data-ui="button"]:not([data-prr="inbox.bulkbar.action.ai-review"])',
    );
    expect(Array.from(others).map((b) => b.getAttribute("data-prr"))).toEqual([
      "inbox.bulkbar.action.done",
      "inbox.bulkbar.action.snooze",
      "inbox.bulkbar.action.tag",
      "inbox.bulkbar.action.approve",
      "inbox.bulkbar.action.request-changes",
      "inbox.bulkbar.action.comment",
    ]);
    others.forEach((b) => expect(b).toBeDisabled());
    // M6: next reviewable is live (the first PR here is new and not a draft).
    expect(document.querySelector('[data-prr="inbox.nextup"]')).not.toHaveAttribute("data-disabled");
    expect(document.querySelector('[data-prr="inbox.preview"]')).toBeNull();
  });

  it("Bitbucket rows carry the Bitbucket logo; the forge filter keeps one forge; the sidebar groups repos by forge", async () => {
    const bb = makePr(9, {
      title: "Bitbucket PR",
      repo: "payco/billing",
      ref: { forge: "bitbucket", host: "bitbucket.org", owner: "payco", repo: "billing", number: 9 },
      prKey: "bitbucket:bitbucket.org/payco/billing#9",
    });
    renderInbox({ prs: [...three(), bb] });
    await screen.findByText("Bitbucket PR");
    expect(rowTitles()).toHaveLength(4);
    const bbRow = rowEls().find((r) => r.textContent?.includes("Bitbucket PR"))!;
    expect(bbRow).toHaveAttribute("data-forge", "bb");
    expect(within(bbRow).getByRole("img", { name: "Bitbucket" })).toBeInTheDocument();
    expect(within(rowEls().find((r) => r.textContent?.includes("Newest activity"))!).getByRole("img", { name: "GitHub" })).toBeInTheDocument();
    expect(sidebarItem("payco/billing")).toHaveAttribute("data-forge", "bb");
    expect(sidebarItem("acme/web")).toHaveAttribute("data-forge", "gh");
    const forge = Array.from(document.querySelectorAll<HTMLElement>('[data-prr="inbox.toolbar.filter"]')).find((c) => c.textContent?.startsWith("Forge"))!;
    expect(forge).not.toHaveAttribute("data-disabled");
    fireEvent.click(forge);
    fireEvent.click(await screen.findByRole("menuitemradio", { name: "Bitbucket" }));
    await waitFor(() => expect(rowTitles()).toEqual(["Bitbucket PR"]));
    expectAllHooked(document.querySelector('[data-prr="inbox.content"]')!);
  });

  it("opens on the first non-empty section when Review requested is empty", async () => {
    renderInbox({ prs: [makePr(1, { title: "My own PR", section: "mine" })] });
    await screen.findByText("My own PR");
  });

  it("an empty section lists the other sections with PRs as links that switch", async () => {
    renderInbox({
      prs: [makePr(1, { title: "My own PR", section: "mine" })],
      path: "/inbox?section=watched",
    });
    const link = await screen.findByText("1 in Mine");
    fireEvent.click(link);
    await screen.findByText("My own PR");
  });

  it("shows the sync error with Retry instead of the skeleton when the first sync failed", async () => {
    const live = new LiveStore();
    renderInbox({ prs: [], syncedAt: null, live });
    await screen.findByLabelText("Loading pull requests");
    act(() => live.apply({ type: "syncError", message: "Bad credentials" }));
    await screen.findByText("Bad credentials");
    expect(screen.getByRole("button", { name: "Retry" })).toBeTruthy();
    expect(screen.queryByLabelText("Loading pull requests")).toBeNull();
  });

  it("Refresh shows Refreshing… until the sync cycle ends, then a status line", async () => {
    const live = new LiveStore();
    renderInbox({ prs: [], live });
    fireEvent.click(await screen.findByRole("button", { name: "Refresh" }));
    act(() => live.apply({ type: "syncStarted" }));
    await screen.findByRole("button", { name: "Refreshing…" });
    act(() => live.apply({ type: "syncDone" }));
    const status = await screen.findByRole("status");
    expect(status.textContent).toBe("Updated just now · 0 pull requests");
  });

  it("shows the stale marker when the last sync is older than 2 minutes", async () => {
    renderInbox({ prs: three(), syncedAt: new Date(Date.now() - 5 * 60_000).toISOString() });
    await screen.findByText("Newest activity");
    expect(document.querySelector('[data-prr="inbox.toolbar.stale"]')?.textContent).toMatch(/Stale: synced 5 min ago/);
  });

  it("warns which searches were cut at 1,000 results", async () => {
    renderInbox({ prs: three(), truncated: ["reviewRequested", "watched"] });
    await screen.findByText("Newest activity");
    const banner = document.querySelector('[data-prr="inbox.truncated"]');
    expect(banner).toHaveAttribute("data-ui", "banner");
    expect(banner?.textContent).toMatch(/Review requested and Watched repos searches were cut off/);
    expectAllHooked(banner as Element);
  });

  it("no truncation warning when nothing was cut", async () => {
    renderInbox({ prs: three() });
    await screen.findByText("Newest activity");
    expect(document.querySelector('[data-prr="inbox.truncated"]')).toBeNull();
  });

  it("no stale marker for a fresh sync", async () => {
    renderInbox({ prs: three() });
    await screen.findByText("Newest activity");
    expect(document.querySelector('[data-prr="inbox.toolbar.stale"]')).toBeNull();
  });
});

describe("keyboard", () => {
  it("j and k move the focused row", async () => {
    renderInbox({ prs: three() });
    await screen.findByText("Newest activity");
    expect(focusedTitle()).toBe("Newest activity");
    press("j");
    await waitFor(() => expect(focusedTitle()).toBe("Middle activity"));
    press("j");
    await waitFor(() => expect(focusedTitle()).toBe("Oldest activity"));
    press("j");
    await waitFor(() => expect(focusedTitle()).toBe("Oldest activity"));
    press("k");
    await waitFor(() => expect(focusedTitle()).toBe("Middle activity"));
  });

  it("w opens Watch author on someone else's PR, not on your own", async () => {
    // Own = the author is the signed-in login (`octo`), whatever section the row is in.
    renderInbox({ prs: [makePr(1, { title: "Mine only" })] });
    await screen.findByText("Mine only");
    press("w");
    await new Promise((r) => setTimeout(r, 50));
    expect(document.querySelector('[data-prr="inbox.watch"]')).toBeNull();
  });

  it("w opens Watch author on a PR by someone else", async () => {
    renderInbox({ prs: byOthers(three()) });
    await screen.findByText("Newest activity");
    press("w");
    await waitFor(() => expect(document.querySelector('[data-prr="inbox.watch"]')).not.toBeNull());
  });

  const realKey = (n: number) => `github:github.com/acme/web#${n}`;
  const withKeys = () => three().map((p, i) => ({ ...p, prKey: realKey(i + 1) }));

  it("Enter opens the focused PR in the review screen (B1, ends decision 73)", async () => {
    const { router } = renderInbox({ prs: withKeys() });
    await screen.findByText("Newest activity");
    press("Enter");
    await waitFor(() => expect(router.state.location.pathname).toBe(`/pr/${encodeURIComponent(realKey(2))}`));
    expect(window.open).not.toHaveBeenCalled();
  });

  it("Space opens the next reviewable PR and freezes the list as the queue (M6)", async () => {
    sessionStorage.clear();
    const prs = byOthers(withKeys()).map((p) => (p.ref.number === 2 ? { ...p, myState: "reviewed" as const } : p));
    const { router } = renderInbox({ prs });
    await screen.findByText("Newest activity");
    expect(document.querySelector('[data-prr="inbox.nextup.target.ref"]')?.textContent).toContain("#3");
    fireEvent.keyDown(document.body, { key: " ", code: "Space" });
    await waitFor(() => expect(router.state.location.pathname).toBe(`/pr/${encodeURIComponent(realKey(3))}`));
    expect(JSON.parse(sessionStorage.getItem("prr.queue") ?? "{}").keys).toEqual([realKey(2), realKey(3), realKey(1)]);
  });

  it("o opens the PR of the row that j moved to", async () => {
    const { router } = renderInbox({ prs: withKeys() });
    await screen.findByText("Newest activity");
    press("j");
    await waitFor(() => expect(focusedTitle()).toBe("Middle activity"));
    press("o");
    await waitFor(() => expect(router.state.location.pathname).toBe(`/pr/${encodeURIComponent(realKey(3))}`));
  });

  it("a click on the title opens the review screen", async () => {
    const { router } = renderInbox({ prs: withKeys() });
    fireEvent.click(await screen.findByText("Oldest activity"));
    await waitFor(() => expect(router.state.location.pathname).toBe(`/pr/${encodeURIComponent(realKey(1))}`));
  });

  it("p is a no-op", async () => {
    const { calls, router } = renderInbox({ prs: three() });
    await screen.findByText("Newest activity");
    const before = calls.length;
    press("p");
    expect(window.open).not.toHaveBeenCalled();
    expect(calls.length).toBe(before);
    expect(router.state.location.pathname).toBe("/inbox");
    expect(focusedTitle()).toBe("Newest activity");
    expect(rowTitles()).toHaveLength(3);
  });

  it("f opens the focused PR in a new tab", async () => {
    renderInbox({ prs: three() });
    await screen.findByText("Newest activity");
    press("j");
    await waitFor(() => expect(focusedTitle()).toBe("Middle activity"));
    press("f");
    expect(window.open).toHaveBeenCalledWith("https://github.com/acme/web/pull/3", "_blank", "noopener,noreferrer");
  });
});

describe("done and snooze", () => {
  it("e marks the focused PR done: calls the API and moves it to Done", async () => {
    const prs = three();
    const { calls } = renderInbox({ prs });
    await screen.findByText("Newest activity");
    press("e");
    await waitFor(() => expect(rowTitles()).toEqual(["Middle activity", "Oldest activity"]));
    const put = calls.find((c) => c.method === "PUT" && c.path.endsWith("/local"));
    expect(put?.path).toBe(`/api/prs/${encodeURIComponent(prs[1]!.prKey)}/local`);
    expect(put?.body).toEqual({ done: true });
    expect(sidebarItem("Done").querySelector('[data-prr="app.sidebar.item.count"]')?.textContent).toBe("1");
    press("6");
    await waitFor(() => expect(rowTitles()).toEqual(["Newest activity"]));
  });

  it("e in Done marks the PR undone", async () => {
    const { calls } = renderInbox({ prs: [makePr(1, { section: "done", title: "Finished" })] });
    await screen.findByText("Inbox zero");
    press("6");
    await screen.findByText("Finished");
    press("e");
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && JSON.stringify(c.body) === '{"done":false}')).toBe(true));
    await waitFor(() => expect(rowTitles()).toEqual([]));
  });

  it("s opens the snooze picker with four choices; picking one calls the API and moves the row", async () => {
    const prs = three();
    const { calls } = renderInbox({ prs });
    await screen.findByText("Newest activity");
    press("s");
    const picker = await screen.findByLabelText("Snooze");
    expect(within(picker).getAllByRole("button").map((b) => b.textContent)).toEqual([
      "1 hour",
      "Tomorrow 9:00",
      "Next Monday 9:00",
      "Until the PR updates",
    ]);
    fireEvent.click(within(picker).getByRole("button", { name: "Until the PR updates" }));
    await waitFor(() => expect(rowTitles()).toEqual(["Middle activity", "Oldest activity"]));
    const put = calls.find((c) => c.method === "PUT" && c.path.endsWith("/local"));
    expect(put?.body).toEqual({ snooze: { untilUpdate: true } });
    await waitFor(() => expect(screen.queryByLabelText("Snooze")).toBeNull());
    press("7");
    await waitFor(() => expect(rowTitles()).toEqual(["Newest activity"]));
  });

  it("a timed snooze sends an ISO time", async () => {
    const { calls } = renderInbox({ prs: three() });
    await screen.findByText("Newest activity");
    press("s");
    fireEvent.click(await screen.findByRole("button", { name: "1 hour" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path.endsWith("/local"))).toBe(true));
    const body = calls.find((c) => c.method === "PUT" && c.path.endsWith("/local"))!.body as LocalUpdate;
    expect(Date.parse(body.snooze!.until!)).toBeGreaterThan(Date.now());
  });

  it("j does not move the focus while the picker is open", async () => {
    renderInbox({ prs: three() });
    await screen.findByText("Newest activity");
    press("s");
    await screen.findByLabelText("Snooze");
    press("j");
    expect(focusedTitle()).toBe("Newest activity");
  });

  it("in Snoozed the picker offers Unsnooze", async () => {
    const { calls } = renderInbox({ prs: [makePr(1, { section: "snoozed", title: "Sleeping" })] });
    await waitFor(() => expect(sidebarItem("Snoozed").querySelector('[data-prr="app.sidebar.item.count"]')?.textContent).toBe("1"));
    press("7");
    await screen.findByText("Sleeping");
    press("s");
    const picker = await screen.findByLabelText("Snooze");
    expect(within(picker).getAllByRole("button").map((b) => b.textContent)).toEqual(["Unsnooze"]);
    fireEvent.click(within(picker).getByRole("button", { name: "Unsnooze" }));
    await waitFor(() => expect(rowTitles()).toEqual([]));
    expect(calls.find((c) => c.method === "PUT" && c.path.endsWith("/local"))?.body).toEqual({ snooze: null });
  });
});

describe("palette search params", () => {
  const mixed = () => [
    makePr(1, { title: "Web review", repo: "acme/web" }),
    makePr(2, { title: "Api review", repo: "acme/api" }),
    makePr(3, { title: "Api mine", repo: "acme/api", section: "mine" }),
  ];

  it("?focus= focuses the row, switching to its section", async () => {
    const { router } = renderInbox({ prs: mixed(), path: `/inbox?focus=${encodeURIComponent("github:github.com:acme:api:3")}` });
    await screen.findByText("Api mine");
    expect(rowTitles()).toEqual(["Api mine"]);
    expect(focusedTitle()).toBe("Api mine");
    await waitFor(() => expect(router.state.location.search).toEqual({}));
  });

  it("?focus= moves the focus to a later row of the current section", async () => {
    renderInbox({
      prs: [
        makePr(1, { title: "First", updatedAt: new Date(Date.now() - 1 * HOUR).toISOString() }),
        makePr(2, { title: "Second", updatedAt: new Date(Date.now() - 2 * HOUR).toISOString() }),
        makePr(3, { title: "Third", updatedAt: new Date(Date.now() - 3 * HOUR).toISOString() }),
      ],
      path: `/inbox?focus=${encodeURIComponent("github:github.com:acme:web:3")}`,
    });
    await screen.findByText("Third");
    expect(focusedTitle()).toBe("Third");
  });

  it("?repo= sets the repo filter", async () => {
    renderInbox({ prs: mixed(), path: "/inbox?repo=acme%2Fapi" });
    await screen.findByText("Api review");
    expect(rowTitles()).toEqual(["Api review"]);
  });

  it("?section= opens that section", async () => {
    renderInbox({ prs: mixed(), path: "/inbox?section=mine" });
    await screen.findByText("Api mine");
    expect(rowTitles()).toEqual(["Api mine"]);
  });
});

describe("states", () => {
  it("shows skeleton rows before the first sync", async () => {
    renderInbox({ prs: [], syncedAt: null });
    const sk = await screen.findByLabelText("Loading pull requests");
    expect(sk.querySelectorAll('[data-ui="skeleton"]').length).toBeGreaterThan(2);
    expect(rowEls()).toHaveLength(0);
  });

  it("shows Inbox zero for an empty section after a sync", async () => {
    renderInbox({ prs: [] });
    expect(await screen.findByText("Inbox zero")).toBeInTheDocument();
    expect(screen.getByText("Nothing needs your review right now.")).toBeInTheDocument();
  });

  it("an all-empty inbox explains likely causes with settings links", async () => {
    renderInbox({ prs: [], watchedRepoCount: 0, tokenKind: "fineGrained" });
    await screen.findByText("Inbox zero");
    expect(screen.getByText(/No repos watched yet/)).toBeInTheDocument();
    expect(screen.getByText(/only cover one owner/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Refresh" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Settings > Repos" }));
    await waitFor(() => expect(screen.queryByText("Inbox zero")).not.toBeInTheDocument());
  });

  it("hides the one-owner cause for a classic token", async () => {
    renderInbox({ prs: [], watchedRepoCount: 2, tokenKind: "classic" });
    await screen.findByText("Inbox zero");
    await screen.findByText(/Nothing here at all/);
    expect(screen.getByText(/open pull request that involves you/)).toBeInTheDocument();
    expect(screen.queryByText(/only cover one owner/)).not.toBeInTheDocument();
  });

  it("hides the no-repos cause when repos are watched", async () => {
    renderInbox({ prs: [], watchedRepoCount: 2 });
    await screen.findByText("Inbox zero");
    expect(screen.queryByText(/No repos watched yet/)).not.toBeInTheDocument();
  });

  it("shows No matches when filters hide everything", async () => {
    renderInbox({ prs: three() });
    await screen.findByText("Newest activity");
    fireEvent.change(document.querySelector('[data-prr-focus="search"]')!, { target: { value: "zzz" } });
    expect(await screen.findByText("No matches")).toBeInTheDocument();
  });

  it("shows an error with Retry when the inbox cannot load", async () => {
    renderInbox({ inboxStatus: 500 });
    const err = await screen.findByRole("alert");
    expect(err).toHaveTextContent("Could not load the inbox.");
    expect(err).toHaveTextContent("boom");
    expect(within(err).getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });

  it("states carry data-prr on every element", async () => {
    const { utils } = renderInbox({ prs: [], syncedAt: null });
    await screen.findByLabelText("Loading pull requests");
    expectAllHooked(utils.container);
  });
});

describe("local tags (M4)", () => {
  const tagged = () => [
    makePr(1, { title: "Tagged one", localTags: ["urgent"], labels: [{ name: "bug", color: "d73a4a" }] }),
    makePr(2, { title: "Plain two" }),
  ];

  it("rows show tag chips before the native labels", async () => {
    renderInbox({ prs: tagged() });
    await screen.findByText("Tagged one");
    const row = document.querySelector('[data-key="github:github.com:acme:web:1"]')!;
    const chips = Array.from(row.querySelectorAll('[data-prr="inbox.list.row.tags"] > [data-ui="chip"]')).map((c) => c.getAttribute("data-kind"));
    expect(chips).toEqual(["tag", "label"]);
    expect(document.querySelector('[data-key="github:github.com:acme:web:2"] [data-prr="inbox.list.row.tags"]')).toBeNull();
  });

  it("the hint bar lists l tag", async () => {
    renderInbox({ prs: tagged() });
    await screen.findByText("Tagged one");
    const items = Array.from(document.querySelectorAll('[data-prr="app.hintbar.item"]')).map((i) => i.textContent?.replace(/\s+/g, " ").trim());
    expect(items).toContain("l tag");
  });

  it("l opens the tag popover on the current row", async () => {
    renderInbox({ prs: tagged() });
    await screen.findByText("Tagged one");
    press("l");
    const dialog = await screen.findByRole("dialog", { name: "Tags for acme/web #1" });
    expect(within(dialog).getByText("Tags")).toBeInTheDocument();
    expect(within(dialog).getByText("bug")).toBeInTheDocument();
  });

  it("the Tag filter narrows the list to PRs with any selected tag", async () => {
    renderInbox({ prs: tagged() });
    await screen.findByText("Plain two");
    fireEvent.click(document.querySelector('[data-prr="inbox.toolbar.filter-tag"]')!);
    const dialog = await screen.findByRole("dialog", { name: "Filter by tag" });
    fireEvent.click(within(dialog).getByRole("option", { name: /urgent/ }));
    await waitFor(() => expect(screen.queryByText("Plain two")).toBeNull());
    expect(screen.getByText("Tagged one")).toBeInTheDocument();
    expect(document.querySelector('[data-prr="inbox.toolbar.filter-tag"]')).toHaveTextContent("Tag: 1");
    fireEvent.click(within(dialog).getByRole("option", { name: /No tag/ }));
    await waitFor(() => expect(screen.getByText("Plain two")).toBeInTheDocument());
  });
});

describe("inbox bulk (M7)", () => {
  const lodash = { id: 5, title: "Bump lodash", kind: "bot_bump" } as const;
  const same = { id: 6, title: "Same title", kind: "same_title" } as const;
  const boxOf = (title: string) =>
    rowEls().find((r) => r.textContent?.includes(title))!.querySelector<HTMLElement>('[data-prr="inbox.list.row.checkbox"]')!;
  const ticked = () => rowEls().filter((r) => r.querySelector('[data-prr="inbox.list.row.checkbox"]')?.getAttribute("aria-checked") === "true");
  const count = () => document.querySelector('[data-prr="inbox.bulkbar.count"]')?.textContent;
  const bar = (id: string) => document.querySelector<HTMLButtonElement>(`[data-prr="inbox.bulkbar.action.${id}"]`)!;
  const bulkCalls = (calls: Array<{ method: string; path: string; body: unknown }>, path: string) =>
    calls.filter((c) => c.method === "POST" && c.path === path);

  it("x ticks and unticks the focused row", async () => {
    renderInbox({ prs: byOthers(three()) });
    await screen.findByText("Newest activity");
    expect(count()).toBe("0 selected");
    press("x");
    expect(ticked().map((r) => r.textContent)).toHaveLength(1);
    expect(ticked()[0]).toHaveAttribute("data-current");
    expect(count()).toBe("1 selected");
    press("x");
    expect(ticked()).toHaveLength(0);
  });

  it("Shift+click ticks the range from the last ticked row", async () => {
    renderInbox({ prs: byOthers(three()) });
    await screen.findByText("Newest activity");
    fireEvent.click(boxOf("Newest activity"));
    fireEvent.click(boxOf("Oldest activity"), { shiftKey: true });
    expect(count()).toBe("3 selected");
    expect(ticked()).toHaveLength(3);
  });

  it("the header checkbox selects all visible rows, and clears them again", async () => {
    renderInbox({ prs: byOthers(three()) });
    await screen.findByText("Newest activity");
    const all = screen.getByRole("checkbox", { name: "Select all visible" });
    fireEvent.click(all);
    expect(count()).toBe("3 selected");
    expect(all).toHaveAttribute("aria-checked", "true");
    fireEvent.click(all);
    expect(count()).toBe("0 selected");
  });

  it("a filter change drops ticked rows that are no longer shown", async () => {
    renderInbox({ prs: byOthers(three()) });
    await screen.findByText("Newest activity");
    fireEvent.click(screen.getByRole("checkbox", { name: "Select all visible" }));
    expect(count()).toBe("3 selected");
    act(() => uiStore.setInboxSearch("Oldest"));
    await waitFor(() => expect(rowTitles()).toEqual(["Oldest activity"]));
    expect(count()).toBe("1 selected");
  });

  it("Done acts at once on the ticked rows through the bulk call, with no dialog", async () => {
    const { calls } = renderInbox({ prs: byOthers(three()) });
    await screen.findByText("Newest activity");
    expect(bar("done")).toBeDisabled();
    fireEvent.click(boxOf("Newest activity"));
    fireEvent.click(boxOf("Middle activity"));
    expect(bar("done")).not.toBeDisabled();
    fireEvent.click(bar("done"));
    await waitFor(() => expect(bulkCalls(calls, "/api/bulk/local")).toHaveLength(1));
    const body = bulkCalls(calls, "/api/bulk/local")[0]!.body as { prKeys: string[]; done: boolean };
    expect(body.done).toBe(true);
    expect(body.prKeys.sort()).toEqual(["github:github.com:acme:web:2", "github:github.com:acme:web:3"]);
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => expect(rowTitles()).toEqual(["Oldest activity"]));
  });

  it("Snooze opens the inline popover and sends snoozeUntil for the ticked rows", async () => {
    const { calls } = renderInbox({ prs: byOthers(three()) });
    await screen.findByText("Newest activity");
    fireEvent.click(screen.getByRole("checkbox", { name: "Select all visible" }));
    fireEvent.click(bar("snooze"));
    const items = await screen.findAllByText(/1 hour|Tomorrow|Next Monday|Until the PR updates/);
    expect(items.map((i) => i.textContent)).not.toContain("Until the PR updates");
    fireEvent.click(screen.getByText("1 hour"));
    await waitFor(() => expect(bulkCalls(calls, "/api/bulk/local")).toHaveLength(1));
    const body = bulkCalls(calls, "/api/bulk/local")[0]!.body as { prKeys: string[]; snoozeUntil: string };
    expect(body.prKeys).toHaveLength(3);
    expect(typeof body.snoozeUntil).toBe("string");
  });

  it("Tag opens the tag popover for the ticked rows", async () => {
    renderInbox({ prs: byOthers(three()) });
    await screen.findByText("Newest activity");
    fireEvent.click(boxOf("Newest activity"));
    fireEvent.click(boxOf("Middle activity"));
    fireEvent.click(bar("tag"));
    expect(await screen.findByRole("dialog", { name: /Tags for/ })).toBeInTheDocument();
  });

  it.each([
    ["approve", "approve"],
    ["request-changes", "request_changes"],
    ["comment", "comment"],
  ] as const)("%s opens the bulk dialog and asks the server for a preview of the ticked rows", async (id, action) => {
    const { calls } = renderInbox({ prs: byOthers(three()) });
    await screen.findByText("Newest activity");
    fireEvent.click(boxOf("Newest activity"));
    fireEvent.click(boxOf("Oldest activity"));
    fireEvent.click(bar(id));
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    await waitFor(() => expect(bulkCalls(calls, "/api/bulk/preview").length).toBeGreaterThan(0));
    const body = bulkCalls(calls, "/api/bulk/preview")[0]!.body as { action: string; prKeys: string[] };
    expect(body.action).toBe(action);
    expect(body.prKeys).toHaveLength(2);
  });

  it("one ticked PR also opens the bulk dialog (the review screen's submit dialog is not reachable from the inbox)", async () => {
    const { calls } = renderInbox({ prs: byOthers(three()) });
    await screen.findByText("Newest activity");
    fireEvent.click(boxOf("Newest activity"));
    fireEvent.click(bar("approve"));
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    await waitFor(() => expect(bulkCalls(calls, "/api/bulk/preview")[0]?.body).toMatchObject({ action: "approve" }));
  });

  it("the cluster badge shows the first title and +N, with every title in the tooltip", async () => {
    renderInbox({
      prs: byOthers([
        makePr(1, { title: "Two clusters", clusters: [lodash, same] }),
        makePr(2, { title: "One cluster", clusters: [lodash] }),
        makePr(3, { title: "No cluster" }),
      ]),
    });
    await screen.findByText("Two clusters");
    const badge = (title: string) => rowEls().find((r) => r.textContent?.includes(title))!.querySelector<HTMLElement>('[data-prr="inbox.list.row.title.cluster"]');
    expect(badge("Two clusters")).toHaveTextContent("Bump lodash+1");
    expect(badge("Two clusters")).toHaveAttribute("title", "Bump lodash\nSame title");
    expect(badge("One cluster")).toHaveTextContent("Bump lodash");
    expect(badge("One cluster")?.querySelector('[data-prr="inbox.list.row.title.cluster.more"]')).toBeNull();
    expect(badge("No cluster")).toBeNull();
  });

  it("group by Cluster lists a row under each of its clusters and the rest under Not in a cluster", async () => {
    renderInbox({
      prs: byOthers([
        makePr(1, { title: "Two clusters", clusters: [lodash, same] }),
        makePr(2, { title: "One cluster", clusters: [lodash] }),
        makePr(3, { title: "No cluster" }),
      ]),
    });
    await screen.findByText("Two clusters");
    fireEvent.click(screen.getByRole("button", { name: /Cluster ▾/ }));
    await waitFor(() => expect(document.querySelectorAll('[data-prr="inbox.list.cluster"]')).toHaveLength(3));
    const lines = Array.from(
      document.querySelectorAll('[data-prr="inbox.list.cluster"], [data-prr="inbox.list.row"]'),
    )
      .sort((a, b) => Number(/translateY\((\d+)/.exec((a as HTMLElement).style.transform)?.[1]) - Number(/translateY\((\d+)/.exec((b as HTMLElement).style.transform)?.[1]))
      .map((el) => (el.getAttribute("data-prr") === "inbox.list.cluster" ? `# ${el.querySelector('[data-prr="inbox.list.cluster.title"]')?.textContent}` : el.querySelector('[data-prr="inbox.list.row.title.text"]')?.textContent));
    expect(lines.filter((l) => l === "Two clusters")).toHaveLength(2);
    expect(lines.filter((l) => l?.startsWith("# "))).toEqual(["# Bump lodash", "# Same title", "# Not in a cluster"]);
    expect(lines[lines.length - 1]).toBe("No cluster");
  });

  it("c opens the focused row's first cluster; with none it shows a hint and stays", async () => {
    const { router } = renderInbox({
      prs: byOthers([makePr(1, { title: "Two clusters", clusters: [lodash, same], updatedAt: new Date(Date.now() - HOUR).toISOString() }), makePr(2, { title: "No cluster", updatedAt: new Date(Date.now() - 5 * HOUR).toISOString() })]),
    });
    await screen.findByText("Two clusters");
    press("j");
    await waitFor(() => expect(focusedTitle()).toBe("No cluster"));
    press("c");
    expect(await screen.findByText("This PR is not in a cluster")).toBeInTheDocument();
    expect(router.state.location.pathname).toBe("/inbox");
    press("k");
    await waitFor(() => expect(focusedTitle()).toBe("Two clusters"));
    press("c");
    await waitFor(() => expect(router.state.location.pathname).toBe("/bulk/5"));
  });

  it("Shift+G opens the focused row's first cluster; with none it shows a hint", async () => {
    const { router } = renderInbox({
      prs: byOthers([makePr(1, { title: "Two clusters", clusters: [lodash, same], updatedAt: new Date(Date.now() - HOUR).toISOString() }), makePr(2, { title: "No cluster", updatedAt: new Date(Date.now() - 5 * HOUR).toISOString() })]),
    });
    await screen.findByText("Two clusters");
    press("j");
    await waitFor(() => expect(focusedTitle()).toBe("No cluster"));
    fireEvent.keyDown(document.body, { key: "G", code: "KeyG", shiftKey: true });
    expect(await screen.findByText("This PR is not in a cluster")).toBeInTheDocument();
    press("k");
    await waitFor(() => expect(focusedTitle()).toBe("Two clusters"));
    fireEvent.keyDown(document.body, { key: "G", code: "KeyG", shiftKey: true });
    await waitFor(() => expect(router.state.location.pathname).toBe("/bulk/5"));
  });

  describe("cluster group headers", () => {
    const six = () => Array.from({ length: 6 }, (_, i) => makePr(i + 1, { title: `Member ${i + 1}`, clusters: [lodash] }));
    const header = (cluster: string) => document.querySelector<HTMLElement>(`[data-prr="inbox.list.cluster"][data-cluster="${cluster}"]`)!;
    const group = async (prs = six()) => {
      const r = renderInbox({ prs: byOthers(prs) });
      await screen.findByText("Member 1");
      fireEvent.click(screen.getByRole("button", { name: /Cluster ▾/ }));
      await waitFor(() => expect(header("5")).not.toBeNull());
      return r;
    };

    it("shows Review as group, the c key and open, and the first four rows with a see-all line", async () => {
      const { router } = await group();
      const h = header("5");
      expect(h.querySelector('[data-prr="inbox.list.cluster.action"]')).toHaveTextContent("Review as group… ⇧G");
      expect(h.querySelector('[data-prr="inbox.list.cluster.key"]')).toHaveTextContent("c");
      expect(rowEls()).toHaveLength(4);
      const more = document.querySelector('[data-prr="inbox.list.cluster-more"]')!;
      expect(more).toHaveTextContent("+ 2 more in this cluster");
      expect(more).toHaveTextContent("see all 6");
      fireEvent.click(more.querySelector('[data-prr="inbox.list.cluster-more.action"]')!);
      await waitFor(() => expect(router.state.location.pathname).toBe("/bulk/5"));
    });

    it("Review as group and open both go to /bulk/<id>", async () => {
      const { router } = await group();
      fireEvent.click(header("5").querySelector('[data-prr="inbox.list.cluster.action"]')!);
      await waitFor(() => expect(router.state.location.pathname).toBe("/bulk/5"));
    });

    it("open goes to /bulk/<id>", async () => {
      const { router } = await group();
      fireEvent.click(header("5").querySelector('[data-prr="inbox.list.cluster.state"]')!);
      await waitFor(() => expect(router.state.location.pathname).toBe("/bulk/5"));
    });

    it("no see-all line when the group fits", async () => {
      await group(six().slice(0, 4));
      expect(document.querySelector('[data-prr="inbox.list.cluster-more"]')).toBeNull();
    });

    it("select all and range ticking cover only the shown rows, and hiding a ticked row unticks it", async () => {
      await group();
      const bulkCount = () => document.querySelector('[data-prr="inbox.bulkbar.count"]')?.textContent;
      fireEvent.click(screen.getByRole("checkbox", { name: "Select all visible" }));
      expect(bulkCount()).toBe("4 selected");
      fireEvent.click(screen.getByRole("checkbox", { name: "Select all visible" }));
      const boxes = () => rowEls().map((r) => r.querySelector<HTMLElement>('[data-prr="inbox.list.row.checkbox"]')!);
      fireEvent.click(boxes()[0]!);
      fireEvent.click(boxes()[3]!, { shiftKey: true });
      expect(bulkCount()).toBe("4 selected");
      fireEvent.click(header("5").querySelector('[data-prr="inbox.list.cluster.toggle"]')!);
      await waitFor(() => expect(rowEls()).toHaveLength(0));
      expect(bulkCount()).toBe("0 selected");
    });

    it("the chevron collapses and expands the group", async () => {
      await group();
      fireEvent.click(header("5").querySelector('[data-prr="inbox.list.cluster.toggle"]')!);
      await waitFor(() => expect(rowEls()).toHaveLength(0));
      expect(header("5")).toHaveTextContent("6 PRs · collapsed");
      expect(document.querySelector('[data-prr="inbox.list.cluster-more"]')).toBeNull();
      fireEvent.click(header("5").querySelector('[data-prr="inbox.list.cluster.toggle"]')!);
      await waitFor(() => expect(rowEls()).toHaveLength(4));
    });
  });
});
