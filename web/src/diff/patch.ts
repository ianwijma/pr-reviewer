import type { FileStatus } from "../generated/FileStatus";

/** Our own view of a file to render; no library types leak out of `web/src/diff/`. */
export interface DiffFile {
  path: string;
  /** Hunks as GitHub returns them (`@@ -a,b +c,d @@` and lines), no file header. */
  patch: string;
  status: FileStatus;
  oldPath?: string;
  /** Language hint; defaults to the path's extension. */
  lang?: string;
  /** A file with no text diff (binary, too large): `patch` is empty and the header shows this instead. */
  notice?: { text: string; href?: string; forgeName?: string };
}

export interface HunkStart {
  /** First line of the hunk on the new side, or on the old side when the hunk deletes everything. */
  line: number;
  side: "additions" | "deletions";
}

const HEADER = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/;

/** Where each hunk starts, for `j` / `k`. */
export function hunkStarts(patch: string): HunkStart[] {
  const out: HunkStart[] = [];
  for (const line of patch.split("\n")) {
    const m = HEADER.exec(line);
    if (!m) continue;
    const newCount = m[4] === undefined ? 1 : Number(m[4]);
    if (newCount === 0) out.push({ line: Number(m[1]), side: "deletions" });
    else out.push({ line: Number(m[3]), side: "additions" });
  }
  return out;
}

export const countHunks = (patch: string): number => hunkStarts(patch).length;

/** Inclusive line ranges covered by the hunks of a PR patch, per side (`left` = old file, `right` = new file). */
export interface HunkRanges {
  left: ReadonlyArray<readonly [number, number]>;
  right: ReadonlyArray<readonly [number, number]>;
}

/**
 * The lines GitHub accepts a review comment on: those inside a hunk of the PR diff (base..head).
 * Context lines count, on both sides at their own numbers; lines outside every hunk do not.
 */
export function hunkRanges(patch: string): HunkRanges {
  const left: Array<readonly [number, number]> = [];
  const right: Array<readonly [number, number]> = [];
  for (const line of patch.split("\n")) {
    const m = HEADER.exec(line);
    if (!m) continue;
    const oldCount = m[2] === undefined ? 1 : Number(m[2]);
    const newCount = m[4] === undefined ? 1 : Number(m[4]);
    if (oldCount > 0) left.push([Number(m[1]), Number(m[1]) + oldCount - 1]);
    if (newCount > 0) right.push([Number(m[3]), Number(m[3]) + newCount - 1]);
  }
  return { left, right };
}

/**
 * May a comment go on this displayed line? Only lines inside a hunk of the PR diff (base..head), whatever
 * the view shows: expanded context and full-file lines outside the hunks do not count. In the
 * since-my-review view the old side is an older commit, not the base, so no LEFT line takes a comment there;
 * a RIGHT line does when the PR diff has it in a hunk.
 */
export function commentableLine(
  prRanges: ReadonlyMap<string, HunkRanges> | undefined,
  sinceReview: boolean,
  path: string,
  side: "left" | "right",
  line: number,
): boolean {
  if (sinceReview && side === "left") return false;
  return inHunks(prRanges?.get(path), side, line);
}

/** Is `line` of `side` inside one of the hunks? `undefined` ranges (no PR patch for the file) allow nothing. */
export function inHunks(ranges: HunkRanges | undefined, side: "left" | "right", line: number): boolean {
  if (!ranges) return false;
  return (side === "left" ? ranges.left : ranges.right).some(([lo, hi]) => line >= lo && line <= hi);
}

/**
 * May a comment span `start`..`end` of one side? GitHub takes a range comment only inside one hunk of the
 * PR diff, so both ends and every line between must sit in the same hunk (each end must also be commentable).
 */
export function commentableRange(
  prRanges: ReadonlyMap<string, HunkRanges> | undefined,
  sinceReview: boolean,
  path: string,
  side: "left" | "right",
  start: number,
  end: number,
): boolean {
  if (sinceReview && side === "left") return false;
  const ranges = prRanges?.get(path);
  if (!ranges) return false;
  const lo = Math.min(start, end);
  const hi = Math.max(start, end);
  return (side === "left" ? ranges.left : ranges.right).some(([a, b]) => lo >= a && hi <= b);
}

/** Wrap a GitHub hunk list into a git patch that `parsePatchFiles` accepts. */
export function toGitPatch(file: Pick<DiffFile, "path" | "oldPath" | "status" | "patch">): string {
  const oldPath = file.oldPath ?? file.path;
  const head = [`diff --git a/${oldPath} b/${file.path}`];
  if (file.status === "added") head.push("new file mode 100644");
  if (file.status === "removed") head.push("deleted file mode 100644");
  if (file.oldPath && file.oldPath !== file.path) head.push(`rename from ${oldPath}`, `rename to ${file.path}`);
  head.push(file.status === "added" ? "--- /dev/null" : `--- a/${oldPath}`);
  head.push(file.status === "removed" ? "+++ /dev/null" : `+++ b/${file.path}`);
  // A blank context line must be " ". Tools that trim trailing whitespace leave "" and the parser then
  // miscounts the hunk, so treat an empty line inside the hunks as a blank context line.
  const text = file.patch.replace(/\n$/, "");
  const body = text === "" ? "" : `${text.split("\n").map((l) => (l === "" ? " " : l)).join("\n")}\n`;
  return `${head.join("\n")}\n${body}`;
}
