import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { uiStore } from "../../keys/ui";
import { expectAllHooked } from "../../test/hooks";
import { KIND_LABEL } from "../ai/jobFormat";
import { ciBar, memberNotes, statusText, steps } from "./clusterModel";
import { detail, job, member, memberKey, renderClusters, summary } from "./clusterTestkit";

beforeEach(() => {
  document.documentElement.setAttribute("data-prr-theme", "raycast");
});
afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
});

const q = (prr: string) => Array.from(document.querySelectorAll<HTMLElement>(`[data-prr="${prr}"]`));
const one = (prr: string) => {
  const [el] = q(prr);
  if (!el) throw new Error(`no element ${prr}`);
  return el;
};
const press = (key: string, extra: KeyboardEventInit = {}) => fireEvent.keyDown(document.body, { key, ...extra });
const ready = () => screen.findByText("Safety checks");

describe("cluster list", () => {
  it("shows status, kind, size and the CI bar of every cluster", async () => {
    const clusters = [
      summary({ id: 5, status: "not_started" }),
      summary({ id: 6, title: "Rename getUser", kind: "author_batch", status: "sampled", eligibleCount: 3, memberCount: 12, forges: ["github", "bitbucket"] }),
      summary({ id: 7, title: "chore: pin actions", kind: "same_title", status: "done", ciMix: { success: 4 } }),
    ];
    renderClusters({ clusters, detail: detail() });
    await ready();
    expect(q("bulk.clusters.item.status").map((e) => e.textContent)).toEqual(["Not started", "Sampled · 3 eligible", "Done"]);
    expect(q("bulk.clusters.item.kind").map((e) => e.textContent)).toEqual(["bot bump", "author batch", "same title"]);
    expect(q("bulk.clusters.header.total")[0]?.textContent).toBe("18 PRs");
    // ok + bad segments in the first, only ok in the last.
    const bars = q("bulk.clusters.item.bar");
    expect(Array.from(bars[0]!.children).map((c) => c.getAttribute("data-tone"))).toEqual(["ok", "bad"]);
    expect(Array.from(bars[2]!.children).map((c) => c.getAttribute("data-tone"))).toEqual(["ok"]);
    expect(q("bulk.clusters.item")[0]).toHaveAttribute("data-current");
  });

  it("status text and bar segments", () => {
    expect(statusText({ status: "representative_reviewed", eligibleCount: 0 })).toBe("Representative reviewed");
    expect(ciBar({})).toEqual([{ tone: "none", pct: 100 }]);
    expect(ciBar({ success: 3, pending: 1 }).map((s) => [s.tone, s.pct])).toEqual([["ok", 75], ["warn", 25]]);
  });

  it("opens the first cluster on /bulk and links the others to /bulk/:id", async () => {
    const { router } = renderClusters({ clusters: [summary({ id: 5 }), summary({ id: 6, title: "Other" })] }, "/bulk");
    await ready();
    expect(q("bulk.clusters.item")[0]).toHaveAttribute("data-current");
    fireEvent.click(q("bulk.clusters.item")[1]!);
    await waitFor(() => expect(router.state.location.pathname).toBe("/bulk/6"));
  });
});

describe("step bar", () => {
  it("the first step not done is the current one", () => {
    const d = detail({ sampleDone: false });
    expect(steps(d).map((s) => s.state)).toEqual(["done", "done", "current", "todo"]);
    expect(steps(detail({ sampleDone: true, sampleSize: 1 })).map((s) => s.state)).toEqual(["done", "done", "done", "current"]);
    expect(steps(detail({ representativeProgress: { viewed: 1, total: 2 } }))[0]?.state).toBe("current");
    expect(steps(d)[2]?.label).toBe("Sample 1 of 1");
    expect(steps(d)[3]?.label).toBe("Act on 0 eligible");
  });
});

