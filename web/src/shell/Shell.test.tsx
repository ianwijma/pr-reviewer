import { cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { uiStore } from "../keys/ui";
import { baseAi, baseSettings, baseState, FakeEventSource, renderApp } from "../test/harness";
import { expectAllHooked } from "../test/hooks";

const press = (key: string, extra: KeyboardEventInit = {}, target: Element = document.body) => {
  const code = key.length === 1 && /[a-z]/i.test(key) ? `Key${key.toUpperCase()}` : key;
  fireEvent.keyDown(target, { key, code, ...extra });
};

beforeEach(() => {
  document.documentElement.setAttribute("data-prr-theme", "raycast");
  document.documentElement.removeAttribute("data-theme");
});

afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
});

describe("shell", () => {
  it("shows all six nav items with key caps and a disabled AI jobs chip", async () => {
    renderApp({ path: "/inbox" });
    const items = await screen.findAllByRole("link", { name: /g [ibjmls]$/ });
    expect(items.map((a) => a.textContent?.replace(/\s+/g, " ").trim())).toEqual([
      "Inbox g i",
      "Bulk g b",
      "AI jobs g j",
      "Metrics g m",
      "Audit log g l",
      "Settings g s",
    ]);
    expect(items[0]).toHaveAttribute("aria-current", "page");
    // A status pill like the mockup (ai tone, not the flat disabled look); it is not a control.
    const aiJobs = document.querySelector('[data-prr="app.topbar.status.ai-jobs"]');
    expect(aiJobs).toHaveAttribute("data-tone", "ai");
    expect(aiJobs).not.toHaveAttribute("data-disabled");
    expect(aiJobs).not.toHaveAttribute("role", "button");
    expect(document.querySelector('[data-prr="app.topbar.status.theme-toggle.key"]')?.textContent).toBe("⇧T");
  });

  it("redirects / to /connect without an account and to /inbox with one", async () => {
    const a = renderApp({ path: "/", state: { ...baseState, accounts: [] } });
    await waitFor(() => expect(document.querySelector('[data-prr="connect.content"]')).not.toBeNull());
    a.utils.unmount();
    renderApp({ path: "/" });
    await waitFor(() => expect(document.querySelector('[data-prr="inbox.content"]')).not.toBeNull());
  });

  it("shows the first-run bar on connect: no nav, First run and Step 1 of 3", async () => {
    renderApp({ path: "/connect", state: { ...baseState, accounts: [] } });
    expect(await screen.findByText("First run")).toBeInTheDocument();
    expect(screen.getByText("Step 1 of 3")).toBeInTheDocument();
    expect(document.querySelector('[data-prr="app.topbar.nav"]')).toBeNull();
  });

  it("renders the Metrics screen, not the empty box, on /metrics", async () => {
    renderApp({ path: "/metrics" });
    expect(await screen.findByRole("heading", { name: "Metrics" })).toBeInTheDocument();
    expect(screen.queryByText("Comes in a later version")).toBeNull();
    expect(document.querySelector('[data-prr="metrics.content"]')).not.toBeNull();
    expect(document.querySelector('[data-screen="metrics"]')).not.toBeNull();
  });

  it("renders the Bulk screen, not the empty box, on /bulk and /bulk/:id", async () => {
    renderApp({ path: "/bulk" });
    expect(await screen.findByText("Select a cluster")).toBeInTheDocument();
    expect(screen.queryByText("Comes in a later version")).toBeNull();
    expect(document.querySelector('[data-prr="bulk.clusters"]')).not.toBeNull();
    cleanup();
    renderApp({ path: "/bulk/5" });
    await waitFor(() => expect(document.querySelector('[data-prr="bulk.detail"]')).not.toBeNull());
  });

  it("every element rendered by the shell has data-prr", async () => {
    const { utils } = renderApp({ path: "/bulk" });
    await screen.findByText("Select a cluster");
    expectAllHooked(utils.container);
  });

  it("shows the budget dot with a details popover", async () => {
    const h = renderApp({ path: "/inbox" });
    await screen.findByText("Not synced yet");
    h.emit({ type: "budget", budget: { forge: "github", remaining: 4820, limit: 5000, resetAt: "2026-12-08T14:32:00Z", level: "amber", estimated: false } });
    const trigger = await screen.findByRole("button", { name: /rate budget/i });
    expect(trigger).toHaveTextContent("GH 4,820 left");
    expect(trigger.querySelector("[data-ui=dot]")).toHaveAttribute("data-tone", "warn");
    fireEvent.click(trigger);
    expect(await screen.findByText(/4,820 of 5,000 left/)).toBeInTheDocument();
  });
});

