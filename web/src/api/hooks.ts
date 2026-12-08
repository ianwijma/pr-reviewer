import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { DiffRangeKind } from "../generated/DiffRangeKind";
import type { FilesResponse } from "../generated/FilesResponse";
import type { LocalUpdate } from "../generated/LocalUpdate";
import type { Settings } from "../generated/Settings";
import type { ViewedState } from "../generated/ViewedState";
import { api, ApiError, type WatchedReposBody } from "./client";

export const queryKeys = {
  pr: (prKey: string) => ["pr", prKey] as const,
  prFiles: (prKey: string, headSha: string, range: DiffRangeKind) => ["prFiles", prKey, headSha, range] as const,
  state: ["state"] as const,
  inbox: ["inbox"] as const,
  settings: ["settings"] as const,
  themes: ["themes"] as const,
  repos: ["github-repos"] as const,
  watched: ["watched-repos"] as const,
};

export const useAppState = () => useQuery({ queryKey: queryKeys.state, queryFn: api.state, retry: false });
export const useInbox = () => useQuery({ queryKey: queryKeys.inbox, queryFn: api.inbox });
export const useSettings = () => useQuery({ queryKey: queryKeys.settings, queryFn: api.settings });
export const useThemes = () => useQuery({ queryKey: queryKeys.themes, queryFn: api.themes });
export const useGithubRepos = (enabled = true) =>
  useQuery({ queryKey: queryKeys.repos, queryFn: api.githubRepos, enabled });
export const useWatchedRepos = (enabled = true) =>
  useQuery({ queryKey: queryKeys.watched, queryFn: api.watchedRepos, enabled });

export function useSaveSettings() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (s: Settings) => api.saveSettings(s),
    onSuccess: (saved, sent) => {
      const next = saved ?? sent;
      qc.setQueryData(queryKeys.settings, next);
      qc.setQueryData(queryKeys.state, (old: { settings: Settings } | undefined) =>
        old ? { ...old, settings: next } : old,
      );
    },
  });
}

export function useSync() {
  return useMutation({ mutationFn: api.sync });
}

export function useTestGithubToken() {
  return useMutation({ mutationFn: (token: string) => api.testGithubToken(token) });
}

export function useAddGithubAccount() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (token: string) => api.addGithubAccount(token),
    onSuccess: () => qc.invalidateQueries({ queryKey: queryKeys.state }),
  });
}

export function useRemoveAccount() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: number) => api.removeAccount(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: queryKeys.state }),
  });
}

export function useSetWatchedRepos() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: WatchedReposBody) => api.setWatchedRepos(body),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: queryKeys.state });
      void qc.invalidateQueries({ queryKey: queryKeys.watched });
      void qc.invalidateQueries({ queryKey: queryKeys.inbox });
    },
  });
}

/** Open PR polling (P1, plan 4.5): detail every 20 s while the screen is open; paused while the tab is hidden. */
export const PR_POLL_MS = 20_000;

export const usePr = (prKey: string) =>
  useQuery({
    queryKey: queryKeys.pr(prKey),
    queryFn: () => api.pr(prKey),
    refetchInterval: PR_POLL_MS,
    refetchIntervalInBackground: false,
    retry: (count, error) => !(error instanceof ApiError && error.status === 404) && count < 1,
  });

/** Files refetch only when the head sha changes (it is part of the key). */
export const usePrFiles = (prKey: string, headSha: string | undefined, range: DiffRangeKind, enabled = true) =>
  useQuery({
    queryKey: queryKeys.prFiles(prKey, headSha ?? "", range),
    queryFn: () => api.prFiles(prKey, range),
    enabled: !!headSha && enabled,
    staleTime: Infinity,
    placeholderData: keepPreviousData,
    retry: (count, error) => !(error instanceof ApiError && error.status === 404) && count < 1,
  });

/** Viewed toggle: optimistic update of every cached file list of the PR, rollback on error. */
export function useSetViewed(prKey: string) {
  const qc = useQueryClient();
  const prefix = ["prFiles", prKey] as const;
  const patch = (path: string, viewed: ViewedState) =>
    qc.setQueriesData<FilesResponse>({ queryKey: prefix }, (old) =>
      old ? { ...old, files: old.files.map((f) => (f.path === path ? { ...f, viewed } : f)) } : old,
    );
  return useMutation({
    mutationFn: (v: { path: string; viewed: boolean }) => api.setViewed(prKey, v.path, v.viewed),
    onMutate: async (v) => {
      await qc.cancelQueries({ queryKey: prefix });
      const before = qc.getQueriesData<FilesResponse>({ queryKey: prefix });
      patch(v.path, v.viewed ? "viewed" : "unviewed");
      return { before };
    },
    onError: (_e, _v, ctx) => {
      for (const [key, data] of ctx?.before ?? []) qc.setQueryData(key, data);
    },
    onSuccess: (res) => {
      if (res?.viewed) patch(res.path, res.viewed);
    },
  });
}

export function useUpdateLocal() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (v: { prKey: string; body: LocalUpdate }) => api.updateLocal(v.prKey, v.body),
    onSuccess: () => qc.invalidateQueries({ queryKey: queryKeys.inbox }),
  });
}
