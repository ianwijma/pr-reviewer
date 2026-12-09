import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createRef, useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { usePr } from "../../api/hooks";
import type { Comment } from "../../generated/Comment";
import type { PrDetail } from "../../generated/PrDetail";
import type { Task } from "../../generated/Task";
import { expectAllHooked } from "../../test/hooks";
import { TasksTab, type TaskRequest, type TasksActions } from "./TasksTab";

const KEY = "bitbucket:payco/billing#902";
const NOW = Date.parse("2026-12-09T12:00:00Z");
const ago = (ms: number) => new Date(NOW - ms).toISOString();
const H = 3_600_000;

const person = (login: string) => ({ login, isBot: false, avatarUrl: null });
const task = (id: string, body: string, over: Partial<Task> = {}): Task => ({
  id,
  body,
  state: "open",
  author: person("s.amrani"),
  createdAt: ago(3 * H),
  ...over,
});

const prComment: Comment = {
  id: "c1",
  kind: "issue",
  author: person("s.amrani"),
  body: "Annual plans round per month. Is that intended?",
  createdAt: ago(4 * H),
  isMine: false,
  hasDisclosure: false,
  url: "https://example.test/c1",
};
const threadComment: Comment = { ...prComment, id: "c2", kind: "review", body: "Line comment" };

const baseTasks = (): Task[] => [
  task("1", "Round annual plans per day", { commentId: "c2" }),
  task("2", "Add a test for the renewal day", { author: person("me"), createdAt: ago(H) }),
  task("3", "Remove debug logging", { state: "resolved", resolvedBy: person("j.kuiper"), resolvedAt: ago(24 * H), commentId: "c1" }),
];

const makeDetail = (tasks: Task[]): PrDetail =>
  ({
    viewer: "me",
    comments: [prComment],
    threads: [{ id: "t1", path: "billing/proration.ts", line: 88, side: "right", outdated: false, resolved: false, comments: [threadComment] }],
    tasks,
    taskCount: tasks.filter((t) => t.state === "open").length,
    caps: { tasks: true },
  }) as unknown as PrDetail;

interface Call {
  method: string;
  path: string;
  body: unknown;
}

let server: PrDetail;
let calls: Call[];
/** Status for the next write; 200 by default. */
let writeStatus = 200;

beforeEach(() => {
  calls = [];
  writeStatus = 200;
  server = makeDetail(baseTasks());
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, path, body });
      const json = (data: unknown, status = 200) => new Response(JSON.stringify(data), { status, headers: { "content-type": "application/json" } });
      if (method === "GET") return json(server);
      if (writeStatus !== 200) return json({ message: "the token cannot write to pull requests" }, writeStatus);
      const id = path.split("/tasks/")[1];
      if (method === "POST") {
        const t = task("99", (body as { body: string }).body, { author: person("me"), commentId: (body as { commentId?: string }).commentId });
        server = makeDetail([...server.tasks, t]);
        return json(t);
      }
      if (method === "DELETE") {
        server = makeDetail(server.tasks.filter((t) => t.id !== id));
        return json({ ok: true });
      }
      const patch = body as { state?: Task["state"]; body?: string };
      const old = server.tasks.find((t) => t.id === id)!;
      const next: Task = { ...old, ...(patch.state ? { state: patch.state } : {}), ...(patch.body ? { body: patch.body } : {}) };
      server = makeDetail(server.tasks.map((t) => (t.id === id ? next : t)));
      return json(next);
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const q = (prr: string) => Array.from(document.querySelectorAll<HTMLElement>(`[data-prr="${prr}"]`));
const one = (prr: string) => {
  const el = q(prr)[0];
  if (!el) throw new Error(`no element ${prr}`);
  return el;
};
const rowOf = (text: string) => q("review.tasks.item").find((r) => r.textContent?.includes(text));
const writes = () => calls.filter((c) => c.method !== "GET");

const actions = createRef<TasksActions | null>();

