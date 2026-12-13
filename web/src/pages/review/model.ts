/** Pure logic of the review screen (no React): tree, noise, viewed, checks, evidence, timeline, labels. */
import { hideWhitespaceChanges } from "../../diff/whitespace";
import type { Check } from "../../generated/Check";
import type { Comment } from "../../generated/Comment";
import type { FileDiff } from "../../generated/FileDiff";
import type { FileStatus } from "../../generated/FileStatus";
import type { PrDetail } from "../../generated/PrDetail";
import type { Reviewer } from "../../generated/Reviewer";
import type { ReviewerState } from "../../generated/ReviewerState";
import type { Task } from "../../generated/Task";
import type { Thread } from "../../generated/Thread";
import { stripDisclosure } from "./compose";

export const REVIEW_TABS = ["overview", "files", "conversation", "checks", "tasks"] as const;
export type ReviewTab = (typeof REVIEW_TABS)[number];
/** Files is the default tab (B3: the plan's "main work area"). */
export const DEFAULT_TAB: ReviewTab = "files";

export const TAB_LABEL: Record<ReviewTab, string> = {
  overview: "Overview",
  files: "Files",
  conversation: "Conversation",
  checks: "Checks",
  tasks: "Tasks",
};

/** The tabs this PR shows: Tasks only where the forge has tasks (`caps.tasks`, decision 102). */
export const reviewTabs = (caps: Pick<PrDetail["caps"], "tasks">): ReviewTab[] =>
  REVIEW_TABS.filter((t) => t !== "tasks" || caps.tasks);

// ---- tasks (M4, spec 9) -------------------------------------------------------------------

export const openTasks = (tasks: Task[]): Task[] => tasks.filter((t) => t.state === "open");
export const resolvedTasks = (tasks: Task[]): Task[] => tasks.filter((t) => t.state !== "open");

/** Tasks hanging on any of these comments (a thread has several). */
export const tasksOnComments = (tasks: Task[], commentIds: string[]): Task[] =>
  tasks.filter((t) => t.commentId != null && commentIds.includes(t.commentId));

/** The comment a task hangs on, with where it sits. */
export interface TaskComment {
  comment: Comment;
  /** `path:line` of a file thread; absent for a PR-level comment. */
  where?: string;
  /** The thread the comment belongs to, when it is in one. */
  threadId?: string;
}

export function taskComment(d: Pick<PrDetail, "comments" | "threads">, commentId: string | undefined): TaskComment | undefined {
  if (!commentId) return undefined;
  const pr = d.comments.find((c) => c.id === commentId);
  if (pr) return { comment: pr };
  for (const t of d.threads) {
    const comment = t.comments.find((c) => c.id === commentId);
    if (comment) {
      const line = t.line ?? t.originalLine;
      return { comment, where: line != null ? `${t.path}:${line}` : t.path, threadId: t.id };
    }
  }
  return undefined;
}

/** One line of a comment for a quote: whitespace collapsed, the prr footer left out. */
export const quoteText = (c: Comment): string => `“${(c.hasDisclosure ? stripDisclosure(c.body) : c.body).replace(/\s+/g, " ").trim()}”`;

// ---- files --------------------------------------------------------------------------------

export const STATUS_LETTER: Record<FileStatus, string> = {
  added: "A",
  modified: "M",
  removed: "D",
  renamed: "R",
  copied: "C",
  changed: "M",
};

/** Class of the mockup's `.st` cell. */
export const STATUS_CLASS: Record<FileStatus, string> = {
  added: "a",
  modified: "m",
  removed: "d",
  renamed: "r",
  copied: "r",
  changed: "m",
};

export interface PreparedFile {
  file: FileDiff;
  /** The patch to render (whitespace changes removed while whitespace is hidden). */
  patch: string | undefined;
  /** Whitespace is hidden and nothing else changed in this file (B9). */
  wsOnly: boolean;
  /** Belongs to the collapsed noise group. */
  noise: boolean;
}

