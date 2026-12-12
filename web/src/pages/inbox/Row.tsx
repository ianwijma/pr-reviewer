import type { CSSProperties } from "react";
import type { CiState } from "../../generated/CiState";
import type { MyState } from "../../generated/MyState";
import type { PrAiStatus } from "../../generated/PrAiStatus";
import type { PrSummary } from "../../generated/PrSummary";
import type { ReviewDecision } from "../../generated/ReviewDecision";
import { RowTags } from "../../tags/TagChips";
import { aiRunText } from "../ai/jobFormat";
import { ForgeLogo } from "./ForgeLogo";
import { RISK_CHIP, clusterBadge, riskTitle, shortAge } from "./model";

const CI: Record<CiState, { cls: string; glyph: string; title: string }> = {
  success: { cls: "pass", glyph: "✓", title: "CI passing" },
  failure: { cls: "fail", glyph: "✕", title: "CI failing" },
  error: { cls: "fail", glyph: "✕", title: "CI error" },
  pending: { cls: "run", glyph: "●", title: "CI running" },
  none: { cls: "none", glyph: "–", title: "No CI" },
};

const REVIEW: Record<ReviewDecision, string | null> = {
  approved: "Approved",
  changesRequested: "Changes requested",
  reviewRequired: "Review required",
  none: null,
};

/** Tinted fill per kind, same tones as the mockup chips (low = ok, med = warn, high = bad). */
const REVIEW_TONE: Record<ReviewDecision, { cls: string; tone: string }> = {
  approved: { cls: "low", tone: "low" },
  changesRequested: { cls: "high", tone: "high" },
  reviewRequired: { cls: "med", tone: "med" },
  none: { cls: "outline", tone: "outline" },
};

const MINE: Record<MyState, string | null> = {
  new: "New",
  reviewed: "Reviewed",
  changedSinceReview: "Changed since review",
};

/** Short labels for the flag chip in the AI review · me column (the mockup shows "new" and "changed"). */
const MINE_FLAG: Record<MyState, string> = { new: "new", reviewed: "reviewed", changedSinceReview: "changed" };

const initials = (login: string) => login.replace(/\[bot\]$/, "").slice(0, 2).toUpperCase();

