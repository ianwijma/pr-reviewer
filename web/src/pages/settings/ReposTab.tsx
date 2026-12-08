import { useMemo, useState } from "react";
import { useInbox, useSetWatchedRepos } from "../../api/hooks";
import { LaterTab } from "./LaterTab";
import { RepoPicker } from "./RepoPicker";

/**
 * The watched list. The server has no GET for it yet, so it is read from the repos the inbox
 * counts (`repoCounts`, keyed `owner/name`).
 */
export function ReposTab() {
  const inbox = useInbox();
  const save = useSetWatchedRepos();
  const [picking, setPicking] = useState(false);
  const watched = useMemo(() => Object.keys(inbox.data?.repoCounts ?? {}).sort(), [inbox.data]);
  const counts = inbox.data?.repoCounts ?? {};
  const split = (full: string) => ({ owner: full.slice(0, full.indexOf("/")), name: full.slice(full.indexOf("/") + 1) });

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
            {watched.map((full, i) => (
              <div key={full} className="ph" data-alt={i % 2 === 1 ? "" : undefined} data-prr="settings.repos.watched.item">
                <span className="forge gh" data-ui="forge" data-forge="gh" data-prr="settings.repos.watched.item.forge">GH</span>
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
                  onClick={() => save.mutate({ repos: watched.filter((w) => w !== full).map(split) })}
                  data-prr="settings.repos.watched.item.remove"
                >
                  Remove
                </button>
              </div>
            ))}
            {watched.length === 0 && (
              <div className="ph" data-text="secondary" data-prr="settings.repos.watched.empty">No repos watched yet.</div>
            )}
          </div>
        </div>
        {picking && (
          <RepoPicker
            initial={new Set(watched)}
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
