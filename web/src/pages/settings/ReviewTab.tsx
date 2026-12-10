import { useAppState, useSaveSettings, useSettings } from "../../api/hooks";
import type { FileOrder } from "../../generated/FileOrder";
import type { Settings } from "../../generated/Settings";

const ORDERS: ReadonlyArray<{ order: FileOrder; label: string }> = [
  { order: "concern", label: "By concern" },
  { order: "folder", label: "By folder" },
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
  const p = "settings.review.diff";
  return (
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
  );
}
