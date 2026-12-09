import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { PrDetail } from "../generated/PrDetail";
import type { Task } from "../generated/Task";
import { api } from "./client";
import { queryKeys } from "./hooks";
import {
  recount,
  tagsKey,
  useCreateTask,
  useDeleteTag,
  useDeleteTask,
  useRenameTag,
  useSetPrTags,
  useTags,
  useUpdateTask,
} from "./tagsTasks";

const task = (id: string, over: Partial<Task> = {}): Task => ({
  id,
  body: `task ${id}`,
  state: "open",
  author: { login: "ann", isBot: false, avatarUrl: null },
  createdAt: "2026-01-01T00:00:00Z",
  ...over,
});

const detail = (over: Partial<PrDetail> = {}): PrDetail =>
  ({ viewer: "me", tasks: [task("1"), task("2")], taskCount: 2, localTags: ["a"], ...over }) as PrDetail;

interface Call {
  method: string;
  url: string;
  body: unknown;
}

/** Stub fetch: `answer(call)` returns [status, json]; resolves when `gate` (if given) opens. */
function stubFetch(answer: (c: Call) => [number, unknown], gate?: Promise<void>) {
  const calls: Call[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const call = { method: init?.method ?? "GET", url, body: init?.body ? JSON.parse(String(init.body)) : undefined };
      calls.push(call);
      if (gate) await gate;
      const [status, json] = answer(call);
      return new Response(JSON.stringify(json), { status });
    }),
  );
  return calls;
}

function setup(pr = detail()) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: Infinity } } });
  qc.setQueryData(queryKeys.pr("k"), pr);
  const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
  return { qc, wrapper };
}

const cached = (qc: QueryClient) => qc.getQueryData<PrDetail>(queryKeys.pr("k"))!;

afterEach(() => vi.unstubAllGlobals());

describe("tags", () => {
  it("getTags reads /api/tags", async () => {
    const calls = stubFetch(() => [200, { tags: [{ tag: "a", count: 2 }] }]);
    const { wrapper } = setup();
    const { result } = renderHook(() => useTags(), { wrapper });
    await waitFor(() => expect(result.current.data?.tags).toEqual([{ tag: "a", count: 2 }]));
    expect(calls[0]).toMatchObject({ method: "GET", url: "/api/tags" });
  });

  it("recount adds, removes and drops empty tags", () => {
    const out = recount([{ tag: "a", count: 1, github: 0, bitbucket: 0 }, { tag: "b", count: 3, github: 0, bitbucket: 0 }], ["a", "b"], ["b", "c"]);
    expect(out).toEqual([{ tag: "b", count: 3, github: 0, bitbucket: 0 }, { tag: "c", count: 1, github: 0, bitbucket: 0 }]);
  });

  it("recount keeps the per-forge split of the PR's forge", () => {
    const start = [{ tag: "a", count: 2, github: 1, bitbucket: 1 }];
    expect(recount(start, ["a"], ["c"], "bitbucket")).toEqual([{ tag: "c", count: 1, github: 0, bitbucket: 1 }, { tag: "a", count: 1, github: 1, bitbucket: 0 }].sort((x, y) => x.tag.localeCompare(y.tag)));
    expect(recount(start, [], ["a"], "github")).toEqual([{ tag: "a", count: 3, github: 2, bitbucket: 1 }]);
  });

  it("setPrTags shows the tags at once and keeps the stored answer", async () => {
    let open!: () => void;
    const gate = new Promise<void>((r) => (open = r));
    const calls = stubFetch(() => [200, { tags: ["a", "b"] }], gate);
    const { qc, wrapper } = setup();
    qc.setQueryData(tagsKey, { tags: [{ tag: "a", count: 1, github: 0, bitbucket: 0 }] });
    const { result } = renderHook(() => useSetPrTags("k"), { wrapper });
    act(() => result.current.mutate(["a", "b"]));
    await waitFor(() => expect(cached(qc).localTags).toEqual(["a", "b"]));
    expect(qc.getQueryData(tagsKey)).toEqual({ tags: [{ tag: "a", count: 1, github: 0, bitbucket: 0 }, { tag: "b", count: 1, github: 0, bitbucket: 0 }] });
    open();
    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(calls[0]).toMatchObject({ method: "PUT", url: "/api/prs/k/tags", body: { tags: ["a", "b"] } });
  });

  it("setPrTags rolls back on error", async () => {
    let open!: () => void;
    const gate = new Promise<void>((r) => (open = r));
    stubFetch(() => [500, { message: "boom" }], gate);
    const { qc, wrapper } = setup();
    const { result } = renderHook(() => useSetPrTags("k"), { wrapper });
    act(() => result.current.mutate(["z"]));
    await waitFor(() => expect(cached(qc).localTags).toEqual(["z"]));
    open();
    await waitFor(() => expect(result.current.isError).toBe(true));
    expect(cached(qc).localTags).toEqual(["a"]);
  });
});

