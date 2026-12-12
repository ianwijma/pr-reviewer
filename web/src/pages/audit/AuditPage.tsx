import { useNavigate, useRouterState } from "@tanstack/react-router";
import { useEffect, useMemo, useRef, useState } from "react";
import { useAudit, type AuditFilters } from "../../api/audit";
import { useBulkRuns } from "../../api/bulk";
import { BulkDialog } from "../bulk/BulkDialog";
import type { AuditAction } from "../../generated/AuditAction";
import type { AuditEntry } from "../../generated/AuditEntry";
import type { AuditResult } from "../../generated/AuditResult";
import { useKeyHandlers, useScope } from "../../keys/KeysProvider";
import { GithubForge } from "../inbox/ForgeLogo";
import "./audit.css";

const ACTIONS: ReadonlyArray<[AuditAction, string]> = [
  ["comment.line", "Line comment"],
  ["comment.file", "File comment"],
  ["comment.pr", "PR comment"],
  ["comment.reply", "Reply"],
  ["comment.edit", "Comment edited"],
  ["comment.delete", "Comment deleted"],
  ["thread.resolve", "Thread resolved"],
  ["thread.unresolve", "Thread reopened"],
  ["review.comment", "Review: comment"],
  ["review.approve", "Review: approve"],
  ["review.request_changes", "Review: request changes"],
  ["review.withdraw", "Review: withdraw"],
  ["pr.merge", "Merge"],
  ["pr.close", "Close"],
  ["pr.reopen", "Reopen"],
];

const RESULTS: ReadonlyArray<[AuditResult, string]> = [
  ["ok", "Posted"],
  ["failed", "Failed"],
];

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const two = (n: number) => String(n).padStart(2, "0");

/** "Dec 8 · 10:42:18" in local time, like the mockup. */
export function formatAuditTime(at: string): string {
  const d = new Date(at);
  if (Number.isNaN(d.getTime())) return at;
  return `${MONTHS[d.getMonth()]} ${d.getDate()} · ${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}`;
}

function prRef(e: AuditEntry): string {
  if (!e.repo) return "–";
  return e.number != null ? `${e.repo} #${e.number}` : e.repo;
}

