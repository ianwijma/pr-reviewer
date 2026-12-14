import type { KeyboardEvent } from "react";
import type { Forge } from "../../generated/Forge";
import type { RepoGroup } from "../../generated/RepoGroup";
import type { RepoOption } from "../../generated/RepoOption";
import { useSentinel } from "../../api/repoPages";
import { ForgeBadge } from "./ForgeBadge";

const P = "connect-repos";

export const repoKey = (r: { owner: string; name: string }) => `${r.owner}/${r.name}`;

/** Selection key: owner/name can exist on both forges, so the forge is part of it. */
export const selectionKey = (r: { forge: Forge; owner: string; name: string }) => `${r.forge}:${repoKey(r)}`;

/** Inverse of `selectionKey`. */
export function parseSelectionKey(k: string): { forge: Forge; owner: string; name: string } {
  const c = k.indexOf(":");
  const rest = k.slice(c + 1);
  const i = rest.indexOf("/");
  return { forge: k.slice(0, c) as Forge, owner: rest.slice(0, i), name: rest.slice(i + 1) };
}

type Entry = RepoOption & { forge: Forge };

function Row({ repo, checked, alt, onToggle }: { repo: Entry; checked: boolean; alt: boolean; onToggle: () => void }) {
  const onKey = (e: KeyboardEvent) => {
    if (e.key === " ") {
      e.preventDefault();
      onToggle();
    }
  };
  return (
    <div
      className="rr"
      role="checkbox"
      aria-checked={checked}
      tabIndex={0}
      aria-label={repoKey(repo)}
      onClick={onToggle}
      onKeyDown={onKey}
      {...(alt ? { "data-alt": true } : {})}
      data-prr={`${P}.group.repo`}
    >
      <span className="cbx" data-ui="checkbox" {...(checked ? { "data-checked": true } : {})} data-prr={`${P}.group.repo.checkbox`}>{checked ? "✓" : ""}</span>
      <ForgeBadge forge={repo.forge === "github" ? "gh" : "bb"} prr={`${P}.group.repo.forge`} />
      <span className="mono nm" data-prr={`${P}.group.repo.name`}>{repoKey(repo)}</span>
      <span data-text="secondary" data-prr={`${P}.group.repo.meta`}>{repo.private ? "private" : "public"}</span>
      <span className="spacer" data-prr={`${P}.group.repo.spacer`} />
    </div>
  );
}

