import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LiveProvider, LiveStore } from "../../api/events";
import { App } from "../../App";
import type { ChatMessage } from "../../generated/ChatMessage";
import type { ChatSelection } from "../../generated/ChatSelection";
import type { ChatSessionView } from "../../generated/ChatSessionView";
import type { EngineId } from "../../generated/EngineId";
import type { EnginesStatus } from "../../generated/EnginesStatus";
import type { PrDetail } from "../../generated/PrDetail";
import type { ServerEvent } from "../../generated/ServerEvent";
import { uiStore } from "../../keys/ui";
import { makeRouter } from "../../router";
import { enginesOk, stubAiServer } from "../../test/aiHarness";
import { expectAllHooked } from "../../test/hooks";
import { makePr } from "../inbox/testkit";
import { answerTarget, ChatDrawer } from "./ChatDrawer";
import { ChatContext, type ChatApi, type PendingChatRequest } from "./chatContext";

const PR = makePr(7, { title: "Add retry to the sync worker" });
const KEY = PR.prKey;
const PR_PATH = `/api/prs/${encodeURIComponent(KEY)}`;
const NOW = new Date().toISOString();
const RUN = 50;

const bothReady: EnginesStatus = {
  ...enginesOk,
  engines: enginesOk.engines.map((e) => ({ ...e, detect: { ...e.detect, loggedIn: true } })),
};

const session = (id: number, engine: EngineId, messages: ChatMessage[] = [], over: object = {}): ChatSessionView => ({
  session: { id, prKey: KEY, engine, headSha: "head111", createdAt: NOW, updatedAt: NOW, ...over },
  messages,
});
const msg = (id: number, sessionId: number, role: "user" | "assistant", content: string, over: Partial<ChatMessage> = {}): ChatMessage => ({
  id,
  sessionId,
  role,
  content,
  createdAt: NOW,
  ...over,
});

interface Fake {
  sessions: ChatSessionView[];
  jobState: "queued" | "running" | "done" | "failed" | "cancelled";
  engines?: EnginesStatus;
}

/** A fake server for the chat routes, on top of the AI harness (settings, engines). */
function server(fake: Fake) {
  let nextSession = 100;
  return stubAiServer({
    engines: fake.engines ?? bothReady,
    extra: (method, path, body) => {
      const b = body as Record<string, unknown> | undefined;
      if (method === "GET" && path === `${PR_PATH}/chat`) return { sessions: fake.sessions };
      if (method === "POST" && path === `${PR_PATH}/chat`) {
        let s = fake.sessions.find((x) => x.session.id === b?.sessionId);
        if (!s) {
          s = session(nextSession++, b?.engine as EngineId);
          fake.sessions = [s, ...fake.sessions];
        }
        const m = msg(900 + s.messages.length, s.session.id, "user", String(b?.text), { selection: b?.selection as ChatSelection | undefined });
        s.messages = [...s.messages, m];
        fake.jobState = "running";
        return { session: s.session, message: m, runId: RUN };
      }
      if (method === "GET" && path === `/api/ai/jobs/${RUN}`) {
        return { run: { id: RUN, prKey: KEY, state: fake.jobState, kind: "chat" }, maskedSecrets: 0, droppedFindings: null, log: [] };
      }
      if (method === "POST" && path === `/api/ai/jobs/${RUN}/cancel`) {
        fake.jobState = "cancelled";
        return {};
      }
      if (method === "DELETE" && path.startsWith("/api/chat/")) {
        const id = Number(path.split("/").pop());
        fake.sessions = fake.sessions.filter((s) => s.session.id !== id);
        return {};
      }
      if (method === "POST" && path.startsWith("/api/chat/messages/") && path.endsWith("/draft")) {
        return b?.selection ? { draft: { id: 5 }, reviewDraft: null } : { draft: null, reviewDraft: { prKey: KEY, summary: "x", updatedAt: NOW } };
      }
      return undefined;
    },
  });
}

function Harness({
  selection = null,
  request = null,
  goToFile,
}: {
  selection?: ChatSelection | null;
  request?: PendingChatRequest | null;
  goToFile?: (path: string, line?: number) => void;
}) {
  const [open, setOpen] = useState(true);
  const api: ChatApi = { open, request, selection, openChat: () => setOpen(true), closeChat: () => setOpen(false), reportSelection: () => {}, goToFile };
  return (
    <ChatContext.Provider value={api}>
      <ChatDrawer prKey={KEY} />
    </ChatContext.Provider>
  );
}

