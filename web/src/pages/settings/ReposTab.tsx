import { useEffect, useMemo, useState } from "react";
import { useAiSettings } from "../../api/aiChoice";
import type { WatchedReposBody } from "../../api/client";
import { useAppState, useInbox, useSetWatchedRepos, useWatchedRepos } from "../../api/hooks";
import { Switch } from "../../components/AiEngineParts";
import type { Forge } from "../../generated/Forge";
import { ForgeLogo, forgeName } from "../inbox/ForgeLogo";
import { LaterTab } from "./LaterTab";
import { PathRulesCard } from "./PathRules";
import { RepoPicker, watchKey } from "./RepoPicker";

const FORGES: ReadonlyArray<Forge> = ["github", "bitbucket"];

/** The watched list (GET /api/watched-repos), one block per forge; open PR counts come from the inbox. */
export function ReposTab() {
  const inbox = useInbox();
  const list = useWatchedRepos();
  const appState = useAppState();
  const save = useSetWatchedRepos();
  const [picking, setPicking] = useState(false);
  const watched = useMemo(
    () => [...(list.data ?? [])].sort((a, b) => `${a.owner}/${a.name}`.localeCompare(`${b.owner}/${b.name}`)),
    [list.data],
  );
  const counts = inbox.data?.repoCounts ?? {};
  const caps = inbox.data?.repoCaps ?? [];
  const connected = (appState.data?.accounts ?? []).map((a) => a.forge);
  const forges = FORGES.filter((f) => connected.includes(f) || watched.some((w) => w.forge === f));
  const all: WatchedReposBody["repos"] = watched.map((w) => ({ forge: w.forge, owner: w.owner, name: w.name }));

  return (
    <>
      <LaterTab slug="repos.checkout" title="Checkout mode" />
      <div className="col" data-prr="settings.repos.column">
        <div className="card" data-ui="card" data-prr="settings.repos.watched">
          <div className="ch" data-ui="card-header" data-prr="settings.repos.watched.header">
            <h2 data-prr="settings.repos.watched.header.title">Watched repos</h2>
            <span className="chip" data-ui="chip" data-prr="settings.repos.watched.header.count">{watched.length}</span>
            <span className="spacer" data-prr="settings.repos.watched.header.spacer" />
            <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => setPicking(true)} data-prr="settings.repos.watched.header.add">+ Add repo</button>
          </div>
          <div className="cb" style={{ gap: 0, padding: 0 }} data-prr="settings.repos.watched.body">
            {forges.map((forge) => {
              const rows = watched.filter((w) => w.forge === forge);
              return (
                <div key={forge} data-forge={forge === "github" ? "gh" : "bb"} data-prr="settings.repos.watched.forge">
                  <div className="ph" data-text="secondary" data-prr="settings.repos.watched.forge.header">
                    <ForgeLogo forge={forge} prr="settings.repos.watched.forge.header.logo" />
                    <b data-prr="settings.repos.watched.forge.header.title">{forgeName(forge)}</b>
                    <span className="chip" data-ui="chip" data-prr="settings.repos.watched.forge.header.count">{rows.length}</span>
                    {caps.filter((cap) => cap.forge === forge).map((cap) => (
                      <span key={cap.forge} style={{ fontSize: 12 }} data-prr="settings.repos.watched.forge.header.cap">
                        {forgeName(forge)}: {cap.polled} of {cap.total} repos per cycle
                      </span>
                    ))}
                  </div>
                  {rows.map((w, i) => {
                    const full = `${w.owner}/${w.name}`;
                    return (
                      <div key={watchKey(w)} className="ph" data-alt={i % 2 === 1 ? "" : undefined} data-prr="settings.repos.watched.item">
                        <ForgeLogo forge={forge} prr="settings.repos.watched.item.forge" />
                        <span className="mono" data-prr="settings.repos.watched.item.name">{full}</span>
                        <span className="spacer" style={{ flex: 1 }} data-prr="settings.repos.watched.item.spacer" />
                        <span data-text="secondary" style={{ fontSize: 12 }} data-prr="settings.repos.watched.item.open">{counts[full] ?? 0} open</span>
                        <button
                          type="button"
                          className="btn sm"
                          data-ui="button"
                          data-size="sm"
                          aria-label={`Remove ${full}`}
                          disabled={save.isPending}
                          onClick={() => save.mutate({ repos: all.filter((r) => watchKey(r) !== watchKey(w)) })}
                          data-prr="settings.repos.watched.item.remove"
                        >
                          Remove
                        </button>
                      </div>
                    );
                  })}
                  {rows.length === 0 && (
                    <div className="ph" data-text="secondary" data-prr="settings.repos.watched.forge.empty">No {forgeName(forge)} repos watched yet.</div>
                  )}
                </div>
              );
            })}
            {forges.length === 0 && (
              <div className="ph" data-text="secondary" data-prr="settings.repos.watched.empty">No repos watched yet.</div>
            )}
          </div>
        </div>
        {picking && (
          <RepoPicker
            initial={new Set(watched.map(watchKey))}
            forges={forges}
            saving={save.isPending}
            onCancel={() => setPicking(false)}
            onSave={(repos) => save.mutate({ repos }, { onSuccess: () => setPicking(false) })}
          />
        )}
        <AiRulesCard repos={watched} />
        {watched.map((w) => (
          <PathRulesCard key={watchKey(w)} repo={w} />
        ))}
      </div>
    </>
  );
}

