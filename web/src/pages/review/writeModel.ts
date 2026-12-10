import type { Draft } from "../../generated/Draft";
import type { MergeMethod } from "../../generated/MergeMethod";
import type { PrDetail } from "../../generated/PrDetail";
import type { ReviewInfo } from "../../generated/ReviewInfo";
import type { ReviewVerdict } from "../../generated/ReviewVerdict";

/**
 * A draft that failed, or whose post had an ambiguous outcome: the server leaves it in `posting`
 * with `error` set (and frees it at once), so it reads and acts exactly like `failed`.
 */
export const isFailed = (d: Pick<Draft, "state" | "error">): boolean =>
  d.state === "failed" || (d.state === "posting" && !!d.error);

/** `path:line`, `path:start-line` for a range, or the bare path for a file comment. */
export function draftLocation(d: Pick<Draft, "path" | "line" | "startLine" | "subject">): string {
  if (d.subject === "file" || d.line == null) return d.path;
  return d.startLine != null && d.startLine !== d.line ? `${d.path}:${d.startLine}-${d.line}` : `${d.path}:${d.line}`;
}

export const firstLine = (body: string): string => body.split("\n").find((l) => l.trim() !== "")?.trim() ?? "";

/** The server's note is markdown (`_text_`); the UI shows it in italics already. */
export const noteText = (note: string | undefined): string =>
  (note ?? "_Posted with prr · AI-assisted review_").replace(/^_+|_+$/g, "");

/**
 * Draft with AI (M6 A8): the text fills an empty summary box, or goes after a blank line when the box
 * has text. It never overwrites what the reviewer wrote (like decision 123).
 */
export function mergeDraftText(current: string, text: string): string {
  const add = text.trim();
  if (current.trim() === "") return add;
  return `${current.trimEnd()}\n\n${add}`;
}

/** GitHub refuses approving or requesting changes on your own pull request. */
export const viewerIsAuthor = (d: PrDetail): boolean => d.summary.author.login === d.viewer;

/** Why a stale draft is not posted (decision 92). */
export const STALE_REASON = "Written on an older commit; move it to the new head first";

/** The viewer's own latest approval or change request, the one "Withdraw" dismisses (decision 93). */
export function withdrawableReview(d: PrDetail): ReviewInfo | undefined {
  if (!d.canDismiss) return undefined;
  // A plain comment review does not change the viewer's standing, so it does not count here.
  const mine = d.reviews.filter(
    (r) => r.author.toLowerCase() === d.viewer.toLowerCase() && r.state !== "commented" && r.state !== "requested",
  );
  const latest = mine[mine.length - 1];
  return latest && (latest.state === "approved" || latest.state === "changesRequested") ? latest : undefined;
}

/**
 * Forges without an atomic review withdraw by a call of its own (`POST /withdraw`); it is offered
 * per my participant state: approved or changes requested.
 */
export function withdrawableVerdict(d: PrDetail): "approve" | "requestChanges" | undefined {
  if (d.caps.atomicReview) return undefined;
  const me = d.reviewers.find((r) => r.isMe);
  return me?.state === "approved" ? "approve" : me?.state === "changesRequested" ? "requestChanges" : undefined;
}

export const OWN_PR_TIP = "You cannot approve or request changes on your own pull request";

export const VERDICT_LABEL: Record<ReviewVerdict, string> = {
  approve: "Approve",
  requestChanges: "Request changes",
  comment: "Comment only",
};

export const VERDICT_KEY: Record<ReviewVerdict, string> = { approve: "a", requestChanges: "r", comment: "m" };

export const asVerdict = (v: string | undefined): ReviewVerdict | undefined =>
  v === "approve" || v === "requestChanges" || v === "comment" ? v : undefined;

/** "Approve and post 4 comments", "Post review with 1 comment", "Approve". */
export function submitLabel(verdict: ReviewVerdict, comments: number): string {
  const n = `${comments} comment${comments === 1 ? "" : "s"}`;
  if (verdict === "comment") return comments > 0 ? `Post review with ${n}` : "Post review";
  const v = VERDICT_LABEL[verdict];
  return comments > 0 ? `${v} and post ${n}` : v;
}

export const METHOD_NAME: Record<MergeMethod, string> = {
  squash: "Squash and merge",
  rebase: "Rebase and merge",
  merge: "Create a merge commit",
  // Bitbucket strategies; the merge dialog gets its Bitbucket copy in M4 step 13.
  fastForward: "Fast-forward",
  squashFastForward: "Squash, fast-forward",
  rebaseFastForward: "Rebase, fast-forward",
  rebaseMerge: "Rebase, merge commit",
};

/**
 * `MergeTexts` has one text per kind of commit the merge writes: the squash text for a method that
 * squashes, the merge-commit text for a method that adds a merge commit (also Bitbucket's
 * "rebase, merge commit"), the rebase text for a plain rebase.
 */
export function textKey(m: MergeMethod): "merge" | "squash" | "rebase" {
  if (m === "squash" || m === "squashFastForward") return "squash";
  if (m === "rebase" || m === "rebaseFastForward") return "rebase";
  return "merge";
}

/** Methods that write a commit whose message the user can set (a plain rebase or fast-forward writes none). */
export const methodUsesMessage = (m: MergeMethod): boolean =>
  m === "merge" || m === "squash" || m === "rebaseMerge" || m === "squashFastForward";

export function methodHint(m: MergeMethod, commits: number, base: string): string {
  const n = `${commits} commit${commits === 1 ? "" : "s"}`;
  const all = commits === 1 ? "the commit" : `all ${commits} commits`;
  switch (m) {
    case "squash":
      return `${n} become${commits === 1 ? "s" : ""} one commit on ${base}`;
    case "rebase":
      return `Replays ${all} on top of ${base}`;
    case "fastForward":
      return `Moves ${base} forward to ${all}, no merge commit`;
    case "squashFastForward":
      return `${n} become${commits === 1 ? "s" : ""} one commit, then ${base} moves forward`;
    case "rebaseFastForward":
      return `Replays ${all} on top of ${base}, then ${base} moves forward`;
    case "rebaseMerge":
      return `Replays ${all} on top of ${base} and adds a merge commit`;
    default:
      return `Keeps ${all} and adds a merge commit on ${base}`;
  }
}

/**
 * What a forge without an atomic review posts, in order (M4 spec 7.1): the line comments, the summary as
 * a PR comment, the verdict call, and the verdict note as a short PR comment (always for an approval,
 * decision 11; for a change request only without a summary, decision 24).
 */
export function sequence(verdict: ReviewVerdict, drafts: number, hasSummary: boolean) {
  const verdictStep = verdict !== "comment";
  const noteStep = verdict === "approve" || (verdict === "requestChanges" && !hasSummary);
  return {
    drafts,
    summary: hasSummary,
    verdict: verdictStep,
    note: noteStep,
    /** The PR comments the run writes: drafts, summary and note. */
    comments: drafts + (hasSummary ? 1 : 0) + (noteStep ? 1 : 0),
  };
}

export const VERDICT_STEP_LABEL: Record<ReviewVerdict, string> = {
  approve: "Approval",
  requestChanges: "Change request",
  comment: "Comment only",
};

export const CONTENTS_WRITE_MESSAGE =
  "Your token lacks Contents: write (for merging). Add it to the token on GitHub, then replace the token in Settings > Accounts.";

/** True while the cursor is in a field where plain letters are typing. */
export const isTyping = (t: EventTarget | null): boolean =>
  t instanceof HTMLElement && (t.isContentEditable || t.matches("input, textarea, select"));
