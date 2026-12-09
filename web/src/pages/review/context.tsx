import { createContext, useContext, useEffect, useRef, useSyncExternalStore } from "react";
import type { CommentWrites } from "../../api/comments";
import type { Task } from "../../generated/Task";

// How many comment boxes are open. While one is, its own primary button is the only filled one on the screen.
let openComposers = 0;
const composerListeners = new Set<() => void>();
const composerChanged = () => composerListeners.forEach((l) => l());

/** Count this component as an open comment box for as long as it is mounted. */
export function useRegisterComposer() {
  useEffect(() => {
    openComposers += 1;
    composerChanged();
    return () => {
      openComposers -= 1;
      composerChanged();
    };
  }, []);
}

/** True while any comment box is open. */
export const useComposerOpen = () =>
  useSyncExternalStore(
    (l) => {
      composerListeners.add(l);
      return () => composerListeners.delete(l);
    },
    () => openComposers > 0,
    () => false,
  );

/** What a comment box needs from the review screen. Absent in places that only read (no buttons shown). */
export interface ReviewWrite {
  prKey: string;
  writes: CommentWrites;
  /** Footer the server appends to everything prr posts. */
  disclosureNote: string;
  /** Open the new-task form on the Tasks tab, linked to this comment. Absent where there are no tasks (`caps.tasks`). */
  createTask?: (commentId: string) => void;
  /** The PR's tasks, for the "task" chip and the linked-task list of a comment. Only with `createTask`. */
  tasks?: Task[];
  /** Open the Tasks tab with this task current. */
  goToTask?: (taskId: string) => void;
}

export const ReviewWriteContext = createContext<ReviewWrite | null>(null);
export const useReviewWrite = () => useContext(ReviewWriteContext);

/** Operations a thread or draft box offers to the keyboard (`r`, Shift+X, `e`). */
export interface FocusOps {
  reply?: () => void;
  resolve?: () => void;
  edit?: () => void;
  /** `g t`: a task on this comment. */
  task?: () => void;
}

interface Entry {
  id: string;
  el: () => HTMLElement | null;
  ops: () => FocusOps;
}

const entries = new Map<string, Entry>();
let lastTouched: string | null = null;

/**
 * Register a box so `r` / Shift+X / `e` can find it. The target is the box that holds the focused element,
 * or the one clicked last (spec 6, Threads).
 */
export function useFocusTarget(id: string, ops: FocusOps) {
  const ref = useRef<HTMLDivElement>(null);
  const opsRef = useRef(ops);
  opsRef.current = ops;
  useEffect(() => {
    const entry: Entry = {
      id,
      el: () => ref.current,
      ops: () => opsRef.current,
    };
    entries.set(id, entry);
    return () => {
      entries.delete(id);
      if (lastTouched === id) lastTouched = null;
    };
  }, [id]);
  return {
    ref,
    onPointerDownCapture: () => {
      lastTouched = id;
    },
    onFocusCapture: () => {
      lastTouched = id;
    },
  };
}

/** The box a key press applies to: focus first, then last clicked. */
export function currentTarget(op: keyof FocusOps): FocusOps | null {
  const active = document.activeElement;
  for (const e of entries.values()) {
    const el = e.el();
    if (el && active && el.contains(active) && e.ops()[op]) return e.ops();
  }
  const last = lastTouched ? entries.get(lastTouched) : undefined;
  return last?.ops()[op] ? last.ops() : null;
}

export function runFocusOp(op: keyof FocusOps): void {
  currentTarget(op)?.[op]?.();
}
