import { useQuery } from "@tanstack/react-query";
import { useRouterState } from "@tanstack/react-router";
import { queryKeys } from "../api/hooks";
import type { PrDetail } from "../generated/PrDetail";
import { reviewPrKey } from "../keys/reviewKey";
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
  const tabIsTasks = useRouterState({ select: (s) => (s.location.search as { tab?: unknown }).tab === "tasks" });
  const prKey = useRouterState({ select: (s) => reviewPrKey(s.location.pathname) });
  // Read the cached PR (the review screen loads it); Tasks hints only where the forge has tasks.
  const pr = useQuery<PrDetail>({ queryKey: queryKeys.pr(prKey ?? ""), enabled: false });
  const tasks = tabIsTasks && pr.data?.caps.tasks === true;
  return (
    <footer className="hintbar" data-prr="app.hintbar">
      {audit ? (
        <>
          <Item keys={`${hint("audit.next")} ${hint("audit.prev")}`} label="move" />
          <Item keys="⏎" label="open PR" />
          <Item keys="/" label="filter" />
        </>
      ) : review && tasks ? (
        <>
          <Item keys={`${hint("review.hunk-next")} ${hint("review.hunk-prev")}`} label="move" />
          <Item keys={hint("review.resolve")} label="resolve or reopen" />
          <Item keys={hint("review.edit")} label="edit" />
          <Item keys={hint("review.task-new")} label="new task" />
        </>
      ) : review ? (
        <>
          <Item keys={`${hint("review.hunk-next")} ${hint("review.hunk-prev")}`} label="hunk" />
          <Item keys={`${hint("review.file-next")} ${hint("review.file-prev")}`} label="file" />
          <Item keys="1-4" label="tabs" />
          <Item keys={hint("review.tag")} label="tag" />
          <Item keys={hint("review.viewed")} label="viewed" />
          <Item keys={hint("review.interdiff")} label="since my review" />
          <Item keys={hint("review.back")} label="inbox" />
        </>
      ) : (
        <>
          <Item keys={hint("inbox.tag")} label="tag" />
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
