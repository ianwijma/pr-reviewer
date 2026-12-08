import { act, cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { uiStore } from "../keys/ui";
import { expectAllHooked } from "../test/hooks";
import { fuzzyScore } from "./fuzzy";
import { renderWithData } from "./test-utils";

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

async function openPalette() {
  renderWithData({ path: "/inbox" });
  await screen.findByRole("navigation");
  await waitFor(() => expect(document.querySelector('[data-prr="app.shell"]')).not.toBeNull());
  act(() => uiStore.openPalette());
  const input = await screen.findByPlaceholderText(/type a command/i);
  return { input, user: userEvent.setup() };
}

const dialog = () => document.querySelector<HTMLElement>('[data-prr="palette.dialog"]')!;
const labels = () => Array.from(document.querySelectorAll('[data-prr="palette.item.label"]')).map((e) => e.textContent);
const hasPr = (title: string) => labels().includes(title);

describe("fuzzyScore", () => {
  it("matches substrings of any field and loose subsequences of the label", () => {
    expect(fuzzyScore("#4412", ["Fix", "#4412", "acme/api"])).toBeGreaterThan(0);
    expect(fuzzyScore("acme/api", ["Fix", "#4412", "acme/api"])).toBeGreaterThan(0);
    expect(fuzzyScore("frt", ["Fix flaky retry"])).toBeGreaterThan(0);
    expect(fuzzyScore("zzz", ["Fix flaky retry", "#4412"])).toBe(0);
  });
});

describe("palette", () => {
  it("finds a PR by #id", async () => {
    const { input, user } = await openPalette();
    await waitFor(() => expect(hasPr("Reverse proxy timeout fix")).toBe(true));
    await user.type(input, "#301");
    await waitFor(() => expect(hasPr("Fix flaky retry loop")).toBe(false));
    expect(hasPr("Reverse proxy timeout fix")).toBe(true);
    expect(hasPr("Bump reviewdog to v0.20")).toBe(false);
  });

  it("finds PRs by repo", async () => {
    const { input, user } = await openPalette();
    await user.type(input, "acme/web");
    await waitFor(() => expect(hasPr("Fix flaky retry loop")).toBe(false));
    expect(hasPr("Bump reviewdog to v0.20")).toBe(true);
    expect(document.querySelector('[data-prr="palette.item.ref"]')?.textContent).toBe("acme/web #2277");
  });

  it("selecting a PR closes the palette", async () => {
    const { input, user } = await openPalette();
    await user.type(input, "#301{Enter}");
    await waitFor(() => expect(uiStore.getState().paletteOpen).toBe(false));
  });

  it("lists later actions disabled", async () => {
    await openPalette();
    const item = await within(dialog()).findByText("Start AI review…");
    expect(item.closest('[data-prr="palette.item"]')).toHaveAttribute("data-disabled", "true");
  });

  it("theme step applies a theme: saves it and points the theme link at it", async () => {
    const { input, user } = await openPalette();
    await user.type(input, "switch theme{Enter}");
    await screen.findByPlaceholderText("Switch theme…");
    expect(labels()).toContain("Theme: twitch");
    await user.type(screen.getByPlaceholderText("Switch theme…"), "gmail{Enter}");
    await waitFor(() => expect(document.getElementById("prr-theme")?.getAttribute("href")).toBe("/themes/gmail.css"));
    expect(document.documentElement.getAttribute("data-prr-theme")).toBe("gmail");
    await waitFor(() => expect(uiStore.getState().paletteOpen).toBe(false));
  });

  it("applies a user theme through its /themes/user path", async () => {
    const { input, user } = await openPalette();
    await user.type(input, "switch theme{Enter}");
    await user.type(await screen.findByPlaceholderText("Switch theme…"), "twitch{Enter}");
    await waitFor(() => expect(document.getElementById("prr-theme")?.getAttribute("href")).toBe("/themes/user/twitch.css"));
  });

  it("mode sub-list changes only the current theme's mode", async () => {
    const { input, user } = await openPalette();
    const { calls } = { calls: (globalThis.fetch as unknown as { mock: { calls: unknown[][] } }).mock.calls };
    await user.type(input, "theme mode{Enter}");
    await user.type(await screen.findByPlaceholderText(/Mode for/), "dark{Enter}");
    await waitFor(() => expect(document.documentElement.getAttribute("data-theme")).toBe("dark"));
    const put = calls.filter((c) => (c[1] as RequestInit | undefined)?.method === "PUT" && c[0] === "/api/settings").at(-1);
    const body = JSON.parse(String((put?.[1] as RequestInit).body));
    expect(body.theme).toBe("raycast");
    expect(body.modes).toEqual({ raycast: "dark", aqua: "dark" });
    expect(document.documentElement.getAttribute("data-prr-theme")).toBe("raycast");
  });

  it("every element of the palette has data-prr", async () => {
    await openPalette();
    await within(dialog()).findByText("Start AI review…");
    expectAllHooked(document.querySelector('[data-prr="palette.stage"]')!);
    expectAllHooked(document.querySelector('[data-prr="palette.scrim"]')!);
  });
});