export function prepareFiles(files: FileDiff[], hideWhitespace: boolean): PreparedFile[] {
  return files.map((file) => {
    let patch = file.patch ?? undefined;
    let wsOnly = false;
    if (hideWhitespace && patch && !file.binary) {
      const r = hideWhitespaceChanges(patch);
      patch = r.patch;
      wsOnly = r.whitespaceOnly;
    }
    return { file, patch, wsOnly, noise: file.noise != null || wsOnly };
  });
}

/** Files shown in the tree and the diff: the noise group is out while `hideNoise` is on. */
export const visibleFiles = (prepared: PreparedFile[], hideNoise: boolean): PreparedFile[] =>
  hideNoise ? prepared.filter((p) => !p.noise) : prepared;

export function splitPath(path: string): { dir: string; base: string } {
  const i = path.lastIndexOf("/");
  return i < 0 ? { dir: "", base: path } : { dir: path.slice(0, i), base: path.slice(i + 1) };
}

export interface FolderGroup {
  dir: string;
  files: PreparedFile[];
}

/** Tree order: grouped by folder, folders and files in name order. */
export function folderGroups(files: PreparedFile[]): FolderGroup[] {
  const map = new Map<string, PreparedFile[]>();
  for (const f of files) {
    const { dir } = splitPath(f.file.path);
    map.set(dir, [...(map.get(dir) ?? []), f]);
  }
  return [...map.entries()]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([dir, list]) => ({
      dir,
      files: [...list].sort((x, y) => splitPath(x.file.path).base.localeCompare(splitPath(y.file.path).base)),
    }));
}

/** Case-insensitive path filter of the file tree ("Type to filter"). */
export const filterFiles = (files: PreparedFile[], query: string): PreparedFile[] => {
  const q = query.trim().toLowerCase();
  return q ? files.filter((f) => f.file.path.toLowerCase().includes(q)) : files;
};

export const treeOrder = (files: PreparedFile[]): PreparedFile[] => folderGroups(files).flatMap((g) => g.files);

// ---- guided order (M6 spec 10.5, decision 144) ---------------------------------------------

/** A group of the file tree: a folder, a concern, "Other" or the noise at the bottom. */
export interface TreeGroup {
  key: string;
  title: string;
  /** 1-based number of the AI concern; absent for folders, "Other" and noise. */
  concern?: number;
  files: PreparedFile[];
}

/** Layer rank inside a group: schema/migrations/types, source, routes/API, UI, config/docs. */
function layerOf(path: string): number {
  const lower = path.toLowerCase();
  const words = lower.split(/[/._-]+/);
  const has = (...w: string[]) => w.some((x) => words.includes(x));
  if (/\.(md|mdx|txt|json|ya?ml|toml|ini|lock)$/.test(lower) || has("docs", "doc", "config", "configs", "github")) return 4;
  if (/\.(sql|proto|prisma|graphql)$/.test(lower) || lower.endsWith(".d.ts") || has("migration", "migrations", "schema", "schemas", "types")) return 0;
  if (has("route", "routes", "router", "api", "handler", "handlers", "controller", "controllers", "endpoint", "endpoints")) return 2;
  if (/\.(tsx|jsx|vue|svelte|css|scss|html)$/.test(lower) || has("components", "pages", "ui", "views")) return 3;
  return 1;
}

/** `foo.test.ts`, `foo_test.go`, `test_foo.py`, `FooTest.java` -> `foo`; a non-test file keeps its stem. */
function stemOf(path: string, isTest: boolean): string {
  let s = splitPath(path).base.replace(/\.[^.]+$/, "").toLowerCase();
  if (isTest) s = s.replace(/[._-](test|spec)s?$/, "").replace(/^test_/, "").replace(/test$/, "");
  return s;
}

const byPath = (a: PreparedFile, b: PreparedFile) => a.file.path.localeCompare(b.file.path);

