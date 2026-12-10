import { cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { uiStore } from "../../keys/ui";
import { enginesOk, renderAi } from "../../test/aiHarness";
import { expectAllHooked } from "../../test/hooks";
import { makePr } from "../inbox/testkit";
import { aiExtra, job, type AiFixture } from "./testkit";

afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
});

const key = (n: number) => `github:github.com:acme:web:${n}`;

const running = job(1, { prKey: key(1), state: "running", finishedAt: undefined });
const queued = job(2, { prKey: key(2), state: "queued", startedAt: undefined, finishedAt: undefined, usage: {}, priority: 3 });
const failed = job(3, {
  prKey: key(3),
  state: "failed",
  engine: "codex",
  model: undefined,
  errorKind: "process",
  error: "stream disconnected before completion",
  usage: { inputTokens: 1200 },
});
const done = job(4, { prKey: key(4) });
const FIXTURE: AiFixture = {
  prs: [makePr(1), makePr(2), makePr(3), makePr(4, { headSha: "sha4" })],
  jobs: [running, queued, failed, { ...done, headSha: "sha4" }],
  engines: enginesOk,
  details: {
    3: {
      maskedSecrets: 2,
      droppedFindings: 1,
      log: ["Job started", "Connection reset by the engine"],
      run: { ...failed, contextFiles: [{ path: "package.json", bytes: 120, side: "diff", masked: 0 }] },
    },
  },
};

async function openJobs(fixture: AiFixture = FIXTURE) {
  const r = renderAi({ path: "/jobs", engines: enginesOk, extra: aiExtra(fixture) });
  await waitFor(() => expect(document.querySelectorAll('[data-prr="ai-jobs.table.row"]').length).toBe(fixture.jobs?.length ?? 0));
  return r;
}

const rows = () => Array.from(document.querySelectorAll<HTMLElement>('[data-prr="ai-jobs.table.row"]'));
const press = (key: string, shift = false) =>
  fireEvent.keyDown(document.body, { key, code: key.length === 1 ? `Key${key.toUpperCase()}` : key, shiftKey: shift });
const posts = (calls: Array<{ method: string; path: string }>, path: string) => calls.filter((c) => c.method === "POST" && c.path === path);