describe("rate chips per forge (decision 100)", () => {
  const bbAccount = { id: 2, forge: "bitbucket" as const, host: "bitbucket.org", login: "ianw", tokenKind: "apiToken" as never, createdAt: "2026-01-01T00:00:00Z" };
  const state = { ...baseState, accounts: [...baseState.accounts, bbAccount] };

  it("shows one chip per connected forge; the Bitbucket chip says estimated", async () => {
    const h = renderApp({ path: "/inbox", state });
    await screen.findByText("Not synced yet");
    h.emit({ type: "budget", budget: { forge: "github", remaining: 4820, limit: 5000, resetAt: "2099-01-01T10:00:00Z", level: "green", estimated: false } });
    h.emit({ type: "budget", budget: { forge: "bitbucket", remaining: 640, limit: 900, resetAt: "2099-01-01T10:00:00Z", level: "amber", estimated: true } });
    const gh = await screen.findByRole("button", { name: "GitHub rate budget details" });
    const bb = await screen.findByRole("button", { name: "Bitbucket rate budget details" });
    expect(gh).toHaveTextContent("GH 4,820 left");
    expect(gh).not.toHaveTextContent("estimated");
    expect(bb).toHaveTextContent("BB ~640 left");
    expect(bb).toHaveTextContent("estimated");
    expect(bb.querySelector("[data-ui=dot]")).toHaveAttribute("data-tone", "warn");
    expectAllHooked(document.querySelector('[data-prr="app.topbar"]')!);
    fireEvent.click(bb);
    expect(await screen.findByText(/~640 of 900 left/)).toBeInTheDocument();
  });

  it("hides the chip of a forge that is not connected, and shows the repo cap note", async () => {
    const h = renderApp({
      path: "/inbox",
      state,
      inbox: { prs: [], sectionCounts: {}, repoCounts: {}, budget: null, budgets: [], truncated: [], repoCaps: [{ forge: "bitbucket", polled: 30, total: 45 }] },
    });
    await screen.findByText("Bitbucket: 30 of 45 repos per cycle");
    h.emit({ type: "budget", budget: { forge: "bitbucket", remaining: 640, limit: 900, resetAt: "2099-01-01T10:00:00Z", level: "green", estimated: true } });
    await screen.findByRole("button", { name: "Bitbucket rate budget details" });
    expect(screen.queryByRole("button", { name: "GitHub rate budget details" })).toBeNull();
  });
});

