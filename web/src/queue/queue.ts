import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { api } from "../api/client";
import { queryKeys } from "../api/hooks";

/** The inbox list as it was when a PR was opened from it (spec M6 section 5). Kept per browser tab. */
export interface Queue {
  keys: string[];
  label: string;
}

export const QUEUE_STORAGE_KEY = "prr.queue";
/** How many PRs after the current one are prefetched. */
export const PREFETCH_AHEAD = 2;

export function saveQueue(queue: Queue): void {
  try {
    sessionStorage.setItem(QUEUE_STORAGE_KEY, JSON.stringify(queue));
  } catch {
    // Storage blocked or full: the queue is a convenience, the PR still opens.
  }
}

export function loadQueue(): Queue | null {
  try {
    const raw = sessionStorage.getItem(QUEUE_STORAGE_KEY);
    if (!raw) return null;
    const v = JSON.parse(raw) as Partial<Queue> | null;
    if (!v || !Array.isArray(v.keys) || !v.keys.every((k) => typeof k === "string")) return null;
    return { keys: v.keys, label: typeof v.label === "string" ? v.label : "" };
  } catch {
    return null;
  }
}

export interface QueuePosition {
  /** 1-based. */
  index: number;
  total: number;
  prev: string | null;
  next: string | null;
  label: string;
}

/** Where `prKey` sits in the queue; null when there is no queue or the PR is not in it. */
export function queuePosition(queue: Queue | null, prKey: string): QueuePosition | null {
  if (!queue) return null;
  const at = queue.keys.indexOf(prKey);
  if (at < 0) return null;
  return {
    index: at + 1,
    total: queue.keys.length,
    prev: queue.keys[at - 1] ?? null,
    next: queue.keys[at + 1] ?? null,
    label: queue.label,
  };
}

/** The next keys to warm up after `prKey`. */
export function prefetchKeys(queue: Queue | null, prKey: string, ahead = PREFETCH_AHEAD): string[] {
  const at = queue ? queue.keys.indexOf(prKey) : -1;
  return queue && at >= 0 ? queue.keys.slice(at + 1, at + 1 + ahead) : [];
}

/** Queue position of the open PR plus the two moves. `pos` is null (hide everything) outside a queue. */
export function useQueueNav(prKey: string | undefined): { pos: QueuePosition | null; goPrev: () => void; goNext: () => void } {
  const navigate = useNavigate();
  const pos = prKey ? queuePosition(loadQueue(), prKey) : null;
  const go = (key: string | null) => {
    if (key) void navigate({ to: "/pr/$key", params: { key } });
  };
  return { pos, goPrev: () => go(pos?.prev ?? null), goNext: () => go(pos?.next ?? null) };
}

/** Prefetch the detail of the next two queued PRs with the shared query client (P2). */
export function usePrefetchQueue(prKey: string): void {
  const qc = useQueryClient();
  useEffect(() => {
    for (const key of prefetchKeys(loadQueue(), prKey)) {
      void qc.prefetchQuery({ queryKey: queryKeys.pr(key), queryFn: () => api.pr(key), staleTime: 10_000 });
    }
  }, [qc, prKey]);
}