/** One group in guided order: layers first, each test file right after the source it tests, unmatched tests last. */
function orderGroup(files: PreparedFile[]): PreparedFile[] {
  const sources = files.filter((f) => !f.file.isTest).sort((a, b) => layerOf(a.file.path) - layerOf(b.file.path) || byPath(a, b));
  const tests = files.filter((f) => f.file.isTest).sort(byPath);
  const placed = new Set<PreparedFile>();
  const out: PreparedFile[] = [];
  for (const s of sources) {
    out.push(s);
    const stem = stemOf(s.file.path, false);
    for (const t of tests) {
      if (!placed.has(t) && stemOf(t.file.path, true) === stem) {
        placed.add(t);
        out.push(t);
      }
    }
  }
  return [...out, ...tests.filter((t) => !placed.has(t))];
}

/**
 * Files grouped by AI concern, in the AI's order. A file in several concerns goes in the first;
 * changed files no concern lists go in a last group `Other`; noise files stay at the very bottom.
 * `concernFiles` is index-aligned with `concerns`; a concern without files makes no group.
 */
export function guidedOrder(files: PreparedFile[], concerns: readonly string[], concernFiles: readonly (readonly string[])[]): TreeGroup[] {
  const owner = new Map<string, number>();
  concerns.forEach((_, i) => {
    for (const p of concernFiles[i] ?? []) if (!owner.has(p)) owner.set(p, i);
  });
  const normal = files.filter((f) => !f.noise);
  const noise = files.filter((f) => f.noise);
  const groups: TreeGroup[] = [];
  concerns.forEach((title, i) => {
    const list = normal.filter((f) => owner.get(f.file.path) === i);
    if (list.length > 0) groups.push({ key: `concern-${i}`, title, concern: i + 1, files: orderGroup(list) });
  });
  const other = normal.filter((f) => !owner.has(f.file.path));
  if (other.length > 0) groups.push({ key: "other", title: "Other", files: orderGroup(other) });
  if (noise.length > 0) groups.push({ key: "noise", title: "Generated and lock files", files: orderGroup(noise) });
  return groups;
}

/** The AI listed files for at least one concern (decision 144); otherwise "By concern" falls back to folders. */
export const hasConcernFiles = (concernFiles: readonly (readonly string[])[]): boolean => concernFiles.some((c) => c.length > 0);

/** The tree's groups for the chosen order; `concern` needs the concern files of a summary for this head. */
export function treeGroups(
  files: PreparedFile[],
  order: "concern" | "folder",
  concerns: readonly string[],
  concernFiles: readonly (readonly string[])[],
): TreeGroup[] {
  if (order === "concern" && hasConcernFiles(concernFiles)) return guidedOrder(files, concerns, concernFiles);
  return folderGroups(files).map((g) => ({ key: g.dir, title: g.dir || "(root)", files: g.files }));
}

/**
 * The file to select when the Overview jumps to concern `index` (0-based): the first file of that
 * concern in the guided tree order. Falls back to the first path the AI listed when that file is
 * not in `files` (for example hidden as noise); undefined when the concern lists no files.
 */
export function concernJumpTarget(
  files: PreparedFile[],
  concerns: readonly string[],
  concernFiles: readonly (readonly string[])[],
  index: number,
): string | undefined {
  const group = guidedOrder(files, concerns, concernFiles).find((g) => g.concern === index + 1);
  return group?.files[0]?.file.path ?? concernFiles[index]?.[0];
}

/** A new set with `key` added when absent, removed when present (tree group collapse state). */
export function toggleKey(set: ReadonlySet<string>, key: string): Set<string> {
  const next = new Set(set);
  if (!next.delete(key)) next.add(key);
  return next;
}

export type FileNotice ="binary" | "tooLarge" | "noContent" | null;

/** Why a file has no diff to render (B15). */
export function fileNotice(f: FileDiff): FileNotice {
  if (f.binary) return "binary";
  if (f.patch) return null;
  if (f.tooLarge) return "tooLarge";
  // A lazy file's patch is not fetched yet: there is nothing to say about it.
  if (f.lazy) return null;
  if (f.truncated || f.additions + f.deletions > 0) return "tooLarge";
  return "noContent";
}

