import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { breadcrumbs } from "../../components/FolderPicker";
import type { CheckoutRepo } from "../../generated/CheckoutRepo";
import type { FsDirs } from "../../generated/FsDirs";
import { uiStore } from "../../keys/ui";
import { renderAi } from "../../test/aiHarness";
import { expectAllHooked } from "../../test/hooks";
import { suggestionsByRepo } from "./CheckoutCard";

afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
});

const repo = (over: Partial<CheckoutRepo> = {}): CheckoutRepo => ({
  repoId: 5,
  forge: "github",
  owner: "acme",
  repo: "api",
  checkoutPath: null,
  detectedPath: null,
  mode: "api",
  reason: "no local checkout set for acme/api",
  sparse: false,
  ...over,
});

const tree: Record<string, FsDirs> = {
  "/home/me": {
    path: "/home/me",
    parent: "/home",
    dirs: [
      { name: "code", isGit: false, modified: 1_700_000_000 },
      { name: "notes", isGit: false, modified: null },
    ],
  },
  "/home/me/code": { path: "/home/me/code", parent: "/home/me", dirs: [{ name: "api", isGit: true, modified: 1_700_000_000 }, { name: "web", isGit: true, modified: 1_700_000_000 }] },
  "/home/me/code/api": { path: "/home/me/code/api", parent: "/home/me/code", dirs: [] },
};

async function open(repos: CheckoutRepo[]) {
  const r = renderAi({
    path: "/settings/repos",
    watched: [{ forge: "github" as const, owner: "acme", name: "api" }],
    extra: (method, path, body) => {
      if (method === "GET" && path === "/api/checkout/repos") return repos;
      if (method === "PUT" && path === "/api/watched-repos/5/checkout-path") return { path: (body as { path: string | null }).path };
      if (method === "POST" && path === "/api/checkout/discover") {
        return { suggestions: [{ watchedRepoId: 5, path: "/home/me/code/api" }], reposFound: 3, dirsVisited: 20, truncated: false };
      }
      if (method === "GET" && path.startsWith("/api/fs/dirs")) {
        const p = new URLSearchParams(path.split("?")[1] ?? "").get("path") ?? "/home/me";
        return tree[p] ?? tree["/home/me"];
      }
      return undefined;
    },
  });
  await screen.findByText("Find local clones");
  return r;
}

describe("folder browser and clone discovery", () => {
  it("breadcrumbs split a path into cumulative links", () => {
    expect(breadcrumbs("/home/me")).toEqual([
      { name: "/", path: "/" },
      { name: "home", path: "/home" },
      { name: "me", path: "/home/me" },
    ]);
    expect(breadcrumbs("/").map((c) => c.path)).toEqual(["/"]);
  });

  it("groups scan results per repo", () => {
    const m = suggestionsByRepo({
      suggestions: [
        { watchedRepoId: 1, path: "/a" },
        { watchedRepoId: 1, path: "/b" },
        { watchedRepoId: 2, path: "/c" },
      ],
      reposFound: 3,
      dirsVisited: 3,
      truncated: false,
    });
    expect(m.get(1)).toEqual(["/a", "/b"]);
    expect(m.get(2)).toEqual(["/c"]);
    expect(suggestionsByRepo(undefined).size).toBe(0);
  });

  it("Browse opens the dialog, navigates into folders and saves the chosen one", async () => {
    const user = userEvent.setup();
    const { calls } = await open([repo()]);
    await user.click(await screen.findByRole("button", { name: "Browse for the clone of acme/api" }));
    const dlg = await screen.findByRole("dialog", { name: "Choose folder", hidden: true });
    expect(within(dlg).getByText("Local clone of acme/api")).toBeTruthy();
    await user.dblClick(await within(dlg).findByRole("option", { name: /code/, hidden: true }));
    // a single click only selects; the button then names that folder
    await user.click(await within(dlg).findByRole("option", { name: /api/, hidden: true }));
    expect(within(dlg).getByRole("button", { name: /Select folder.*api/, hidden: true })).toBeTruthy();
    await user.dblClick(within(dlg).getByRole("option", { name: /api/, hidden: true }));
    await waitFor(() => expect(dlg.querySelector('[data-prr$=".crumbs"]')?.getAttribute("data-path")).toBe("/home/me/code/api"));
    expectAllHooked(dlg);
    await user.click(within(dlg).getByRole("button", { name: /Select folder/, hidden: true }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path === "/api/watched-repos/5/checkout-path")).toBe(true));
    expect(calls.find((c) => c.method === "PUT" && c.path === "/api/watched-repos/5/checkout-path")!.body).toEqual({ path: "/home/me/code/api" });
  });

  it("scanning shows a Use button that saves through the validated route; the scan saves nothing", async () => {
    const user = userEvent.setup();
    const { calls } = await open([repo()]);
    await user.type(screen.getByLabelText("Folder to scan"), "/home/me/code{Enter}");
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path === "/api/settings")).toBe(true));
    expect(calls.find((c) => c.method === "PUT" && c.path === "/api/settings")!.body).toMatchObject({ checkout: { scanRoots: ["/home/me/code"] } });
    await user.click(await screen.findByRole("button", { name: "Scan for clones" }));
    const use = await screen.findByTitle("Found a clone at /home/me/code/api");
    expect(calls.some((c) => c.method === "PUT" && c.path.endsWith("checkout-path"))).toBe(false);
    await waitFor(() => expect(document.querySelector('[data-prr="settings.repos.checkout.find.result"]')?.textContent).toBe("Found 1 clone of your watched repos in 3 git folders."));
    await user.click(use);
    await waitFor(() => expect(calls.find((c) => c.method === "PUT" && c.path.endsWith("checkout-path"))?.body).toEqual({ path: "/home/me/code/api" }));
  });
});