describe("sample panel", () => {
  it("steps the size with the buttons and keeps it inside 0..pool", async () => {
    const { calls } = renderClusters({ detail: detail({ sampleSize: 1, samplePool: 2 }) });
    await ready();
    expect(one("bulk.detail.sampling.stepper.value").textContent).toBe("1");
    fireEvent.click(one("bulk.detail.sampling.stepper.plus"));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && JSON.stringify(c.body) === '{"sampleSize":2}')).toBe(true));
  });

  it("disables the buttons at the ends", async () => {
    renderClusters({ detail: detail({ sampleSize: 2, samplePool: 2 }) });
    await ready();
    expect(one("bulk.detail.sampling.stepper.plus")).toBeDisabled();
    expect(one("bulk.detail.sampling.stepper.minus")).not.toBeDisabled();
  });

  it("offers the suggestion (10 %, min 2) only while it differs, and applies it", async () => {
    const { calls } = renderClusters({ detail: detail({ sampleSize: 1, suggestedSample: 2 }) });
    await ready();
    expect(one("bulk.detail.sampling.suggested").textContent).toContain("Suggested: 2 (10%, min 2)");
    fireEvent.click(one("bulk.detail.sampling.suggested.action"));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && JSON.stringify(c.body) === '{"sampleSize":2}')).toBe(true));
  });

  it("hides Use suggested when the size already is the suggestion", async () => {
    renderClusters({ detail: detail({ sampleSize: 2, suggestedSample: 2 }) });
    await ready();
    expect(q("bulk.detail.sampling.suggested.action")).toHaveLength(0);
  });

  it("Re-pick posts to the repick route", async () => {
    const { calls } = renderClusters({ detail: detail({ members: [member(1, { isRepresentative: true }), member(2, { sampled: true, sample: "toOpen" })] }) });
    await ready();
    fireEvent.click(one("bulk.detail.sampling.picked.repick"));
    await waitFor(() => expect(calls.some((c) => c.method === "POST" && c.path === "/api/clusters/5/repick")).toBe(true));
  });

  it("[ and ] change the size", async () => {
    const { calls } = renderClusters({ detail: detail({ sampleSize: 1, samplePool: 3 }) });
    await ready();
    press("]");
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && JSON.stringify(c.body) === '{"sampleSize":2}')).toBe(true));
    press("[");
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && JSON.stringify(c.body) === '{"sampleSize":1}')).toBe(true));
  });
});

describe("members table", () => {
  const members = [
    member(1, { isRepresentative: true }),
    member(2, { sampled: true, sample: "viewed" }),
    member(3, { sampled: true, sample: "toOpen" }),
    member(4, { sample: "notPicked" }),
    member(5, { equivalence: "deviates", reason: 'extra line in package.json: "postinstall"' }),
    member(6, { equivalence: undefined }),
    member(7, { ci: "failure" }),
  ];

  it("shows the equivalence, the sample state and the deviation line", async () => {
    renderClusters({ detail: detail({ members }) });
    await ready();
    const rows = q("bulk.detail.members.table.row");
    expect(rows).toHaveLength(7);
    const text = (i: number, prr: string) => within(rows[i]!).getByText((_, el) => el?.getAttribute("data-prr") === prr).textContent;
    expect(text(0, "bulk.detail.members.table.equivalence")).toBe("Same");
    expect(rows[0]!.textContent).toContain("representative");
    expect(rows[1]!.textContent).toContain("viewed");
    expect(rows[2]!.textContent).toContain("to open");
    expect(rows[3]!.textContent).toContain("not picked");
    expect(text(4, "bulk.detail.members.table.equivalence")).toBe("Deviates");
    expect(rows[4]!.textContent).toContain("Review separately");
    expect(text(5, "bulk.detail.members.table.equivalence")).toBe("not checked");
    expect(rows[6]).toHaveAttribute("data-held");
    expect(rows[4]).toHaveAttribute("data-held");
    expect(rows[1]).not.toHaveAttribute("data-held");
    expect(one("bulk.detail.members.note").textContent).toContain('extra line in package.json: "postinstall"');
    // the green tick only on the viewed one
    expect(q("bulk.detail.members.table.tick")).toHaveLength(1);
  });

  it("the representative is Same (rep) when the server sends null, and null elsewhere is not checked", async () => {
    // The server has no result for the representative (it is never compared with itself).
    const nul = null as unknown as undefined;
    renderClusters({ detail: detail({ members: [member(1, { isRepresentative: true, equivalence: nul }), member(2, { equivalence: nul })] }) });
    await ready();
    const rows = q("bulk.detail.members.table.row");
    const text = (i: number) => within(rows[i]!).getByText((_, el) => el?.getAttribute("data-prr") === "bulk.detail.members.table.equivalence").textContent;
    expect(text(0)).toBe("Same");
    expect(rows[0]!.textContent).toContain("(rep)");
    expect(text(1)).toBe("not checked");
  });

  it("notes: draft, mine, Done, Snoozed and also in N clusters", async () => {
    const badge = (id: number) => ({ id, title: "Other", kind: "same_title" as const });
    const ms = [
      member(1, { isRepresentative: true, draft: true }),
      member(2, { mine: true }),
      member(3, { done: true }),
      member(4, { snoozed: true }),
      member(5, { otherClusters: [badge(8), badge(9)] }),
      member(6, { draft: true, otherClusters: [badge(8)] }),
      member(7),
    ];
    expect(ms.map((m) => memberNotes(m).join(" · "))).toEqual([
      "draft", "mine", "Done", "Snoozed", "also in 2 clusters", "draft · also in 1 cluster", "",
    ]);
    renderClusters({ detail: detail({ members: ms }) });
    await ready();
    expect(q("bulk.detail.members.table.note").map((e) => e.textContent)).toEqual([
      "draft", "mine", "Done", "Snoozed", "also in 2 clusters", "draft · also in 1 cluster",
    ]);
  });
});

