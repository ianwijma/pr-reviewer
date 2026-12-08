/** Pure logic of the review screen (no React): tree, noise, viewed, checks, evidence, timeline, labels. */
import { hideWhitespaceChanges } from "../../diff/whitespace";
import type { Check } from "../../generated/Check";
import type { Comment } from "../../generated/Comment";
import type { FileDiff } from "../../generated/FileDiff";
import type { FileStatus } from "../../generated/FileStatus";
import type { PrDetail } from "../../generated/PrDetail";
import type { Reviewer } from "../../generated/Reviewer";
import type { ReviewerState } from "../../generated/ReviewerState";
import type { Thread } from "../../generated/Thread";

export const REVIEW_TABS = ["overview", "files", "conversation", "checks"] as const;
export type ReviewTab = (typeof REVIEW_TABS)[number];
/** Files is the default tab (B3: the plan's "main work area"). */
export const DEFAULT_TAB: ReviewTab = "files";

export const TAB_LABEL: Record<ReviewTab, string> = {
  overview: "Overview",
  files: "Files",
  conversation: "Conversation",
  checks: "Checks",
};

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

export type FileNotice = "binary" | "tooLarge" | "noContent" | null;

/** Why a file has no diff to render (B15). */
export function fileNotice(f: FileDiff): FileNotice {
  if (f.binary) return "binary";
  if (f.patch) return null;
  if (f.truncated || f.additions + f.deletions > 0) return "tooLarge";
  return "noContent";
}

export const isViewed = (f: FileDiff) => f.viewed === "viewed";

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
  | { kind: "comment"; at: string; comment: Comment }
  | { kind: "thread"; at: string; thread: Thread };

export function timeline(d: PrDetail): TimelineItem[] {
  const raw: TimelineItem[] = [
    { kind: "opened", at: d.summary.createdAt, author: d.summary.author.login, body: d.body },
    ...d.commits.map<TimelineItem>((c) => ({ kind: "commits", at: c.committedAt, author: c.author, commits: [c] })),
    ...d.reviews
      .filter((r) => r.submittedAt)
      .map<TimelineItem>((r) => ({ kind: "review", at: r.submittedAt ?? "", author: r.author, state: r.state, body: r.body })),
    ...d.comments.map<TimelineItem>((c) => ({ kind: "comment", at: c.createdAt, comment: c })),
    ...d.threads
      .filter((t) => t.comments.length > 0)
      .map<TimelineItem>((t) => ({ kind: "thread", at: t.comments[0]?.createdAt ?? "", thread: t })),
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
