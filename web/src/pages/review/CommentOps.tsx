import { useState, type ReactNode } from "react";
import type { Comment } from "../../generated/Comment";
import { stripDisclosure } from "./compose";
import { Composer } from "./Composer";
import { useReviewWrite } from "./context";

const errorText = (e: unknown) => (e instanceof Error ? e.message : "Unknown error");

/**
 * Edit and delete of one of my own comments. `actions` are the buttons (delete asks inline first),
 * `editor` replaces the comment body while editing. Both are null for other people's comments and
 * where nothing can be written.
 */
export function useCommentOps(c: Comment, prr: string): { editing: boolean; editor: ReactNode; actions: ReactNode; error: ReactNode } {
  const rw = useReviewWrite();
  const [editing, setEditing] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  if (!rw || !c.isMine) return { editing: false, editor: null, actions: null, error: null };

  const remove = async () => {
    setBusy(true);
    setError(null);
    try {
      await rw.writes.remove({ id: c.id, kind: c.kind });
    } catch (e) {
      setError(errorText(e));
      setConfirming(false);
    } finally {
      setBusy(false);
    }
  };

  const editor = editing ? (
    <Composer
      prr={`${prr}.editor`}
      title="Edit comment"
      initialBody={stripDisclosure(c.body, rw.disclosureNote)}
      disclosureNote={rw.disclosureNote}
      postLabel="Save"
      onPost={async (body) => {
        await rw.writes.edit({ id: c.id, kind: c.kind, body });
        setEditing(false);
      }}
      onCancel={() => setEditing(false)}
    />
  ) : null;

  const actions = confirming ? (
    <span className="confirm" role="alertdialog" aria-label="Delete this comment?" data-prr={`${prr}.confirm`}>
      <span data-text="secondary" data-prr={`${prr}.confirm.text`}>Delete this comment?</span>{" "}
      <button type="button" className="btn sm danger" data-ui="button" data-variant="danger" data-size="sm" disabled={busy} onClick={() => void remove()} data-prr={`${prr}.confirm.delete`}>
        {busy ? "Deleting…" : "Delete"}
      </button>{" "}
      <button type="button" className="btn sm ghost" data-ui="button" data-variant="ghost" data-size="sm" disabled={busy} onClick={() => setConfirming(false)} data-prr={`${prr}.confirm.cancel`}>
        Cancel
      </button>
    </span>
  ) : editing ? null : (
    <>
      <button type="button" className="btn sm ghost" data-ui="button" data-variant="ghost" data-size="sm" onClick={() => setEditing(true)} data-prr={`${prr}.edit`}>Edit</button>
      <button type="button" className="btn sm ghost" data-ui="button" data-variant="ghost" data-size="sm" onClick={() => setConfirming(true)} data-prr={`${prr}.delete`}>Delete</button>
    </>
  );

  const err = error ? (
    <div className="mt-1 p-2" role="alert" style={{ fontSize: 12 }} data-ui="notice" data-tone="bad" data-prr={`${prr}.error`}>
      <b data-prr={`${prr}.error.title`}>Could not delete.</b> <span data-prr={`${prr}.error.message`}>{error}</span>
    </div>
  ) : null;

  return { editing, editor, actions, error: err };
}