describe("pattern box", () => {
  it("no summary: the signature, an empty text and a Summarize button; no AI colour", async () => {
    renderClusters({ detail: detail() });
    await ready();
    expect(one("bulk.detail.summary.action").textContent).toBe("Summarize with AI");
    expect(one("bulk.detail.summary.body.empty").textContent).toContain("only starts when you press the button");
    expect(q("bulk.detail.summary.header.badge")).toHaveLength(0);
    expect(one("bulk.detail.summary")).not.toHaveAttribute("data-author");
    expect(q("bulk.detail.summary.signature.item").map((e) => e.textContent)).toEqual([
      "bot bump: lodash@4.17.21",
      "3 PRs in 1 repo",
      "files: *lock, package.json",
      "title: bump lodash from * to *",
      "diff shape: ±3 lines",
    ]);
    expect(q("bulk.detail.summary.signature.item").map((e) => e.getAttribute("data-kind"))).toEqual(["key", "size", "files", "title", "diff"]);
    // never started by opening the screen
    expect(q("ai-confirm.dialog")).toHaveLength(0);
  });

  it("the button opens the AI confirm; Start posts the summary route", async () => {
    const { calls } = renderClusters({ detail: detail(), extra: (m, p) => (m === "POST" && p === "/api/clusters/5/summary" ? { runId: 9 } : undefined) });
    await ready();
    expect(calls.some((c) => c.path.endsWith("/summary"))).toBe(false);
    fireEvent.click(one("bulk.detail.summary.action"));
    expect(await screen.findByText("Summarize this cluster with AI?")).toBeInTheDocument();
    expect(calls.some((c) => c.path.endsWith("/summary"))).toBe(false);
    fireEvent.click(one("ai-confirm.footer.start"));
    await waitFor(() => expect(calls.some((c) => c.method === "POST" && c.path === "/api/clusters/5/summary")).toBe(true));
  });

  it("running: the button is disabled and says so", async () => {
    renderClusters({ detail: detail({ summaryRunId: 9 }), job: job({ state: "running", summary: undefined, finishedAt: undefined }) });
    await waitFor(() => expect(one("bulk.detail.summary.action").textContent).toBe("Summarizing…"));
    expect(one("bulk.detail.summary.action")).toBeDisabled();
  });

  it("done: AI text, engine and age; the differences list; Run again; never copied to a comment", async () => {
    renderClusters({ detail: detail({ summaryRunId: 9 }), job: job() });
    await waitFor(() => expect(one("bulk.detail.summary.body.text").textContent).toContain("Every PR bumps lodash."));
    expect(one("bulk.detail.summary.body.differences.item").textContent).toContain("adds a postinstall script");
    expect(one("bulk.detail.summary")).toHaveAttribute("data-author", "ai");
    expect(one("bulk.detail.summary.meta").textContent).toContain("AI · Claude Code");
    expect(one("bulk.detail.summary.meta").textContent).toMatch(/ago|just now|s$/);
    expect(q("bulk.detail.summary.stale")).toHaveLength(0);
    expect(one("bulk.detail.summary.action").textContent).toBe("Run again");
    expect(document.querySelector("textarea")).toBeNull();
  });

  it("stale: the representative head moved after the run", async () => {
    renderClusters({ detail: detail({ summaryRunId: 9 }), job: job({ headSha: "old-head" }) });
    await waitFor(() => expect(q("bulk.detail.summary.stale")).toHaveLength(1));
  });

  it("failed: shows the error and offers Run again", async () => {
    renderClusters({ detail: detail({ summaryRunId: 9 }), job: job({ state: "failed", error: "The engine is not logged in", summary: undefined }) });
    await waitFor(() => expect(one("bulk.detail.summary.body.error").textContent).toBe("The engine is not logged in"));
    expect(one("bulk.detail.summary.action").textContent).toBe("Run again");
  });
});

describe("jobs label", () => {
  it("a cluster-summary run is shown as Cluster", () => {
    expect(KIND_LABEL["cluster-summary"]).toBe("Cluster");
  });
});

