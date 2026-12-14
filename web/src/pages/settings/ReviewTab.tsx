import { useAppState, useSaveSettings, useSettings } from "../../api/hooks";
import type { FileOrder } from "../../generated/FileOrder";
import type { NotifyMode } from "../../generated/NotifyMode";
import type { Settings } from "../../generated/Settings";

const ORDERS: ReadonlyArray<{ order: FileOrder; label: string }> = [
  { order: "concern", label: "By concern" },
  { order: "folder", label: "By folder" },
];

const NOTIFY_MODES: ReadonlyArray<{ mode: NotifyMode; label: string }> = [
  { mode: "reviewRequests", label: "Review requests" },
  { mode: "allNew", label: "All new PRs" },
  { mode: "off", label: "Off" },
];

/** Settings > Review (`settings-review.html`): so far the file order of the review tree (decision 144). */
export function ReviewTab() {
  const settings = useSettings();
  const appState = useAppState();
  const save = useSaveSettings();
  const base = settings.data ?? appState.data?.settings;
  const eff: Settings | undefined = save.isPending && save.variables ? save.variables : base;
  const order = eff?.fileOrder ?? "concern";
  const choose = (o: FileOrder) => {
    if (eff && o !== order) save.mutate({ ...eff, fileOrder: o });
  };
  const notify = eff?.notify ?? "reviewRequests";
  const chooseNotify = (m: NotifyMode) => {
    if (eff && m !== notify) save.mutate({ ...eff, notify: m });
  };
  const p = "settings.review.diff";
  const n = "settings.review.notify";
  return (
    <>
    <div className="card wide" data-ui="card" data-prr={p}>
      <div className="ch" data-ui="card-header" data-prr={`${p}.header`}>
        <h2 data-prr={`${p}.header.title`}>Diff</h2>
      </div>
      <div className="cb" data-prr={`${p}.body`}>
        <div className="field" data-prr={`${p}.order`}>
          <label data-ui="field-label" data-prr={`${p}.order.label`}>File order in the tree</label>
          <div className="seg" role="radiogroup" aria-label="File order" style={{ width: "max-content" }} data-ui="segmented" data-prr={`${p}.order.options`}>
            {ORDERS.map((o) => (
              <span
                key={o.order}
                role="radio"
                aria-checked={o.order === order}
                tabIndex={0}
                className={o.order === order ? "on" : undefined}
                data-selected={o.order === order ? "" : undefined}
                data-ui="segment"
                onClick={() => choose(o.order)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    choose(o.order);
                  }
                }}
                data-prr={`${p}.order.options.option`}
              >
                {o.label}
              </span>
            ))}
          </div>
        </div>
        <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr={`${p}.order.help`}>
          By concern groups files by what the AI says they are for. Without an AI run, files are listed by folder.
        </div>
      </div>
    </div>
    <div className="card wide" data-ui="card" data-prr={n}>
      <div className="ch" data-ui="card-header" data-prr={`${n}.header`}>
        <h2 data-prr={`${n}.header.title`}>Notifications</h2>
      </div>
      <div className="cb" data-prr={`${n}.body`}>
        <div className="field" data-prr={`${n}.mode`}>
          <label data-ui="field-label" data-prr={`${n}.mode.label`}>Desktop notifications</label>
          <div className="seg" role="radiogroup" aria-label="Desktop notifications" style={{ width: "max-content" }} data-ui="segmented" data-prr={`${n}.mode.options`}>
            {NOTIFY_MODES.map((o) => (
              <span
                key={o.mode}
                role="radio"
                aria-checked={o.mode === notify}
                tabIndex={0}
                className={o.mode === notify ? "on" : undefined}
                data-selected={o.mode === notify ? "" : undefined}
                data-ui="segment"
                onClick={() => chooseNotify(o.mode)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    chooseNotify(o.mode);
                  }
                }}
                data-prr={`${n}.mode.options.option`}
              >
                {o.label}
              </span>
            ))}
          </div>
        </div>
        <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr={`${n}.mode.help`}>
          Sent by the app on this computer, also with the tab closed.
        </div>
      </div>
    </div>
    </>
  );
}