/** A lazy file whose patch has not arrived (and was not refused): its diff is still to fetch. */
export const needsPatch = (f: FileDiff): boolean => f.lazy && !f.patch && !f.binary && !f.tooLarge;

/** What the lazy fetch of one file came to. */
export type PatchResult = { kind: "ok"; file: FileDiff } | { kind: "tooLarge" };

/** Merge fetched patches into a file list. A refused diff marks the file `tooLarge`. */
export function applyPatches(files: FileDiff[], results: ReadonlyMap<string, PatchResult>): FileDiff[] {
  if (results.size === 0) return files;
  return files.map((f) => {
    const r = results.get(f.path);
    if (!r || !f.lazy) return f;
    if (r.kind === "tooLarge") return { ...f, tooLarge: true };
    return { ...f, patch: r.file.patch, binary: r.file.binary, truncated: r.file.truncated };
  });
}

/** Lazy files to fetch now: the current one and the next `ahead` in order (prefetch). */
export function lazyWanted(order: FileDiff[], current: string | undefined, ahead = 2): string[] {
  const i = Math.max(0, order.findIndex((f) => f.path === current));
  return order
    .slice(i, i + 1 + ahead)
    .filter(needsPatch)
    .map((f) => f.path);
}

/** Where "Open on <forge>" goes for the files: GitHub has a files page, Bitbucket uses the PR page. */
export const filesUrl = (d: Pick<PrDetail, "url" | "summary">): string =>
  d.summary.ref.forge === "github" ? `${d.url}/files` : d.url;

export const isViewed =(f: FileDiff) => f.viewed === "viewed";

/** The next file after `from` (wrapping) that is not viewed yet, or undefined when all are. */
export function nextUnviewed(order: FileDiff[], from: string): string | undefined {
  const start = order.findIndex((f) => f.path === from);
  for (let n = 1; n <= order.length; n++) {
    const f = order[(start + n + order.length) % order.length];
    if (f && f.path !== from && !isViewed(f)) return f.path;
  }
  return undefined;
}

export function stepFile(order: FileDiff[], from: string | undefined, delta: 1 | -1): string | undefined {
  if (order.length === 0) return undefined;
  const i = order.findIndex((f) => f.path === from);
  const next = i < 0 ? (delta === 1 ? 0 : order.length - 1) : Math.max(0, Math.min(order.length - 1, i + delta));
  return order[next]?.path;
}

export function noiseNotice(hidden: number, total: number): string {
  return `${hidden} generated and lock files hidden (${total} files in total)`;
}

// ---- header -------------------------------------------------------------------------------

export function mergeLine(d: Pick<PrDetail, "mergeable" | "mergeState" | "reviewDecision">): string {
  if (d.mergeable === "conflicting" || d.mergeState === "dirty") return "Has conflicts";
  if (d.mergeState === "draft") return "Draft";
  const base = d.mergeable === "mergeable" ? "Mergeable" : "Merge status unknown";
  const reasons: string[] = [];
  if (d.reviewDecision === "reviewRequired") reasons.push("needs approval");
  if (d.reviewDecision === "changesRequested") reasons.push("changes requested");
  if (d.reviewDecision === "approved") reasons.push("approved");
  if (d.mergeState === "behind") reasons.push("behind the base branch");
  if (d.mergeState === "unstable") reasons.push("checks failing");
  if (d.mergeState === "blocked" && reasons.length === 0) reasons.push("blocked");
  return [base, ...reasons].join(" · ");
}

export const REVIEWER_LABEL: Record<ReviewerState, string> = {
  requested: "pending",
  approved: "approved",
  changesRequested: "changes requested",
  commented: "commented",
  dismissed: "dismissed",
};

export const reviewerName = (r: Reviewer) => (r.isMe ? "You" : r.login);

export const initials = (login: string) => login.replace(/\[bot\]$/, "").slice(0, 2).toUpperCase();

// ---- checks -------------------------------------------------------------------------------