describe("bump header", () => {
  it("package, from → to, jump class and changelog link", async () => {
    renderClusters({
      detail: detail({ bump: { package: "lodash", from: "4.17.20", to: "4.17.21", jump: "patch", changelogUrl: "https://github.com/lodash/lodash/releases/tag/4.17.21" } }),
    });
    await ready();
    expect(one("bulk.detail.header.bump").textContent).toBe("lodash 4.17.20 → 4.17.21");
    expect(one("bulk.detail.header.risk").textContent).toBe("Patch bump");
    expect(one("bulk.detail.header.changelog")).toHaveAttribute("href", "https://github.com/lodash/lodash/releases/tag/4.17.21");
  });

  it("no changelog link when none was found; Major shows as high", async () => {
    renderClusters({ detail: detail({ bump: { package: "react", from: "18.0.0", to: "19.0.0", jump: "major" } }) });
    await ready();
    expect(q("bulk.detail.header.changelog")).toHaveLength(0);
    expect(one("bulk.detail.header.risk")).toHaveAttribute("data-tone", "high");
  });
});

describe("filter box and member table cells", () => {
  const clusters = [
    summary({ id: 5, title: "Bump lodash 4.17.20 → 4.17.21", kind: "bot_bump" }),
    summary({ id: 6, title: "Rename getUser", kind: "author_batch", signature: "author_batch:ana" }),
    summary({ id: 7, title: "Pin actions", kind: "same_title", signature: "same_title:pin actions", forges: ["bitbucket"] }),
  ];
  const titles = () => q("bulk.clusters.item.title").map((e) => e.textContent);

  it("filters the cluster list by title, kind and forge from the top bar text", async () => {
    renderClusters({ clusters, detail: detail() });
    await ready();
    expect(titles()).toHaveLength(3);
    act(() => uiStore.setInboxSearch("getuser"));
    expect(titles()).toEqual(["Rename getUser"]);
    act(() => uiStore.setInboxSearch("bot bump"));
    expect(titles()).toEqual(["Bump lodash 4.17.20 → 4.17.21"]);
    act(() => uiStore.setInboxSearch("BB"));
    expect(titles()).toEqual(["Pin actions"]);
    act(() => uiStore.setInboxSearch("nothing like it"));
    expect(titles()).toEqual([]);
    expect(one("bulk.clusters.empty").textContent).toBe("No cluster matches the filter.");
    act(() => uiStore.setInboxSearch(""));
    expect(titles()).toHaveLength(3);
  });

  it("keeps the note column wrappable and shows a forge badge on every row, Bitbucket included", async () => {
    const d = detail({
      members: [member(1, { isRepresentative: true, eligible: true }), member(2, { forge: "bitbucket", draft: true, otherClusters: [{ id: 9, title: "x" } as never] })],
    });
    renderClusters({ detail: d });
    await ready();
    const badges = q("bulk.detail.members.table.forge");
    expect(badges.map((b) => b.getAttribute("data-forge"))).toEqual(["gh", "bb"]);
    const notes = q("bulk.detail.members.table.note");
    expect(notes[0]?.textContent).toBe("draft · also in 1 cluster");
    expect(notes[0]?.closest("td")).toHaveClass("note-cell");
  });
});

describe("safety checks and group actions", () => {
  it("lists the checks, the eligible targets and the held members with their reason", async () => {
    renderClusters({ detail: detail() });
    await ready();
    expect(q("bulk.confirm.rule")).toHaveLength(5);
    expect(q("bulk.confirm.rule.text").map((e) => e.textContent)).toContain("Representative reviewed");
    expect(q("bulk.confirm.rule.text").map((e) => e.textContent)).toContain("Sample: 0 of 1 viewed");
    expect(one("bulk.confirm.section-title").textContent).toBe("Will happen: Approve 2");
    expect(q("bulk.confirm.targets.item")).toHaveLength(2);
    expect(one("bulk.confirm.held").textContent).toBe("Held, 1: #3 draft. Review one by one.");
    expect(one("bulk.confirm.action.approve").textContent).toContain("Approve 2 eligible");
  });

  it("has no merge action anywhere", async () => {
    renderClusters({ detail: detail() });
    await ready();
    expect(screen.queryByText(/merge…/i)).toBeNull();
    expect(q("bulk.confirm.actions").map((e) => e.textContent).join(" ")).not.toMatch(/Merge/);
  });

  it("Approve opens the confirm with every member, so held ones show as left out", async () => {
    const { calls } = renderClusters({ detail: detail() });
    await ready();
    fireEvent.click(one("bulk.confirm.action.approve"));
    await waitFor(() => expect(calls.some((c) => c.path === "/api/bulk/preview")).toBe(true));
    const preview = calls.find((c) => c.path === "/api/bulk/preview")!;
    expect(preview.body).toMatchObject({ action: "approve", clusterId: 5, prKeys: [memberKey(1), memberKey(2), memberKey(3)] });
  });

  it("Mark done posts a local bulk for the selection", async () => {
    const { calls } = renderClusters({ detail: detail() });
    await ready();
    press("x");
    press("j");
    press("x");
    fireEvent.click(one("bulk.confirm.actions.done"));
    await waitFor(() => expect(calls.some((c) => c.path === "/api/bulk/local")).toBe(true));
    expect(calls.find((c) => c.path === "/api/bulk/local")!.body).toEqual({ prKeys: [memberKey(1), memberKey(2)], done: true });
  });
});

