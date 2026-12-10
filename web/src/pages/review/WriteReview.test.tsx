import { QueryClient } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LiveStore } from "../../api/events";
import { App } from "../../App";
import type { Draft } from "../../generated/Draft";
import type { MergeOptionsReply } from "../../generated/MergeOptionsReply";
import type { PrDetail } from "../../generated/PrDetail";
import type { ReviewDraft } from "../../generated/ReviewDraft";
import type { SubmitResult } from "../../generated/SubmitResult";
import { uiStore } from "../../keys/ui";
import { makeRouter } from "../../router";
import { baseState, FakeEventSource } from "../../test/harness";
import { expectAllHooked } from "../../test/hooks";
import { makePr } from "../inbox/testkit";

const PR = makePr(7, { title: "Add retry to the sync worker" });
const KEY = PR.prKey;
const PR_PATH = `/api/prs/${encodeURIComponent(KEY)}`;
const NOW = new Date().toISOString();

const draft = (id: number, body: string, over: Partial<Draft> = {}): Draft => ({
  id,
  prKey: KEY,
  subject: "line",
  path: "src/app.ts",
  side: "right",
  line: 10 + id,
  body,
  origin: "human",
  headSha: "head111",
  state: "draft",
  stale: false,
  createdAt: NOW,
  updatedAt: NOW,
  ...over,
});

const detail = (over: Partial<PrDetail> = {}): PrDetail => ({
  summary: PR,
  risk: { score: 0, tier: "low", reasons: [], pathsKnown: true },
  nodeId: "node7",
  body: "",
  headRef: "feat/retry",
  baseRef: "main",
  headSha: "head111",
  baseSha: "base000",
  mergeable: "mergeable",
  mergeState: "clean",
  reviewers: [],
  commits: [
    { oid: "abc1234", headline: "Add retry", author: "octo", committedAt: NOW },
    { oid: "def5678", headline: "Tune backoff", author: "octo", committedAt: NOW },
  ],
  reviews: [],
  comments: [],
  threads: [],
  checks: [],
  linkedIssues: [],
  changedFiles: 0,
  url: PR.url,
  viewer: "reviewer",
  canDismiss: false,
  caps: {
    viewedFiles: true, pendingReview: true, suggestions: true, labels: true, reactions: false, tasks: false,
    reopen: true, fileComments: true, crossRepoSearch: true, autoMerge: false, updateBranch: false,
    prCommentReplies: false, mergeQueue: true, atomicReview: true,
  },
  tasks: [],
  taskCount: 0,
  localTags: [],
  ...over,
});

const readyOptions = (over: Partial<MergeOptionsReply> = {}): MergeOptionsReply => ({
  contentsWrite: "unknown",
  allowed: ["merge", "squash"],
  defaultMethod: "squash",
  deleteBranchDefault: true,
  canDeleteBranch: true,
  headlines: { merge: "Merge pull request #7", squash: "Add retry (#7)", rebase: "" },
  bodies: { merge: "feat/retry", squash: "* Add retry\n* Tune backoff", rebase: "" },
  headSha: "head111",
  blockers: [],
  warnings: [],
  ...over,
});

interface Opts {
  detail?: Partial<PrDetail>;
  drafts?: Draft[];
  reviewDraft?: Partial<ReviewDraft>;
  submit?: SubmitResult | ((body: unknown) => SubmitResult);
  /** The review route answers with this status and body instead of a result. */
  submitRefused?: { status: number; body: unknown };
  merge?: MergeOptionsReply;
  mergeAnswer?: { status: number; body: unknown };
  moveAnswer?: { moved: number; kept: number };
  dismissRefused?: { status: number; body: unknown };
  /** The saved engine is not installed. */
  engineMissing?: boolean;
  /** What the draft-text run ends as (default: done with a summary). */
  draftRun?: { state: "done" | "failed"; summary?: string; error?: string };
}

type Call = { method: string; path: string; body: unknown };

function renderReview(opts: Opts = {}) {
  const calls: Call[] = [];
  let drafts = opts.drafts ?? [];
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
      if (method === "GET" && path === "/api/state") data = { ...baseState, disclosureNote: "_Posted with prr · AI-assisted review_" };
      else if (method === "GET" && path === "/api/inbox") data = { prs: [], sectionCounts: {}, repoCounts: {}, budget: null, truncated: [] };
      else if (method === "GET" && path === PR_PATH) data = detail(opts.detail);
      else if (method === "GET" && path.startsWith(`${PR_PATH}/files`)) data = { files: [], changedFiles: 0, shown: 0, headSha: "head111", range: { kind: "all" } };
      else if (method === "GET" && path === `${PR_PATH}/drafts`) data = drafts;
      else if (method === "PATCH" && path.startsWith(`${PR_PATH}/drafts/`)) {
        const id = Number(path.split("/").pop());
        drafts = drafts.map((d) => (d.id === id ? { ...d, body: (body as { body: string }).body } : d));
        data = drafts.find((d) => d.id === id);
      } else if (method === "DELETE" && path === `${PR_PATH}/drafts`) {
        drafts = [];
        status = 204;
      } else if (method === "DELETE" && path.startsWith(`${PR_PATH}/drafts/`)) {
        const id = Number(path.split("/").pop());
        drafts = drafts.filter((d) => d.id !== id);
        status = 204;
      } else if (method === "POST" && path === `${PR_PATH}/drafts/move`) {
        // Everything moves unless the test scripts an answer (then the drafts stay as they are).
        if (!opts.moveAnswer) drafts = drafts.map((d) => ({ ...d, stale: false }));
        data = opts.moveAnswer ?? { moved: drafts.length, kept: 0 };
      } else if (method === "POST" && path === `${PR_PATH}/drafts/discard-stale`) {
        drafts = drafts.filter((d) => !d.stale);
        status = 204;
      } else if (method === "POST" && path.startsWith(`${PR_PATH}/reviews/`) && path.endsWith("/dismiss")) {
        if (opts.dismissRefused) ({ status, body: data } = opts.dismissRefused);
        else data = { ok: true };
      } else if (method === "GET" && path === `${PR_PATH}/review-draft`)
        data = { prKey: KEY, summary: "", updatedAt: NOW, ...opts.reviewDraft };
      else if (method === "PUT" && path === `${PR_PATH}/review-draft`) data = { prKey: KEY, updatedAt: NOW, ...(body as object) };
      else if (method === "POST" && path === `${PR_PATH}/review`) {
        const b = body as { draftIds: number[] };
        if (opts.submitRefused) ({ status, body: data } = opts.submitRefused);
        else
        data =
          typeof opts.submit === "function"
            ? opts.submit(body)
            : (opts.submit ?? { ok: true, reviewUrl: "https://github.com/x#review", items: b.draftIds.map((draftId) => ({ draftId, ok: true })) });
      } else if (method === "GET" && path === "/api/ai/engines") {
        data = {
          engines: ["claude-code", "codex"].map((engine) => ({
            engine,
            detect: { installed: !opts.engineMissing, loggedIn: true, version: "1" },
            models: [{ value: null, label: "Default" }],
            paused: false,
            running: 0,
            queued: 0,
          })),
          pausedAll: false,
          runsToday: 0,
        };
      } else if (method === "POST" && path === `${PR_PATH}/review-draft/ai`) data = { runId: 41 };
      else if (method === "GET" && path === "/api/ai/jobs/41") {
        const r = opts.draftRun ?? { state: "done", summary: "AI summary." };
        data = { run: { id: 41, prKey: KEY, kind: "draft-text", ...r }, maskedSecrets: 0, droppedFindings: null, log: [] };
      } else if (method === "GET" && path === `${PR_PATH}/merge-options`) data = opts.merge ?? readyOptions();
      else if (method === "POST" && path === `${PR_PATH}/merge`) {
        if (opts.mergeAnswer) ({ status, body: data } = opts.mergeAnswer);
        else data = { ok: true };
      } else if (method === "POST" && path === `${PR_PATH}/state`) data = { ok: true };
      return new Response(status === 204 ? null : JSON.stringify(data), { status, headers: { "content-type": "application/json" } });
    }),
  );
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = makeRouter(createMemoryHistory({ initialEntries: [`/pr/${encodeURIComponent(KEY)}?tab=overview`] }));
  render(<App router={router} queryClient={queryClient} live={new LiveStore()} />);
  return { calls };
}

