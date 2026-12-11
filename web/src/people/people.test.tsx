import { QueryClient } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { LiveStore } from "../api/events";
import { App } from "../App";
import type { WatchedGroup } from "../generated/WatchedGroup";
import { uiStore } from "../keys/ui";
import { makePr } from "../pages/inbox/testkit";
import { makeRouter } from "../router";
import { baseSettings, baseState, FakeEventSource } from "../test/harness";
import { authorWatchId } from "./WatchAuthor";

beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 600 });
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 1000 });
});

afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
});

const group = (over: Partial<WatchedGroup> = {}): WatchedGroup => ({
  id: 1,
  accountId: 1,
  name: "Platform",
  enabled: true,
  createdAt: "2026-12-11T00:00:00Z",
  people: [],
  ...over,
});

/** Stateful fake of the people API (groups live in memory, like the server). */
function renderApp(path: string, opts: { groups?: WatchedGroup[]; prs?: ReturnType<typeof makePr>[]; addError?: { status: number; message: string } } = {}) {
  let groups = opts.groups ?? [];
  const calls: Array<{ method: string; path: string; body: unknown }> = [];
  FakeEventSource.instances = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, path: url, body });
      let data: unknown = {};
      let status = 200;
      let m: RegExpMatchArray | null;
      if (method === "GET" && url === "/api/state") data = baseState;
      else if (method === "GET" && url === "/api/settings") data = baseSettings;
      else if (method === "GET" && url === "/api/watched-repos") data = [];
      else if (method === "GET" && url === "/api/inbox")
        data = { prs: opts.prs ?? [], sectionCounts: {}, repoCounts: {}, budget: null, budgets: [], repoCaps: [], truncated: [], syncedAt: new Date().toISOString() };
      else if (method === "GET" && url === "/api/people/groups") data = { groups };
      else if (method === "POST" && url === "/api/people/groups") {
        const g = group({ id: groups.length + 10, accountId: body.accountId, name: body.name });
        groups = [...groups, g];
        data = g;
      } else if (method === "PATCH" && (m = url.match(/^\/api\/people\/groups\/(\d+)$/))) {
        groups = groups.map((g) => (g.id === Number(m![1]) ? { ...g, ...body } : g));
        data = groups.find((g) => g.id === Number(m![1]));
      } else if (method === "DELETE" && (m = url.match(/^\/api\/people\/groups\/(\d+)$/))) {
        groups = groups.filter((g) => g.id !== Number(m![1]));
        return new Response(null, { status: 204 });
      } else if (method === "POST" && (m = url.match(/^\/api\/people\/groups\/(\d+)\/people$/))) {
        if (opts.addError) {
          status = opts.addError.status;
          data = { code: "x", message: opts.addError.message };
        } else {
          const login = body.login ?? body.userId;
          const person = { id: 100, groupId: Number(m[1]), userId: login, login, createdAt: "2026-12-11T00:00:00Z" };
          groups = groups.map((g) => (g.id === Number(m![1]) ? { ...g, people: [...g.people, person] } : g));
          data = person;
        }
      } else if (method === "DELETE" && (m = url.match(/^\/api\/people\/groups\/(\d+)\/people\/(\d+)$/))) {
        groups = groups.map((g) => (g.id === Number(m![1]) ? { ...g, people: g.people.filter((p) => p.id !== Number(m![2])) } : g));
        return new Response(null, { status: 204 });
      }
      return new Response(JSON.stringify(data), { status, headers: { "content-type": "application/json" } });
    }),
  );
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = makeRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<App router={router} queryClient={queryClient} live={new LiveStore()} />);
  return { calls };
}

const press = (key: string) => fireEvent.keyDown(document.body, { key, code: /[a-z]/i.test(key) ? `Key${key.toUpperCase()}` : key });

