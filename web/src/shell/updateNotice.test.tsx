import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { UpdateView } from "../generated/UpdateView";
import { enginesOk, renderAi } from "../test/aiHarness";
import { baseSettings } from "../test/harness";
import { expectAllHooked } from "../test/hooks";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const offer: UpdateView = {
  current: "0.1.0",
  available: { version: "0.2.0", prerelease: false, notesUrl: "https://github.com/ianwijma/pr-reviewer/releases/tag/v0.2.0" },
  canInstall: true,
};

/** A fake update server: the view changes with each action, like the real routes. */
function updateServer(start: UpdateView) {
  let view = start;
  const extra = (method: string, path: string): unknown => {
    if (method === "GET" && path === "/api/update") return view;
    if (method === "POST" && path === "/api/update/install") return (view = { ...view, available: null, installed: "0.2.0" });
    if (method === "POST" && path === "/api/update/skip") return (view = { ...view, available: null });
    if (method === "POST" && path === "/api/update/later") return (view = { ...view, available: null, installed: undefined });
    if (method === "POST" && path === "/api/update/restart") return { ok: true };
    return undefined;
  };
  return { extra, set: (v: UpdateView) => (view = v) };
}

const noticeEl = () => document.querySelector('[data-prr="app.banners.update"]') as HTMLElement | null;

describe("update notice", () => {
  it("says which version is available and offers Install, Skip this version and Later, in that order", async () => {
    const s = updateServer(offer);
    renderAi({ path: "/inbox", engines: enginesOk, extra: s.extra });
    const title = await screen.findByText("prr 0.2.0 is available");
    const el = noticeEl()!;
    expect(el).toHaveAttribute("data-ui", "banner");
    expect(el).toHaveAttribute("data-tone", "info");
    expect(title).toBeInTheDocument();
    expect(within(el).getAllByRole("button").map((b) => b.textContent)).toEqual(["Install", "Skip this version", "Later"]);
    expect(within(el).getByRole("link", { name: "Release notes" })).toHaveAttribute("href", offer.available!.notesUrl);
    expect(el).toHaveTextContent("You have 0.1.0");
    expectAllHooked(el);
    expectAllHooked(document.querySelector('[data-prr="app.banners"]')!);
  });

  it("shows nothing when there is nothing to offer, and marks a pre-release", async () => {
    const s = updateServer({ current: "0.1.0", available: null, canInstall: true });
    renderAi({ path: "/inbox", engines: enginesOk, extra: s.extra });
    await screen.findByText("Not synced yet");
    expect(noticeEl()).toBeNull();
    cleanup();
    const p = updateServer({ ...offer, available: { ...offer.available!, version: "0.2.0-rc.1", prerelease: true } });
    renderAi({ path: "/inbox", engines: enginesOk, extra: p.extra });
    expect(await screen.findByText("prr 0.2.0-rc.1 is available (pre-release)")).toBeInTheDocument();
  });

  it("Skip this version posts the skip and the notice goes away", async () => {
    const user = userEvent.setup();
    const s = updateServer(offer);
    const h = renderAi({ path: "/inbox", engines: enginesOk, extra: s.extra });
    await screen.findByText("prr 0.2.0 is available");
    await user.click(screen.getByRole("button", { name: "Skip this version" }));
    await waitFor(() => expect(noticeEl()).toBeNull());
    expect(h.calls.filter((c) => c.method === "POST").map((c) => c.path)).toContain("/api/update/skip");
  });

  it("Later posts later and the notice goes away", async () => {
    const user = userEvent.setup();
    const s = updateServer(offer);
    const h = renderAi({ path: "/inbox", engines: enginesOk, extra: s.extra });
    await screen.findByText("prr 0.2.0 is available");
    await user.click(screen.getByRole("button", { name: "Later" }));
    await waitFor(() => expect(noticeEl()).toBeNull());
    expect(h.calls.filter((c) => c.method === "POST").map((c) => c.path)).toContain("/api/update/later");
  });

  it("Install leads to the restart question: Restart now and Later", async () => {
    const user = userEvent.setup();
    const s = updateServer(offer);
    const h = renderAi({ path: "/inbox", engines: enginesOk, extra: s.extra });
    await screen.findByText("prr 0.2.0 is available");
    await user.click(screen.getByRole("button", { name: "Install" }));
    expect(await screen.findByText("prr 0.2.0 is installed")).toBeInTheDocument();
    const el = noticeEl()!;
    expect(within(el).getAllByRole("button").map((b) => b.textContent)).toEqual(["Restart now", "Later"]);
    expect(el).toHaveTextContent("backed up");
    expectAllHooked(el);
    expect(h.calls.some((c) => c.method === "POST" && c.path === "/api/update/install")).toBe(true);
    // Later on the restart question hides it.
    await user.click(within(el).getByRole("button", { name: "Later" }));
    await waitFor(() => expect(noticeEl()).toBeNull());
  });

  it("Restart now shows that prr restarts and ends when the new version answers", async () => {
    const user = userEvent.setup();
    const s = updateServer({ current: "0.1.0", available: null, canInstall: true, installed: "0.2.0" });
    const h = renderAi({ path: "/inbox", engines: enginesOk, extra: s.extra });
    await screen.findByText("prr 0.2.0 is installed");
    await user.click(screen.getByRole("button", { name: "Restart now" }));
    expect(await screen.findByText("Restarting prr")).toBeInTheDocument();
    expect(h.calls.some((c) => c.method === "POST" && c.path === "/api/update/restart")).toBe(true);
    expect(within(noticeEl()!).queryAllByRole("button")).toHaveLength(0);
    // The new process answers on the same address with its own version.
    s.set({ current: "0.2.0", available: null, canInstall: true });
    await waitFor(() => expect(noticeEl()).toBeNull(), { timeout: 4000 });
  });

  it("an update that cannot be installed here says why and has no Install button", async () => {
    const s = updateServer({ ...offer, canInstall: false, reason: "prr is installed in /usr/local/bin, which you cannot write to." });
    renderAi({ path: "/inbox", engines: enginesOk, extra: s.extra });
    await screen.findByText("prr 0.2.0 is available");
    const el = noticeEl()!;
    expect(el).toHaveTextContent("which you cannot write to");
    expect(within(el).queryByRole("button", { name: "Install" })).toBeNull();
    expect(within(el).getByRole("button", { name: "Skip this version" })).toBeInTheDocument();
  });

  it("a failed install shows the reason in an alert and keeps the buttons", async () => {
    const user = userEvent.setup();
    const s = updateServer(offer);
    const failing = (method: string, path: string): unknown => {
      // The fake fetch answers 200 for everything, so the failure is a rejected request.
      if (method === "POST" && path === "/api/update/install") throw new Error("checksum mismatch for prr-0.2.0");
      return s.extra(method, path);
    };
    renderAi({ path: "/inbox", engines: enginesOk, extra: failing });
    await screen.findByText("prr 0.2.0 is available");
    await user.click(screen.getByRole("button", { name: "Install" }));
    await waitFor(() => expect(noticeEl()).toHaveAttribute("role", "alert"));
    expect(noticeEl()).toHaveTextContent("Could not update");
    expect(screen.getByRole("button", { name: "Install" })).toBeEnabled();
  });
});

