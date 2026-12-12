import { useEffect, useRef, useState } from "react";
import { useJob } from "../../api/ai";
import { useAiStream } from "../../api/events";
import type { AiJobSummary } from "../../generated/AiJobSummary";
import { displayKeys } from "../../keys/registry";
import { clockTime } from "../../shell/time";
import { ERROR_TITLE, KIND_LABEL, MODE_LABEL, STATE_LABEL, STATE_TONE, cost, duration, engineModel, tokens, type PrLabel } from "./jobFormat";

const LOG_MAX = 500;

export interface JobDrawerProps {
  job: AiJobSummary;
  label: PrLabel;
  /** "Run again" needs the PR (the confirm lists it); false when it is not in any list. */
  canRunAgain: boolean;
  now: number;
  busy: boolean;
  onClose: () => void;
  onCancel: () => void;
  onRetry: () => void;
  onRunAgain: () => void;
}

/** Detail of one job (ai-jobs.html drawer): meta, error, context files, counts, live log, actions. */
export function JobDrawer({ job, label, canRunAgain, now, busy, onClose, onCancel, onRetry, onRunAgain }: JobDrawerProps) {
  const detail = useJob(job.id);
  const run = detail.data?.run;
  const live = job.state === "running" || job.state === "queued";

  // The log ring comes with the detail; lines streamed after that are appended (decision 125: memory only).
  const [lines, setLines] = useState<string[]>([]);
  const seeded = useRef<number | null>(null);
  useEffect(() => {
    seeded.current = null;
    setLines([]);
  }, [job.id]);
  useEffect(() => {
    if (!detail.data || seeded.current === job.id) return;
    seeded.current = job.id;
    const ring = detail.data.log;
    setLines((prev) => [...ring, ...prev].slice(-LOG_MAX));
  }, [detail.data, job.id]);
  useAiStream((ev) => {
    if (ev.type === "aiJobLog" && ev.id === job.id) setLines((prev) => [...prev, ev.line].slice(-LOG_MAX));
  });

  const ran = duration(job.startedAt, job.finishedAt, now);
  const ended = job.finishedAt ? clockTime(Date.parse(job.finishedAt)) : null;
  const tok = tokens(job);
  const money = cost(job);
  const files = run?.contextFiles ?? [];
  const error = job.error ?? run?.error;
  const canCancel = live;
  const canRetry = job.state === "failed" || job.state === "cancelled";
  const canAgain = job.state === "done" && job.kind === "review";

  return (
    <aside className="pane drawer" aria-label="Job details" data-surface="panel" data-prr="ai-jobs.drawer">
      <div className="dh" data-ui="panel-header" data-prr="ai-jobs.drawer.header">
        <span className={`chip ${STATE_TONE[job.state]}`} data-ui="chip" data-tone={STATE_TONE[job.state]} data-prr="ai-jobs.drawer.header.badge">
          {STATE_LABEL[job.state]}
        </span>
        <b data-prr="ai-jobs.drawer.header.title">{KIND_LABEL[job.kind]} · {label.ref}</b>
        <span className="spacer" style={{ flex: 1 }} data-prr="ai-jobs.drawer.header.spacer" />
        <button type="button" className="kbd" data-ui="keycap" aria-label="Close job details" onClick={onClose} data-prr="ai-jobs.drawer.header.close-key">
          Esc
        </button>
      </div>
      <div className="ctx" data-ui="subbar" data-prr="ai-jobs.drawer.meta">
        <span className="chip" data-ui="chip" data-prr="ai-jobs.drawer.meta.item">{engineModel(job)}</span>
        <span className="chip" data-ui="chip" data-prr="ai-jobs.drawer.meta.item">{MODE_LABEL[job.mode] ?? MODE_LABEL.api}</span>
        {ran && (
          <span className="chip" data-ui="chip" data-prr="ai-jobs.drawer.meta.item">
            {live ? `Running ${ran}` : `Ran ${ran}${ended ? ` · ended ${ended}` : ""}`}
          </span>
        )}
        {tok && <span className="chip" data-ui="chip" data-prr="ai-jobs.drawer.meta.item">{tok} tokens</span>}
        {money && <span className="chip" data-ui="chip" data-prr="ai-jobs.drawer.meta.item">{money}</span>}
      </div>
      <div className="db" data-prr="ai-jobs.drawer.body">
        {(job.state === "failed" || job.state === "cancelled") && (error || job.errorKind) && (
          <div className="err" data-ui="notice" data-tone={job.state === "failed" ? "bad" : "warn"} role="alert" data-prr="ai-jobs.drawer.error">
            <b data-prr="ai-jobs.drawer.error.title">{job.errorKind ? ERROR_TITLE[job.errorKind] : "The job stopped"}</b>
            {error && <span data-prr="ai-jobs.drawer.error.text">{error}</span>}
          </div>
        )}
        <div className="counts" data-prr="ai-jobs.drawer.counts">
          <span className="chip" data-ui="chip" data-prr="ai-jobs.drawer.counts.masked">
            {detail.data ? detail.data.maskedSecrets : "–"} masked {detail.data?.maskedSecrets === 1 ? "secret" : "secrets"}
          </span>
          {/* null = not known (a run from before a restart), 0 = nothing to say: no chip for either. */}
          {(detail.data?.droppedFindings ?? 0) > 0 && (
            <span className="chip" data-ui="chip" data-prr="ai-jobs.drawer.counts.dropped">
              {detail.data?.droppedFindings} dropped {detail.data?.droppedFindings === 1 ? "finding" : "findings"}
            </span>
          )}
        </div>
        <div data-prr="ai-jobs.drawer.context">
          <div className="sec-h" style={{ margin: "0 0 5px" }} data-prr="ai-jobs.drawer.context.title">
            Context sent ({files.length} {files.length === 1 ? "file" : "files"})
          </div>
          {files.length > 0 ? (
            <div className="files" data-ui="list" data-prr="ai-jobs.drawer.context.list">
              {files.map((f, i) => (
                <div key={`${f.path}:${i}`} data-prr="ai-jobs.drawer.context.item">
                  <span className="mono" data-prr="ai-jobs.drawer.context.item.path">{f.path}</span>
                  <span className="spacer" style={{ flex: 1 }} data-prr="ai-jobs.drawer.context.item.spacer" />
                  <span data-text="secondary" data-prr="ai-jobs.drawer.context.item.size">
                    {f.side} · {f.bytes} B{f.masked > 0 ? ` · ${f.masked} masked` : ""}
                  </span>
                </div>
              ))}
            </div>
          ) : (
            <span data-text="secondary" style={{ fontSize: 12 }} data-prr="ai-jobs.drawer.context.empty">
              {detail.isPending ? "Loading…" : "No context files were recorded for this job."}
            </span>
          )}
        </div>
        <div data-prr="ai-jobs.drawer.stream">
          <div className="sec-h" style={{ margin: "0 0 5px" }} data-prr="ai-jobs.drawer.stream.title">Live stream</div>
          <div className="log" data-ui="code-block" aria-label="Job log" data-prr="ai-jobs.drawer.stream.log">
            {lines.map((l, i) => (
              <div key={i} data-prr="ai-jobs.drawer.stream.line">
                <span data-text="secondary" data-prr="ai-jobs.drawer.stream.line.text">{l}</span>
              </div>
            ))}
            {lines.length === 0 && (
              <div data-prr="ai-jobs.drawer.stream.empty">
                <span data-text="tertiary" data-prr="ai-jobs.drawer.stream.empty.text">
                  {live ? "Waiting for output…" : "Logs are not kept after a run."}
                </span>
              </div>
            )}
          </div>
        </div>
      </div>
      <div className="df" data-ui="dialog-footer" data-prr="ai-jobs.drawer.footer">
        <span data-text="secondary" style={{ fontSize: 12 }} data-prr="ai-jobs.drawer.footer.note">
          {canRetry ? "A retry counts as a new job." : canAgain ? "Run again asks for a confirm first." : " "}
        </span>
        <span className="spacer" style={{ flex: 1 }} data-prr="ai-jobs.drawer.footer.spacer" />
        {canCancel && (
          <button type="button" className="btn" data-ui="button" disabled={busy} onClick={onCancel} data-prr="ai-jobs.drawer.footer.cancel">
            Cancel job <span className="kbd" data-ui="keycap" data-prr="ai-jobs.drawer.footer.cancel.key">{displayKeys("Shift+Backspace")}</span>
          </button>
        )}
        {canRetry && (
          <button type="button" className="btn primary" data-ui="button" data-variant="primary" disabled={busy} onClick={onRetry} data-prr="ai-jobs.drawer.footer.retry">
            Retry job
          </button>
        )}
        {canAgain && (
          <button
            type="button"
            className="btn primary"
            data-ui="button"
            data-variant="primary"
            disabled={!canRunAgain}
            title={canRunAgain ? undefined : "This PR is not in your lists any more"}
            onClick={onRunAgain}
            data-prr="ai-jobs.drawer.footer.run-again"
          >
            Run again
          </button>
        )}
      </div>
    </aside>
  );
}
