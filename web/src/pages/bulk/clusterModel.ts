import type { BumpInfo } from "../../generated/BumpInfo";
import type { ClusterDetail } from "../../generated/ClusterDetail";
import type { ClusterKind } from "../../generated/ClusterKind";
import type { ClusterMemberView } from "../../generated/ClusterMemberView";
import type { ClusterStatus } from "../../generated/ClusterStatus";
import type { ClusterSummary } from "../../generated/ClusterSummary";
import type { ClusterSummaryOutput } from "../../generated/ClusterSummaryOutput";
import type { JumpClass } from "../../generated/JumpClass";
import type { SafetyCheck } from "../../generated/SafetyCheck";
import type { SampleState } from "../../generated/SampleState";
import { refOfKey } from "./bulkModel";

export const KIND_LABEL: Record<ClusterKind, string> = {
  bot_bump: "bot bump",
  author_batch: "author batch",
  same_title: "same title",
  diff_shape: "same diff shape",
};

export const JUMP_LABEL: Record<JumpClass, { text: string; tone: "low" | "med" | "high" | "outline" }> = {
  patch: { text: "Patch bump", tone: "low" },
  minor: { text: "Minor bump", tone: "med" },
  major: { text: "Major bump", tone: "high" },
  other: { text: "Version change", tone: "outline" },
};

/** The list status line of a cluster (bulk.html). */
export function statusText(c: Pick<ClusterSummary, "status" | "eligibleCount">): string {
  const text: Record<ClusterStatus, string> = {
    not_started: "Not started",
    representative_reviewed: "Representative reviewed",
    sampled: `Sampled · ${c.eligibleCount} eligible`,
    done: "Done",
  };
  return text[c.status];
}

export interface BarSegment {
  tone: "ok" | "warn" | "bad" | "none";
  pct: number;
}

/** The CI mix of a cluster as the bar's segments, in the order ok, warn, bad, none; empty segments dropped. */
export function ciBar(mix: Record<string, number>): BarSegment[] {
  const n = (k: string) => mix[k] ?? 0;
  const counts: Array<[BarSegment["tone"], number]> = [
    ["ok", n("success")],
    ["warn", n("pending")],
    ["bad", n("failure") + n("error")],
    ["none", n("none")],
  ];
  const total = counts.reduce((a, [, c]) => a + c, 0);
  if (total === 0) return [{ tone: "none", pct: 100 }];
  return counts.filter(([, c]) => c > 0).map(([tone, c]) => ({ tone, pct: (c / total) * 100 }));
}

export const forgeShort = (forge: string): "GH" | "BB" => (forge === "bitbucket" ? "BB" : "GH");

/** `owner/name #12` of a member. */
export const memberRef = (m: Pick<ClusterMemberView, "repo" | "number">) => `${m.repo} #${m.number}`;

export interface Step {
  n: number;
  label: string;
  state: "done" | "current" | "todo";
}

/** The four steps of the step bar. The first one not done is the current one. */
export function steps(d: ClusterDetail): Step[] {
  const rep = d.members.find((m) => m.isRepresentative);
  const others = d.members.filter((m) => !m.isRepresentative);
  const repDone = !!d.representativeProgress && d.representativeProgress.total > 0 && d.representativeProgress.viewed >= d.representativeProgress.total;
  const checked = others.length > 0 && others.every((m) => m.equivalence !== undefined && !m.stale) && rep !== undefined;
  const picked = d.members.filter((m) => m.sampled);
  const viewed = picked.filter((m) => m.sample === "viewed").length;
  const sampleDone = d.sampleDone && (d.samplePool === 0 || d.sampleSize !== undefined);
  const eligible = d.summary.eligibleCount;
  const done = [repDone, checked, sampleDone];
  const first = done.findIndex((x) => !x);
  const state = (i: number): Step["state"] => (i < 3 ? (done[i] ? "done" : i === first ? "current" : "todo") : first === -1 ? "current" : "todo");
  return [
    { n: 1, label: "Review representative", state: state(0) },
    { n: 2, label: "Equivalence check", state: state(1) },
    { n: 3, label: picked.length > 0 ? `Sample ${viewed} of ${picked.length}` : "Sample", state: state(2) },
    { n: 4, label: `Act on ${eligible} eligible`, state: state(3) },
  ];
}

