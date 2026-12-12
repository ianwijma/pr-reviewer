import { useEffect, useState, type CSSProperties } from "react";
import { useCheckoutRepos, useCheckoutSettings, useSetCheckoutPath } from "../../api/checkout";
import { Switch } from "../../components/AiEngineParts";
import type { CheckoutRepo } from "../../generated/CheckoutRepo";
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

function CheckoutRow({ repo, alt, last }: { repo: CheckoutRepo; alt: boolean; last: boolean }) {
  const save = useSetCheckoutPath();
  const [path, setPath] = useState(repo.checkoutPath ?? "");
  const [editing, setEditing] = useState(false);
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
            flex: "1 1 100%",
            minWidth: 0,
            textOverflow: "ellipsis",
            border: "1px solid var(--border)",
            borderRadius: "var(--r)",
            padding: "4px 8px",
            fontSize: 12.5,
          }}
          data-prr={`${P}.list.item.path`}
        />
      </div>
      {save.isError && (
        <div role="alert" style={{ fontSize: 12, padding: "6px 10px", margin: "0 10px 8px" }} data-ui="notice" data-tone="bad" data-prr={`${P}.list.item.error`}>
          {save.error instanceof Error ? save.error.message : "Could not save the path."}
        </div>
      )}
    </div>
  );
}

/** Settings > Repos: the checkout switch, a local clone path per watched repo, and the cleanup age (settings-repos.html L39-51). */
export function CheckoutCard() {
  const { checkout, update } = useCheckoutSettings();
  const repos = useCheckoutRepos();
  const rows = [...(repos.data ?? [])].sort((a, b) => `${a.owner}/${a.repo}`.localeCompare(`${b.owner}/${b.repo}`));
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
            <CheckoutRow key={r.repoId} repo={r} alt={i % 2 === 1} last={i === rows.length - 1} />
          ))}
          {rows.length === 0 && (
            <div className="ph" data-text="secondary" data-prr={`${P}.list.empty`}>No repos watched yet.</div>
          )}
        </div>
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
