import { QueryClient } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useImperativeHandle, type Ref } from "react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { LiveStore } from "../../api/events";
import { App } from "../../App";
import type { DiffViewHandle, DiffViewProps } from "../../diff/DiffView";
import type { Check } from "../../generated/Check";
import type { CheckoutStatus } from "../../generated/CheckoutStatus";
import type { Comment } from "../../generated/Comment";
import type { Draft } from "../../generated/Draft";
import type { FileDiff } from "../../generated/FileDiff";
import type { FilesResponse } from "../../generated/FilesResponse";
import type { PrDetail } from "../../generated/PrDetail";
import type { Settings } from "../../generated/Settings";
import type { Thread } from "../../generated/Thread";
import { uiStore } from "../../keys/ui";
import { makeRouter } from "../../router";
import { baseSettings, baseState, FakeEventSource } from "../../test/harness";
import { expectAllHooked } from "../../test/hooks";
import { makePr } from "../inbox/testkit";

// The real DiffView needs layout and a shadow DOM; the page logic does not. A light stand-in.
const diffCalls: { props: DiffViewProps }[] = [];
const scrolled: string[] = [];
/** `sha:path` of every request to the file-content route. */
const fileCalls: string[] = [];
/** Path of every request to the lazy patch route. */
const patchCalls: string[] = [];
vi.mock("../../diff/DiffView", () => ({
  DiffView: (props: DiffViewProps & { ref?: Ref<DiffViewHandle> }) => {
    diffCalls.push({ props });
    useImperativeHandle(props.ref, () => ({
      scrollToHunk: (i: number) => void scrolled.push(`hunk:${i}`),
      scrollToFile: (p: string) => void scrolled.push(`file:${p}`),
      scrollToLine: (p: string, _side: "left" | "right", line: number) => void scrolled.push(`line:${p}:${line}`),
      hunkCount: () => 2,
    }));
    return (
      <div data-prr="review.viewer.diff.fake" data-layout={props.layout} data-continuous={String(props.continuous)}>
        {props.files.map((f) => (
          <pre key={f.path} data-prr="review.viewer.diff.fake.file" data-path={f.path}>
            {f.patch}
          </pre>
        ))}
        {(props.annotations ?? []).map((a, i) => (
          <div key={i} data-prr="review.viewer.diff.fake.annotation" data-path={a.path} data-line={a.line} data-side={a.side}>
            {a.node}
          </div>
        ))}
      </div>
    );
  },
}));

beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 600 });
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 1000 });
});

const press = (key: string, target: Element = document.body) => {
  const code = key.length === 1 && /[a-z]/i.test(key) ? `Key${key.toUpperCase()}` : /^\d$/.test(key) ? `Digit${key}` : key;
  fireEvent.keyDown(target, { key, code, shiftKey: key.length === 1 && key !== key.toLowerCase() });
};

const PR = makePr(7, { title: "Add retry to the sync worker" });
const KEY = PR.prKey;
const NOW = Date.now();
const iso = (msAgo: number) => new Date(NOW - msAgo).toISOString();

const author = { login: "octo", isBot: false, avatarUrl: null };
const comment = (id: string, body: string, ago: number): Comment => ({
  id,
  kind: "review",
  author,
  body,
  createdAt: iso(ago),
  isMine: false,
  hasDisclosure: false,
  url: `https://github.com/acme/web/pull/7#${id}`,
});

const file = (path: string, over: Partial<FileDiff> = {}): FileDiff => ({
  path,
  status: "modified",
  additions: 3,
  deletions: 1,
  patch: `@@ -1,2 +1,4 @@\n a\n+b ${path}\n+c\n z\n`,
  binary: false,
  truncated: false,
  isTest: false,
  viewed: "unviewed",
  lazy: false,
  tooLarge: false,
  ...over,
});

const files = (): FileDiff[] => [
  file("src/app.ts"),
  file("src/util.ts", { status: "added", deletions: 0 }),
  file("tests/app.test.ts", { isTest: true }),
  file("docs/readme.md"),
  file("pnpm-lock.yaml", { noise: "lockfile", additions: 400, deletions: 300 }),
];

const checks = (): Check[] => [
  { name: "lint", kind: "checkRun", state: "pass", required: false },
  { name: "unit", kind: "checkRun", state: "fail", required: true, completedAt: iso(0), startedAt: iso(161_000) },
  { name: "e2e", kind: "checkRun", state: "pending", required: false },
  { name: "build", kind: "checkRun", state: "pass", required: true },
];

const outdated: Thread = {
  id: "t-old",
  path: "src/app.ts",
  originalLine: 12,
  side: "right",
  outdated: true,
  resolved: false,
  comments: [comment("c-old", "This loop was removed later", 5_000_000)],
};
const inline: Thread = {
  id: "t-live",
  path: "src/app.ts",
  line: 2,
  side: "right",
  outdated: false,
  resolved: false,
  comments: [comment("c-live", "Why b here?", 4_000_000)],
};