/** The text of one safety check, as in bulk.html: what is good when it passes, what is wrong when it does not. */
export function safetyText(c: SafetyCheck, d: ClusterDetail): string {
  const others = d.members.filter((m) => !m.isRepresentative && m.equivalence !== undefined);
  const same = others.filter((m) => m.equivalence === "same").length;
  const rest = c.detail ? `: ${c.detail}` : "";
  switch (c.id) {
    case "representative":
      return c.ok ? "Representative reviewed" : `Representative not reviewed${rest}`;
    case "equivalence":
      return c.ok ? `Equivalence: ${same} of ${others.length} same` : `Equivalence${rest || ": not checked"}`;
    case "sample":
      return c.ok ? `Sample: ${c.detail ?? "done"}` : `Sample${rest}`;
    case "ci":
      return c.ok ? "CI green on all targets" : `CI${rest}`;
    case "sensitive":
      return c.ok ? "No sensitive paths" : `Sensitive${rest}`;
    default:
      return c.detail ?? c.id;
  }
}

/** Notes of a member row: draft, mine, Done, Snoozed (decisions 182, 183) and "also in N clusters". */
export function memberNotes(m: ClusterMemberView): string[] {
  const out: string[] = [];
  if (m.draft) out.push("draft");
  if (m.mine) out.push("mine");
  if (m.done) out.push("Done");
  if (m.snoozed) out.push("Snoozed");
  if (m.otherClusters.length > 0) out.push(`also in ${m.otherClusters.length} ${m.otherClusters.length === 1 ? "cluster" : "clusters"}`);
  return out;
}

/** The top bar's "Filter clusters…": every word must appear in the title, kind, signature or forge of a cluster. */
export function filterClusters(clusters: ClusterSummary[], text: string): ClusterSummary[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return clusters;
  return clusters.filter((c) => {
    const hay = [c.title, KIND_LABEL[c.kind], c.kind, c.signature, ...c.forges, ...c.forges.map(forgeShort)].join(" ").toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}

export const SAMPLE_TEXT: Record<SampleState, string> = { viewed: "viewed", toOpen: "to open", notPicked: "not picked" };

/** A row the table marks as held back (`data-held`): deviates, CI failing or a draft. */
export const isHeld = (m: ClusterMemberView) => m.equivalence === "deviates" || m.ci === "failure" || m.ci === "error" || m.draft;

/** One line under the table: the first deviation with its reason. */
export function firstDeviation(members: ClusterMemberView[]): ClusterMemberView | undefined {
  return members.find((m) => m.equivalence === "deviates" && m.reason);
}

/** `-` / `+` clamp of the sample size. */
export const clampSample = (n: number, pool: number) => Math.max(0, Math.min(pool, n));

/** Words of the sampling hint ("Open some of the other 7 before acting"). */
export function samplingHint(d: ClusterDetail): string {
  const others = d.members.filter((m) => !m.isRepresentative).length;
  if (d.samplePool === 0) return "Nothing to sample yet: run the equivalence check";
  return `Open some of the other ${others} before acting`;
}

export interface SignatureChip {
  text: string;
  /** Which part of the pattern: the group itself, or the files / title / diff shape the members share. */
  kind: "key" | "size" | "files" | "title" | "diff";
}

/** Signature chips: the key and size of the group, then the shared pattern. Deterministic, no AI. */
export function signatureChips(d: ClusterDetail): SignatureChip[] {
  const s = d.summary;
  const key = s.signature.includes(":") ? s.signature.slice(s.signature.indexOf(":") + 1) : s.signature;
  const repos = new Set(d.members.map((m) => m.repo)).size;
  const chips: SignatureChip[] = [
    { kind: "key", text: `${KIND_LABEL[s.kind]}: ${key}` },
    { kind: "size", text: `${d.members.length} PRs in ${repos} ${repos === 1 ? "repo" : "repos"}` },
  ];
  const p = d.pattern;
  if (p.files.length > 0) chips.push({ kind: "files", text: `files: ${p.files.join(", ")}` });
  if (p.title) chips.push({ kind: "title", text: `title: ${p.title}` });
  if (p.diffShape) chips.push({ kind: "diff", text: `diff shape: ${p.diffShape}` });
  return chips;
}

/** `from → to` of a bump header. */
export const bumpText = (b: BumpInfo) => `${b.package} ${b.from ? `${b.from} → ` : "→ "}${b.to}`;

/** The stored AI answer. `null` when it does not parse (the run row keeps the raw text). */
export function parseSummary(text: string | undefined): ClusterSummaryOutput | null {
  if (!text) return null;
  try {
    const v = JSON.parse(text) as Partial<ClusterSummaryOutput>;
    if (typeof v.summary !== "string") return null;
    return { summary: v.summary, differences: Array.isArray(v.differences) ? v.differences : [] };
  } catch {
    return null;
  }
}

/** Title for a member in the key hint: `repo #n` of a pr key. */
export const refText = (prKey: string) => refOfKey(prKey).text;

/** Keys the page handles itself (shortcut overlay entries are listed in the milestone report). */
export const BULK_KEYS = ["j", "k", "Enter", "x", "o", "[", "]", "A", "R", "C", "e", "Delete"] as const;