describe("keys", () => {
  it("j and k move the cursor, x selects, Enter opens the member in cluster mode", async () => {
    const { router } = renderClusters({ detail: detail() });
    await ready();
    const cur = () => q("bulk.detail.members.table.row").findIndex((r) => r.hasAttribute("data-current"));
    expect(cur()).toBe(0);
    press("j");
    expect(cur()).toBe(1);
    press("j");
    press("j");
    expect(cur()).toBe(2);
    press("k");
    expect(cur()).toBe(1);
    press("x");
    expect(q("bulk.detail.members.table.row")[1]).toHaveAttribute("data-selected");
    press("x");
    expect(q("bulk.detail.members.table.row")[1]).not.toHaveAttribute("data-selected");
    press("Enter");
    await waitFor(() => expect(router.state.location.pathname).toBe(`/pr/${encodeURIComponent(memberKey(2))}`));
    expect(router.state.location.search).toMatchObject({ cluster: 5 });
  });

  it("o opens the representative", async () => {
    const { router } = renderClusters({ detail: detail() });
    await ready();
    press("j");
    press("o");
    await waitFor(() => expect(router.state.location.pathname).toBe(`/pr/${encodeURIComponent(memberKey(1))}`));
  });

  it.each([
    ["A", "approve", [memberKey(1), memberKey(2), memberKey(3)]],
    ["R", "request_changes", [memberKey(1), memberKey(2), memberKey(3)]],
    ["C", "comment", [memberKey(1), memberKey(2), memberKey(3)]],
  ])("Shift+%s opens the bulk dialog for %s with the cluster", async (key, action, prKeys) => {
    const { calls } = renderClusters({ detail: detail() });
    await ready();
    press(key, { shiftKey: true });
    await waitFor(() => expect(calls.some((c) => c.path === "/api/bulk/preview")).toBe(true));
    expect(calls.find((c) => c.path === "/api/bulk/preview")!.body).toMatchObject({ action, clusterId: 5, prKeys });
  });

  it("Delete takes the focused member out of this cluster", async () => {
    const { calls } = renderClusters({ detail: detail() });
    await ready();
    press("j");
    press("Delete");
    await waitFor(() => expect(calls.some((c) => c.method === "DELETE" && c.path === `/api/clusters/5/members/${encodeURIComponent(memberKey(2))}`)).toBe(true));
  });

  it("keys stay silent while typing and with a modifier", async () => {
    const { calls } = renderClusters({ detail: detail({ sampleSize: 1, samplePool: 3 }) });
    await ready();
    const input = document.createElement("input");
    document.body.appendChild(input);
    fireEvent.keyDown(input, { key: "]" });
    fireEvent.keyDown(document.body, { key: "]", ctrlKey: true });
    await new Promise((r) => setTimeout(r, 20));
    expect(calls.some((c) => c.method === "PUT" && c.path === "/api/clusters/5")).toBe(false);
    input.remove();
  });
});

describe("hooks", () => {
  it("every element of the screen has a data-prr hook", async () => {
    const { utils } = renderClusters({
      detail: detail({
        summaryRunId: 9,
        bump: { package: "lodash", from: "4.17.20", to: "4.17.21", jump: "patch", changelogUrl: "https://x.test/releases" },
        members: [
          member(1, { isRepresentative: true, eligible: true }),
          member(2, { sampled: true, sample: "viewed", eligible: true }),
          member(3, { equivalence: "deviates", reason: "adds x", sensitive: true, excludeDetail: "sensitive path: infra/", exclude: "sensitive_path" }),
        ],
      }),
      job: job(),
    });
    await ready();
    await screen.findByText("Every PR bumps lodash.");
    expectAllHooked(utils.container);
  });
});
