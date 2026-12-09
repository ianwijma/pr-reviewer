import { useMemo, useState } from "react";
import { useForgeRepos } from "../../api/hooks";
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
  const gh = useForgeRepos("github", forges.includes("github"));
  const bb = useForgeRepos("bitbucket", forges.includes("bitbucket"));
  const queries = { github: gh, bitbucket: bb } as const;
  const [picked, setPicked] = useState<Set<string>>(() => new Set(initial));
  const [filter, setFilter] = useState("");
  const q = filter.trim().toLowerCase();
  const shown = useMemo(() => (["github", "bitbucket"] as const).filter((f) => forges.includes(f)), [forges]);

  const toggle = (key: string) =>
    setPicked((prev) => {
      const next = new Set(prev);
      if (!next.delete(key)) next.add(key);
      return next;
    });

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
            onChange={(e) => setFilter(e.target.value)}
            placeholder="Filter repos…"
            aria-label="Filter repos"
            style={{ flex: 1, minWidth: 0, background: "transparent", border: 0, outline: 0, color: "inherit", font: "inherit" }}
            data-prr="settings.repos.picker.filter.input"
          />
        </div>
        <div className="picker-list" data-ui="list" data-prr="settings.repos.picker.list">
          {shown.map((forge) => {
            const repos = queries[forge];
            return (
              <div key={forge} data-forge={forge === "github" ? "gh" : "bb"} data-prr="settings.repos.picker.forge">
                <div className="picker-owner" data-text="secondary" data-prr="settings.repos.picker.forge.title">{forgeName(forge)}</div>
                {repos.isPending && <div className="ph" data-text="secondary" data-prr="settings.repos.picker.loading">Loading repos…</div>}
                {repos.isError && (
                  <div className="ph" data-text="secondary" data-tone="bad" data-prr="settings.repos.picker.error">
                    Could not load {forgeName(forge)} repos. {repos.error.message}
                  </div>
                )}
                {(repos.data ?? []).map((g) => {
                  const rows = g.repos.filter((r) => !q || `${g.owner}/${r.name}`.toLowerCase().includes(q));
                  if (rows.length === 0) return null;
                  return (
                    <div key={g.owner} data-prr="settings.repos.picker.group">
                      <div className="picker-owner" data-text="secondary" data-prr="settings.repos.picker.group.title">
                        {forge === "bitbucket" ? `${g.owner} · workspace` : g.owner}
                      </div>
                      {rows.map((r) => {
                        const full = `${g.owner}/${r.name}`;
                        const key = watchKey({ forge, owner: g.owner, name: r.name });
                        return (
                          <div key={key} className="ph" data-prr="settings.repos.picker.item">
                            <label data-prr="settings.repos.picker.item.label">
                              <input type="checkbox" checked={picked.has(key)} onChange={() => toggle(key)} data-prr="settings.repos.picker.item.check" />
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
        </div>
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