export function StepRepos({
  groups,
  loading,
  error,
  onRetry,
  selected,
  onToggle,
  search,
  onSearch,
  saveError,
  forges,
  warnings,
  hasMore,
  loadingMore,
  pagesLoaded,
  onLoadMore,
}: {
  forges: Forge[];
  groups: RepoGroup[] | undefined;
  loading: boolean;
  error?: string;
  /** Notes from the pages, e.g. a skipped Bitbucket workspace. */
  warnings: string[];
  /** Another page exists on at least one forge. */
  hasMore: boolean;
  loadingMore: boolean;
  /** Pages fetched so far; makes the sentinel look again after each page. */
  pagesLoaded: number;
  onLoadMore: () => void;
  onRetry: () => void;
  selected: Set<string>;
  onToggle: (key: string) => void;
  search: string;
  onSearch: (s: string) => void;
  saveError?: string;
}) {
  const q = search.trim().toLowerCase();
  const tagged = (groups ?? []).map((g) => ({ ...g, repos: g.repos.map((r): Entry => ({ ...r, forge: g.forge })) }));
  const all = tagged.flatMap((g) => g.repos);
  // The server filters by the search text (decision 215); the pages are shown as they come.
  const suggested = all.filter((r) => r.suggested);
  const owners = tagged
    .map((g) => ({ forge: g.forge, owner: g.owner, repos: g.repos.filter((r) => !r.suggested) }))
    .filter((g) => g.repos.length > 0);
  const shown = suggested.length + owners.reduce((n, g) => n + g.repos.length, 0);
  const bbSelected = [...selected].filter((k) => k.startsWith("bitbucket:"));
  const bbWorkspaces = new Set(bbSelected.map((k) => parseSelectionKey(k).owner)).size;
  const ghSelected = selected.size - bbSelected.length;
  // `hasMore` already leaves out a failed forge (it waits for Retry), so a healthy one keeps loading.
  const sentinelRef = useSentinel(onLoadMore, hasMore && !loadingMore, pagesLoaded);
  let i = 0;
  const row = (r: Entry) => (
    <Row key={selectionKey(r)} repo={r} checked={selected.has(selectionKey(r))} alt={i++ % 2 === 1} onToggle={() => onToggle(selectionKey(r))} />
  );

  return (
    <div className="wi" data-prr={`${P}.content`}>
      <div data-prr={`${P}.intro`}>
        <h1 data-prr={`${P}.intro.title`}>Pick the repos to watch</h1>
        <div data-text="secondary" style={{ marginTop: 3, fontSize: 13 }} data-prr={`${P}.intro.text`}>
          prr only reads pull requests from the repos you tick. You can change this later in Settings.
        </div>
      </div>

      <div className="two repos" data-prr={`${P}.layout`}>
        <div className="card" data-ui="card" data-prr={`${P}.list`}>
          <div className="ch" data-ui="card-header" data-prr={`${P}.list.header`}>
            <h2 data-prr={`${P}.list.header.title`}>Repos your tokens can see</h2>
            <span className="chip" data-ui="chip" data-prr={`${P}.list.header.count`}>{all.length}{hasMore ? "+" : ""}</span>
            <span className="spacer" data-prr={`${P}.list.header.spacer`} />
            <span data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.list.header.hint`}>
              <span className="kbd" data-ui="keycap" data-prr={`${P}.list.header.hint.key`}>Space</span> tick
            </span>
          </div>
          <div className="cb" data-prr={`${P}.list.body`}>
            <div className="search find" data-ui="search" data-surface="well" data-prr={`${P}.list.search`}>
              <input
                type="search"
                aria-label="Search repos"
                placeholder={groups?.some((g) => g.forge === "bitbucket") ? "Search repos, owners and workspaces…" : "Search repos and owners…"}
                value={search}
                onChange={(e) => onSearch(e.target.value)}
                data-prr-focus="search"
                data-prr={`${P}.list.search.input`}
              />
              <span className="kbd" data-ui="keycap" data-prr={`${P}.list.search.key`}>/</span>
            </div>

            {loading && (
              <div data-prr={`${P}.loading`}>
                <div className="pbar" data-ui="progress" data-prr={`${P}.loading.progress`}><i data-ui="progress-fill" data-prr={`${P}.loading.progress.fill`} /></div>
                <div data-prr={`${P}.loading.skeleton`}>
                  <div className="skl" style={{ width: "80%" }} data-ui="skeleton" data-prr={`${P}.loading.skeleton.row`} />
                  <div className="skl" style={{ width: "60%" }} data-ui="skeleton" data-prr={`${P}.loading.skeleton.row`} />
                  <div className="skl" style={{ width: "70%" }} data-ui="skeleton" data-prr={`${P}.loading.skeleton.row`} />
                </div>
                <span data-ui="status-text" data-prr={`${P}.loading.status`}>Loading repos…</span>
              </div>
            )}

            {error && (
              <div role="alert" data-ui="notice" data-tone="bad" style={{ padding: "6px 8px", fontSize: 12, display: "flex", gap: 8, alignItems: "center" }} data-prr={`${P}.error`}>
                <span data-prr={`${P}.error.text`}><b data-prr={`${P}.error.title`}>Could not load repos.</b> {error}</span>
                <span className="spacer" style={{ flex: 1 }} data-prr={`${P}.error.spacer`} />
                <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onRetry} data-prr={`${P}.error.retry`}>Retry</button>
              </div>
            )}

            {warnings.length > 0 && (
              <div data-ui="notice" data-tone="warn" style={{ padding: "6px 8px", fontSize: 12 }} data-prr={`${P}.warnings`}>
                {warnings.map((w) => (
                  <div key={w} data-prr={`${P}.warnings.item`}>{w}</div>
                ))}
              </div>
            )}

            {!loading && !error && !hasMore && shown === 0 && (
              <div className="emp" data-ui="empty" data-prr={`${P}.empty`}>
                <b data-prr={`${P}.empty.title`}>{q ? "No matches" : "No repos found"}</b>
                <span data-prr={`${P}.empty.hint`}>{q ? "Try a shorter query." : "The token can not see any repo."}</span>
              </div>
            )}

            <div className="connect-list" data-prr={`${P}.groups`}>
              {suggested.length > 0 && (
                <>
                  <div className="sec-h" style={{ margin: "4px 0 2px" }} data-text="tertiary" data-prr={`${P}.group.title`}>Suggested · most recent activity</div>
                  {suggested.map(row)}
                </>
              )}
              {owners.map((g) => (
                <div key={`${g.forge}:${g.owner}`} data-forge={g.forge === "github" ? "gh" : "bb"} data-prr={`${P}.group`}>
                  <div className="sec-h" style={{ margin: "12px 0 2px" }} data-text="tertiary" data-prr={`${P}.group.title`}>
                    {g.forge === "bitbucket" ? `${g.owner} · Bitbucket workspace (${g.repos.length})` : `${g.owner} (${g.repos.length})`}
                  </div>
                  {g.repos.map(row)}
                </div>
              ))}
              {hasMore && <div ref={sentinelRef} aria-hidden="true" style={{ height: 1 }} data-prr={`${P}.sentinel`} />}
            </div>

            {loadingMore && (
              <span data-ui="status-text" role="status" data-prr={`${P}.loading-more`}>Loading more…</span>
            )}
            {hasMore && !loadingMore && (
              <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onLoadMore} data-prr={`${P}.load-more`}>Load more</button>
            )}
            {!hasMore && !loading && !error && groups !== undefined && shown > 0 && (
              <span data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.all-loaded`}>All repos loaded</span>
            )}
          </div>
        </div>

        <div className="card" data-ui="card" data-prr={`${P}.summary`}>
          <div className="ch" data-ui="card-header" data-prr={`${P}.summary.header`}>
            <h2 data-prr={`${P}.summary.header.title`}>Your selection</h2>
          </div>
          <div className="cb" style={{ padding: "12px 14px", gap: 10 }} data-prr={`${P}.summary.body`}>
            <div className="sum" data-prr={`${P}.summary.list`}>
              <div className="row" data-prr={`${P}.summary.row`}>
                <b data-prr={`${P}.summary.row.value`}>{selected.size} {selected.size === 1 ? "repo" : "repos"}</b>
                <span data-text="secondary" data-prr={`${P}.summary.row.label`}>selected</span>
              </div>
              {(ghSelected > 0 || forges.includes("github")) && (
                <div className="row" data-prr={`${P}.summary.row`}>
                  <ForgeBadge forge="gh" prr={`${P}.summary.row.forge`} />
                  <span data-prr={`${P}.summary.row.value`}>{ghSelected} GitHub {ghSelected === 1 ? "repo" : "repos"}</span>
                </div>
              )}
              {(bbSelected.length > 0 || forges.includes("bitbucket")) && (
                <div className="row" data-prr={`${P}.summary.row`}>
                  <ForgeBadge forge="bb" prr={`${P}.summary.row.forge`} />
                  <span data-prr={`${P}.summary.row.value`}>
                    {bbSelected.length} Bitbucket {bbSelected.length === 1 ? "repo" : "repos"}
                    {bbSelected.length > 0 && ` in ${bbWorkspaces} ${bbWorkspaces === 1 ? "workspace" : "workspaces"}`}
                  </span>
                </div>
              )}
            </div>
            <div data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.summary.note`}>
              The first sync reads these PRs. Checkout paths, rules files and sensitive paths are set later in Settings under Repos and checkout.
            </div>
            {saveError && (
              <div data-ui="notice" data-tone="bad" style={{ padding: "6px 8px", fontSize: 12 }} data-prr={`${P}.summary.error`}>
                <b data-prr={`${P}.summary.error.title`}>Could not save.</b> {saveError}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