function renderDrawer(fake: Fake, props: Parameters<typeof Harness>[0] = {}) {
  const s = server(fake);
  const live = new LiveStore();
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={queryClient}>
      <LiveProvider store={live}>
        <Harness {...props} />
      </LiveProvider>
    </QueryClientProvider>,
  );
  return { ...s, live, qc: queryClient, emit: (ev: ServerEvent) => act(() => live.apply(ev)) };
}

const q = (prr: string) => Array.from(document.querySelectorAll<HTMLElement>(`[data-prr="${prr}"]`));
const one = (prr: string) => {
  const els = q(prr);
  if (els.length !== 1) throw new Error(`expected one ${prr}, found ${els.length}`);
  return els[0]!;
};
const posts = (calls: Array<{ method: string; path: string; body: unknown }>, path: string) => calls.filter((c) => c.method === "POST" && c.path === path);
const ask = (text: string) => {
  const box = one("chat.drawer.composer.input") as HTMLTextAreaElement;
  fireEvent.change(box, { target: { value: text } });
  fireEvent.keyDown(box, { key: "Enter", code: "Enter", ctrlKey: true });
};
const delta = (sessionId: number, d: string, tool?: string): ServerEvent => ({ type: "aiChatDelta", sessionId, delta: d, tool });

afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
});

describe("chat drawer (WP4: C1, C2)", () => {
  it("answerTarget: the asked lines win, else the first path:line in the answer", () => {
    expect(answerTarget("see src/a.ts:12", { path: "src/b.ts", side: "right", startLine: 4, endLine: 6 })).toEqual({ path: "src/b.ts", line: 4 });
    expect(answerTarget("Only `routes/login.ts:34` calls it", undefined)).toEqual({ path: "routes/login.ts", line: 34 });
    expect(answerTarget("nothing to see", undefined)).toBeUndefined();
  });

  it("keeps the suggestion chips with messages, shows the engine key on Codex, and has Go to file", async () => {
    const sel: ChatSelection = { path: "auth/refresh.ts", side: "right", startLine: 76, endLine: 78 };
    const fake: Fake = {
      sessions: [session(1, "claude-code", [msg(1, 1, "user", "Why?", { selection: sel }), msg(2, 1, "assistant", "Because.")])],
      jobState: "done",
    };
    const goToFile = vi.fn();
    renderDrawer(fake, { goToFile });
    await waitFor(() => expect(q("chat.drawer.message")).toHaveLength(2));
    expect(q("chat.drawer.composer.suggestions.item").map((e) => e.textContent)).toEqual(["Explain this change", "What could break?", "Draft a review summary"]);
    const opts = q("chat.drawer.header.engine.option");
    expect(opts[0]?.querySelector('[data-prr="chat.drawer.header.engine.key"]')).toBeNull();
    expect(opts[1]?.querySelector('[data-prr="chat.drawer.header.engine.key"]')?.textContent).toMatch(/E$/);
    fireEvent.click(one("chat.drawer.message.text.actions.goto"));
    expect(goToFile).toHaveBeenCalledWith("auth/refresh.ts", 76);
  });
});

