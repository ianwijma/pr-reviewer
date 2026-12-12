import { useEffect, useRef } from "react";
import type { Forge } from "../../generated/Forge";
import type { ClusterMemberView } from "../../generated/ClusterMemberView";
import { ForgeLogo } from "../inbox/ForgeLogo";
import { CI_VIEW, RISK_VIEW } from "./bulkModel";
import { isHeld, memberNotes, memberRef, SAMPLE_TEXT } from "./clusterModel";

export interface MemberTableProps {
  members: ClusterMemberView[];
  /** Key of the row the cursor is on. */
  focusKey: string | null;
  selected: ReadonlySet<string>;
  onFocus: (prKey: string) => void;
  onToggle: (prKey: string) => void;
  onOpen: (m: ClusterMemberView) => void;
}

function EquivalenceCell({ m }: { m: ClusterMemberView }) {
  // The server sends `null` (not a missing key) for "no result", and never compares the
  // representative with itself: it is the baseline, so it is always "Same".
  if (!m.isRepresentative && m.equivalence == null)
    return <span data-text="tertiary" data-prr="bulk.detail.members.table.equivalence">{m.stale ? "stale" : "not checked"}</span>;
  const same = m.isRepresentative || m.equivalence === "same";
  return (
    <>
      <span className={same ? "eq-same" : "eq-dev"} data-ui="status-text" data-tone={same ? "ok" : "bad"} title={m.reason} data-prr="bulk.detail.members.table.equivalence">
        {same ? "Same" : "Deviates"}
      </span>
      {m.isRepresentative && <span data-text="secondary" data-prr="bulk.detail.members.table.equivalence-note"> (rep)</span>}
    </>
  );
}

function SampleCell({ m, onOpen }: { m: ClusterMemberView; onOpen: (m: ClusterMemberView) => void }) {
  if (m.isRepresentative) return <span data-text="secondary" data-prr="bulk.detail.members.table.sample">representative</span>;
  if (m.equivalence === "deviates")
    return (
      <button type="button" className="linkbtn" data-ui="link" onClick={() => onOpen(m)} data-prr="bulk.detail.members.table.action">
        Review separately
      </button>
    );
  if (m.sample === "viewed")
    return (
      <span data-prr="bulk.detail.members.table.sample">
        <span className="tick" data-ui="tick" style={{ display: "inline-grid" }} data-prr="bulk.detail.members.table.tick">✓</span> {SAMPLE_TEXT.viewed}
      </span>
    );
  return (
    <span data-text={m.sample === "toOpen" ? undefined : "tertiary"} data-prr="bulk.detail.members.table.sample">
      {SAMPLE_TEXT[m.sample]}
    </span>
  );
}

/** The members table of a cluster (bulk.html). Rows are read-only; the cursor and `x` selection live in the page. */
export function MemberTable({ members, focusKey, selected, onFocus, onToggle, onOpen }: MemberTableProps) {
  const cur = useRef<HTMLTableRowElement | null>(null);
  useEffect(() => {
    cur.current?.scrollIntoView?.({ block: "nearest" });
  }, [focusKey]);
  return (
    <table className="t" data-ui="table" data-prr="bulk.detail.members.table">
      <thead data-prr="bulk.detail.members.table.head">
        <tr data-prr="bulk.detail.members.table.head.row">
          {["", "Pull request", "Equivalence", "CI", "Risk", "Sensitive", "Sample", "Note"].map((h, i) => (
            <th key={i} data-prr="bulk.detail.members.table.head.cell">{h}</th>
          ))}
        </tr>
      </thead>
      <tbody data-prr="bulk.detail.members.table.body">
        {members.map((m, i) => {
          const ci = CI_VIEW[m.ci];
          const risk = m.risk ? RISK_VIEW[m.risk] : undefined;
          const current = m.prKey === focusKey;
          const notes = memberNotes(m);
          return (
            <tr
              key={m.prKey}
              ref={current ? cur : undefined}
              data-current={current ? "" : undefined}
              data-held={isHeld(m) ? "" : undefined}
              data-alt={i % 2 === 1 ? "" : undefined}
              data-selected={selected.has(m.prKey) ? "" : undefined}
              onClick={() => onFocus(m.prKey)}
              onDoubleClick={() => onOpen(m)}
              data-prr="bulk.detail.members.table.row"
            >
              <td data-ui="cell" data-first="" data-prr="bulk.detail.members.table.cell">
                <input
                  type="checkbox"
                  className="pick"
                  aria-label={`Select ${memberRef(m)}`}
                  checked={selected.has(m.prKey)}
                  onChange={() => onToggle(m.prKey)}
                  onClick={(e) => e.stopPropagation()}
                  data-prr="bulk.detail.members.table.checkbox"
                />
                <ForgeLogo forge={m.forge as Forge} prr="bulk.detail.members.table.forge" />
              </td>
              <td className="mono" data-ui="cell" title={m.title} data-prr="bulk.detail.members.table.cell">{memberRef(m)}</td>
              <td data-ui="cell" data-prr="bulk.detail.members.table.cell"><EquivalenceCell m={m} /></td>
              <td data-ui="cell" data-prr="bulk.detail.members.table.cell">
                <span className={`ci ${ci.cls}`} data-ui="ci" data-ci={ci.cls} title={ci.title} data-prr="bulk.detail.members.table.ci">{ci.glyph}</span>
              </td>
              <td data-ui="cell" data-prr="bulk.detail.members.table.cell">
                {risk ? <span className={`chip ${risk.cls}`} data-ui="chip" data-tone={risk.cls} data-prr="bulk.detail.members.table.risk">{risk.text}</span> : <span data-text="tertiary" data-prr="bulk.detail.members.table.risk">–</span>}
              </td>
              <td
                data-ui={m.sensitive ? "status-text" : "cell"}
                data-tone={m.sensitive ? "bad" : undefined}
                data-text={m.sensitive ? undefined : "tertiary"}
                style={m.sensitive ? { fontWeight: 600 } : undefined}
                data-prr="bulk.detail.members.table.cell"
              >
                {m.sensitive ? (m.excludeDetail?.replace(/^sensitive path: /, "") ?? "yes") : "no"}
              </td>
              <td data-ui="cell" data-last="" data-prr="bulk.detail.members.table.cell"><SampleCell m={m} onOpen={onOpen} /></td>
              <td className="note-cell" data-ui="cell" data-text="secondary" data-prr="bulk.detail.members.table.cell">
                {notes.length > 0 && <span data-prr="bulk.detail.members.table.note">{notes.join(" · ")}</span>}
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}
