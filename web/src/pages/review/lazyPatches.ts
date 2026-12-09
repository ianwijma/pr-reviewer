import { useQueries } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";
import { api, isDiffTooLarge } from "../../api/client";
import type { PatchResult } from "./model";

export const filePatchKey = (prKey: string, headSha: string, path: string, from = "") =>
  ["filePatch", prKey, headSha, path, from] as const;

export type LazyStatus = "loading" | "error";

export interface LazyPatches {
  /** Fetched (or refused) patches by path, to merge into the file list. */
  results: ReadonlyMap<string, PatchResult>;
  /** Files whose patch is on the way or failed; absent = done or not asked for. */
  status: ReadonlyMap<string, LazyStatus>;
  retry: (path: string) => void;
}

/**
 * Fetch the patch of lazy files (`GET /files/patch?path=`) once they are wanted (shown, or one of the
 * next two). Every path asked for stays asked for until the head changes; answers are cached for good.
 * A 422 `diffTooLarge` is a result, not an error. With `from` (the "since my review" range) the
 * patch is the two-commit diff `from..head`; it is cached apart from the PR's own patch.
 */
export function useLazyPatches(prKey: string, headSha: string, wanted: string[], from?: string): LazyPatches {
  const scope = `${headSha}|${from ?? ""}`;
  const [asked, setAsked] = useState<{ sha: string; paths: string[] }>({ sha: scope, paths: [] });
  const wantedKey = wanted.join("\n");
  useEffect(() => {
    setAsked((a) => {
      const paths = a.sha === scope ? a.paths : [];
      const fresh = wanted.filter((p) => !paths.includes(p));
      return a.sha === scope && fresh.length === 0 ? a : { sha: scope, paths: [...paths, ...fresh] };
    });
    // `wantedKey` stands for `wanted`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wantedKey, scope]);
  const paths = asked.sha === scope ? asked.paths : [];

  const queries = useQueries({
    queries: paths.map((path) => ({
      queryKey: filePatchKey(prKey, headSha, path, from),
      queryFn: async (): Promise<PatchResult> => {
        try {
          return { kind: "ok", file: await api.filePatch(prKey, path, from) };
        } catch (e) {
          if (isDiffTooLarge(e)) return { kind: "tooLarge" };
          throw e;
        }
      },
      staleTime: Infinity,
      gcTime: 5 * 60_000,
      retry: false,
    })),
  });

  return useMemo(() => {
    const results = new Map<string, PatchResult>();
    const status = new Map<string, LazyStatus>();
    const retries = new Map<string, () => void>();
    queries.forEach((q, i) => {
      const path = paths[i];
      if (path === undefined) return;
      if (q.data) results.set(path, q.data);
      else if (q.isError) status.set(path, "error");
      else status.set(path, "loading");
      retries.set(path, () => void q.refetch());
    });
    return { results, status, retry: (path: string) => retries.get(path)?.() };
    // `queries` is a new array on every render; its content changes are what matter.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [paths.join("\n"), queries.map((q) => `${q.status}:${q.fetchStatus}:${q.dataUpdatedAt}`).join("|")]);
}
