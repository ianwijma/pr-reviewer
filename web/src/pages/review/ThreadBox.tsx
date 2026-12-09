import { useState } from "react";
import type { Comment } from "../../generated/Comment";
import type { Thread } from "../../generated/Thread";
import { relativeAgo } from "../../shell/time";
import { shownBody } from "./compose";
import { useCommentOps } from "./CommentOps";
import { Composer } from "./Composer";
import { useFocusTarget, useReviewWrite } from "./context";
import { Markdown } from "./Markdown";
import { originalLine } from "./model";
import { Avatar, CreateTaskButton } from "./parts";

function CommentBody({ c, prr, now }: { c: Comment; prr: string; now: number }) {
  const ops = useCommentOps(c, prr);
  return (
    <div className="b" data-prr={prr}>
      <div className="flex items-center gap-1.5" data-prr={`${prr}.head`}>
        <Avatar login={c.author.login} mine={c.isMine} bot={c.author.isBot} prr={`${prr}.avatar`} />
        <b data-prr={`${prr}.author`}>{c.isMine ? "you" : c.author.login}</b>
        <span data-text="secondary" data-prr={`${prr}.time`}>{relativeAgo(Date.parse(c.createdAt), now)}</span>
        {ops.actions && !ops.editing && (
          <>
            <span className="spacer flex-1" data-prr={`${prr}.spacer`} />
            <span className="acts flex gap-1" data-prr={`${prr}.actions`}>{ops.actions}</span>
          </>
        )}
      </div>
      {ops.editing ? (
        ops.editor
      ) : (
        <>
          <div className="md" data-prr={`${prr}.markdown`}>
            <Markdown text={shownBody(c)} prr={`${prr}.markdown`} />
          </div>
          {c.hasDisclosure && <div className="disclosure" data-prr={`${prr}.disclosure`}>Posted with prr · AI-assisted review</div>}
        </>
      )}
      {ops.error}
    </div>
  );
}

const errorText = (e: unknown) => (e instanceof Error ? e.message : "Unknown error");

/**
 * A review thread (B12): author, time, body, replies, state. Resolved threads start collapsed.
 * Reply (r), Resolve (Shift+X), Edit and Delete of my own comments are live (M3); each is one request
 * from one click or key. `variant="outdated"` marks a thread that has no current line
 * ("outdated · originally line N").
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
  const rw = useReviewWrite();
  const [open, setOpen] = useState(!thread.resolved);
  const [replying, setReplying] = useState(false);
  const [resolving, setResolving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const first = thread.comments[0];
  const replies = thread.comments.slice(1);
  const orig = originalLine(thread);
  const state = thread.resolved ? "Resolved" : "Open thread";

  const toggleResolved = async () => {
    if (!rw || resolving) return;
    setResolving(true);
    setError(null);
    try {
      await rw.writes.resolve({ threadId: thread.id, resolved: !thread.resolved });
    } catch (e) {
      setError(errorText(e));
    } finally {
      setResolving(false);
    }
  };
  const startReply = () => {
    setOpen(true);
    setReplying(true);
  };
  const createTask = rw?.createTask;
  const focus = useFocusTarget(
    `thread:${thread.id}`,
    rw ? { reply: startReply, resolve: () => void toggleResolved(), ...(createTask && first ? { task: () => createTask(first.id) } : {}) } : {},
  );

  return (
    <div
      className="inl"
      role="group"
      aria-label="Thread"
      data-ui="inline-comment"
      data-state={thread.resolved ? "resolved" : "open"}
      data-outdated={thread.outdated ? "" : undefined}
      data-thread-id={thread.id}
      data-prr={prr}
      ref={focus.ref}
      onPointerDownCapture={focus.onPointerDownCapture}
      onFocusCapture={focus.onFocusCapture}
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
          {replying && rw && (
            <div className="b" data-prr={`${prr}.reply-box`}>
              <Composer
                title="Reply"
                disclosureNote={rw.disclosureNote}
                placeholder="Reply (Markdown)"
                postLabel="Reply"
                onPost={async (body) => {
                  await rw.writes.reply({ threadId: thread.id, body });
                  setReplying(false);
                }}
                onCancel={() => setReplying(false)}
              />
            </div>
          )}
          {error && (
            <div className="m-2 p-2" role="alert" style={{ fontSize: 12 }} data-ui="notice" data-tone="bad" data-prr={`${prr}.error`}>
              <b data-prr={`${prr}.error.title`}>Could not {thread.resolved ? "reopen" : "resolve"} the thread.</b> <span data-prr={`${prr}.error.message`}>{error}</span>
            </div>
          )}
          {rw && (
            <div className="f" data-ui="inline-comment-footer" data-prr={`${prr}.footer`}>
              {!replying && (
                <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={startReply} data-prr={`${prr}.footer.reply`}>
                  Reply <span className="kbd" data-ui="keycap" data-prr={`${prr}.footer.reply.key`}>r</span>
                </button>
              )}
              <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled={resolving} onClick={() => void toggleResolved()} data-prr={`${prr}.footer.resolve`}>
                {thread.resolved ? "Unresolve" : "Resolve"} <span className="kbd" data-ui="keycap" data-prr={`${prr}.footer.resolve.key`}>⇧X</span>
              </button>
              {first && <CreateTaskButton commentId={first.id} prr={`${prr}.footer.task`} />}
              <span className="spacer flex-1" data-prr={`${prr}.footer.spacer`} />
            </div>
          )}
        </>
      )}
    </div>
  );
}
