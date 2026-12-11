import * as Popover from "@radix-ui/react-popover";
import { useState } from "react";
import { useAppState } from "../../api/hooks";
import { useDismissReview, useSetPrState, useWithdrawVerdict } from "../../api/review";
import type { PrDetail } from "../../generated/PrDetail";
import type { PrStateAction } from "../../generated/PrStateAction";
import { useScope } from "../../keys/KeysProvider";
import { forgeName } from "../inbox/ForgeLogo";
import { WatchAuthorList } from "../../people/WatchAuthor";
import { noteText, viewerIsAuthor, withdrawableReview, withdrawableVerdict } from "./writeModel";
import "./write.css";

const WITHDRAW_LABEL = { approved: "Withdraw approval", changesRequested: "Withdraw change request" } as const;

const TEXT: Record<PrStateAction, { menu: string; ask: string; yes: string; verb: string }> = {
  close: { menu: "Close pull request", ask: "Close this pull request? Nothing is deleted. You can reopen it.", yes: "Close pull request", verb: "close" },
  reopen: { menu: "Reopen pull request", ask: "Reopen this pull request?", yes: "Reopen pull request", verb: "reopen" },
};

/** Bitbucket calls closing a PR "declining" it, and it cannot be reopened (caps.reopen). */
const DECLINE = {
  menu: "Decline pull request",
  ask: "Decline this pull request? Bitbucket cannot reopen a declined pull request.",
  yes: "Decline pull request",
  verb: "decline",
};

/** Small confirm for taking back an approval or change request with a call of its own (no text needed). */
function WithdrawVerdict({
  prKey,
  verdict,
  forge,
  onDone,
  onCancel,
}: {
  prKey: string;
  verdict: "approve" | "requestChanges";
  forge: string;
  onDone: () => void;
  onCancel: () => void;
}) {
  const withdraw = useWithdrawVerdict(prKey);
  const label = WITHDRAW_LABEL[verdict === "approve" ? "approved" : "changesRequested"];
  return (
    <div className="ask" role="alertdialog" aria-label={label} data-prr="review.header.more.menu.withdraw-verdict">
      <span data-prr="review.header.more.menu.withdraw-verdict.text">
        {verdict === "approve" ? "This takes back your approval" : "This takes back your change request"} on {forge}.
      </span>
      <div className="row" data-prr="review.header.more.menu.withdraw-verdict.actions">
        <button
          type="button"
          className="btn sm danger"
          data-ui="button"
          data-variant="danger"
          data-size="sm"
          disabled={withdraw.isPending}
          onClick={() => withdraw.mutate(verdict, { onSuccess: onDone })}
          data-prr="review.header.more.menu.withdraw-verdict.yes"
        >
          {withdraw.isPending ? "Working…" : label}
        </button>
        <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onCancel} data-prr="review.header.more.menu.withdraw-verdict.no">Keep it</button>
      </div>
      {withdraw.error && (
        <span role="alert" data-ui="notice" data-tone="bad" style={{ padding: "4px 8px" }} data-prr="review.header.more.menu.withdraw-verdict.error">
          Could not withdraw it. {withdraw.error instanceof Error ? withdraw.error.message : ""}
        </span>
      )}
    </div>
  );
}

/** Small confirm for withdrawing: the user's text is required and goes to GitHub with the note. */
function Withdraw({ detail, prKey, onDone, onCancel }: { detail: PrDetail; prKey: string; onDone: () => void; onCancel: () => void }) {
  const review = withdrawableReview(detail);
  const dismiss = useDismissReview(prKey);
  const note = noteText(useAppState().data?.disclosureNote);
  const [message, setMessage] = useState("");
  if (!review) return null;
  const label = WITHDRAW_LABEL[review.state === "approved" ? "approved" : "changesRequested"];
  const run = () => {
    const text = message.trim();
    if (!text || dismiss.isPending) return;
    dismiss.mutate({ reviewId: review.id, message: text }, { onSuccess: onDone });
  };
  return (
    <div className="ask" role="alertdialog" aria-label={label} data-prr="review.header.more.menu.withdraw.dialog">
      <span data-prr="review.header.more.menu.withdraw.text">
        This dismisses your review on {forgeName(detail.summary.ref.forge)}. Say why; the text is shown there.
      </span>
      <textarea
        autoFocus
        aria-label="Reason for withdrawing"
        placeholder="Why are you withdrawing it?"
        value={message}
        onChange={(e) => setMessage(e.target.value)}
        onKeyDown={(e) => {
          if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
            e.preventDefault();
            run();
          }
        }}
        data-ui="field"
        data-prr="review.header.more.menu.withdraw.input"
      />
      <i data-text="tertiary" style={{ fontSize: 11.5 }} data-prr="review.header.more.menu.withdraw.note">Ends with: {note}</i>
      <div className="row" data-prr="review.header.more.menu.withdraw.actions">
        <button
          type="button"
          className="btn sm danger"
          data-ui="button"
          data-variant="danger"
          data-size="sm"
          disabled={!message.trim() || dismiss.isPending}
          onClick={run}
          data-prr="review.header.more.menu.withdraw.yes"
        >
          {dismiss.isPending ? "Working…" : label}
        </button>
        <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onCancel} data-prr="review.header.more.menu.withdraw.no">Keep it</button>
      </div>
      {dismiss.error && (
        <span role="alert" data-ui="notice" data-tone="bad" style={{ padding: "4px 8px" }} data-prr="review.header.more.menu.withdraw.error">
          Could not withdraw it. {dismiss.error instanceof Error ? dismiss.error.message : ""}
        </span>
      )}
    </div>
  );
}

