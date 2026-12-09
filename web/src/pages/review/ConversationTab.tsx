import { Fragment, useEffect, useRef, useState, type ReactNode } from "react";
import type { Comment } from "../../generated/Comment";
import type { PrDetail } from "../../generated/PrDetail";
import type { ReviewerState } from "../../generated/ReviewerState";
import { relativeAgo } from "../../shell/time";
import { shownBody } from "./compose";
import { useCommentOps } from "./CommentOps";
import { Composer } from "./Composer";
import { useFocusTarget, useReviewWrite } from "./context";
import { Markdown } from "./Markdown";
import { conversationCount, shortSha, timeline, type ReviewTab, type TimelineItem } from "./model";
import { ActionLink, Avatar, CommentTaskChip, CommentTasks, CreateTaskButton } from "./parts";
import { ThreadBox } from "./ThreadBox";

const REVIEW_CHIP: Record<ReviewerState, { text: string; tone: string }> = {
  approved: { text: "Approved", tone: "low" },
  changesRequested: { text: "Changes requested", tone: "high" },
  commented: { text: "Commented", tone: "outline" },
  dismissed: { text: "Dismissed", tone: "outline" },
  requested: { text: "Requested", tone: "outline" },
};

function Event({
  lane,
  head,
  children,
}: {
  lane: ReactNode;
  head: ReactNode;
  children?: ReactNode;
}) {
  return (
    <div className="ti" data-prr="review.conversation.event">
      <div className="lane" data-prr="review.conversation.event.lane">
        {lane}
        <span className="line" data-prr="review.conversation.event.line" />
      </div>
      <div className="body" data-prr="review.conversation.event.body">
        <div className="head" data-prr="review.conversation.event.head">{head}</div>
        {children}
      </div>
    </div>
  );
}

const Time = ({ at, now }: { at: string; now: number }) => (
  <>
    <span className="spacer" data-prr="review.conversation.event.spacer" />
    <time dateTime={at} data-text="secondary" data-prr="review.conversation.event.time">{relativeAgo(Date.parse(at), now)}</time>
  </>
);

function CommitList({ commits, headSha }: { commits: PrDetail["commits"]; headSha: string }) {
  const [all, setAll] = useState(false);
  const collapse = commits.length > 4 && !all;
  const shown = collapse ? [...commits.slice(0, 2), ...commits.slice(-1)] : commits;
  const hidden = commits.length - shown.length;
  return (
    <div className="cm" data-prr="review.conversation.event.commits">
      {shown.map((c, i) => (
        <Fragment key={c.oid}>
          {collapse && i === 2 && (
            <div className="c" data-prr="review.conversation.event.commit">
              <ActionLink prr="review.conversation.event.commit.more" onClick={() => setAll(true)}>{hidden} more commits</ActionLink>
            </div>
          )}
          <div className="c" data-prr="review.conversation.event.commit">
            <span className="sha" data-text="secondary" data-prr="review.conversation.event.commit.sha">{shortSha(c.oid)}</span>
            <span data-prr="review.conversation.event.commit.message">{c.headline}</span>
            {c.oid === headSha && (
              <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="review.conversation.event.commit.latest">latest</span>
            )}
          </div>
        </Fragment>
      ))}
    </div>
  );
}

