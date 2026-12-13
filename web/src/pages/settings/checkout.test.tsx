import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { CheckoutRepo } from "../../generated/CheckoutRepo";
import type { CheckoutStatus } from "../../generated/CheckoutStatus";
import type { Settings } from "../../generated/Settings";
import { uiStore } from "../../keys/ui";
import { enginesOk, renderAi } from "../../test/aiHarness";
import { baseSettings } from "../../test/harness";
import { expectAllHooked } from "../../test/hooks";
import { makePr } from "../inbox/testkit";
import { aiExtra, job } from "../ai/testkit";
import { middleEllipsis } from "./CheckoutCard";

afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
});

type Calls = Array<{ method: string; path: string; body: unknown }>;
const puts = (calls: Calls, path: string) => calls.filter((c) => c.method === "PUT" && c.path === path);
const settingsPuts = (calls: Calls) => puts(calls, "/api/settings").map((c) => c.body as Settings);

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

const watched = [{ forge: "github" as const, owner: "acme", name: "api" }];

describe("settings > repos > checkout mode", () => {
  async function open(repos: CheckoutRepo[]) {
    const r = renderAi({
      path: "/settings/repos",
      watched,
      extra: (method, path, body) => {
        if (method === "GET" && path === "/api/checkout/repos") return repos;
        if (method === "PUT" && path === "/api/watched-repos/5/checkout-path") return { path: (body as { path: string | null }).path };
        return undefined;
      },
    });
    await screen.findByText("Checkout mode");
    return r;
  }

  it("shows the switch, the path input, status chip with reason tooltip and the cleanup select", async () => {
    await open([repo(), repo({ repoId: 6, owner: "acme", repo: "web", checkoutPath: "/home/me/web", mode: "checkout", reason: null, sparse: true })]);
    const sw = await screen.findByRole("switch", { name: "Checkout mode" });
    expect(sw).toHaveAttribute("aria-checked", "true");
    const rows = Array.from(document.querySelectorAll<HTMLElement>('[data-prr="settings.repos.checkout.list.item"]'));
    expect(rows).toHaveLength(2);
    expect(within(rows[0]!).getByLabelText("Local clone path for acme/api")).toHaveAttribute("placeholder", "no path set");
    const apiChip = rows[0]!.querySelector<HTMLElement>('[data-prr="settings.repos.checkout.list.item.mode"]')!;
    expect(apiChip.textContent).toBe("API only");
    expect(apiChip.title).toBe("API only: no local checkout set for acme/api");
    expect(within(rows[1]!).getByLabelText("Local clone path for acme/web")).toHaveValue("/home/me/web");
    expect(rows[1]!.textContent).toContain("(sparse)");
    expect(rows[1]!.querySelector('[data-prr="settings.repos.checkout.list.item.mode"]')!.textContent).toBe("Checkout");
    expect(screen.getByLabelText("Clean up worktrees after")).toHaveValue("7");
    expectAllHooked(document.querySelector('[data-prr="settings.repos.checkout"]')!);
  });

  it("a long clone path sits on its own line, ellipsised, with the full path as tooltip", async () => {
    const long = "/home/someone/projects/company/very-long-repository-name";
    await open([repo({ checkoutPath: long, mode: "checkout", reason: null })]);
    const input = await screen.findByLabelText("Local clone path for acme/api");
    expect(input).toHaveAttribute("title", long);
    expect(input).toHaveStyle({ textOverflow: "ellipsis", minWidth: "0px" });
    expect((input.parentElement as HTMLElement).style.flex).toContain("100%");
  });

  it("a long path is cut in the middle (the end stays visible) and shows whole while editing", async () => {
    const user = userEvent.setup();
    const long = "/home/someone/projects/company/very-long-repository-name/checkout";
    await open([repo({ checkoutPath: long, mode: "checkout", reason: null })]);
    const input = (await screen.findByLabelText("Local clone path for acme/api")) as HTMLInputElement;
    expect(input.value).toBe(middleEllipsis(long));
    expect(input.value).toContain("…");
    expect(input.value.endsWith("repository-name/checkout")).toBe(true);
    expect(input.value.startsWith("/home/someone")).toBe(true);
    await user.click(input);
    expect(input.value).toBe(long);
    await user.tab();
    expect(input.value).toBe(middleEllipsis(long));
  });

  it("a long detected path is cut in the middle on the button, full path in the title", async () => {
    const long = "/home/someone/projects/company/very-long-repository-name";
    await open([repo({ detectedPath: long })]);
    const btn = (await screen.findByTitle(`Use ${long}`)) as HTMLElement;
    expect(btn.textContent).toBe(`Use ${middleEllipsis(long, 32)}`);
    expect(btn.textContent).toContain("…");
    expect(btn.textContent!.endsWith("repository-name")).toBe(true);
  });

  it("repo blocks are divided from each other", async () => {
    await open([repo(), repo({ repoId: 6, owner: "acme", repo: "web" })]);
    const items = document.querySelectorAll<HTMLElement>('[data-prr="settings.repos.checkout.list.item"]');
    expect(items[0]!.style.borderBottom).toContain("1px solid");
    expect(items[1]!.style.borderBottom).toBe("");
  });

  it("the cleanup select follows the hint text in one line", async () => {
    await open([repo()]);
    const hint = document.querySelector('[data-prr="settings.repos.checkout.option.hint"]')!;
    expect(hint.textContent).toContain("After the PR closes or after");
    expect(within(hint as HTMLElement).getByLabelText("Clean up worktrees after")).toBeTruthy();
  });

  it("the switch saves checkout.enabled and leaves the rest", async () => {
    const user = userEvent.setup();
    const { calls } = await open([repo()]);
    await user.click(await screen.findByRole("switch", { name: "Checkout mode" }));
    await waitFor(() => expect(settingsPuts(calls)).toHaveLength(1));
    expect(settingsPuts(calls)[0]!.checkout).toEqual({ enabled: false, cleanupDays: 7, scanRoots: [] });
    expect(settingsPuts(calls)[0]!.theme).toBe(baseSettings.theme);
  });

  it("the cleanup select saves the age", async () => {
    const user = userEvent.setup();
    const { calls } = await open([repo()]);
    await user.selectOptions(await screen.findByLabelText("Clean up worktrees after"), "14");
    await waitFor(() => expect(settingsPuts(calls)).toHaveLength(1));
    expect(settingsPuts(calls)[0]!.checkout).toEqual({ enabled: true, cleanupDays: 14, scanRoots: [] });
  });

  it("saves the path on Enter", async () => {
    const user = userEvent.setup();
    const { calls } = await open([repo()]);
    const input = await screen.findByLabelText("Local clone path for acme/api");
    await user.type(input, "/home/me/api{Enter}");
    await waitFor(() => expect(puts(calls, "/api/watched-repos/5/checkout-path")).toHaveLength(1));
    expect(puts(calls, "/api/watched-repos/5/checkout-path")[0]!.body).toEqual({ path: "/home/me/api" });
  });

  it("clearing the path sends null", async () => {
    const user = userEvent.setup();
    const { calls } = await open([repo({ checkoutPath: "/home/me/api", mode: "checkout", reason: null })]);
    const input = await screen.findByLabelText("Local clone path for acme/api");
    await user.clear(input);
    await user.tab();
    await waitFor(() => expect(puts(calls, "/api/watched-repos/5/checkout-path")).toHaveLength(1));
    expect(puts(calls, "/api/watched-repos/5/checkout-path")[0]!.body).toEqual({ path: null });
  });

  it("shows the server's reason when the path is refused", async () => {
    const user = userEvent.setup();
    await open([repo()]);
    // The harness answers 200; wrap its fetch so this one route fails like the server does (400, reason as text).
    const real = globalThis.fetch;
    vi.stubGlobal(
      "fetch",
      vi.fn(async (path: string, init?: RequestInit) => {
        if (path === "/api/watched-repos/5/checkout-path" && init?.method === "PUT") {
          return new Response("checkout path /nope is not a git repository", { status: 400 });
        }
        return real(path, init);
      }),
    );
    const input = await screen.findByLabelText("Local clone path for acme/api");
    await user.type(input, "/nope{Enter}");
    const err = await screen.findByRole("alert");
    expect(err).toHaveTextContent("checkout path /nope is not a git repository");
    expect(err).toHaveAttribute("data-prr", "settings.repos.checkout.list.item.error");
  });

  it("offers the detected path and saves it with one click", async () => {
    const user = userEvent.setup();
    const { calls } = await open([repo({ detectedPath: "/home/me/code/api" })]);
    await user.click(await screen.findByRole("button", { name: "Use /home/me/code/api" }));
    await waitFor(() => expect(puts(calls, "/api/watched-repos/5/checkout-path")).toHaveLength(1));
    expect(puts(calls, "/api/watched-repos/5/checkout-path")[0]!.body).toEqual({ path: "/home/me/code/api" });
  });

  it("no detected button once a path is set", async () => {
    await open([repo({ detectedPath: "/home/me/code/api", checkoutPath: "/home/me/api" })]);
    await screen.findByLabelText("Local clone path for acme/api");
    expect(screen.queryByRole("button", { name: /^Use / })).toBeNull();
  });
});