describe("chat drawer", () => {
  it("sends a question, streams tool lines and text, then shows the stored answer", async () => {
    const fake: Fake = { sessions: [], jobState: "running" };
    const { calls, emit, qc } = renderDrawer(fake);
    await waitFor(() => expect(q("chat.drawer.header.engine.option")[0]?.getAttribute("aria-checked")).toBe("true"));
    ask("Is the grace period a problem?");
    await waitFor(() => expect(posts(calls, `${PR_PATH}/chat`)).toHaveLength(1));
    expect(posts(calls, `${PR_PATH}/chat`)[0]!.body).toMatchObject({ text: "Is the grace period a problem?", engine: "claude-code" });
    expect(posts(calls, `${PR_PATH}/chat`)[0]!.body).not.toHaveProperty("sessionId");
    await waitFor(() => expect(q("chat.drawer.composer.footer.stop")).toHaveLength(1));

    emit(delta(100, "", "Read auth/store.ts"));
    emit(delta(100, "A short grace period is "));
    emit(delta(100, "a known pattern."));
    await waitFor(() => expect(one("chat.drawer.message.activity").textContent).toBe("Read auth/store.ts"));
    expect(document.body.textContent).toContain("A short grace period is a known pattern.");
    expect(one("chat.drawer.message.duration").textContent).toContain("streaming");

    // The job ends: the answer is stored, the live bubble goes.
    fake.sessions[0]!.messages.push(msg(901, 100, "assistant", "A short grace period is a known pattern.", { runId: RUN, tools: ["Read auth/store.ts"] }));
    fake.jobState = "done";
    // In the app the `aiJob` event invalidates the jobs and chat queries (events.tsx); do the same here.
    await act(() => qc.invalidateQueries());
    await waitFor(() => expect(q("chat.drawer.composer.footer.stop")).toHaveLength(0));
    await waitFor(() => expect(q("chat.drawer.message.duration")).toHaveLength(0));
    expect(q("chat.drawer.message")).toHaveLength(2);
    expect(document.body.textContent).toContain("A short grace period is a known pattern.");
    expect(one("chat.drawer.composer.footer.usage").textContent).toContain("no cost yet");
  });

  it("Stop cancels the running chat job", async () => {
    const fake: Fake = { sessions: [], jobState: "running" };
    const { calls } = renderDrawer(fake);
    await waitFor(() => expect(q("chat.drawer.header.engine.option")).toHaveLength(2));
    ask("Explain");
    await waitFor(() => expect(q("chat.drawer.composer.footer.stop")).toHaveLength(1));
    fireEvent.click(one("chat.drawer.composer.footer.stop"));
    await waitFor(() => expect(posts(calls, `/api/ai/jobs/${RUN}/cancel`)).toHaveLength(1));
    await waitFor(() => expect(q("chat.drawer.composer.footer.stop")).toHaveLength(0));
  });

  it("switching engine starts a new session and the old one stays readable", async () => {
    const fake: Fake = {
      sessions: [session(7, "claude-code", [msg(1, 7, "user", "Old question"), msg(2, 7, "assistant", "Old answer")], { lastTotalCostUsd: 0.04 })],
      jobState: "done",
    };
    const { calls } = renderDrawer(fake);
    await waitFor(() => expect(document.body.textContent).toContain("Old answer"));
    expect(one("chat.drawer.composer.footer.usage").textContent).toContain("$0.04");

    fireEvent.click(q("chat.drawer.header.engine.option")[1]!); // Codex
    await waitFor(() => expect(document.body.textContent).not.toContain("Old answer"));
    expect(q("chat.drawer.message")).toHaveLength(0);
    ask("New question for Codex");
    await waitFor(() => expect(posts(calls, `${PR_PATH}/chat`)).toHaveLength(1));
    const body = posts(calls, `${PR_PATH}/chat`)[0]!.body as Record<string, unknown>;
    expect(body.engine).toBe("codex");
    expect(body).not.toHaveProperty("sessionId");

    // The old session is a tab; it reads again.
    const tabs = await waitFor(() => {
      const t = q("chat.drawer.sessions.item");
      expect(t).toHaveLength(2);
      return t;
    });
    fireEvent.click(tabs.find((t) => t.textContent?.startsWith("Claude Code"))!);
    await waitFor(() => expect(document.body.textContent).toContain("Old answer"));
  });

  it("Make draft: with a selection it is a line draft on that range", async () => {
    const sel: ChatSelection = { path: "src/app.ts", side: "right", startLine: 40, endLine: 58 };
    const fake: Fake = {
      sessions: [session(7, "claude-code", [msg(1, 7, "user", "What is this?", { selection: sel }), msg(2, 7, "assistant", "It retries.")])],
      jobState: "done",
    };
    const { calls } = renderDrawer(fake);
    await waitFor(() => expect(document.body.textContent).toContain("It retries."));
    fireEvent.click(one("chat.drawer.message.text.actions.draft"));
    await waitFor(() => expect(posts(calls, "/api/chat/messages/2/draft")).toHaveLength(1));
    expect(posts(calls, "/api/chat/messages/2/draft")[0]!.body).toEqual({ selection: sel });
    await waitFor(() => expect(one("chat.drawer.message.text.status").textContent).toContain("L40-58"));
    // Nothing is posted to the forge.
    expect(calls.filter((c) => c.method !== "GET").map((c) => c.path)).toEqual(["/api/chat/messages/2/draft"]);
  });

  it("Make draft: without a selection it goes to the review summary draft", async () => {
    const fake: Fake = {
      sessions: [session(7, "claude-code", [msg(1, 7, "user", "Summarise"), msg(2, 7, "assistant", "Looks fine.")])],
      jobState: "done",
    };
    const { calls } = renderDrawer(fake);
    await waitFor(() => expect(document.body.textContent).toContain("Looks fine."));
    fireEvent.click(one("chat.drawer.message.text.actions.draft"));
    await waitFor(() => expect(posts(calls, "/api/chat/messages/2/draft")).toHaveLength(1));
    expect(posts(calls, "/api/chat/messages/2/draft")[0]!.body).toEqual({});
    await waitFor(() => expect(one("chat.drawer.message.text.status").textContent).toContain("review summary draft"));
  });

  it("Clear chat deletes the session", async () => {
    const fake: Fake = { sessions: [session(7, "claude-code", [msg(1, 7, "user", "Hi"), msg(2, 7, "assistant", "Hello")])], jobState: "done" };
    const { calls } = renderDrawer(fake);
    await waitFor(() => expect(document.body.textContent).toContain("Hello"));
    fireEvent.click(one("chat.drawer.header.clear"));
    await waitFor(() => expect(calls.filter((c) => c.method === "DELETE" && c.path === "/api/chat/7")).toHaveLength(1));
    await waitFor(() => expect(q("chat.drawer.message")).toHaveLength(0));
    expect(q("chat.drawer.sessions.item")).toHaveLength(0);
  });

  it("the diff selection is a context chip, goes with the question, and can be removed", async () => {
    const sel: ChatSelection = { path: "src/app.ts", side: "right", startLine: 40, endLine: 58 };
    const { calls } = renderDrawer({ sessions: [], jobState: "running" }, { selection: sel });
    const chips = () => q("chat.drawer.context.item").map((c) => c.textContent);
    await waitFor(() => expect(chips()).toContain("PR diff"));
    expect(chips()).toContain("Selected lines L40-58✕");
    expect(chips()).toContain("Checkout: no");
    ask("What does this do?");
    await waitFor(() => expect(posts(calls, `${PR_PATH}/chat`)).toHaveLength(1));
    expect(posts(calls, `${PR_PATH}/chat`)[0]!.body).toMatchObject({ selection: sel });
  });

  it("removing the selection chip leaves it out of the question", async () => {
    const sel: ChatSelection = { path: "src/app.ts", side: "right", startLine: 40, endLine: 58 };
    const { calls } = renderDrawer({ sessions: [], jobState: "running" }, { selection: sel });
    await waitFor(() => expect(q("chat.drawer.context.remove")).toHaveLength(1));
    fireEvent.click(one("chat.drawer.context.remove"));
    expect(q("chat.drawer.context.remove")).toHaveLength(0);
    ask("Whole PR?");
    await waitFor(() => expect(posts(calls, `${PR_PATH}/chat`)).toHaveLength(1));
    expect(posts(calls, `${PR_PATH}/chat`)[0]!.body).not.toHaveProperty("selection");
  });

  it("an asked-about finding shows as a chip and its id goes with the question", async () => {
    const request: PendingChatRequest = { nonce: 1, finding: { id: 77, title: "Token reuse" } as never };
    const { calls } = renderDrawer({ sessions: [], jobState: "running" }, { request });
    await waitFor(() => expect(q("chat.drawer.context.item").map((c) => c.textContent)).toContain("Finding: Token reuse✕"));
    ask("Is this real?");
    await waitFor(() => expect(posts(calls, `${PR_PATH}/chat`)).toHaveLength(1));
    expect(posts(calls, `${PR_PATH}/chat`)[0]!.body).toMatchObject({ findingId: 77 });
  });

  it("every element carries a data-prr hook", async () => {
    const fake: Fake = {
      sessions: [session(7, "claude-code", [msg(1, 7, "user", "Why?", { selection: { path: "a", side: "right", startLine: 1, endLine: 2 } }), msg(2, 7, "assistant", "- one\n- two\n\n`code`", { tools: ["Read a.ts"] })])],
      jobState: "done",
    };
    renderDrawer(fake, { selection: { path: "a", side: "right", startLine: 1, endLine: 2 } });
    await waitFor(() => expect(q("chat.drawer.message")).toHaveLength(2));
    expectAllHooked(one("chat.drawer"));
  });
});

