import { useRouterState } from "@tanstack/react-router";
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
  const review = useRouterState({ select: (s) => s.location.pathname.startsWith("/pr/") });
  const audit = useRouterState({ select: (s) => s.location.pathname.startsWith("/audit") });
  return (
    <footer className="hintbar" data-prr="app.hintbar">
      {audit ? (
        <>
          <Item keys={`${hint("audit.next")} ${hint("audit.prev")}`} label="move" />
          <Item keys="⏎" label="open PR" />
          <Item keys="/" label="filter" />
        </>
      ) : review ? (
        <>
          <Item keys={`${hint("review.hunk-next")} ${hint("review.hunk-prev")}`} label="hunk" />
          <Item keys={`${hint("review.file-next")} ${hint("review.file-prev")}`} label="file" />
          <Item keys="1-4" label="tabs" />
          <Item keys={hint("review.viewed")} label="viewed" />
          <Item keys={hint("review.interdiff")} label="since my review" />
          <Item keys={hint("review.back")} label="inbox" />
        </>
      ) : (
        <>
          <Item keys={hint("sync.refresh")} label="refresh now" />
          <Item keys={hint("overlay.close")} label="back" />
        </>
      )}
      <span className="spacer" data-prr="app.hintbar.spacer" />
      <Item keys={hint("palette.open")} label="commands" />
      <Item keys={hint("help.open")} label="shortcuts" />
    </footer>
  );
}