const q = (prr: string) => Array.from(document.querySelectorAll<HTMLElement>(`[data-prr="${prr}"]`));
const one = (prr: string) => {
  const els = q(prr);
  if (els.length !== 1) throw new Error(`expected one ${prr}, found ${els.length}`);
  return els[0]!;
};
const click = (prr: string, index = 0) => fireEvent.click(q(prr)[index]!);
/** Keys go to the open dialog (the focus trap keeps focus inside it), else to the page. */
const press = (key: string, init: KeyboardEventInit = {}, target: Element | Window = document.querySelector('[role="dialog"]') ?? document.body) =>
  fireEvent.keyDown(target, { key, code: /^[a-z]$/i.test(key) ? `Key${key.toUpperCase()}` : key, ...init });
const shift = (key: string) => press(key, { shiftKey: true });
/** Requests that change something (metrics beacons are not writes to the forge or the drafts). */
const writes = (calls: Call[]) => calls.filter((c) => c.method !== "GET" && !c.path.startsWith("/api/metrics"));
const loaded = () => screen.findByText("Add retry to the sync worker");

beforeEach(() => {
  document.documentElement.setAttribute("data-prr-theme", "raycast");
});
afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("hooks", () => {
  it("every element of the tray, both dialogs and the menu carries a data-prr hook", async () => {
    renderReview({ drafts: [draft(1, "One"), draft(2, "Two", { origin: "ai", state: "failed", error: "nope" })], reviewDraft: { summary: "x" } });
    await loaded();
    await waitFor(() => expect(q("review.drafts.item")).toHaveLength(2));
    click("review.drafts.toggle");
    click("review.drafts.row.edit");
    expectAllHooked(one("review.drafts"));
    shift("S");
    await waitFor(() => expect(q("confirm.verdict.option")).toHaveLength(3));
    expectAllHooked(one("confirm.stage"));
    click("confirm.footer.submit");
    await waitFor(() => expect(q("confirm-progress.header.state")).toHaveLength(1));
    expectAllHooked(one("confirm.stage"));
    click("confirm-progress.footer.close");
    await waitFor(() => expect(q("confirm.stage")).toHaveLength(0));
    shift("M");
    await waitFor(() => expect(q("merge.footer.merge")).toHaveLength(1));
    expectAllHooked(one("merge.stage"));
  });
});

describe("draft tray", () => {
  const two = [draft(1, "Why b here?\nsecond line"), draft(2, "Add a test", { origin: "ai", state: "failed", error: "Line 5 is not part of the diff" })];

  it("shows the count, the note, and drafts that expand into rows", async () => {
    renderReview({ drafts: two });
    await loaded();
    await waitFor(() => expect(one("review.drafts.title").textContent).toBe("Drafts 2"));
    expect(q("review.drafts.note")).toHaveLength(0); // no shared footer line any more
    expect(q("review.drafts.item")).toHaveLength(2);
    expect(q("review.drafts.row")).toHaveLength(0);
    click("review.drafts.toggle");
    expect(q("review.drafts.row")).toHaveLength(2);
    // Each draft shows what it will end with, under itself.
    expect(q("review.drafts.row.disclosure").map((e) => e.textContent)).toEqual([
      "Posted with prr · AI-assisted review",
      "Posted with prr · AI-assisted review",
    ]);
    expect(q("review.drafts.row.location").map((e) => e.textContent)).toEqual(["src/app.ts:11", "src/app.ts:12"]);
    expect(q("review.drafts.row.failure")[0]!.textContent).toBe("Line 5 is not part of the diff");
  });

  it("a draft left posting with an error (ambiguous outcome) reads as failed", async () => {
    renderReview({ drafts: [draft(1, "Why b here?"), draft(2, "Add a test", { state: "posting", error: "timed out" })] });
    await loaded();
    await waitFor(() => expect(q("review.drafts.item")).toHaveLength(2));
    click("review.drafts.toggle");
    expect(q("review.drafts.row.state")).toHaveLength(1);
    expect(one("review.drafts.row.state").textContent).toBe("Failed");
    expect(one("review.drafts.row.failure").textContent).toBe("timed out");
    expect(q("review.drafts.row.edit")).toHaveLength(2);
    expect(q("review.drafts.row.delete")).toHaveLength(2);
    shift("S");
    await waitFor(() => expect(q("confirm.drafts.item")).toHaveLength(2));
    expect(q("confirm.drafts.item.failed")).toHaveLength(1);
  });

  it("edits a draft with PATCH and deletes one with DELETE", async () => {
    const { calls } = renderReview({ drafts: two });
    await loaded();
    await waitFor(() => expect(q("review.drafts.item")).toHaveLength(2));
    click("review.drafts.toggle");
    click("review.drafts.row.edit");
    fireEvent.change(one("review.drafts.row.input"), { target: { value: "Why b here? Please explain." } });
    click("review.drafts.row.save");
    await waitFor(() => expect(writes(calls)).toContainEqual({ method: "PATCH", path: `${PR_PATH}/drafts/1`, body: { body: "Why b here? Please explain." } }));
    await waitFor(() => expect(q("review.drafts.row.input")).toHaveLength(0));
    click("review.drafts.row.delete", 1);
    await waitFor(() => expect(writes(calls)).toContainEqual({ method: "DELETE", path: `${PR_PATH}/drafts/2`, body: undefined }));
    await waitFor(() => expect(one("review.drafts.title").textContent).toBe("Drafts 1"));
  });

  it("Discard all asks first, then deletes every draft", async () => {
    const { calls } = renderReview({ drafts: two });
    await loaded();
    await waitFor(() => expect(one("review.drafts.title").textContent).toBe("Drafts 2"));
    click("review.drafts.discard");
    expect(writes(calls)).toHaveLength(0);
    expect(one("review.drafts.discard.confirm.text").textContent).toBe("Discard 2 drafts?");
    click("review.drafts.discard.confirm.no");
    expect(writes(calls)).toHaveLength(0);
    click("review.drafts.discard");
    click("review.drafts.discard.confirm.yes");
    await waitFor(() => expect(writes(calls)).toContainEqual({ method: "DELETE", path: `${PR_PATH}/drafts`, body: undefined }));
    await waitFor(() => expect(one("review.drafts.title").textContent).toBe("Drafts 0"));
  });

  it("Submit review… and Shift+S open the submit dialog", async () => {
    renderReview({ drafts: two });
    await loaded();
    click("review.drafts.submit");
    expect(await screen.findByRole("dialog")).toBeTruthy();
    expect(q("confirm.dialog")).toHaveLength(1);
    press("Escape");
    await waitFor(() => expect(q("confirm.dialog")).toHaveLength(0));
    shift("S");
    await waitFor(() => expect(q("confirm.dialog")).toHaveLength(1));
  });
});