describe("settings > data > worktrees", () => {
  it("shows size, path and the clear text; clearing refetches", async () => {
    const user = userEvent.setup();
    let usage = { count: 14, bytes: 199 * 1024 * 1024, root: "/home/me/.cache/prr/worktrees" };
    const { calls } = renderAi({
      path: "/settings/data",
      extra: (method, path) => {
        if (method === "GET" && path === "/api/worktrees") return usage;
        if (method === "DELETE" && path === "/api/worktrees") {
          usage = { ...usage, count: 0, bytes: 0 };
          return { removed: 14, skippedInUse: 1, bytesFreed: 199 * 1024 * 1024 };
        }
        return undefined;
      },
    });
    expect(await screen.findByText("199 MB")).toBeInTheDocument();
    expect(screen.getByText("/home/me/.cache/prr/worktrees")).toBeInTheDocument();
    expect(screen.getByText("Deletes 14 worktrees (199 MB). Your own clones are never touched.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Clear worktrees" }));
    await waitFor(() => expect(calls.some((c) => c.method === "DELETE" && c.path === "/api/worktrees")).toBe(true));
    expect(await screen.findByText(/Removed 14 worktrees \(199 MB freed\)\. 1 in use, kept\./)).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: "Clear worktrees" })).toBeDisabled());
    expect(screen.getByText(/Deletes 0 worktrees/)).toBeInTheDocument();
    expectAllHooked(document.querySelector('[data-prr="settings.content"]')!);
  });

  it("the button is disabled and looks disabled with no worktrees", async () => {
    renderAi({ path: "/settings/data", extra: (m, p) => (m === "GET" && p === "/api/worktrees" ? { count: 0, bytes: 0, root: "/c" } : undefined) });
    await screen.findByText(/Deletes 0 worktrees/);
    const b = screen.getByRole("button", { name: "Clear worktrees" });
    expect(b).toBeDisabled();
    expect(b).toHaveAttribute("data-disabled");
  });

  it("the button is enabled with worktrees", async () => {
    renderAi({ path: "/settings/data", extra: (m, p) => (m === "GET" && p === "/api/worktrees" ? { count: 2, bytes: 1024, root: "/c" } : undefined) });
    await screen.findByText(/Deletes 2 worktrees/);
    const b = screen.getByRole("button", { name: "Clear worktrees" });
    expect(b).not.toBeDisabled();
    expect(b).not.toHaveAttribute("data-disabled");
  });
});

