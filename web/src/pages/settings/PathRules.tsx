import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { queryKeys, useSaveSettings, useSettings } from "../../api/hooks";
import type { Forge } from "../../generated/Forge";
import type { RepoRiskRules } from "../../generated/RepoRiskRules";
import type { Settings } from "../../generated/Settings";

const rulesKey = (r: { forge: Forge; owner: string; name: string }) => `${r.forge}:${r.owner}/${r.name}`;

/** Mirror of `DEFAULT_SENSITIVE` in `crates/core/src/risk.rs`; the server stores only the edits (decision 142). */
export const DEFAULT_SENSITIVE: ReadonlyArray<string> = [
  "word:auth",
  "word:permission",
  ".github/workflows/**",
  ".gitlab-ci.yml",
  "bitbucket-pipelines.yml",
  "**/Dockerfile",
  "deploy/**",
  "infra/**",
  "**/migrations/**",
  "**/.env*",
  "**/*secret*",
  "**/*.pem",
  "**/*.key",
  "**/package-lock.json",
  "**/pnpm-lock.yaml",
  "**/yarn.lock",
  "**/Cargo.lock",
  "**/poetry.lock",
  "**/Gemfile.lock",
  "**/composer.lock",
  "**/go.sum",
];

/** `word:auth` shows as "auth (word)"; other globs as they are. */
export const globLabel = (g: string) => (g.startsWith("word:") ? `${g.slice(5)} (word)` : g);

/** Effective list: defaults minus `remove`, plus `add` (as `RiskSettings::sensitive_for`). */
export function effectiveGlobs(rules: RepoRiskRules | undefined): string[] {
  const list = DEFAULT_SENSITIVE.filter((g) => !rules?.remove.includes(g));
  for (const g of rules?.add ?? []) if (!list.includes(g)) list.push(g);
  return list;
}

export function removeGlob(rules: RepoRiskRules | undefined, glob: string): RepoRiskRules {
  const cur = rules ?? { add: [], remove: [] };
  if (DEFAULT_SENSITIVE.includes(glob)) {
    return { add: cur.add.filter((g) => g !== glob), remove: cur.remove.includes(glob) ? cur.remove : [...cur.remove, glob] };
  }
  return { ...cur, add: cur.add.filter((g) => g !== glob) };
}

export function addGlob(rules: RepoRiskRules | undefined, glob: string): RepoRiskRules {
  const cur = rules ?? { add: [], remove: [] };
  if (DEFAULT_SENSITIVE.includes(glob)) return { ...cur, remove: cur.remove.filter((g) => g !== glob) };
  return cur.add.includes(glob) ? cur : { ...cur, add: [...cur.add, glob] };
}

/** Edit one repo's rules; an empty edit removes the repo entry. The rest of the settings stay as loaded. */
function useRiskEdit() {
  const qc = useQueryClient();
  const { mutate } = useSaveSettings();
  return (key: string, next: RepoRiskRules | null) => {
    const cur = qc.getQueryData<Settings>(queryKeys.settings);
    if (!cur) return;
    const repos = { ...cur.risk.repos };
    if (next && (next.add.length > 0 || next.remove.length > 0)) repos[key] = next;
    else delete repos[key];
    const merged: Settings = { ...cur, risk: { repos } };
    qc.setQueryData(queryKeys.settings, merged);
    mutate(merged, { onError: () => void qc.invalidateQueries({ queryKey: queryKeys.settings }) });
  };
}

/** "Path rules for <repo>": sensitive paths as chips with remove, + add, Reset to defaults (decision 142). */
export function PathRulesCard({ repo }: { repo: { forge: Forge; owner: string; name: string } }) {
  const settings = useSettings();
  const edit = useRiskEdit();
  const [text, setText] = useState("");
  const [adding, setAdding] = useState(false);
  const key = rulesKey(repo);
  const full = `${repo.owner}/${repo.name}`;
  const rules = settings.data?.risk?.repos?.[key];
  const globs = effectiveGlobs(rules);
  const edited = rules != null;
  const commit = () => {
    const g = text.trim();
    if (g) edit(key, addGlob(rules, g));
    setText("");
    setAdding(false);
  };
  return (
    <div className="card" data-ui="card" data-forge={repo.forge === "github" ? "gh" : "bb"} data-prr="settings.repos.rules">
      <div className="ch" data-ui="card-header" data-prr="settings.repos.rules.header">
        <h2 data-prr="settings.repos.rules.header.title">Path rules for {full}</h2>
      </div>
      <div className="cb" data-prr="settings.repos.rules.body">
        <div className="field" data-prr="settings.repos.rules.sensitive">
          <label data-ui="field-label" data-prr="settings.repos.rules.sensitive.label">Sensitive paths (always held in bulk, raise risk)</label>
          <div className="glob" data-prr="settings.repos.rules.sensitive.globs">
            {globs.map((g) => (
              <span key={g} className="chip outline mono" data-ui="chip" data-tone="outline" title={g} data-prr="settings.repos.rules.sensitive.globs.item">
                {globLabel(g)}
                <button
                  type="button"
                  className="btn sm ghost"
                  data-ui="button"
                  data-variant="ghost"
                  data-size="sm"
                  aria-label={`Remove ${globLabel(g)}`}
                  onClick={() => edit(key, removeGlob(rules, g))}
                  data-prr="settings.repos.rules.sensitive.globs.item.remove"
                >
                  ×
                </button>
              </span>
            ))}
            {adding ? (
              <input
                className="inp"
                data-ui="input"
                autoFocus
                aria-label={`Add a sensitive path for ${full}`}
                placeholder="glob, e.g. src/billing/**"
                value={text}
                onChange={(e) => setText(e.target.value)}
                onBlur={commit}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    commit();
                  } else if (e.key === "Escape") {
                    setText("");
                    setAdding(false);
                  }
                }}
                data-prr="settings.repos.rules.sensitive.globs.input"
              />
            ) : (
              <button type="button" className="chip filter" data-ui="chip" data-tone="filter" onClick={() => setAdding(true)} data-prr="settings.repos.rules.sensitive.globs.add">
                + add
              </button>
            )}
          </div>
          <button
            type="button"
            className="btn sm ghost"
            data-ui="button"
            data-variant="ghost"
            data-size="sm"
            disabled={!edited}
            onClick={() => edit(key, null)}
            data-prr="settings.repos.rules.sensitive.reset"
          >
            Reset to defaults
          </button>
        </div>
      </div>
    </div>
  );
}
