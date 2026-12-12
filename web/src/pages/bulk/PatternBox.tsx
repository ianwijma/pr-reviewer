import { useState } from "react";
import { useJob } from "../../api/ai";
import { ENGINE_LABEL } from "../../api/aiChoice";
import type { ClusterDetail } from "../../generated/ClusterDetail";
import { relativeAgo, useNow } from "../../shell/time";
import { parseSummary, signatureChips } from "./clusterModel";
import { SummarizeConfirm } from "./SummarizeConfirm";

/**
 * The pattern box (bulk.html): the deterministic signature always, the AI summary only when I started
 * it. AI colour is used here and nowhere else on the screen. The text is never posted and never
 * copied into the shared comment (decision 14).
 */
export function PatternBox({ detail }: { detail: ClusterDetail }) {
  const now = useNow();
  const [asking, setAsking] = useState(false);
  const job = useJob(detail.summaryRunId ?? null);
  const run = detail.summaryRunId !== undefined ? job.data?.run : undefined;
  const rep = detail.members.find((m) => m.isRepresentative);
  const out = run?.state === "done" ? parseSummary(run.summary) : null;
  const working = run?.state === "queued" || run?.state === "running";
  // The summary was made for another head than the representative has now.
  const stale = !!run && !!rep && run.headSha !== rep.headSha;
  const age = run?.finishedAt ? relativeAgo(Date.parse(run.finishedAt), now) : null;
  const failed = run?.state === "failed" || run?.state === "cancelled";
  const label = working ? "Summarizing…" : out || failed ? "Run again" : "Summarize with AI";

  return (
    <div className="card" data-ui="card" data-author={out ? "ai" : undefined} data-state={working ? "running" : out ? "done" : failed ? "failed" : "none"} data-prr="bulk.detail.summary">
      <div className="ch" data-ui="card-header" data-prr="bulk.detail.summary.header">
        {(out || working) && <span className="chip ai" data-ui="chip" data-tone="ai" data-prr="bulk.detail.summary.header.badge">AI</span>}
        <span data-prr="bulk.detail.summary.header.title">Pattern summary</span>
        <span className="spacer" style={{ flex: 1 }} data-prr="bulk.detail.summary.header.spacer" />
        <button
          type="button"
          className="btn sm"
          data-ui="button"
          data-size="sm"
          disabled={working}
          onClick={() => setAsking(true)}
          data-prr="bulk.detail.summary.action"
        >
          {label}
        </button>
      </div>
      <div className="cb2" data-prr="bulk.detail.summary.body">
        {out ? (
          <div data-prr="bulk.detail.summary.body.text">
            {out.summary}
            {out.differences.length > 0 && (
              <ul className="diffs" data-prr="bulk.detail.summary.body.differences">
                {out.differences.map((d) => (
                  <li key={d.pr} data-prr="bulk.detail.summary.body.differences.item">
                    <span className="mono" data-prr="bulk.detail.summary.body.differences.item.ref">{d.pr}</span> {d.note}
                  </li>
                ))}
              </ul>
            )}
          </div>
        ) : working ? (
          <span data-text="secondary" data-prr="bulk.detail.summary.body.working">The AI is reading the representative and the results of the check.</span>
        ) : failed ? (
          <span data-ui="warn-text" role="alert" data-prr="bulk.detail.summary.body.error">{run?.error ?? "The summary did not finish"}</span>
        ) : (
          <span data-text="secondary" data-prr="bulk.detail.summary.body.empty">No AI summary yet. It only starts when you press the button.</span>
        )}
        {run && (out || failed) && (
          <div className="aimeta" data-text="secondary" data-prr="bulk.detail.summary.meta">
            AI · {ENGINE_LABEL[run.engine]}
            {run.model ? ` · ${run.model}` : ""}
            {age ? ` · ${age}` : ""}
            {stale && (
              <>
                {" · "}
                <span className="chip warn" data-ui="chip" data-tone="warn" title="The representative changed after this summary" data-prr="bulk.detail.summary.stale">stale</span>
              </>
            )}
          </div>
        )}
        <div className="sig" data-prr="bulk.detail.summary.signature">
          {signatureChips(detail).map((c) => (
            <span key={c.kind} className="chip outline" data-ui="chip" data-tone="outline" data-kind={c.kind} data-prr="bulk.detail.summary.signature.item">{c.text}</span>
          ))}
        </div>
      </div>
      {asking && <SummarizeConfirm clusterId={detail.summary.id} title={detail.summary.title} members={detail.members.length} onClose={() => setAsking(false)} />}
    </div>
  );
}