describe("mode in the AI screens", () => {
  const key = (n: number) => `github:github.com:acme:web:${n}`;
  const modeCells = () =>
    Array.from(document.querySelectorAll<HTMLElement>('[data-prr="ai-jobs.table.row"]')).map((r) => r.querySelectorAll("td")[3]?.textContent);

  it("the jobs table shows Checkout or API only per job", async () => {
    const fixture = { prs: [makePr(1), makePr(2)], jobs: [job(1, { prKey: key(1), mode: "checkout" }), job(2, { prKey: key(2), mode: "api" })], engines: enginesOk };
    renderAi({ path: "/jobs", engines: enginesOk, extra: aiExtra(fixture) });
    await waitFor(() => expect(modeCells()).toHaveLength(2));
    expect(modeCells()).toEqual(["Checkout", "API only"]);
  });

  it("the start dialog says Checkout (worktree) when every PR gets one", async () => {
    const user = userEvent.setup();
    const status: CheckoutStatus = { mode: "checkout", reason: null, sparse: false, path: "/home/me/web" };
    const base = aiExtra({ prs: [makePr(1)] });
    renderAi({
      path: "/inbox",
      extra: (m, p, b) => (m === "GET" && /^\/api\/prs\/[^/]+\/checkout$/.test(p) ? status : base(m, p, b)),
    });
    const button = await screen.findByRole("button", { name: /Start AI review/ });
    await waitFor(() => expect(button).not.toBeDisabled());
    await user.click(button);
    const d = await screen.findByRole("dialog", { name: "Start AI review" });
    await waitFor(() => expect(within(d).getByText("Checkout (worktree)")).toBeInTheDocument());
  });
});
