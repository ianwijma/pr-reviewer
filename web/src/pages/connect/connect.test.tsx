import { QueryClient } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LiveStore } from "../../api/events";
import { App } from "../../App";
import { BITBUCKET_TOKEN_URL } from "../../components/BitbucketForm";
import type { RepoGroup } from "../../generated/RepoGroup";
import type { TokenTestResult } from "../../generated/TokenTestResult";
import { makeRouter } from "../../router";
import { FakeEventSource, baseSettings } from "../../test/harness";
import { expectAllHooked } from "../../test/hooks";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const noAccountState = { accounts: [], watchedRepoCount: 0, settings: baseSettings, secretStore: "keychain" };

const repoGroups: RepoGroup[] = [
  {
    forge: "github",
    owner: "acme",
    repos: [
      { owner: "acme", name: "api", private: true, suggested: true },
      { owner: "acme", name: "web", private: false, suggested: false },
      { owner: "acme", name: "docs", private: false, suggested: false },
    ],
  },
  { forge: "github", owner: "ian", repos: [{ owner: "ian", name: "dotfiles", private: false, suggested: false }] },
];

const bbGroups: RepoGroup[] = [
  {
    forge: "bitbucket",
    owner: "payco",
    repos: [
      { owner: "payco", name: "billing", private: true, suggested: true },
      { owner: "payco", name: "ledger", private: true, suggested: false },
    ],
  },
];

const testResult: TokenTestResult = {
  login: "octo",
  tokenKind: "fineGrained",
  scopesFound: ["Pull requests: R/W", "Contents: R"],
  missingScopes: ["repo"],
  warnings: ["Org needs SSO approval"],
  workspaces: [],
};

function setup(
  opts: {
    state?: unknown;
    repos?: RepoGroup[];
    reposFail?: boolean;
    watched?: Array<{ forge: "github" | "bitbucket"; owner: string; name: string; enabled: boolean }>;
  } = {},
) {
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
      if (path === "/api/state") data = opts.state ?? noAccountState;
      else if (path === "/api/inbox") data = { prs: [], sectionCounts: {}, repoCounts: {}, budget: null, truncated: [] };
      else if (path === "/api/watched-repos" && method === "GET") data = opts.watched ?? [];
      else if (path === "/api/accounts/github/test") data = testResult;
      else if (path === "/api/accounts/github") data = { id: 1, forge: "github", host: "github.com", login: "octo", tokenKind: "fineGrained", createdAt: "x" };
      else if (path === "/api/accounts/bitbucket/test") {
        if (body.token === "FAIL") {
          status = 502;
          data = { message: "GET /user/workspaces failed: missing read:workspace:bitbucket" };
        } else data = { login: "ianw", displayName: "Ian W", tokenKind: "apiToken", scopesFound: [], missingScopes: [], warnings: [], workspaces: ["payco", "prr-sandbox"] };
      } else if (path === "/api/accounts/bitbucket")
        data = { id: 2, forge: "bitbucket", host: "bitbucket.org", login: "ianw", tokenKind: "apiToken", createdAt: "x" };
      else if (path === "/api/forges/bitbucket/repos") data = bbGroups;
      else if (path === "/api/forges/github/repos") {
        if (opts.reposFail) {
          status = 502;
          data = { message: "GitHub unreachable" };
        } else data = opts.repos ?? repoGroups;
      }
      return new Response(JSON.stringify(data), { status, headers: { "content-type": "application/json" } });
    }),
  );
  const router = makeRouter(createMemoryHistory({ initialEntries: ["/connect"] }));
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<App router={router} queryClient={queryClient} live={new LiveStore()} />);
  return { calls, router };
}

const panel = () => document.querySelector(".wiz") as HTMLElement;

async function toStep2(user: ReturnType<typeof userEvent.setup>) {
  await user.type(await screen.findByLabelText(/^Token/), "ghp_FAKE123");
  await user.click(screen.getByRole("button", { name: /Next: pick repos/ }));
  await screen.findByText("Pick the repos to watch");
}

