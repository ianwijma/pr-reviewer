import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useMemo, useRef } from "react";
import type { BodyInput } from "../generated/BodyInput";
import type { CommentKind } from "../generated/CommentKind";
import type { EditCommentInput } from "../generated/EditCommentInput";
import type { NewCommentInput } from "../generated/NewCommentInput";
import type { ResolveInput } from "../generated/ResolveInput";
import type { WriteOk } from "../generated/WriteOk";
import { request } from "./client";
import { queryKeys } from "./hooks";

const base = (prKey: string) => `/api/prs/${encodeURIComponent(prKey)}`;

/**
 * The write routes of one PR (spec 5). Each one is called only from a click or a key in the UI.
 * On success the PR query is invalidated so the thread or comment shows up; the server also
 * emits `prChanged`, which does the same for other tabs.
 */
export function useCommentWrites(prKey: string): CommentWrites {
  const qc = useQueryClient();
  const done = () => {
    void qc.invalidateQueries({ queryKey: queryKeys.pr(prKey) });
    void qc.invalidateQueries({ queryKey: ["drafts", prKey] });
  };
  const opts = { onSuccess: done };
  const post = useMutation({
    mutationFn: (c: NewCommentInput) => request<WriteOk>("POST", `${base(prKey)}/comments`, c),
    ...opts,
  });
  const reply = useMutation({
    mutationFn: (v: { threadId: string; body: string }) =>
      request<WriteOk>("POST", `${base(prKey)}/threads/${encodeURIComponent(v.threadId)}/replies`, { body: v.body } satisfies BodyInput),
    ...opts,
  });
  const resolve = useMutation({
    mutationFn: (v: { threadId: string; resolved: boolean }) =>
      request<WriteOk>("PUT", `${base(prKey)}/threads/${encodeURIComponent(v.threadId)}/resolved`, { resolved: v.resolved } satisfies ResolveInput),
    ...opts,
  });
  const edit = useMutation({
    mutationFn: (v: { id: string; kind: CommentKind; body: string }) =>
      request<WriteOk>("PATCH", `${base(prKey)}/comments/${encodeURIComponent(v.id)}`, { kind: v.kind, body: v.body } satisfies EditCommentInput),
    ...opts,
  });
  const remove = useMutation({
    mutationFn: (v: { id: string; kind: CommentKind }) =>
      request<void>("DELETE", `${base(prKey)}/comments/${encodeURIComponent(v.id)}?kind=${v.kind}`),
    ...opts,
  });
  // Mutation results change identity on every render; hand out stable functions so the diff
  // annotations (which hold these) are not rebuilt on each render.
  const latest = useRef({ post, reply, resolve, edit, remove });
  latest.current = { post, reply, resolve, edit, remove };
  return useMemo<CommentWrites>(
    () => ({
      post: (v) => latest.current.post.mutateAsync(v),
      reply: (v) => latest.current.reply.mutateAsync(v),
      resolve: (v) => latest.current.resolve.mutateAsync(v),
      edit: (v) => latest.current.edit.mutateAsync(v),
      remove: (v) => latest.current.remove.mutateAsync(v),
    }),
    [],
  );
}

/** The five comment writes. Each call is one request; failures reject with an `ApiError`. */
export interface CommentWrites {
  /** Line and file comments carry `expectedHeadSha`, the head the UI shows. */
  post(c: NewCommentInput): Promise<WriteOk>;
  reply(v: { threadId: string; body: string }): Promise<WriteOk>;
  resolve(v: { threadId: string; resolved: boolean }): Promise<WriteOk>;
  edit(v: { id: string; kind: CommentKind; body: string }): Promise<WriteOk>;
  remove(v: { id: string; kind: CommentKind }): Promise<void>;
}
