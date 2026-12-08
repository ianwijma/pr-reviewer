import { cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { shortcuts } from "../../keys/registry";
import { uiStore } from "../../keys/ui";
import { renderWithData } from "../../palette/test-utils";
import type { AppState } from "../../generated/AppState";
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

async function open(tab: string, extra: { watched?: Array<{ owner: string; name: string }>; state?: AppState } = {}) {
  const r = renderWithData({ path: `/settings/${tab}`, ...extra });
  await waitFor(() => expect(document.querySelector(`[data-prr="settings.content"][data-tab="${tab}"]`)).not.toBeNull());
  return r;
}

describe("settings", () => {
  it("has all eight tabs with number keys", async () => {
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

  it.each(["ai", "review", "disclosure", "data"])("%s tab is an empty box", async (tab) => {
    await open(tab);
    expect(await screen.findByText("Comes in a later version")).toBeInTheDocument();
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

  it("Accounts shows the account, an inert add-account and a disabled Bitbucket row", async () => {
    await open("accounts");
    expect(await screen.findByText("octo")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Add account" })).toBeDisabled();
    expect(screen.getByText("Bitbucket Cloud")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Replace token" })).toBeDisabled();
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
    expect(await screen.findByText("acme/infra")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Remove acme/infra" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path === "/api/watched-repos")).toBe(true));
    const put = calls.find((c) => c.method === "PUT" && c.path === "/api/watched-repos")!;
    expect(put.body).toEqual({ repos: [{ owner: "acme", name: "api" }, { owner: "acme", name: "web" }] });
  });

  it("Repos keeps a watched repo with zero PRs when another is removed", async () => {
    const { calls } = await open("repos", {
      watched: [{ owner: "acme", name: "api" }, { owner: "acme", name: "idle" }],
    });
    expect(await screen.findByText("acme/idle")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Remove acme/api" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path === "/api/watched-repos")).toBe(true));
    expect(calls.find((c) => c.method === "PUT")!.body).toEqual({ repos: [{ owner: "acme", name: "idle" }] });
  });

  it("Repos picker saves the checked set", async () => {
    const { calls } = await open("repos");
    fireEvent.click(await screen.findByRole("button", { name: "+ Add repo" }));
    fireEvent.click(await screen.findByLabelText(/acme\/docs/));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path === "/api/watched-repos")).toBe(true));
  });

  it.each(SETTINGS_TABS.map((t) => t.slug))("%s tab: every element has data-prr", async (tab) => {
    await open(tab);
    if (tab === "appearance") await screen.findByText("twitch");
    if (tab === "accounts") await screen.findByText("octo");
    if (tab === "repos") await screen.findByText("acme/infra");
    expectAllHooked(document.querySelector('[data-prr="app.sidebar"]')!);
    expectAllHooked(document.querySelector('[data-prr="settings.content"]')!);
  });
});
