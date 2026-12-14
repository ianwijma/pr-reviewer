import { useMemo, useRef, useState, type KeyboardEvent } from "react";
import { api } from "../../api/client";
import { useQueryClient } from "@tanstack/react-query";
import { FULL_LIST_STALE_MS, queryKeys, useAppState, useForgeRepoPages, useForgeRepos } from "../../api/hooks";
import type { RepoGroup } from "../../generated/RepoGroup";
import { flattenPages, useDebounced, useSentinel } from "../../api/repoPages";
import { groupState, mineKeys, selectAllVisible, selectNoneVisible, selectRange, setMany } from "./repoSelection";
import type { WatchedReposBody } from "../../api/client";
import type { Forge } from "../../generated/Forge";
import { ForgeLogo, forgeName } from "../inbox/ForgeLogo";

/** Key of one watched repo across forges (owner/name can exist on both). */
export const watchKey = (r: { forge: Forge; owner: string; name: string }) => `${r.forge}:${r.owner}/${r.name}`;

function parse(k: string): WatchedReposBody["repos"][number] {
  const c = k.indexOf(":");
  const rest = k.slice(c + 1);
  const i = rest.indexOf("/");
  return { forge: k.slice(0, c) as Forge, owner: rest.slice(0, i), name: rest.slice(i + 1) };
}

/**
 * Small repo picker over GET /api/forges/:forge/repos, one list per connected forge (Bitbucket grouped
 * by workspace). Saving replaces the whole watched set, all forges at once.
 */
