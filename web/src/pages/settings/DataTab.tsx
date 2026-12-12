import { formatBytes, useClearWorktrees, useWorktrees } from "../../api/checkout";
import { useUpdate, useUpdateSettings } from "../../api/update";
import { Switch } from "../../components/AiEngineParts";

const P = "settings.data";

/** The update check (decision 196): on by default, one switch. */
function UpdatesCard() {
  const { update, setCheck, error } = useUpdateSettings();
  const view = useUpdate(false);
  const on = update?.check ?? true;
  return (
    <div className="card" data-ui="card" data-prr={`${P}.updates`}>
      <div className="ch" data-ui="card-header" data-prr={`${P}.updates.header`}>
        <h2 data-prr={`${P}.updates.header.title`}>Updates</h2>
      </div>
      <div className="cb" data-prr={`${P}.updates.body`}>
        <div className="opt" data-prr={`${P}.updates.item`}>
          <div className="d" data-prr={`${P}.updates.item.text`}>
            Check for updates
            <small data-text="secondary" data-prr={`${P}.updates.item.hint`}>
              At start, prr asks GitHub for the latest release. No token and no data about you are sent. Off: prr makes no such request.
            </small>
          </div>
          <Switch on={on} onChange={setCheck} label="Check for updates" prr={`${P}.updates.item.toggle`} />
        </div>
        {view.data?.current && (
          <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr={`${P}.updates.version`}>
            You have prr <span className="mono" data-prr={`${P}.updates.version.number`}>{view.data.current}</span>. To update by hand, run <span className="mono" data-prr={`${P}.updates.version.command`}>prr update</span>.
          </div>
        )}
        {error && (
          <div role="alert" style={{ fontSize: 12, padding: "6px 10px" }} data-ui="notice" data-tone="bad" data-prr={`${P}.updates.error`}>
            {error instanceof Error ? error.message : "Could not save the setting."}
          </div>
        )}
      </div>
    </div>
  );
}

/** Settings > Data: only the worktree rows of settings-data.html (usage, path, clear). The other rows come later. */
export function DataTab() {
  const usage = useWorktrees();
  const clear = useClearWorktrees();
  const u = usage.data;
  const done = clear.data;
  const off = !u || u.count === 0 || clear.isPending;
  return (
    <div className="col" data-prr={`${P}.column`}>
      <UpdatesCard />
      <div className="card" data-ui="card" data-prr={`${P}.db`}>
        <div className="ch" data-ui="card-header" data-prr={`${P}.db.header`}>
          <h2 data-prr={`${P}.db.header.title`}>Storage</h2>
        </div>
        <div className="cb" data-prr={`${P}.db.body`}>
          <div className="opt" data-prr={`${P}.db.part`}>
            <span className="d" data-prr={`${P}.db.part.label`}>Checkouts (worktrees)</span>
            <span data-prr={`${P}.db.part.size`}>{u ? formatBytes(u.bytes) : "…"}</span>
          </div>
          <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr={`${P}.db.paths`}>
            Checkouts: <span className="mono" data-prr={`${P}.db.paths.worktrees`}>{u?.root ?? "…"}</span>
          </div>
        </div>
      </div>
      <div className="card" data-ui="card" data-prr={`${P}.actions`}>
        <div className="ch" data-ui="card-header" data-prr={`${P}.actions.header`}>
          <h2 data-prr={`${P}.actions.header.title`}>Clean up now</h2>
        </div>
        <div className="cb" data-prr={`${P}.actions.body`}>
          <div className="opt" data-prr={`${P}.actions.item`}>
            <div className="d" data-prr={`${P}.actions.item.text`}>
              Clear worktrees
              <small data-text="secondary" data-prr={`${P}.actions.item.hint`}>
                {u
                  ? `Deletes ${u.count} ${u.count === 1 ? "worktree" : "worktrees"} (${formatBytes(u.bytes)}). Your own clones are never touched.`
                  : "Your own clones are never touched."}
              </small>
            </div>
            <button
              type="button"
              className="btn sm"
              data-ui="button"
              data-size="sm"
              disabled={off}
              data-disabled={off ? "" : undefined}
              onClick={() => clear.mutate()}
              data-prr={`${P}.actions.item.button`}
            >
              Clear worktrees
            </button>
          </div>
          {done && (
            <div role="status" data-text="secondary" style={{ fontSize: 12.5 }} data-prr={`${P}.actions.result`}>
              Removed {done.removed} {done.removed === 1 ? "worktree" : "worktrees"} ({formatBytes(done.bytesFreed)} freed).
              {done.skippedInUse > 0 && ` ${done.skippedInUse} in use, kept.`}
            </div>
          )}
          {clear.isError && (
            <div role="alert" style={{ fontSize: 12, padding: "6px 10px" }} data-ui="notice" data-tone="bad" data-prr={`${P}.actions.error`}>
              {clear.error instanceof Error ? clear.error.message : "Could not clear the worktrees."}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