describe("AI jobs panel", () => {
  it("shows the table with PR, kind, engine and model, mode, state, time, tokens and cost", async () => {
    await openJobs();
    const [a, b, c] = rows();
    expect(a).toHaveTextContent("acme/web #1");
    expect(a).toHaveTextContent("PR number 1");
    expect(a).toHaveTextContent("Review");
    expect(a).toHaveTextContent("Claude Code · sonnet");
    expect(a).toHaveTextContent("API only");
    expect(a).toHaveTextContent("Running");
    expect(a).toHaveTextContent("38.2k");
    expect(a).toHaveTextContent("$0.41");
    expect(b).toHaveTextContent("Queued #1");
    expect(b).toHaveTextContent("–");
    expect(c).toHaveTextContent("Codex · default");
    expect(c).toHaveTextContent("Failed");
    expect(c).toHaveTextContent("1.2k");
    expect(within(c!).getByRole("button", { name: "Retry" })).toBeInTheDocument();
    expect(within(rows()[3]!).queryByRole("button", { name: "Retry" })).toBeNull();
    expectAllHooked(document.querySelector('[data-prr="ai-jobs.panel"]')!);
  });

  it("header shows running of the limit, queue length, runs today and engine health", async () => {
    await openJobs();
    const tiles = Array.from(document.querySelectorAll('[data-prr="ai-jobs.summary.item"]')).map((t) => t.textContent);
    expect(tiles[0]).toContain("1 of 2 running");
    expect(tiles[1]).toContain("1 waiting");
    expect(tiles[1]).toContain("Next: acme/web #2");
    await waitFor(() => expect(tiles.length).toBe(4));
    await waitFor(() => expect(document.querySelectorAll('[data-prr="ai-jobs.summary.item"]')[2]).toHaveTextContent("3 runs today"));
    const health = Array.from(document.querySelectorAll('[data-prr="ai-jobs.summary.engine"]'));
    await waitFor(() => expect(health[0]).toHaveTextContent("v2.1.4"));
    expect(health[1]).toHaveTextContent("not logged in");
  });

  it("opens the drawer: error, context files, masked and dropped counts, log", async () => {
    const user = userEvent.setup();
    await openJobs();
    await user.click(rows()[2]!);
    const drawer = await screen.findByRole("complementary", { name: "Job details" });
    expect(within(drawer).getByText("The engine stopped unexpectedly")).toBeInTheDocument();
    expect(within(drawer).getByText("stream disconnected before completion")).toBeInTheDocument();
    expect(await within(drawer).findByText("package.json")).toBeInTheDocument();
    expect(within(drawer).getByText("Context sent (1 file)")).toBeInTheDocument();
    expect(within(drawer).getByText("2 masked secrets")).toBeInTheDocument();
    expect(within(drawer).getByText("1 dropped finding")).toBeInTheDocument();
    expect(await within(drawer).findByText("Connection reset by the engine")).toBeInTheDocument();
    expectAllHooked(drawer);
  });

  it("shows the dropped-findings chip only with a number above zero, and the jobs hints in the hint bar (C6)", async () => {
    const user = userEvent.setup();
    await openJobs();
    const hints = document.querySelector('[data-prr="app.hintbar"]')!;
    expect(hints).toHaveTextContent("cancel job");
    expect(hints).toHaveTextContent("pause / resume queue");
    expect(hints).not.toHaveTextContent("refresh now");
    await user.click(rows()[1]!);
    const drawer = await screen.findByRole("complementary", { name: "Job details" });
    await within(drawer).findByText("0 masked secrets");
    // Unknown (null) and zero both leave the chip out: no "– dropped findings".
    expect(drawer.querySelector('[data-prr="ai-jobs.drawer.counts.dropped"]')).toBeNull();
    expect(drawer).not.toHaveTextContent("dropped");
  });

  it("an empty log after a run says logs are not kept", async () => {
    const user = userEvent.setup();
    await openJobs();
    await user.click(rows()[3]!);
    const drawer = await screen.findByRole("complementary", { name: "Job details" });
    expect(await within(drawer).findByText("Logs are not kept after a run.")).toBeInTheDocument();
  });

  it("streams log lines of the open running job", async () => {
    const user = userEvent.setup();
    const { emit } = await openJobs();
    await user.click(rows()[0]!);
    const drawer = await screen.findByRole("complementary", { name: "Job details" });
    await within(drawer).findByText("Waiting for output…");
    emit({ type: "aiJobLog", id: 1, line: "Reading the diff" });
    emit({ type: "aiJobLog", id: 99, line: "other job" });
    expect(await within(drawer).findByText("Reading the diff")).toBeInTheDocument();
    expect(within(drawer).queryByText("other job")).toBeNull();
  });

  it("cancels a running job and retries a failed one from the drawer", async () => {
    const user = userEvent.setup();
    const { calls } = await openJobs();
    await user.click(rows()[0]!);
    const drawer = await screen.findByRole("complementary", { name: "Job details" });
    await user.click(within(drawer).getByRole("button", { name: /Cancel job/ }));
    await waitFor(() => expect(posts(calls, "/api/ai/jobs/1/cancel")).toHaveLength(1));
    await user.click(rows()[2]!);
    await user.click(await screen.findByRole("button", { name: "Retry job" }));
    await waitFor(() => expect(posts(calls, "/api/ai/jobs/3/retry")).toHaveLength(1));
  });

  it("retries from the table row button", async () => {
    const user = userEvent.setup();
    const { calls } = await openJobs();
    await user.click(within(rows()[2]!).getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(posts(calls, "/api/ai/jobs/3/retry")).toHaveLength(1));
    expect(screen.queryByRole("complementary", { name: "Job details" })).toBeNull();
  });

  it("Run again on a done review opens the confirm with Run again ticked", async () => {
    const user = userEvent.setup();
    const { calls } = await openJobs();
    await user.click(rows()[3]!);
    await user.click(await screen.findByRole("button", { name: "Run again" }));
    const d = await screen.findByRole("dialog", { name: "Start AI review" });
    const tick = await within(d).findByRole("checkbox", { name: "Run again acme/web #4" });
    expect(tick).toBeChecked();
    await user.click(within(d).getByRole("button", { name: /Start AI review/ }));
    await waitFor(() => expect(posts(calls, "/api/ai/reviews")).toHaveLength(1));
    expect(posts(calls, "/api/ai/reviews")[0]).toBeDefined();
    const body = (calls.find((c) => c.path === "/api/ai/reviews") as { body: { rerun: string[]; origin: string } }).body;
    expect(body.rerun).toEqual([key(4)]);
  });

  it("pauses and resumes the queue with the button and Shift+P", async () => {
    const user = userEvent.setup();
    const { calls } = await openJobs();
    await user.click(screen.getByRole("button", { name: /Pause queue/ }));
    await waitFor(() => expect(posts(calls, "/api/ai/queue/pause")).toHaveLength(1));
    const resume = await screen.findByRole("button", { name: /Resume queue/ });
    expect(resume).toBeInTheDocument();
    press("P", true);
    await waitFor(() => expect(posts(calls, "/api/ai/queue/resume")).toHaveLength(1));
    await screen.findByRole("button", { name: /Pause queue/ });
  });

  it("keys: j and k move, Enter opens, Shift+Backspace cancels, Esc closes the drawer", async () => {
    const { calls } = await openJobs();
    expect(rows()[0]).toHaveAttribute("data-current");
    press("j");
    await waitFor(() => expect(rows()[1]).toHaveAttribute("data-current"));
    press("k");
    await waitFor(() => expect(rows()[0]).toHaveAttribute("data-current"));
    press("Enter");
    const drawer = await screen.findByRole("complementary", { name: "Job details" });
    expect(within(drawer).getByText("Review · acme/web #1")).toBeInTheDocument();
    press("Backspace", true);
    await waitFor(() => expect(posts(calls, "/api/ai/jobs/1/cancel")).toHaveLength(1));
    press("Escape");
    await waitFor(() => expect(screen.queryByRole("complementary", { name: "Job details" })).toBeNull());
  });

  it("shows an empty state without jobs", async () => {
    renderAi({ path: "/jobs", extra: aiExtra({ jobs: [] }) });
    expect(await screen.findByText(/No AI jobs yet/)).toBeInTheDocument();
  });
});
