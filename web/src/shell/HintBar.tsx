import { useQuery } from "@tanstack/react-query";
import { useRouterState } from "@tanstack/react-router";
import { queryKeys } from "../api/hooks";
import type { PrDetail } from "../generated/PrDetail";
import { reviewPrKey } from "../keys/reviewKey";
import { displayKeys, shortcutById } from "../keys/registry";
import { useChatOpen } from "../pages/review/chatContext";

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
  const jobs = useRouterState({ select: (s) => s.location.pathname.startsWith("/jobs") });
  const audit =useRouterState({ select: (s) => s.location.pathname.startsWith("/audit") });
  const metrics = useRouterState({ select: (s) => s.location.pathname.startsWith("/metrics") });
  const bulk = useRouterState({ select: (s) => s.location.pathname.startsWith("/bulk") });
  const tabIsTasks = useRouterState({ select: (s) => (s.location.search as { tab?: unknown }).tab === "tasks" });
  const prKey = useRouterState({ select: (s) => reviewPrKey(s.location.pathname) });
  // Read the cached PR (the review screen loads it); Tasks hints only where the forge has tasks.
  const pr = useQuery<PrDetail>({ queryKey: queryKeys.pr(prKey ?? ""), enabled: false });
  const tasks = tabIsTasks && pr.data?.caps.tasks === true;
  const chatOpen = useChatOpen();
  return (
    <footer className="hintbar" data-prr="app.hintbar">
      {jobs ? (
        <>
          <Item keys={`${hint("jobs.next")} ${hint("jobs.prev")}`} label="move" />
          <Item keys={hint("jobs.open")} label="details" />
          <Item keys={hint("jobs.cancel")} label="cancel job" />
          <Item keys={hint("jobs.pause")} label="pause / resume queue" />
        </>
      ) : bulk ? (
        <>
          <Item keys="j k" label="move" />
          <Item keys="o" label="open representative" />
          <Item keys="⏎" label="open member" />
          <Item keys="x" label="select" />
          <Item keys="[ ]" label="sample size" />
          <Item keys="⇧A" label="approve eligible…" />
          <Item keys="Del" label="remove from cluster" />
        </>
      ) : audit ? (
        <>
          <Item keys={`${hint("audit.next")} ${hint("audit.prev")}`} label="move" />
          <Item keys="⏎" label="open PR" />
          <Item keys="/" label="filter" />
        </>
      ) : metrics ? (
        <>
          <Item keys={`${hint("metrics.prev")} ${hint("metrics.next")}`} label="change period" />
          <Item keys={hint("nav.inbox")} label="inbox" />
        </>
      ) : review && chatOpen ? (
        <>
          <Item keys={hint("review.chat")} label="open / focus chat" />
          <Item keys={hint("review.ask")} label="ask about selection" />
          <Item keys={displayKeys("Alt+E").replace("Alt+", "⌥")} label="switch engine" />
          <Item keys={displayKeys("$mod+Enter")} label="send" />
          <Item keys={displayKeys("$mod+.")} label="stop" />
          <Item keys="Esc" label="close" />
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