/** One reply under a PR-level comment (Bitbucket, decision 96). */
function PrReply({ c, now }: { c: Comment; now: number }) {
  const ops = useCommentOps(c, "review.conversation.reply.actions");
  const rw = useReviewWrite();
  return (
    <div className="box" data-ui="inline-comment" data-reply="" data-comment-id={c.id} data-prr="review.conversation.reply">
      <div className="flex items-center gap-1.5" data-prr="review.conversation.reply.head">
        <Avatar login={c.author.login} mine={c.isMine} bot={c.author.isBot} prr="review.conversation.reply.avatar" />
        <b data-prr="review.conversation.reply.author">{c.isMine ? "you" : c.author.login}</b>
        <span data-text="secondary" data-prr="review.conversation.reply.time">{relativeAgo(Date.parse(c.createdAt), now)}</span>
      </div>
      {ops.editing ? (
        ops.editor
      ) : (
        <>
          <div data-prr="review.conversation.reply.body">
            <Markdown text={shownBody(c)} prr="review.conversation.reply.body.markdown" />
          </div>
          {c.hasDisclosure && <div className="disclosure" data-text="secondary" data-prr="review.conversation.reply.disclosure">Posted with prr · AI-assisted review</div>}
        </>
      )}
      {ops.error}
      {!ops.editing && (ops.actions || rw?.createTask) && (
        <div className="acts" data-prr="review.conversation.reply.actions">
          {ops.actions}
          <CreateTaskButton commentId={c.id} prr="review.conversation.reply.actions.task" />
        </div>
      )}
    </div>
  );
}

/**
 * A PR-level comment. Where the forge has native replies (`caps.prCommentReplies`, Bitbucket, decision 96)
 * Reply posts a reply under it and the replies show nested below. On GitHub there are no replies to these,
 * so Reply goes to the PR comment box below (decision 90).
 */
function PrComment({
  item,
  now,
  nativeReplies,
  onReply,
}: {
  item: Extract<TimelineItem, { kind: "comment" }>;
  now: number;
  nativeReplies: boolean;
  onReply: () => void;
}) {
  const c = item.comment;
  const ops = useCommentOps(c, "review.conversation.comment.actions");
  const rw = useReviewWrite();
  const [replying, setReplying] = useState(false);
  const native = nativeReplies && !!rw;
  const createTask = rw?.createTask;
  const focus = useFocusTarget(`comment:${c.id}`, {
    ...(native ? { reply: () => setReplying(true) } : {}),
    ...(createTask ? { task: () => createTask(c.id) } : {}),
  });
  return (
    <Event
      lane={<Avatar login={c.author.login} mine={c.isMine} bot={c.author.isBot} prr="review.conversation.event.avatar" />}
      head={
        <>
          <b data-prr="review.conversation.event.author">{c.isMine ? "you" : c.author.login}</b>
          <span data-text="secondary" data-prr="review.conversation.event.text">commented</span>
          <CommentTaskChip commentIds={[c.id]} />
          <Time at={item.at} now={now} />
        </>
      }
    >
      <div
        className="box"
        data-ui="inline-comment"
        data-comment-id={c.id}
        data-prr="review.conversation.comment"
        ref={focus.ref}
        onPointerDownCapture={focus.onPointerDownCapture}
        onFocusCapture={focus.onFocusCapture}
      >
        {ops.editing ? (
          ops.editor
        ) : (
          <>
            <div data-prr="review.conversation.comment.body">
              <Markdown text={shownBody(c)} prr="review.conversation.comment.body.markdown" />
            </div>
            {c.hasDisclosure && <div className="disclosure" data-text="secondary" data-prr="review.conversation.comment.disclosure">Posted with prr · AI-assisted review</div>}
          </>
        )}
        {ops.error}
        {item.replies.map((r) => (
          <PrReply key={r.id} c={r} now={now} />
        ))}
        {native && replying && rw && (
          <div data-prr="review.conversation.comment.reply-box">
            <Composer
              title="Reply"
              disclosureNote={rw.disclosureNote}
              placeholder="Reply (Markdown)"
              postLabel="Reply"
              onPost={async (body) => {
                await rw.writes.reply({ threadId: c.id, body });
                setReplying(false);
              }}
              onCancel={() => setReplying(false)}
            />
          </div>
        )}
        {rw && !ops.editing && (
          <div className="acts" data-prr="review.conversation.comment.actions">
            {!(native && replying) && (
              <button
                type="button"
                className="btn sm"
                data-ui="button"
                data-size="sm"
                onClick={native ? () => setReplying(true) : onReply}
                data-prr="review.conversation.comment.actions.reply"
              >
                Reply <span className="kbd" data-ui="keycap" data-prr="review.conversation.comment.actions.reply.key">r</span>
              </button>
            )}
            {ops.actions}
            <CreateTaskButton commentId={c.id} prr="review.conversation.comment.actions.task" />
          </div>
        )}
        <CommentTasks commentIds={[c.id]} prr="review.conversation.comment.tasks" />
      </div>
    </Event>
  );
}

