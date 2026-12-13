import { useReviewSummary } from "../../api/ai";
import { ENGINE_LABEL } from "../../api/aiChoice";
import type { IntentVerdict } from "../../generated/IntentVerdict";
import type { PrDetail } from "../../generated/PrDetail";
import type { Risk } from "../../generated/Risk";
import type { RiskReasonKind } from "../../generated/RiskReasonKind";
import { RISK_CHIP } from "../inbox/model";
import { relativeAgo } from "../../shell/time";
import { Markdown } from "./Markdown";

const INTENT_LABEL: Record<IntentVerdict, { text: string; tone: "low" | "med" | "outline" }> = {
  matches: { text: "Matches description", tone: "low" },
  more: { text: "Does more than described", tone: "med" },
  unclear: { text: "Unclear", tone: "outline" },
};

/** The AI intent check (decision 144): does the diff match the PR text? Hidden while there is no intent. */
export function IntentCard({ prKey }: { prKey: string }) {
  const prr = "review.overview.intent";
  const intent = useReviewSummary(prKey).data?.intent;
  if (!intent) return null;
  const v = INTENT_LABEL[intent.verdict];
  return (
    <div className="card" data-ui="card" data-surface="panel" data-prr={prr}>
      <div className="ch" data-ui="card-header" data-prr={`${prr}.header`}>
        <span className="chip ai" data-ui="chip" data-tone="ai" data-prr={`${prr}.header.badge`}>AI</span>
        <h2 data-prr={`${prr}.header.title`}>Intent check</h2>
      </div>
      <div className="cb" data-author="ai" data-prr={`${prr}.body`}>
        <div className="intent" style={{ display: "grid", gap: 6, fontSize: 13, lineHeight: 1.5 }} data-prr={`${prr}.result`}>
          <div className="row" style={{ display: "flex", alignItems: "center", gap: 8 }} data-prr={`${prr}.result.row`}>
            <span className={`chip ${v.tone}`} data-ui="chip" data-tone={v.tone} data-prr={`${prr}.result.verdict`}>{v.text}</span>
          </div>
          {intent.note.trim() && <span data-prr={`${prr}.result.text`}>{intent.note}</span>}
        </div>
      </div>
    </div>
  );
}

/** Chip heading and tone per reason kind; Files rows sit under Size (spec 4). */
const RISK_ROW: Record<RiskReasonKind, { chip: string; tone: "med" | "high" }> = {
  size: { chip: "Size", tone: "med" },
  files: { chip: "Size", tone: "med" },
  sensitive: { chip: "Sensitive path", tone: "high" },
  tests: { chip: "Tests", tone: "med" },
  ci: { chip: "CI", tone: "high" },
  author: { chip: "Author", tone: "med" },
};
const RISK_ORDER: RiskReasonKind[] = ["size", "files", "sensitive", "tests", "ci", "author"];

/** "Why it is high risk": one row per scored factor (A3). */
export function RiskCard({ risk }: { risk: Risk }) {
  const prr = "review.overview.risk";
  const tier = RISK_CHIP[risk.tier];
  const reasons = [...risk.reasons].sort((a, b) => RISK_ORDER.indexOf(a.kind) - RISK_ORDER.indexOf(b.kind));
  return (
    <div className="card" data-ui="card" data-surface="panel" data-prr={prr}>
      <div className="ch" data-ui="card-header" data-prr={`${prr}.header`}>
        <h2 data-prr={`${prr}.header.title`}>Why it is {tier.long.toLowerCase()} risk</h2>
        <span className={`chip ${tier.cls}`} data-ui="chip" data-tone={tier.cls} data-prr={`${prr}.header.chip`}>{tier.short}</span>
      </div>
      <div className="cb" style={{ gap: 0 }} data-prr={`${prr}.body`}>
        {reasons.length === 0 ? (
          <span data-text="secondary" data-prr={`${prr}.body.empty`}>No risk factors found.</span>
        ) : (
          <div className="rk" style={{ display: "grid", gap: 8 }} data-prr={`${prr}.list`}>
            {reasons.map((r, i) => (
              <div className="r" key={i} style={{ display: "flex", gap: 10, alignItems: "baseline" }} data-kind={r.kind} data-prr={`${prr}.item`}>
                <span className={`chip ${RISK_ROW[r.kind].tone}`} data-ui="chip" data-tone={RISK_ROW[r.kind].tone} data-prr={`${prr}.item.chip`}>{RISK_ROW[r.kind].chip}</span>
                <span className="t" data-prr={`${prr}.item.text`}>{r.label}</span>
              </div>
            ))}
          </div>
        )}
        {!risk.pathsKnown && (
          <small data-text="secondary" data-prr={`${prr}.body.note`}>Files not loaded yet, so path factors are not counted.</small>
        )}
      </div>
    </div>
  );
}

