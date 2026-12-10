import { useEffect, useRef, useState, type ReactNode } from "react";
import type { FindingItem } from "../../generated/FindingItem";
import { useChatOpen } from "./chatContext";
import { FindingCard } from "./FindingCard";
import {
  countRejected,
  loadRailOpen,
  saveRailOpen,
  SEVERITY_FILTERS,
  STATUS_FILTERS,
  type FindingFilters,
  type SeverityFilter,
  type StatusFilter,
} from "./findingsModel";
import type { FindingActions } from "./useFindingActions";

export interface FindingsRailProps {
  /** Every finding of the PR, for the count. */
  all: readonly FindingItem[];
  /** After the filters, sorted: what the rail lists and `]` `[` walk. */
  shown: readonly FindingItem[];
  filters: FindingFilters;
  onFilters: (f: FindingFilters) => void;
  currentId: number | null;
  /** A card was clicked: make it current and show it. */
  onSelect: (f: FindingItem) => void;
  actions: FindingActions;
  /** Ask about this finding (opens the chat drawer). The Ask button shows only when given. */
  onAsk?: (f: FindingItem) => void;
  /** The "Start AI review" button, owned by the review page. */
  startSlot?: ReactNode;
  state?: "loading" | "error" | "ready";
  open: boolean;
  onToggle: () => void;
}

/**
 * Remembered collapse state of the rail (decision 114): open unless the reader collapsed it.
 * Kept in the browser (a per-viewer convenience); storage that is blocked just means "open".
 * While the chat drawer is open the rail is folded away (decision 139); the remembered state is
 * not touched and returns when the chat closes. The toggle does nothing meanwhile.
 */
export function useRailOpen(): [boolean, () => void] {
  const [open, setOpen] = useState(loadRailOpen);
  const chatOpen = useChatOpen();
  return [
    open && !chatOpen,
    () => {
      if (chatOpen) return;
      saveRailOpen(!open);
      setOpen(!open);
    },
  ];
}

