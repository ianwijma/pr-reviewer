import { describe, expect, it } from "vitest";
import type { Check } from "../../generated/Check";
import type { FileDiff } from "../../generated/FileDiff";
import type { Thread } from "../../generated/Thread";
import {
  applyPatches,
  commentTree,
  concernJumpTarget,
  toggleKey,
  filesUrl,
  lazyWanted,
  needsPatch,
  checkSummary,
  ciHeadline,
  duration,
  fileNotice,
  folderGroups,
  guidedOrder,
  treeGroups,
  mergeLine,
  nextUnviewed,
  openTasks,
  outdatedThreads,
  inlineThreads,
  prepareFiles,
  quoteText,
  reviewTabs,
  sortChecks,
  stepFile,
  taskComment,
  testEvidence,
  timeline,
  visibleFiles,
} from "./model";

const file = (path: string, over: Partial<FileDiff> = {}): FileDiff => ({
  path,
  status: "modified",
  additions: 1,
  deletions: 0,
  patch: "@@ -1 +1,2 @@\n a\n+b\n",
  binary: false,
  truncated: false,
  isTest: false,
  viewed: "unviewed",
  lazy: false,
  tooLarge: false,
  ...over,
});

const check = (name: string, state: Check["state"], over: Partial<Check> = {}): Check => ({
  name,
  kind: "checkRun",
  state,
  required: false,
  ...over,
});

describe("files", () => {
  it("groups by folder and sorts by name", () => {
    const prepared = prepareFiles([file("src/b.ts"), file("README.md"), file("src/a.ts"), file("docs/x.md")], false);
    expect(folderGroups(prepared).map((g) => [g.dir, g.files.map((f) => f.file.path)])).toEqual([
      ["", ["README.md"]],
      ["docs", ["docs/x.md"]],
      ["src", ["src/a.ts", "src/b.ts"]],
    ]);
  });

  it("noise and whitespace-only files form the hidden group", () => {
    const ws = file("ws.ts", { patch: "@@ -1 +1 @@\n-a  b\n+a b\n" });
    const prepared = prepareFiles([file("a.ts"), file("pnpm-lock.yaml", { noise: "lockfile" }), ws], true);
    expect(prepared.map((p) => p.noise)).toEqual([false, true, true]);
    expect(prepared[2]?.wsOnly).toBe(true);
    expect(visibleFiles(prepared, true).map((p) => p.file.path)).toEqual(["a.ts"]);
    expect(visibleFiles(prepared, false)).toHaveLength(3);
  });

  it("whitespace is only transformed while hidden", () => {
    const ws = file("ws.ts", { patch: "@@ -1 +1 @@\n-a  b\n+a b\n" });
    expect(prepareFiles([ws], false)[0]?.wsOnly).toBe(false);
  });

  it("explains files without a diff", () => {
    expect(fileNotice(file("a.png", { binary: true, patch: undefined }))).toBe("binary");
    expect(fileNotice(file("big.ts", { patch: undefined, truncated: true }))).toBe("tooLarge");
    expect(fileNotice(file("mode.sh", { patch: undefined, additions: 0, deletions: 0 }))).toBe("noContent");
    expect(fileNotice(file("a.ts"))).toBeNull();
  });

  it("v jumps to the next unviewed file and wraps", () => {
    const order = [file("a", { viewed: "viewed" }), file("b"), file("c", { viewed: "viewed" }), file("d")];
    expect(nextUnviewed(order, "b")).toBe("d");
    expect(nextUnviewed(order, "d")).toBe("b");
    expect(nextUnviewed([file("a", { viewed: "viewed" }), file("b", { viewed: "viewed" })], "a")).toBeUndefined();
  });

  it("stepFile clamps at both ends", () => {
    const order = [file("a"), file("b")];
    expect(stepFile(order, "a", -1)).toBe("a");
    expect(stepFile(order, "b", 1)).toBe("b");
    expect(stepFile(order, undefined, 1)).toBe("a");
    expect(stepFile([], "a", 1)).toBeUndefined();
  });
});