function Host({ initial = null }: { initial?: TaskRequest | null }) {
  const pr = usePr(KEY);
  const [request, setRequest] = useState<TaskRequest | null>(initial);
  if (!pr.data) return null;
  return <TasksTab detail={pr.data} prKey={KEY} now={NOW} onTab={() => undefined} request={request} onRequestHandled={() => setRequest(null)} actionsRef={actions} />;
}

async function show(initial: TaskRequest | null = null) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const utils = render(
    <QueryClientProvider client={qc}>
      <Host initial={initial} />
    </QueryClientProvider>,
  );
  await screen.findByText("Tasks");
  return utils;
}

describe("Tasks tab list", () => {
  it("shows the open and resolved counts, open tasks first, resolved under a toggle", async () => {
    await show();
    expect(one("review.tasks.header.open").textContent).toBe("2 open");
    expect(one("review.tasks.header.resolved").textContent).toBe("1 resolved");
    const order = q("review.tasks.item").map((r) => r.getAttribute("data-state"));
    expect(order).toEqual(["open", "open", "resolved"]);
    expect(one("review.tasks.resolved-toggle.label").textContent).toBe("1 resolved task");
    fireEvent.click(one("review.tasks.resolved-toggle.show"));
    expect(q("review.tasks.resolved-list")).toHaveLength(0);
    expect(q("review.tasks.item")).toHaveLength(2);
  });

  it("marks a task on a comment (kind, link to its place, quote) and a task on the PR", async () => {
    await show();
    const onComment = rowOf("Round annual plans")!;
    expect(onComment.getAttribute("data-link")).toBe("comment");
    expect(onComment.querySelector('[data-prr="review.tasks.item.meta.kind"]')?.textContent).toBe("On comment");
    expect(onComment.querySelector('[data-prr="review.tasks.item.meta.link"]')?.textContent).toBe("billing/proration.ts:88");
    expect(onComment.querySelector('[data-prr="review.tasks.item.quote"]')?.textContent).toContain("“Line comment”");
    const onPr = rowOf("renewal day")!;
    expect(onPr.getAttribute("data-link")).toBe("pr");
    expect(onPr.querySelector('[data-prr="review.tasks.item.meta.kind"]')?.textContent).toBe("On the PR");
    expect(onPr.querySelector('[data-prr="review.tasks.item.meta.link"]')).toBeNull();
    expect(onPr.querySelector('[data-prr="review.tasks.item.meta.who"]')?.textContent).toContain("you · 1 h ago");
  });

  it("shows who resolved a resolved task, with Reopen on the current row", async () => {
    await show();
    const done = rowOf("Remove debug logging")!;
    expect(done.querySelector('[data-prr="review.tasks.item.meta.who"]')?.textContent).toContain("Resolved by j.kuiper · 24 h ago");
    expect(done.querySelector('[data-prr="review.tasks.item.meta.link"]')?.textContent).toBe("PR comment");
    fireEvent.click(done);
    expect(done.querySelector('[data-prr="review.tasks.item.actions.reopen"]')).not.toBeNull();
    expect(done.querySelector('[data-prr="review.tasks.item.actions.resolve"]')).toBeNull();
  });

  it("shows the empty state with a New task button when there are no tasks", async () => {
    server = makeDetail([]);
    await show();
    expect(one("review.tasks.empty.title").textContent).toBe("No tasks on this PR");
    fireEvent.click(one("review.tasks.empty.action"));
    expect(q("review.tasks.composer")).toHaveLength(1);
    expect(q("review.tasks.empty")).toHaveLength(0);
  });

  it("gives every element a data-prr hook", async () => {
    const { container } = await show();
    fireEvent.click(one("review.tasks.header.new"));
    expectAllHooked(container);
  });
});