describe("banners", () => {
  it("words Bitbucket banners for Bitbucket", async () => {
    const h = renderApp({ path: "/inbox" });
    await screen.findByText("Not synced yet");
    h.emit({ type: "banner", kind: "tokenInvalid", message: "Bitbucket answered 401.", forge: "bitbucket" } as never);
    expect(await screen.findByText("Bitbucket token stopped working")).toBeInTheDocument();
    h.emit({ type: "budget", budget: { forge: "bitbucket", remaining: 0, limit: 900, resetAt: "2099-01-01T10:00:00Z", level: "red", estimated: true } });
    h.emit({ type: "banner", kind: "rateLimited", message: "Paused.", forge: "bitbucket" } as never);
    expect(await screen.findByText(/Bitbucket rate limit used up\. Resets at/, { selector: "b" })).toBeInTheDocument();
    h.emit({ type: "banner", kind: "offline", message: "Saved data.", forge: "bitbucket" } as never);
    expect(await screen.findByText("Offline: bitbucket.org is not answering")).toBeInTheDocument();
  });

  it("renders token invalid from an SSE event with a Fix link, then clears", async () => {
    const h = renderApp({ path: "/inbox" });
    await screen.findByText("Not synced yet");
    expect(FakeEventSourceCount()).toBe(1);
    h.emit({ type: "banner", kind: "tokenInvalid", message: "GitHub answered 401." });
    const banner = await screen.findByRole("alert");
    expect(banner).toHaveAttribute("data-tone", "bad");
    expect(banner).toHaveTextContent("GitHub answered 401.");
    expect(screen.getByRole("link", { name: "Fix in Settings" })).toHaveAttribute("href", "/settings/accounts");
    h.emit({ type: "bannerCleared" });
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("offline banner retries with POST /api/sync", async () => {
    const h = renderApp({ path: "/inbox" });
    await screen.findByText("Not synced yet");
    h.emit({ type: "banner", kind: "offline", message: "Showing saved data." });
    fireEvent.click(await screen.findByRole("button", { name: "Retry now" }));
    await waitFor(() => expect(h.calls.some((c) => c.method === "POST" && c.path === "/api/sync")).toBe(true));
  });

  it("rate-limited banner shows the reset time and SSO banner links out", async () => {
    const h = renderApp({ path: "/inbox" });
    await screen.findByText("Not synced yet");
    h.emit({ type: "budget", budget: { forge: "github", remaining: 0, limit: 5000, resetAt: "2099-01-01T10:00:00Z", level: "red", estimated: false } });
    h.emit({ type: "banner", kind: "rateLimited", message: "Paused." });
    expect(await screen.findByText(/Resets at/, { selector: "b" })).toBeInTheDocument();
    h.emit({ type: "banner", kind: "ssoRequired", message: "Org needs SSO.", url: "https://github.com/orgs/x/sso" });
    expect(await screen.findByRole("link", { name: "Authorise token" })).toHaveAttribute("href", "https://github.com/orgs/x/sso");
  });
});

describe("keys", () => {
  it("chord `g i` navigates, `g b` too", async () => {
    renderApp({ path: "/metrics" });
    await screen.findByRole("heading", { name: "Metrics" });
    press("g");
    press("i");
    await waitFor(() => expect(document.querySelector('[data-prr="inbox.content"]')).not.toBeNull());
    press("g");
    press("b");
    await waitFor(() => expect(document.querySelector('[data-prr="bulk.clusters"]')).not.toBeNull());
  });

  it("`g r` posts /api/sync", async () => {
    const h = renderApp({ path: "/inbox" });
    await screen.findByText("Not synced yet");
    press("g");
    press("r");
    await waitFor(() => expect(h.calls.some((c) => c.method === "POST" && c.path === "/api/sync")).toBe(true));
  });

  it("ignores keys while typing in an input", async () => {
    renderApp({ path: "/metrics" });
    await screen.findByRole("heading", { name: "Metrics" });
    const input = document.createElement("input");
    document.body.appendChild(input);
    input.focus();
    press("g", {}, input);
    press("i", {}, input);
    await new Promise((r) => setTimeout(r, 20));
    expect(document.querySelector('[data-prr="inbox.content"]')).toBeNull();
    input.remove();
  });

  it("`?` and Mod+K open different overlays; Esc closes; Mod+K works while typing", async () => {
    renderApp({ path: "/inbox" });
    await screen.findByText("Not synced yet");
    const ui = uiStore;
    press("?", { shiftKey: true });
    expect(ui.getState()).toMatchObject({ paletteOpen: false, shortcutsOpen: true });
    press("Escape");
    expect(ui.getState().shortcutsOpen).toBe(false);
    const input = document.createElement("input");
    document.body.appendChild(input);
    press("k", { ctrlKey: true }, input);
    expect(ui.getState()).toMatchObject({ paletteOpen: true, shortcutsOpen: false });
    // While the palette owns the scope, page keys stay silent.
    press("g");
    press("b");
    await new Promise((r) => setTimeout(r, 20));
    expect(document.querySelector('[data-prr="bulk.clusters"]')).toBeNull();
    press("Escape", {}, input);
    expect(ui.getState().paletteOpen).toBe(false);
    input.remove();
  });

  it("`/` focuses the element marked data-prr-focus=search", async () => {
    // On a page without its own search field (the inbox and the bulk screen have one).
    renderApp({ path: "/metrics" });
    await screen.findByText("Not synced yet");
    const input = document.createElement("input");
    input.setAttribute("data-prr-focus", "search");
    document.body.appendChild(input);
    press("/");
    expect(document.activeElement).toBe(input);
    input.remove();
  });

  it("Shift+T cycles the current theme's mode and leaves other themes alone", async () => {
    const h = renderApp({ path: "/inbox" });
    await screen.findByText("Not synced yet");
    press("T", { shiftKey: true, code: "KeyT" });
    await waitFor(() => expect(document.documentElement.getAttribute("data-theme")).toBe("dark"));
    await waitFor(() => expect(h.calls.some((c) => c.method === "PUT" && c.path === "/api/settings")).toBe(true));
    const put = h.calls.find((c) => c.method === "PUT" && c.path === "/api/settings");
    expect(put?.body).toEqual({
      theme: "raycast",
      modes: { raycast: "dark", aqua: "dark" },
      sort: "newestActivity",
      diffLayout: "unified",
      diffContinuous: false,
      hideNoise: true,
      hideWhitespace: false,
      fileOrder: "concern",
      notify: "reviewRequests",
      ai: baseAi,
      risk: { repos: {} },
      riskDefaults: baseSettings.riskDefaults,
      checkout: baseSettings.checkout,
      update: baseSettings.update,
    });
    press("T", { shiftKey: true, code: "KeyT" });
    await waitFor(() => expect(document.documentElement.hasAttribute("data-theme")).toBe(false));
    const last = h.calls.filter((c) => c.method === "PUT").at(-1);
    expect((last?.body as { modes: Record<string, string> }).modes).toEqual({ raycast: "system", aqua: "dark" });
  });
});

function FakeEventSourceCount() {
  return FakeEventSource.instances.length;
}
