import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { ClusterDetail } from "../generated/ClusterDetail";
import type { ClusterSummary } from "../generated/ClusterSummary";
import type { ClusterSummaryStarted } from "../generated/ClusterSummaryStarted";
import { request } from "./client";
import { queryKeys } from "./hooks";

/** `clusterCheck` and `syncDone` (events.tsx) invalidate `list` and `detail(id)`. */
export const clusterKeys = {
  list: ["clusters"] as const,
  detail: (id: number) => ["cluster", id] as const,
};

/** Body of PUT /api/clusters/{id}: a field left out stays as it is, `null` clears it. */
export interface ClusterUpdate {
  representative?: string | null;
  sampleSize?: number | null;
}

const url = (id: number) => `/api/clusters/${id}`;

export const clusterApi = {
  list: () => request<ClusterSummary[]>("GET", "/api/clusters"),
  detail: (id: number) => request<ClusterDetail>("GET", url(id)),
  update: (id: number, body: ClusterUpdate) => request<ClusterDetail>("PUT", url(id), body),
  check: (id: number) => request<ClusterDetail>("POST", `${url(id)}/check`),
  repick: (id: number) => request<ClusterDetail>("POST", `${url(id)}/repick`),
  summary: (id: number) => request<ClusterSummaryStarted>("POST", `${url(id)}/summary`),
  removeMember: (id: number, prKey: string) =>
    request<void>("DELETE", `${url(id)}/members/${encodeURIComponent(prKey)}`),
};

export const useClusters = () => useQuery({ queryKey: clusterKeys.list, queryFn: clusterApi.list });

export const useCluster = (id: number | null) =>
  useQuery({ queryKey: clusterKeys.detail(id ?? -1), queryFn: () => clusterApi.detail(id as number), enabled: id !== null });

function useClusterWrite<V>(id: number, fn: (v: V) => Promise<ClusterDetail>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: (detail) => {
      qc.setQueryData(clusterKeys.detail(id), detail);
      void qc.invalidateQueries({ queryKey: clusterKeys.list });
    },
  });
}

/** Choose the representative or the sample size. */
export const useUpdateCluster = (id: number) => useClusterWrite<ClusterUpdate>(id, (b) => clusterApi.update(id, b));

/** Run the equivalence check; progress arrives as `clusterCheck`. */
export const useCheckCluster = (id: number) => useClusterWrite<void>(id, () => clusterApi.check(id));

/** Redraw the unviewed picks. */
export const useRepickCluster = (id: number) => useClusterWrite<void>(id, () => clusterApi.repick(id));

/** Start the AI pattern summary (user-started only, decision 176). Answers the AI run id. */
export function useSummarizeCluster(id: number) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => clusterApi.summary(id),
    onSuccess: () => void qc.invalidateQueries({ queryKey: clusterKeys.detail(id) }),
  });
}

/** Take a PR out of this cluster only. */
export function useRemoveClusterMember(id: number) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (prKey: string) => clusterApi.removeMember(id, prKey),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: clusterKeys.detail(id) });
      void qc.invalidateQueries({ queryKey: clusterKeys.list });
      void qc.invalidateQueries({ queryKey: queryKeys.inbox });
    },
  });
}