const detail = (over: Partial<PrDetail> = {}): PrDetail => ({
  summary: PR,
  risk: { score: 0, tier: "low", reasons: [], pathsKnown: true },
  nodeId: "node7",
  body: "Adds **retry** with backoff.\n\n<script>alert(1)</script>",
  headRef: "feat/retry",
  baseRef: "main",
  headSha: "head111",
  baseSha: "base000",
  mergeable: "mergeable",
  mergeState: "blocked",
  reviewDecision: "reviewRequired",
  reviewers: [{ login: "octo", isBot: false, state: "requested", isMe: true }],
  commits: [{ oid: "abcdef1234567", headline: "Add retry", author: "octo", committedAt: iso(9_000_000) }],
  reviews: [],
  comments: [comment("c1", "Looks good overall", 3_000_000)],
  threads: [outdated, inline],
  checks: checks(),
  linkedIssues: [{ number: 12, title: "Sync flakes", url: "https://github.com/acme/web/issues/12", state: "open" }],
  changedFiles: 5,
  url: PR.url,
  viewer: "octo",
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

interface Opts {
  detail?: Partial<PrDetail>;
  files?: FileDiff[];
  prStatus?: number;
  filesStatus?: number;
  settings?: Partial<Settings>;
  path?: string;
  inboxPrs?: ReturnType<typeof makePr>[];
  /** Answer of GET .../drafts. */
  drafts?: Draft[];
  /** The file-content route answers "binary". */
  fileBinary?: boolean;
  /** Answer of GET .../files/patch for a path; default is a patch. */
  patchAnswer?: (path: string) => { status: number; body: unknown } | undefined;
  /** Answer of GET .../checkout (M8); default is API only with a reason. */
  checkout?: CheckoutStatus;
  /** Override the paging numbers of the files response. */
  shown?: number;
  changedFiles?: number;
}

function renderReview(opts: Opts = {}) {
  const calls: Array<{ method: string; path: string; body: unknown }> = [];
  let fileList = opts.files ?? files();
  let settings: Settings = { ...baseSettings, ...opts.settings };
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
      const prPath = `/api/prs/${encodeURIComponent(KEY)}`;
      if (method === "GET" && path === "/api/state") data = { ...baseState, settings };
      else if (method === "GET" && path === "/api/settings") data = settings;
      else if (method === "PUT" && path === "/api/settings") data = settings = body as Settings;
      else if (method === "GET" && path === "/api/inbox")
        data = { prs: opts.inboxPrs ?? [], sectionCounts: {}, repoCounts: {}, budget: null, truncated: [], syncedAt: new Date().toISOString() };
      else if (method === "GET" && path === prPath) {
        if (opts.prStatus) {
          status = opts.prStatus;
          data = { message: opts.prStatus === 404 ? "not found" : "boom" };
        } else data = detail(opts.detail);
      } else if (method === "GET" && path === `${prPath}/checkout`) {
        data = opts.checkout ?? { mode: "api", reason: "no local checkout set for acme/web", sparse: false, path: null };
      } else if (method === "GET" && path.startsWith(`${prPath}/files/patch`)) {
        const p = new URL(path, "http://x").searchParams.get("path") ?? "";
        patchCalls.push(p);
        const answer = opts.patchAnswer?.(p);
        if (answer) {
          status = answer.status;
          data = answer.body;
        } else data = file(p, { lazy: true, patch: `@@ -1 +1,2 @@\n a\n+lazy ${p}\n` });
      } else if (method === "GET" && path.startsWith(`${prPath}/files`)) {
        if (opts.filesStatus) {
          status = opts.filesStatus;
          data = { message: "files failed" };
        } else {
          const range = new URL(path, "http://x").searchParams.get("range") ?? "all";
          const res: FilesResponse = {
            files: fileList,
            changedFiles: opts.changedFiles ?? fileList.length,
            shown: opts.shown ?? fileList.length,
            headSha: "head111",
            range: { kind: range as "all" },
          };
          data = res;
        }
      } else if (method === "GET" && path.startsWith(`${prPath}/file?`)) {
        const sp = new URL(path, "http://x").searchParams;
        const p = sp.get("path") ?? "";
        const sha = sp.get("sha") ?? "";
        fileCalls.push(`${sha}:${p}`);
        data = opts.fileBinary
          ? { path: p, sha, binary: true, tooLarge: false }
          : { path: p, sha, text: `line 1 of ${p} at ${sha}\nline 2\n`, binary: false, tooLarge: false };
      } else if (method === "GET" && path === `${prPath}/drafts`) {
        data = opts.drafts ?? [];
      } else if (method === "POST" && path === `${prPath}/drafts`) {
        data = { id: 1, prKey: KEY, ...(body as object), origin: "human", headSha: "head111", state: "draft", createdAt: iso(0), updatedAt: iso(0) };
      } else if (method === "PUT" && path === `${prPath}/viewed`) {
        const b = body as { path: string; viewed: boolean };
        fileList = fileList.map((f) => (f.path === b.path ? { ...f, viewed: b.viewed ? "viewed" : "unviewed" } : f));
        data = { path: b.path, viewed: b.viewed ? "viewed" : "unviewed" };
      } else if (method === "GET" && path === "/api/clusters/5") {
        data = { summary: { id: 5, title: "Bump lodash 4.17.x" }, members: [] };
      }
      return new Response(JSON.stringify(data), { status, headers: { "content-type": "application/json" } });
    }),
  );
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = makeRouter(createMemoryHistory({ initialEntries: [opts.path ?? `/pr/${encodeURIComponent(KEY)}`] }));
  const utils = render(<App router={router} queryClient={queryClient} live={new LiveStore()} />);
  return { calls, utils, router };
}

const q = (prr: string) => Array.from(document.querySelectorAll<HTMLElement>(`[data-prr="${prr}"]`));
const treeFiles = () => q("review.files.file").map((e) => e.querySelector('[data-prr="review.files.file.name"]')?.textContent);
const tabEl = (label: string) => q("review.tabs.tab").find((t) => t.querySelector('[data-prr="review.tabs.tab.label"]')?.textContent === label)!;
const currentTab = () => q("review.tabs.tab").find((t) => t.hasAttribute("data-current"))?.getAttribute("data-tab");
const loaded = () => screen.findByText("Add retry to the sync worker");
const diffPaths = () => q("review.viewer.diff.fake.file").map((e) => e.getAttribute("data-path"));
const lastDiff = () => diffCalls[diffCalls.length - 1]!.props;

beforeEach(() => {
  document.documentElement.setAttribute("data-prr-theme", "raycast");
  document.documentElement.removeAttribute("data-theme");
  diffCalls.length = 0;
  scrolled.length = 0;
  fileCalls.length = 0;
  patchCalls.length = 0;
});

afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("cluster mode", () => {
  it("?cluster=<id> shows the cluster title and a way back; tabs keep it", async () => {
    const { router } = renderReview({ path: `/pr/${encodeURIComponent(KEY)}?cluster=5` });
    await loaded();
    const bar = await waitFor(() => {
      const el = document.querySelector('[data-prr="review.header.cluster"]');
      expect(el?.textContent).toContain("Cluster: Bump lodash 4.17.x");
      return el as HTMLElement;
    });
    expect(bar.textContent).toContain("Back to cluster");
    press("3");
    await waitFor(() => expect(router.state.location.search).toMatchObject({ tab: "conversation", cluster: 5 }));
    fireEvent.click(within(bar).getByRole("button", { name: "Back to cluster" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/bulk/5"));
  });

  it("no cluster banner without ?cluster", async () => {
    renderReview();
    await loaded();
    expect(document.querySelector('[data-prr="review.header.cluster"]')).toBeNull();
  });
});

describe("external contributor chip (decision 203)", () => {
  it("shows next to the author when the PR is from an outside author", async () => {
    renderReview({ detail: { summary: { ...PR, externalContributor: true } } });
    await loaded();
    const chip = document.querySelector('[data-prr="review.header.author.external"]');
    expect(chip).toHaveTextContent("External contributor");
    expect(chip).toHaveAttribute("data-ui", "chip");
    expect(chip?.querySelector('[data-prr="review.header.author.external.icon"]')).not.toBeNull();
    expect(chip?.previousElementSibling).toHaveAttribute("data-prr", "review.header.author");
  });

  it("is not there for a member PR", async () => {
    renderReview();
    await loaded();
    expect(document.querySelector('[data-prr="review.header.author.external"]')).toBeNull();
  });

  it("a bot gets the Bot chip with icon and text, never the external chip (decision 207)", async () => {
    renderReview({ detail: { summary: { ...PR, author: { ...PR.author, login: "dependabot[bot]", isBot: true }, externalContributor: true } } });
    await loaded();
    expect(document.querySelector('[data-prr="review.header.author.bot"]')).toHaveTextContent("Bot");
    expect(document.querySelector('[data-prr="review.header.author.external"]')).toBeNull();
  });
});

describe("opening", () => {
  it("opens from the inbox with Enter and lands on the Files tab", async () => {
    const { router } = renderReview({ path: "/inbox", inboxPrs: [PR] });
    await screen.findByText(PR.title);
    press("Enter");
    await waitFor(() => expect(router.state.location.pathname).toBe(`/pr/${encodeURIComponent(KEY)}`));
    await loaded();
    expect(currentTab()).toBe("files");
  });

  it("decodes the encoded key from the URL", async () => {
    const { calls, router } = renderReview();
    await loaded();
    expect(router.state.location.pathname).toBe(`/pr/${encodeURIComponent(KEY)}`);
    expect(calls.some((c) => c.path === `/api/prs/${encodeURIComponent(KEY)}`)).toBe(true);
  });

  it("posts an open metric event", async () => {
    const { calls } = renderReview();
    await loaded();
    await waitFor(() => expect(calls.some((c) => c.path === "/api/metrics/events" && c.method === "POST")).toBe(true));
    const ev = calls.find((c) => c.path === "/api/metrics/events")!.body as { events: { kind: string; prKey: string }[] };
    expect(ev.events[0]).toMatchObject({ kind: "open", prKey: KEY });
  });
});

describe("files tab", () => {
  it("groups the tree by folder with counts and hides noise by default", async () => {
    renderReview();
    await loaded();
    await waitFor(() => expect(treeFiles().length).toBeGreaterThan(0));
    expect(q("review.files.folder").map((f) => f.textContent)).toEqual(expect.arrayContaining([expect.stringContaining("src")]));
    expect(treeFiles()).toEqual(["readme.md", "app.ts", "util.ts", "app.test.ts"]);
    expect(q("review.files.notice.text")[0]?.textContent).toBe("1 generated and lock files hidden (5 files in total)");
    expect(q("review.files.file.comments").length).toBeGreaterThan(0);
    expect(diffPaths()).not.toContain("pnpm-lock.yaml");
  });

  it("h shows the noise group again", async () => {
    renderReview();
    await loaded();
    await waitFor(() => expect(treeFiles()).toHaveLength(4));
    press("h");
    await waitFor(() => expect(treeFiles()).toHaveLength(5));
    expect(q("review.files.notice.text")[0]?.textContent).toContain("shown");
    expect(treeFiles()).toContain("pnpm-lock.yaml");
  });

  it("w hides whitespace-only changes and the file moves to the noise group", async () => {
    const ws = file("src/ws.ts", { patch: "@@ -1 +1 @@\n-a  b\n+a b\n", additions: 1, deletions: 1 });
    const { calls } = renderReview({ files: [file("src/app.ts"), ws] });
    await loaded();
    await waitFor(() => expect(treeFiles()).toHaveLength(2));
    press("w");
    await waitFor(() => expect(treeFiles()).toEqual(["app.ts"]));
    const put = calls.filter((c) => c.method === "PUT" && c.path === "/api/settings");
    expect(put[put.length - 1]?.body).toMatchObject({ hideWhitespace: true });
  });

  it("u toggles the layout and saves it", async () => {
    const { calls } = renderReview();
    await loaded();
    await waitFor(() => expect(diffCalls.length).toBeGreaterThan(0));
    expect(lastDiff().layout).toBe("unified");
    press("u");
    await waitFor(() => expect(lastDiff().layout).toBe("split"));
    expect(calls.filter((c) => c.method === "PUT" && c.path === "/api/settings").pop()?.body).toMatchObject({ diffLayout: "split" });
  });

  describe("expand context and full file", () => {
    const fullBtn = () => q("review.file.action.fullfile")[0];

    it("does not fetch file contents on load; loadFiles fetches both sides lazily, base and head", async () => {
      renderReview();
      await loaded();
      await waitFor(() => expect(diffCalls.length).toBeGreaterThan(0));
      expect(fileCalls).toEqual([]);
      const f = lastDiff().files.find((x) => x.path === "src/app.ts")!;
      const sides = await lastDiff().loadFiles!(f);
      expect(sides.oldText).toBe("line 1 of src/app.ts at base000\nline 2\n");
      expect(sides.newText).toBe("line 1 of src/app.ts at head111\nline 2\n");
      expect(fileCalls.sort()).toEqual(["base000:src/app.ts", "head111:src/app.ts"]);
    });

    it("an added file has no old side, a renamed file reads the old side under its old path", async () => {
      renderReview();
      await loaded();
      await waitFor(() => expect(diffCalls.length).toBeGreaterThan(0));
      const added = await lastDiff().loadFiles!({ path: "src/util.ts", status: "added", patch: "@@ -0,0 +1 @@\n+a\n" });
      expect(added.oldText).toBeNull();
      await lastDiff().loadFiles!({ path: "src/new.ts", oldPath: "src/old.ts", status: "renamed", patch: "" });
      expect(fileCalls).toContain("base000:src/old.ts");
      expect(fileCalls).toContain("head111:src/new.ts");
    });

    it("loadFiles rejects when a side is binary, so the patch stays", async () => {
      renderReview({ fileBinary: true });
      await loaded();
      await waitFor(() => expect(diffCalls.length).toBeGreaterThan(0));
      await expect(lastDiff().loadFiles!(lastDiff().files[0]!)).rejects.toThrow("binary");
    });

    it("the full-file button fetches the current file and passes both sides to the diff", async () => {
      renderReview();
      await loaded();
      await waitFor(() => expect(fullBtn()).toBeDefined());
      expect(lastDiff().fullFile).toBeUndefined();
      expect(fileCalls).toEqual([]);
      fireEvent.click(fullBtn()!);
      await waitFor(() => expect(lastDiff().fullFile).toBeDefined());
      // The first file of the tree is the current one.
      expect(lastDiff().fullFile).toMatchObject({ path: "docs/readme.md" });
      expect(lastDiff().fullFile!.newText).toContain("at head111");
      expect(fullBtn()!.getAttribute("aria-pressed")).toBe("true");
      fireEvent.click(fullBtn()!);
      await waitFor(() => expect(lastDiff().fullFile).toBeUndefined());
    });

    it("a failing fetch keeps the patch and says so", async () => {
      renderReview({ fileBinary: true });
      await loaded();
      await waitFor(() => expect(fullBtn()).toBeDefined());
      fireEvent.click(fullBtn()!);
      await waitFor(() => expect(q("review.file.fullfile-error")).toHaveLength(1));
      expect(lastDiff().fullFile).toBeUndefined();
    });

    it("an added file has no full-file button", async () => {
      renderReview({ files: [file("src/util.ts", { status: "added", deletions: 0 })] });
      await loaded();
      await waitFor(() => expect(diffCalls.length).toBeGreaterThan(0));
      expect(fullBtn()).toBeUndefined();
    });
  });

  it("clicking the viewed box toggles it and the progress follows", async () => {
    const { calls } = renderReview();
    await loaded();
    await waitFor(() => expect(treeFiles()).toHaveLength(4));
    expect(q("review.tabs.progress")[0]?.textContent).toContain("Viewed 0 of 4");
    fireEvent.click(q("review.files.file.viewed")[0]!);
    await waitFor(() => expect(q("review.tabs.progress")[0]?.textContent).toContain("Viewed 1 of 4"));
    expect(calls.find((c) => c.method === "PUT" && c.path.endsWith("/viewed"))?.body).toEqual({ path: "docs/readme.md", viewed: true });
  });

  it("v marks the current file viewed and jumps to the next unviewed one", async () => {
    const { calls } = renderReview();
    await loaded();
    await waitFor(() => expect(treeFiles()).toHaveLength(4));
    const current = () => q("review.files.file").find((e) => e.hasAttribute("data-current"))?.querySelector('[data-prr="review.files.file.name"]')?.textContent;
    const first = current();
    expect(first).toBe("readme.md");
    press("v");
    await waitFor(() => expect(current()).toBe("app.ts"));
    expect(calls.find((c) => c.method === "PUT" && c.path.endsWith("/viewed"))?.body).toEqual({ path: "docs/readme.md", viewed: true });
    await waitFor(() => expect(calls.some((c) => c.path === "/api/metrics/events" && JSON.stringify(c.body).includes("fileView"))).toBe(true));
  });

  it("lists an outdated thread above the file with its original line", async () => {
    renderReview();
    await loaded();
    await waitFor(() => expect(treeFiles()).toHaveLength(4));
    fireEvent.click(q("review.files.file").find((e) => e.textContent?.includes("app.ts") && !e.textContent.includes("test"))!);
    await waitFor(() => expect(q("review.viewer.outdated").length).toBe(1));
    expect(q("review.viewer.outdated")[0]?.textContent).toContain("This loop was removed later");
    expect(q("review.viewer.outdated")[0]?.textContent).toContain("originally line 12");
    expect(lastDiff().annotations?.map((a) => a.line)).toEqual([2]);
  });

  it("interdiff is disabled without an earlier review of mine", async () => {
    renderReview();
    await loaded();
    await waitFor(() => expect(diffCalls.length).toBeGreaterThan(0));
    const seg = q("review.viewer.toolbar.range.option")[1]!;
    expect(seg).toHaveAttribute("aria-disabled", "true");
    expect(seg.getAttribute("title")).toBe("No earlier review of yours on this PR");
    press("i");
    fireEvent.click(seg);
    expect(q("review.viewer.toolbar.range.option")[0]).toHaveAttribute("aria-pressed", "true");
  });

  it("interdiff is enabled with an earlier review and requests the range", async () => {
    const { calls } = renderReview({ detail: { myLastReviewSha: "old2222" } });
    await loaded();
    await waitFor(() => expect(diffCalls.length).toBeGreaterThan(0));
    press("i");
    await waitFor(() => expect(calls.some((c) => c.path.includes("range=sinceReview"))).toBe(true));
  });
});

describe("states", () => {
  it("shows the loading skeleton first", async () => {
    renderReview();
    await waitFor(() => expect(q("review.state.loading").length).toBe(1));
    await loaded();
  });

  it("shows not found for a 404", async () => {
    renderReview({ prStatus: 404 });
    await waitFor(() => expect(q("review.state.not-found").length).toBe(1));
  });

  it("shows an error with Retry", async () => {
    renderReview({ prStatus: 500 });
    // The detail query retries once (about 1 s) before it reports the error.
    await waitFor(() => expect(q("review.state.error").length).toBe(1), { timeout: 4000 });
    expect(q("review.state.error.action")[0]).toBeInTheDocument();
  });

  // A newer PR sits above PR 7, so a reset focus (row 0) is told apart from a kept one.
  const newer = makePr(8, { title: "Newer PR", updatedAt: new Date(Date.parse("2026-12-08T12:00:00Z") - 60_000).toISOString() });
  const focusedKey = () => q("inbox.list.row").find((e) => e.hasAttribute("data-current"))?.getAttribute("data-key");

  it("b goes back to the inbox with the PR focused", async () => {
    const { router } = renderReview({ prStatus: 404, inboxPrs: [newer, PR] });
    await waitFor(() => expect(q("review.state.not-found").length).toBe(1));
    press("b");
    await waitFor(() => expect(router.state.location.pathname).toBe("/inbox"));
    await waitFor(() => expect(focusedKey()).toBe(KEY));
  });

  it("g i goes back to the inbox with the PR focused", async () => {
    const { router } = renderReview({ prStatus: 404, inboxPrs: [newer, PR] });
    await waitFor(() => expect(q("review.state.not-found").length).toBe(1));
    press("g");
    press("i");
    await waitFor(() => expect(router.state.location.pathname).toBe("/inbox"));
    await waitFor(() => expect(focusedKey()).toBe(KEY));
  });

  it("the Inbox nav link goes back with the PR focused", async () => {
    const { router } = renderReview({ prStatus: 404, inboxPrs: [newer, PR] });
    await waitFor(() => expect(q("review.state.not-found").length).toBe(1));
    fireEvent.click(q("app.topbar.nav.item")[0]!);
    await waitFor(() => expect(router.state.location.pathname).toBe("/inbox"));
    await waitFor(() => expect(focusedKey()).toBe(KEY));
  });

  it("shows an empty state when the PR has no files", async () => {
    renderReview({ files: [] });
    await loaded();
    await waitFor(() => expect(q("review.files.empty").length + q("review.viewer.notice").length).toBeGreaterThan(0));
  });

  it("shows the all-noise state when only noise is changed", async () => {
    renderReview({ files: [file("pnpm-lock.yaml", { noise: "lockfile" })] });
    await loaded();
    await waitFor(() => expect(q("review.files.notice").length).toBe(1));
    expect(treeFiles()).toEqual([]);
  });

  it("explains a binary file", async () => {
    renderReview({ files: [file("logo.png", { binary: true, patch: undefined, additions: 0, deletions: 0 })] });
    await loaded();
    await waitFor(() => expect(q("review.viewer.notice").length).toBe(1));
    expect(q("review.viewer.notice.title")[0]?.textContent?.toLowerCase()).toContain("binary");
  });
});

describe("continuous scroll and paging", () => {
  it("lists a binary and a too-large file as per-file notices in the scroll", async () => {
    renderReview({
      settings: { diffContinuous: true },
      files: [
        file("src/app.ts"),
        file("logo.png", { binary: true, patch: undefined, additions: 0, deletions: 0 }),
        file("data/huge.json", { patch: undefined, truncated: true, additions: 0, deletions: 4000 }),
      ],
    });
    await loaded();
    await waitFor(() => expect(lastDiff().continuous).toBe(true));
    const byPath = new Map(lastDiff().files.map((f) => [f.path, f]));
    expect(Array.from(byPath.keys()).sort()).toEqual(["data/huge.json", "logo.png", "src/app.ts"]);
    expect(byPath.get("logo.png")?.notice?.text).toBe("Binary file not shown");
    expect(byPath.get("data/huge.json")?.notice?.text).toBe("Diff too large to show here");
    expect(byPath.get("data/huge.json")?.notice?.href).toBe(`${PR.url}/files`);
    expect(byPath.get("src/app.ts")?.notice).toBeUndefined();
    // The list stays; no whole-view replacement notice.
    expect(q("review.viewer.notice")).toHaveLength(0);
  });

  it("selecting a binary file in one-file mode still shows the notice as the body", async () => {
    renderReview({ files: [file("logo.png", { binary: true, patch: undefined, additions: 0, deletions: 0 })] });
    await loaded();
    await waitFor(() => expect(q("review.viewer.notice")).toHaveLength(1));
  });

  it("says N of M when a comparison hits GitHub's 300 file cap", async () => {
    renderReview({ detail: { myLastReviewSha: "old2222" }, shown: 300, changedFiles: 320 });
    await loaded();
    await waitFor(() => expect(diffCalls.length).toBeGreaterThan(0));
    expect(q("review.viewer.compare-notice")).toHaveLength(0);
    press("i");
    await waitFor(() => expect(q("review.viewer.compare-notice")).toHaveLength(1));
    expect(q("review.viewer.compare-notice")[0]?.textContent).toContain("300 of at most 320 files shown");
  });
});

describe("other tabs and keys", () => {
  it("keys 1 to 4 switch tabs", async () => {
    const { router } = renderReview();
    await loaded();
    press("1");
    await waitFor(() => expect(currentTab()).toBe("overview"));
    press("3");
    await waitFor(() => expect(currentTab()).toBe("conversation"));
    press("4");
    await waitFor(() => expect(currentTab()).toBe("checks"));
    press("2");
    await waitFor(() => expect(currentTab()).toBe("files"));
    expect(router.state.location.search).toMatchObject({ tab: "files" });
  });

  it("clicking a tab switches to it", async () => {
    renderReview();
    await loaded();
    fireEvent.click(tabEl("Checks"));
    await waitFor(() => expect(currentTab()).toBe("checks"));
  });

  it("checks are listed failing first, then pending, then passing", async () => {
    renderReview({ path: `/pr/${encodeURIComponent(KEY)}?tab=checks` });
    await loaded();
    await waitFor(() => expect(q("review.checks.table.row").length).toBe(4));
    const names = q("review.checks.table.row").map((r) => r.textContent ?? "");
    const order = ["unit", "e2e", "build", "lint"].map((n) => names.findIndex((t) => t.includes(n)));
    expect(order).toEqual([...order].sort((a, b) => a - b));
    expect(order.every((i) => i >= 0)).toBe(true);
  });

  it("overview shows the description as sanitized markdown and the linked issue", async () => {
    renderReview({ path: `/pr/${encodeURIComponent(KEY)}?tab=overview` });
    await loaded();
    await screen.findByText("retry");
    expect(document.querySelector("script")).toBeNull();
    expect(document.body.textContent).toContain("Sync flakes");
  });

  it("conversation lists the comment and the commit", async () => {
    renderReview({ path: `/pr/${encodeURIComponent(KEY)}?tab=conversation` });
    await loaded();
    await screen.findByText("Looks good overall");
    expect(document.body.textContent).toContain("Add retry");
  });

  it("later keys stay inert (n, a, d, Shift+N)", async () => {
    const { calls, router } = renderReview();
    await loaded();
    await waitFor(() => expect(treeFiles()).toHaveLength(4));
    const before = calls.length;
    for (const k of ["n", "a", "d", "N"]) press(k);
    expect(calls.length).toBe(before);
    expect(currentTab()).toBe("files");
    expect(router.state.location.pathname).toContain("/pr/");
  });
});

describe("comments", () => {
  const prPath = `/api/prs/${encodeURIComponent(KEY)}`;
  const field = () => q("review.composer.input.field")[0] as HTMLTextAreaElement;
  const typeInto = (text: string) => fireEvent.change(field(), { target: { value: text } });
  const writeCalls = (calls: Array<{ method: string; path: string; body: unknown }>) => calls.filter((c) => c.method !== "GET" && !c.path.startsWith("/api/metrics") && c.path !== "/api/settings");
  const openApp = async () => {
    const r = renderReview();
    await loaded();
    await waitFor(() => expect(treeFiles()).toHaveLength(4));
    return r;
  };
  const selectAppTs = () => fireEvent.click(q("review.files.file").find((e) => e.textContent?.includes("app.ts") && !e.textContent.includes("test"))!);

  it("c opens the box on the first line of the hunk; Add to drafts saves a draft and posts nothing", async () => {
    const { calls } = await openApp();
    press("c");
    await waitFor(() => expect(field()).toBeDefined());
    const ann = q("review.viewer.diff.fake.annotation").find((a) => a.querySelector('[data-prr="review.composer"]'))!;
    expect(ann.getAttribute("data-path")).toBe("docs/readme.md");
    expect(ann.getAttribute("data-line")).toBe("1");
    expect(ann.getAttribute("data-side")).toBe("right");
    typeInto("Typo here");
    expect(writeCalls(calls)).toEqual([]);
    fireEvent.keyDown(field(), { key: "Enter", ctrlKey: true });
    await waitFor(() => expect(writeCalls(calls)).toHaveLength(1));
    expect(writeCalls(calls)[0]).toMatchObject({
      method: "POST",
      path: `${prPath}/drafts`,
      body: { subject: "line", path: "docs/readme.md", side: "right", line: 1, body: "Typo here" },
    });
    await waitFor(() => expect(q("review.composer")).toHaveLength(0));
  });

  it("Post now posts the line comment right away", async () => {
    const { calls } = await openApp();
    press("c");
    await waitFor(() => expect(field()).toBeDefined());
    typeInto("Fix");
    fireEvent.click(q("review.composer.action.post")[0]!);
    await waitFor(() => expect(writeCalls(calls)).toHaveLength(1));
    expect(writeCalls(calls)[0]).toMatchObject({
      method: "POST",
      path: `${prPath}/comments`,
      body: { subject: "line", path: "docs/readme.md", side: "right", line: 1, body: "Fix" },
    });
  });

  it("Shift+C opens a file comment under the file header", async () => {
    const { calls } = await openApp();
    press("C");
    await waitFor(() => expect(field()).toBeDefined());
    expect(q("review.viewer.file-comments")[0]!.contains(field())).toBe(true);
    expect(q("review.composer.title.text")[0]!.textContent).toBe("Comment on docs/readme.md");
    expect(q("review.composer.suggest")).toHaveLength(0);
    typeInto("About the whole file");
    fireEvent.click(q("review.composer.action.draft")[0]!);
    await waitFor(() => expect(writeCalls(calls)).toHaveLength(1));
    expect(writeCalls(calls)[0]!.body).toMatchObject({ subject: "file", path: "docs/readme.md", body: "About the whole file" });
    expect((writeCalls(calls)[0]!.body as { line?: number }).line).toBeUndefined();
  });

  it("s opens the box with a suggestion block holding the line", async () => {
    await openApp();
    press("s");
    await waitFor(() => expect(field()).toBeDefined());
    expect(field().value).toBe("```suggestion\na\n```");
    expect(q("review.composer.suggest")[0]!.getAttribute("aria-pressed")).toBe("true");
  });

  it("Esc closes the box without sending", async () => {
    const { calls } = await openApp();
    press("c");
    await waitFor(() => expect(field()).toBeDefined());
    typeInto("never mind");
    fireEvent.keyDown(field(), { key: "Escape" });
    await waitFor(() => expect(q("review.composer")).toHaveLength(0));
    expect(writeCalls(calls)).toEqual([]);
  });

  it("g c goes to the conversation and focuses the PR comment box; it posts now", async () => {
    const { calls } = await openApp();
    press("g");
    press("c");
    await waitFor(() => expect(currentTab()).toBe("conversation"));
    await waitFor(() => expect(document.activeElement).toBe(field()));
    typeInto("LGTM overall");
    fireEvent.keyDown(field(), { key: "Enter", metaKey: true });
    await waitFor(() => expect(writeCalls(calls)).toHaveLength(1));
    expect(writeCalls(calls)[0]).toMatchObject({ method: "POST", path: `${prPath}/comments`, body: { subject: "pr", body: "LGTM overall" } });
  });

  it("r on a thread opens Reply; Shift+X resolves it", async () => {
    const { calls } = await openApp();
    selectAppTs();
    await waitFor(() => expect(q("review.viewer.thread")).toHaveLength(1));
    const thread = q("review.viewer.thread")[0]!;
    fireEvent.pointerDown(thread);
    press("r");
    await waitFor(() => expect(field()).toBeDefined());
    typeInto("Because it is needed");
    fireEvent.keyDown(field(), { key: "Enter", ctrlKey: true });
    await waitFor(() => expect(writeCalls(calls)).toHaveLength(1));
    expect(writeCalls(calls)[0]).toMatchObject({ method: "POST", path: `${prPath}/threads/t-live/replies`, body: { body: "Because it is needed" } });
    fireEvent.pointerDown(thread);
    press("X");
    await waitFor(() => expect(writeCalls(calls)).toHaveLength(2));
    expect(writeCalls(calls)[1]).toMatchObject({ method: "PUT", path: `${prPath}/threads/t-live/resolved`, body: { resolved: true } });
  });

  it("drafts show in the diff with Edit and Delete; e edits the focused one", async () => {
    const draft: Draft = {
      id: 5,
      prKey: KEY,
      subject: "line",
      path: "docs/readme.md",
      side: "right",
      line: 2,
      body: "Check this",
      origin: "human",
      headSha: "head111",
      state: "draft",
      stale: false,
      createdAt: iso(0),
      updatedAt: iso(0),
    };
    const { calls } = renderReview({ drafts: [draft] });
    await loaded();
    await waitFor(() => expect(q("review.viewer.draft")).toHaveLength(1));
    expect(q("review.viewer.draft")[0]!.textContent).toContain("Check this");
    fireEvent.pointerDown(q("review.viewer.draft")[0]!);
    press("e");
    await waitFor(() => expect(q("review.viewer.draft.composer.input.field")).toHaveLength(1));
    expect((q("review.viewer.draft.composer.input.field")[0] as HTMLTextAreaElement).value).toBe("Check this");
    fireEvent.keyDown(q("review.viewer.draft.composer.input.field")[0]!, { key: "Escape" });
    await waitFor(() => expect(q("review.viewer.draft.footer.delete")).toHaveLength(1));
    fireEvent.click(q("review.viewer.draft.footer.delete")[0]!);
    await waitFor(() => expect(calls.some((c) => c.method === "DELETE" && c.path === `${prPath}/drafts/5`)).toBe(true));
  });
});

describe("rule 85: later-milestone UI is shown disabled", () => {
  // M3 enabled approve, request changes, merge, more and the draft tray (see WriteReview.test.tsx).
  it("the AI chips stay disabled and the write actions are on", async () => {
    renderReview();
    await loaded();
    // Risk is live since M6: the chip reads the tier.
    expect(q("review.header.risk")[0]).toHaveTextContent("Low risk");
    // The AI chip is live since M5 (C4): with no run it says so.
    expect(q("review.header.ai-status")[0]?.hasAttribute("data-disabled")).toBe(false);
    expect(q("review.header.ai-status")[0]).toHaveTextContent("AI review · not started");
    // The fixture's viewer wrote the PR, so only approve and request changes are off, with the reason.
    for (const prr of ["review.header.action.approve", "review.header.action.request-changes"]) {
      expect(q(prr)[0], prr).toBeDisabled();
      expect(q(prr)[0]!.getAttribute("title")).toMatch(/own pull request/);
    }
    for (const prr of ["review.header.action.merge", "review.header.action.more", "review.drafts.submit"]) {
      expect(q(prr)[0], prr).toBeEnabled();
    }
    expect(q("review.drafts.title")[0]?.textContent).toBe("Drafts 0");
  });
});

describe("Bitbucket (M4 step 12)", () => {
  const bbCaps = {
    viewedFiles: false, pendingReview: false, suggestions: false, labels: false, reactions: false, tasks: true,
    reopen: false, fileComments: false, crossRepoSearch: false, autoMerge: false, updateBranch: false,
    prCommentReplies: true, mergeQueue: false, atomicReview: false,
  };
  const bb = (over: Partial<PrDetail> = {}): Partial<PrDetail> => ({
    summary: { ...PR, ref: { ...PR.ref, forge: "bitbucket" } },
    caps: bbCaps,
    threads: [],
    ...over,
  });
  const lazyFile = (path: string, over: Partial<FileDiff> = {}) => file(path, { patch: undefined, lazy: true, ...over });
  const four = () => ["src/a.ts", "src/b.ts", "src/c.ts", "src/d.ts"].map((p) => lazyFile(p));

  it("fetches the shown file and the next two, the rest when shown", async () => {
    renderReview({ detail: bb(), files: four() });
    await loaded();
    await waitFor(() => expect(diffPaths()).toEqual(["src/a.ts", "src/b.ts", "src/c.ts"]));
    await waitFor(() => expect(patchCalls.slice().sort()).toEqual(["src/a.ts", "src/b.ts", "src/c.ts"]));
    expect(patchCalls).not.toContain("src/d.ts");
    expect(q("review.viewer.diff.fake.file")[0]?.textContent).toContain("lazy src/a.ts");
    fireEvent.click(q("review.files.file")[3]!);
    await waitFor(() => expect(patchCalls).toContain("src/d.ts"));
    await waitFor(() => expect(diffPaths()).toContain("src/d.ts"));
  });

  it("shows a skeleton until the patch arrives, then the diff", async () => {
    renderReview({ detail: bb(), files: four() });
    await loaded();
    await waitFor(() => expect(q("review.viewer.patch-loading").length + q("review.viewer.diff.fake").length).toBeGreaterThan(0));
    await waitFor(() => expect(diffPaths()).toContain("src/a.ts"));
    expect(q("review.viewer.notice")).toHaveLength(0);
  });

  it("a 422 diffTooLarge shows the notice with Open on Bitbucket (the PR url)", async () => {
    renderReview({
      detail: bb(),
      files: four(),
      patchAnswer: (p) => (p === "src/a.ts" ? { status: 422, body: { code: "diffTooLarge", message: "Diff too large to show here" } } : undefined),
    });
    await loaded();
    await waitFor(() => expect(q("review.viewer.notice.title")[0]?.textContent).toBe("Diff too large to show here"));
    const link = q("review.viewer.notice.action")[0] as HTMLAnchorElement;
    expect(link.textContent).toContain("Open on Bitbucket");
    expect(link.getAttribute("href")).toBe(PR.url);
  });

  it("a failed patch fetch offers Retry", async () => {
    let fail = true;
    renderReview({ detail: bb(), files: four(), patchAnswer: (p) => (fail && p === "src/a.ts" ? { status: 500, body: { message: "boom" } } : undefined) });
    await loaded();
    await waitFor(() => expect(q("review.viewer.patch-error")).toHaveLength(1));
    fail = false;
    fireEvent.click(q("review.viewer.patch-error.action")[0]!);
    await waitFor(() => expect(diffPaths()).toContain("src/a.ts"));
  });

  it("continuous scroll lists a lazy file whose diff is too large as a per-file notice with the PR url", async () => {
    renderReview({
      detail: bb(),
      settings: { diffContinuous: true },
      files: [lazyFile("src/a.ts", { tooLarge: true }), lazyFile("src/b.ts")],
    });
    await loaded();
    await waitFor(() => expect(lastDiff().continuous).toBe(true));
    const byPath = new Map(lastDiff().files.map((f) => [f.path, f]));
    expect(byPath.get("src/a.ts")?.notice).toEqual({ text: "Diff too large to show here", href: PR.url, forgeName: "Bitbucket" });
    expect(patchCalls).not.toContain("src/a.ts");
  });

  it("local viewed says it is saved in prr only, and a dismissed file says changed since viewed", async () => {
    renderReview({ detail: bb(), files: [file("src/a.ts", { viewed: "dismissed" }), file("src/b.ts")] });
    await loaded();
    await waitFor(() => expect(treeFiles()).toHaveLength(2));
    expect(q("review.files.file.viewed")[0]?.getAttribute("title")).toBe("Saved in prr only");
    expect(q("review.files.file.note")[0]?.getAttribute("title")).toBe("changed since viewed");
    expect(q("review.viewer.file-header.dismissed")[0]?.textContent).toBe("changed since viewed");
  });

  it("GitHub keeps no viewed tooltip", async () => {
    renderReview();
    await loaded();
    await waitFor(() => expect(treeFiles().length).toBeGreaterThan(0));
    expect(q("review.files.file.viewed")[0]?.getAttribute("title")).toBeNull();
  });

  it("hides Comment on file without caps.fileComments", async () => {
    renderReview({ detail: bb(), files: [file("src/a.ts")] });
    await loaded();
    await waitFor(() => expect(diffCalls.length).toBeGreaterThan(0));
    expect(q("review.file.action.comment")).toHaveLength(0);
    press("C");
    expect(q("review.composer")).toHaveLength(0);
  });

  it("the since-my-review range fetches the two-commit patch with from=<reviewed head>", async () => {
    const { calls } = renderReview({ detail: bb({ myLastReviewSha: "old2222" }), files: [lazyFile("src/a.ts")] });
    await loaded();
    await waitFor(() => expect(patchCalls).toContain("src/a.ts"));
    const patchPaths = () => calls.filter((c) => c.path.includes("/files/patch")).map((c) => c.path);
    expect(patchPaths().every((p) => !p.includes("from="))).toBe(true);
    press("i");
    await waitFor(() => expect(patchPaths().some((p) => p.includes("from=old2222"))).toBe(true));
    expect(patchPaths().find((p) => p.includes("from="))).toContain("path=src%2Fa.ts");
  });

  it("the more menu says Bitbucket and offers no reopen without caps.reopen", async () => {
    renderReview({ detail: bb({ summary: { ...PR, state: "closed", ref: { ...PR.ref, forge: "bitbucket" } } }), files: [file("src/a.ts")] });
    await loaded();
    fireEvent.click(q("review.header.action.more")[0]!);
    await waitFor(() => expect(q("review.header.more.menu")).toHaveLength(1));
    expect(q("review.header.more.menu.state")).toHaveLength(0);
    expect(q("review.header.more.menu.github")[0]?.textContent).toContain("Open on Bitbucket");
  });
});

describe("Tasks (M4 step 16)", () => {
  const bbCaps = {
    viewedFiles: false, pendingReview: false, suggestions: false, labels: false, reactions: false, tasks: true,
    reopen: false, fileComments: false, crossRepoSearch: false, autoMerge: false, updateBranch: false,
    prCommentReplies: true, mergeQueue: false, atomicReview: false,
  };
  const person = (login: string) => ({ login, isBot: false, avatarUrl: null });
  const tasks = [
    { id: "1", body: "Round annual plans per day", state: "open" as const, author: person("octo"), createdAt: iso(3_000_000), commentId: "c1" },
    { id: "2", body: "Add a renewal-day test", state: "open" as const, author: person("octo"), createdAt: iso(2_000_000) },
    { id: "3", body: "Rebase on main", state: "resolved" as const, author: person("octo"), createdAt: iso(9_000_000), resolvedBy: person("octo"), resolvedAt: iso(1_000_000) },
  ];
  const bb = (over: Partial<PrDetail> = {}): Partial<PrDetail> => ({
    summary: { ...PR, ref: { ...PR.ref, forge: "bitbucket" } },
    caps: bbCaps,
    threads: [],
    tasks,
    taskCount: 2,
    ...over,
  });
  const tasksPath = `/pr/${encodeURIComponent(KEY)}?tab=tasks`;

  it("adds a fifth Tasks tab with the open count as badge", async () => {
    renderReview({ detail: bb(), files: [file("src/a.ts")] });
    await loaded();
    expect(q("review.tabs.tab").map((t) => t.getAttribute("data-tab"))).toEqual(["overview", "files", "conversation", "checks", "tasks"]);
    const badge = tabEl("Tasks").querySelector('[data-prr="review.tabs.tab.count"]')!;
    expect(badge.textContent).toBe("2");
    expect(badge.getAttribute("data-tone")).toBe("warn");
    expect(tabEl("Tasks").querySelector('[data-prr="review.tabs.tab.key"]')?.textContent).toBe("5");
  });

  it("has no badge at zero open tasks", async () => {
    renderReview({ detail: bb({ tasks: [], taskCount: 0 }), files: [file("src/a.ts")] });
    await loaded();
    expect(tabEl("Tasks").querySelector('[data-prr="review.tabs.tab.count"]')).toBeNull();
  });

  it("5 opens the tab and lists the tasks", async () => {
    renderReview({ detail: bb(), files: [file("src/a.ts")] });
    await loaded();
    press("5");
    await waitFor(() => expect(currentTab()).toBe("tasks"));
    expect(q("review.tasks.item")).toHaveLength(3);
    expect(q("review.tasks.header.open")[0]?.textContent).toBe("2 open");
  });

  it("g t opens the new-task form on the Tasks tab, on the PR when no comment is focused", async () => {
    renderReview({ detail: bb(), files: [file("src/a.ts")] });
    await loaded();
    press("g");
    press("t");
    await waitFor(() => expect(currentTab()).toBe("tasks"));
    await waitFor(() => expect(q("review.tasks.composer")).toHaveLength(1));
    expect(q("review.tasks.composer.header.kind")[0]?.textContent).toBe("On the PR");
  });

  it("Create task on a PR comment opens the form linked to that comment", async () => {
    renderReview({ detail: bb({ comments: [comment("c1", "Looks good overall", 3_000_000)] }), path: `/pr/${encodeURIComponent(KEY)}?tab=conversation`, files: [file("src/a.ts")] });
    await loaded();
    fireEvent.click(q("review.conversation.comment.actions.task")[0]!);
    await waitFor(() => expect(currentTab()).toBe("tasks"));
    await waitFor(() => expect(q("review.tasks.composer.header.kind")[0]?.textContent).toBe("On comment"));
    expect(q("review.tasks.composer.context.text")[0]?.textContent).toContain("“Looks good overall”");
  });

  it("the header warns with the open task count, and not at zero", async () => {
    renderReview({ detail: bb(), files: [file("src/a.ts")] });
    await loaded();
    expect(q("review.header.mergeable.warn")[0]?.textContent).toBe("2 open tasks");
    cleanup();
    renderReview({ detail: bb({ tasks: [], taskCount: 0 }), files: [file("src/a.ts")] });
    await loaded();
    expect(q("review.header.mergeable.warn")).toHaveLength(0);
  });

  it("a comment shows a task chip and its linked tasks; Go to task opens the Tasks tab, the checkbox resolves", async () => {
    const { calls } = renderReview({
      detail: bb({ comments: [comment("c1", "Looks good overall", 3_000_000)] }),
      path: `/pr/${encodeURIComponent(KEY)}?tab=conversation`,
      files: [file("src/a.ts")],
    });
    await loaded();
    expect(q("review.conversation.event.tasks")[0]?.textContent).toBe("1 task");
    const item = q("review.conversation.comment.tasks.item")[0]!;
    expect(item.textContent).toContain("Round annual plans per day");
    fireEvent.click(q("review.conversation.comment.tasks.item.check")[0]!);
    await waitFor(() => expect(calls.some((c) => c.method === "PATCH" && c.path.endsWith("/tasks/1"))).toBe(true));
    fireEvent.click(q("review.conversation.comment.tasks.item.link")[0]!);
    await waitFor(() => expect(currentTab()).toBe("tasks"));
  });

  it("the Conversation timeline shows task events (created, resolved)", async () => {
    renderReview({ detail: bb(), path: `/pr/${encodeURIComponent(KEY)}?tab=conversation`, files: [file("src/a.ts")] });
    await loaded();
    const events = q("review.conversation.event.text").map((e) => e.textContent);
    expect(events.filter((t) => t === "created task")).toHaveLength(3);
    expect(events.filter((t) => t === "resolved task")).toHaveLength(1);
    expect(q("review.conversation.event.task").map((e) => e.textContent)).toContain("“Rebase on main”");
    expect(q("review.conversation.event.kind").map((e) => e.textContent).sort()).toEqual(["On comment", "On the PR", "On the PR"]);
  });

  it("on GitHub g then t still reaches the file filter, and the hint bar has no task hints on ?tab=tasks", async () => {
    renderReview({ path: tasksPath });
    await loaded();
    await waitFor(() => expect(treeFiles().length).toBeGreaterThan(0));
    const labels = () => q("app.hintbar.item.label").map((e) => e.textContent);
    expect(labels()).not.toContain("new task");
    expect(labels()).not.toContain("resolve or reopen");
    press("g");
    press("t");
    await waitFor(() => expect(document.activeElement?.getAttribute("data-prr-focus")).toBe("file-filter"));
    expect(q("review.tasks.composer")).toHaveLength(0);
  });

  it("on Bitbucket the Tasks tab shows the task hints in the hint bar", async () => {
    renderReview({ detail: bb(), path: tasksPath, files: [file("src/a.ts")] });
    await loaded();
    await waitFor(() => expect(q("app.hintbar.item.label").map((e) => e.textContent)).toContain("new task"));
  });

  it("on GitHub there is no Tasks tab, no key, no Create task and the URL falls back to Files", async () => {
    renderReview({ path: tasksPath, files: [file("src/a.ts")] });
    await loaded();
    expect(q("review.tabs.tab").map((t) => t.getAttribute("data-tab"))).toEqual(["overview", "files", "conversation", "checks"]);
    expect(currentTab()).toBe("files");
    press("5");
    press("g");
    press("t");
    expect(currentTab()).toBe("files");
    expect(q("review.tasks")).toHaveLength(0);
    press("3");
    await waitFor(() => expect(currentTab()).toBe("conversation"));
    expect(q("review.conversation.comment.actions.task")).toHaveLength(0);
  });
});

describe("Tags (M4 step 17)", () => {
  const withLabels = { summary: { ...PR, labels: [{ name: "auth", color: "0e8a16" }, { name: "bug", color: "d73a4a" }] }, localTags: ["urgent"] };

  it("the header has a tag row: tags, + Tag and, on GitHub, the native labels", async () => {
    renderReview({ detail: withLabels, files: [file("src/a.ts")] });
    await loaded();
    expect(q("review.header.tag-row")).toHaveLength(1);
    expect(q("review.header.tag-row.tag").map((t) => t.textContent)).toEqual(["#urgent"]);
    expect(q("review.header.tag-row.add")[0]).toHaveTextContent("+ Tag");
    expect(q("review.header.tag-row.label-chip").map((t) => t.textContent)).toEqual(["auth", "bug"]);
  });

  it("a Bitbucket PR shows no labels in the tag row", async () => {
    renderReview({ detail: { ...withLabels, summary: { ...withLabels.summary, ref: { ...PR.ref, forge: "bitbucket" } } }, files: [file("src/a.ts")] });
    await loaded();
    expect(q("review.header.tag-row.tag")).toHaveLength(1);
    expect(q("review.header.tag-row.label-chip")).toHaveLength(0);
  });

  it("+ Tag opens the popover; a toggle is saved at once", async () => {
    const { calls } = renderReview({ detail: withLabels, files: [file("src/a.ts")] });
    await loaded();
    fireEvent.click(q("review.header.tag-row.add")[0]!);
    const dialog = await screen.findByRole("dialog", { name: `Tags for ${PR.repo} #7` });
    expect(dialog).toBeInTheDocument();
    fireEvent.change(within(dialog).getByLabelText("Find or create a tag"), { target: { value: "hotfix" } });
    fireEvent.keyDown(within(dialog).getByLabelText("Find or create a tag"), { key: "Enter" });
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path.endsWith("/tags"))).toBe(true));
    expect(calls.find((c) => c.method === "PUT" && c.path.endsWith("/tags"))?.body).toEqual({ tags: ["urgent", "hotfix"] });
  });

  it.each(["files", "overview", "conversation", "checks"])("l opens the tag popover on the %s tab", async (tab) => {
    renderReview({ path: `/pr/${encodeURIComponent(KEY)}?tab=${tab}`, detail: withLabels, files: [file("src/a.ts")] });
    await loaded();
    press("l");
    expect(await screen.findByRole("dialog", { name: `Tags for ${PR.repo} #7` })).toBeInTheDocument();
  });
});

