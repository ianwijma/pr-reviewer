import { useState } from "react";
import type { Comment } from "../../generated/Comment";
import type { Thread } from "../../generated/Thread";
import { relativeAgo } from "../../shell/time";
import { Markdown } from "./Markdown";
import { originalLine } from "./model";
import { Avatar, LaterButton } from "./parts";

function CommentBody({ c, prr, now }: { c: Comment; prr: string; now: number }) {
  return (
    <div className="b" data-prr={prr}>
      <div className="flex items-center gap-1.5" data-prr={`${prr}.head`}>
        <Avatar login={c.author.login} mine={c.isMine} bot={c.author.isBot} prr={`${prr}.avatar`} />
        <b data-prr={`${prr}.author`}>{c.isMine ? "you" : c.author.login}</b>
        <span data-text="secondary" data-prr={`${prr}.time`}>{relativeAgo(Date.parse(c.createdAt), now)}</span>
      </div>
      <div className="md" data-prr={`${prr}.markdown`}>
        <Markdown text={c.body} prr={`${prr}.markdown`} />
      </div>
      {c.hasDisclosure && <div className="disclosure" data-prr={`${prr}.disclosure`}>Posted with prr · AI-assisted review</div>}
    </div>
  );
}

/**
 * A review thread (B12): author, time, body, replies, state. Resolved threads start collapsed.
 * Reply and Resolve are shown disabled (M3, rule 85). `variant="outdated"` marks a thread that has no
 * current line ("outdated · originally line N").
 */
export function ThreadBox({
  thread,
  now,
  prr = "review.viewer.thread",
  variant = "inline",
  showAuthor = true,
}: {
  thread: Thread;
  now: number;
  prr?: string;
  variant?: "inline" | "outdated";
  /** The Conversation tab shows author, time and state in its own timeline row. */
  showAuthor?: boolean;
}) {
  const [open, setOpen] = useState(!thread.resolved);
  const first = thread.comments[0];
  const replies = thread.comments.slice(1);
  const orig = originalLine(thread);
  const state = thread.resolved ? "Resolved" : "Open thread";
  return (
    <div
      className="inl"
      role="group"
      aria-label="Thread"
      data-ui="inline-comment"
      data-state={thread.resolved ? "resolved" : "open"}
      data-outdated={thread.outdated ? "" : undefined}
      data-prr={prr}
    >
      <div className="h" data-prr={`${prr}.header`}>
        {showAuthor && first && <Avatar login={first.author.login} mine={first.isMine} bot={first.author.isBot} prr={`${prr}.avatar`} />}
        {showAuthor && <b data-prr={`${prr}.author`}>{first ? (first.isMine ? "you" : first.author.login) : "thread"}</b>}
        {showAuthor && first && <span data-text="secondary" data-prr={`${prr}.time`}>{relativeAgo(Date.parse(first.createdAt), now)}</span>}
        {showAuthor && (
          <span className={`chip ${thread.resolved ? "low" : "outline"}`} data-ui="chip" data-tone={thread.resolved ? "low" : "outline"} data-prr={`${prr}.state`}>{state}</span>
        )}
        {(thread.outdated || variant === "outdated") && (
          <span className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${prr}.outdated`}>
            outdated{orig != null ? ` · originally line ${orig}` : ""}
          </span>
        )}
        <span className="spacer flex-1" data-prr={`${prr}.spacer`} />
        {thread.resolved && (
          <button type="button" className="btn sm ghost" data-ui="button" data-variant="ghost" data-size="sm" aria-expanded={open} onClick={() => setOpen(!open)} data-prr={`${prr}.toggle`}>
            {open ? "Hide" : `Show · ${thread.comments.length} comments`}
          </button>
        )}
      </div>
      {open && (
        <>
          {first && <CommentBody c={first} prr={`${prr}.body`} now={now} />}
          {replies.map((c) => (
            <CommentBody key={c.id} c={c} prr={`${prr}.reply`} now={now} />
          ))}
          <div className="f" data-ui="inline-comment-footer" data-prr={`${prr}.footer`}>
            <LaterButton prr={`${prr}.footer.reply`} keyHint="r">Reply</LaterButton>
            <LaterButton prr={`${prr}.footer.resolve`} keyHint="⇧X">{thread.resolved ? "Unresolve" : "Resolve"}</LaterButton>
            <span className="spacer flex-1" data-prr={`${prr}.footer.spacer`} />
          </div>
        </>
      )}
    </div>
  );
}