const CHECK_RANK = { fail: 0, pending: 1, pass: 2, skipped: 2, neutral: 2 } as const;

/** Failing first, then pending, then passing; name order inside a group. */
export const sortChecks = (checks: Check[]): Check[] =>
  [...checks].sort((a, b) => CHECK_RANK[a.state] - CHECK_RANK[b.state] || a.name.localeCompare(b.name));

export interface CheckSummary {
  total: number;
  passed: number;
  failed: number;
  pending: number;
  required: number;
  requiredFailed: number;
  requiredPending: number;
}

export function checkSummary(checks: Check[]): CheckSummary {
  const req = checks.filter((c) => c.required);
  return {
    total: checks.length,
    passed: checks.filter((c) => c.state === "pass").length,
    failed: checks.filter((c) => c.state === "fail").length,
    pending: checks.filter((c) => c.state === "pending").length,
    required: req.length,
    requiredFailed: req.filter((c) => c.state === "fail").length,
    requiredPending: req.filter((c) => c.state === "pending").length,
  };
}

export function requiredText(s: CheckSummary): string {
  if (s.required === 0) return "";
  if (s.requiredFailed > 0) return `· ${s.required} required, ${s.requiredFailed} failing`;
  if (s.requiredPending > 0) return `· ${s.required} required, ${s.requiredPending} pending`;
  return `· ${s.required} required, all passed`;
}

export function checksHeadline(s: CheckSummary): { text: string; tone: "low" | "med" | "high" | "outline" } {
  if (s.total === 0) return { text: "No checks", tone: "outline" };
  if (s.failed > 0) return { text: `${s.failed} failing`, tone: "high" };
  if (s.pending > 0) return { text: `${s.pending} pending`, tone: "med" };
  return { text: "All passing", tone: "low" };
}

/** "2m 41s", "0m 05s"; an em dash while the check has no end. */
export function duration(c: Pick<Check, "startedAt" | "completedAt">): string {
  if (!c.startedAt || !c.completedAt) return "—";
  const ms = Date.parse(c.completedAt) - Date.parse(c.startedAt);
  if (!Number.isFinite(ms) || ms < 0) return "—";
  const s = Math.round(ms / 1000);
  return `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, "0")}s`;
}

/** CI summary of the header: glyph class and text. */
export function ciHeadline(checks: Check[]): { cls: "pass" | "fail" | "run" | "none"; glyph: string; text: string } {
  const s = checkSummary(checks);
  if (s.total === 0) return { cls: "none", glyph: "–", text: "no checks" };
  if (s.failed > 0) return { cls: "fail", glyph: "✕", text: `${s.failed} failing` };
  if (s.pending > 0) return { cls: "run", glyph: "●", text: `${s.pending} pending` };
  return { cls: "pass", glyph: "✓", text: `${s.total} checks` };
}

// ---- test evidence (B14) ------------------------------------------------------------------

export interface Evidence {
  sources: FileDiff[];
  tests: FileDiff[];
  /** Source changed and no test did. */
  gap: boolean;
}

export function testEvidence(files: FileDiff[]): Evidence {
  const sources = files.filter((f) => !f.isTest && !f.noise && !f.binary);
  const tests = files.filter((f) => f.isTest);
  return { sources, tests, gap: sources.length > 0 && tests.length === 0 };
}

// ---- threads and timeline -----------------------------------------------------------------

export const threadsOf = (threads: Thread[], path: string) => threads.filter((t) => t.path === path);

/** Outdated threads have no current line; they are listed above the file's diff (B12). */
export const outdatedThreads = (threads: Thread[], path: string) =>
  threadsOf(threads, path).filter((t) => t.outdated || t.line == null);

export const inlineThreads = (threads: Thread[], path: string) =>
  threadsOf(threads, path).filter((t) => !t.outdated && t.line != null);

export const conversationCount = (d: Pick<PrDetail, "comments" | "threads">): number =>
  d.comments.length + d.threads.reduce((n, t) => n + t.comments.length, 0);

