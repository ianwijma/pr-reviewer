/**
 * Whitespace transform (spec 6.4, pure). Per hunk: a run of `-` lines followed directly by a run of `+`
 * lines of equal length whose texts are pairwise equal after removing all whitespace becomes context
 * lines (the new text); the hunk header counts are recomputed. A hunk left with no change is dropped.
 * A file with no change left is whitespace-only.
 */

const HEADER = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@(.*)$/;

export interface WhitespaceResult {
  patch: string;
  /** Count of `+` and `-` lines left in the patch. */
  changes: number;
  /** Count of `+` and `-` lines in the input. */
  originalChanges: number;
  /** The input had changes and none are left: the file is whitespace-only. */
  whitespaceOnly: boolean;
}

const strip = (line: string) => line.slice(1).replace(/\s+/g, "");

/** Hunk bodies only: GitHub patches carry no file headers, so every `+` / `-` line is a change. */
const countChanges = (lines: string[]) => lines.reduce((n, l) => n + (l.startsWith("+") || l.startsWith("-") ? 1 : 0), 0);

function transformBody(body: string[]): string[] {
  const out: string[] = [];
  let i = 0;
  while (i < body.length) {
    const line = body[i] ?? "";
    if (!line.startsWith("-")) {
      out.push(line);
      i++;
      continue;
    }
    let j = i;
    while (j < body.length && (body[j] ?? "").startsWith("-")) j++;
    let k = j;
    while (k < body.length && (body[k] ?? "").startsWith("+")) k++;
    const dels = body.slice(i, j);
    const adds = body.slice(j, k);
    const marker = (body[k] ?? "").startsWith("\\");
    const same =
      !marker && adds.length > 0 && dels.length === adds.length && dels.every((d, n) => strip(d) === strip(adds[n] ?? ""));
    if (same) for (const a of adds) out.push(` ${a.slice(1)}`);
    else out.push(...dels, ...adds);
    i = k;
  }
  return out;
}

export function hideWhitespaceChanges(patch: string): WhitespaceResult {
  const lines = patch.split("\n");
  const originalChanges = countChanges(lines.filter((l) => !l.startsWith("@@")));
  const out: string[] = [];
  let changes = 0;
  let idx = 0;
  while (idx < lines.length) {
    const head = HEADER.exec(lines[idx] ?? "");
    if (!head) {
      idx++;
      continue;
    }
    let end = idx + 1;
    while (end < lines.length && !(lines[end] ?? "").startsWith("@@")) end++;
    let body = lines.slice(idx + 1, end);
    // A trailing empty string is the end of the text, not a context line.
    if (body.length > 0 && body[body.length - 1] === "" && end >= lines.length) body = body.slice(0, -1);
    const next = transformBody(body);
    const n = countChanges(next);
    idx = end;
    if (n === 0) continue;
    changes += n;
    const oldCount = next.filter((l) => !l.startsWith("+") && !l.startsWith("\\")).length;
    const newCount = next.filter((l) => !l.startsWith("-") && !l.startsWith("\\")).length;
    const fmt = (start: string, count: number) => (count === 1 ? start : `${start},${count}`);
    out.push(`@@ -${fmt(head[1] ?? "0", oldCount)} +${fmt(head[3] ?? "0", newCount)} @@${head[5] ?? ""}`, ...next);
  }
  return {
    patch: out.length ? `${out.join("\n")}\n` : "",
    changes,
    originalChanges,
    whitespaceOnly: originalChanges > 0 && changes === 0,
  };
}