/** PR comment box at the bottom of the timeline: posts now (spec 1, interim reading). */
function PrComposer({ focusToken }: { focusToken: number }) {
  const rw = useReviewWrite();
  const [round, setRound] = useState(0);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (focusToken > 0) box.current?.querySelector<HTMLElement>("textarea")?.focus();
  }, [focusToken]);
  if (!rw) return null;
  return (
    <div className="ti compose" ref={box} data-prr="review.conversation.compose">
      <div className="lane" data-prr="review.conversation.compose.lane" />
      <div className="body" data-prr="review.conversation.compose.body">
        <Composer
          key={round}
          title="Comment on the pull request"
          disclosureNote={rw.disclosureNote}
          postLabel="Comment"
          autoFocus={false}
          focusId="pr-comment"
          onPost={async (body) => {
            await rw.writes.post({ subject: "pr", body });
            setRound(round + 1);
          }}
          onCancel={() => setRound(round + 1)}
        />
      </div>
    </div>
  );
}

function Item({
  item,
  detail,
  now,
  onTab,
  onReplyPr,
}: {
  item: TimelineItem;
  detail: PrDetail;
  now: number;
  onTab: (t: ReviewTab) => void;
  onReplyPr: () => void;
}) {
  switch (item.kind) {
    case "opened": {
      const excerpt = item.body.length > 280 ? `${item.body.slice(0, 280)}…` : item.body;
      return (
        <Event
          lane={<Avatar login={item.author} prr="review.conversation.event.avatar" />}
          head={
            <>
              <b data-prr="review.conversation.event.author">{item.author}</b>
              <span data-text="secondary" data-prr="review.conversation.event.text">opened this pull request</span>
              <Time at={item.at} now={now} />
            </>
          }
        >
          {excerpt.trim() && (
            <div className="box" data-surface="well" data-prr="review.conversation.event.box">
              <Markdown text={excerpt} prr="review.conversation.event.box.markdown" />{" "}
              <ActionLink prr="review.conversation.event.box.link" onClick={() => onTab("overview")}>Show description</ActionLink>
            </div>
          )}
        </Event>
      );
    }
    case "commits":
      return (
        <Event
          lane={<span className="ic" data-ui="tick" data-prr="review.conversation.event.icon">⎇</span>}
          head={
            <>
              <b data-prr="review.conversation.event.author">{item.author}</b>
              <span data-text="secondary" data-prr="review.conversation.event.text">
                pushed {item.commits.length} commit{item.commits.length === 1 ? "" : "s"}
              </span>
              <Time at={item.commits[item.commits.length - 1]?.committedAt ?? item.at} now={now} />
            </>
          }
        >
          <CommitList commits={item.commits} headSha={detail.headSha} />
        </Event>
      );
    case "review": {
      const chip = REVIEW_CHIP[item.state];
      return (
        <Event
          lane={<Avatar login={item.author} mine={item.author === detail.viewer} prr="review.conversation.event.avatar" />}
          head={
            <>
              <b data-prr="review.conversation.event.author">{item.author}</b>
              <span data-text="secondary" data-prr="review.conversation.event.text">reviewed</span>
              <span className={`chip ${chip.tone}`} data-ui="chip" data-tone={chip.tone} data-prr="review.conversation.event.state">{chip.text}</span>
              <Time at={item.at} now={now} />
            </>
          }
        >
          {item.body.trim() && (
            <div className="box" data-surface="well" data-prr="review.conversation.event.box">
              <Markdown text={item.body} prr="review.conversation.event.box.markdown" />
            </div>
          )}
        </Event>
      );
    }
    case "comment":
      return <PrComment item={item} now={now} nativeReplies={detail.caps.prCommentReplies} onReply={onReplyPr} />;
    case "task":
      return (
        <Event
          lane={<span className="ic" data-ui="tick" data-prr="review.conversation.event.icon">{item.action === "created" ? "+" : "✓"}</span>}
          head={
            <>
              <b data-prr="review.conversation.event.author">{item.author === detail.viewer ? "you" : item.author}</b>
              <span data-text="secondary" data-prr="review.conversation.event.text">{item.action === "created" ? "created task" : "resolved task"}</span>
              <span data-prr="review.conversation.event.task">“{item.task.body}”</span>
              {item.action === "created" && (
                <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="review.conversation.event.kind">{item.task.commentId ? "On comment" : "On the PR"}</span>
              )}
              <Time at={item.at} now={now} />
            </>
          }
        />
      );
    case "thread": {
      const t = item.thread;
      const first = t.comments[0];
      const line = t.line ?? t.originalLine;
      return (
        <Event
          lane={
            t.resolved ? (
              <span className="ic" data-ui="tick" data-prr="review.conversation.event.icon">✓</span>
            ) : (
              <Avatar login={first?.author.login ?? "?"} mine={first?.isMine} bot={first?.author.isBot} prr="review.conversation.event.avatar" />
            )
          }
          head={
            <>
              <b data-prr="review.conversation.event.author">{first ? (first.isMine ? "you" : first.author.login) : "thread"}</b>
              <span data-text="secondary" data-prr="review.conversation.event.text">{t.resolved ? "resolved thread on" : "commented on"}</span>
              <span className="mono" data-prr="review.conversation.event.file">{t.path}{line != null ? `:${line}` : ""}</span>
              <span className={`chip ${t.resolved ? "low" : "outline"}`} data-ui="chip" data-tone={t.resolved ? "low" : "outline"} data-prr="review.conversation.event.state">
                {t.resolved ? "Resolved" : "Open thread"}
              </span>
              {t.outdated && (
                <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="review.conversation.event.outdated">outdated</span>
              )}
              <CommentTaskChip commentIds={t.comments.map((x) => x.id)} />
              <Time at={item.at} now={now} />
            </>
          }
        >
          <div className="box" data-prr="review.conversation.thread.box">
            <ThreadBox thread={t} now={now} prr="review.conversation.thread" showAuthor={false} />
            <CommentTasks commentIds={t.comments.map((x) => x.id)} prr="review.conversation.thread.tasks" />
          </div>
        </Event>
      );
    }
  }
}

export function ConversationTab({
  detail,
  now,
  onTab,
  focusToken = 0,
}: {
  detail: PrDetail;
  now: number;
  onTab: (t: ReviewTab) => void;
  /** Bumped by `g c` / `c`: focus the PR comment box. */
  focusToken?: number;
}) {
  const items = timeline(detail);
  const count = conversationCount(detail);
  const [replyToken, setReplyToken] = useState(0);
  const focusBox = focusToken + replyToken;
  return (
    <div className="grid conv" data-prr="review.grid">
      <div className="card" data-ui="card" data-surface="panel" data-prr="review.conversation">
        <div className="ch" data-ui="card-header" data-prr="review.conversation.header">
          <h2 data-prr="review.conversation.header.title">Timeline</h2>
          <span className="chip" data-ui="chip" data-prr="review.conversation.header.count">{count} comment{count === 1 ? "" : "s"}</span>
        </div>
        <div className="cb" data-ui="scroll" data-prr="review.conversation.body">
          {items.map((item, i) => (
            <Item key={i} item={item} detail={detail} now={now} onTab={onTab} onReplyPr={() => setReplyToken((n) => n + 1)} />
          ))}
          <PrComposer focusToken={focusBox} />
        </div>
      </div>
    </div>
  );
}