export function AuditPage() {
  useScope("audit");
  const navigate = useNavigate();
  const [action, setAction] = useState<AuditAction | "">("");
  const [result, setResult] = useState<AuditResult | "">("");
  const searchBulk: string = useRouterState({
    select: (s) => {
      const b = (s.location.search as Record<string, unknown>).bulk;
      return b === undefined || b === null ? "" : String(b);
    },
  });
  const [bulkId, setBulkId] = useState(/^\d+$/.test(searchBulk) ? "" : searchBulk);
  const [retryRun, setRetryRun] = useState<number | null>(null);
  const runs = useBulkRuns();
  const runList = useMemo(() => (Array.isArray(runs.data) ? runs.data : []), [runs.data]);
  // `?bulk=<id>` filters the log: a bulk id ("bulk-0007") or the numeric run id.
  useEffect(() => {
    if (searchBulk === "") return;
    const wanted = searchBulk;
    const byNumber = /^\d+$/.test(wanted) ? runList.find((r) => r.id === Number(wanted)) : undefined;
    if (byNumber) setBulkId(byNumber.bulkId);
    else if (!/^\d+$/.test(wanted)) setBulkId(wanted);
  }, [searchBulk, runList]);
  const filters = useMemo<AuditFilters>(
    () => ({ action: action || undefined, result: result || undefined, bulkId: bulkId || undefined }),
    [action, result, bulkId],
  );
  const audit = useAudit(filters);
  const entries = useMemo(() => audit.data?.entries ?? [], [audit.data]);
  const total = audit.data?.total ?? 0;
  const [focusIdx, setFocusIdx] = useState(0);
  const idx = Math.max(0, Math.min(focusIdx, entries.length - 1));
  const actionRef = useRef<HTMLSelectElement>(null);
  const bodyRef = useRef<HTMLTableSectionElement>(null);

  // Bulk run choices: the server's run list (not only the loaded rows), plus the selected one.
  const bulkChoices = useMemo(() => {
    const ids = new Set([...runList.map((r) => r.bulkId), ...entries.flatMap((e) => (e.bulkId ? [e.bulkId] : []))]);
    if (bulkId) ids.add(bulkId);
    return [...ids].sort().reverse();
  }, [runList, entries, bulkId]);
  // A filtered run that has steps to redo can be retried from here.
  const filteredRun = bulkId ? runList.find((r) => r.bulkId === bulkId) : undefined;
  const retryable =
    !!filteredRun && ["approve", "request_changes", "comment"].includes(filteredRun.action) &&
    filteredRun.items.some((i) => i.state === "failed" || i.state === "unknown");

  useEffect(() => {
    const row = bodyRef.current?.children[idx];
    if (row && "scrollIntoView" in row) (row as HTMLElement).scrollIntoView({ block: "nearest" });
  }, [idx, entries.length]);

  const openPr = (e: AuditEntry | undefined) => {
    if (e?.prKey) void navigate({ to: "/pr/$key", params: { key: e.prKey } });
  };

  useKeyHandlers({
    "audit.next": () => setFocusIdx(Math.min(entries.length - 1, idx + 1)),
    "audit.prev": () => setFocusIdx(Math.max(0, idx - 1)),
    "audit.open": () => openPr(entries[idx]),
    // `/` is the global search key; here it goes to the action filter instead.
    "search.focus": () => actionRef.current?.focus(),
  });

  const filterChip = (
    id: "action" | "bulk" | "result",
    label: string,
    value: string,
    set: (v: string) => void,
    options: ReadonlyArray<[string, string]>,
    ref?: React.Ref<HTMLSelectElement>,
  ) => (
    <span className="chip filter" data-ui="chip" data-tone="filter" data-prr={`audit.header.filter-${id}`}>
      <label data-prr={`audit.header.filter-${id}.label`}>
        {label}:{" "}
        <select
          ref={ref}
          value={value}
          onChange={(e) => {
            set(e.target.value);
            setFocusIdx(0);
          }}
          aria-label={label}
          data-prr={`audit.header.filter-${id}.select`}
        >
          <option value="" data-prr={`audit.header.filter-${id}.option`}>all</option>
          {options.map(([v, text]) => (
            <option key={v} value={v} data-prr={`audit.header.filter-${id}.option`}>
              {text}
            </option>
          ))}
        </select>
      </label>
    </span>
  );

  return (
    <section className="panel" aria-label="Audit log" data-ui="scroll" data-surface="panel" data-prr="audit.panel">
      <div className="ph" data-ui="panel-header" data-prr="audit.header">
        <h1 data-prr="audit.header.title">Audit log</h1>
        <span className="chip" data-ui="chip" data-prr="audit.header.count">
          {total} {total === 1 ? "entry" : "entries"}
        </span>
        {filterChip("action", "Action", action, (v) => setAction(v as AuditAction | ""), ACTIONS, actionRef)}
        {filterChip("bulk", "Bulk run", bulkId, setBulkId, bulkChoices.map((b) => [b, b]))}
        {filterChip("result", "Result", result, (v) => setResult(v as AuditResult | ""), RESULTS)}
        {filteredRun && retryable && (
          <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => setRetryRun(filteredRun.id)} data-prr="audit.header.retry">
            Retry {filteredRun.bulkId}
          </button>
        )}
        <span className="spacer" style={{ flex: 1 }} data-prr="audit.header.spacer" />
        <span data-text="secondary" style={{ fontSize: 12 }} data-prr="audit.header.note">
          Every write done through prr, kept on this machine
        </span>
      </div>
      <div className="tw" data-prr="audit.table-wrap">
        {audit.isError && !audit.data ? (
          <div className="m-3 p-2" role="alert" style={{ fontSize: 12 }} data-ui="notice" data-tone="bad" data-prr="audit.table.error">
            <b data-prr="audit.table.error.title">Could not load the audit log.</b>{" "}
            <span data-prr="audit.table.error.message">{audit.error instanceof Error ? audit.error.message : "Unknown error"}</span>{" "}
            <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => void audit.refetch()} data-prr="audit.table.error.action">
              Retry
            </button>
          </div>
        ) : audit.data && entries.length === 0 ? (
          <div className="emp" data-ui="empty" data-prr="audit.table.empty">
            {action || result || bulkId
              ? "No entries match these filters."
              : "No actions yet. Everything prr posts for you shows up here."}
          </div>
        ) : (
          <table className="t" data-ui="table" data-prr="audit.table">
            <thead data-prr="audit.table.head">
              <tr data-prr="audit.table.head.row">
                {["Time", "Pull request", "Action", "Bulk run", "Result", ""].map((h, i) => (
                  <th key={i} data-prr="audit.table.head.cell">{h}</th>
                ))}
              </tr>
            </thead>
            <tbody ref={bodyRef} data-prr="audit.table.body">
              {entries.map((e, i) => (
                <tr
                  key={e.id}
                  data-current={i === idx ? "" : undefined}
                  data-alt={i % 2 === 1 ? "" : undefined}
                  onClick={() => setFocusIdx(i)}
                  data-prr="audit.table.row"
                >
                  <td className="mono" data-ui="cell" data-first data-prr="audit.table.cell">{formatAuditTime(e.at)}</td>
                  <td className="pr" data-ui="cell" data-prr="audit.table.cell">
                    {e.forge === "github" ? (
                      <GithubForge prr="audit.table.forge" />
                    ) : (
                      <span className="forge bb" data-ui="forge" data-forge="bb" data-prr="audit.table.forge">BB</span>
                    )}
                    <span className="mono" data-prr="audit.table.ref">{prRef(e)}</span>
                  </td>
                  <td data-ui="cell" data-prr="audit.table.cell">{e.summary}</td>
                  {e.bulkId ? (
                    <td data-ui="cell" data-prr="audit.table.cell">
                      <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="audit.table.bulk">{e.bulkId}</span>
                    </td>
                  ) : (
                    <td data-ui="cell" data-text="tertiary" data-prr="audit.table.cell">–</td>
                  )}
                  <td data-ui="cell" data-prr="audit.table.cell">
                    <span className="res" data-prr="audit.table.result">
                      <span
                        className={`chip ${e.result === "ok" ? "low" : "high"}`}
                        data-ui="chip"
                        data-tone={e.result === "ok" ? "low" : "high"}
                        data-prr="audit.table.result.chip"
                      >
                        {e.result === "ok" ? "Posted" : "Failed"}
                      </span>
                      {e.detail && (
                        <span data-text="secondary" data-prr="audit.table.result.detail">{e.detail}</span>
                      )}
                    </span>
                  </td>
                  <td className="link" data-ui="cell" data-last data-prr="audit.table.cell">
                    {e.url && (
                      <a href={e.url} target="_blank" rel="noopener noreferrer" data-ui="link" data-prr="audit.table.link">
                        Open ↗
                      </a>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
      {retryRun !== null && <BulkDialog runId={retryRun} onClose={() => setRetryRun(null)} />}
    </section>
  );
}
