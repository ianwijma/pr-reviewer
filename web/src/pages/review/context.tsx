import { createContext, useContext, useEffect, useRef } from "react";
import type { CommentWrites } from "../../api/comments";

/** What a comment box needs from the review screen. Absent in places that only read (no buttons shown). */
export interface ReviewWrite {
  prKey: string;
  writes: CommentWrites;
  /** Footer the server appends to everything prr posts. */
  disclosureNote: string;
}

export const ReviewWriteContext = createContext<ReviewWrite | null>(null);
export const useReviewWrite = () => useContext(ReviewWriteContext);

/** Operations a thread or draft box offers to the keyboard (`r`, Shift+X, `e`). */
export interface FocusOps {
  reply?: () => void;
  resolve?: () => void;
  edit?: () => void;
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
