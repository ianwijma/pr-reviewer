import { keepPreviousData, useInfiniteQuery, useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import type { DiffRangeKind } from "../generated/DiffRangeKind";
import type { FileContent } from "../generated/FileContent";
import type { FileStatus } from "../generated/FileStatus";
import type { FilesResponse } from "../generated/FilesResponse";
import type { Forge } from "../generated/Forge";
import type { LocalUpdate } from "../generated/LocalUpdate";
import type { RepoPage } from "../generated/RepoPage";
import type { Settings } from "../generated/Settings";
import type { ViewedState } from "../generated/ViewedState";
import { useEffect, useRef } from "react";
import { api, ApiError, isBadCursor, type BitbucketCredentials, type WatchedReposBody } from "./client";

export const queryKeys = {
  pr: (prKey: string) => ["pr", prKey] as const,
  prFiles: (prKey: string, headSha: string, range: DiffRangeKind) => ["prFiles", prKey, headSha, range] as const,
  fileContent: (prKey: string, path: string, sha: string) => ["fileContent", prKey, path, sha] as const,
  state: ["state"] as const,
  inbox: ["inbox"] as const,
  settings: ["settings"] as const,
  themes: ["themes"] as const,
  repos: (forge: Forge) => ["forge-repos", forge] as const,
  watched: ["watched-repos"] as const,
};

export const useAppState = () => useQuery({ queryKey: queryKeys.state, queryFn: api.state, retry: false });
export const useInbox = (tags: readonly string[] = []) =>
  useQuery({ queryKey: tags.length ? [...queryKeys.inbox, { tags }] : queryKeys.inbox, queryFn: () => api.inbox(tags) });
export const useSettings = () => useQuery({ queryKey: queryKeys.settings, queryFn: api.settings });
export const useThemes = () => useQuery({ queryKey: queryKeys.themes, queryFn: api.themes });
/** Repos one forge's token can see, grouped by owner (GitHub) or workspace (Bitbucket). */
export const FULL_LIST_STALE_MS = 5 * 60_000;
export const useForgeRepos = (forge: Forge, enabled = true) =>
  useQuery({
    queryKey: queryKeys.repos(forge),
    queryFn: () => api.forgeRepos(forge),
    enabled,
    retry: false,
    // The whole list is big: no re-download on focus or reopen.
    staleTime: FULL_LIST_STALE_MS,
    refetchOnWindowFocus: false,
  });
/** Paged repos of one forge, optionally filtered by `q` on the server (decision 215). */
export const useForgeRepoPages = (forge: Forge, q: string, enabled = true) => {
  const qc = useQueryClient();
  const queryKey = ["forge-repos-page", forge, q] as const;
  const query = useInfiniteQuery({
    queryKey,
    queryFn: ({ pageParam }) => api.forgeReposPage(forge, pageParam, q),
    initialPageParam: null as string | null,
    getNextPageParam: (last: RepoPage) => last.nextCursor,
    placeholderData: keepPreviousData,
    enabled,
    retry: false,
    // A refetch re-reads every loaded page: no refetch on tab focus.
    refetchOnWindowFocus: false,
    staleTime: 5 * 60_000,
  });
  // A next page the server no longer understands (400 badCursor, e.g. after an upgrade): start
  // this forge+q list over from page 1, at most ONCE automatically. If the server refuses a cursor
  // it just handed out, the reset would loop (page 1 -> next page -> badCursor -> reset ...), so
  // the second refusal shows the normal error. `retry` clears the counter.
  const resets = useRef({ key: "", n: 0 });
  const key = `${forge}|${q}`;
  if (resets.current.key !== key) resets.current = { key, n: 0 };
  // A next page that loaded proves the cursors work again: a later refusal may reset once more.
  if ((query.data?.pages.length ?? 0) >= 2) resets.current.n = 0;
  const badCursor = query.isFetchNextPageError && isBadCursor(query.error);
  // Until the reset effect has run, the refusal counts as loading, not as an error (no flash).
  const resetPending = badCursor && resets.current.n === 0;
  useEffect(() => {
    if (!resetPending) return;
    resets.current.n = 1;
    void qc.resetQueries({ queryKey });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [resetPending, qc, forge, q]);
  /** Retry the failed request: the next page when some pages are loaded, else the first load. */
  const retry = () => {
    resets.current.n = 0;
    if (query.isFetchNextPageError) void query.fetchNextPage();
    else void query.refetch();
  };
  const view = resetPending
    ? ({ ...query, isError: false, error: null, isFetchNextPageError: false, isFetchingNextPage: true } as unknown as typeof query)
    : query;
  return { ...view, retry };
};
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

export function useTestBitbucket() {
  return useMutation({ mutationFn: (c: BitbucketCredentials) => api.testBitbucket(c) });
}

export function useAddBitbucketAccount() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (c: BitbucketCredentials) => api.addBitbucketAccount(c),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: queryKeys.repos("bitbucket") });
      return qc.invalidateQueries({ queryKey: queryKeys.state });
    },
  });
}

