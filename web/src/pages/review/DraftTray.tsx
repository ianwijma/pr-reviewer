import { useState } from "react";
import { useDeleteDraft, useDiscardDrafts, useDrafts, useUpdateDraft } from "../../api/drafts";
import { useAppState } from "../../api/hooks";
import type { Draft } from "../../generated/Draft";
import { useComposerOpen } from "./context";
import { DraftOutdatedNote } from "./FindingCard";
import { draftLocation, firstLine, isFailed, noteText, STALE_REASON } from "./writeModel";

const basename = (p: string) => p.slice(p.lastIndexOf("/") + 1);

function Chip({ d }: { d: Draft }) {
  const where = d.subject === "file" || d.line == null ? basename(d.path) : `${basename(d.path)}:${d.line}`;
  return (
    <span className="dr" data-ui="draft" data-author={d.origin === "ai" ? "ai" : undefined} data-state={d.state} data-stale={d.stale ? "" : undefined} title={d.stale ? STALE_REASON : undefined} data-prr="review.drafts.item">
      {d.stale && (
        <>
          <span className="chip warn" data-ui="chip" data-tone="warn" style={{ height: 16 }} data-prr="review.drafts.item.stale">Older commit</span>{" "}
        </>
      )}
      {d.origin === "ai" ? (
        <>
          <span className="chip ai" data-ui="chip" data-tone="ai" style={{ height: 16 }} data-prr="review.drafts.item.badge">AI</span>{" "}
        </>
      ) : (
        "me · "
      )}
      {where} {firstLine(d.body)}
    </span>
  );
}

function Row({ prKey, d, note }: { prKey: string; d: Draft; note: string }) {
  const update = useUpdateDraft(prKey);
  const del = useDeleteDraft(prKey);
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState(d.body);
  const save = () => {
    const body = text.trim();
    if (!body || update.isPending) return;
    if (body === d.body) return setEditing(false);
    update.mutate({ id: d.id, body }, { onSuccess: () => setEditing(false) });
  };
  const cancel = () => {
    setText(d.body);
    setEditing(false);
    update.reset();
  };
  return (
    <div className="dlrow" data-ui="draft" data-author={d.origin === "ai" ? "ai" : undefined} data-state={d.state} data-prr="review.drafts.row">
      <div className="top" data-prr="review.drafts.row.top">
        <span className="mono" style={{ fontSize: 12 }} data-prr="review.drafts.row.location">{draftLocation(d)}</span>
        {d.origin === "ai" ? (
          <span className="chip ai" data-ui="chip" data-tone="ai" data-prr="review.drafts.row.source">AI-accepted</span>
        ) : (
          <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="review.drafts.row.source">me</span>
        )}
        {isFailed(d) && <span className="chip high" data-ui="chip" data-tone="high" data-prr="review.drafts.row.state">Failed</span>}
        {d.stale && (
          <span className="chip warn" data-ui="chip" data-tone="warn" title={STALE_REASON} data-prr="review.drafts.row.stale">Older commit</span>
        )}
        <span className="spacer" style={{ flex: 1 }} data-prr="review.drafts.row.spacer" />
        {!editing && (
          <>
            <button type="button" className="btn sm ghost" data-ui="button" data-variant="ghost" data-size="sm" onClick={() => setEditing(true)} data-prr="review.drafts.row.edit">Edit</button>
            <button
              type="button"
              className="btn sm ghost"
              data-ui="button"
              data-variant="ghost"
              data-size="sm"
              disabled={del.isPending}
              onClick={() => del.mutate(d.id)}
              data-prr="review.drafts.row.delete"
            >
              Delete
            </button>
          </>
        )}
      </div>
      {editing ? (
        <div className="edit" data-prr="review.drafts.row.editor">
          <textarea
            autoFocus
            aria-label={`Edit draft on ${draftLocation(d)}`}
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                e.stopPropagation();
                cancel();
              } else if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
                e.preventDefault();
                save();
              }
            }}
            data-ui="field"
            data-prr="review.drafts.row.input"
          />
          <div className="actions" data-prr="review.drafts.row.actions">
            <button type="button" className="btn sm primary" data-ui="button" data-variant="primary" data-size="sm" disabled={!text.trim() || update.isPending} onClick={save} data-prr="review.drafts.row.save">Save</button>
            <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={cancel} data-prr="review.drafts.row.cancel">Cancel</button>
            {update.error && (
              <span role="alert" data-tone="bad" style={{ fontSize: 12 }} data-prr="review.drafts.row.error">Could not save the draft.</span>
            )}
          </div>
        </div>
      ) : (
        <div className="body" data-prr="review.drafts.row.text">{d.body}</div>
      )}
      <DraftOutdatedNote prKey={prKey} draft={d} prr="review.drafts.row.outdated" />
      <div className="disclosure" data-text="tertiary" style={{ fontSize: 11.5, fontStyle: "italic" }} data-prr="review.drafts.row.disclosure">{note}</div>
      {isFailed(d) && d.error && (
        <div role="alert" style={{ fontSize: 12, padding: "4px 8px" }} data-ui="notice" data-tone="bad" data-prr="review.drafts.row.failure">{d.error}</div>
      )}
    </div>
  );
}

