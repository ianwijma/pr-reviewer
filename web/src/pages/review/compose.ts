import type { DiffSide } from "../../generated/DiffSide";

/** Where a line or file comment attaches (the composer and the draft both use it). */
export interface CommentTarget {
  subject: "line" | "file";
  path: string;
  /** Last line of a range, or the only line. */
  line?: number;
  side?: DiffSide;
  startLine?: number;
  startSide?: DiffSide;
}

/** What DiffView reports for a clicked "+" or a dragged selection. */
export interface LineRange {
  path: string;
  side: DiffSide;
  start: number;
  end: number;
  endSide: DiffSide;
}

/** A range as comment target: GitHub wants the last line as `line` and the first as `startLine`. */
export function rangeTarget(r: LineRange): CommentTarget {
  const swap = r.start > r.end;
  const first = swap ? r.end : r.start;
  const last = swap ? r.start : r.end;
  const firstSide = swap ? r.endSide : r.side;
  const lastSide = swap ? r.side : r.endSide;
  if (first === last && firstSide === lastSide) return { subject: "line", path: r.path, line: last, side: lastSide };
  return { subject: "line", path: r.path, line: last, side: lastSide, startLine: first, startSide: firstSide };
}

/** "path:12" or "path:10-12", for aria labels and the composer title. */
export function targetLabel(t: CommentTarget): string {
  if (t.subject === "file") return t.path;
  return t.startLine != null && t.startLine !== t.line ? `${t.path}:${t.startLine}-${t.line}` : `${t.path}:${t.line}`;
}

const HEADER = /^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@/;

/**
 * Text of the new-side lines `start..end` found in a patch, or `null` when a line is not in any hunk
 * (then the suggestion starts empty and the reviewer types the replacement).
 */
export function newSideLines(patch: string, start: number, end: number): string | null {
  const wanted = new Map<number, string>();
  let n = 0;
  let inHunk = false;
  for (const raw of patch.split("\n")) {
    const m = HEADER.exec(raw);
    if (m) {
      n = Number(m[1]);
      inHunk = true;
      continue;
    }
    if (!inHunk || raw.startsWith("\\")) continue;
    if (raw.startsWith("-")) continue;
    if (raw.startsWith("+") || raw.startsWith(" ")) {
      wanted.set(n, raw.slice(1));
      n += 1;
    }
  }
  const out: string[] = [];
  for (let i = Math.min(start, end); i <= Math.max(start, end); i += 1) {
    const t = wanted.get(i);
    if (t === undefined) return null;
    out.push(t);
  }
  return out.join("\n");
}

const FENCE = "```suggestion";

export const hasSuggestion = (body: string): boolean => body.includes(FENCE);

/** Append a suggestion block prefilled with `seed`. */
export function withSuggestion(body: string, seed: string): string {
  const head = body.trimEnd();
  return `${head}${head ? "\n\n" : ""}${FENCE}\n${seed}\n\`\`\``;
}

/** Remove every suggestion block (and the blank line before it). */
export function withoutSuggestion(body: string): string {
  return body.replace(/\n*```suggestion\n[\s\S]*?\n```/g, "").trimEnd();
}

/** The disclosure note without its markdown underscores, for the one-line preview. */
export const disclosureText = (note: string): string => note.replace(/^_+|_+$/g, "");

/** Edit shows the body without the footer the server appends. */
export function stripDisclosure(body: string, note = ""): string {
  const footer = `\n\n---\n${note}`;
  const t = body.trimEnd();
  if (note && t.endsWith(footer)) return t.slice(0, -footer.length);
  // Older or hand-written footers: a rule, then a last line that starts with the note.
  return t.replace(/\s*\n---[ \t]*\n_?Posted with prr[^\n]*$/, "");
}

/** What to show of a comment body: the footer has its own line under the text. */
export const shownBody = (c: { body: string; hasDisclosure: boolean }): string => (c.hasDisclosure ? stripDisclosure(c.body) : c.body);