export function useRemoveAccount() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: number) => api.removeAccount(id),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: queryKeys.watched });
      void qc.invalidateQueries({ queryKey: queryKeys.inbox });
      return qc.invalidateQueries({ queryKey: queryKeys.state });
    },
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

/** One file at one commit. Immutable (the sha pins it), so it is cached for good and never retried. */
export const fileContentOptions = (prKey: string, path: string, sha: string) => ({
  queryKey: queryKeys.fileContent(prKey, path, sha),
  queryFn: () => api.fileContent(prKey, path, sha),
  staleTime: Infinity,
  gcTime: 5 * 60_000,
  retry: false,
});

/** What the diff needs from a file's two sides. `null` text = the side does not exist (added / removed file). */
export interface FileSides {
  oldText: string | null;
  newText: string | null;
}

export interface FileSidesRequest {
  path: string;
  oldPath?: string;
  status: FileStatus;
  /** Commit of the old side: the base, or the commit of the last review in the interdiff range. */
  oldSha: string;
  newSha: string;
}

/** Text of a fetched side, or an error when it cannot be shown (binary, too large, missing). */
function sideText(c: FileContent): string {
  if (c.text === undefined || c.text === null || c.binary || c.tooLarge) {
    throw new Error(c.binary ? "binary" : c.tooLarge ? "too large" : "missing");
  }
  return c.text;
}

/** Fetch both sides of a file (one request for an added or removed file). Rejects when a side is unusable. */
export async function fetchFileSides(qc: QueryClient, prKey: string, f: FileSidesRequest): Promise<FileSides> {
  const get = async (path: string, sha: string) => sideText(await qc.fetchQuery(fileContentOptions(prKey, path, sha)));
  const [oldText, newText] = await Promise.all([
    f.status === "added" ? null : get(f.oldPath ?? f.path, f.oldSha),
    f.status === "removed" ? null : get(f.path, f.newSha),
  ]);
  return { oldText, newText };
}

/** Both sides of a file, fetched only while `enabled` (the full-file view). `error` = fall back to the patch. */
export function useFileSides(prKey: string, f: FileSidesRequest | undefined, enabled: boolean) {
  const qc = useQueryClient();
  return useQuery({
    queryKey: ["fileSides", prKey, f?.path, f?.oldPath, f?.status, f?.oldSha, f?.newSha] as const,
    queryFn: () => fetchFileSides(qc, prKey, f!),
    enabled: enabled && !!f,
    staleTime: Infinity,
    retry: false,
  });
}

/** Refetch the PR and its file lists (after a "the PR changed" refusal). Local drafts are kept. */
export function useReloadPr(prKey: string) {
  const qc = useQueryClient();
  return () => {
    void qc.invalidateQueries({ queryKey: queryKeys.pr(prKey) });
    void qc.invalidateQueries({ queryKey: ["prFiles", prKey] });
  };
}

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
