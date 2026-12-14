import { cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { shortcuts } from "../../keys/registry";
import { uiStore } from "../../keys/ui";
import { inboxWithPrs, renderWithData } from "../../palette/test-utils";
import { BITBUCKET_TOKEN_URL } from "../../components/BitbucketForm";
import type { AppState } from "../../generated/AppState";
import type { Forge } from "../../generated/Forge";
import type { InboxResponse } from "../../generated/InboxResponse";
import type { RepoOption } from "../../generated/RepoOption";
import { baseState } from "../../test/harness";
import { expectAllHooked } from "../../test/hooks";
import { SETTINGS_TABS } from "./tabs";

beforeEach(() => {
  document.head.querySelectorAll("#prr-theme").forEach((n) => n.remove());
  document.documentElement.setAttribute("data-prr-theme", "raycast");
  document.documentElement.removeAttribute("data-theme");
});

afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
});

async function open(
  tab: string,
  extra: {
    watched?: Array<{ forge?: Forge; owner: string; name: string }>;
    state?: AppState;
    inbox?: InboxResponse;
    repoPages?: RepoOption[][];
    repoWarnings?: string[];
    repoFailOnce?: number;
    repoBadCursorOnce?: number;
    repoFullFails?: boolean;
    repoFullDelayMs?: number;
  } = {},
) {
  const r = renderWithData({ path: `/settings/${tab}`, ...extra });
  await waitFor(() => expect(document.querySelector(`[data-prr="settings.content"][data-tab="${tab}"]`)).not.toBeNull());
  return r;
}

