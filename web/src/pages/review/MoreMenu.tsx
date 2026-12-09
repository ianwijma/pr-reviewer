import * as Popover from "@radix-ui/react-popover";
import { useState } from "react";
import { useSetPrState } from "../../api/review";
import type { PrDetail } from "../../generated/PrDetail";
import type { PrStateAction } from "../../generated/PrStateAction";
import { useScope } from "../../keys/KeysProvider";
import "./write.css";

const TEXT: Record<PrStateAction, { menu: string; ask: string; yes: string; verb: string }> = {
  close: { menu: "Close pull request", ask: "Close this pull request? Nothing is deleted. You can reopen it.", yes: "Close pull request", verb: "close" },
  reopen: { menu: "Reopen pull request", ask: "Reopen this pull request?", yes: "Reopen pull request", verb: "reopen" },
};

function Inner({ detail, prKey, onDone }: { detail: PrDetail; prKey: string; onDone: () => void }) {
  useScope("overlay");
  const set = useSetPrState(prKey);
  const [asking, setAsking] = useState<PrStateAction | null>(null);
  const state = detail.summary.state;
  // A merged PR can be neither closed nor reopened.
  const action: PrStateAction | null = state === "open" ? "close" : state === "closed" ? "reopen" : null;
  const run = (a: PrStateAction) => set.mutate(a, { onSuccess: onDone });

  return (
    <div className="moremenu" data-prr="review.header.more.menu">
      {action && !asking && (
        <button type="button" role="menuitem" className="mi" onClick={() => setAsking(action)} data-prr="review.header.more.menu.state">
          {TEXT[action].menu}
        </button>
      )}
      {action && asking && (
        <div className="ask" role="alertdialog" aria-label={TEXT[asking].menu} data-prr="review.header.more.menu.confirm">
          <span data-prr="review.header.more.menu.confirm.text">{TEXT[asking].ask}</span>
          <div className="row" data-prr="review.header.more.menu.confirm.actions">
            <button
              type="button"
              className={`btn sm${asking === "close" ? " danger" : ""}`}
              data-ui="button"
              data-variant={asking === "close" ? "danger" : undefined}
              data-size="sm"
              disabled={set.isPending}
              onClick={() => run(asking)}
              data-prr="review.header.more.menu.confirm.yes"
            >
              {set.isPending ? "Working…" : TEXT[asking].yes}
            </button>
            <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => setAsking(null)} data-prr="review.header.more.menu.confirm.no">Keep as is</button>
          </div>
          {set.error && (
            <span role="alert" data-ui="notice" data-tone="bad" style={{ padding: "4px 8px" }} data-prr="review.header.more.menu.error">
              Could not {TEXT[asking].verb} it. {set.error instanceof Error ? set.error.message : ""}
            </span>
          )}
        </div>
      )}
      <a
        role="menuitem"
        className="mi"
        href={detail.url}
        target="_blank"
        rel="noopener noreferrer"
        data-ui="link"
        onClick={onDone}
        data-prr="review.header.more.menu.github"
      >
        Open on GitHub <span className="kbd" data-ui="keycap" data-prr="review.header.more.menu.github.key">f</span>
      </a>
    </div>
  );
}

/** The `⋯` button of the PR header: close or reopen (small confirm) and Open on GitHub. */
export function MoreMenu({ detail, prKey }: { detail: PrDetail; prKey: string }) {
  const [open, setOpen] = useState(false);
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger asChild>
        <button
          type="button"
          className="btn ghost"
          aria-label="More actions"
          aria-haspopup="menu"
          data-ui="button"
          data-variant="ghost"
          data-prr="review.header.action.more"
        >
          ⋯
        </button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content align="end" sideOffset={6} className="z-50" data-ui="card" data-surface="raised" aria-label="More actions" data-prr="review.header.more">
          <Inner detail={detail} prKey={prKey} onDone={() => setOpen(false)} />
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
