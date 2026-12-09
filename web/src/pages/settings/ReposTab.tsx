import { useMemo, useState } from "react";
import type { WatchedReposBody } from "../../api/client";
import { useAppState, useInbox, useSetWatchedRepos, useWatchedRepos } from "../../api/hooks";
import type { Forge } from "../../generated/Forge";
import { ForgeLogo, forgeName } from "../inbox/ForgeLogo";
import { LaterTab } from "./LaterTab";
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
        <LaterTab slug="repos.rules" title="Path rules" />
      </div>
    </>
  );
}
