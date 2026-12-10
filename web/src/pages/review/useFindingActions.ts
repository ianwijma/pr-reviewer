import { useMemo, useRef, useState } from "react";
import { useAcceptFinding, useDismissFinding, useReopenFinding } from "../../api/ai";
import type { DismissReason } from "../../generated/DismissReason";
import type { FindingItem } from "../../generated/FindingItem";

export type FindingPlace = "rail" | "diff";

/** What a rail card or an inline finding can do. One controller per PR screen, shared by both. */
export interface FindingActions {
  /** An outdated finding waits here for "Accept anyway" (decision 118). */
  warnId: number | null;
  /** Finding with an accept, dismiss or reopen in flight. */
  busyId: number | null;
  error: string | null;
  /** Dismiss menu open on this finding, in this place. */
  menu: { id: number; place: FindingPlace } | null;
  /** The draft the editor should open on (Edit = accept, then edit). */
  editDraftId: number | null;
  accept(f: FindingItem): void;
  /** Accept, then open the draft editor. */
  edit(f: FindingItem): void;
  confirmWarn(f: FindingItem): void;
  cancelWarn(): void;
  dismiss(f: FindingItem, reason: DismissReason, note?: string): void;
  reopen(f: FindingItem): void;
  openMenu(f: FindingItem, place: FindingPlace): void;
  closeMenu(): void;
  clearEdit(): void;
  ask(f: FindingItem): void;
}

let askCurrent: (() => boolean) | null = null;

/**
 * The files tab registers "ask about the current finding" here while it is mounted. The chat key
 * (`Shift+.`, owned by ChatProvider) calls `askCurrentFinding()` when no code is selected.
 */
export function registerAskCurrentFinding(fn: (() => boolean) | null): () => void {
  askCurrent = fn;
  return () => {
    if (askCurrent === fn) askCurrent = null;
  };
}

/** Ask about the current finding of the rail; false when there is none (or no files tab). */
export const askCurrentFinding = (): boolean => askCurrent?.() ?? false;

const messageOf = (e: unknown) => (e instanceof Error ? e.message : "Something went wrong");

/** The result is memoized: the diff annotations that hold it are rebuilt only when it really changes. */
export function useFindingActions(prKey: string, onAsk?: (f: FindingItem) => void): FindingActions {
  const { mutateAsync: acceptAsync } = useAcceptFinding(prKey);
  const { mutateAsync: dismissAsync } = useDismissFinding(prKey);
  const { mutateAsync: reopenAsync } = useReopenFinding(prKey);
  const [warn, setWarn] = useState<{ id: number; edit: boolean } | null>(null);
  const [busyId, setBusyId] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ id: number; place: FindingPlace } | null>(null);
  const [editDraftId, setEditDraftId] = useState<number | null>(null);
  const askRef = useRef(onAsk);
  askRef.current = onAsk;

  return useMemo<FindingActions>(() => {
    const guarded = async (id: number, fn: () => Promise<void>) => {
      setBusyId(id);
      setError(null);
      try {
        await fn();
      } catch (e) {
        setError(messageOf(e));
      } finally {
        setBusyId(null);
      }
    };
    const run = (f: FindingItem, edit: boolean) => {
      setWarn(null);
      void guarded(f.id, async () => {
        const r = await acceptAsync({ id: f.id });
        if (edit) setEditDraftId(r.draft.id);
      });
    };
    const start = (f: FindingItem, edit: boolean) => {
      if (f.status === "accepted" && f.draftId != null) {
        if (edit) setEditDraftId(f.draftId);
        return;
      }
      if (f.status !== "open") return;
      // Outdated: warn first, accept on the second click (decision 118).
      if (f.outdated) setWarn({ id: f.id, edit });
      else run(f, edit);
    };
    return {
      warnId: warn?.id ?? null,
      busyId,
      error,
      menu,
      editDraftId,
      accept: (f) => start(f, false),
      edit: (f) => start(f, true),
      confirmWarn: (f) => run(f, warn?.id === f.id ? warn.edit : false),
      cancelWarn: () => setWarn(null),
      dismiss: (f, reason, note) => {
        setMenu(null);
        void guarded(f.id, async () => {
          await dismissAsync({ id: f.id, reason, note });
        });
      },
      reopen: (f) =>
        void guarded(f.id, async () => {
          await reopenAsync(f.id);
        }),
      openMenu: (f, place) => setMenu({ id: f.id, place }),
      closeMenu: () => setMenu(null),
      clearEdit: () => setEditDraftId(null),
      ask: (f) => askRef.current?.(f),
    };
  }, [warn, busyId, error, menu, editDraftId, acceptAsync, dismissAsync, reopenAsync]);
}