/** The AI card (decision 112): the summary of the latest finished review, marked when the PR has a newer head. */
export function SummaryCard({ prKey, now, onOpenConcern, concernCounts }: { prKey: string; now: number; onOpenConcern?: (index: number) => void; concernCounts?: readonly number[] }) {
  const prr = "review.overview.summary";
  const data = useReviewSummary(prKey).data;
  const text = data?.summary?.trim();
  const concerns = data?.concerns ?? [];
  const run = data?.run;
  const ranAt = run?.finishedAt ?? run?.queuedAt;
  return (
    <div className="card" data-ui="card" data-surface="panel" data-prr={prr}>
      <div className="ch" data-ui="card-header" data-prr={`${prr}.header`}>
        <span className="chip ai" data-ui="chip" data-tone="ai" data-prr={`${prr}.header.badge`}>AI</span>
        <h2 data-prr={`${prr}.header.title`}>What changed, by concern</h2>
        <span className="spacer flex-1" data-prr={`${prr}.header.spacer`} />
        {text && data?.outdated && (
          <span className="chip warn" data-ui="chip" data-tone="warn" title="The PR has a newer commit than this review" data-prr={`${prr}.header.outdated`}>outdated</span>
        )}
        {text && run && (
          <span data-text="secondary" style={{ fontSize: 12 }} data-prr={`${prr}.header.run`}>
            {ENGINE_LABEL[run.engine]}
            {ranAt ? ` · ${relativeAgo(Date.parse(ranAt), now)}` : ""}
          </span>
        )}
      </div>
      <div className="cb" data-author="ai" data-prr={`${prr}.body`}>
        {text ? (
          <>
            <div className="md" data-prr={`${prr}.markdown`}>
              <Markdown text={text} prr={`${prr}.markdown`} />
            </div>
            {concerns.length > 0 && (
              <ol style={{ listStyle: "none", margin: 0, padding: 0, display: "grid", gap: 8 }} aria-label="Main concerns" data-prr={`${prr}.concerns`}>
                {concerns.map((c, i) => {
                  // The files in the concern's group of the Files tab when known, else what the AI listed.
                  const n = data?.outdated ? 0 : (concernCounts?.[i] ?? data?.concernFiles?.[i]?.length ?? 0);
                  const go = n > 0 && onOpenConcern ? () => onOpenConcern(i) : undefined;
                  return (
                    <li key={i} className="cn" data-prr={`${prr}.concern`}>
                      {(() => {
                        const inner = (
                          <>
                            <span className="step" style={{ minWidth: 22, textAlign: "center", fontSize: 12 }} data-prr={`${prr}.concern.step`}>{i + 1}</span>
                            <span className="flex-1" data-prr={`${prr}.concern.text`}>{c}</span>
                            {go && (
                              <span className="files" data-ui="link" style={{ whiteSpace: "nowrap", fontSize: 12 }} data-prr={`${prr}.concern.files`}>
                                {n === 1 ? "1 file →" : `${n} files →`}
                              </span>
                            )}
                          </>
                        );
                        const row = { display: "flex", gap: 10, alignItems: "baseline" } as const;
                        return go ? (
                          <button
                            type="button"
                            onClick={go}
                            style={{ ...row, width: "100%", padding: 0, border: 0, background: "none", font: "inherit", color: "inherit", textAlign: "left", cursor: "pointer" }}
                            data-prr={`${prr}.concern.open`}
                          >
                            {inner}
                          </button>
                        ) : (
                          <div style={row} data-prr={`${prr}.concern.row`}>{inner}</div>
                        );
                      })()}
                    </li>
                  );
                })}
              </ol>
            )}
          </>
        ) : (
          <span data-text="secondary" data-prr={`${prr}.body.empty`}>No AI review yet. Start one to get a summary here.</span>
        )}
      </div>
    </div>
  );
}

