import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { shortcuts } from "../keys/registry";
import { uiStore } from "../keys/ui";
import { renderWithData } from "../palette/test-utils";
import { expectAllHooked } from "../test/hooks";

afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
});

async function openOverlay() {
  renderWithData({ path: "/bulk" });
  await waitFor(() => expect(document.querySelector('[data-prr="app.shell"]')).not.toBeNull());
  act(() => uiStore.openShortcuts());
  return await screen.findByRole("dialog", { name: /keyboard shortcuts/i });
}

describe("shortcut overlay", () => {
  it("lists the Global, Inbox, Audit log and PR review groups from the registry, later keys marked", async () => {
    const dialog = await openOverlay();
    const titles = Array.from(dialog.querySelectorAll('[data-prr="shortcuts.group.title"]')).map((e) => e.textContent);
    expect(titles).toEqual(["Global", "Inbox", "Tag popover", "Audit log", "Metrics", "AI jobs", "Bulk", "Start AI review", "PR review"]);
    // M4: `l` (tag) is live in the inbox and the review, `→` is listed for the tag popover.
    const rows = Array.from(dialog.querySelectorAll('[data-prr="shortcuts.group.row"]')).map((r) => r.textContent ?? "");
    expect(rows.filter((r) => r.includes("Tag the PR"))).toHaveLength(2);
    expect(rows.some((r) => r.includes("actions for the tag") && r.includes("→"))).toBe(true);
    expect(dialog.querySelectorAll('[data-prr="shortcuts.group.row"]')).toHaveLength(shortcuts.length);
    const laterCount = shortcuts.filter((s) => s.later).length;
    expect(dialog.querySelectorAll('[data-prr="shortcuts.group.row.later"]')).toHaveLength(laterCount);
  });

  it("is a different element than the palette", async () => {
    const dialog = await openOverlay();
    expect(dialog).toHaveAttribute("data-prr", "shortcuts.dialog");
    expect(document.querySelector('[data-prr="palette.dialog"]')).toBeNull();
    act(() => uiStore.openPalette());
    await waitFor(() => expect(document.querySelector('[data-prr="palette.dialog"]')).not.toBeNull());
    expect(document.querySelector('[data-prr="shortcuts.dialog"]')).toBeNull();
  });

  it("filters with the search box", async () => {
    const dialog = await openOverlay();
    await userEvent.setup().type(within(dialog).getByLabelText("Search keys"), "snooze");
    const rows = Array.from(dialog.querySelectorAll('[data-prr="shortcuts.group.row.label"]')).map((e) => e.textContent);
    expect(rows).toEqual(["Snooze", "Section: Snoozed"]);
  });

  it("closes with ? and with Esc", async () => {
    const dialog = await openOverlay();
    fireEvent.keyDown(dialog, { key: "?" });
    await waitFor(() => expect(uiStore.getState().shortcutsOpen).toBe(false));
    act(() => uiStore.openShortcuts());
    await screen.findByRole("dialog", { name: /keyboard shortcuts/i });
    fireEvent.keyDown(document.body, { key: "Escape", code: "Escape" });
    await waitFor(() => expect(uiStore.getState().shortcutsOpen).toBe(false));
  });

  it("every element has data-prr", async () => {
    await openOverlay();
    expectAllHooked(document.querySelector('[data-prr="shortcuts.stage"]')!);
    expectAllHooked(document.querySelector('[data-prr="shortcuts.scrim"]')!);
  });
});