describe("submit dialog", () => {
  const two = [draft(1, "First"), draft(2, "Second")];
  const dialog = async () => {
    await waitFor(() => expect(q("confirm.verdict.option")).toHaveLength(3));
  };
  const selected = () => q("confirm.verdict.option").find((o) => o.getAttribute("aria-checked") === "true")?.querySelector('[data-prr="confirm.verdict.option.label"]')?.textContent;

  it("keys a, r and m choose the verdict, and Mod+Enter posts one review with the chosen drafts", async () => {
    const { calls } = renderReview({ drafts: two });
    await loaded();
    await waitFor(() => expect(one("review.drafts.title").textContent).toBe("Drafts 2"));
    shift("S");
    await dialog();
    expect(selected()).toBe("Comment only");
    press("r");
    expect(selected()).toBe("Request changes");
    press("a");
    expect(selected()).toBe("Approve");
    press("m");
    expect(selected()).toBe("Comment only");
    press("r");
    expect(one("confirm.footer.submit").textContent).toContain("Request changes and post 2 comments");
    fireEvent.change(one("confirm.summary.input.text"), { target: { value: "Needs work" } });
    // Letters typed in the summary do not change the verdict.
    press("a", {}, one("confirm.summary.input.text"));
    expect(selected()).toBe("Request changes");
    click("confirm.drafts.item", 1);
    expect(one("confirm.footer.submit").textContent).toContain("Request changes and post 1 comment");
    press("Enter", { ctrlKey: true });
    await waitFor(() =>
      expect(writes(calls).find((c) => c.path === `${PR_PATH}/review`)?.body).toEqual({ verdict: "requestChanges", summary: "Needs work", draftIds: [1], expectedHeadSha: "head111" }),
    );
    await waitFor(() => expect(one("confirm-progress.header.state").textContent).toBe("Posted"));
    expect(q("confirm-progress.list.item.state").map((e) => e.textContent)).toEqual(["Posted", "Posted"]);
    // The summary was saved before the review went out, so a failed post would not lose it.
    expect(writes(calls).findIndex((c) => c.method === "PUT")).toBeLessThan(writes(calls).findIndex((c) => c.path === `${PR_PATH}/review`));
    click("confirm-progress.footer.close");
    await waitFor(() => expect(q("confirm-progress.footer.close")).toHaveLength(0));
  });

  it("a refusal because the PR got new commits shows the message with a Reload that refetches and keeps the drafts", async () => {
    const message = "The PR changed since you loaded it (new commits). Reload to review the latest changes.";
    const { calls } = renderReview({ drafts: two, submitRefused: { status: 409, body: { error: message, code: "headChanged" } } });
    await loaded();
    await waitFor(() => expect(one("review.drafts.title").textContent).toBe("Drafts 2"));
    shift("S");
    await dialog();
    click("confirm.footer.submit");
    await waitFor(() => expect(one("confirm-progress.error.message").textContent).toBe(message));
    const prGets = () => calls.filter((c) => c.method === "GET" && c.path === PR_PATH).length;
    const before = prGets();
    click("confirm-progress.error.reload");
    await waitFor(() => expect(prGets()).toBeGreaterThan(before));
    // Back on the form, nothing was discarded, and no other write went out.
    await dialog();
    expect(q("confirm-progress.error")).toHaveLength(0);
    expect(writes(calls).map((c) => `${c.method} ${c.path}`)).not.toContain(`DELETE ${PR_PATH}/drafts`);
    expect(one("review.drafts.title").textContent).toBe("Drafts 2");
  });

  it("a refusal that is not about the head shows no Reload", async () => {
    renderReview({ drafts: two, submitRefused: { status: 409, body: { error: "A review is already being posted", code: "draftBusy" } } });
    await loaded();
    await waitFor(() => expect(one("review.drafts.title").textContent).toBe("Drafts 2"));
    shift("S");
    await dialog();
    click("confirm.footer.submit");
    await waitFor(() => expect(one("confirm-progress.error.message").textContent).toBe("A review is already being posted"));
    expect(q("confirm-progress.error.reload")).toHaveLength(0);
  });

  it("opens preselected from the header and the keys, and starts from the saved draft", async () => {
    renderReview({ reviewDraft: { verdict: "requestChanges", summary: "Saved text" } });
    await loaded();
    shift("S");
    await dialog();
    expect(selected()).toBe("Request changes");
    expect((one("confirm.summary.input.text") as HTMLTextAreaElement).value).toBe("Saved text");
    press("Escape");
    await waitFor(() => expect(q("confirm.dialog")).toHaveLength(0));
    click("review.header.action.approve");
    await dialog();
    expect(selected()).toBe("Approve");
    expect(one("confirm.footer.submit").textContent).toContain("Approve");
  });

  it("saves the summary with a debounce", async () => {
    const { calls } = renderReview();
    await loaded();
    shift("S");
    await dialog();
    fireEvent.change(one("confirm.summary.input.text"), { target: { value: "Draft text" } });
    expect(writes(calls)).toHaveLength(0);
    await waitFor(() => expect(writes(calls)).toContainEqual({ method: "PUT", path: `${PR_PATH}/review-draft`, body: { verdict: "comment", summary: "Draft text" } }));
  });

  it("the PR author cannot approve or request changes", async () => {
    renderReview({ detail: { viewer: "octo" }, reviewDraft: { verdict: "approve" } });
    await loaded();
    expect((one("review.header.action.approve") as HTMLButtonElement).disabled).toBe(true);
    expect(one("review.header.action.approve").title).toMatch(/own pull request/);
    shift("A");
    expect(q("confirm.dialog")).toHaveLength(0);
    shift("S");
    await dialog();
    expect(selected()).toBe("Comment only");
    const [approve, request] = q("confirm.verdict.option");
    expect(approve!.getAttribute("aria-disabled")).toBe("true");
    expect(approve!.title).toMatch(/own pull request/);
    expect(request!.getAttribute("aria-disabled")).toBe("true");
    press("a");
    press("r");
    fireEvent.click(approve!);
    expect(selected()).toBe("Comment only");
  });

  it("Comment only with nothing to post is disabled", async () => {
    renderReview();
    await loaded();
    shift("S");
    await dialog();
    expect((one("confirm.footer.submit") as HTMLButtonElement).disabled).toBe(true);
    press("a");
    expect((one("confirm.footer.submit") as HTMLButtonElement).disabled).toBe(false);
    expect(one("confirm.footer.submit").textContent).toContain("Approve");
  });

  const summaryBox = () => one("confirm.summary.input.text") as HTMLTextAreaElement;

  it("Draft with AI fills an empty summary and saves it", async () => {
    const { calls } = renderReview();
    await loaded();
    shift("S");
    await dialog();
    const button = one("confirm.summary.draft-ai") as HTMLButtonElement;
    await waitFor(() => expect(button.disabled).toBe(false));
    click("confirm.summary.draft-ai");
    await waitFor(() => expect(summaryBox().value).toBe("AI summary."));
    expect(calls.find((c) => c.path === `${PR_PATH}/review-draft/ai`)?.body).toEqual({ verdict: "comment" });
    expect(button.textContent).toBe("Draft with AI");
    await waitFor(() =>
      expect(writes(calls).some((c) => c.method === "PUT" && (c.body as { summary: string }).summary === "AI summary.")).toBe(true),
    );
    expect(q("confirm.summary.error")).toHaveLength(0);
  });

  it("Draft with AI appends after a blank line and never overwrites", async () => {
    renderReview({ reviewDraft: { summary: "My own words." } });
    await loaded();
    shift("S");
    await dialog();
    await waitFor(() => expect(summaryBox().value).toBe("My own words."));
    click("confirm.summary.draft-ai");
    await waitFor(() => expect(summaryBox().value).toBe("My own words.\n\nAI summary."));
  });

  it("Draft with AI shows the run's error under the box and leaves the text alone", async () => {
    renderReview({ reviewDraft: { summary: "Mine" }, draftRun: { state: "failed", error: "Claude Code hit its usage limit" } });
    await loaded();
    shift("S");
    await dialog();
    await waitFor(() => expect(summaryBox().value).toBe("Mine"));
    click("confirm.summary.draft-ai");
    await waitFor(() => expect(one("confirm.summary.error").textContent).toBe("Claude Code hit its usage limit"));
    expect(summaryBox().value).toBe("Mine");
    expect((one("confirm.summary.draft-ai") as HTMLButtonElement).disabled).toBe(false);
  });

  it("Draft with AI is disabled with the reason when no engine can run", async () => {
    const { calls } = renderReview({ engineMissing: true });
    await loaded();
    shift("S");
    await dialog();
    const button = one("confirm.summary.draft-ai") as HTMLButtonElement;
    await waitFor(() => expect(button.disabled).toBe(true));
    expect(button.title).toBe("Claude Code is not installed");
    fireEvent.click(button);
    expect(calls.some((c) => c.path.endsWith("/review-draft/ai"))).toBe(false);
  });

  it("ok:false shows each draft's error and Retry sends the review again", async () => {
    const failing: SubmitResult = {
      ok: false,
      error: "Line 12 is not part of the diff",
      posted: 0,
      total: 3,
      headChanged: false,
      items: [
        { draftId: 1, ok: false },
        { draftId: 2, ok: false, error: "Line 12 is not part of the diff" },
      ],
    };
    let attempt = 0;
    const { calls } = renderReview({
      drafts: two,
      submit: (b) =>
        ++attempt === 1
          ? failing
          : { ok: true, posted: 3, total: 3, headChanged: false, items: (b as { draftIds: number[] }).draftIds.map((draftId) => ({ draftId, ok: true })) },
    });
    await loaded();
    await waitFor(() => expect(one("review.drafts.title").textContent).toBe("Drafts 2"));
    shift("S");
    await dialog();
    press("a");
    click("confirm.footer.submit");
    await waitFor(() => expect(one("confirm-progress.header.state").textContent).toBe("Failed"));
    expect(one("confirm-progress.error.message").textContent).toBe("Line 12 is not part of the diff");
    const rows = q("confirm-progress.list.item");
    expect(rows.map((r) => r.querySelector('[data-prr="confirm-progress.list.item.state"]')?.textContent)).toEqual(["Not posted", "Failed", "Not posted"]);
    expect(rows[1]!.querySelector('[data-prr="confirm-progress.list.item.detail"]')?.textContent).toBe("Line 12 is not part of the diff");
    expect(q("confirm-progress.list.item.retry")).toHaveLength(1);
    // Esc closes only when not posting; here it is allowed, but Retry first.
    click("confirm-progress.list.item.retry");
    await waitFor(() => expect(one("confirm-progress.header.state").textContent).toBe("Posted"));
    expect(writes(calls).filter((c) => c.path === `${PR_PATH}/review`)).toHaveLength(2);
  });
});

