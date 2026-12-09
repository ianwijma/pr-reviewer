import { Fragment, useEffect, useRef, useState, type ReactNode } from "react";
import type { PrDetail } from "../../generated/PrDetail";
import type { ReviewerState } from "../../generated/ReviewerState";
import { relativeAgo } from "../../shell/time";
import { shownBody } from "./compose";
import { useCommentOps } from "./CommentOps";
import { Composer } from "./Composer";
import { useReviewWrite } from "./context";
import { Markdown } from "./Markdown";
import { conversationCount, shortSha, timeline, type ReviewTab, type TimelineItem } from "./model";
import { ActionLink, Avatar } from "./parts";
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

/** A PR-level comment. GitHub has no replies to these, so Reply goes to the PR comment box below. */
function PrComment({ item, now, onReply }: { item: Extract<TimelineItem, { kind: "comment" }>; now: number; onReply: () => void }) {
  const c = item.comment;
  const ops = useCommentOps(c, "review.conversation.comment.actions");
  const rw = useReviewWrite();
  return (
    <Event
      lane={<Avatar login={c.author.login} mine={c.isMine} bot={c.author.isBot} prr="review.conversation.event.avatar" />}
      head={
        <>
          <b data-prr="review.conversation.event.author">{c.isMine ? "you" : c.author.login}</b>
          <span data-text="secondary" data-prr="review.conversation.event.text">commented</span>
          <Time at={item.at} now={now} />
        </>
      }
    >
      <div className="box" data-ui="inline-comment" data-prr="review.conversation.comment">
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
        {rw && !ops.editing && (
          <div className="acts" data-prr="review.conversation.comment.actions">
            <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onReply} data-prr="review.conversation.comment.actions.reply">
              Reply <span className="kbd" data-ui="keycap" data-prr="review.conversation.comment.actions.reply.key">r</span>
            </button>
            {ops.actions}
          </div>
        )}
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
      return <PrComment item={item} now={now} onReply={onReplyPr} />;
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
              <Time at={item.at} now={now} />
            </>
          }
        >
          <div className="box" data-prr="review.conversation.thread.box">
            <ThreadBox thread={t} now={now} prr="review.conversation.thread" showAuthor={false} />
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
