import { useQuery } from "@tanstack/react-query";
import { useEffect, useState, type CSSProperties } from "react";
import { fsApi, useCheckoutRepos, useCheckoutSettings, useDiscoverClones, useSetCheckoutPath } from "../../api/checkout";
import { Switch } from "../../components/AiEngineParts";
import { FolderPicker } from "../../components/FolderPicker";
import type { CheckoutRepo } from "../../generated/CheckoutRepo";
import type { DiscoverResult } from "../../generated/DiscoverResult";
import type { Forge } from "../../generated/Forge";
import { ForgeLogo } from "../inbox/ForgeLogo";

const P = "settings.repos.checkout";
/** Age options of the cleanup select (spec section 2). */
export const CLEANUP_DAYS = [1, 3, 7, 14, 30] as const;

/** Longest path shown whole while the field is not being edited. */
export const PATH_SHOWN_MAX = 48;

/** Middle ellipsis: keeps the start and the (more telling) end of a long path. */
export function middleEllipsis(p: string, max = PATH_SHOWN_MAX): string {
  if (p.length <= max) return p;
  const tail = Math.ceil((max - 1) * 0.6);
  return `${p.slice(0, max - 1 - tail)}…${p.slice(p.length - tail)}`;
}

function CheckoutRow({ repo, alt, last, suggestions }: { repo: CheckoutRepo; alt: boolean; last: boolean; suggestions: string[] }) {
  const save = useSetCheckoutPath();
  const [path, setPath] = useState(repo.checkoutPath ?? "");
  const [editing, setEditing] = useState(false);
  const [browsing, setBrowsing] = useState(false);
  useEffect(() => setPath(repo.checkoutPath ?? ""), [repo.checkoutPath]);
  const full = `${repo.owner}/${repo.repo}`;
  const store = (next: string | null) => save.mutate({ repoId: repo.repoId, path: next });
  const commit = () => {
    const p = path.trim();
    if (p === (repo.checkoutPath ?? "")) {
      setPath(repo.checkoutPath ?? "");
      return;
    }
    store(p === "" ? null : p);
  };
  const isCheckout = repo.mode === "checkout";
  const forge = repo.forge as Forge;
  return (
    <div
      data-forge={forge === "github" ? "gh" : "bb"}
      style={last ? undefined : { borderBottom: "1px solid var(--border-strong, var(--border))" }}
      data-prr={`${P}.list.item`}
    >
      <div className="ph" data-alt={alt ? "" : undefined} style={{ flexWrap: "wrap", borderBottom: 0, padding: "16px 10px" }} data-prr={`${P}.list.item.row`}>
        <ForgeLogo forge={forge} prr={`${P}.list.item.forge`} />
        <span className="mono" style={{ whiteSpace: "nowrap" }} data-prr={`${P}.list.item.name`}>{full}</span>
        <span className="spacer" style={{ flex: 1 }} data-prr={`${P}.list.item.spacer`} />
        {repo.detectedPath && !repo.checkoutPath && (
          <button
            type="button"
            className="btn sm"
            data-ui="button"
            data-size="sm"
            disabled={save.isPending}
            onClick={() => store(repo.detectedPath)}
            title={`Use ${repo.detectedPath}`}
            style={{ minWidth: 0, maxWidth: "100%", whiteSpace: "nowrap" }}
            data-prr={`${P}.list.item.detected`}
          >
            Use {middleEllipsis(repo.detectedPath, 32)}
          </button>
        )}
        {!repo.checkoutPath &&
          suggestions
            .filter((s) => s !== repo.detectedPath)
            .map((s) => (
              <button
                key={s}
                type="button"
                className="btn sm"
                data-ui="button"
                data-size="sm"
                disabled={save.isPending}
                onClick={() => store(s)}
                title={`Found a clone at ${s}`}
                style={{ minWidth: 0, maxWidth: "100%", whiteSpace: "nowrap" }}
                data-prr={`${P}.list.item.suggestion`}
              >
                Use {middleEllipsis(s, 32)}
              </button>
            ))}
        {repo.sparse && (
          <span data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.list.item.sparse`}>(sparse)</span>
        )}
        <span
          className={`chip${isCheckout ? " low" : ""}`}
          data-ui="chip"
          data-tone={isCheckout ? "low" : undefined}
          title={isCheckout ? "Checkout: AI reads code around the change in a worktree" : `API only: ${repo.reason ?? "no local checkout"}`}
          data-prr={`${P}.list.item.mode`}
        >
          {isCheckout ? "Checkout" : "API only"}
        </span>
        {/* The path gets its own line so a long clone path keeps its room; it ends in an ellipsis and the full path is the tooltip. */}
        <div style={{ display: "flex", gap: 6, flex: "1 1 100%", minWidth: 0 }} data-prr={`${P}.list.item.pathrow`}>
        <input
          className="inp mono"
          data-ui="input"
          aria-label={`Local clone path for ${full}`}
          placeholder="no path set"
          title={path || undefined}
          value={editing ? path : middleEllipsis(path)}
          disabled={save.isPending}
          onFocus={() => setEditing(true)}
          onChange={(e) => setPath(e.target.value)}
          onBlur={() => {
            setEditing(false);
            commit();
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              commit();
            }
          }}
          style={{
            flex: "1 1 0",
            minWidth: 0,
            textOverflow: "ellipsis",
            border: "1px solid var(--border)",
            borderRadius: "var(--r)",
            padding: "4px 8px",
            fontSize: 12.5,
          }}
          data-prr={`${P}.list.item.path`}
        />
        <button
          type="button"
          className="btn sm"
          data-ui="button"
          data-size="sm"
          disabled={save.isPending}
          aria-label={`Browse for the clone of ${full}`}
          onClick={() => setBrowsing(true)}
          data-prr={`${P}.list.item.browse`}
        >
          Browse…
        </button>
        </div>
        {browsing && (
          <FolderPicker
            title={`Local clone of ${full}`}
            initialPath={repo.checkoutPath}
            onClose={() => setBrowsing(false)}
            onChoose={(p) => {
              setBrowsing(false);
              store(p);
            }}
            prr={`${P}.list.item.picker`}
          />
        )}
      </div>
      {save.isError && (
        <div role="alert" style={{ fontSize: 12, padding: "6px 10px", margin: "0 10px 8px" }} data-ui="notice" data-tone="bad" data-prr={`${P}.list.item.error`}>
          {save.error instanceof Error ? save.error.message : "Could not save the path."}
        </div>
      )}
    </div>
  );
}

/** Folders worth offering as scan roots when they exist. */
export const SUGGESTED_ROOTS = ["~/code", "~/src", "~/projects", "~/dev"] as const;

/** Per repo, the clone paths found by a scan that differ from the saved path. Pure. */
export function suggestionsByRepo(found: DiscoverResult | undefined): Map<number, string[]> {
  const m = new Map<number, string[]>();
  for (const s of found?.suggestions ?? []) m.set(s.watchedRepoId, [...(m.get(s.watchedRepoId) ?? []), s.path]);
  return m;
}

/** "Find local clones": scan roots (add, remove, browse) and the scan button with its result line. */
function FindClones({
  roots,
  setRoots,
  repos,
  found,
  onFound,
}: {
  roots: string[];
  setRoots: (next: string[]) => void;
  repos: CheckoutRepo[];
  found: DiscoverResult | undefined;
  onFound: (r: DiscoverResult) => void;
}) {
  const F = `${P}.find`;
  const scan = useDiscoverClones();
  const save = useSetCheckoutPath();
  const [draft, setDraft] = useState("");
  const [browsing, setBrowsing] = useState(false);
  const [failed, setFailed] = useState(0);
  // One look at the home folder (always there); a missing folder would log a 400 per probe.
  const home = useQuery({ queryKey: ["fs", "home"], queryFn: () => fsApi.dirs("~", false), retry: false, staleTime: 60_000 });
  const homeDirs = new Set((home.data?.dirs ?? []).map((d) => d.name));
  const offered = SUGGESTED_ROOTS.filter((p) => homeDirs.has(p.slice(2)) && !roots.includes(p));
  const add = (p: string) => {
    const v = p.trim();
    if (v && !roots.includes(v)) setRoots([...roots, v]);
    setDraft("");
  };
  const byRepo = suggestionsByRepo(found);
  const open = repos.filter((r) => !r.checkoutPath && byRepo.has(r.repoId));
  const useAll = async () => {
    let bad = 0;
    for (const r of open) {
      try {
        await save.mutateAsync({ repoId: r.repoId, path: byRepo.get(r.repoId)![0]! });
      } catch {
        bad += 1;
      }
    }
    setFailed(bad);
  };
  return (
    <div style={{ border: "1px solid var(--border)", borderRadius: "var(--r)", padding: 10, display: "grid", gap: 8 }} data-ui="list" data-prr={F}>
      <div style={{ fontWeight: 600 }} data-prr={`${F}.title`}>Find local clones</div>
      <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr={`${F}.help`}>
        prr looks in these folders (4 levels deep, hidden folders skipped) for clones of your watched repos. Nothing is saved until you click Use.
      </div>
      <ul style={{ display: "grid", gap: 4, margin: 0, padding: 0, listStyle: "none" }} data-prr={`${F}.roots`}>
        {roots.map((r) => (
          <li key={r} style={{ display: "flex", gap: 6, alignItems: "center" }} data-prr={`${F}.root`}>
            <span className="mono" style={{ fontSize: 12.5, flex: 1, minWidth: 0, overflow: "hidden", textOverflow: "ellipsis" }} data-prr={`${F}.root.path`}>{r}</span>
            <button type="button" className="btn sm" data-ui="button" data-size="sm" aria-label={`Remove ${r}`} onClick={() => setRoots(roots.filter((x) => x !== r))} data-prr={`${F}.root.remove`}>Remove</button>
          </li>
        ))}
        {roots.length === 0 && <li data-text="secondary" style={{ fontSize: 12.5 }} data-prr={`${F}.roots.empty`}>No folders yet. Add one below.</li>}
      </ul>
      <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }} data-prr={`${F}.add`}>
        <input
          className="inp mono"
          data-ui="input"
          aria-label="Folder to scan"
          placeholder="/home/you/code"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              add(draft);
            }
          }}
          style={{ flex: "1 1 200px", minWidth: 0, border: "1px solid var(--border)", borderRadius: "var(--r)", padding: "4px 8px", fontSize: 12.5 }}
          data-prr={`${F}.add.input`}
        />
        <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled={!draft.trim()} onClick={() => add(draft)} data-prr={`${F}.add.button`}>Add</button>
        <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => setBrowsing(true)} data-prr={`${F}.add.browse`}>Browse…</button>
      </div>
      {offered.length > 0 && (
        <div style={{ display: "flex", gap: 6, flexWrap: "wrap", alignItems: "center", fontSize: 12.5 }} data-prr={`${F}.suggested`}>
          <span data-text="secondary" data-prr={`${F}.suggested.label`}>Found on this computer:</span>
          {offered.map((p) => (
            <button key={p} type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => add(p)} data-prr={`${F}.suggested.item`}>+ {p}</button>
          ))}
        </div>
      )}
      <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }} data-prr={`${F}.actions`}>
        <button
          type="button"
          className="btn sm primary"
          data-ui="button"
          data-variant="primary"
          data-size="sm"
          disabled={roots.length === 0 || scan.isPending}
          aria-busy={scan.isPending}
          onClick={() => {
            setFailed(0);
            scan.mutate(roots, { onSuccess: onFound });
          }}
          data-prr={`${F}.scan`}
        >
          {scan.isPending ? "Scanning…" : "Scan for clones"}
        </button>
        {open.length > 1 && (
          <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled={save.isPending} onClick={() => void useAll()} data-prr={`${F}.use-all`}>
            Use all ({open.length})
          </button>
        )}
        <span role="status" data-text="secondary" style={{ fontSize: 12.5 }} data-prr={`${F}.result`}>
          {scan.isError
            ? scan.error instanceof Error
              ? scan.error.message
              : "The scan failed."
            : found
              ? `Found ${found.suggestions.length} ${found.suggestions.length === 1 ? "clone" : "clones"} of your watched repos in ${found.reposFound} git ${found.reposFound === 1 ? "folder" : "folders"}${found.truncated ? " (stopped early: the folders are large)" : ""}.${failed ? ` ${failed} could not be saved.` : ""}`
              : ""}
        </span>
      </div>
      {browsing && (
        <FolderPicker
          title="Folder to scan"
          onClose={() => setBrowsing(false)}
          onChoose={(p) => {
            setBrowsing(false);
            add(p);
          }}
          prr={`${F}.picker`}
        />
      )}
    </div>
  );
}

/** Settings > Repos: the checkout switch, a local clone path per watched repo, and the cleanup age (settings-repos.html L39-51). */
export function CheckoutCard() {
  const { checkout, update } = useCheckoutSettings();
  const repos = useCheckoutRepos();
  const rows = [...(repos.data ?? [])].sort((a, b) => `${a.owner}/${a.repo}`.localeCompare(`${b.owner}/${b.repo}`));
  const [found, setFound] = useState<DiscoverResult | undefined>();
  const byRepo = suggestionsByRepo(found);
  if (!checkout) return null;
  return (
    <div className="card" data-ui="card" data-prr={P}>
      <div className="ch" data-ui="card-header" data-prr={`${P}.header`}>
        <h2 data-prr={`${P}.header.title`}>Checkout mode</h2>
        <span className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${P}.header.badge`}>optional</span>
        <span className="spacer" data-prr={`${P}.header.spacer`} />
        <span data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.header.off`}>Off</span>
        <Switch on={checkout.enabled} onChange={(v) => update((c) => ({ ...c, enabled: v }))} label="Checkout mode" prr={`${P}.header.toggle`} />
        <span style={{ fontSize: 12, fontWeight: 600 }} data-prr={`${P}.header.on`}>On</span>
      </div>
      <div className="cb" data-prr={`${P}.body`}>
        <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr={`${P}.help`}>
          When on, the AI can read code around a change in a separate worktree. Your working tree is never touched. Off, or any failure, falls back to API only. prr works fully without it.
        </div>
        <div style={{ border: "1px solid var(--border)", borderRadius: "var(--r)" }} data-ui="list" data-prr={`${P}.list`}>
          {rows.map((r, i) => (
            <CheckoutRow key={r.repoId} repo={r} alt={i % 2 === 1} last={i === rows.length - 1} suggestions={byRepo.get(r.repoId) ?? []} />
          ))}
          {rows.length === 0 && (
            <div className="ph" data-text="secondary" data-prr={`${P}.list.empty`}>No repos watched yet.</div>
          )}
        </div>
        <FindClones
          roots={checkout.scanRoots ?? []}
          setRoots={(next) => update((c) => ({ ...c, scanRoots: next }))}
          repos={rows}
          found={found}
          onFound={setFound}
        />
        <div className="opt" data-prr={`${P}.option`}>
          <div className="d" data-prr={`${P}.option.text`}>
            Clean up worktrees
            <small
              data-text="secondary"
              style={{ display: "flex", alignItems: "center", gap: 6, marginTop: 3 }}
              data-prr={`${P}.option.hint`}
            >
              <span data-prr={`${P}.option.hint.text`}>After the PR closes or after</span>
          <select
            aria-label="Clean up worktrees after"
            className="chip filter"
            style={{ fieldSizing: "content" } as CSSProperties}
            data-ui="select"
            value={checkout.cleanupDays}
            onChange={(e) => update((c) => ({ ...c, cleanupDays: Number(e.target.value) }))}
            data-prr={`${P}.option.value`}
          >
            {CLEANUP_DAYS.map((n) => (
              <option key={n} value={n} data-prr={`${P}.option.value.option`}>{n} {n === 1 ? "day" : "days"}</option>
            ))}
          </select>
            </small>
          </div>
        </div>
      </div>
    </div>
  );
}
