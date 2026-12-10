import { useReviewSummary } from "../../api/ai";
import { ENGINE_LABEL } from "../../api/aiChoice";
import type { PrDetail } from "../../generated/PrDetail";
import { relativeAgo } from "../../shell/time";
import { Markdown } from "./Markdown";

/** Rule 85: a card that arrives with M5 / M6 is an empty box now. */
function LaterCard({ prr, title, ai }: { prr: string; title: string; ai?: boolean }) {
  return (
    <div className="card" data-ui="card" data-surface="panel" data-prr={prr}>
      <div className="ch" data-ui="card-header" data-prr={`${prr}.header`}>
        {ai && <span className="chip ai" data-ui="chip" data-tone="ai" data-prr={`${prr}.header.badge`}>AI</span>}
        <h2 data-prr={`${prr}.header.title`}>{title}</h2>
      </div>
      <div className="cb" data-author={ai ? "ai" : undefined} data-prr={`${prr}.body`}>
        <span data-text="secondary" data-prr={`${prr}.body.empty`}>Comes in a later version</span>
      </div>
    </div>
  );
}

/** The AI card (decision 112): the summary of the latest finished review, marked when the PR has a newer head. */
export function SummaryCard({ prKey, now }: { prKey: string; now: number }) {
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
                {concerns.map((c, i) => (
                  <li key={i} className="cn" style={{ display: "flex", gap: 10, alignItems: "baseline" }} data-prr={`${prr}.concern`}>
                    <span className="step" style={{ minWidth: 22, textAlign: "center", fontSize: 12 }} data-prr={`${prr}.concern.step`}>{i + 1}</span>
                    <span data-prr={`${prr}.concern.text`}>{c}</span>
                  </li>
                ))}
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

export function OverviewTab({ detail, now, prKey }: { detail: PrDetail; now: number; prKey: string }) {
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
        <SummaryCard prKey={prKey} now={now} />
      </div>
      <div className="stack" data-prr="review.overview.column">
        <LaterCard prr="review.overview.intent" title="Intent check" ai />
        <LaterCard prr="review.overview.risk" title="Risk reasons" />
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