describe("resolve, reopen, edit, delete", () => {
  it("Resolve sends state=resolved and moves the row to the resolved list", async () => {
    await show();
    const row = rowOf("renewal day")!;
    fireEvent.click(row);
    fireEvent.click(row.querySelector('[data-prr="review.tasks.item.actions.resolve"]')!);
    await waitFor(() => expect(rowOf("renewal day")?.getAttribute("data-state")).toBe("resolved"));
    expect(writes()).toEqual([{ method: "PATCH", path: "/api/prs/bitbucket%3Apayco%2Fbilling%23902/tasks/2", body: { state: "resolved" } }]);
    expect(one("review.tasks.header.open").textContent).toBe("1 open");
  });

  it("the checkbox resolves, and on a resolved task reopens", async () => {
    await show();
    fireEvent.click(rowOf("renewal day")!.querySelector('[data-prr="review.tasks.item.check"]')!);
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(writes()[0]?.body).toEqual({ state: "resolved" });
    await waitFor(() => expect(rowOf("Remove debug logging")).toBeDefined());
    fireEvent.click(rowOf("Remove debug logging")!.querySelector('[data-prr="review.tasks.item.check"]')!);
    await waitFor(() => expect(writes()).toHaveLength(2));
    expect(writes()[1]?.body).toEqual({ state: "open" });
    await waitFor(() => expect(rowOf("Remove debug logging")?.getAttribute("data-state")).toBe("open"));
  });

  it("the keys act on the current row: move, resolve or reopen, edit", async () => {
    await show();
    expect(rowOf("Round annual plans")?.hasAttribute("data-current")).toBe(true);
    act(() => actions.current?.move(1));
    expect(rowOf("renewal day")?.hasAttribute("data-current")).toBe(true);
    act(() => actions.current?.edit());
    const field = one("review.tasks.composer.input.field") as HTMLTextAreaElement;
    expect(field.value).toBe("Add a test for the renewal day");
    expect(one("review.tasks.composer.header.title").textContent).toBe("Edit task");
    fireEvent.change(field, { target: { value: "Add a test for the renewal day and DST" } });
    fireEvent.keyDown(field, { key: "Enter", ctrlKey: true });
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(writes()[0]?.body).toEqual({ body: "Add a test for the renewal day and DST" });
    expect(q("review.tasks.composer")).toHaveLength(0);
    act(() => actions.current?.toggle());
    await waitFor(() => expect(writes()).toHaveLength(2));
    expect(writes()[1]?.body).toEqual({ state: "resolved" });
  });

  it("Esc cancels an edit without a request", async () => {
    await show();
    act(() => actions.current?.edit());
    fireEvent.keyDown(one("review.tasks.composer.input.field"), { key: "Escape" });
    expect(q("review.tasks.composer")).toHaveLength(0);
    expect(writes()).toHaveLength(0);
  });

  it("Delete asks first, then sends DELETE; Cancel sends nothing", async () => {
    await show();
    const row = rowOf("renewal day")!;
    fireEvent.click(row);
    fireEvent.click(row.querySelector('[data-prr="review.tasks.item.actions.delete"]')!);
    expect(one("review.tasks.confirm.text").textContent).toContain("removed on Bitbucket for everyone");
    fireEvent.click(one("review.tasks.confirm.actions.cancel"));
    expect(q("review.tasks.confirm")).toHaveLength(0);
    expect(writes()).toHaveLength(0);
    fireEvent.click(rowOf("renewal day")!.querySelector('[data-prr="review.tasks.item.actions.delete"]')!);
    fireEvent.click(one("review.tasks.confirm.actions.delete"));
    await waitFor(() => expect(rowOf("renewal day")).toBeUndefined());
    expect(writes().map((c) => c.method)).toEqual(["DELETE"]);
  });

  it("rolls back and shows a banner with Retry when the forge refuses", async () => {
    await show();
    writeStatus = 403;
    fireEvent.click(rowOf("renewal day")!.querySelector('[data-prr="review.tasks.item.check"]')!);
    await waitFor(() => expect(q("review.tasks.error")).toHaveLength(1));
    expect(one("review.tasks.error.text").textContent).toContain("Could not resolve “Add a test for the renewal day”");
    expect(one("review.tasks.error.text").textContent).toContain("the token cannot write to pull requests");
    await waitFor(() => expect(rowOf("renewal day")?.getAttribute("data-state")).toBe("open"));
    writeStatus = 200;
    fireEvent.click(one("review.tasks.error.retry"));
    await waitFor(() => expect(rowOf("renewal day")?.getAttribute("data-state")).toBe("resolved"));
    expect(q("review.tasks.error")).toHaveLength(0);
  });
});