describe("chat keys", () => {
  function renderPage() {
    const live = new LiveStore();
    const detail = {
      summary: PR, risk: { score: 0, tier: "low", reasons: [], pathsKnown: true }, nodeId: "n", body: "", headRef: "f", baseRef: "main", headSha: "head111", baseSha: "base000", mergeable: "mergeable", mergeState: "clean",
      reviewers: [], commits: [], reviews: [], comments: [], threads: [], checks: [], linkedIssues: [], changedFiles: 0, url: PR.url, viewer: "reviewer", canDismiss: false,
      caps: { viewedFiles: true, pendingReview: true, suggestions: true, labels: true, reactions: false, tasks: false, reopen: true, fileComments: true, crossRepoSearch: true, autoMerge: false, updateBranch: false, prCommentReplies: false, mergeQueue: true, atomicReview: true },
      tasks: [], taskCount: 0, localTags: [],
    } as unknown as PrDetail;
    const s = stubAiServer({
      engines: bothReady,
      extra: (method, path) => {
        if (method !== "GET") return undefined;
        if (path === PR_PATH) return detail;
        if (path === `${PR_PATH}/chat`) return { sessions: [] };
        if (path.startsWith(`${PR_PATH}/files`)) return { files: [], changedFiles: 0, shown: 0, headSha: "head111", range: { kind: "all" } };
        if (path === `${PR_PATH}/drafts`) return [];
        if (path === `${PR_PATH}/review-draft`) return { prKey: KEY, summary: "", updatedAt: NOW };
        return undefined;
      },
    });
    const router = makeRouter(createMemoryHistory({ initialEntries: [`/pr/${encodeURIComponent(KEY)}?tab=overview`] }));
    render(<App router={router} queryClient={new QueryClient({ defaultOptions: { queries: { retry: false } } })} live={live} />);
    return s;
  }
  const press = (key: string, init: KeyboardEventInit = {}) => fireEvent.keyDown(document.body, { key, code: key === "." || key === ">" ? "Period" : key, ...init });

  it("`.` opens and closes the drawer, `Shift+.` opens it", async () => {
    renderPage();
    await screen.findByText("Add retry to the sync worker");
    expect(q("chat.drawer")).toHaveLength(0);
    press(".");
    await waitFor(() => expect(q("chat.drawer")).toHaveLength(1));
    // Typing in the box does not trigger the key; Escape in the box closes.
    fireEvent.keyDown(one("chat.drawer.composer.input"), { key: ".", code: "Period" });
    expect(q("chat.drawer")).toHaveLength(1);
    press(".");
    await waitFor(() => expect(q("chat.drawer")).toHaveLength(0));
    press(">", { shiftKey: true });
    await waitFor(() => expect(q("chat.drawer")).toHaveLength(1));
    fireEvent.keyDown(one("chat.drawer.composer.input"), { key: "Escape", code: "Escape" });
    await waitFor(() => expect(q("chat.drawer")).toHaveLength(0));
  });

  it("the drawer sits beside the PR column in the main row, and the hint bar shows the chat keys", async () => {
    renderPage();
    await screen.findByText("Add retry to the sync worker");
    const labels = () => q("app.hintbar.item.label").map((e) => e.textContent);
    expect(labels()).toContain("tag");
    press(".");
    await waitFor(() => expect(q("chat.drawer")).toHaveLength(1));
    expect(one("chat.drawer").parentElement).toBe(one("app.main"));
    expect(one("review.body").parentElement).toBe(one("app.main"));
    await waitFor(() => expect(labels()).toEqual(expect.arrayContaining(["open / focus chat", "ask about selection", "switch engine", "send", "stop", "close"])));
    expect(labels()).not.toContain("tag");
    press(".");
    await waitFor(() => expect(labels()).toContain("tag"));
  });
});
