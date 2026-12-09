import { QueryClient } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useImperativeHandle, type Ref } from "react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { LiveStore } from "../../api/events";
import { App } from "../../App";
import type { DiffViewHandle, DiffViewProps } from "../../diff/DiffView";
import type { Check } from "../../generated/Check";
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
vi.mock("../../diff/DiffView", () => ({
  DiffView: (props: DiffViewProps & { ref?: Ref<DiffViewHandle> }) => {
    diffCalls.push({ props });
    useImperativeHandle(props.ref, () => ({
      scrollToHunk: (i: number) => void scrolled.push(`hunk:${i}`),
      scrollToFile: (p: string) => void scrolled.push(`file:${p}`),
      hunkCount: () => 2,
    }));
    return (
      <div data-prr="review.viewer.diff.fake" data-layout={props.layout} data-continuous={String(props.continuous)}>
        {props.files.map((f) => (
          <pre key={f.path} data-prr="review.viewer.diff.fake.file" data-path={f.path}>
            {f.patch}
          </pre>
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
const comment = (id: string, body: string, ago: number) => ({
  id,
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
  /** The file-content route answers "binary". */
  fileBinary?: boolean;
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
      } else if (method === "PUT" && path === `${prPath}/viewed`) {
        const b = body as { path: string; viewed: boolean };
        fileList = fileList.map((f) => (f.path === b.path ? { ...f, viewed: b.viewed ? "viewed" : "unviewed" } : f));
        data = { path: b.path, viewed: b.viewed ? "viewed" : "unviewed" };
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
});

afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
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

  it("later keys stay inert (n, c, a, r, Shift+S, ...)", async () => {
    const { calls, router } = renderReview();
    await loaded();
    await waitFor(() => expect(treeFiles()).toHaveLength(4));
    const before = calls.length;
    for (const k of ["n", "c", "a", "r", "d", "e", "S", "A", "R", "M", "N", "C", "X"]) press(k);
    expect(calls.length).toBe(before);
    expect(currentTab()).toBe("files");
    expect(router.state.location.pathname).toContain("/pr/");
  });
});

describe("rule 85: later-milestone UI is shown disabled", () => {
  it("approve, request changes, merge, more and the draft actions are disabled", async () => {
    renderReview();
    await loaded();
    for (const prr of [
      "review.header.action.approve",
      "review.header.action.request-changes",
      "review.header.action.merge",
      "review.header.action.more",
      "review.drafts.discard",
      "review.drafts.submit",
    ]) {
      const el = q(prr)[0];
      expect(el, prr).toBeDefined();
      expect(el, prr).toBeDisabled();
      expect(el!.getAttribute("title")).toBe("Comes in a later version");
    }
    expect(q("review.drafts.title")[0]?.textContent).toBe("Drafts 0");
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