describe("checks", () => {
  it("fail, then pending, then pass, by name", () => {
    const sorted = sortChecks([check("z", "pass"), check("b", "pending"), check("a", "fail"), check("c", "pass"), check("d", "fail")]);
    expect(sorted.map((c) => c.name)).toEqual(["a", "d", "b", "c", "z"]);
  });

  it("summarises required checks and the header chip", () => {
    const checks = [check("a", "fail", { required: true }), check("b", "pass"), check("c", "pending", { required: true })];
    expect(checkSummary(checks)).toMatchObject({ total: 3, failed: 1, pending: 1, passed: 1, required: 2, requiredFailed: 1 });
    expect(ciHeadline(checks)).toMatchObject({ cls: "fail", text: "1 failing" });
    expect(ciHeadline([])).toMatchObject({ cls: "none" });
    expect(ciHeadline([check("a", "pass")])).toMatchObject({ cls: "pass", text: "1 checks" });
  });

  it("formats durations", () => {
    expect(duration({ startedAt: "2026-01-01T00:00:00Z", completedAt: "2026-01-01T00:02:41Z" })).toBe("2m 41s");
    expect(duration({ startedAt: "2026-01-01T00:00:00Z", completedAt: "2026-01-01T00:00:05Z" })).toBe("0m 05s");
    expect(duration({ startedAt: "2026-01-01T00:00:00Z" })).toBe("—");
  });
});

describe("evidence and threads", () => {
  it("flags a source change without tests as a gap", () => {
    expect(testEvidence([file("a.ts")]).gap).toBe(true);
    expect(testEvidence([file("a.ts"), file("a.test.ts", { isTest: true })]).gap).toBe(false);
    expect(testEvidence([file("pnpm-lock.yaml", { noise: "lockfile" })]).gap).toBe(false);
  });

  it("outdated threads have no inline line", () => {
    const t = (id: string, over: Partial<Thread>): Thread => ({ id, path: "a.ts", side: "right", outdated: false, resolved: false, comments: [], ...over }) as Thread;
    const threads = [t("1", { line: 3 }), t("2", { outdated: true, originalLine: 9 }), t("3", { line: undefined }), t("4", { path: "b.ts", outdated: true })];
    expect(outdatedThreads(threads, "a.ts").map((x) => x.id)).toEqual(["2", "3"]);
    expect(inlineThreads(threads, "a.ts").map((x) => x.id)).toEqual(["1"]);
  });
});

describe("mergeLine", () => {
  it("names the blocking reason", () => {
    expect(mergeLine({ mergeable: "conflicting", mergeState: "dirty", reviewDecision: undefined })).toBe("Has conflicts");
    expect(mergeLine({ mergeable: "mergeable", mergeState: "blocked", reviewDecision: "reviewRequired" })).toBe("Mergeable · needs approval");
  });
});

describe("lazy diffs", () => {
  const lazy = (path: string, over: Partial<FileDiff> = {}) => file(path, { lazy: true, patch: undefined, ...over });

  it("a lazy file without a patch has no notice yet; a refused one is too large", () => {
    expect(fileNotice(lazy("a.ts"))).toBeNull();
    expect(needsPatch(lazy("a.ts"))).toBe(true);
    expect(fileNotice(lazy("a.ts", { tooLarge: true }))).toBe("tooLarge");
    expect(needsPatch(lazy("a.ts", { tooLarge: true }))).toBe(false);
    expect(needsPatch(lazy("a.png", { binary: true }))).toBe(false);
    expect(needsPatch(file("a.ts"))).toBe(false);
  });

  it("wants the current lazy file and the next two", () => {
    const order = ["a", "b", "c", "d", "e"].map((p) => lazy(p));
    expect(lazyWanted(order, "b")).toEqual(["b", "c", "d"]);
    expect(lazyWanted(order, undefined)).toEqual(["a", "b", "c"]);
    expect(lazyWanted([lazy("a"), file("b"), lazy("c"), lazy("d")], "a")).toEqual(["a", "c"]);
  });

  it("applyPatches fills a patch or marks the file too large, and leaves other files alone", () => {
    const files = [lazy("a"), lazy("b"), file("c")];
    const out = applyPatches(
      files,
      new Map([
        ["a", { kind: "ok" as const, file: file("a", { patch: "@@ -1 +1 @@\n-x\n+y\n" }) }],
        ["b", { kind: "tooLarge" as const }],
        ["c", { kind: "tooLarge" as const }],
      ]),
    );
    expect(out[0]?.patch).toContain("+y");
    expect(out[1]?.tooLarge).toBe(true);
    expect(out[2]).toBe(files[2]);
    expect(applyPatches(files, new Map())).toBe(files);
  });

  it("Open on forge goes to the GitHub files page or the Bitbucket PR page", () => {
    const d = (forge: "github" | "bitbucket") => ({ url: "https://x/pr/1", summary: { ref: { forge } } }) as never;
    expect(filesUrl(d("github"))).toBe("https://x/pr/1/files");
    expect(filesUrl(d("bitbucket"))).toBe("https://x/pr/1");
  });
});