describe("inbox People section", () => {
  it("shows one reason chip with the group name, and the review-requested PR in both sections", async () => {
    const both = makePr(2, {
      title: "Both",
      sections: ["reviewRequested", "watchedAuthor"],
      watchedBy: [
        { group: "Platform", person: "Ada", personId: "u1" },
        { group: "Friends", person: "Ada", personId: "u1" },
      ],
    });
    const only = makePr(1, { title: "Only people", section: "watchedAuthor", watchedBy: [{ group: "Platform", person: "Grace", personId: "u2" }] });
    renderApp("/inbox", { prs: [only, both] });
    await screen.findByText("Both");
    // In Review requested: the PR with both chips.
    const chips = () => Array.from(document.querySelectorAll('[data-prr="inbox.list.row.title.watched"]')).map((c) => c.textContent);
    // One chip per row: the first group, "+N" for more; the tooltip lists every group and person.
    expect(chips()).toEqual(["Platform+1"]);
    const first = document.querySelector('[data-prr="inbox.list.row.title.watched"]')!;
    expect(first).toHaveAttribute("data-ui", "chip");
    expect(first.getAttribute("title")).toBe("Platform: Ada\nFriends: Ada");
    press("5");
    await waitFor(() => expect(screen.getByText("Only people")).toBeInTheDocument());
    expect(chips()).toContain("Platform");
    expect(document.querySelector('[data-prr="inbox.list.row.title.watched"]')!.getAttribute("title")).toBe("Platform: Grace");
    expect(screen.getByText("Both")).toBeInTheDocument();
  });

  it("w opens the group picker and POSTs the author", async () => {
    const { calls } = renderApp("/inbox", { groups: [group(), group({ id: 2, name: "Elsewhere", accountId: 9 })], prs: [makePr(1, { title: "Mine to watch", author: { login: "ada", isBot: false, avatarUrl: null } })] });
    await screen.findByText("Mine to watch");
    press("w");
    const pick = await screen.findByRole("button", { name: "Platform" });
    expect(screen.queryByRole("button", { name: "Elsewhere" })).toBeNull();
    fireEvent.click(pick);
    await waitFor(() => expect(calls.some((c) => c.method === "POST" && c.path === "/api/people/groups/1/people")).toBe(true));
    expect(calls.find((c) => c.method === "POST" && c.path.endsWith("/people"))!.body).toEqual({ login: "ada" });
    expect(await screen.findByText("Added to Platform.")).toBeInTheDocument();
  });

  it("w shows the API error inline (duplicate)", async () => {
    renderApp("/inbox", { groups: [group()], prs: [makePr(1, { title: "Dup", author: { login: "ada", isBot: false, avatarUrl: null } })], addError: { status: 409, message: "already in this group" } });
    await screen.findByText("Dup");
    press("w");
    fireEvent.click(await screen.findByRole("button", { name: "Platform" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("already in this group");
  });
});

describe("authorWatchId", () => {
  it("GitHub uses the login, Bitbucket the account id", () => {
    expect(authorWatchId("github", { login: "ada", isBot: false, avatarUrl: null })).toEqual({ login: "ada" });
    expect(authorWatchId("bitbucket", { login: "ada", isBot: false, avatarUrl: null, id: "5b1" })).toEqual({ userId: "5b1" });
    expect(authorWatchId("bitbucket", { login: "ada", isBot: false, avatarUrl: null })).toBeNull();
  });
});

describe("Settings People tab", () => {
  it("adds, toggles, renames and deletes a group; adds and removes a person", async () => {
    const { calls } = renderApp("/settings/people");
    await screen.findByText("No groups yet.");
    fireEvent.change(screen.getByLabelText("New group for octo"), { target: { value: "Platform" } });
    fireEvent.click(screen.getByRole("button", { name: "Add group for octo" }));
    await waitFor(() => expect(calls.some((c) => c.method === "POST" && c.path === "/api/people/groups")).toBe(true));
    expect(calls.find((c) => c.method === "POST" && c.path === "/api/people/groups")!.body).toEqual({ accountId: 1, name: "Platform" });
    await screen.findByLabelText("Name of group Platform");

    fireEvent.click(screen.getByRole("switch", { name: "Watch group Platform" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PATCH" && JSON.stringify(c.body) === '{"enabled":false}')).toBe(true));

    const name = screen.getByLabelText("Name of group Platform");
    fireEvent.change(name, { target: { value: "Core" } });
    fireEvent.blur(name);
    await waitFor(() => expect(calls.some((c) => c.method === "PATCH" && JSON.stringify(c.body) === '{"name":"Core"}')).toBe(true));

    fireEvent.change(await screen.findByLabelText("GitHub login for Core"), { target: { value: "ada" } });
    fireEvent.click(screen.getByRole("button", { name: "Add to Core" }));
    await waitFor(() => expect(calls.some((c) => c.method === "POST" && c.path.endsWith("/people"))).toBe(true));
    expect(calls.find((c) => c.method === "POST" && c.path.endsWith("/people"))!.body).toEqual({ login: "ada" });
    fireEvent.click(await screen.findByRole("button", { name: "Remove ada from Core" }));
    await waitFor(() => expect(calls.some((c) => c.method === "DELETE" && c.path === "/api/people/groups/10/people/100")).toBe(true));

    fireEvent.click(screen.getByRole("button", { name: "Delete Core" }));
    fireEvent.click(screen.getByRole("button", { name: "Delete group" }));
    await waitFor(() => expect(calls.some((c) => c.method === "DELETE" && c.path === "/api/people/groups/10")).toBe(true));
    await screen.findByText("No groups yet.");
  });

  it("shows an unknown-user error inline", async () => {
    renderApp("/settings/people", { groups: [group()], addError: { status: 404, message: "no such user" } });
    fireEvent.change(await screen.findByLabelText("GitHub login for Platform"), { target: { value: "nobody" } });
    fireEvent.click(screen.getByRole("button", { name: "Add to Platform" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("no such user");
  });
});
