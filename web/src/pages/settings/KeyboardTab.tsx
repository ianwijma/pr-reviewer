import { shortcutsByGroup } from "../../keys/registry";
import { Keycaps } from "../../overlay/Keycaps";

const TITLES: Record<string, string> = { Global: "Everywhere", Inbox: "Inbox and bulk" };

/** Read-only list rendered from the shortcut registry (the same list as the overlay). */
export function KeyboardTab() {
  const groups = shortcutsByGroup();
  return (
    <div className="col" data-prr="settings.keyboard.column">
      {groups.map((g, gi) => {
        const p = `settings.keyboard.${g.group.toLowerCase().replace(/\s+/g, "-")}`;
        return (
          <div key={g.group} className="card" data-ui="card" data-prr={p}>
            <div className="ch" data-ui="card-header" data-prr={`${p}.header`}>
              <h2 data-prr={`${p}.header.title`}>{TITLES[g.group] ?? g.group}</h2>
              {gi === 0 && <span className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${p}.header.note`}>Read-only in v1</span>}
            </div>
            <div className="cb sk" data-prr={`${p}.body`}>
              {g.items.map((s) => (
                <div key={s.id} className="sr" data-prr={`${p}.row`}>
                  <span data-prr={`${p}.row.label`}>{s.label}</span>
                  <span className="keys" data-prr={`${p}.row.keys`}>
                    {s.later && <span className="chip" data-ui="chip" data-prr={`${p}.row.later`}>later</span>}
                    <Keycaps keys={s.keys} prefix={`${p}.row`} />
                  </span>
                </div>
              ))}
            </div>
          </div>
        );
      })}
    </div>
  );
}
