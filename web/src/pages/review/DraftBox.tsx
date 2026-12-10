import { useState } from "react";
import { useDeleteDraft, useUpdateDraft } from "../../api/drafts";
import type { Draft } from "../../generated/Draft";
import { Composer } from "./Composer";
import { useFocusTarget, useReviewWrite } from "./context";
import { DraftOutdatedNote } from "./FindingCard";
import { Markdown } from "./Markdown";
import { isFailed } from "./writeModel";

const errorText = (e: unknown) => (e instanceof Error ? e.message : "Unknown error");

/**
 * A draft comment shown in the diff where it will land. Local only: nothing here reaches the forge until
 * the review is submitted. Edit (e) and Delete act on the local draft at once.
 */
export function DraftBox({
  draft,
  prKey,
  autoEdit = false,
  onEditEnd,
}: {
  draft: Draft;
  prKey: string;
  /** Open the editor at once (the Edit button of an AI finding: accept, then edit). */
  autoEdit?: boolean;
  /** The editor closed (saved or cancelled). */
  onEditEnd?: () => void;
}) {
  const rw = useReviewWrite();
  const update = useUpdateDraft(prKey);
  const remove = useDeleteDraft(prKey);
  const [editing, setEditingState] = useState(autoEdit);
  const setEditing = (on: boolean) => {
    setEditingState(on);
    if (!on) onEditEnd?.();
  };
  const [error, setError] = useState<string | null>(null);
  const focus = useFocusTarget(`draft:${draft.id}`, { edit: () => setEditing(true) });
  const prr = "review.viewer.draft";

  const del = async () => {
    setError(null);
    try {
      await remove.mutateAsync(draft.id);
    } catch (e) {
      setError(errorText(e));
    }
  };

  return (
    <div
      className="inl draft"
      role="group"
      aria-label="Draft comment"
      data-ui="inline-comment"
      data-state="draft"
      data-draft-id={draft.id}
      ref={focus.ref}
      onPointerDownCapture={focus.onPointerDownCapture}
      onFocusCapture={focus.onFocusCapture}
      data-prr={prr}
    >
      <div className="h" data-prr={`${prr}.header`}>
        <span className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${prr}.badge`}>Draft</span>
        {draft.origin === "ai" && <span className="chip ai" data-ui="chip" data-tone="ai" data-prr={`${prr}.origin`}>AI-accepted</span>}
        <span data-text="secondary" style={{ fontSize: 12 }} data-prr={`${prr}.note`}>Not posted yet</span>
      </div>
      <DraftOutdatedNote prKey={prKey} draft={draft} prr={`${prr}.outdated`} />
      {editing && rw ? (
        <div className="b" data-prr={`${prr}.editor`}>
          <Composer
            prr={`${prr}.composer`}
            title="Edit draft"
            initialBody={draft.body}
            disclosureNote={rw.disclosureNote}
            postLabel="Save"
            onPost={async (body) => {
              await update.mutateAsync({ id: draft.id, body });
              setEditing(false);
            }}
            onCancel={() => setEditing(false)}
          />
        </div>
      ) : (
        <div className="b" data-prr={`${prr}.body`}>
          <div className="md" data-prr={`${prr}.markdown`}>
            <Markdown text={draft.body} prr={`${prr}.markdown`} />
          </div>
        </div>
      )}
      {isFailed(draft) && draft.error && (
        <div className="m-2 p-2" role="alert" style={{ fontSize: 12 }} data-ui="notice" data-tone="bad" data-prr={`${prr}.error`}>
          <b data-prr={`${prr}.error.title`}>Could not post.</b> <span data-prr={`${prr}.error.message`}>{draft.error}</span>
        </div>
      )}
      {error && (
        <div className="m-2 p-2" role="alert" style={{ fontSize: 12 }} data-ui="notice" data-tone="bad" data-prr={`${prr}.action-error`}>
          <b data-prr={`${prr}.action-error.title`}>Could not delete the draft.</b> <span data-prr={`${prr}.action-error.message`}>{error}</span>
        </div>
      )}
      {!editing && (
        <div className="f" data-ui="inline-comment-footer" data-prr={`${prr}.footer`}>
          <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => setEditing(true)} data-prr={`${prr}.footer.edit`}>
            Edit <span className="kbd" data-ui="keycap" data-prr={`${prr}.footer.edit.key`}>e</span>
          </button>
          <button type="button" className="btn sm ghost" data-ui="button" data-variant="ghost" data-size="sm" disabled={remove.isPending} onClick={() => void del()} data-prr={`${prr}.footer.delete`}>
            Delete
          </button>
          <span className="spacer flex-1" data-prr={`${prr}.footer.spacer`} />
        </div>
      )}
    </div>
  );
}