describe("manage tags", () => {
  it("renameTag encodes the tag, sends the name and refetches tags, inbox and PR details", async () => {
    const calls = stubFetch(() => [200, { prs: 3 }]);
    const { qc, wrapper } = setup();
    qc.setQueryData(tagsKey, { tags: [] });
    qc.setQueryData(queryKeys.inbox, { prs: [] });
    const { result } = renderHook(() => useRenameTag(), { wrapper });
    act(() => result.current.mutate({ tag: "a/b c", name: "Hot" }));
    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(result.current.data).toEqual({ prs: 3 });
    expect(calls[0]).toMatchObject({ method: "PATCH", url: "/api/tags/a%2Fb%20c", body: { name: "Hot" } });
    expect(qc.getQueryState(tagsKey)?.isInvalidated).toBe(true);
    expect(qc.getQueryState(queryKeys.inbox)?.isInvalidated).toBe(true);
    expect(qc.getQueryState(queryKeys.pr("k"))?.isInvalidated).toBe(true);
  });

  it("renameTag surfaces the 409 tag_exists", async () => {
    stubFetch(() => [409, { error: "exists", code: "tag_exists" }]);
    const { wrapper } = setup();
    const { result } = renderHook(() => useRenameTag(), { wrapper });
    act(() => result.current.mutate({ tag: "a", name: "b" }));
    await waitFor(() => expect(result.current.isError).toBe(true));
    expect(result.current.error).toMatchObject({ status: 409 });
  });

  it("deleteTag sends DELETE and refetches", async () => {
    const calls = stubFetch(() => [200, { prs: 2 }]);
    const { qc, wrapper } = setup();
    qc.setQueryData(tagsKey, { tags: [] });
    const { result } = renderHook(() => useDeleteTag(), { wrapper });
    act(() => result.current.mutate("old"));
    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(calls[0]).toMatchObject({ method: "DELETE", url: "/api/tags/old" });
    expect(qc.getQueryState(tagsKey)?.isInvalidated).toBe(true);
    expect(qc.getQueryState(queryKeys.pr("k"))?.isInvalidated).toBe(true);
  });
});

describe("tasks", () => {
  it("createTask shows a task at once and swaps in the server's task", async () => {
    let open!: () => void;
    const gate = new Promise<void>((r) => (open = r));
    const calls = stubFetch(() => [200, task("77", { body: "fix it", commentId: "c1" })], gate);
    const { qc, wrapper } = setup();
    const { result } = renderHook(() => useCreateTask("k"), { wrapper });
    act(() => result.current.mutate({ body: "fix it", commentId: "c1" }));
    await waitFor(() => expect(cached(qc).tasks).toHaveLength(3));
    expect(cached(qc).tasks[2]).toMatchObject({ body: "fix it", state: "open", commentId: "c1" });
    expect(cached(qc).taskCount).toBe(3);
    open();
    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(cached(qc).tasks.map((t) => t.id)).toEqual(["1", "2", "77"]);
    expect(calls[0]).toMatchObject({ method: "POST", url: "/api/prs/k/tasks", body: { body: "fix it", commentId: "c1" } });
  });

  it("createTask removes the temporary task when the server refuses", async () => {
    stubFetch(() => [400, { message: "no" }]);
    const { qc, wrapper } = setup();
    const { result } = renderHook(() => useCreateTask("k"), { wrapper });
    act(() => result.current.mutate({ body: "x" }));
    await waitFor(() => expect(result.current.isError).toBe(true));
    expect(cached(qc).tasks.map((t) => t.id)).toEqual(["1", "2"]);
    expect(cached(qc).taskCount).toBe(2);
  });

  it("updateTask resolves optimistically and sends only the state", async () => {
    let open!: () => void;
    const gate = new Promise<void>((r) => (open = r));
    const calls = stubFetch(() => [200, task("1", { state: "resolved" })], gate);
    const { qc, wrapper } = setup();
    const { result } = renderHook(() => useUpdateTask("k"), { wrapper });
    act(() => result.current.mutate({ id: "1", state: "resolved" }));
    await waitFor(() => expect(cached(qc).tasks[0]?.state).toBe("resolved"));
    expect(cached(qc).taskCount).toBe(1);
    open();
    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(calls[0]).toMatchObject({ method: "PATCH", url: "/api/prs/k/tasks/1", body: { state: "resolved" } });
  });

  it("updateTask rolls back a body edit on error", async () => {
    stubFetch(() => [500, { message: "boom" }]);
    const { qc, wrapper } = setup();
    const { result } = renderHook(() => useUpdateTask("k"), { wrapper });
    act(() => result.current.mutate({ id: "2", body: "new text" }));
    await waitFor(() => expect(result.current.isError).toBe(true));
    expect(cached(qc).tasks[1]?.body).toBe("task 2");
  });

  it("deleteTask removes the task and brings it back on error", async () => {
    let open!: () => void;
    const gate = new Promise<void>((r) => (open = r));
    const calls = stubFetch((c) => (c.url.endsWith("/tasks/1") ? [500, { message: "boom" }] : [200, { ok: true }]), gate);
    const { qc, wrapper } = setup();
    const { result } = renderHook(() => useDeleteTask("k"), { wrapper });
    act(() => result.current.mutate("1"));
    await waitFor(() => expect(cached(qc).tasks.map((t) => t.id)).toEqual(["2"]));
    expect(cached(qc).taskCount).toBe(1);
    open();
    await waitFor(() => expect(result.current.isError).toBe(true));
    expect(cached(qc).tasks.map((t) => t.id)).toEqual(["1", "2"]);
    expect(calls[0]).toMatchObject({ method: "DELETE", url: "/api/prs/k/tasks/1" });
  });
});

describe("inbox tag filter", () => {
  it("sends repeated tag parameters", async () => {
    const calls = stubFetch(() => [200, {}]);
    await api.inbox(["a b", "c"]);
    expect(calls[0]?.url).toBe("/api/inbox?tag=a%20b&tag=c");
    await api.inbox();
    expect(calls[1]?.url).toBe("/api/inbox");
  });
});
