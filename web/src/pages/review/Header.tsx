import { usePrAiStatus } from "../../api/ai";
import { ENGINE_LABEL } from "../../api/aiChoice";
import { modeTooltip, useCheckoutStatus } from "../../api/checkout";
import { AuthorChip } from "../../chips/AuthorChip";
import { authorChips } from "../../chips/authorChips";
import type { PrDetail } from "../../generated/PrDetail";
import { aiRunText } from "../ai/jobFormat";
import { relativeAgo } from "../../shell/time";
import { ForgeLogo } from "../inbox/ForgeLogo";
import { RISK_CHIP, riskTitle } from "../inbox/model";
import {
  ciHeadline,
  conversationCount,
  mergeLine,
  openTasks,
  REVIEWER_LABEL,
  reviewerName,
  reviewTabs,
  TAB_LABEL,
  type ReviewTab,
} from "./model";
import { MoreMenu } from "./MoreMenu";
import { ActionButton, Avatar, Stat } from "./parts";
import { TagRow } from "./TagRow";
import { OWN_PR_TIP, viewerIsAuthor } from "./writeModel";

const STATE_CHIP = {
  open: { text: "Open", tone: "low" },
  merged: { text: "Merged", tone: "accent" },
  closed: { text: "Closed", tone: "high" },
} as const;

const TAB_KEY: Record<ReviewTab, string> = { overview: "1", files: "2", conversation: "3", checks: "4", tasks: "5" };

export interface HeaderProps {
  detail: PrDetail;
  prKey: string;
  tab: ReviewTab;
  onTab: (tab: ReviewTab) => void;
  /** Cluster mode (`?cluster=<id>`): the cluster this PR was opened from. */
  cluster?: { title: string; onBack: () => void };
  now: number;
  viewed: { done: number; total: number };
  /** A newer head arrived while the screen was open (B16). */
  updated: boolean;
  onAckUpdated: () => void;
  /** Open the submit dialog preselected (Approve, Request changes) or the merge dialog. */
  onApprove: () => void;
  onRequestChanges: () => void;
  onMerge: () => void;
}