export type TimelineItem =
  | { kind: "opened"; at: string; author: string; body: string }
  | { kind: "commits"; at: string; author: string; commits: PrDetail["commits"] }
  | { kind: "review"; at: string; author: string; state: ReviewerState; body: string }
  | { kind: "comment"; at: string; comment: Comment; replies: Comment[] }
  | { kind: "thread"; at: string; thread: Thread }
  | { kind: "task"; at: string; author: string; task: Task; action: "created" | "resolved" };

/** PR-level comments as roots with their replies (`parentId`, Bitbucket). A reply whose parent is gone stays a root. */
export function commentTree(comments: Comment[]): { comment: Comment; replies: Comment[] }[] {
  const ids = new Set(comments.map((c) => c.id));
  const byParent = new Map<string, Comment[]>();
  const roots: Comment[] = [];
  for (const c of comments) {
    if (c.parentId && ids.has(c.parentId) && c.parentId !== c.id) byParent.set(c.parentId, [...(byParent.get(c.parentId) ?? []), c]);
    else roots.push(c);
  }
  // A reply to a reply is shown under the root of its chain.
  const rootOf = (id: string, seen = new Set<string>()): string => {
    const p = comments.find((c) => c.id === id)?.parentId;
    return p && ids.has(p) && !seen.has(p) ? rootOf(p, seen.add(id)) : id;
  };
  const replies = new Map<string, Comment[]>();
  for (const [parent, list] of byParent) {
    const root = rootOf(parent);
    replies.set(root, [...(replies.get(root) ?? []), ...list]);
  }
  return roots.map((comment) => ({
    comment,
    replies: (replies.get(comment.id) ?? []).sort((a, b) => Date.parse(a.createdAt) - Date.parse(b.createdAt)),
  }));
}

/** "Created" for every task, "resolved" for the resolved ones (a task not yet saved has no event). */
function taskEvents(tasks: Task[]): TimelineItem[] {
  const out: TimelineItem[] = [];
  for (const task of tasks) {
    if (task.id.startsWith("tmp-")) continue;
    out.push({ kind: "task", at: task.createdAt, author: task.author.login, task, action: "created" });
    if (task.state !== "open" && task.resolvedAt) {
      out.push({ kind: "task", at: task.resolvedAt, author: task.resolvedBy?.login ?? task.author.login, task, action: "resolved" });
    }
  }
  return out;
}

export function timeline(d: PrDetail): TimelineItem[] {
  const raw: TimelineItem[] = [
    { kind: "opened", at: d.summary.createdAt, author: d.summary.author.login, body: d.body },
    ...d.commits.map<TimelineItem>((c) => ({ kind: "commits", at: c.committedAt, author: c.author, commits: [c] })),
    ...d.reviews
      .filter((r) => r.submittedAt)
      .map<TimelineItem>((r) => ({ kind: "review", at: r.submittedAt ?? "", author: r.author, state: r.state, body: r.body })),
    ...commentTree(d.comments).map<TimelineItem>((n) => ({ kind: "comment", at: n.comment.createdAt, comment: n.comment, replies: n.replies })),
    ...d.threads
      .filter((t) => t.comments.length > 0)
      .map<TimelineItem>((t) => ({ kind: "thread", at: t.comments[0]?.createdAt ?? "", thread: t })),
    ...taskEvents(d.tasks ?? []),
  ];
  raw.sort((a, b) => Date.parse(a.at) - Date.parse(b.at));
  const out: TimelineItem[] = [];
  for (const item of raw) {
    const last = out[out.length - 1];
    if (item.kind === "commits" && last?.kind === "commits" && last.author === item.author) {
      out[out.length - 1] = { ...last, commits: [...last.commits, ...item.commits] };
    } else out.push(item);
  }
  return out;
}

export const shortSha = (oid: string) => oid.slice(0, 7);

/** "originally line 12" for an outdated thread. */
export const originalLine = (t: Thread): number | undefined => t.originalLine ?? t.originalStartLine ?? undefined;