describe("merge dialog", () => {
  const open = async () => {
    await loaded();
    shift("M");
    await waitFor(() => expect(q("merge.footer.merge").length + q("merge-blocked.footer.merge").length).toBe(1));
  };
  const mergeButton = () => (q("merge.footer.merge")[0] ?? q("merge-blocked.footer.merge")[0]) as HTMLButtonElement;

  it("offers only the allowed strategies and prefills the message per strategy", async () => {
    const { calls } = renderReview();
    await open();
    expect(q("merge.strategy.option.name").map((e) => e.textContent)).toEqual(["Create a merge commit", "Squash and merge"]);
    expect((one("merge.message.title") as HTMLInputElement).value).toBe("Add retry (#7)");
    expect((one("merge.message.body") as HTMLTextAreaElement).value).toBe("* Add retry\n* Tune backoff");
    expect(one("merge.options.option.code").textContent).toBe("feat/retry");
    fireEvent.click(q("merge.strategy.option")[0]!);
    expect((one("merge.message.title") as HTMLInputElement).value).toBe("Merge pull request #7");
    expect(mergeButton().textContent).toContain("Create merge commit");
    fireEvent.click(q("merge.strategy.option")[1]!);
    fireEvent.change(one("merge.message.title"), { target: { value: "Retry the sync (#7)" } });
    expect(mergeButton().disabled).toBe(false);
    click("merge.options.option.toggle"); // delete branch off
    press("Enter", { metaKey: true });
    await waitFor(() =>
      expect(writes(calls).find((c) => c.path === `${PR_PATH}/merge`)?.body).toEqual({
        method: "squash",
        commitHeadline: "Retry the sync (#7)",
        commitBody: "* Add retry\n* Tune backoff",
        deleteBranch: false,
        expectedHeadSha: "head111",
      }),
    );
    await waitFor(() => expect(q("merge.dialog")).toHaveLength(0));
  });

  it("sends the head being viewed with the merge", async () => {
    const { calls } = renderReview({ detail: { headSha: "head222" }, merge: readyOptions({ headSha: "head222" }) });
    await open();
    click("merge.footer.merge");
    await waitFor(() => expect(writes(calls).find((c) => c.path === `${PR_PATH}/merge`)).toBeTruthy());
    expect((writes(calls).find((c) => c.path === `${PR_PATH}/merge`)!.body as { expectedHeadSha: string }).expectedHeadSha).toBe("head222");
  });

  it("blocks the merge when the options describe a newer head than the one on screen", async () => {
    const { calls } = renderReview({ merge: readyOptions({ headSha: "head999" }) });
    await open();
    expect(mergeButton().disabled).toBe(true);
    expect(one("merge-blocked.gates.list").textContent).toContain("New commits were pushed since you loaded this PR. Reload to see them.");
    expect(q("merge-blocked.gates.item.reload")).toHaveLength(1);
    press("Enter", { ctrlKey: true });
    click("merge-blocked.footer.merge");
    expect(writes(calls)).toHaveLength(0);
    const before = calls.filter((c) => c.method === "GET" && c.path === PR_PATH).length;
    click("merge-blocked.gates.item.reload");
    await waitFor(() => expect(calls.filter((c) => c.method === "GET" && c.path === PR_PATH).length).toBeGreaterThan(before));
  });

  it("has no merge queue switch, and hides the delete-branch switch for a fork", async () => {
    const { calls } = renderReview({ merge: readyOptions({ canDeleteBranch: false, deleteBranchDefault: true }) });
    await open();
    expect(q("merge.options.option.toggle")).toHaveLength(0);
    expect(one("merge.dialog").textContent).not.toContain("merge queue");
    click("merge.footer.merge");
    await waitFor(() => expect(writes(calls).find((c) => c.path === `${PR_PATH}/merge`)).toBeTruthy());
    expect((writes(calls).find((c) => c.path === `${PR_PATH}/merge`)!.body as { deleteBranch: boolean }).deleteBranch).toBe(false);
  });

  it("blockers show as red rows and disable Merge", async () => {
    const { calls } = renderReview({
      merge: readyOptions({
        blockers: [
          { kind: "checks", label: "Required check failing: e2e / chromium" },
          { kind: "approvals", label: "Approvals: 0 of 1 required", detail: "waiting for a reviewer" },
        ],
        warnings: ["Some non-required checks are failing"],
      }),
    });
    await open();
    expect(q("merge-blocked.gates.item").filter((e) => e.getAttribute("data-tone") === "bad")).toHaveLength(2);
    expect(one("merge-blocked.gates.label").textContent).toBe("Blocking this merge (2)");
    expect(q("merge-blocked.gates.item").some((e) => e.textContent?.includes("non-required"))).toBe(true);
    expect(mergeButton().disabled).toBe(true);
    press("Enter", { ctrlKey: true });
    click("merge-blocked.footer.merge");
    expect(writes(calls)).toHaveLength(0);
  });

  it("a token without Contents: write disables Merge with the reason", async () => {
    const { calls } = renderReview({ merge: readyOptions({ contentsWrite: "no" }) });
    await open();
    expect(mergeButton().disabled).toBe(true);
    expect(one("merge-blocked.gates.list").textContent).toContain("Your token lacks Contents: write (for merging).");
    expect(one("merge-blocked.gates.list").textContent).toContain("replace the token in Settings > Accounts.");
    press("Enter", { ctrlKey: true });
    expect(writes(calls)).toHaveLength(0);
  });

  it("shows the answer when the merge is refused and stays open", async () => {
    renderReview({ mergeAnswer: { status: 409, body: { error: "Head branch was modified" } } });
    await open();
    click("merge.footer.merge");
    await waitFor(() => expect(one("merge.error.message").textContent).toBe("Head branch was modified"));
    expect(q("merge.dialog")).toHaveLength(1);
  });

  it("the header Merge button is disabled on a closed PR", async () => {
    renderReview({ detail: { summary: { ...PR, state: "closed" } } });
    await loaded();
    expect((one("review.header.action.merge") as HTMLButtonElement).disabled).toBe(true);
    shift("M");
    expect(q("merge.dialog")).toHaveLength(0);
  });
});