export function Row({
  pr,
  index,
  focused,
  now,
  style,
  onFocus,
  onOpen,
  checked,
  onToggle,
  ai,
  group,
}: {
  pr: PrSummary;
  /** Cluster group this row is listed under (group-by Cluster); its chip is left out, the header names it. */
  group?: number | null;
  /** Latest AI review run of this PR, when it has one. */
  ai?: PrAiStatus;
  index: number;
  focused: boolean;
  /** Ticked for a bulk action (the AI review reads the ticks). */
  checked: boolean;
  /** `range` is true for Shift+click: tick everything from the last ticked row. */
  onToggle: (range: boolean) => void;
  now: number;
  style: CSSProperties;
  onFocus: () => void;
  onOpen: () => void;
}) {
  const ci = CI[pr.ciState];
  const review = REVIEW[pr.reviewDecision];
  const mine = MINE[pr.myState];
  const bot = pr.author.isBot;
  const aiText = aiRunText(ai);
  const risk = pr.risk ? RISK_CHIP[pr.risk.tier] : null;
  const badge = clusterBadge(pr, group);
  return (
    <div
      className={`row${focused ? " cur" : ""}`}
      role="option"
      aria-selected={focused}
      style={style}
      onClick={onFocus}
      data-index={index}
      data-key={pr.prKey}
      data-current={focused ? "" : undefined}
      data-alt={index % 2 === 1 ? "" : undefined}
      data-unread={pr.myState === "new" ? "" : undefined}
      data-forge={pr.ref.forge === "bitbucket" ? "bb" : "gh"}
      data-risk={risk?.cls ?? "none"}
      data-ci={ci.cls}
      data-ai="unreviewed"
      data-author-kind={bot ? "bot" : "human"}
      data-prr="inbox.list.row"
    >
      <span
        className={`cb${checked ? " on" : ""}`}
        role="checkbox"
        aria-checked={checked}
        aria-label={`Select ${pr.repo} #${pr.ref.number}`}
        data-ui="checkbox"
        data-checked={checked ? "" : undefined}
        onClick={(e) => {
          e.stopPropagation();
          onToggle(e.shiftKey);
        }}
        data-prr="inbox.list.row.checkbox"
      >
        {checked && <span data-prr="inbox.list.row.checkbox.glyph">✓</span>}
      </span>
      <ForgeLogo forge={pr.ref.forge} prr="inbox.list.row.forge" />
      <div className="title" data-prr="inbox.list.row.title">
        <span className="ttl" data-prr="inbox.list.row.title.main">
          <span className="repo" data-prr="inbox.list.row.title.repo">{pr.repo} #{pr.ref.number}</span>
          <b className="cursor-pointer" onClick={onOpen} data-prr="inbox.list.row.title.text">{pr.title}</b>
        </span>
        <RowTags tags={pr.localTags} labels={pr.labels} />
        {badge && (
          <span className="chip acc cluster" data-ui="chip" data-tone="accent" title={badge.all} aria-label={`Cluster: ${badge.all.replace(/\n/g, ", ")}`} data-prr="inbox.list.row.title.cluster">
            <span className="tx truncate" data-prr="inbox.list.row.title.cluster.text">{badge.text}</span>
            {badge.more > 0 && <span className="more" data-prr="inbox.list.row.title.cluster.more">+{badge.more}</span>}
          </span>
        )}
        {pr.draft &&<span className="chip outline" data-ui="chip" data-tone="outline" data-prr="inbox.list.row.title.draft">Draft</span>}
        {pr.watchedBy.length > 0 && (
          <span
            className="chip outline watched"
            data-ui="chip"
            data-tone="outline"
            title={pr.watchedBy.map((w) => `${w.group}: ${w.person}`).join("\n")}
            aria-label={pr.watchedBy.map((w) => `${w.group}: ${w.person}`).join(", ")}
            data-prr="inbox.list.row.title.watched"
          >
            <span className="tx" data-prr="inbox.list.row.title.watched.text">{pr.watchedBy[0]?.group}</span>
            {pr.watchedBy.length > 1 && <span className="more" data-prr="inbox.list.row.title.watched.more">+{pr.watchedBy.length - 1}</span>}
          </span>
        )}
        {review && <span className={`chip ${REVIEW_TONE[pr.reviewDecision].cls}`} data-ui="chip" data-tone={REVIEW_TONE[pr.reviewDecision].tone} data-prr="inbox.list.row.title.review">{review}</span>}
      </div>
      <div className="who" data-prr="inbox.list.row.author">
        {bot ? (
          <span className="avatar bot" data-ui="avatar" data-kind="bot" title="Bot" aria-label="bot" data-prr="inbox.list.row.author.avatar">⚙</span>
        ) : (
          <span className="avatar" data-ui="avatar" data-prr="inbox.list.row.author.avatar">{initials(pr.author.login)}</span>
        )}
        <span className="nm" data-prr="inbox.list.row.author.name">{pr.author.login}</span>
        {pr.externalContributor && (
          <span
            className="chip outline external"
            data-ui="chip"
            data-tone="outline"
            title="External contributor"
            aria-label="External contributor"
            data-prr="inbox.list.row.author.external"
          >
            ext
          </span>
        )}
      </div>
      <div className="sz" title={`${pr.filesCount} files`} data-prr="inbox.list.row.size">
        <span className="add" data-ui="stat-add" data-prr="inbox.list.row.size.added">+{pr.additions}</span>{" "}
        <span className="del" data-ui="stat-del" data-prr="inbox.list.row.size.removed">−{pr.deletions}</span>
      </div>
      {risk ? (
        <span className={`chip ${risk.cls}`} data-ui="chip" data-tone={risk.cls} title={riskTitle(pr.risk)} data-prr="inbox.list.row.risk">{risk.short}</span>
      ) : (
        <span data-text="secondary" title={riskTitle(pr.risk)} data-prr="inbox.list.row.risk">—</span>
      )}
      <span className={`ci ${ci.cls}`} data-ui="ci" data-ci={ci.cls} title={ci.title} data-prr="inbox.list.row.ci">{ci.glyph}</span>
      <div data-prr="inbox.list.row.ai">
        {aiText ? (
          <span
            className={`chip ${ai?.state === "failed" ? "high" : "ai"}`}
            data-ui="chip"
            data-tone={ai?.state === "failed" ? "high" : "ai"}
            data-state={ai?.state}
            data-prr="inbox.list.row.ai.badge"
          >
            {aiText.inbox}
          </span>
        ) : (
          <span className="noai" data-prr="inbox.list.row.ai.unreviewed">not reviewed by AI yet</span>
        )}
        {mine && (
          <>
            {" "}
            <span className={`chip ${pr.myState === "reviewed" ? "outline" : "acc"}`} data-ui="chip" data-tone={pr.myState === "reviewed" ? "outline" : "accent"} data-state={pr.myState} title={mine} data-prr="inbox.list.row.ai.flag">{MINE_FLAG[pr.myState]}</span>
          </>
        )}
      </div>
      <span className="age" data-prr="inbox.list.row.age">{shortAge(pr.createdAt, now)}</span>
      <span className="age mini" data-prr="inbox.list.row.comments">💬 {pr.commentsCount}</span>
    </div>
  );
}
