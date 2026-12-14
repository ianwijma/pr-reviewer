import { QueryClient } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LiveStore } from "../../api/events";
import { App } from "../../App";
import { BITBUCKET_TOKEN_URL } from "../../components/BitbucketForm";
import type { Forge } from "../../generated/Forge";
import type { RepoGroup } from "../../generated/RepoGroup";
import type { RepoOption } from "../../generated/RepoOption";
import type { RepoPage } from "../../generated/RepoPage";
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

/** Answer of `/repos/page`: explicit pages by cursor, else every repo of `groups` matching `q` in one page. */
function pageOf(forge: Forge, path: string, groups: RepoGroup[], pages?: RepoOption[][], warnings: string[] = []): RepoPage {
  const url = new URL(path, "http://x");
  const cursor = url.searchParams.get("cursor");
  const q = (url.searchParams.get("q") ?? "").toLowerCase();
  if (pages) {
    const i = cursor ? Number(cursor.slice(1)) : 0;
    return { forge, repos: pages[i] ?? [], nextCursor: i + 1 < pages.length ? `c${i + 1}` : null, warnings: i === 0 ? warnings : [] };
  }
  const repos = groups.flatMap((g) => g.repos).filter((r) => `${r.owner}/${r.name}`.toLowerCase().includes(q));
  return { forge, repos, nextCursor: null, warnings };
}

const mkRepos = (owner: string, from: number, n: number): RepoOption[] =>
  Array.from({ length: n }, (_, k) => ({ owner, name: `repo-${String(from + k).padStart(3, "0")}`, private: false, suggested: false }));