describe("commentTree", () => {
  const c = (id: string, parentId?: string, at = 0) =>
    ({ id, parentId, createdAt: new Date(at).toISOString() }) as never;

  it("nests replies under their parent, in time order, and flattens deeper chains to the root", () => {
    const tree = commentTree([c("1"), c("3", "2", 3), c("2", "1", 2), c("4")]);
    expect(tree.map((n) => n.comment.id)).toEqual(["1", "4"]);
    expect(tree[0]?.replies.map((r) => r.id)).toEqual(["2", "3"]);
  });

  it("keeps a reply whose parent is missing as a root", () => {
    expect(commentTree([c("2", "gone")]).map((n) => n.comment.id)).toEqual(["2"]);
  });
});

describe("tasks", () => {
  const who = (login: string) => ({ login, isBot: false, avatarUrl: null });
  const t = (id: string, over: Record<string, unknown> = {}) =>
    ({ id, body: `task ${id}`, state: "open", author: who("ann"), createdAt: "2026-01-02T00:00:00Z", ...over }) as never;
  const detail = (tasks: unknown[]) =>
    ({
      summary: { createdAt: "2026-01-01T00:00:00Z", author: who("ann") },
      body: "",
      commits: [],
      reviews: [],
      comments: [],
      threads: [],
      tasks,
    }) as never;

  it("shows the Tasks tab only where the forge has tasks", () => {
    expect(reviewTabs({ tasks: true })).toEqual(["overview", "files", "conversation", "checks", "tasks"]);
    expect(reviewTabs({ tasks: false })).toEqual(["overview", "files", "conversation", "checks"]);
  });

  it("puts a created event for every task and a resolved event for resolved ones into the timeline", () => {
    const items = timeline(
      detail([
        t("1"),
        t("2", { state: "resolved", resolvedBy: who("bob"), resolvedAt: "2026-01-03T00:00:00Z", createdAt: "2026-01-01T12:00:00Z" }),
      ]),
    ).flatMap((i) => (i.kind === "task" ? [`${i.action}:${i.task.id}:${i.author}`] : []));
    expect(items).toEqual(["created:2:ann", "created:1:ann", "resolved:2:bob"]);
  });

  it("leaves a task that is not saved yet out of the timeline", () => {
    expect(timeline(detail([t("tmp-1")])).some((i) => i.kind === "task")).toBe(false);
  });

  it("counts open tasks and finds the comment a task hangs on", () => {
    expect(openTasks([t("1"), t("2", { state: "resolved" })]).map((x) => x.id)).toEqual(["1"]);
    const c = { id: "c1", body: "Round per day,\n  not per month", hasDisclosure: false } as never;
    const d = {
      comments: [{ id: "p1" }],
      threads: [{ id: "th", path: "a/b.ts", line: 8, comments: [c] }],
    } as never;
    expect(taskComment(d, "c1")).toMatchObject({ where: "a/b.ts:8", threadId: "th" });
    expect(taskComment(d, "p1")).toMatchObject({ comment: { id: "p1" } });
    expect(taskComment(d, "p1")?.where).toBeUndefined();
    expect(taskComment(d, "gone")).toBeUndefined();
    expect(quoteText(c)).toBe("“Round per day, not per month”");
  });
});

