import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useDiscardStaleDrafts, useDrafts, useMoveDrafts } from "../../api/drafts";
import type { MoveDraftsReply } from "../../generated/MoveDraftsReply";
import { draftLocation, firstLine } from "./writeModel";
import "./write.css";

const count = (n: number) => `${n} ${n === 1 ? "draft" : "drafts"}`;

/** What a move left behind, said once after the click. */
function movedText(r: MoveDraftsReply): string {
  const moved = r.moved > 0 ? `Moved ${count(r.moved)}. ` : "";
  return `${moved}${count(r.kept)} could not move: the line changed or is no longer in the diff.`;
}

export interface StaleDraftsProps {
  prKey: string;
  /** The head the page shows; drafts are moved to it. */
  headSha: string;
}

/**
 * Banner above the draft tray (decision 92): drafts written on an older commit are not posted.
 * The user moves them to the new head (only where the line is still there) or discards them.
 */
export function StaleDrafts({ prKey, headSha }: StaleDraftsProps) {
  const qc = useQueryClient();
  const stale = (useDrafts(prKey).data ?? []).filter((d) => d.stale);
  // The server marks drafts stale against the head it saw last: ask again when the PR head changes.
  const seen = useRef(headSha);
  useEffect(() => {
    if (seen.current === headSha) return;
    seen.current = headSha;
    void qc.invalidateQueries({ queryKey: ["drafts", prKey] });
  }, [headSha, prKey, qc]);
  const move = useMoveDrafts(prKey);
  const discard = useDiscardStaleDrafts(prKey);
  const [confirming, setConfirming] = useState(false);
  const [result, setResult] = useState<MoveDraftsReply | null>(null);
  if (stale.length === 0) return null;
  const busy = move.isPending || discard.isPending;
  const error = move.error ?? discard.error;

  return (
    <div className="banner warn stale" data-ui="banner" data-tone="warn" role="status" data-prr="review.stale">
      <div className="t flex-1 min-w-0" data-prr="review.stale.text">
        <b className="block" data-prr="review.stale.title">
          {stale.length === 1 ? "1 draft was" : `${stale.length} drafts were`} written on an older commit
        </b>
        <span data-prr="review.stale.body">
          The PR has new commits. These drafts are not posted until you move them to the new head or discard them.
        </span>
        <ul className="list" data-prr="review.stale.list">
          {stale.map((d) => (
            <li key={d.id} data-prr="review.stale.item">
              <span className="mono" data-prr="review.stale.item.location">{draftLocation(d)}</span>{" "}
              <span data-text="secondary" data-prr="review.stale.item.text">{firstLine(d.body)}</span>
            </li>
          ))}
        </ul>
        {result && result.kept > 0 && (
          <span data-text="secondary" data-prr="review.stale.result">{movedText(result)}</span>
        )}
        {error && (
          <span role="alert" data-tone="bad" data-prr="review.stale.error">
            {error instanceof Error ? error.message : "Could not update the drafts."}
          </span>
        )}
      </div>
      <div className="acts flex items-center gap-2 flex-none" data-prr="review.stale.actions">
        {confirming ? (
          <>
            <span style={{ fontSize: 12 }} data-prr="review.stale.discard.ask">Discard {count(stale.length)}?</span>
            <button
              type="button"
              className="btn sm danger"
              data-ui="button"
              data-variant="danger"
              data-size="sm"
              disabled={busy}
              onClick={() => discard.mutate(undefined, { onSettled: () => setConfirming(false) })}
              data-prr="review.stale.discard.yes"
            >
              Discard
            </button>
            <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => setConfirming(false)} data-prr="review.stale.discard.no">Keep</button>
          </>
        ) : (
          <>
            <button
              type="button"
              className="btn sm"
              data-ui="button"
              data-size="sm"
              disabled={busy}
              onClick={() => move.mutate(headSha, { onSuccess: setResult })}
              data-prr="review.stale.move"
            >
              {move.isPending ? "Moving…" : "Move to new head"}
            </button>
            <button
              type="button"
              className="btn sm ghost"
              data-ui="button"
              data-variant="ghost"
              data-size="sm"
              disabled={busy}
              onClick={() => setConfirming(true)}
              data-prr="review.stale.discard"
            >
              Discard
            </button>
          </>
        )}
      </div>
    </div>
  );
}
