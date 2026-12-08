import { Fragment, useState, type ReactNode } from "react";
import type { PrDetail } from "../../generated/PrDetail";
import type { ReviewerState } from "../../generated/ReviewerState";
import { relativeAgo } from "../../shell/time";
import { Markdown } from "./Markdown";
import { conversationCount, shortSha, timeline, type ReviewTab, type TimelineItem } from "./model";
import { ActionLink, Avatar, LaterButton } from "./parts";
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

function Item({ item, detail, now, onTab }: { item: TimelineItem; detail: PrDetail; now: number; onTab: (t: ReviewTab) => void }) {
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
    case "comment": {
      const c = item.comment;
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
            <div data-prr="review.conversation.comment.body">
              <Markdown text={c.body} prr="review.conversation.comment.body.markdown" />
            </div>
            {c.hasDisclosure && <div className="disclosure" data-text="secondary" data-prr="review.conversation.comment.disclosure">Posted with prr · AI-assisted review</div>}
            <div className="acts" data-prr="review.conversation.comment.actions">
              <LaterButton prr="review.conversation.comment.actions.reply" keyHint="r">Reply</LaterButton>
              {c.isMine && <LaterButton prr="review.conversation.comment.actions.edit">Edit</LaterButton>}
              {c.isMine && <LaterButton prr="review.conversation.comment.actions.delete">Delete</LaterButton>}
            </div>
          </div>
        </Event>
      );
    }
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

export function ConversationTab({ detail, now, onTab }: { detail: PrDetail; now: number; onTab: (t: ReviewTab) => void }) {
  const items = timeline(detail);
  const count = conversationCount(detail);
  return (
    <div className="grid conv" data-prr="review.grid">
      <div className="card" data-ui="card" data-surface="panel" data-prr="review.conversation">
        <div className="ch" data-ui="card-header" data-prr="review.conversation.header">
          <h2 data-prr="review.conversation.header.title">Timeline</h2>
          <span className="chip" data-ui="chip" data-prr="review.conversation.header.count">{count} comment{count === 1 ? "" : "s"}</span>
          <span className="spacer flex-1" data-prr="review.conversation.header.spacer" />
          <span data-text="secondary" style={{ fontSize: 12 }} data-prr="review.conversation.header.hint">Reply and resolve come in a later version</span>
        </div>
        <div className="cb" data-ui="scroll" data-prr="review.conversation.body">
          {items.map((item, i) => (
            <Item key={i} item={item} detail={detail} now={now} onTab={onTab} />
          ))}
        </div>
      </div>
    </div>
  );
}