export function RepoPicker({
  initial,
  forges,
  saving,
  onSave,
  onCancel,
}: {
  /** `watchKey` of the repos watched now. */
  initial: ReadonlySet<string>;
  /** Forges with a connected account. */
  forges: ReadonlyArray<Forge>;
  saving: boolean;
  onSave: (repos: WatchedReposBody["repos"]) => void;
  onCancel: () => void;
}) {
  const [picked, setPicked] = useState<Set<string>>(() => new Set(initial));
  const [filter, setFilter] = useState("");
  // The filter goes to the server (decision 215), debounced; ticks stay across filters and pages.
  const q = useDebounced(filter.trim(), 250);
  const gh = useForgeRepoPages("github", q, forges.includes("github"));
  const bb = useForgeRepoPages("bitbucket", q, forges.includes("bitbucket"));
  const queries = { github: gh, bitbucket: bb } as const;
  const views = { github: useMemo(() => flattenPages(gh.data), [gh.data]), bitbucket: useMemo(() => flattenPages(bb.data), [bb.data]) };
  const shown = useMemo(() => (["github", "bitbucket"] as const).filter((f) => forges.includes(f)), [forges]);
  const active_ = shown.map((f) => queries[f]);
  const hasMore = active_.some((x) => x.hasNextPage);
  const loadingMore = active_.some((x) => x.isFetchingNextPage);
  const pagesLoaded = active_.reduce((n, x) => n + (x.data?.pages.length ?? 0), 0);
  const anyError = active_.some((x) => x.isError);
  const loadMore = () => {
    for (const x of active_) if (x.hasNextPage && !x.isFetchingNextPage && !x.isError) void x.fetchNextPage();
  };
  /** Retry the failed forge: its next page when some pages are loaded, else the first load. */
  const retry = (x: (typeof active_)[number]) => {
    if (x.isFetchNextPageError) void x.fetchNextPage();
    else void x.refetch();
  };
  // A failed forge waits for its Retry; the others keep loading.
  const canLoadMore = active_.some((x) => x.hasNextPage && !x.isError);
  const sentinelRef = useSentinel(loadMore, canLoadMore && !loadingMore, pagesLoaded);
  const warnings = shown.flatMap((f) => views[f].warnings);
  const [mineBusy, setMineBusy] = useState(false);
  const [mineError, setMineError] = useState<string | null>(null);

  const appState = useAppState();
  const ghLogin = (appState.data?.accounts ?? []).find((a) => a.forge === "github")?.login;
  const listRef = useRef<HTMLDivElement>(null);
  const filterRef = useRef<HTMLInputElement>(null);
  const [anchor, setAnchor] = useState<string | null>(null);
  const [active, setActive] = useState<string | null>(null);

  /** Rows shown after the filter, per forge and owner group; `flat` is the visible order of keys. */
  const { groups, flat } = useMemo(() => {
    const out: Record<string, Array<{ owner: string; rows: Array<{ key: string; full: string; private: boolean }> }>> = {};
    const flatKeys: string[] = [];
    for (const forge of shown) {
      out[forge] = views[forge].groups.map((g) => {
        const rows = g.repos.map((r) => ({ key: watchKey({ forge, owner: g.owner, name: r.name }), full: `${g.owner}/${r.name}`, private: !!r.private }));
        for (const r of rows) flatKeys.push(r.key);
        return { owner: g.owner, rows };
      }).filter((g) => g.rows.length > 0);
    }
    return { groups: out, flat: flatKeys };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shown, views.github, views.bitbucket]);

  // The full list is read in the background, only after the first page arrived (decision 219), for
  // the count on "Watch all my repos". If it has not arrived or failed, the click reads it itself.
  const fullList = useForgeRepos("github", forges.includes("github") && !!ghLogin && gh.data !== undefined);
  const queryClient = useQueryClient();
  const mineOf = (all: ReadonlyArray<RepoGroup>) =>
    mineKeys(all, ghLogin, (owner, g) => g.repos.map((r) => watchKey({ forge: "github", owner, name: r.name })));
  const mineCount = fullList.data ? mineOf(fullList.data).length : null;
  /** "Watch all my repos": the full list (the paged list may not have it all). */
  const watchMine = async () => {
    setMineBusy(true);
    setMineError(null);
    try {
      // Same key as the background query: reuses its cache or its in-flight request.
      const all = await queryClient.fetchQuery({
        queryKey: queryKeys.repos("github"),
        queryFn: () => api.forgeRepos("github"),
        staleTime: FULL_LIST_STALE_MS,
      });
      const keys = mineOf(all);
      setPicked((p) => setMany(p, keys, true));
    } catch (e) {
      setMineError(e instanceof Error ? e.message : "Could not load repos.");
    } finally {
      setMineBusy(false);
    }
  };
  const pickedVisible = useMemo(() => flat.reduce((n, k) => n + (picked.has(k) ? 1 : 0), 0), [flat, picked]);

  const onCheck = (key: string, shift: boolean) => {
    const on = !picked.has(key);
    setPicked((prev) => (shift ? selectRange(prev, flat, anchor, key, on) : setMany(prev, [key], on)));
    setAnchor(key);
    setActive(key);
  };

  const focusKey = (key: string | undefined) => {
    if (!key) return;
    setActive(key);
    listRef.current?.querySelector<HTMLInputElement>(`input[data-repo-key="${CSS.escape(key)}"]`)?.focus();
  };

  const onListKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const key = (e.target as HTMLElement).getAttribute("data-repo-key");
    if (key === null || flat.length === 0) return;
    const i = flat.indexOf(key);
    if (e.key === "ArrowDown") focusKey(flat[Math.min(i + 1, flat.length - 1)]);
    else if (e.key === "ArrowUp") {
      if (i <= 0) filterRef.current?.focus();
      else focusKey(flat[i - 1]);
    } else if (e.key === "Home") focusKey(flat[0]);
    else if (e.key === "End") focusKey(flat[flat.length - 1]);
    else return;
    e.preventDefault();
  };

  const onFilterKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown" && flat.length > 0) {
      e.preventDefault();
      focusKey(flat[0]);
    }
  };

  const tabKey = active !== null && flat.includes(active) ? active : flat[0];

  return (
    <div className="card" data-ui="card" data-prr="settings.repos.picker">
      <div className="ch" data-ui="card-header" data-prr="settings.repos.picker.header">
        <h2 data-prr="settings.repos.picker.header.title">Choose repos to watch</h2>
        <span className="chip" data-ui="chip" data-prr="settings.repos.picker.header.count">{picked.size}</span>
      </div>
      <div className="cb" data-prr="settings.repos.picker.body">
        <div className="inp" data-ui="field" data-prr="settings.repos.picker.filter">
          <input
            type="search"
            value={filter}
            ref={filterRef}
            onKeyDown={onFilterKeyDown}
            onChange={(e) => setFilter(e.target.value)}
            placeholder="Filter repos…"
            aria-label="Filter repos"
            style={{ flex: 1, minWidth: 0, background: "transparent", border: 0, outline: 0, color: "inherit", font: "inherit" }}
            data-prr="settings.repos.picker.filter.input"
          />
        </div>
        <div className="picker-toolbar" data-prr="settings.repos.picker.toolbar">
          <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled={flat.length === 0} onClick={() => setPicked((p) => selectAllVisible(p, flat))} data-prr="settings.repos.picker.toolbar.all">Select all</button>
          <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled={flat.length === 0} onClick={() => setPicked((p) => selectNoneVisible(p, flat))} data-prr="settings.repos.picker.toolbar.none">Select none</button>
          <span className="spacer" data-prr="settings.repos.picker.toolbar.spacer" />
          <span data-text="secondary" role="status" data-prr="settings.repos.picker.toolbar.count">{pickedVisible} of {flat.length} selected</span>
        </div>
        {warnings.length > 0 && (
          <div data-ui="notice" data-tone="warn" style={{ padding: "6px 8px", fontSize: 12 }} data-prr="settings.repos.picker.warnings">
            {warnings.map((w) => (
              <div key={w} data-prr="settings.repos.picker.warnings.item">{w}</div>
            ))}
          </div>
        )}
        <div className="picker-list" ref={listRef} onKeyDown={onListKeyDown} data-ui="list" data-prr="settings.repos.picker.list">
          {shown.map((forge) => {
            const repos = queries[forge];
            return (
              <div key={forge} data-forge={forge === "github" ? "gh" : "bb"} data-prr="settings.repos.picker.forge">
                <div className="picker-owner" data-text="secondary" data-prr="settings.repos.picker.forge.title">
                  {forgeName(forge)}
                  {forge === "github" && ghLogin && (
                    <button
                      type="button"
                      className="btn sm"
                      data-ui="button"
                      data-size="sm"
                      disabled={mineBusy}
                      onClick={() => void watchMine()}
                      data-prr="settings.repos.picker.forge.mine"
                    >
                      {mineBusy ? "Loading…" : mineCount === null ? "Watch all my repos" : `Watch all my repos (${mineCount})`}
                    </button>
                  )}
                </div>
                {forge === "github" && mineError && (
                  <div className="ph" data-text="secondary" data-tone="bad" data-prr="settings.repos.picker.mine-error">{mineError}</div>
                )}
                {repos.isPending && <div className="ph" data-text="secondary" data-prr="settings.repos.picker.loading">Loading repos…</div>}
                {repos.isError && (
                  <div className="ph" role="alert" data-text="secondary" data-tone="bad" data-prr="settings.repos.picker.error">
                    Could not load {forgeName(forge)} repos. {repos.error.message}{" "}
                    <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => retry(repos)} data-prr="settings.repos.picker.retry">Retry</button>
                  </div>
                )}
                {(groups[forge] ?? []).map((g) => {
                  const keys = g.rows.map((r) => r.key);
                  const st = groupState(picked, keys);
                  return (
                    <div key={g.owner} data-prr="settings.repos.picker.group">
                      <label className="picker-owner" data-text="secondary" data-prr="settings.repos.picker.group.title">
                        <input
                          type="checkbox"
                          checked={st === "all"}
                          ref={(el) => {
                            if (el) el.indeterminate = st === "some";
                          }}
                          onChange={() => setPicked((p) => setMany(p, keys, st !== "all"))}
                          aria-label={`Select all in ${g.owner}`}
                          data-prr="settings.repos.picker.group.check"
                        />{" "}
                        {forge === "bitbucket" ? `${g.owner} · workspace` : g.owner}
                      </label>
                      {g.rows.map((r) => {
                        const full = r.full;
                        const key = r.key;
                        return (
                          <div key={key} className="ph" data-prr="settings.repos.picker.item">
                            <label data-prr="settings.repos.picker.item.label">
                              <input
                                type="checkbox"
                                checked={picked.has(key)}
                                data-repo-key={key}
                                tabIndex={key === tabKey ? 0 : -1}
                                onFocus={() => setActive(key)}
                                onChange={(e) => onCheck(key, (e.nativeEvent as MouseEvent).shiftKey === true)}
                                data-prr="settings.repos.picker.item.check"
                              />
                              <ForgeLogo forge={forge} prr="settings.repos.picker.item.forge" />
                              <span className="mono" data-prr="settings.repos.picker.item.name">{full}</span>
                              {r.private && <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="settings.repos.picker.item.private">private</span>}
                            </label>
                          </div>
                        );
                      })}
                    </div>
                  );
                })}
              </div>
            );
          })}
          {canLoadMore && <div ref={sentinelRef} aria-hidden="true" style={{ height: 1 }} data-prr="settings.repos.picker.sentinel" />}
        </div>
        {loadingMore && (
          <span data-ui="status-text" role="status" data-prr="settings.repos.picker.loading-more">Loading more…</span>
        )}
        {canLoadMore && !loadingMore && (
          <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={loadMore} data-prr="settings.repos.picker.load-more">Load more</button>
        )}
        {!hasMore && !anyError && flat.length > 0 && shown.every((f) => !queries[f].isPending) && (
          <span data-text="secondary" data-prr="settings.repos.picker.all-loaded">All repos loaded</span>
        )}
        <div style={{ display: "flex", gap: 6, justifyContent: "flex-end" }} data-prr="settings.repos.picker.actions">
          <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onCancel} data-prr="settings.repos.picker.actions.cancel">Cancel</button>
          <button
            type="button"
            className="btn sm primary"
            data-ui="button"
            data-variant="primary"
            data-size="sm"
            disabled={saving}
            onClick={() => onSave([...picked].sort().map(parse))}
            data-prr="settings.repos.picker.actions.save"
          >
            Save
          </button>
        </div>
      </div>
    </div>
  );
}