describe("checkout mode (M8)", () => {
  const chip = () => document.querySelector<HTMLElement>('[data-prr="review.header.mode"]');
  const banner = () => document.querySelector<HTMLElement>('[data-prr="review.checkout-banner"]');
  const dismissKey = `prr.checkoutBanner.dismissed:${KEY}`;
  beforeEach(() => window.localStorage.clear());

  it("chip says API only with the reason as tooltip", async () => {
    renderReview();
    await loaded();
    await waitFor(() => expect(chip()?.title).toBe("API only: no local checkout set for acme/web"));
    expect(chip()?.textContent).toBe("API only");
  });

  it("chip says Checkout, with (sparse) in the tooltip", async () => {
    renderReview({ checkout: { mode: "checkout", reason: null, sparse: true, path: "/home/me/web" } });
    await loaded();
    await waitFor(() => expect(chip()?.textContent).toBe("Checkout"));
    expect(chip()?.title).toBe("Checkout: AI reads code around the change in a worktree (sparse)");
  });

  it("banner shows the reason, Dismiss hides it and persists per PR", async () => {
    const first = renderReview();
    await loaded();
    await waitFor(() => expect(banner()).not.toBeNull());
    expect(banner()?.textContent).toContain("Reading from the API only");
    expect(banner()?.textContent).toContain("No local checkout set for acme/web. Whole-file context and project tools are off.");
    expect(within(banner()!).getByRole("link", { name: "Set up checkout" })).toHaveAttribute("href", "/settings/repos");
    fireEvent.click(within(banner()!).getByRole("button", { name: "Dismiss for this PR" }));
    expect(banner()).toBeNull();
    expect(window.localStorage.getItem(dismissKey)).not.toBeNull();
    first.utils.unmount();
    // A reload of the same PR keeps it hidden; another PR is not affected.
    renderReview();
    await loaded();
    await waitFor(() => expect(chip()?.title).toContain("API only"));
    expect(banner()).toBeNull();
    expect(window.localStorage.getItem("prr.checkoutBanner.dismissed:other")).toBeNull();
  });

  it("no banner in checkout mode", async () => {
    renderReview({ checkout: { mode: "checkout", reason: null, sparse: false, path: "/home/me/web" } });
    await loaded();
    await waitFor(() => expect(chip()?.textContent).toBe("Checkout"));
    expect(banner()).toBeNull();
  });
});

describe("hooks", () => {
  it.each(["files", "overview", "conversation", "checks"])("every element of the %s tab carries a data-prr hook", async (tab) => {
    const { utils } = renderReview({ path: `/pr/${encodeURIComponent(KEY)}?tab=${tab}`, detail: { myLastReviewSha: "old2222" } });
    await loaded();
    await waitFor(() => expect(q("review.body").length).toBe(1));
    if (tab === "files") await waitFor(() => expect(treeFiles()).toHaveLength(4));
    const screenEl = within(utils.container).getAllByText("Add retry to the sync worker")[0]!.closest('[data-screen="review"]') ?? utils.container;
    expectAllHooked(screenEl);
  });
});
