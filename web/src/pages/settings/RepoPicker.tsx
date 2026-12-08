import { useState } from "react";
import { useGithubRepos } from "../../api/hooks";

/** Small repo picker over GET /api/github/repos. Saving replaces the whole watched set. */
export function RepoPicker({
  initial,
  saving,
  onSave,
  onCancel,
}: {
  /** `owner/name` of the repos watched now. */
  initial: ReadonlySet<string>;
  saving: boolean;
  onSave: (repos: Array<{ owner: string; name: string }>) => void;
  onCancel: () => void;
}) {
  const repos = useGithubRepos();
  const [picked, setPicked] = useState<Set<string>>(() => new Set(initial));
  const [filter, setFilter] = useState("");
  const q = filter.trim().toLowerCase();

  const toggle = (full: string) =>
    setPicked((prev) => {
      const next = new Set(prev);
      if (!next.delete(full)) next.add(full);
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
          {repos.isPending && <div className="ph" data-text="secondary" data-prr="settings.repos.picker.loading">Loading repos…</div>}
          {repos.isError && <div className="ph" data-text="secondary" data-tone="bad" data-prr="settings.repos.picker.error">Could not load repos.</div>}
          {(repos.data ?? []).map((g) => {
            const rows = g.repos.filter((r) => !q || `${g.owner}/${r.name}`.toLowerCase().includes(q));
            if (rows.length === 0) return null;
            return (
              <div key={g.owner} data-prr="settings.repos.picker.group">
                <div className="picker-owner" data-text="secondary" data-prr="settings.repos.picker.group.title">{g.owner}</div>
                {rows.map((r) => {
                  const full = `${g.owner}/${r.name}`;
                  return (
                    <div key={full} className="ph" data-prr="settings.repos.picker.item">
                      <label data-prr="settings.repos.picker.item.label">
                        <input type="checkbox" checked={picked.has(full)} onChange={() => toggle(full)} data-prr="settings.repos.picker.item.check" />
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
        <div style={{ display: "flex", gap: 6, justifyContent: "flex-end" }} data-prr="settings.repos.picker.actions">
          <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onCancel} data-prr="settings.repos.picker.actions.cancel">Cancel</button>
          <button
            type="button"
            className="btn sm primary"
            data-ui="button"
            data-variant="primary"
            data-size="sm"
            disabled={saving}
            onClick={() => onSave([...picked].sort().map((f) => ({ owner: f.slice(0, f.indexOf("/")), name: f.slice(f.indexOf("/") + 1) })))}
            data-prr="settings.repos.picker.actions.save"
          >
            Save
          </button>
        </div>
      </div>
    </div>
  );
}