describe("connect step 1", () => {
  it("Test result shows login and missing scopes, one required list, pre-filled link", async () => {
    const user = userEvent.setup();
    const { calls } = setup();
    const field = await screen.findByLabelText(/^Token/);
    expect(field).toHaveAttribute("type", "password");
    await user.type(field, "ghp_FAKE123");
    await user.click(within(document.querySelector("[data-prr='connect.github']") as HTMLElement).getByRole("button", { name: "Test" }));
    const result = await screen.findByText("octo", { selector: "[data-prr='connect.github.result.login']" });
    expect(result).toBeInTheDocument();
    expect(calls.find((c) => c.path === "/api/accounts/github/test")?.body).toEqual({ token: "ghp_FAKE123" });
    const missing = document.querySelector("[data-prr='connect.github.result.missing']") as HTMLElement;
    expect(within(missing).getByText("missing: repo")).toHaveAttribute("data-tone", "high");
    expect(document.querySelector("[data-prr='connect.github.result.optional']")).toBeNull();
    expect(screen.getByText("Org needs SSO approval")).toBeInTheDocument();
    expect(document.querySelector("[data-prr='connect.github.extra']")).toBeNull();
    const needed = Array.from(document.querySelectorAll("[data-prr='connect.github.needed.scope']")).map((e) => e.textContent);
    expect(needed).toEqual(["Metadata: read", "Contents: read and write", "Pull requests: read and write", "Commit statuses: read", "Workflows: read and write"]);
    const classic = Array.from(document.querySelectorAll("[data-prr='connect.github.classic.needed.scope']")).map((e) => e.textContent);
    expect(classic).toEqual(["repo", "workflow", "read:org"]);
    expect(screen.getByRole("link", { name: /fine-grained/ })).toHaveAttribute(
      "href",
      "https://github.com/settings/personal-access-tokens/new?name=prr&description=prr%20pull%20request%20reviewer&expires_in=90&metadata=read&contents=write&pull_requests=write&statuses=read&workflows=write",
    );
    expect(screen.getByRole("link", { name: /classic token/ })).toHaveAttribute("href", "https://github.com/settings/tokens/new?scopes=repo,workflow,read:org&description=prr");
    // Two equal panels; each one's chips sit inside its own numbered step, in step order.
    for (const [panelKey, chipKey] of [["classic", "classic.needed.scope"], ["fine", "needed.scope"]]) {
      const panelEl = document.querySelector(`[data-prr='connect.github.${panelKey}']`) as HTMLElement;
      const steps = Array.from(panelEl.querySelectorAll(`ol > li`));
      expect(steps).toHaveLength(3 + (panelKey === "fine" ? 1 : 0));
      const holder = panelEl.querySelector(`[data-prr='connect.github.${chipKey}']`)?.closest("li");
      expect(holder?.getAttribute("data-prr")).toMatch(/\.help\.(scopes|permissions)$/);
      expect(steps.indexOf(holder as Element)).toBe(1 + (panelKey === "fine" ? 1 : 0));
      expect(panelEl.querySelector("[data-prr$='.note']")).not.toBeNull();
    }
    expectAllHooked(panel());
  });

  it("says OS keychain for the keychain, and warns about the file fallback", async () => {
    setup();
    await screen.findByLabelText(/^Token/);
    expect(document.querySelector("[data-prr='connect.storage.body.text']")?.textContent).toMatch(/OS keychain/);
    expect(document.querySelector("[data-prr='connect.storage.warning']")).toBeNull();
    cleanup();
    setup({ state: { ...noAccountState, secretStore: "file", secretWarning: "No keychain found. Tokens go to a file." } });
    const warn = await waitFor(() => {
      const el = document.querySelector("[data-prr='connect.storage.warning']");
      expect(el).not.toBeNull();
      return el as HTMLElement;
    });
    expect(warn).toHaveAttribute("data-tone", "warn");
    expect(warn.textContent).toMatch(/Tokens go to a file/);
    expect(document.querySelector("[data-prr='connect.storage.body.text']")?.textContent).not.toMatch(/OS keychain/);
    expectAllHooked(panel());
  });

  it("Bitbucket card is live: logo, token page link, 5 scopes, Test shows display name, nickname and workspaces", async () => {
    const user = userEvent.setup();
    const { calls } = setup();
    await screen.findByLabelText(/^Token/);
    const card = document.querySelector("[data-prr='connect.bitbucket']") as HTMLElement;
    expect(card).not.toHaveAttribute("aria-disabled");
    expect(within(card).getByRole("img", { name: "Bitbucket" })).toBeInTheDocument();
    expect(screen.getByRole("img", { name: "GitHub" })).toBeInTheDocument();
    expect(within(card).getByRole("link", { name: /Open Atlassian API tokens/ })).toHaveAttribute("href", BITBUCKET_TOKEN_URL);
    expect(card.querySelectorAll("[data-prr='connect.bitbucket.needed.scope']")).toHaveLength(5);
    // One aligned ordered list: 4 steps, scope chips inside step 3, "Paste" is step 4.
    const steps = Array.from(card.querySelectorAll("[data-prr='connect.bitbucket.help'] > li"));
    expect(steps).toHaveLength(4);
    expect(steps[2]!.querySelectorAll("[data-prr='connect.bitbucket.needed.scope']")).toHaveLength(5);
    expect(steps[3]).toHaveTextContent("Paste the token above.");
    const test = within(card).getByRole("button", { name: "Test" });
    expect(test).toBeDisabled();
    await user.type(within(card).getByLabelText("Atlassian email"), "ian@example.com");
    await user.type(within(card).getByLabelText("API token"), "ATATT-fake");
    await user.click(test);
    expect(await within(card).findByText("Ian W")).toBeInTheDocument();
    expect(within(card).getByText("ianw")).toBeInTheDocument();
    expect(within(card).getByText("payco")).toBeInTheDocument();
    expect(within(card).getByText("prr-sandbox")).toBeInTheDocument();
    expect(calls.find((c) => c.path === "/api/accounts/bitbucket/test")?.body).toEqual({ email: "ian@example.com", token: "ATATT-fake" });
    expectAllHooked(panel());
  });

  it("a failing Bitbucket test names the failing call", async () => {
    const user = userEvent.setup();
    setup();
    const card = (await screen.findByLabelText(/^Token/)).closest(".wi")!.querySelector("[data-prr='connect.bitbucket']") as HTMLElement;
    await user.type(within(card).getByLabelText("Atlassian email"), "ian@example.com");
    await user.type(within(card).getByLabelText("API token"), "FAIL");
    await user.click(within(card).getByRole("button", { name: "Test" }));
    expect(await within(card).findByText(/GET \/user\/workspaces failed/)).toBeInTheDocument();
    expectAllHooked(panel());
  });

  it("Next saves the Bitbucket account and step 2 groups its repos by workspace", async () => {
    const user = userEvent.setup();
    const { calls } = setup();
    const card = (await screen.findByLabelText(/^Token/)).closest(".wi")!.querySelector("[data-prr='connect.bitbucket']") as HTMLElement;
    await user.type(within(card).getByLabelText("Atlassian email"), "ian@example.com");
    await user.type(within(card).getByLabelText("API token"), "ATATT-fake");
    await user.click(screen.getByRole("button", { name: /Next: pick repos/ }));
    await screen.findByText("Pick the repos to watch");
    expect(calls.find((c) => c.method === "POST" && c.path === "/api/accounts/bitbucket")?.body).toEqual({ email: "ian@example.com", token: "ATATT-fake" });
    expect(await screen.findByText("payco/billing")).toBeInTheDocument();
    expect(screen.getByText("payco · Bitbucket workspace (1)")).toBeInTheDocument();
    // GitHub is not asked for repos when only Bitbucket is connected.
    expect(calls.some((c) => c.path === "/api/forges/github/repos")).toBe(false);
    await waitFor(() =>
      expect(document.querySelector("[data-prr='connect-repos.group.repo'][aria-checked='true']")?.getAttribute("aria-label")).toBe("payco/billing"),
    );
    expect(screen.getByText("1 Bitbucket repo in 1 workspace")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /Next: check AI engines/ }));
    await user.click(await screen.findByRole("button", { name: /Finish and open inbox/ }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path === "/api/watched-repos")).toBe(true));
    expect(calls.find((c) => c.method === "PUT" && c.path === "/api/watched-repos")?.body).toEqual({
      repos: [{ forge: "bitbucket", owner: "payco", name: "billing" }],
    });
  });

  it("Next saves the token", async () => {
    const user = userEvent.setup();
    const { calls } = setup();
    await toStep2(user);
    expect(calls.find((c) => c.method === "POST" && c.path === "/api/accounts/github")?.body).toEqual({ token: "ghp_FAKE123" });
  });
});