describe("Go to task", () => {
  it("makes that task the current row, so the keys act on it", async () => {
    await show({ token: 1, focusId: "2" });
    await waitFor(() => expect(rowOf("renewal day")?.hasAttribute("data-current")).toBe(true));
    expect(rowOf("Round annual plans")?.hasAttribute("data-current")).toBe(false);
    expect(q("review.tasks.composer")).toHaveLength(0);
    act(() => actions.current?.toggle());
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(writes()[0]?.path).toContain("/tasks/2");
  });

  it("shows the resolved list when the task is a resolved one", async () => {
    await show();
    fireEvent.click(one("review.tasks.resolved-toggle.show"));
    expect(q("review.tasks.resolved-list")).toHaveLength(0);
    cleanup();
    await show({ token: 1, focusId: "3" });
    await waitFor(() => expect(rowOf("Remove debug logging")?.hasAttribute("data-current")).toBe(true));
  });
});

describe("new task", () => {
  it("New task opens a form on the PR; Create stays disabled until there is text; no disclosure note", async () => {
    await show();
    fireEvent.click(one("review.tasks.header.new"));
    expect(one("review.tasks.composer.header.kind").textContent).toBe("On the PR");
    const create = one("review.tasks.composer.actions.create") as HTMLButtonElement;
    expect(create.disabled).toBe(true);
    expect(document.body.textContent).not.toContain("Posted with prr");
    expect(document.body.textContent).not.toContain("Ends with");
    const field = one("review.tasks.composer.input.field") as HTMLTextAreaElement;
    fireEvent.change(field, { target: { value: "  Check the invoice preview  " } });
    expect(create.disabled).toBe(false);
    fireEvent.click(create);
    await waitFor(() => expect(rowOf("Check the invoice preview")).toBeDefined());
    expect(writes()[0]).toMatchObject({ method: "POST", body: { body: "Check the invoice preview" } });
    expect(writes()[0]?.body).not.toHaveProperty("commentId", expect.anything());
    expect(q("review.tasks.composer")).toHaveLength(0);
  });

  it("a request from a comment opens the form linked to it, with its quote", async () => {
    await show({ token: 1, commentId: "c2" });
    await waitFor(() => expect(q("review.tasks.composer")).toHaveLength(1));
    expect(one("review.tasks.composer.header.kind").textContent).toBe("On comment");
    expect(one("review.tasks.composer.context.text").textContent).toBe("s.amrani · billing/proration.ts:88 · “Line comment”");
    fireEvent.change(one("review.tasks.composer.input.field"), { target: { value: "Fix it" } });
    fireEvent.click(one("review.tasks.composer.actions.create"));
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(writes()[0]?.body).toEqual({ body: "Fix it", commentId: "c2" });
  });

  it("Unlink turns it into a task on the PR", async () => {
    await show({ token: 1, commentId: "c1" });
    await waitFor(() => expect(q("review.tasks.composer")).toHaveLength(1));
    fireEvent.click(one("review.tasks.composer.context.unlink"));
    expect(one("review.tasks.composer.header.kind").textContent).toBe("On the PR");
    fireEvent.change(one("review.tasks.composer.input.field"), { target: { value: "Standalone" } });
    fireEvent.click(one("review.tasks.composer.actions.create"));
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(writes()[0]?.body).toEqual({ body: "Standalone" });
  });
});
