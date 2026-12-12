import type { BulkAction } from "../../generated/BulkAction";
import type { BulkItem } from "../../generated/BulkItem";
import type { BulkRun } from "../../generated/BulkRun";
import type { BulkStepKind } from "../../generated/BulkStepKind";
import type { CiState } from "../../generated/CiState";
import type { ExcludeReason } from "../../generated/ExcludeReason";
import type { RiskTier } from "../../generated/RiskTier";

/** The three forge actions a bulk run can post. There is no bulk merge (decision 12). */
export type BulkForgeAction = "approve" | "request_changes" | "comment";

/** Typed confirm is asked above this many targets (plan 3.7). Same number as the server. */
export const CONFIRM_ABOVE = 10;

const ACTION: Record<BulkForgeAction, { verb: string; button: string; column: string; phrase: string; done: string; past: string }> = {
  approve: { verb: "Approve", button: "Approve", column: "Approve", phrase: "approve", done: "Approved", past: "approved" },
  request_changes: { verb: "Request changes on", button: "Request changes on", column: "Request changes", phrase: "request changes", done: "Changes requested", past: "changes requested" },
  comment: { verb: "Comment on", button: "Comment on", column: "Comment", phrase: "comment", done: "Commented", past: "commented" },
};

export const actionInfo = (a: BulkAction) => ACTION[a as BulkForgeAction] ?? ACTION.comment;

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

export const prCount = (n: number) => plural(n, "pull request", "pull requests");

/** The phrase the preview asks for above 10 targets (the server sends it; this is the fallback text of the hint). */
export const phraseFor = (a: BulkAction) => `${actionInfo(a).phrase} N`;

export const LEFT_OUT: Record<ExcludeReason, string> = {
  not_open: "Not open",
  your_own_pr: "Your own PR",
  draft: "Draft",
  changed_since_check: "Changed since check",
  not_in_cluster: "Not in a cluster",
  deviates: "Deviates from its cluster",
  not_checked: "Not checked",
  representative_not_reviewed: "Representative not reviewed",
  not_sampled: "Not sampled yet",
  ci_failing: "CI failing",
  ci_pending: "CI pending",
  no_ci: "No CI",
  sensitive_path: "Sensitive path",
  paths_not_known: "Paths not known yet",
};

export const leftOutText = (reason: ExcludeReason, detail?: string): string =>
  `${LEFT_OUT[reason] ?? reason}${detail ? `: ${detail}` : ""}`;

/** The short reason of the held box (bulk.html): "deviates", "CI failing", "draft". */
export const heldText = (reason: ExcludeReason): string => {
  if (reason === "deviates") return "deviates";
  const t = LEFT_OUT[reason] ?? reason;
  return /^[A-Z][A-Z]/.test(t) ? t : t.charAt(0).toLowerCase() + t.slice(1);
};

export const CI_VIEW: Record<CiState, { cls: string; glyph: string; title: string }> = {
  success: { cls: "pass", glyph: "✓", title: "CI passing" },
  failure: { cls: "fail", glyph: "✕", title: "CI failing" },
  error: { cls: "fail", glyph: "✕", title: "CI error" },
  pending: { cls: "run", glyph: "●", title: "CI running" },
  none: { cls: "none", glyph: "–", title: "No CI" },
};

export const RISK_VIEW: Record<RiskTier, { cls: string; text: string }> = {
  low: { cls: "low", text: "Low" },
  medium: { cls: "med", text: "Med" },
  high: { cls: "high", text: "High" },
};

/** `github:github.com/acme/api#12` into repo and number; the key itself when it does not parse. */
export function refOfKey(prKey: string): { forge: "github" | "bitbucket"; repo: string; number: string; text: string } {
  const m = /^(\w+):[^/]+\/(.+)#(\d+)$/.exec(prKey);
  const forge = prKey.startsWith("bitbucket") ? "bitbucket" : "github";
  const repo = m?.[2];
  const number = m?.[3];
  if (repo === undefined || number === undefined) return { forge, repo: prKey, number: "", text: prKey };
  return { forge, repo, number, text: `${repo} #${number}` };
}

/** What the Note column says for a target: the server note plus the Bitbucket approve note comment. */
export function targetNote(action: BulkAction, forge: string, note?: string): string {
  const extra = action === "approve" && forge === "bitbucket" ? "+ note comment" : "";
  return [note, extra].filter(Boolean).join(" · ");
}

/** The "What will be posted" line of one forge. */
export function postingText(action: BulkAction, forge: "github" | "bitbucket", n: number): string {
  if (action === "approve") {
    return forge === "github"
      ? `${plural(n, "approval", "approvals")}, sent at a paced rate`
      : `${plural(n, "approval", "approvals")}, each followed by the same short note as a comment`;
  }
  if (action === "request_changes") {
    return `${plural(n, "change request", "change requests")} with the shared comment${forge === "github" ? ", sent at a paced rate" : ""}`;
  }
  return `${plural(n, "comment", "comments")} with the shared comment${forge === "github" ? ", sent at a paced rate" : ""}`;
}

export const STEP_FAILED: Record<BulkStepKind, string> = {
  review: "Review failed",
  verdict: "Verdict failed",
  comment: "Comment failed",
  note: "Note failed",
};

export interface RunTally {
  total: number;
  posted: number;
  failed: number;
  unknown: number;
  /** Items that reached an end state (posted, failed or unknown). */
  processed: number;
}

/** Counts of the items that are targets (left-outs are not part of the progress). */
export function tally(run: BulkRun | undefined): RunTally {
  const items = (run?.items ?? []).filter((i) => !i.leftOut);
  const count = (s: BulkItem["state"]) => items.filter((i) => i.state === s).length;
  const posted = count("posted");
  const failed = count("failed");
  const unknown = count("unknown");
  return { total: items.length, posted, failed, unknown, processed: posted + failed + unknown };
}

/** Seconds a run took (or has taken so far). */
export function elapsedSeconds(run: BulkRun | undefined, now: number): number {
  if (!run) return 0;
  const start = Date.parse(run.createdAt);
  const end = run.finishedAt ? Date.parse(run.finishedAt) : now;
  if (Number.isNaN(start) || Number.isNaN(end)) return 0;
  return Math.max(0, Math.round((end - start) / 1000));
}

/** The failed step of an item, if any. */
export const failedStep = (i: BulkItem) => i.steps.find((s) => s.state === "failed");
