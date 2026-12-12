import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { BulkLocalRequest } from "../generated/BulkLocalRequest";
import type { BulkPreview } from "../generated/BulkPreview";
import type { BulkPreviewRequest } from "../generated/BulkPreviewRequest";
import type { BulkRun } from "../generated/BulkRun";
import type { BulkRunRequest } from "../generated/BulkRunRequest";
import type { BulkRunStarted } from "../generated/BulkRunStarted";
import { request } from "./client";
import { queryKeys } from "./hooks";

/** Query keys of the bulk runs. `bulkProgress` (events.tsx) invalidates `runs` and `run(id)`. */
export const bulkKeys = {
  runs: ["bulkRuns"] as const,
  run: (id: number) => ["bulkRun", id] as const,
  preview: (req: BulkPreviewRequest) => ["bulkPreview", req.action, req.clusterId ?? null, [...req.prKeys].sort()] as const,
};

/** How many runs the audit filter lists. */
export const BULK_RUNS_LIMIT = 200;

export const bulkApi = {
  preview: (req: BulkPreviewRequest) => request<BulkPreview>("POST", "/api/bulk/preview", req),
  start: (req: BulkRunRequest) => request<BulkRunStarted>("POST", "/api/bulk/runs", req),
  runs: (limit = BULK_RUNS_LIMIT) => request<BulkRun[]>("GET", `/api/bulk/runs?limit=${limit}`),
  run: (id: number) => request<BulkRun>("GET", `/api/bulk/runs/${id}`),
  check: (id: number) => request<BulkRun>("POST", `/api/bulk/runs/${id}/check`),
  retry: (id: number) => request<BulkRunStarted>("POST", `/api/bulk/runs/${id}/retry`),
  local: (req: BulkLocalRequest) => request<BulkRun>("POST", "/api/bulk/local", req),
};

/**
 * What a bulk action would do: targets, left-outs and the phrase to type. Nothing is written, so it
 * is a query; it is fetched fresh each time the dialog opens.
 */
export const useBulkPreview = (req: BulkPreviewRequest, enabled = true) =>
  useQuery({
    queryKey: bulkKeys.preview(req),
    queryFn: () => bulkApi.preview(req),
    enabled,
    staleTime: 0,
    gcTime: 0,
    retry: false,
  });

/** The newest bulk runs, for the audit filter (not only the runs in the loaded rows). */
export const useBulkRuns = (limit = BULK_RUNS_LIMIT) =>
  useQuery({ queryKey: [...bulkKeys.runs, limit], queryFn: () => bulkApi.runs(limit) });

/** One run with its items. The SSE `bulkProgress` event refreshes it; a slow poll covers a lost stream. */
export const useBulkRun = (id: number | null) =>
  useQuery({
    queryKey: bulkKeys.run(id ?? -1),
    queryFn: () => bulkApi.run(id as number),
    enabled: id !== null,
    refetchInterval: (q) => (q.state.data?.state === "running" ? 2000 : false),
  });

function useRefreshRuns() {
  const qc = useQueryClient();
  return (id?: number) => {
    void qc.invalidateQueries({ queryKey: bulkKeys.runs });
    if (id !== undefined) void qc.invalidateQueries({ queryKey: bulkKeys.run(id) });
    void qc.invalidateQueries({ queryKey: ["audit"] });
  };
}

/** POST /api/bulk/runs: 202 with the run id; progress arrives as `bulkProgress`. */
export function useStartBulkRun() {
  const refresh = useRefreshRuns();
  return useMutation({
    mutationFn: (req: BulkRunRequest) => bulkApi.start(req),
    onSuccess: (r) => refresh(r.runId),
  });
}

/** Confirm `unknown` steps by reading the PRs. Answers the updated run. */
export function useCheckBulkRun() {
  const qc = useQueryClient();
  const refresh = useRefreshRuns();
  return useMutation({
    mutationFn: (id: number) => bulkApi.check(id),
    onSuccess: (run) => {
      qc.setQueryData(bulkKeys.run(run.id), run);
      refresh(run.id);
    },
  });
}

/** Re-send the `failed` steps only (after confirming `unknown` ones). */
export function useRetryBulkRun() {
  const refresh = useRefreshRuns();
  return useMutation({
    mutationFn: (id: number) => bulkApi.retry(id),
    onSuccess: (r) => refresh(r.runId),
  });
}

/** Done / Snooze / Tag on many PRs at once (decision 179). Refreshes the inbox. */
export function useBulkLocal() {
  const qc = useQueryClient();
  const refresh = useRefreshRuns();
  return useMutation({
    mutationFn: (req: BulkLocalRequest) => bulkApi.local(req),
    onSuccess: (run) => {
      void qc.invalidateQueries({ queryKey: queryKeys.inbox });
      refresh(run.id);
    },
  });
}
