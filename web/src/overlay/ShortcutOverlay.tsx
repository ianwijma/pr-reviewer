import * as Dialog from "@radix-ui/react-dialog";
import { useMemo, useState } from "react";
import { displayKeys, shortcuts, shortcutsByGroup } from "../keys/registry";
import { useUi, useUiStore } from "../keys/ui";
import "../palette/palette.css";
import { Keycaps } from "./Keycaps";

function Body() {
  const [query, setQuery] = useState("");
  const q = query.trim().toLowerCase();
  const groups = useMemo(
    () =>
      shortcutsByGroup(
        shortcuts.filter((s) => !q || s.label.toLowerCase().includes(q) || displayKeys(s.keys).toLowerCase().includes(q) || s.keys.toLowerCase().includes(q)),
      ),
    [q],
  );
  return (
    <>
      <div className="sch" data-ui="dialog-header" data-prr="shortcuts.header">
        <b style={{ fontSize: 15 }} data-prr="shortcuts.header.title">Keyboard shortcuts</b>
        <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="shortcuts.header.scope">Global</span>
        <span className="chip acc" data-ui="chip" data-tone="accent" data-prr="shortcuts.header.context">Inbox</span>
        <span className="spacer" data-prr="shortcuts.header.spacer" />
        <label className="search" data-ui="search" data-surface="well" data-prr="shortcuts.header.search">
          <input
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search keys…"
            aria-label="Search keys"
            data-prr="shortcuts.header.search.label"
          />
          <span className="kbd" data-ui="keycap" data-prr="shortcuts.header.search.key">/</span>
        </label>
        <span className="kbd" data-ui="keycap" data-prr="shortcuts.header.close-key">?</span>
      </div>
      <div className="sgrid" data-prr="shortcuts.groups">
        {groups.map((g) => (
          <div key={g.group} className={`grp-${g.group.toLowerCase().replace(/\s+/g, "-")}`} data-prr="shortcuts.group">
            <h4 data-prr="shortcuts.group.title">{g.group}</h4>
            <div className="rows" data-prr="shortcuts.group.rows">
              {g.items.map((s) => (
                <div key={s.id} className="sr" data-later={s.later ? "" : undefined} data-prr="shortcuts.group.row">
                  <span data-prr="shortcuts.group.row.label">{s.label}</span>
                  <span className="keys" data-prr="shortcuts.group.row.keys">
                    {s.later && <span className="chip" data-ui="chip" data-prr="shortcuts.group.row.later">later</span>}
                    <Keycaps keys={s.keys} prefix="shortcuts.group.row" />
                  </span>
                </div>
              ))}
            </div>
          </div>
        ))}
        {groups.length === 0 && <span data-text="secondary" data-prr="shortcuts.empty">No shortcut matches</span>}
      </div>
      <div className="sfoot" data-ui="dialog-footer" data-prr="shortcuts.footer">
        <span data-prr="shortcuts.footer.search">
          <span className="kbd" data-ui="keycap" data-prr="shortcuts.footer.search.key">/</span>
          <span data-prr="shortcuts.footer.search.label"> search</span>
        </span>
        <span style={{ marginLeft: "auto" }} data-prr="shortcuts.footer.close">
          <span className="kbd" data-ui="keycap" data-prr="shortcuts.footer.close.key">?</span>
          <span data-prr="shortcuts.footer.close.label"> or </span>
          <span className="kbd" data-ui="keycap" data-prr="shortcuts.footer.close.key">Esc</span>
          <span data-prr="shortcuts.footer.close.label"> close · ⌘ is Ctrl on Linux and Windows</span>
        </span>
      </div>
    </>
  );
}

/** Shortcut overview (decision 26: its own overlay, not the palette). Opens with `?`. */
export function ShortcutOverlay() {
  const ui = useUiStore();
  const { shortcutsOpen } = useUi();
  return (
    <Dialog.Root open={shortcutsOpen} onOpenChange={(o) => (o ? ui.openShortcuts() : ui.closeShortcuts())}>
      <Dialog.Portal>
        <Dialog.Overlay className="scrim" data-ui="scrim" data-prr="shortcuts.scrim" />
        <div className="stage" data-prr="shortcuts.stage">
          <Dialog.Content
            className="modal sc"
            data-ui="dialog"
            aria-describedby={undefined}
            data-prr="shortcuts.dialog"
            onKeyDown={(e) => {
              const typing = e.target instanceof HTMLInputElement;
              if (e.key === "?" && !typing) {
                e.preventDefault();
                ui.closeShortcuts();
              } else if (e.key === "/" && !typing) {
                e.preventDefault();
                e.currentTarget.querySelector("input")?.focus();
              }
            }}
          >
            <Dialog.Title className="sr-only" data-prr="shortcuts.title">Keyboard shortcuts</Dialog.Title>
            <Body />
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