describe("close and reopen", () => {
  const openMenu = async () => {
    fireEvent.pointerDown(one("review.header.action.more"), { button: 0, ctrlKey: false });
    fireEvent.click(one("review.header.action.more"));
    await waitFor(() => expect(q("review.header.more.menu")).toHaveLength(1));
  };

  it("Close pull request asks first, then posts the state change", async () => {
    const { calls } = renderReview();
    await loaded();
    await openMenu();
    expect(one("review.header.more.menu.state").textContent).toBe("Close pull request");
    expect(one("review.header.more.menu.github").getAttribute("href")).toBe(PR.url);
    click("review.header.more.menu.state");
    expect(writes(calls)).toHaveLength(0);
    click("review.header.more.menu.confirm.no");
    expect(writes(calls)).toHaveLength(0);
    click("review.header.more.menu.state");
    click("review.header.more.menu.confirm.yes");
    await waitFor(() => expect(writes(calls)).toContainEqual({ method: "POST", path: `${PR_PATH}/state`, body: { action: "close" } }));
  });

  it("a closed PR offers Reopen", async () => {
    const { calls } = renderReview({ detail: { summary: { ...PR, state: "closed" } } });
    await loaded();
    await openMenu();
    expect(one("review.header.more.menu.state").textContent).toBe("Reopen pull request");
    click("review.header.more.menu.state");
    click("review.header.more.menu.confirm.yes");
    await waitFor(() => expect(writes(calls)).toContainEqual({ method: "POST", path: `${PR_PATH}/state`, body: { action: "reopen" } }));
  });

  it("a merged PR offers neither", async () => {
    renderReview({ detail: { summary: { ...PR, state: "merged" } } });
    await loaded();
    await openMenu();
    expect(q("review.header.more.menu.state")).toHaveLength(0);
    expect(q("review.header.more.menu.github")).toHaveLength(1);
  });
});