describe("connect step 2 and 3", () => {
  it("search filters, suggested on top", async () => {
    const user = userEvent.setup();
    setup();
    await toStep2(user);
    const names = async () => [...document.querySelectorAll("[data-prr='connect-repos.group.repo.name']")].map((e) => e.textContent);
    await screen.findByText("acme/api");
    expect((await names())[0]).toBe("acme/api");
    expect(await names()).toHaveLength(4);
    await user.type(screen.getByLabelText("Search repos"), "dot");
    expect(await names()).toEqual(["ian/dotfiles"]);
    expectAllHooked(panel());
  });

  it("preselects the watched repos instead of the suggested ones", async () => {
    const user = userEvent.setup();
    setup({ watched: [{ forge: "github", owner: "ian", name: "dotfiles", enabled: true }] });
    await toStep2(user);
    await screen.findByText("ian/dotfiles");
    const checked = () =>
      [...document.querySelectorAll("[data-prr='connect-repos.group.repo'][aria-checked='true']")].map((e) => e.getAttribute("aria-label"));
    await waitFor(() => expect(checked()).toEqual(["ian/dotfiles"]));
  });

  it("shows an error with retry when repos fail", async () => {
    const user = userEvent.setup();
    setup({ reposFail: true });
    await toStep2(user);
    expect(await screen.findByText(/GitHub unreachable/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
    expectAllHooked(panel());
  });

  it("step 3 shows the AI engines, Finish saves watched repos, syncs and opens the inbox", async () => {
    const user = userEvent.setup();
    const { calls, router } = setup();
    await toStep2(user);
    await user.click(await screen.findByRole("checkbox", { name: "acme/web" }));
    await user.click(screen.getByRole("button", { name: /Next: check AI engines/ }));
    expect(await screen.findByText("Engines found on this machine")).toBeInTheDocument();
    expect(document.querySelectorAll("[data-prr='connect-ai.engines.item']")).toHaveLength(2);
    expect(document.querySelector("[data-prr='connect-ai.steps.step']")).toHaveAttribute("data-state", "done");
    expectAllHooked(panel());
    await user.click(screen.getByRole("button", { name: /Finish and open inbox/ }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/inbox"));
    const put = calls.find((c) => c.method === "PUT" && c.path === "/api/watched-repos");
    expect(put?.body).toEqual({
      repos: [{ forge: "github", owner: "acme", name: "api" }, { forge: "github", owner: "acme", name: "web" }],
    });
    const iPut = calls.indexOf(put!);
    const iSync = calls.findIndex((c) => c.method === "POST" && c.path === "/api/sync");
    expect(iSync).toBeGreaterThan(iPut);
  });

  it("Mod+Enter finishes from step 2", async () => {
    const user = userEvent.setup();
    const { router, calls } = setup();
    await toStep2(user);
    await screen.findByText("acme/api");
    await user.keyboard("{Control>}{Enter}{/Control}");
    await waitFor(() => expect(router.state.location.pathname).toBe("/inbox"));
    expect(calls.some((c) => c.method === "PUT" && c.path === "/api/watched-repos")).toBe(true);
  });
});
