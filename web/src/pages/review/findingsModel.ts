import type { DismissReason } from "../../generated/DismissReason";
import type { FindingItem } from "../../generated/FindingItem";
import type { Severity } from "../../generated/Severity";

export type SeverityFilter = "all" | Severity;
export type StatusFilter = "open" | "accepted" | "dismissed" | "all";

export interface FindingFilters {
  severity: SeverityFilter;
  status: StatusFilter;
  /** "Verified only": just the findings the verify pass found valid. */
  verifiedOnly: boolean;
  /** Findings the verify pass rejected (invalid) are hidden unless this is on. */
  showRejected: boolean;
}

/** Decision 114 / C6: "Open" is the default status filter. */
export const DEFAULT_FILTERS: FindingFilters = { severity: "all", status: "open", verifiedOnly: false, showRejected: false };

/** How many findings the verify pass rejected (they are hidden until "show"). */
export const countRejected = (list: readonly FindingItem[]): number => list.filter((f) => f.verified === "invalid").length;

export const SEVERITY_FILTERS: ReadonlyArray<{ value: SeverityFilter; label: string }> = [
  { value: "all", label: "All severities" },
  { value: "high", label: "High" },
  { value: "medium", label: "Medium" },
  { value: "low", label: "Low" },
];

export const STATUS_FILTERS: ReadonlyArray<{ value: StatusFilter; label: string }> = [
  { value: "open", label: "Open" },
  { value: "accepted", label: "Accepted" },
  { value: "dismissed", label: "Dismissed" },
  { value: "all", label: "All" },
];

/** Decision 115. */
export const DISMISS_REASONS: ReadonlyArray<{ value: DismissReason; label: string }> = [
  { value: "not-real", label: "Not a real issue" },
  { value: "not-important", label: "Not important" },
  { value: "handled-elsewhere", label: "Handled elsewhere" },
  { value: "duplicate", label: "Duplicate" },
  { value: "out-of-scope", label: "Out of scope for this PR" },
  { value: "other", label: "Other (note)" },
];

export const SEVERITY_LABEL: Record<Severity, string> = { high: "High", medium: "Med", low: "Low" };
/** The chip and tile tone name of a severity (the theme uses `med`). */
export const SEVERITY_TONE: Record<Severity, "high" | "med" | "low"> = { high: "high", medium: "med", low: "low" };

/** Shown on an outdated finding before it is accepted, and on the draft it makes (decision 118). */
export const OUTDATED_WARNING = "The code changed since this finding; the line may have moved";

const RANK: Record<Severity, number> = { high: 0, medium: 1, low: 2 };

/** C6: severity first (high to low), then the order of the files, then the line. Unknown files go last. */
export function sortFindings(list: readonly FindingItem[], fileOrder: readonly string[]): FindingItem[] {
  const pos = new Map<string, number>();
  fileOrder.forEach((p, i) => {
    if (!pos.has(p)) pos.set(p, i);
  });
  const at = (p: string) => pos.get(p) ?? Number.MAX_SAFE_INTEGER;
  return [...list].sort(
    (a, b) =>
      RANK[a.severity] - RANK[b.severity] ||
      at(a.path) - at(b.path) ||
      a.path.localeCompare(b.path) ||
      (a.endLine ?? -1) - (b.endLine ?? -1) ||
      a.id - b.id,
  );
}

export function filterFindings(list: readonly FindingItem[], f: FindingFilters): FindingItem[] {
  return list.filter(
    (x) =>
      (f.severity === "all" || x.severity === f.severity) &&
      (f.status === "all" || x.status === f.status) &&
      (f.showRejected || x.verified !== "invalid") &&
      (!f.verifiedOnly || x.verified === "valid"),
  );
}

/** A finding on a line (range), as opposed to one on the whole file. */
export const isLineFinding = (f: FindingItem) => f.anchor === "line" && f.endLine != null;

/** `path:12` or `path:10-12`; a file finding is just the path (the card adds the "file" mark). */
export function findingLocation(f: FindingItem): string {
  if (!isLineFinding(f)) return f.path;
  const end = f.endLine as number;
  return f.startLine != null && f.startLine !== end ? `${f.path}:${f.startLine}-${end}` : `${f.path}:${end}`;
}

/** First sentences of a finding body for the rail card. */
export function shortBody(body: string, max = 140): string {
  const flat = body.replace(/\s+/g, " ").trim();
  return flat.length <= max ? flat : `${flat.slice(0, max - 1).trimEnd()}…`;
}

export interface InlineFinding {
  path: string;
  side: "left" | "right";
  line: number;
  finding: FindingItem;
}

/**
 * Where findings show in the diff (spec section 9): an in-diff line finding at its `end_line` on its side;
 * a finding outside the diff and a file finding at the top of their file.
 */
export function placeFindings(list: readonly FindingItem[]): { inline: InlineFinding[]; top: Map<string, FindingItem[]> } {
  const inline: InlineFinding[] = [];
  const top = new Map<string, FindingItem[]>();
  for (const f of list) {
    if (isLineFinding(f) && f.inDiff) {
      inline.push({ path: f.path, side: f.side, line: f.endLine as number, finding: f });
    } else {
      const at = top.get(f.path);
      if (at) at.push(f);
      else top.set(f.path, [f]);
    }
  }
  return { inline, top };
}

// ---- rail collapse, remembered per viewer (decision 114) ----

const RAIL_KEY = "prr.findingsRail.open";

/** Open unless the reader collapsed it. Storage can be missing or throw; the rail then stays open. */
export function loadRailOpen(): boolean {
  try {
    return globalThis.localStorage?.getItem(RAIL_KEY) !== "0";
  } catch {
    return true;
  }
}

export function saveRailOpen(open: boolean): void {
  try {
    globalThis.localStorage?.setItem(RAIL_KEY, open ? "1" : "0");
  } catch {
    /* not remembered */
  }
}