function setup(
  opts: {
    state?: unknown;
    repos?: RepoGroup[];
    reposFail?: boolean;
    bbFail?: boolean;
    watched?: Array<{ forge: "github" | "bitbucket"; owner: string; name: string; enabled: boolean }>;
    /** Several pages (cursor `c<n>` = index n); default is one page with all repos, filtered by `q`. */
    ghPages?: RepoOption[][];
    bbPages?: RepoOption[][];
    bbWarnings?: string[];
    /** One GitHub page request fails once: "first" or a cursor like "c1". */
    ghFailOnce?: string;
    /** That GitHub cursor answers 400 badCursor once (an old cursor format). */
    ghBadCursorOnce?: string;
    /** That GitHub cursor always answers 400 badCursor (a server that refuses cursors it handed out). */
    ghBadCursorAlways?: string;
  } = {},
) {
  let ghFailed = false;
  let ghBadCursor = false;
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
      else if (path.startsWith("/api/forges/bitbucket/repos/page")) {
        if (opts.bbFail) {
          status = 502;
          data = { message: "Bitbucket unreachable" };
        } else data = pageOf("bitbucket", path, bbGroups, opts.bbPages, opts.bbWarnings);
      }
      else if (path.startsWith("/api/forges/github/repos/page")) {
        const cursor = new URL(path, "http://x").searchParams.get("cursor") ?? "first";
        const failOnce = opts.ghFailOnce === cursor && !ghFailed;
        if (failOnce) ghFailed = true;
        const badCursor = opts.ghBadCursorAlways === cursor || (opts.ghBadCursorOnce === cursor && !ghBadCursor);
        if (badCursor) ghBadCursor = true;
        if (badCursor) {
          status = 400;
          data = { error: "bad cursor", code: "badCursor" };
        } else if (opts.reposFail || failOnce) {
          status = 502;
          data = { message: "GitHub unreachable" };
        } else data = pageOf("github", path, opts.repos ?? repoGroups, opts.ghPages);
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
    expect(calls.some((c) => c.path.startsWith("/api/forges/github/repos"))).toBe(false);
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

  it("Bitbucket-only: the selection has a Bitbucket row (also at 0) and no GitHub row", async () => {
    const user = userEvent.setup();
    setup();
    const card = (await screen.findByLabelText(/^Token/)).closest(".wi")!.querySelector("[data-prr='connect.bitbucket']") as HTMLElement;
    await user.type(within(card).getByLabelText("Atlassian email"), "ian@example.com");
    await user.type(within(card).getByLabelText("API token"), "ATATT-fake");
    await user.click(screen.getByRole("button", { name: /Next: pick repos/ }));
    await screen.findByText("payco/billing");
    await waitFor(() => expect(screen.getByText("1 Bitbucket repo in 1 workspace")).toBeInTheDocument());
    await user.click(screen.getByRole("checkbox", { name: "payco/billing" }));
    expect(screen.getByText("0 Bitbucket repos")).toBeInTheDocument();
    const summary = document.querySelector("[data-prr='connect-repos.summary']") as HTMLElement;
    expect(within(summary).queryByText(/GitHub/)).toBeNull();
    expect(within(summary).queryByRole("img", { name: "GitHub" })).toBeNull();
  });

  it("Bitbucket-only: Retry does not ask GitHub for repos", async () => {
    const user = userEvent.setup();
    const { calls } = setup({ bbFail: true });
    const card = (await screen.findByLabelText(/^Token/)).closest(".wi")!.querySelector("[data-prr='connect.bitbucket']") as HTMLElement;
    await user.type(within(card).getByLabelText("Atlassian email"), "ian@example.com");
    await user.type(within(card).getByLabelText("API token"), "ATATT-fake");
    await user.click(screen.getByRole("button", { name: /Next: pick repos/ }));
    await user.click(await screen.findByRole("button", { name: "Retry" }));
    const bbCalls = () => calls.filter((c) => c.path.startsWith("/api/forges/bitbucket/repos/page"));
    await waitFor(() => expect(bbCalls()).toHaveLength(2));
    expect(calls.some((c) => c.path.startsWith("/api/forges/github/repos"))).toBe(false);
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
    const { calls } = setup();
    await toStep2(user);
    const names = async () => [...document.querySelectorAll("[data-prr='connect-repos.group.repo.name']")].map((e) => e.textContent);
    await screen.findByText("acme/api");
    expect((await names())[0]).toBe("acme/api");
    expect(await names()).toHaveLength(4);
    await user.type(screen.getByLabelText("Search repos"), "dot");
    await waitFor(() => expect(calls.some((c) => c.path.includes("repos/page?q=dot"))).toBe(true));
    await waitFor(async () => expect(await names()).toEqual(["ian/dotfiles"]));
    expectAllHooked(panel());
  });

  it("shows the first page, Load more adds the next, then says all loaded", async () => {
    const user = userEvent.setup();
    const { calls } = setup({ ghPages: [mkRepos("acme", 1, 3), mkRepos("acme", 4, 2)] });
    await toStep2(user);
    await screen.findByText("acme/repo-001");
    expect(screen.queryByText("acme/repo-004")).toBeNull();
    expect(document.querySelector("[data-prr='connect-repos.list.header.count']")?.textContent).toBe("3+");
    expect(document.querySelector("[data-prr='connect-repos.all-loaded']")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Load more" }));
    await screen.findByText("acme/repo-004");
    expect(calls.some((c) => c.path.includes("cursor=c1"))).toBe(true);
    expect(document.querySelector("[data-prr='connect-repos.list.header.count']")?.textContent).toBe("5");
    expect(document.querySelector("[data-prr='connect-repos.all-loaded']")?.textContent).toBe("All repos loaded");
    expect(document.querySelector("[data-prr='connect-repos.load-more']")).toBeNull();
    expectAllHooked(panel());
  });

  it("a badCursor answer on a next page restarts that forge's list from page 1, ticks kept", async () => {
    const user = userEvent.setup();
    const { calls } = setup({ ghPages: [mkRepos("acme", 1, 3), mkRepos("acme", 4, 2)], ghBadCursorOnce: "c1" });
    await toStep2(user);
    await screen.findByText("acme/repo-001");
    await user.click(screen.getByRole("checkbox", { name: /acme\/repo-002/ }));
    const firstPageCalls = () => calls.filter((c) => c.path.startsWith("/api/forges/github/repos/page") && !c.path.includes("cursor=")).length;
    expect(firstPageCalls()).toBe(1);
    await user.click(screen.getByRole("button", { name: "Load more" }));
    // No broken state: the list is fetched again from page 1 and no error is shown.
    await waitFor(() => expect(firstPageCalls()).toBe(2));
    await screen.findByText("acme/repo-001");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByRole("checkbox", { name: /acme\/repo-002/ })).toBeChecked();
    await user.click(await screen.findByRole("button", { name: "Load more" }));
    await screen.findByText("acme/repo-004");
  });

  it("a server that keeps refusing the cursor gets one automatic reset, then the error with Retry", async () => {
    const user = userEvent.setup();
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
    const { calls } = setup({ ghPages: [mkRepos("acme", 1, 3), mkRepos("acme", 4, 2)], ghBadCursorAlways: "c1" });
    await toStep2(user);
    await screen.findByText("acme/repo-001");
    const gh = () => calls.filter((c) => c.path.startsWith("/api/forges/github/repos/page"));
    const firstPages = () => gh().filter((c) => !c.path.includes("cursor=")).length;
    const nextPages = () => gh().filter((c) => c.path.includes("cursor=c1")).length;
    // The sentinel keeps asking for page 2: refused, one reset to page 1, refused again, then the error.
    const alert = await waitFor(() => {
      fire?.();
      return screen.getByRole("alert");
    });
    expect(within(alert).getByRole("button", { name: "Retry" })).toBeInTheDocument();
    const settled = gh().length;
    expect(firstPages()).toBe(2);
    expect(nextPages()).toBe(2);
    await new Promise((r) => setTimeout(r, 150));
    fire?.();
    expect(gh().length).toBe(settled);
    // Retry clears the counter: it asks again (refused), so one more reset is allowed.
    await user.click(within(alert).getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(firstPages()).toBe(3));
  });

  it("a failed next page shows the error with Retry, no Load more and no 'All repos loaded'", async () => {
    const user = userEvent.setup();
    setup({ ghPages: [mkRepos("acme", 1, 3), mkRepos("acme", 4, 2)], ghFailOnce: "c1" });
    await toStep2(user);
    await screen.findByText("acme/repo-001");
    await user.click(screen.getByRole("button", { name: "Load more" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(/GitHub unreachable/);
    expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
    expect(document.querySelector("[data-prr='connect-repos.all-loaded']")).toBeNull();
    await user.click(within(alert).getByRole("button", { name: "Retry" }));
    await screen.findByText("acme/repo-004");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(document.querySelector("[data-prr='connect-repos.all-loaded']")).not.toBeNull();
  });

  it("a failed first GitHub page does not pre-tick; Retry then ticks the suggested repos", async () => {
    const user = userEvent.setup();
    setup({ ghFailOnce: "first" });
    await toStep2(user);
    await screen.findByRole("alert");
    const checked = () =>
      [...document.querySelectorAll("[data-prr='connect-repos.group.repo'][aria-checked='true']")].map((e) => e.getAttribute("aria-label"));
    expect(checked()).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Retry" }));
    await screen.findByText("acme/api");
    await waitFor(() => expect(checked()).toEqual(["acme/api"]));
  });

  it("loads the next page when the sentinel scrolls into view", async () => {
    const user = userEvent.setup();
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
    setup({ ghPages: [mkRepos("acme", 1, 3), mkRepos("acme", 4, 2)] });
    await toStep2(user);
    await screen.findByText("acme/repo-001");
    await waitFor(() => expect(fire).toBeDefined());
    fire!();
    await screen.findByText("acme/repo-004");
  });

  const bothAccounts = {
    ...noAccountState,
    accounts: [
      { id: 1, forge: "github", host: "github.com", login: "octo", tokenKind: "fineGrained", createdAt: "x" },
      { id: 2, forge: "bitbucket", host: "bitbucket.org", login: "ianw", tokenKind: "apiToken", createdAt: "x" },
    ],
  };

  it("a failing Bitbucket page does not block the GitHub pre-tick", async () => {
    const user = userEvent.setup();
    setup({ bbFail: true, state: bothAccounts });
    await user.click(await screen.findByRole("button", { name: /Next: pick repos/ }));
    await screen.findByText("acme/api");
    const checked = () =>
      [...document.querySelectorAll("[data-prr='connect-repos.group.repo'][aria-checked='true']")].map((e) => e.getAttribute("aria-label"));
    await waitFor(() => expect(checked()).toEqual(["acme/api"]));
  });

  it("the sentinel keeps loading the healthy forge while the other is in error", async () => {
    const user = userEvent.setup();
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
    setup({ ghFailOnce: "first", bbPages: [mkRepos("payco", 1, 2), mkRepos("payco", 3, 2)], state: bothAccounts });
    await user.click(await screen.findByRole("button", { name: /Next: pick repos/ }));
    await screen.findByText("payco/repo-001");
    await screen.findByRole("alert");
    await waitFor(() => expect(fire).toBeDefined());
    fire!();
    await screen.findByText("payco/repo-003");
  });

  it("keeps ticks across a search and across pages", async () => {
    const user = userEvent.setup();
    setup({ ghPages: [mkRepos("acme", 1, 3), mkRepos("acme", 4, 2)], watched: [{ forge: "github", owner: "acme", name: "repo-001", enabled: true }] });
    await toStep2(user);
    await screen.findByText("acme/repo-002");
    await user.click(screen.getByRole("checkbox", { name: "acme/repo-002" }));
    await user.click(screen.getByRole("button", { name: "Load more" }));
    await screen.findByText("acme/repo-004");
    await user.click(screen.getByRole("checkbox", { name: "acme/repo-004" }));
    expect(screen.getByText("3 repos")).toBeInTheDocument();
    // A search that hides every ticked repo does not drop them.
    await user.type(screen.getByLabelText("Search repos"), "zzz");
    await waitFor(() => expect(document.querySelectorAll("[data-prr='connect-repos.group.repo']")).toHaveLength(3));
    expect(screen.queryByRole("checkbox", { name: "acme/repo-004" })).toBeNull();
    expect(screen.getByText("3 repos")).toBeInTheDocument();
  });

  it("shows page warnings, and the other forge's repos survive one forge failing", async () => {
    const user = userEvent.setup();
    setup({ bbWarnings: ["Bitbucket workspace acme-legacy skipped: HTTP 500"], bbPages: [mkRepos("payco", 1, 2)], reposFail: true, state: { ...noAccountState, accounts: [
      { id: 1, forge: "github", host: "github.com", login: "octo", tokenKind: "fineGrained", createdAt: "x" },
      { id: 2, forge: "bitbucket", host: "bitbucket.org", login: "ianw", tokenKind: "apiToken", createdAt: "x" },
    ] } });
    await user.click(await screen.findByRole("button", { name: /Next: pick repos/ }));
    expect(await screen.findByText(/Bitbucket workspace acme-legacy skipped/)).toBeInTheDocument();
    expect(await screen.findByText("payco/repo-001")).toBeInTheDocument();
    expect(screen.getByText(/GitHub unreachable/)).toBeInTheDocument();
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
