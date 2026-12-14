import type { InfiniteData } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import type { RepoGroup } from "../generated/RepoGroup";
import type { RepoPage } from "../generated/RepoPage";

/** Value that follows `value` after it has been stable for `ms`. */
export function useDebounced<T>(value: T, ms: number): T {
  const [out, setOut] = useState(value);
  useEffect(() => {
    const t = setTimeout(() => setOut(value), ms);
    return () => clearTimeout(t);
  }, [value, ms]);
  return out;
}

/** Repos and warnings of all loaded pages of one forge. */
export function flattenPages(data: InfiniteData<RepoPage, unknown> | undefined): { groups: RepoGroup[]; warnings: string[] } {
  const groups: RepoGroup[] = [];
  const warnings: string[] = [];
  const byOwner = new Map<string, RepoGroup>();
  const seen = new Set<string>();
  for (const page of data?.pages ?? []) {
    for (const w of page.warnings) if (!warnings.includes(w)) warnings.push(w);
    for (const r of page.repos) {
      const id = `${page.forge}:${r.owner}/${r.name}`;
      if (seen.has(id)) continue;
      seen.add(id);
      const k = `${page.forge}:${r.owner}`;
      let g = byOwner.get(k);
      if (!g) {
        g = { forge: page.forge, owner: r.owner, repos: [] };
        byOwner.set(k, g);
        groups.push(g);
      }
      g.repos.push(r);
    }
  }
  return { groups, warnings };
}

/**
 * Calls `onVisible` when the element given to the returned ref scrolls into view. The observer is
 * recreated when `version` changes, so a sentinel that stays in view after a page loaded fires again.
 * Without IntersectionObserver (old browsers, jsdom) nothing fires: the "Load more" button is the fallback.
 */
export function useSentinel(onVisible: () => void, enabled: boolean, version: number): (el: HTMLElement | null) => void {
  const cb = useRef(onVisible);
  cb.current = onVisible;
  const [el, setEl] = useState<HTMLElement | null>(null);
  useEffect(() => {
    if (!el || !enabled || typeof IntersectionObserver === "undefined") return;
    const io = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) cb.current();
    });
    io.observe(el);
    return () => io.disconnect();
  }, [el, enabled, version]);
  return setEl;
}
