import { useMutation, useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback } from "react";
import type { CheckoutMode } from "../generated/CheckoutMode";
import type { CheckoutRepo } from "../generated/CheckoutRepo";
import type { CheckoutSettings } from "../generated/CheckoutSettings";
import type { CheckoutStatus } from "../generated/CheckoutStatus";
import type { DiscoverResult } from "../generated/DiscoverResult";
import type { FsDirs } from "../generated/FsDirs";
import type { Settings } from "../generated/Settings";
import type { WorktreesCleared } from "../generated/WorktreesCleared";
import type { WorktreesUsage } from "../generated/WorktreesUsage";
import { request } from "./client";
import { queryKeys, useSaveSettings, useSettings } from "./hooks";

/** Checkout mode (M8): the PR status, the per-repo local clones and the worktree cache. */
export const checkoutApi = {
  status: (prKey: string) => request<CheckoutStatus>("GET", `/api/prs/${encodeURIComponent(prKey)}/checkout`),
  repos: () => request<CheckoutRepo[]>("GET", "/api/checkout/repos"),
  /** `null` clears the path. A 400 answer carries the reason text as its message. */
  setPath: (repoId: number, path: string | null) =>
    request<{ path: string | null }>("PUT", `/api/watched-repos/${repoId}/checkout-path`, { path }),
  worktrees: () => request<WorktreesUsage>("GET", "/api/worktrees"),
  clearWorktrees: () => request<WorktreesCleared>("DELETE", "/api/worktrees"),
};

/** Status and repos sit under the jobs key: every job event refreshes them (a run changes the recorded reason). */
export const checkoutKeys = {
  status: (prKey: string) => ["ai", "jobs", "checkout", "status", prKey] as const,
  repos: ["ai", "jobs", "checkout", "repos"] as const,
  worktrees: ["checkout", "worktrees"] as const,
};

/** Mode and reason of one PR: "checkout" when a run would get a worktree, else "api" with the reason. */
export const useCheckoutStatus = (prKey: string, enabled = true) =>
  useQuery({ queryKey: checkoutKeys.status(prKey), queryFn: () => checkoutApi.status(prKey), enabled, retry: false });

/** Modes of several PRs (the start dialog); a status still loading or failed counts as "api". */
export function useCheckoutModes(prKeys: readonly string[]): CheckoutMode[] {
  return useQueries({
    queries: prKeys.map((k) => ({
      queryKey: checkoutKeys.status(k),
      queryFn: () => checkoutApi.status(k),
      retry: false,
    })),
    combine: (rs) => rs.map((r): CheckoutMode => r.data?.mode ?? "api"),
  });
}

export const useCheckoutRepos = () => useQuery({ queryKey: checkoutKeys.repos, queryFn: checkoutApi.repos });

/** Save (or clear) the local clone of a watched repo. Errors keep the server's reason text. */
export function useSetCheckoutPath() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ repoId, path }: { repoId: number; path: string | null }) => checkoutApi.setPath(repoId, path),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: checkoutKeys.repos });
      void qc.invalidateQueries({ queryKey: ["ai", "jobs", "checkout", "status"] });
    },
  });
}

/** Folder browser: sub folders of an absolute path (no path: the home folder). */
export const fsApi = {
  dirs: (path: string | null, hidden: boolean) => {
    const q = new URLSearchParams();
    if (path) q.set("path", path);
    if (hidden) q.set("hidden", "1");
    const s = q.toString();
    return request<FsDirs>("GET", `/api/fs/dirs${s ? `?${s}` : ""}`);
  },
};

/** Scan the given folders (or the saved roots) for clones of the watched repos. Stores nothing. */
export function useDiscoverClones() {
  return useMutation({
    mutationFn: (roots?: string[]) => request<DiscoverResult>("POST", "/api/checkout/discover", roots ? { roots } : {}),
  });
}

export const useWorktrees =() => useQuery({ queryKey: checkoutKeys.worktrees, queryFn: checkoutApi.worktrees });

export function useClearWorktrees() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: checkoutApi.clearWorktrees,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: checkoutKeys.worktrees });
      void qc.invalidateQueries({ queryKey: checkoutKeys.repos });
    },
  });
}

/** `settings.checkout` and a saver that changes it and leaves the rest of the settings as loaded. */
export function useCheckoutSettings() {
  const qc = useQueryClient();
  const settings = useSettings();
  const save = useSaveSettings();
  const { mutate } = save;
  const update = useCallback(
    (next: (c: CheckoutSettings) => CheckoutSettings) => {
      // Read the cache, not the render: two quick changes must both land.
      const cur = qc.getQueryData<Settings>(queryKeys.settings);
      if (!cur?.checkout) return;
      const merged: Settings = { ...cur, checkout: next(cur.checkout) };
      qc.setQueryData(queryKeys.settings, merged);
      mutate(merged, {
        onSuccess: () => void qc.invalidateQueries({ queryKey: checkoutKeys.repos }),
        onError: () => void qc.invalidateQueries({ queryKey: queryKeys.settings }),
      });
    },
    [qc, mutate],
  );
  return { checkout: settings.data?.checkout, update, saving: save.isPending, error: save.error };
}

// ---- banner dismissal (per PR, localStorage) ----

/** Key of the per-PR dismissal of the API-only banner (spec section 2). */
export const bannerDismissKey = (prKey: string) => `prr.checkoutBanner.dismissed:${prKey}`;

export function isBannerDismissed(prKey: string): boolean {
  try {
    return window.localStorage.getItem(bannerDismissKey(prKey)) !== null;
  } catch {
    return false;
  }
}

export function dismissBanner(prKey: string): void {
  try {
    window.localStorage.setItem(bannerDismissKey(prKey), "1");
  } catch {
    // Storage blocked: the banner just comes back on reload.
  }
}

// ---- display text, shared by chips and tooltips ----

/** `199 MB`, `1.4 GB`: binary units, one decimal from GB up. */
export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i += 1;
  }
  return `${i >= 2 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}

/** Tooltip of the review header chip. */
export function modeTooltip(s: CheckoutStatus): string {
  if (s.mode === "checkout") {
    return `Checkout: AI reads code around the change in a worktree${s.sparse ? " (sparse)" : ""}`;
  }
  return `API only: ${s.reason ?? "no local checkout"}`;
}
