import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { act } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { CommentWrites } from "../../api/comments";
import type { Comment } from "../../generated/Comment";
import type { PrDetail } from "../../generated/PrDetail";
import type { Thread } from "../../generated/Thread";
import { expectAllHooked } from "../../test/hooks";
import { makePr } from "../inbox/testkit";
import { ConversationTab } from "./ConversationTab";
import { ReviewWriteContext, runFocusOp } from "./context";
import { ThreadBox } from "./ThreadBox";

const NOTE = "_Posted with prr · AI-assisted review_";
afterEach(cleanup);

const NOW = Date.now();
const iso = (ago: number) => new Date(NOW - ago).toISOString();
const author = { login: "octo", isBot: false, avatarUrl: null };
const comment = (id: string, over: Partial<Comment> = {}): Comment => ({
  id,
  kind: "review",
  author,
  body: `body of ${id}`,
  createdAt: iso(60_000),
  isMine: false,
  hasDisclosure: false,
  url: `https://x/${id}`,
  ...over,
});
const thread = (over: Partial<Thread> = {}): Thread => ({
  id: "T1",
  path: "a.ts",
  line: 3,
  side: "right",
  outdated: false,
  resolved: false,
  comments: [comment("c1"), comment("c2", { isMine: true, body: `my reply\n\n---\n${NOTE}`, hasDisclosure: true })],
  ...over,
});

function writes(over: Partial<CommentWrites> = {}): CommentWrites {
  return {
    post: vi.fn(async () => ({ ok: true })),
    reply: vi.fn(async () => ({ ok: true })),
    resolve: vi.fn(async () => ({ ok: true })),
    edit: vi.fn(async () => ({ ok: true })),
    remove: vi.fn(async () => {}),
    ...over,
  };
}

const wrap = (w: CommentWrites, node: React.ReactNode) =>
  render(<ReviewWriteContext.Provider value={{ prKey: "k", writes: w, disclosureNote: NOTE }}>{node}</ReviewWriteContext.Provider>);
const q = (prr: string) => document.querySelector<HTMLElement>(`[data-prr="${prr}"]`)!;
const qa = (prr: string) => Array.from(document.querySelectorAll<HTMLElement>(`[data-prr="${prr}"]`));

