import type { Check, } from "../../generated/Check";
import type { FileDiff } from "../../generated/FileDiff";
import type { PrDetail } from "../../generated/PrDetail";
import { StaleMarker, type Freshness } from "../../shell/StaleMarker";
import { checkSummary, checksHeadline, duration, requiredText, sortChecks, testEvidence } from "./model";
import { ActionLink } from "./parts";

const ICON: Record<Check["state"], { cls: string; glyph: string; label: string }> = {
  pass: { cls: "pass", glyph: "✓", label: "passed" },
  fail: { cls: "fail", glyph: "✕", label: "failed" },
  pending: { cls: "run", glyph: "●", label: "pending" },
  skipped: { cls: "none", glyph: "–", label: "skipped" },
  neutral: { cls: "none", glyph: "–", label: "neutral" },
};

const MAX_LISTED = 5;

function FileRows({ files, prr }: { files: FileDiff[]; prr: string }) {
  const shown = files.slice(0, MAX_LISTED);
  const more = files.slice(MAX_LISTED);
  return (
    <>
      {shown.map((f) => (
        <div className="row" key={f.path} data-prr={`${prr}.item`}>
          <span className="mono" data-prr={`${prr}.item.path`}>{f.path}</span>
          <span data-text="secondary" data-prr={`${prr}.item.status`}>{f.status}</span>
          {f.additions > 0 && <span className="add" data-ui="stat-add" data-prr={`${prr}.item.added`}>+{f.additions}</span>}
          {f.deletions > 0 && <span className="del" data-ui="stat-del" data-prr={`${prr}.item.removed`}>−{f.deletions}</span>}
        </div>
      ))}
      {more.length > 0 && (
        <div className="row" data-text="secondary" data-prr={`${prr}.more`}>
          + {more.length} more: {more.map((f) => f.path).join(", ")}
        </div>
      )}
    </>
  );
}

export interface ChecksTabProps {
  detail: PrDetail;
  /** Changed files of the PR (all of them, not the visible subset). */
  files: FileDiff[];
  /** Checks refresh with the PR detail; the stale marker shows in the panel header. */
  fresh?: Freshness;
  onOpenFile: (path: string) => void;
}

export function ChecksTab({ detail, files, fresh, onOpenFile }: ChecksTabProps) {
  const checks = sortChecks(detail.checks);
  const sum = checkSummary(detail.checks);
  const head = checksHeadline(sum);
  const ev = testEvidence(files);
  const first = ev.sources[0];
  return (
    <div className="grid checks" data-prr="review.grid">
      <div className="card" data-ui="card" data-surface="panel" data-prr="review.checks">
        <div className="ch" data-ui="card-header" data-prr="review.checks.header">
          <h2 data-prr="review.checks.header.title">Checks</h2>
          <span className={`chip ${head.tone}`} data-ui="chip" data-tone={head.tone} data-prr="review.checks.header.state">{head.text}</span>
          <span className="spacer flex-1" data-prr="review.checks.header.spacer" />
          {fresh && <StaleMarker fresh={fresh} prr="review.checks.header.stale" />}
          <span data-text="secondary" style={{ fontSize: 12 }} data-prr="review.checks.header.hint">
            Failing first · commit <span className="mono" data-prr="review.checks.header.hint.sha">{detail.headSha.slice(0, 7)}</span>
          </span>
        </div>
        <div className="sum" data-prr="review.checks.summary">
          <span data-prr="review.checks.summary.passed">
            <span className="ci pass" data-ui="ci" data-ci="pass" data-prr="review.checks.summary.passed.icon">✓</span> {sum.passed} passed
          </span>
          <span data-text="secondary" data-prr="review.checks.summary.failed">{sum.failed} failed</span>
          <span data-text="secondary" data-prr="review.checks.summary.pending">{sum.pending} pending</span>
          <span data-text="secondary" data-prr="review.checks.summary.required">{requiredText(sum)}</span>
        </div>
        <div className="cb" data-ui="scroll" data-prr="review.checks.body">
          {checks.length === 0 ? (
            <div className="emp" data-ui="empty" data-prr="review.checks.empty">
              <b data-prr="review.checks.empty.title">No checks</b>
              <span data-prr="review.checks.empty.hint">This commit has no checks or statuses.</span>
            </div>
          ) : (
            <table className="t" data-ui="table" data-prr="review.checks.table">
              <thead data-prr="review.checks.table.head">
                <tr data-prr="review.checks.table.head.row">
                  <th data-prr="review.checks.table.head.cell" />
                  <th data-prr="review.checks.table.head.cell">Check</th>
                  <th data-prr="review.checks.table.head.cell">Workflow</th>
                  <th data-prr="review.checks.table.head.cell">Duration</th>
                  <th data-prr="review.checks.table.head.cell">Link</th>
                </tr>
              </thead>
              <tbody data-prr="review.checks.table.body">
                {checks.map((c, i) => {
                  const icon = ICON[c.state];
                  return (
                    <tr key={`${c.kind}:${c.name}:${i}`} data-alt={i % 2 === 1 ? "" : undefined} data-state={c.state} data-prr="review.checks.table.row">
                      <td data-ui="cell" data-first="" data-prr="review.checks.table.cell">
                        <span className={`ci ${icon.cls}`} data-ui="ci" data-ci={icon.cls} title={icon.label} data-prr="review.checks.table.icon">{icon.glyph}</span>
                      </td>
                      <td data-ui="cell" data-prr="review.checks.table.cell">
                        {c.name}{" "}
                        {c.required && <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="review.checks.table.required">required</span>}
                      </td>
                      <td data-ui="cell" data-prr="review.checks.table.cell">{c.workflow ?? (c.kind === "status" ? "Status" : "—")}</td>
                      <td data-ui="cell" data-prr="review.checks.table.cell">{duration(c)}</td>
                      <td data-ui="cell" data-last="" data-prr="review.checks.table.cell">
                        {c.url ? (
                          <a href={c.url} target="_blank" rel="noopener noreferrer" data-ui="link" data-prr="review.checks.table.link">Open ↗</a>
                        ) : (
                          "—"
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
        </div>
      </div>

      <div className="card ev" data-ui="card" data-surface="panel" data-prr="review.evidence">
        <div className="ch" data-ui="card-header" data-prr="review.evidence.header">
          <h2 data-prr="review.evidence.header.title">Test evidence</h2>
          <span className={`chip ${ev.gap ? "med" : "low"}`} data-ui="chip" data-tone={ev.gap ? "med" : "low"} data-prr="review.evidence.header.state">{ev.gap ? "Gap" : "OK"}</span>
        </div>
        <div className="cb pad" data-ui="scroll" data-prr="review.evidence.body">
          <h3 data-prr="review.evidence.sources.title">Changed source files · {ev.sources.length}</h3>
          <FileRows files={ev.sources} prr="review.evidence.sources" />
          <h3 data-prr="review.evidence.tests.title">Changed test files · {ev.tests.length}</h3>
          <FileRows files={ev.tests} prr="review.evidence.tests" />
          {ev.gap && first && (
            <div className="note" data-surface="well" data-prr="review.evidence.note">
              <b data-prr="review.evidence.note.title">No test changes.</b>{" "}
              <span data-text="secondary" data-prr="review.evidence.note.text">
                {ev.sources.length} source file{ev.sources.length === 1 ? "" : "s"} changed, and no test file did.
              </span>{" "}
              <ActionLink prr="review.evidence.note.link" onClick={() => onOpenFile(first.path)}>Open {first.path} →</ActionLink>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