describe("stale drafts (decision 92)", () => {
  const fresh = draft(1, "Fresh note");
  const old = draft(2, "Written before the push", { stale: true, headSha: "head000", path: "src/old.ts", line: 40 });
  const stale = [fresh, old];

  it("a banner lists the stale drafts, the tray marks them, and a fresh set shows no banner", async () => {
    renderReview({ drafts: [fresh] });
    await loaded();
    await waitFor(() => expect(one("review.drafts.title").textContent).toBe("Drafts 1"));
    expect(q("review.stale")).toHaveLength(0);
    cleanup();
    renderReview({ drafts: stale });
    await loaded();
    await waitFor(() => expect(q("review.stale")).toHaveLength(1));
    expect(one("review.stale.title").textContent).toBe("1 draft was written on an older commit");
    expect(q("review.stale.item").map((e) => e.textContent)).toEqual(["src/old.ts:40 Written before the push"]);
    expect(q("review.drafts.item.stale")).toHaveLength(1);
    expectAllHooked(one("review.stale"));
  });

  it("Move to new head posts the head shown and keeps the banner for what could not move", async () => {
    const { calls } = renderReview({ drafts: stale, moveAnswer: { moved: 0, kept: 1 } });
    await loaded();
    await waitFor(() => expect(q("review.stale.move")).toHaveLength(1));
    click("review.stale.move");
    await waitFor(() => expect(writes(calls)).toContainEqual({ method: "POST", path: `${PR_PATH}/drafts/move`, body: { expectedHeadSha: "head111" } }));
    await waitFor(() => expect(one("review.stale.result").textContent).toContain("1 draft could not move"));
    expect(q("review.stale")).toHaveLength(1);
  });

  it("Move clears the banner when everything moved", async () => {
    renderReview({ drafts: stale });
    await loaded();
    await waitFor(() => expect(q("review.stale.move")).toHaveLength(1));
    click("review.stale.move");
    await waitFor(() => expect(q("review.stale")).toHaveLength(0));
  });

  it("Discard asks first, then removes only the stale drafts", async () => {
    const { calls } = renderReview({ drafts: stale });
    await loaded();
    await waitFor(() => expect(q("review.stale.discard")).toHaveLength(1));
    click("review.stale.discard");
    expect(writes(calls)).toHaveLength(0);
    expect(one("review.stale.discard.ask").textContent).toBe("Discard 1 draft?");
    click("review.stale.discard.yes");
    await waitFor(() => expect(writes(calls)).toContainEqual({ method: "POST", path: `${PR_PATH}/drafts/discard-stale`, body: { expectedHeadSha: "head111" } }));
    await waitFor(() => expect(one("review.drafts.title").textContent).toBe("Drafts 1"));
    expect(q("review.stale")).toHaveLength(0);
  });

  it("the submit dialog shows stale drafts unticked and disabled, and never sends them", async () => {
    const { calls } = renderReview({ drafts: stale });
    await loaded();
    await waitFor(() => expect(one("review.drafts.title").textContent).toBe("Drafts 2"));
    shift("S");
    await waitFor(() => expect(q("confirm.drafts.item")).toHaveLength(2));
    const [first, second] = q("confirm.drafts.item");
    expect(first!.getAttribute("aria-checked")).toBe("true");
    expect(second!.getAttribute("aria-checked")).toBe("false");
    expect(second!.getAttribute("aria-disabled")).toBe("true");
    expect(one("confirm.drafts.item.stale").textContent).toBe("Written on an older commit; move it to the new head first");
    expect(one("confirm.drafts.label").textContent).toBe("Drafts to post (1)");
    // Clicking the stale row does not tick it.
    click("confirm.drafts.item", 1);
    expect(second!.getAttribute("aria-checked")).toBe("false");
    expect(one("confirm.footer.submit").textContent).toContain("with 1 comment");
    click("confirm.footer.submit");
    await waitFor(() => expect(writes(calls).find((c) => c.path === `${PR_PATH}/review`)?.body).toMatchObject({ draftIds: [1] }));
  });

  it("only stale drafts: the submit button needs a summary", async () => {
    renderReview({ drafts: [old] });
    await loaded();
    await waitFor(() => expect(one("review.drafts.title").textContent).toBe("Drafts 1"));
    shift("S");
    await waitFor(() => expect(q("confirm.drafts.item")).toHaveLength(1));
    expect((one("confirm.footer.submit") as HTMLButtonElement).disabled).toBe(true);
  });
});

describe("withdraw (decision 93)", () => {
  const review = (state: "approved" | "changesRequested" | "commented", over = {}) => ({
    id: "PRR_1",
    author: "reviewer",
    state,
    body: "",
    submittedAt: NOW,
    ...over,
  });
  const openMenu = async () => {
    fireEvent.pointerDown(one("review.header.action.more"), { button: 0, ctrlKey: false });
    fireEvent.click(one("review.header.action.more"));
    await waitFor(() => expect(q("review.header.more.menu")).toHaveLength(1));
  };

  it("shows Withdraw approval for the viewer's approval when the token can dismiss", async () => {
    renderReview({ detail: { canDismiss: true, reviews: [review("approved")] } });
    await loaded();
    await openMenu();
    expect(one("review.header.more.menu.withdraw").textContent).toBe("Withdraw approval");
  });

  it("shows Withdraw change request for a change request", async () => {
    renderReview({ detail: { canDismiss: true, reviews: [review("changesRequested")] } });
    await loaded();
    await openMenu();
    expect(one("review.header.more.menu.withdraw").textContent).toBe("Withdraw change request");
  });

  it.each([
    ["the token has no write access", { canDismiss: false, reviews: [review("approved")] }],
    ["the viewer only commented", { canDismiss: true, reviews: [review("commented")] }],
    ["the approval is someone else's", { canDismiss: true, reviews: [review("approved", { author: "alice" })] }],
    ["a newer review dismissed the approval", { canDismiss: true, reviews: [review("approved"), review("approved", { id: "PRR_2", state: "dismissed" })] }],
    ["there is no review", { canDismiss: true, reviews: [] }],
  ])("hides Withdraw when %s", async (_why, detailOver) => {
    renderReview({ detail: detailOver as Partial<PrDetail> });
    await loaded();
    await openMenu();
    expect(q("review.header.more.menu.withdraw")).toHaveLength(0);
    expect(q("review.header.more.menu.github")).toHaveLength(1);
  });

  it("a later comment review does not hide the withdraw of the approval before it", async () => {
    renderReview({ detail: { canDismiss: true, reviews: [review("approved"), review("commented", { id: "PRR_2" })] } });
    await loaded();
    await openMenu();
    expect(q("review.header.more.menu.withdraw")).toHaveLength(1);
  });

  it("the dialog needs a reason, shows the note, and dismisses the review", async () => {
    const { calls } = renderReview({ detail: { canDismiss: true, reviews: [review("approved")] } });
    await loaded();
    await openMenu();
    click("review.header.more.menu.withdraw");
    expect(writes(calls)).toHaveLength(0);
    expect(one("review.header.more.menu.withdraw.note").textContent).toContain("Posted with prr · AI-assisted review");
    expectAllHooked(one("review.header.more.menu.withdraw.dialog"));
    const yes = one("review.header.more.menu.withdraw.yes") as HTMLButtonElement;
    expect(yes.disabled).toBe(true);
    fireEvent.change(one("review.header.more.menu.withdraw.input"), { target: { value: "Found a regression" } });
    expect(yes.disabled).toBe(false);
    click("review.header.more.menu.withdraw.yes");
    await waitFor(() =>
      expect(writes(calls)).toContainEqual({ method: "POST", path: `${PR_PATH}/reviews/PRR_1/dismiss`, body: { message: "Found a regression" } }),
    );
  });

  it("Keep it closes the dialog without a write", async () => {
    const { calls } = renderReview({ detail: { canDismiss: true, reviews: [review("approved")] } });
    await loaded();
    await openMenu();
    click("review.header.more.menu.withdraw");
    click("review.header.more.menu.withdraw.no");
    expect(q("review.header.more.menu.withdraw.dialog")).toHaveLength(0);
    expect(writes(calls)).toHaveLength(0);
  });

  it("shows the answer when GitHub refuses", async () => {
    renderReview({
      detail: { canDismiss: true, reviews: [review("approved")] },
      dismissRefused: { status: 403, body: { error: "Withdrawing a review needs write access to the repository", code: "tokenPermission" } },
    });
    await loaded();
    await openMenu();
    click("review.header.more.menu.withdraw");
    fireEvent.change(one("review.header.more.menu.withdraw.input"), { target: { value: "why" } });
    click("review.header.more.menu.withdraw.yes");
    await waitFor(() => expect(one("review.header.more.menu.withdraw.error").textContent).toContain("needs write access"));
  });
});