export interface DraftTrayProps {
  prKey: string;
  onSubmit: () => void;
}

/** Bottom tray of every tab: local drafts, the note they will end with, Discard all, Submit review. */
export function DraftTray({ prKey, onSubmit }: DraftTrayProps) {
  const drafts = useDrafts(prKey).data ?? [];
  const discard = useDiscardDrafts(prKey);
  const note = noteText(useAppState().data?.disclosureNote);
  // One filled button per view: an open comment box owns it.
  const composerOpen = useComposerOpen();
  const [open, setOpen] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const n = drafts.length;
  const expanded = open && n > 0;

  return (
    <div className="tray" role="region" aria-label="Draft tray" data-surface="panel" data-expanded={expanded ? "" : undefined} data-prr="review.drafts">
      {expanded && (
        <div className="dlist" data-prr="review.drafts.rows">
          {drafts.map((d) => (
            <Row key={d.id} prKey={prKey} d={d} note={note} />
          ))}
        </div>
      )}
      <b data-prr="review.drafts.title">Drafts {n}</b>
      <button
        type="button"
        className="btn sm ghost"
        data-ui="button"
        data-variant="ghost"
        data-size="sm"
        aria-expanded={expanded}
        disabled={n === 0}
        onClick={() => setOpen((o) => !o)}
        data-prr="review.drafts.toggle"
      >
        {expanded ? "Hide ▾" : "Show ▴"}
      </button>
      <div className="drafts" data-prr="review.drafts.list">
        {n === 0 ? (
          <span data-text="secondary" style={{ fontSize: 12 }} data-prr="review.drafts.empty">No drafts yet. Comment on a line to start one.</span>
        ) : (
          !expanded && drafts.map((d) => <Chip key={d.id} d={d} />)
        )}
      </div>
      {confirming ? (
        <span className="confirm" role="group" aria-label="Confirm discard" data-prr="review.drafts.discard.confirm">
          <span style={{ fontSize: 12 }} data-prr="review.drafts.discard.confirm.text">Discard {n} {n === 1 ? "draft" : "drafts"}?</span>
          <button
            type="button"
            className="btn sm danger"
            data-ui="button"
            data-variant="danger"
            data-size="sm"
            disabled={discard.isPending}
            onClick={() => discard.mutate(undefined, { onSettled: () => setConfirming(false) })}
            data-prr="review.drafts.discard.confirm.yes"
          >
            Discard
          </button>
          <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => setConfirming(false)} data-prr="review.drafts.discard.confirm.no">Keep</button>
        </span>
      ) : (
        <button
          type="button"
          className="btn sm ghost"
          data-ui="button"
          data-variant="ghost"
          data-size="sm"
          disabled={n === 0}
          onClick={() => setConfirming(true)}
          data-prr="review.drafts.discard"
        >
          Discard all
        </button>
      )}
      <button
        type="button"
        className={`btn${composerOpen ? "" : " primary"}`}
        data-ui="button"
        data-variant={composerOpen ? undefined : "primary"}
        onClick={onSubmit}
        data-prr="review.drafts.submit"
      >
        Submit review… <span className="kbd" data-ui="keycap" data-prr="review.drafts.submit.key">⇧S</span>
      </button>
    </div>
  );
}