/** The findings rail of the files tab (C6): open by default, collapse remembered (decision 114). */
export function FindingsRail({ all, shown, filters, onFilters, currentId, onSelect, actions, onAsk, startSlot, state = "ready", open, onToggle: toggle }: FindingsRailProps) {
  const openCount = all.filter((f) => f.status === "open").length;
  const rejected = countRejected(all);
  const curRef = useRef<HTMLDivElement>(null);
  // Keep the current card in view when `]` / `[` move it.
  useEffect(() => {
    curRef.current?.scrollIntoView?.({ block: "nearest" });
  }, [currentId]);

  return (
    <aside className="pane rail" aria-label="AI findings" data-surface="panel" data-collapsed={open ? undefined : ""} data-prr="review.findings">
      <div className="pane-h" data-ui="panel-header" data-prr="review.findings.header">
        AI findings{" "}
        <span className="chip ai" data-ui="chip" data-tone="ai" data-prr="review.findings.header.count">{openCount} open</span>
        <span className="spacer" data-prr="review.findings.header.spacer" />
        {open && (
          <>
            <span className="kbd" data-ui="keycap" data-prr="review.findings.header.key">[</span>
            <span className="kbd" data-ui="keycap" data-prr="review.findings.header.key">]</span>
          </>
        )}
        <button
          type="button"
          className="btn sm ghost"
          data-ui="button"
          data-variant="ghost"
          data-size="sm"
          aria-expanded={open}
          aria-label={open ? "Collapse AI findings" : "Expand AI findings"}
          onClick={toggle}
          data-prr="review.findings.header.toggle"
        >
          {open ? "▾" : "▸"}
        </button>
      </div>
      {open && (
        <>
          <div style={{ display: "flex", gap: 6, alignItems: "center", padding: "6px 8px", borderBottom: "1px solid var(--border)" }} data-ui="subbar" data-prr="review.findings.engine-row">
            <span className="spacer" style={{ flex: 1 }} data-prr="review.findings.engine-row.spacer" />
            {startSlot}
          </div>
          <div style={{ display: "flex", gap: 6, padding: "6px 8px", borderBottom: "1px solid var(--border)", flexWrap: "wrap" }} data-prr="review.findings.filters">
            <select
              aria-label="Severity"
              value={filters.severity}
              onChange={(e) => onFilters({ ...filters, severity: e.target.value as SeverityFilter })}
              data-ui="field"
              data-prr="review.findings.filters.severity"
            >
              {SEVERITY_FILTERS.map((o) => (
                <option key={o.value} value={o.value} data-prr="review.findings.filters.severity.option">{o.label}</option>
              ))}
            </select>
            <select
              aria-label="Status"
              value={filters.status}
              onChange={(e) => onFilters({ ...filters, status: e.target.value as StatusFilter })}
              data-ui="field"
              data-prr="review.findings.filters.status"
            >
              {STATUS_FILTERS.map((o) => (
                <option key={o.value} value={o.value} data-prr="review.findings.filters.status.option">{o.label}</option>
              ))}
            </select>
            <button
              type="button"
              className="chip filter"
              aria-pressed={filters.verifiedOnly}
              data-ui="chip"
              data-tone="filter"
              data-selected={filters.verifiedOnly ? "" : undefined}
              title="Only findings the verify pass confirmed"
              onClick={() => onFilters({ ...filters, verifiedOnly: !filters.verifiedOnly })}
              data-prr="review.findings.filters.verified"
            >
              Verified only
            </button>
          </div>
          <div className="list" data-ui="scroll" data-prr="review.findings.list">
            {state === "loading" && (
              <div className="p-2" aria-busy="true" aria-label="Loading findings" data-prr="review.findings.loading">
                <div className="skl" style={{ width: "70%" }} data-ui="skeleton" data-prr="review.findings.loading.row" />
              </div>
            )}
            {state === "error" && (
              <div className="p-2" role="alert" data-ui="notice" data-tone="bad" style={{ fontSize: 12 }} data-prr="review.findings.error">Could not load the findings.</div>
            )}
            {state === "ready" && shown.length === 0 && (
              <div className="emp" data-ui="empty" data-prr="review.findings.empty">
                {all.length === 0 ? (
                  <>
                    <b data-prr="review.findings.empty.title">No AI findings yet</b>
                    <span data-text="secondary" data-prr="review.findings.empty.hint">AI only runs when you start it.</span>
                  </>
                ) : (
                  <>
                    <b data-prr="review.findings.empty.title">No findings match the filters</b>
                    <span data-text="secondary" data-prr="review.findings.empty.hint">{all.length} in total.</span>
                  </>
                )}
              </div>
            )}
            {shown.map((f, i) => (
              <div key={f.id} ref={f.id === currentId ? curRef : undefined} data-prr="review.findings.entry">
                <FindingCard f={f} actions={actions} current={f.id === currentId} alt={i % 2 === 1} onSelect={onSelect} onAsk={onAsk} />
              </div>
            ))}
            {rejected > 0 && (
              <div data-text="secondary" style={{ fontSize: 12, padding: "4px 8px" }} data-prr="review.findings.rejected">
                {rejected} {rejected === 1 ? "finding" : "findings"} rejected by verify pass ·{" "}
                <button
                  type="button"
                  className="link"
                  aria-pressed={filters.showRejected}
                  onClick={() => onFilters({ ...filters, showRejected: !filters.showRejected })}
                  data-prr="review.findings.rejected.action"
                >
                  {filters.showRejected ? "hide" : "show"}
                </button>
              </div>
            )}
            {actions.error && (
              <div role="alert" data-ui="notice" data-tone="bad" style={{ fontSize: 12, padding: "4px 8px" }} data-prr="review.findings.action-error">{actions.error}</div>
            )}
          </div>
        </>
      )}
    </aside>
  );
}