describe("settings", () => {
  it("has all nine tabs with number keys", async () => {
    await open("accounts");
    const items = Array.from(document.querySelectorAll('[data-prr="app.sidebar.item"]')).map((e) => e.textContent?.replace(/\s+/g, " ").trim());
    expect(items).toEqual(SETTINGS_TABS.map((t, i) => `${t.label} ${i + 1}`));
    expect(document.querySelector('[data-prr="app.sidebar.item"][aria-current="true"]')?.textContent).toContain("Accounts");
  });

  it("number keys switch tabs", async () => {
    await open("accounts");
    fireEvent.keyDown(document.body, { key: "6", code: "Digit6" });
    await waitFor(() => expect(document.querySelector('[data-tab="keyboard"]')).not.toBeNull());
  });

  it("disclosure tab is an empty box", async () => {
    const tab = "disclosure";
    await open(tab);
    expect(await screen.findByText("Comes in a later version")).toBeInTheDocument();
  });

  it("Review tab saves the file order", async () => {
    const { calls } = await open("review");
    expect(await screen.findByText("File order in the tree")).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "By concern" })).toHaveAttribute("aria-checked", "true");
    fireEvent.click(screen.getByRole("radio", { name: "By folder" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path === "/api/settings")).toBe(true));
    expect(calls.filter((c) => c.method === "PUT" && c.path === "/api/settings").at(-1)!.body).toMatchObject({ fileOrder: "folder" });
  });

  it("Review tab saves the desktop notification mode", async () => {
    const { calls } = await open("review");
    expect(await screen.findByText("Desktop notifications")).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "Review requests" })).toHaveAttribute("aria-checked", "true");
    fireEvent.click(screen.getByRole("radio", { name: "Off" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path === "/api/settings")).toBe(true));
    expect(calls.filter((c) => c.method === "PUT" && c.path === "/api/settings").at(-1)!.body).toMatchObject({ notify: "off" });
  });

  it("Keyboard tab rows equal the registry entries", async () => {
    await open("keyboard");
    const labels = Array.from(document.querySelectorAll('[data-prr$=".row.label"]')).map((e) => e.textContent);
    expect(labels).toEqual(shortcuts.map((s) => s.label));
    expect(screen.getByText("Read-only in v1")).toBeInTheDocument();
  });

  it("Appearance shows the built-ins and the user theme twitch", async () => {
    await open("appearance");
    expect(await screen.findByText("twitch")).toBeInTheDocument();
    const cards = document.querySelectorAll('[data-prr="settings.appearance.themes.item"]');
    expect(cards).toHaveLength(5);
    const twitch = Array.from(cards).find((c) => c.textContent?.includes("twitch"))!;
    expect(within(twitch as HTMLElement).getByText("Yours")).toBeInTheDocument();
    expect(await screen.findByText("/home/me/.config/prr/themes")).toBeInTheDocument();
    const current = Array.from(cards).find((c) => c.getAttribute("data-selected") !== null)!;
    expect(within(current as HTMLElement).getByText("In use")).toBeInTheDocument();
  });

  it("a mode click on another theme saves only that theme's mode", async () => {
    const { calls } = await open("appearance");
    const gmail = (await screen.findByText("Gmail")).closest('[data-prr="settings.appearance.themes.item"]') as HTMLElement;
    fireEvent.click(within(gmail).getByRole("radio", { name: "Dark" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path === "/api/settings")).toBe(true));
    const put = calls.filter((c) => c.method === "PUT" && c.path === "/api/settings").at(-1)!;
    expect(put.body).toMatchObject({ theme: "raycast", modes: { raycast: "light", aqua: "dark", gmail: "dark" } });
    expect(document.documentElement.getAttribute("data-prr-theme")).toBe("raycast");
  });

  it("Use switches the theme", async () => {
    await open("appearance");
    const linear = (await screen.findByText("Linear")).closest('[data-prr="settings.appearance.themes.item"]') as HTMLElement;
    fireEvent.click(within(linear).getByRole("button", { name: "Use" }));
    await waitFor(() => expect(document.getElementById("prr-theme")?.getAttribute("href")).toBe("/themes/linear.css"));
  });

  it("preview frames keep the page origin (no scripts) and load the theme sheet; a click enlarges", async () => {
    await open("appearance");
    const gmail = (await screen.findByText("Gmail")).closest('[data-prr="settings.appearance.themes.item"]') as HTMLElement;
    const frame = gmail.querySelector("iframe")!;
    expect(frame.getAttribute("sandbox")).toBe("allow-same-origin");
    expect(frame.getAttribute("srcdoc")).toContain(`href="${new URL("/themes/gmail.css", document.baseURI).href}"`);
    fireEvent.click(within(gmail).getByRole("button", { name: "Enlarge Gmail preview" }));
    const dlg = await waitFor(() => {
      const d = document.querySelector('dialog[data-prr="settings.appearance.themes.dialog"]');
      expect(d).not.toBeNull();
      return d as HTMLElement;
    });
    const big = dlg.querySelector("iframe")!;
    expect(big.getAttribute("sandbox")).toBe("allow-same-origin");
    expect(big.getAttribute("srcdoc")).toContain("/themes/gmail.css");
    fireEvent.click(within(dlg).getByRole("button", { name: "Use this theme" }));
    await waitFor(() => expect(document.getElementById("prr-theme")?.getAttribute("href")).toBe("/themes/gmail.css"));
    expect(document.querySelector('dialog[data-prr="settings.appearance.themes.dialog"]')).toBeNull();
  });

  it("Accounts shows the GitHub account, an inert add-account and a live Bitbucket row", async () => {
    await open("accounts");
    expect(await screen.findByText("octo")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Add account" })).toBeDisabled();
    expect(screen.getByText("Bitbucket Cloud")).toBeInTheDocument();
    expect(screen.getByText("Not connected")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Replace token" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Connect" })).toBeDisabled();
    expect(screen.getByRole("img", { name: "Bitbucket" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /Open Atlassian API tokens/ })).toHaveAttribute("href", BITBUCKET_TOKEN_URL);
    expect(document.querySelectorAll('[data-prr="settings.accounts.connected.account.bitbucket.needed.scope"]')).toHaveLength(5);
    const steps = document.querySelectorAll('[data-prr="settings.accounts.connected.account.bitbucket.help"] > li');
    expect(steps).toHaveLength(4);
    expect(steps[2]!.querySelectorAll('[data-prr$="bitbucket.needed.scope"]')).toHaveLength(5);
  });

  it("Accounts connects Bitbucket with email and token", async () => {
    const { calls } = await open("accounts");
    await screen.findByText("octo");
    fireEvent.change(screen.getByLabelText("Atlassian email"), { target: { value: "ian@example.com" } });
    fireEvent.change(screen.getByLabelText("API token"), { target: { value: "ATATT-fake" } });
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await waitFor(() => expect(calls.some((c) => c.method === "POST" && c.path === "/api/accounts/bitbucket")).toBe(true));
    expect(calls.find((c) => c.path === "/api/accounts/bitbucket")!.body).toEqual({ email: "ian@example.com", token: "ATATT-fake" });
  });

  it("Accounts shows a connected Bitbucket account and removes it by forge", async () => {
    const bb = { id: 2, forge: "bitbucket" as const, host: "bitbucket.org", login: "ianb", tokenKind: "apiToken" as never, createdAt: "2026-01-01T00:00:00Z" };
    const { calls } = await open("accounts", { state: { ...baseState, accounts: [...baseState.accounts, bb] } });
    expect(await screen.findByText("ianb")).toBeInTheDocument();
    const acct = document.querySelector('[data-forge="bb"][data-prr="settings.accounts.connected.account"]') as HTMLElement;
    fireEvent.click(within(acct).getByRole("button", { name: "Remove" }));
    fireEvent.click(within(acct).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(calls.some((c) => c.method === "DELETE" && c.path === "/api/accounts/2")).toBe(true));
  });

  it("Accounts Test shows display name, nickname and workspaces, and a failure names the call", async () => {
    const { calls } = await open("accounts");
    await screen.findByText("octo");
    fireEvent.change(screen.getByLabelText("Atlassian email"), { target: { value: "ian@example.com" } });
    fireEvent.change(screen.getByLabelText("API token"), { target: { value: "ATATT-fake" } });
    const acct = document.querySelector('[data-forge="bb"][data-prr="settings.accounts.connected.account"]') as HTMLElement;
    fireEvent.click(within(acct).getByRole("button", { name: "Test" }));
    expect(await screen.findByText("Ian W")).toBeInTheDocument();
    expect(screen.getByText("ianw")).toBeInTheDocument();
    expect(screen.getByText("prr-sandbox")).toBeInTheDocument();
    expect(calls.find((c) => c.path === "/api/accounts/bitbucket/test")!.body).toEqual({ email: "ian@example.com", token: "ATATT-fake" });
    fireEvent.change(screen.getByLabelText("API token"), { target: { value: "FAIL" } });
    fireEvent.click(within(acct).getByRole("button", { name: "Test" }));
    expect(await screen.findByText(/GET \/user\/workspaces failed/)).toBeInTheDocument();
  });

  it("Accounts shows the file-fallback warning only when tokens are in a file", async () => {
    await open("accounts");
    await screen.findByText("octo");
    expect(document.querySelector('[data-prr="settings.accounts.storage.warning"]')).toBeNull();
    cleanup();
    await open("accounts", { state: { ...baseState, secretStore: "file", secretWarning: "No keychain found. Tokens are in tokens.json." } });
    const warn = await waitFor(() => {
      const el = document.querySelector('[data-prr="settings.accounts.storage.warning"]');
      expect(el).not.toBeNull();
      return el as HTMLElement;
    });
    expect(warn).toHaveAttribute("data-tone", "warn");
    expect(warn.textContent).toMatch(/Tokens are in tokens\.json/);
  });

  it("Repos lists watched repos and removes one", async () => {
    const { calls } = await open("repos");
    // The name shows in the watched list and in the AI rules card.
    expect((await screen.findAllByText("acme/infra")).length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("button", { name: "Remove acme/infra" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path === "/api/watched-repos")).toBe(true));
    const put = calls.find((c) => c.method === "PUT" && c.path === "/api/watched-repos")!;
    expect(put.body).toEqual({
      repos: [{ forge: "github", owner: "acme", name: "api" }, { forge: "github", owner: "acme", name: "web" }],
    });
  });

  it("Repos groups by forge, keeps the other forge's repos on remove and shows the cap note", async () => {
    const bb = { id: 2, forge: "bitbucket" as const, host: "bitbucket.org", login: "ianb", tokenKind: "apiToken" as never, createdAt: "2026-01-01T00:00:00Z" };
    const { calls } = await open("repos", {
      state: { ...baseState, accounts: [...baseState.accounts, bb] },
      watched: [{ owner: "acme", name: "api" }, { forge: "bitbucket", owner: "payco", name: "billing" }],
      inbox: { ...inboxWithPrs, repoCaps: [{ forge: "bitbucket", polled: 30, total: 45 }] },
    });
    expect((await screen.findAllByText("payco/billing")).length).toBeGreaterThan(0);
    expect(document.querySelectorAll('[data-prr="settings.repos.watched.forge"]')).toHaveLength(2);
    expect(screen.getByText("Bitbucket: 30 of 45 repos per cycle")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Remove acme/api" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path === "/api/watched-repos")).toBe(true));
    expect(calls.find((c) => c.method === "PUT")!.body).toEqual({ repos: [{ forge: "bitbucket", owner: "payco", name: "billing" }] });
  });

  it("Repos keeps a watched repo with zero PRs when another is removed", async () => {
    const { calls } = await open("repos", {
      watched: [{ owner: "acme", name: "api" }, { owner: "acme", name: "idle" }],
    });
    expect((await screen.findAllByText("acme/idle")).length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("button", { name: "Remove acme/api" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path === "/api/watched-repos")).toBe(true));
    expect(calls.find((c) => c.method === "PUT")!.body).toEqual({ repos: [{ forge: "github", owner: "acme", name: "idle" }] });
  });

  it("Repos picker saves the checked set", async () => {
    const { calls } = await open("repos");
    fireEvent.click(await screen.findByRole("button", { name: "+ Add repo" }));
    fireEvent.click(await screen.findByLabelText(/acme\/docs/));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path === "/api/watched-repos")).toBe(true));
  });

  it("Repos picker pages: first page, Load more, ticks kept, warnings, search sends q", async () => {
    const mk = (from: number, n: number): RepoOption[] =>
      Array.from({ length: n }, (_, k) => ({ owner: "acme", name: `r-${from + k}`, private: false, suggested: false }));
    const { calls } = await open("repos", { repoPages: [mk(1, 2), mk(3, 1)], repoWarnings: ["Bitbucket workspace old skipped: boom"] });
    fireEvent.click(await screen.findByRole("button", { name: "+ Add repo" }));
    fireEvent.click(await screen.findByLabelText(/acme\/r-1/));
    expect(await screen.findByText(/Bitbucket workspace old skipped/)).toBeInTheDocument();
    expect(screen.queryByLabelText(/acme\/r-3/)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Load more" }));
    expect(await screen.findByLabelText(/acme\/r-3/)).toBeInTheDocument();
    expect(screen.getByLabelText(/acme\/r-1/)).toBeChecked();
    expect(document.querySelector("[data-prr='settings.repos.picker.all-loaded']")).not.toBeNull();
    fireEvent.change(screen.getByLabelText("Filter repos"), { target: { value: "r-3" } });
    await waitFor(() => expect(calls.some((c) => c.path.includes("repos/page?q=r-3"))).toBe(true));
    // The tick on r-1 (3 repos were watched already) survives the search even though the new result hides it.
    expect(document.querySelector("[data-prr='settings.repos.picker.header.count']")?.textContent).toBe("4");
  });

  it("Repos picker: a failed next page shows an alert with Retry, no Load more and no 'All repos loaded'", async () => {
    const mk = (from: number, n: number): RepoOption[] =>
      Array.from({ length: n }, (_, k) => ({ owner: "acme", name: `r-${from + k}`, private: false, suggested: false }));
    await open("repos", { repoPages: [mk(1, 2), mk(3, 1)], repoFailOnce: 1 });
    fireEvent.click(await screen.findByRole("button", { name: "+ Add repo" }));
    await screen.findByLabelText(/acme\/r-1/);
    fireEvent.click(screen.getByRole("button", { name: "Load more" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(/GitHub unreachable/);
    expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
    expect(document.querySelector("[data-prr='settings.repos.picker.all-loaded']")).toBeNull();
    fireEvent.click(within(alert).getByRole("button", { name: "Retry" }));
    expect(await screen.findByLabelText(/acme\/r-3/)).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(document.querySelector("[data-prr='settings.repos.picker.all-loaded']")).not.toBeNull();
  });

  it("Repos picker: a badCursor answer on the sentinel path restarts the list from page 1, ticks kept", async () => {
    let fire: (() => void) | undefined;
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        constructor(cb: (e: Array<{ isIntersecting: boolean }>) => void) {
          fire = () => cb([{ isIntersecting: true }]);
        }
        observe() {}
        disconnect() {}
      },
    );
    const mk = (from: number, n: number): RepoOption[] =>
      Array.from({ length: n }, (_, k) => ({ owner: "acme", name: `r-${from + k}`, private: false, suggested: false }));
    const { calls } = await open("repos", { repoPages: [mk(1, 2), mk(3, 1)], repoBadCursorOnce: 1 });
    fireEvent.click(await screen.findByRole("button", { name: "+ Add repo" }));
    fireEvent.click(await screen.findByLabelText(/acme\/r-1/));
    const firstPages = () => calls.filter((c) => c.path.startsWith("/api/forges/github/repos/page") && !c.path.includes("cursor=")).length;
    expect(firstPages()).toBe(1);
    await waitFor(() => expect(fire).toBeDefined());
    fire!();
    await waitFor(() => expect(firstPages()).toBe(2));
    await screen.findByLabelText(/acme\/r-1/);
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByLabelText(/acme\/r-1/)).toBeChecked();
    fireEvent.click(await screen.findByRole("button", { name: "Load more" }));
    expect(await screen.findByLabelText(/acme\/r-3/)).toBeInTheDocument();
  });

  const acmeLogin: AppState = { ...baseState, accounts: baseState.accounts.map((a) => ({ ...a, login: "acme" })) };

  it("Repos picker: 'Watch all my repos' shows its count only after the first page, fetched in the background", async () => {
    const { calls } = await open("repos", { state: acmeLogin });
    fireEvent.click(await screen.findByRole("button", { name: "+ Add repo" }));
    await screen.findByLabelText(/acme\/docs/);
    expect(await screen.findByRole("button", { name: "Watch all my repos (2)" })).toBeInTheDocument();
    const pageAt = calls.findIndex((c) => c.path.startsWith("/api/forges/github/repos/page"));
    const fullAt = calls.findIndex((c) => c.path === "/api/forges/github/repos");
    expect(pageAt).toBeGreaterThanOrEqual(0);
    expect(fullAt).toBeGreaterThan(pageAt);
    fireEvent.click(screen.getByRole("button", { name: "Watch all my repos (2)" }));
    await waitFor(() => expect(document.querySelector("[data-prr='settings.repos.picker.header.count']")?.textContent).toBe("4"));
  });

  it("Repos picker: clicking 'Watch all my repos' while the count loads reuses the one full-list request", async () => {
    const { calls } = await open("repos", { state: acmeLogin, repoFullDelayMs: 150 });
    fireEvent.click(await screen.findByRole("button", { name: "+ Add repo" }));
    await screen.findByLabelText(/acme\/docs/);
    await waitFor(() => expect(calls.some((c) => c.path === "/api/forges/github/repos")).toBe(true));
    fireEvent.click(screen.getByRole("button", { name: "Watch all my repos" }));
    expect(await screen.findByRole("button", { name: "Watch all my repos (2)" })).toBeInTheDocument();
    await waitFor(() => expect(document.querySelector("[data-prr='settings.repos.picker.header.count']")?.textContent).toBe("4"));
    expect(calls.filter((c) => c.path === "/api/forges/github/repos")).toHaveLength(1);
  });

  it("Repos picker: when the full list fails the label has no count and the click still works", async () => {
    const { calls } = await open("repos", { state: acmeLogin, repoFullFails: true });
    fireEvent.click(await screen.findByRole("button", { name: "+ Add repo" }));
    await screen.findByLabelText(/acme\/docs/);
    await waitFor(() => expect(calls.some((c) => c.path === "/api/forges/github/repos")).toBe(true));
    const button = screen.getByRole("button", { name: "Watch all my repos" });
    fireEvent.click(button);
    expect(await screen.findByText(/GitHub unreachable/)).toBeInTheDocument();
    expect(calls.filter((c) => c.path === "/api/forges/github/repos").length).toBeGreaterThanOrEqual(2);
  });

  it("Repos picker select all / none act on the visible rows", async () => {
    await open("repos");
    fireEvent.click(await screen.findByRole("button", { name: "+ Add repo" }));
    await screen.findByLabelText(/acme\/docs/);
    fireEvent.click(screen.getByRole("button", { name: "Select all" }));
    expect(screen.getByRole("status", { name: "" }).textContent).toMatch(/^(\d+) of \1 selected$/);
    fireEvent.click(screen.getByRole("button", { name: "Select none" }));
    expect(screen.getByRole("status", { name: "" }).textContent).toMatch(/^0 of \d+ selected$/);
  });

  it.each(SETTINGS_TABS.map((t) => t.slug))("%s tab: every element has data-prr", async (tab) => {
    await open(tab);
    if (tab === "appearance") await screen.findByText("twitch");
    if (tab === "accounts") await screen.findByText("octo");
    if (tab === "repos") await screen.findAllByText("acme/infra");
    expectAllHooked(document.querySelector('[data-prr="app.sidebar"]')!);
    expectAllHooked(document.querySelector('[data-prr="settings.content"]')!);
  });
});