describe("ThreadBox actions", () => {
  it("Reply opens a box that posts to the thread and closes", async () => {
    const w = writes();
    wrap(w, <ThreadBox thread={thread()} now={NOW} />);
    fireEvent.click(q("review.viewer.thread.footer.reply"));
    const field = q("review.composer.input.field") as HTMLTextAreaElement;
    fireEvent.change(field, { target: { value: "Thanks" } });
    expect(w.reply).not.toHaveBeenCalled();
    fireEvent.click(q("review.composer.action.post"));
    await waitFor(() => expect(w.reply).toHaveBeenCalledWith({ threadId: "T1", body: "Thanks" }));
    await waitFor(() => expect(document.querySelector('[data-prr="review.composer"]')).toBeNull());
  });

  it("Resolve and Unresolve send the new state", async () => {
    const w = writes();
    const { unmount } = wrap(w, <ThreadBox thread={thread()} now={NOW} />);
    fireEvent.click(q("review.viewer.thread.footer.resolve"));
    await waitFor(() => expect(w.resolve).toHaveBeenCalledWith({ threadId: "T1", resolved: true }));
    unmount();
    wrap(w, <ThreadBox thread={thread({ resolved: true })} now={NOW} />);
    fireEvent.click(q("review.viewer.thread.toggle"));
    expect(q("review.viewer.thread.footer.resolve").textContent).toContain("Unresolve");
    fireEvent.click(q("review.viewer.thread.footer.resolve"));
    await waitFor(() => expect(w.resolve).toHaveBeenLastCalledWith({ threadId: "T1", resolved: false }));
  });

  it("shows a failed resolve inline", async () => {
    const w = writes({ resolve: vi.fn(async () => Promise.reject(new Error("GitHub answered 403."))) });
    wrap(w, <ThreadBox thread={thread()} now={NOW} />);
    fireEvent.click(q("review.viewer.thread.footer.resolve"));
    await screen.findByText("GitHub answered 403.");
  });

  it("Edit and Delete only on my own comments; edit starts without the footer; delete asks first", async () => {
    const w = writes();
    wrap(w, <ThreadBox thread={thread()} now={NOW} />);
    expect(qa("review.viewer.thread.body.edit")).toHaveLength(0);
    expect(qa("review.viewer.thread.reply.edit")).toHaveLength(1);

    fireEvent.click(q("review.viewer.thread.reply.edit"));
    const field = q("review.viewer.thread.reply.editor.input.field") as HTMLTextAreaElement;
    expect(field.value).toBe("my reply");
    fireEvent.change(field, { target: { value: "my reply, fixed" } });
    fireEvent.click(q("review.viewer.thread.reply.editor.action.post"));
    await waitFor(() => expect(w.edit).toHaveBeenCalledWith({ id: "c2", kind: "review", body: "my reply, fixed" }));

    fireEvent.click(q("review.viewer.thread.reply.delete"));
    expect(w.remove).not.toHaveBeenCalled();
    expect(q("review.viewer.thread.reply.confirm.text").textContent).toBe("Delete this comment?");
    fireEvent.click(q("review.viewer.thread.reply.confirm.cancel"));
    expect(w.remove).not.toHaveBeenCalled();
    fireEvent.click(q("review.viewer.thread.reply.delete"));
    fireEvent.click(q("review.viewer.thread.reply.confirm.delete"));
    await waitFor(() => expect(w.remove).toHaveBeenCalledWith({ id: "c2", kind: "review" }));
  });

  it("keys: r replies on the thread holding focus, Shift+X resolves it (focus, then last clicked)", async () => {
    const w = writes();
    wrap(
      w,
      <>
        <ThreadBox thread={thread({ id: "A" })} now={NOW} prr="review.viewer.thread" />
        <ThreadBox thread={thread({ id: "B" })} now={NOW} prr="review.other.thread" />
      </>,
    );
    // Last clicked: B.
    fireEvent.pointerDown(q("review.other.thread.header"));
    act(() => runFocusOp("reply"));
    expect(qa("review.composer")).toHaveLength(1);
    expect(q("review.other.thread").contains(q("review.composer"))).toBe(true);
    // Focus wins over the last click: focus a button in A.
    (q("review.viewer.thread.footer.resolve") as HTMLButtonElement).focus();
    act(() => runFocusOp("resolve"));
    await waitFor(() => expect(w.resolve).toHaveBeenCalledWith({ threadId: "A", resolved: true }));
  });

  it("without a write context there are no action buttons", () => {
    render(<ThreadBox thread={thread()} now={NOW} />);
    expect(qa("review.viewer.thread.footer")).toHaveLength(0);
    expect(qa("review.viewer.thread.reply.edit")).toHaveLength(0);
  });

  it("every element has a data-prr hook", () => {
    wrap(writes(), <ThreadBox thread={thread()} now={NOW} />);
    fireEvent.click(q("review.viewer.thread.footer.reply"));
    fireEvent.click(q("review.viewer.thread.reply.delete"));
    expectAllHooked(q("review.viewer.thread"));
  });
});

