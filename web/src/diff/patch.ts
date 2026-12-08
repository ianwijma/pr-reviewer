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
  notice?: { text: string; href?: string };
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
