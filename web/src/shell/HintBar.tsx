import { displayKeys, shortcutById } from "../keys/registry";

function Item({ keys, label }: { keys: string; label: string }) {
  return (
    <span data-prr="app.hintbar.item">
      <span className="kbd" data-ui="keycap" data-prr="app.hintbar.item.key">{keys}</span>{" "}
      <span data-prr="app.hintbar.item.label">{label}</span>
    </span>
  );
}

const hint = (id: string) => displayKeys(shortcutById(id)?.keys ?? "");

export function HintBar() {
  return (
    <footer className="hintbar" data-prr="app.hintbar">
      <Item keys={hint("sync.refresh")} label="refresh now" />
      <Item keys={hint("overlay.close")} label="back" />
      <span className="spacer" data-prr="app.hintbar.spacer" />
      <Item keys={hint("palette.open")} label="commands" />
      <Item keys={hint("help.open")} label="shortcuts" />
    </footer>
  );
}