/** Key of a repo in `settings.ai.rules`: `<forge>:<owner>/<repo>`, as the server builds it. */
export const rulesKey = (r: { forge: Forge; owner: string; name: string }) => `${r.forge}:${r.owner}/${r.name}`;

function RulesRow({ repo, alt }: { repo: { forge: Forge; owner: string; name: string }; alt: boolean }) {
  const { ai, update } = useAiSettings();
  const key = rulesKey(repo);
  const rule = ai?.rules?.[key] ?? { enabled: false, path: "" };
  const [path, setPath] = useState(rule.path);
  useEffect(() => setPath(rule.path), [rule.path]);
  const set = (next: { enabled: boolean; path: string }) => update((a) => ({ ...a, rules: { ...a.rules, [key]: next } }));
  const commitPath = () => {
    const p = path.trim();
    if (p !== rule.path) set({ enabled: rule.enabled, path: p });
    else setPath(rule.path);
  };
  const full = `${repo.owner}/${repo.name}`;
  return (
    <div className="ph" data-alt={alt ? "" : undefined} data-forge={repo.forge === "github" ? "gh" : "bb"} data-prr="settings.repos.ai-rules.item">
      <ForgeLogo forge={repo.forge} prr="settings.repos.ai-rules.item.forge" />
      <span className="mono" data-prr="settings.repos.ai-rules.item.name">{full}</span>
      <span className="spacer" style={{ flex: 1 }} data-prr="settings.repos.ai-rules.item.spacer" />
      <input
        className="inp"
        data-ui="input"
        aria-label={`Rules file path for ${full}`}
        placeholder="path in the repo, e.g. .prr/rules.md"
        value={path}
        disabled={!rule.enabled}
        onChange={(e) => setPath(e.target.value)}
        onBlur={commitPath}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            commitPath();
          }
        }}
        style={{ width: 260 }}
        data-prr="settings.repos.ai-rules.item.path"
      />
      <Switch on={rule.enabled} onChange={(v) => set({ enabled: v, path: path.trim() })} label={`Send a rules file for ${full}`} prr="settings.repos.ai-rules.item.toggle" />
    </div>
  );
}

/** Per repo: send a rules file from the repo to the AI as `rules.md` (decision 126). Off by default. */
function AiRulesCard({ repos }: { repos: ReadonlyArray<{ forge: Forge; owner: string; name: string }> }) {
  return (
    <div className="card" data-ui="card" data-prr="settings.repos.ai-rules">
      <div className="ch" data-ui="card-header" data-prr="settings.repos.ai-rules.header">
        <h2 data-prr="settings.repos.ai-rules.header.title">AI rules file</h2>
        <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="settings.repos.ai-rules.header.badge">optional</span>
      </div>
      <div className="cb" style={{ gap: 0, padding: 0 }} data-prr="settings.repos.ai-rules.body">
        <div className="ph" data-text="secondary" style={{ fontSize: 12.5 }} data-prr="settings.repos.ai-rules.help">
          When on, a file from the repo (read at the PR base, so a PR cannot change its own rules) is sent to the AI as rules.md.
        </div>
        {repos.map((r, i) => (
          <RulesRow key={rulesKey(r)} repo={r} alt={i % 2 === 1} />
        ))}
        {repos.length === 0 && (
          <div className="ph" data-text="secondary" data-prr="settings.repos.ai-rules.empty">No repos watched yet.</div>
        )}
      </div>
    </div>
  );
}