describe("ConversationTab", () => {
  const detail = (): PrDetail =>
    ({
      summary: makePr(7),
      body: "",
      headSha: "h",
      commits: [],
      reviews: [],
      comments: [comment("p1", { kind: "issue", isMine: true, body: "mine" }), comment("p2", { kind: "issue" })],
      threads: [],
      viewer: "octo",
      caps: { prCommentReplies: false },
    }) as unknown as PrDetail;

  const bbDetail = (): PrDetail => ({
    ...detail(),
    caps: { prCommentReplies: true } as PrDetail["caps"],
    comments: [
      comment("p1", { kind: "issue" }),
      comment("p2", { kind: "issue", parentId: "p1", isMine: true, createdAt: iso(30_000), body: "a reply" }),
      comment("p3", { kind: "issue", parentId: "p2", createdAt: iso(20_000), body: "reply to the reply" }),
    ],
  });

  it("Bitbucket: Reply posts a reply under the comment and replies show nested", async () => {
    const w = writes();
    wrap(w, <ConversationTab detail={bbDetail()} now={NOW} onTab={() => {}} />);
    expect(qa("review.conversation.comment")).toHaveLength(1);
    expect(qa("review.conversation.reply").map((e) => e.getAttribute("data-comment-id"))).toEqual(["p2", "p3"]);
    expect(q("review.conversation.comment").contains(q("review.conversation.reply"))).toBe(true);
    fireEvent.click(q("review.conversation.comment.actions.reply"));
    const field = q("review.conversation.comment.reply-box").querySelector("textarea") as HTMLTextAreaElement;
    fireEvent.change(field, { target: { value: "thanks" } });
    fireEvent.keyDown(field, { key: "Enter", ctrlKey: true });
    await waitFor(() => expect(w.reply).toHaveBeenCalledWith({ threadId: "p1", body: "thanks" }));
    await waitFor(() => expect(qa("review.conversation.comment.reply-box")).toHaveLength(0));
    expect(w.post).not.toHaveBeenCalled();
  });

  it("Bitbucket: r replies to the comment last touched", () => {
    wrap(writes(), <ConversationTab detail={bbDetail()} now={NOW} onTab={() => {}} />);
    fireEvent.pointerDown(q("review.conversation.comment"));
    act(() => runFocusOp("reply"));
    expect(qa("review.conversation.comment.reply-box")).toHaveLength(1);
  });

  it("GitHub: Reply goes to the PR box and no reply box opens (decision 90)", () => {
    wrap(writes(), <ConversationTab detail={detail()} now={NOW} onTab={() => {}} />);
    fireEvent.click(qa("review.conversation.comment.actions.reply")[0]!);
    expect(qa("review.conversation.comment.reply-box")).toHaveLength(0);
    expect(document.activeElement).toBe(q("review.composer.input.field"));
  });

  it("Bitbucket: every element has a data-prr hook", () => {
    wrap(writes(), <ConversationTab detail={bbDetail()} now={NOW} onTab={() => {}} />);
    fireEvent.click(q("review.conversation.comment.actions.reply"));
    expectAllHooked(q("review.conversation"));
  });

  it("posts a PR comment from the box at the bottom and clears it", async () => {
    const w = writes();
    wrap(w, <ConversationTab detail={detail()} now={NOW} onTab={() => {}} />);
    const field = q("review.composer.input.field") as HTMLTextAreaElement;
    expect(q("review.composer.title.text").textContent).toBe("Comment on the pull request");
    fireEvent.change(field, { target: { value: "Overall: nice" } });
    fireEvent.keyDown(field, { key: "Enter", ctrlKey: true });
    await waitFor(() => expect(w.post).toHaveBeenCalledWith({ subject: "pr", body: "Overall: nice" }));
    await waitFor(() => expect((q("review.composer.input.field") as HTMLTextAreaElement).value).toBe(""));
    expect(qa("review.composer.action.draft")).toHaveLength(0);
  });

  it("focusToken focuses the PR box (g c)", () => {
    const { rerender } = wrap(writes(), <ConversationTab detail={detail()} now={NOW} onTab={() => {}} focusToken={0} />);
    expect(document.activeElement).not.toBe(q("review.composer.input.field"));
    rerender(
      <ReviewWriteContext.Provider value={{ prKey: "k", writes: writes(), disclosureNote: NOTE }}>
        <ConversationTab detail={detail()} now={NOW} onTab={() => {}} focusToken={1} />
      </ReviewWriteContext.Provider>,
    );
    expect(document.activeElement).toBe(q("review.composer.input.field"));
  });

  it("Edit and Delete on my PR comment only; delete asks inline", async () => {
    const w = writes();
    wrap(w, <ConversationTab detail={detail()} now={NOW} onTab={() => {}} />);
    expect(qa("review.conversation.comment.actions.edit")).toHaveLength(1);
    expect(qa("review.conversation.comment.actions.reply")).toHaveLength(2);
    fireEvent.click(q("review.conversation.comment.actions.delete"));
    fireEvent.click(q("review.conversation.comment.actions.confirm.delete"));
    await waitFor(() => expect(w.remove).toHaveBeenCalledWith({ id: "p1", kind: "issue" }));
  });

  it("every element has a data-prr hook", () => {
    wrap(writes(), <ConversationTab detail={detail()} now={NOW} onTab={() => {}} />);
    expectAllHooked(q("review.conversation"));
  });
});