export function OverviewTab({ detail, now, prKey, onOpenConcern, concernCounts }: { detail: PrDetail; now: number; prKey: string; onOpenConcern?: (index: number) => void; concernCounts?: readonly number[] }) {
  const s = detail.summary;
  return (
    <div className="grid ov" data-prr="review.grid">
      <div className="stack" data-prr="review.overview.column">
        <div className="card" data-ui="card" data-surface="panel" data-prr="review.overview.description">
          <div className="ch" data-ui="card-header" data-prr="review.overview.description.header">
            <h2 data-prr="review.overview.description.header.title">Description</h2>
            <span className="spacer flex-1" data-prr="review.overview.description.header.spacer" />
            <span data-text="secondary" style={{ fontSize: 12 }} data-prr="review.overview.description.header.author">
              {s.author.login} · {relativeAgo(Date.parse(s.createdAt), now)}
            </span>
          </div>
          <div className="cb" data-prr="review.overview.description.body">
            {detail.body.trim() ? (
              <div className="md" data-prr="review.overview.description.markdown">
                <Markdown text={detail.body} prr="review.overview.description.markdown" />
              </div>
            ) : (
              <span data-text="secondary" data-prr="review.overview.description.empty">No description.</span>
            )}
          </div>
        </div>
        <SummaryCard prKey={prKey} now={now} onOpenConcern={onOpenConcern} concernCounts={concernCounts} />
      </div>
      <div className="stack" data-prr="review.overview.column">
        <IntentCard prKey={prKey} />
        <RiskCard risk={detail.risk} />
        <div className="card" data-ui="card" data-surface="panel" data-prr="review.overview.issue">
          <div className="ch" data-ui="card-header" data-prr="review.overview.issue.header">
            <h2 data-prr="review.overview.issue.header.title">Linked issue{detail.linkedIssues.length > 1 ? "s" : ""}</h2>
          </div>
          <div className="cb" data-prr="review.overview.issue.body">
            {detail.linkedIssues.length === 0 && (
              <span data-text="secondary" data-prr="review.overview.issue.empty">No linked issue found.</span>
            )}
            {detail.linkedIssues.map((i) => (
              <div className="issue" key={i.number} data-prr="review.overview.issue.item">
                <span className={`chip ${i.state.toLowerCase() === "open" ? "low" : "outline"}`} data-ui="chip" data-tone={i.state.toLowerCase() === "open" ? "low" : "outline"} data-prr="review.overview.issue.item.state">
                  {i.state.toLowerCase() === "open" ? "Open" : "Closed"}
                </span>
                <span className="mono" data-prr="review.overview.issue.item.ref">#{i.number}</span>
                <span data-prr="review.overview.issue.item.title">{i.title}</span>
                <span className="spacer flex-1" data-prr="review.overview.issue.item.spacer" />
                <a href={i.url} target="_blank" rel="noopener noreferrer" data-ui="link" data-prr="review.overview.issue.item.link">Open ↗</a>
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
