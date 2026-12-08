import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { LocalUpdate } from "../generated/LocalUpdate";
import type { Settings } from "../generated/Settings";
import { api, type WatchedReposBody } from "./client";

export const queryKeys = {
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

export function useUpdateLocal() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (v: { prKey: string; body: LocalUpdate }) => api.updateLocal(v.prKey, v.body),
    onSuccess: () => qc.invalidateQueries({ queryKey: queryKeys.inbox }),
  });
}