function Inner({ detail, prKey, onDone }: { detail: PrDetail; prKey: string; onDone: () => void }) {
  useScope("overlay");
  const set = useSetPrState(prKey);
  const [asking, setAsking] = useState<PrStateAction | null>(null);
  const [withdrawing, setWithdrawing] = useState(false);
  const [watching, setWatching] = useState(false);
  const state = detail.summary.state;
  // A merged PR can be neither closed nor reopened.
  // Reopen only where the forge can (caps.reopen: Bitbucket cannot reopen a declined PR).
  const action: PrStateAction | null = state === "open" ? "close" : state === "closed" && detail.caps.reopen ? "reopen" : null;
  const run = (a: PrStateAction) => set.mutate(a, { onSuccess: onDone });
  // Only with write access to the repo, and only for the viewer's own approval or change request.
  const withdrawable = withdrawableReview(detail);
  // Without an atomic review there is no review to dismiss: the verdict is taken back by its own call.
  const verdictToWithdraw = withdrawableVerdict(detail);
  const forge = forgeName(detail.summary.ref.forge);
  const t = detail.summary.ref.forge === "bitbucket" ? { ...TEXT, close: DECLINE } : TEXT;

  return (
    <div className="moremenu" data-prr="review.header.more.menu">
      {withdrawable && !withdrawing && !asking && (
        <button type="button" role="menuitem" className="mi" onClick={() => setWithdrawing(true)} data-prr="review.header.more.menu.withdraw">
          {WITHDRAW_LABEL[withdrawable.state === "approved" ? "approved" : "changesRequested"]}
        </button>
      )}
      {withdrawable && withdrawing && (
        <Withdraw detail={detail} prKey={prKey} onDone={onDone} onCancel={() => setWithdrawing(false)} />
      )}
      {verdictToWithdraw && !withdrawing && !asking && (
        <button type="button" role="menuitem" className="mi" onClick={() => setWithdrawing(true)} data-prr="review.header.more.menu.withdraw">
          {WITHDRAW_LABEL[verdictToWithdraw === "approve" ? "approved" : "changesRequested"]}
        </button>
      )}
      {verdictToWithdraw && withdrawing && (
        <WithdrawVerdict prKey={prKey} verdict={verdictToWithdraw} forge={forge} onDone={onDone} onCancel={() => setWithdrawing(false)} />
      )}
      {action && !asking && !withdrawing && (
        <button type="button" role="menuitem" className="mi" onClick={() => setAsking(action)} data-prr="review.header.more.menu.state">
          {t[action].menu}
        </button>
      )}
      {action && asking && (
        <div className="ask" role="alertdialog" aria-label={t[asking].menu} data-prr="review.header.more.menu.confirm">
          <span data-prr="review.header.more.menu.confirm.text">{t[asking].ask}</span>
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
              {set.isPending ? "Working…" : t[asking].yes}
            </button>
            <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => setAsking(null)} data-prr="review.header.more.menu.confirm.no">Keep as is</button>
          </div>
          {set.error && (
            <span role="alert" data-ui="notice" data-tone="bad" style={{ padding: "4px 8px" }} data-prr="review.header.more.menu.error">
              Could not {t[asking].verb} it. {set.error instanceof Error ? set.error.message : ""}
            </span>
          )}
        </div>
      )}
      {!asking && !withdrawing && !watching && !viewerIsAuthor(detail) && (
        <button type="button" role="menuitem" className="mi" onClick={() => setWatching(true)} data-prr="review.header.more.menu.watch-author">
          Watch author…
        </button>
      )}
      {watching && (
        <WatchAuthorList pr={detail.summary.ref} author={detail.summary.author} onDone={onDone} prr="review.header.more.menu" />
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
        Open on {forgeName(detail.summary.ref.forge)} <span className="kbd" data-ui="keycap" data-prr="review.header.more.menu.github.key">f</span>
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