describe("settings > data: update check switch", () => {
  const open = async (check: boolean) => {
    const s = updateServer({ current: "0.1.0", available: null, canInstall: true });
    const r = renderAi({
      path: "/settings/data",
      engines: enginesOk,
      settings: { update: { check, skippedVersion: "0.1.5" } },
      extra: (m, p) => (p === "/api/worktrees" ? { count: 0, bytes: 0, root: "/cache/prr/worktrees" } : s.extra(m, p)),
    });
    await waitFor(() => expect(document.querySelector('[data-prr="settings.data.updates"]')).not.toBeNull());
    return r;
  };

  it("is on by default, says what is sent, shows the version and every element is hooked", async () => {
    await open(true);
    const card = document.querySelector('[data-prr="settings.data.updates"]') as HTMLElement;
    const sw = within(card).getByRole("switch", { name: "Check for updates" });
    expect(sw).toHaveAttribute("aria-checked", "true");
    expect(card).toHaveTextContent("No token and no data about you are sent");
    await waitFor(() => expect(card).toHaveTextContent("You have prr 0.1.0"));
    expectAllHooked(card);
  });

  it("turning it off saves update.check=false and keeps the skipped version", async () => {
    const user = userEvent.setup();
    const r = await open(true);
    await user.click(screen.getByRole("switch", { name: "Check for updates" }));
    await waitFor(() => expect(r.settings().update.check).toBe(false));
    expect(r.settings().update.skippedVersion).toBe("0.1.5");
    expect(r.calls.filter((c) => c.method === "PUT" && c.path === "/api/settings")).toHaveLength(1);
    expect(screen.getByRole("switch", { name: "Check for updates" })).toHaveAttribute("aria-checked", "false");
    // The default settings object of the harness is not touched.
    expect(baseSettings.update.check).toBe(true);
  });

  it("shows off when the setting is off", async () => {
    await open(false);
    await waitFor(() => expect(screen.getByRole("switch", { name: "Check for updates" })).toHaveAttribute("aria-checked", "false"));
  });
});