describe("concernJumpTarget and toggleKey", () => {
  const prep = (files: FileDiff[]) => prepareFiles(files, false);

  it("jumps to the first file of concern N in tree order", () => {
    const files = prep([file("a.ts"), file("b.ts"), file("c.ts")]);
    const cf = [["b.ts", "a.ts"], ["c.ts"], []];
    expect(concernJumpTarget(files, ["One", "Two", "Three"], cf, 0)).toBe("a.ts");
    expect(concernJumpTarget(files, ["One", "Two", "Three"], cf, 1)).toBe("c.ts");
  });

  it("falls back to the listed path when the file is hidden, and to undefined without files", () => {
    const files = prep([file("a.ts")]);
    expect(concernJumpTarget(files, ["One", "Two"], [["gone.ts"], []], 0)).toBe("gone.ts");
    expect(concernJumpTarget(files, ["One", "Two"], [["gone.ts"], []], 1)).toBeUndefined();
  });

  it("toggles a group key without mutating the old set", () => {
    const a = new Set<string>();
    const b = toggleKey(a, "src");
    expect([...b]).toEqual(["src"]);
    expect(a.size).toBe(0);
    expect(toggleKey(b, "src").size).toBe(0);
  });
});

describe("guidedOrder", () => {
  const prep = (files: FileDiff[]) => prepareFiles(files, false);
  const paths = (g: { files: { file: FileDiff }[] }) => g.files.map((f) => f.file.path);

  it("groups by concern in AI order, a file in several concerns goes in the first, the rest in Other", () => {
    const files = prep([file("a.ts"), file("b.ts"), file("c.ts"), file("d.ts")]);
    const groups = guidedOrder(files, ["One", "Two"], [["a.ts", "b.ts"], ["b.ts", "c.ts"]]);
    expect(groups.map((g) => [g.title, g.concern, paths(g)])).toEqual([
      ["One", 1, ["a.ts", "b.ts"]],
      ["Two", 2, ["c.ts"]],
      ["Other", undefined, ["d.ts"]],
    ]);
  });

  it("skips a concern without changed files but keeps the AI numbering", () => {
    const files = prep([file("b.ts")]);
    const groups = guidedOrder(files, ["One", "Two"], [["gone.ts"], ["b.ts"]]);
    expect(groups.map((g) => [g.concern, paths(g)])).toEqual([[2, ["b.ts"]]]);
  });

  it("orders layers: schema, source, routes, UI, config and docs", () => {
    const files = prep([
      file("README.md"),
      file("web/src/Panel.tsx"),
      file("server/routes/users.ts"),
      file("server/users.ts"),
      file("db/migrations/001_users.sql"),
    ]);
    const [g] = guidedOrder(files, ["All"], [files.map((f) => f.file.path)]);
    expect(g && paths(g)).toEqual([
      "db/migrations/001_users.sql",
      "server/users.ts",
      "server/routes/users.ts",
      "web/src/Panel.tsx",
      "README.md",
    ]);
  });

  it("puts a test right after its source and unmatched tests at the group end", () => {
    const files = prep([
      file("src/a.ts"),
      file("src/b.ts"),
      file("src/a.test.ts", { isTest: true }),
      file("e2e/login.spec.ts", { isTest: true }),
      file("src/b_test.ts", { isTest: true }),
    ]);
    const [g] = guidedOrder(files, ["All"], [files.map((f) => f.file.path)]);
    expect(g && paths(g)).toEqual(["src/a.ts", "src/a.test.ts", "src/b.ts", "src/b_test.ts", "e2e/login.spec.ts"]);
  });

  it("keeps noise in a last group", () => {
    const files = prep([file("pnpm-lock.yaml", { noise: "lockfile" }), file("a.ts"), file("z.ts")]);
    const groups = guidedOrder(files, ["One"], [["a.ts"]]);
    expect(groups.map((g) => g.key)).toEqual(["concern-0", "other", "noise"]);
  });
});

describe("treeGroups", () => {
  it("falls back to folders without concern files", () => {
    const files = prepareFiles([file("src/a.ts"), file("b.ts")], false);
    expect(treeGroups(files, "concern", ["One"], []).map((g) => g.title)).toEqual(["(root)", "src"]);
    expect(treeGroups(files, "folder", ["One"], [["b.ts"]]).map((g) => g.title)).toEqual(["(root)", "src"]);
    expect(treeGroups(files, "concern", ["One"], [["b.ts"]]).map((g) => g.title)).toEqual(["One", "Other"]);
  });
});