describe("Bitbucket writes (M4 step 13)", () => {
  const bbCaps = {
    viewedFiles: false, pendingReview: false, suggestions: false, labels: false, reactions: false, tasks: true,
    reopen: false, fileComments: false, crossRepoSearch: false, autoMerge: false, updateBranch: false,
    prCommentReplies: true, mergeQueue: false, atomicReview: false,
  };
  const bb = (over: Partial<PrDetail> = {}): Partial<PrDetail> => ({
    summary: { ...PR, ref: { ...PR.ref, forge: "bitbucket" } },
    caps: bbCaps,
    ...over,
  });
  const two = [draft(1, "First"), draft(2, "Second")];
  const rowStates = () => q("confirm-progress.list.item").map((r) => r.querySelector('[data-prr="confirm-progress.list.item.state"]')?.textContent);
  const reviewBodies = (calls: Call[]) => writes(calls).filter((c) => c.path === `${PR_PATH}/review`).map((c) => c.body);
  const result = (over: Partial<SubmitResult>): SubmitResult => ({ ok: true, items: [], posted: 0, total: 0, headChanged: false, ...over });
  const openSubmit = async () => {
    await loaded();
    await waitFor(() => expect(one("review.drafts.title").textContent).toBe("Drafts 2"));
    shift("S");
    await waitFor(() => expect(q("confirm.verdict.option")).toHaveLength(3));
  };

  describe("submit dialog", () => {
    it("lists the post order and names Bitbucket; Approve counts drafts, summary and note", async () => {
      renderReview({ detail: bb(), drafts: two, reviewDraft: { summary: "Looks right." } });
      await openSubmit();
      press("a");
      expect(one("confirm.header.forge-name").textContent).toBe("Bitbucket Cloud");
      expect(one("confirm.post-order.label").textContent).toBe("What will be posted on Bitbucket");
      expect(q("confirm.post-order.list.step.text").map((e) => e.textContent)).toEqual([
        "2 line comments, each ending with the note",
        "Summary as a PR comment, ending with the note",
        "Approval",
        "Approval note as a short comment:",
      ]);
      expect(one("confirm.post-order.list.step.note").textContent).toBe("Posted with prr · AI-assisted review");
      expect(one("confirm.post-order.hint").textContent).toContain("Posts are sent one by one");
      expect(one("confirm.footer.submit").textContent).toContain("Approve and post 4 comments");
      expect(q("confirm.post-order.hint")[0]!.textContent).not.toContain("GitHub");
    });

    it("Request changes without a summary still gets the note; Comment only has no verdict step", async () => {
      renderReview({ detail: bb(), drafts: two });
      await openSubmit();
      press("r");
      expect(q("confirm.post-order.list.step.text").map((e) => e.textContent)).toEqual([
        "2 line comments, each ending with the note",
        "Change request",
        "Change request note as a short comment:",
      ]);
      expect(one("confirm.footer.submit").textContent).toContain("Request changes and post 3 comments");
      press("m");
      expect(q("confirm.post-order.list.step.note")).toHaveLength(0);
      expect(one("confirm.footer.submit").textContent).toContain("Post review with 2 comments");
    });

    it("a partial failure shows what was posted, and Retry sends the same request", async () => {
      let attempt = 0;
      const { calls } = renderReview({
        detail: bb(),
        drafts: two,
        reviewDraft: { summary: "Looks right." },
        submit: (b) =>
          ++attempt === 1
            ? result({
                ok: false,
                error: "Bitbucket said no",
                failedAt: "verdict",
                posted: 3,
                total: 5,
                items: [{ draftId: 1, ok: true }, { draftId: 2, ok: true }],
              })
            : result({ ok: true, posted: 5, total: 5, items: (b as { draftIds: number[] }).draftIds.map((draftId) => ({ draftId, ok: true })) }),
      });
      await openSubmit();
      press("a");
      click("confirm.footer.submit");
      await waitFor(() => expect(one("confirm-progress.header.state").textContent).toBe("Failed"));
      expect(rowStates()).toEqual(["Posted", "Posted", "Posted", "Failed", "Not posted"]);
      expect(q("confirm-progress.list.item.title").map((e) => e.textContent).slice(2)).toEqual(["Summary as a PR comment", "Approval", "Approval note"]);
      expect(one("confirm-progress.summary.count").textContent).toBe("3 of 5 posted");
      expect(one("confirm-progress.error.message").textContent).toBe("Bitbucket said no");
      expect(one("confirm-progress.footer.note").textContent).toContain("What is already on Bitbucket stays there");
      click("confirm-progress.footer.retry");
      await waitFor(() => expect(one("confirm-progress.header.state").textContent).toBe("Posted"));
      expect(rowStates()).toEqual(["Posted", "Posted", "Posted", "Posted", "Posted"]);
      const bodies = reviewBodies(calls);
      expect(bodies).toHaveLength(2);
      expect(bodies[1]).toEqual(bodies[0]);
      expect(bodies[0]).toMatchObject({ verdict: "approve", draftIds: [1, 2], expectedHeadSha: "head111" });
    });

    it("a draft that failed is marked and the later steps are not posted", async () => {
      renderReview({
        detail: bb(),
        drafts: two,
        submit: result({
          ok: false,
          error: "Line is not in the diff",
          failedAt: "comment",
          posted: 1,
          total: 4,
          items: [{ draftId: 1, ok: true }, { draftId: 2, ok: false, error: "Line is not in the diff" }],
        }),
      });
      await openSubmit();
      press("a");
      click("confirm.footer.submit");
      await waitFor(() => expect(one("confirm-progress.header.state").textContent).toBe("Failed"));
      expect(rowStates()).toEqual(["Posted", "Failed", "Not posted", "Not posted"]);
    });

    it("a moved head before step 1 (409) shows the head-moved error with Reload and posts nothing", async () => {
      const { calls } = renderReview({
        detail: bb(),
        drafts: two,
        submitRefused: { status: 409, body: { error: "New commits were pushed since you loaded this PR.", code: "headChanged" } },
      });
      await openSubmit();
      press("a");
      click("confirm.footer.submit");
      await waitFor(() => expect(one("confirm-progress.error.message").textContent).toContain("New commits were pushed"));
      expect(q("confirm-progress.error.reload")).toHaveLength(1);
      expect(rowStates()).toEqual(["Not posted", "Not posted", "Not posted", "Not posted"]);
      click("confirm-progress.error.reload");
      await waitFor(() => expect(q("confirm.verdict.option")).toHaveLength(3));
      expect(reviewBodies(calls)).toHaveLength(1);
    });

    it("a 200 with headChanged offers Reload", async () => {
      renderReview({ detail: bb(), drafts: two, submit: result({ ok: false, headChanged: true, posted: 0, total: 4 }) });
      await openSubmit();
      press("a");
      click("confirm.footer.submit");
      await waitFor(() => expect(q("confirm-progress.error.reload")).toHaveLength(1));
    });

    it("GitHub keeps its one-review wording", async () => {
      renderReview({ drafts: two });
      await openSubmit();
      expect(one("confirm.header.forge-name").textContent).toBe("GitHub");
      expect(one("confirm.post-order.label").textContent).toBe("What will be posted on GitHub");
    });
  });

  describe("merge dialog", () => {
    const bbOptions = (over: Partial<MergeOptionsReply> = {}) =>
      readyOptions({
        allowed: ["fastForward", "squashFastForward", "rebaseMerge"],
        defaultMethod: "squashFastForward",
        headlines: { merge: "Merged in feat/retry (pull request #7)", squash: "Add retry (#7)", rebase: "Add retry (#7)" },
        bodies: { merge: "", squash: "", rebase: "" },
        ...over,
      });
    const open = async () => {
      await loaded();
      shift("M");
      await waitFor(() => expect(q("merge.footer.merge").length + q("merge-blocked.footer.merge").length).toBe(1));
    };

    it("offers only the allowed strategies, the default preselected, and says Bitbucket", async () => {
      renderReview({ detail: bb(), merge: bbOptions() });
      await open();
      expect(q("merge.strategy.option.name").map((e) => e.textContent)).toEqual(["Fast-forward", "Squash, fast-forward", "Rebase, merge commit"]);
      expect(q("merge.strategy.option").map((e) => e.getAttribute("aria-checked"))).toEqual(["false", "true", "false"]);
      expect(one("merge.options.option.text").textContent).toContain("Close the source branch");
      expect(q("merge.options.option.toggle")).toHaveLength(1);
      expect(one("merge.header.forge").getAttribute("data-forge")).toBe("bb");
    });

    it("sends the chosen method's text, and no message for a fast-forward", async () => {
      const { calls } = renderReview({ detail: bb(), merge: bbOptions() });
      await open();
      // Squash, fast-forward: the squash text.
      expect((one("merge.message.title") as HTMLInputElement).value).toBe("Add retry (#7)");
      // Rebase, merge commit: the merge commit text.
      fireEvent.click(q("merge.strategy.option")[2]!);
      expect((one("merge.message.title") as HTMLInputElement).value).toBe("Merged in feat/retry (pull request #7)");
      click("merge.footer.merge");
      await waitFor(() => expect(writes(calls).find((c) => c.path === `${PR_PATH}/merge`)?.body).toMatchObject({ method: "rebaseMerge", commitHeadline: "Merged in feat/retry (pull request #7)" }));
    });

    it("a plain fast-forward has no message fields and sends none", async () => {
      const { calls } = renderReview({ detail: bb(), merge: bbOptions() });
      await open();
      fireEvent.click(q("merge.strategy.option")[0]!);
      expect(q("merge.message.title")).toHaveLength(0);
      click("merge.footer.merge");
      await waitFor(() =>
        expect(writes(calls).find((c) => c.path === `${PR_PATH}/merge`)?.body).toMatchObject({ method: "fastForward", commitHeadline: "", commitBody: "" }),
      );
    });

    it("lists blockers and warnings and disables Merge", async () => {
      const { calls } = renderReview({
        detail: bb(),
        merge: bbOptions({ blockers: [{ kind: "conflicts", label: "Merge conflicts" }], warnings: ["1 open task"] }),
      });
      await open();
      expect(q("merge-blocked.gates.item")).toHaveLength(2);
      expect((one("merge-blocked.footer.merge") as HTMLButtonElement).disabled).toBe(true);
      press("Enter", { ctrlKey: true });
      expect(writes(calls)).toHaveLength(0);
    });

    it("has no merge queue switch", async () => {
      renderReview({ detail: bb(), merge: bbOptions() });
      await open();
      expect(one("merge.dialog").textContent).not.toContain("queue");
    });

    it("a 409 headChanged shows the head-moved error with Reload", async () => {
      const { calls } = renderReview({
        detail: bb(),
        merge: bbOptions(),
        mergeAnswer: { status: 409, body: { error: "head moved", code: "headChanged" } },
      });
      await open();
      click("merge.footer.merge");
      await waitFor(() => expect(one("merge.error.message").textContent).toBe("New commits were pushed since you loaded this PR. Reload to see them."));
      const before = calls.filter((c) => c.method === "GET" && c.path === PR_PATH).length;
      click("merge.error.reload");
      await waitFor(() => expect(calls.filter((c) => c.method === "GET" && c.path === PR_PATH).length).toBeGreaterThan(before));
    });
  });

  describe("more menu", () => {
    const openMenu = async () => {
      fireEvent.pointerDown(one("review.header.action.more"), { button: 0, ctrlKey: false });
      fireEvent.click(one("review.header.action.more"));
      await waitFor(() => expect(q("review.header.more.menu")).toHaveLength(1));
    };
    const me = (state: "approved" | "changesRequested" | "requested") => [{ login: "reviewer", isBot: false, state, isMe: true }];

    it("Decline asks first and posts the state change; a declined PR offers no reopen", async () => {
      const { calls } = renderReview({ detail: bb() });
      await loaded();
      await openMenu();
      expect(one("review.header.more.menu.state").textContent).toBe("Decline pull request");
      click("review.header.more.menu.state");
      expect(one("review.header.more.menu.confirm.text").textContent).toContain("cannot reopen");
      expect(writes(calls)).toHaveLength(0);
      click("review.header.more.menu.confirm.yes");
      await waitFor(() => expect(writes(calls)).toContainEqual({ method: "POST", path: `${PR_PATH}/state`, body: { action: "close" } }));
    });

    it("no reopen on a declined PR", async () => {
      renderReview({ detail: bb({ summary: { ...PR, state: "closed", ref: { ...PR.ref, forge: "bitbucket" } } }) });
      await loaded();
      await openMenu();
      expect(q("review.header.more.menu.state")).toHaveLength(0);
    });

    it.each([
      ["approved", "approve", "Withdraw approval"],
      ["changesRequested", "requestChanges", "Withdraw change request"],
    ] as const)("my %s state offers a withdraw that posts /withdraw", async (state, verdict, label) => {
      const { calls } = renderReview({ detail: bb({ reviewers: me(state) }) });
      await loaded();
      await openMenu();
      expect(one("review.header.more.menu.withdraw").textContent).toBe(label);
      click("review.header.more.menu.withdraw");
      expectAllHooked(one("review.header.more.menu.withdraw-verdict"));
      expect(one("review.header.more.menu.withdraw-verdict.text").textContent).toContain("on Bitbucket");
      expect(writes(calls)).toHaveLength(0);
      click("review.header.more.menu.withdraw-verdict.yes");
      await waitFor(() => expect(writes(calls)).toContainEqual({ method: "POST", path: `${PR_PATH}/withdraw`, body: { verdict } }));
    });

    it("hides withdraw without an approval or change request of mine", async () => {
      renderReview({ detail: bb({ reviewers: me("requested") }) });
      await loaded();
      await openMenu();
      expect(q("review.header.more.menu.withdraw")).toHaveLength(0);
    });

    it("Open on Bitbucket names the forge", async () => {
      renderReview({ detail: bb() });
      await loaded();
      await openMenu();
      expect(one("review.header.more.menu.github").textContent).toContain("Open on Bitbucket");
    });
  });
});