export function Header({ detail, prKey, tab, onTab, cluster, now, viewed, updated, onAckUpdated, onApprove, onRequestChanges, onMerge }: HeaderProps) {
  const s = detail.summary;
  const open = s.state === "open";
  const own = viewerIsAuthor(detail);
  const state = STATE_CHIP[s.state];
  const ci = ciHeadline(detail.checks);
  const ai = usePrAiStatus().status(prKey);
  const aiText = aiRunText(ai);
  const checkout = useCheckoutStatus(prKey).data;
  const pct = viewed.total > 0 ? Math.round((viewed.done / viewed.total) * 100) : 0;
  const tabHref = (t: ReviewTab) => `/pr/${encodeURIComponent(prKey)}?tab=${t}`;
  return (
    <div className="phead" data-prr="review.header">
      {cluster && (
        <div className="l2" role="navigation" aria-label="Cluster" data-prr="review.header.cluster">
          <span data-text="secondary" data-prr="review.header.cluster.title">Cluster: {cluster.title}</span>
          {" · "}
          <button type="button" className="chip outline" data-ui="chip" data-tone="outline" onClick={cluster.onBack} data-prr="review.header.cluster.back">
            Back to cluster
          </button>
        </div>
      )}
      <div className="l1" data-prr="review.header.title-row">
        <ForgeLogo forge={s.ref.forge} prr="review.header.forge" />
        <span className="mono" data-text="secondary" data-prr="review.header.ref">{s.repo} #{s.ref.number}</span>
        <h1 className="min-w-0 truncate" title={s.title} data-prr="review.header.title">{s.title}</h1>
        <span className={`chip ${state.tone === "accent" ? "acc" : state.tone}`} data-ui="chip" data-tone={state.tone} data-prr="review.header.state">{state.text}</span>
        {s.draft && <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="review.header.draft">Draft</span>}
        {updated && (
          <button
            type="button"
            className="chip acc"
            data-ui="chip"
            data-tone="accent"
            role="status"
            title="New commits arrived. Click to dismiss."
            onClick={onAckUpdated}
            data-prr="review.header.updated"
          >
            Updated
          </button>
        )}
        <span className={`chip ${RISK_CHIP[detail.risk.tier].cls}`} data-ui="chip" data-tone={RISK_CHIP[detail.risk.tier].cls} title={riskTitle(detail.risk)} data-prr="review.header.risk">{RISK_CHIP[detail.risk.tier].long} risk</span>
        <span
          className={`chip ${checkout?.mode === "checkout" ? "low" : "outline"}`}
          data-ui="chip"
          data-tone={checkout?.mode === "checkout" ? "low" : "outline"}
          title={checkout ? modeTooltip(checkout) : "API only"}
          data-prr="review.header.mode"
        >
          {checkout?.mode === "checkout" ? "Checkout" : "API only"}
        </span>
        <span className="spacer" data-prr="review.header.spacer" />
        <ActionButton prr="review.header.action.approve" variant="ok" keyHint="⇧A" disabled={!open || own} title={own ? OWN_PR_TIP : undefined} onClick={onApprove}>Approve…</ActionButton>
        <ActionButton prr="review.header.action.request-changes" variant="danger" keyHint="⇧R" disabled={!open || own} title={own ? OWN_PR_TIP : undefined} onClick={onRequestChanges}>Request changes…</ActionButton>
        <ActionButton prr="review.header.action.merge" variant="ghost" keyHint="⇧M" disabled={!open} title={open ? undefined : "Only an open pull request can be merged"} onClick={onMerge}>Merge…</ActionButton>
        <MoreMenu detail={detail} prKey={prKey} />
      </div>
      <div className="l2" data-prr="review.header.meta-row">
        <span data-prr="review.header.branches">
          <span className="mono" data-prr="review.header.branches.head">{detail.headRef}</span> →{" "}
          <span className="mono" data-prr="review.header.branches.base">{detail.baseRef}</span>
        </span>
        <span data-prr="review.header.author">{s.author.login} · {relativeAgo(Date.parse(s.createdAt), now)}</span>
        {authorChips(s).map((kind) => (
          <AuthorChip key={kind} kind={kind} variant="full" prr={`review.header.author.${kind}`} />
        ))}
        <span data-prr="review.header.stats">
          <Stat add={s.additions} del={s.deletions} prr="review.header.stats" /> · {detail.changedFiles} files
        </span>
        <span data-prr="review.header.checks">
          <span className={`ci ${ci.cls}`} data-ui="ci" data-ci={ci.cls} data-prr="review.header.checks.icon">{ci.glyph}</span> {ci.text}
        </span>
        <span data-prr="review.header.mergeable">
          {openTasks(detail.tasks).length > 0 && (
            <>
              <span data-ui="warn-text" data-prr="review.header.mergeable.warn">
                {openTasks(detail.tasks).length} open task{openTasks(detail.tasks).length === 1 ? "" : "s"}
              </span>
              {" · "}
            </>
          )}
          {mergeLine(detail)}
        </span>
        <span data-prr="review.header.reviewers">
          Reviewers:{" "}
          {detail.reviewers.length === 0 && <span data-text="secondary" data-prr="review.header.reviewers.none">none</span>}
          {detail.reviewers.map((r, i) => (
            <span key={r.login} data-state={r.state} data-prr="review.header.reviewers.item">
              {i > 0 && " · "}
              <Avatar login={r.login} mine={r.isMe} bot={r.isBot} prr="review.header.reviewers.avatar" />
              {!r.isMe && <span className="sr-only" data-prr="review.header.reviewers.name">{reviewerName(r)}</span>}{" "}
              <span data-prr="review.header.reviewers.state">{REVIEWER_LABEL[r.state]}</span>
            </span>
          ))}
        </span>
        <span
          className={`chip ${ai?.state === "failed" ? "high" : "ai"}`}
          data-ui="chip"
          data-tone={ai?.state === "failed" ? "high" : "ai"}
          data-state={aiText ? ai?.state : "none"}
          title={aiText ? `Latest AI review run: ${ENGINE_LABEL[ai!.engine]}` : "No AI review run yet"}
          data-prr="review.header.ai-status"
        >
          {aiText ? `${aiText.header} · ${ENGINE_LABEL[ai!.engine]}` : "AI review · not started"}
        </span>
      </div>
      <TagRow detail={detail} prKey={prKey} />
      <nav className="tabs" aria-label="PR tabs" data-prr="review.tabs">
        {reviewTabs(detail.caps).map((t) => (
          <a
            key={t}
            href={tabHref(t)}
            aria-current={t === tab ? "true" : "false"}
            data-current={t === tab ? "" : undefined}
            data-ui="tab"
            data-tab={t}
            onClick={(e) => {
              e.preventDefault();
              onTab(t);
            }}
            data-prr="review.tabs.tab"
          >
            <span data-prr="review.tabs.tab.label">{TAB_LABEL[t]}</span>
            {t === "files" && <span className="chip" data-ui="chip" data-prr="review.tabs.tab.count">{detail.changedFiles}</span>}
            {t === "conversation" && <span className="chip" data-ui="chip" data-prr="review.tabs.tab.count">{conversationCount(detail)}</span>}
            {t === "tasks" && openTasks(detail.tasks).length > 0 && (
              <span className="chip warn" data-ui="chip" data-tone="warn" title={`${openTasks(detail.tasks).length} open tasks`} data-prr="review.tabs.tab.count">{openTasks(detail.tasks).length}</span>
            )}
            <span className="kbd" data-ui="keycap" data-prr="review.tabs.tab.key">{TAB_KEY[t]}</span>
          </a>
        ))}
        <span className="spacer flex-1" data-prr="review.tabs.spacer" />
        <span data-text="secondary" style={{ alignSelf: "center", fontSize: 12 }} data-prr="review.tabs.progress">
          Viewed {viewed.done} of {viewed.total}{" "}
          <span className="progress" data-ui="progress" style={{ display: "inline-block", verticalAlign: "middle" }} data-prr="review.tabs.progress.bar">
            <i data-ui="progress-fill" style={{ width: `${pct}%` }} data-prr="review.tabs.progress.bar.fill" />
          </span>
        </span>
      </nav>
    </div>
  );
}
