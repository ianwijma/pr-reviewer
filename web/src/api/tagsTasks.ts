import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import type { EditTaskInput } from "../generated/EditTaskInput";
import type { NewTaskInput } from "../generated/NewTaskInput";
import type { PrDetail } from "../generated/PrDetail";
import type { PrTagsReply } from "../generated/PrTagsReply";
import type { RenameTagInput } from "../generated/RenameTagInput";
import type { SetTagsInput } from "../generated/SetTagsInput";
import type { TagsReply } from "../generated/TagsReply";
import type { TagTouchedReply } from "../generated/TagTouchedReply";
import type { Task } from "../generated/Task";
import { request } from "./client";
import { queryKeys } from "./hooks";

/** Local tags and Bitbucket tasks: client functions and hooks only (no components yet, decisions 97 and 98). */

const pr = (prKey: string) => `/api/prs/${encodeURIComponent(prKey)}`;

export const tagsKey = ["tags"] as const;

/** Answer of `DELETE /api/prs/:key/tasks/:id`. */
export interface TaskDeleted {
  ok: boolean;
}

// ---- client functions ---------------------------------------------------------------------

/** Every tag in use with the number of PRs that carry it. */
export const getTags = () => request<TagsReply>("GET", "/api/tags");

/** Replace the whole tag list of one PR; the answer is the list as stored. */
export const setPrTags = (prKey: string, tags: string[]) =>
  request<PrTagsReply>("PUT", `${pr(prKey)}/tags`, { tags } satisfies SetTagsInput);

/** Rename a tag on every PR (409 `tag_exists`, 400 invalid name, 404 unknown); the answer counts the PRs touched. */
export const renameTag = (tag: string, name: string) =>
  request<TagTouchedReply>("PATCH", `/api/tags/${encodeURIComponent(tag)}`, { name } satisfies RenameTagInput);

/** Remove a tag from every PR (404 unknown); the answer counts the PRs touched. */
export const deleteTag = (tag: string) => request<TagTouchedReply>("DELETE", `/api/tags/${encodeURIComponent(tag)}`);

export const createTask = (prKey: string, input: NewTaskInput) => request<Task>("POST", `${pr(prKey)}/tasks`, input);

/** `state` or `body`, not both. */
export const updateTask = (prKey: string, id: string, input: EditTaskInput) =>
  request<Task>("PATCH", `${pr(prKey)}/tasks/${encodeURIComponent(id)}`, input);

export const deleteTask = (prKey: string, id: string) =>
  request<TaskDeleted>("DELETE", `${pr(prKey)}/tasks/${encodeURIComponent(id)}`);

// ---- cache helpers ------------------------------------------------------------------------

const openCount = (tasks: Task[]) => tasks.filter((t) => t.state === "open").length;

/** Apply `fn` to the cached PR detail; returns the previous detail (for rollback) or undefined. */
function patchPr(qc: QueryClient, prKey: string, fn: (d: PrDetail) => PrDetail): PrDetail | undefined {
  const before = qc.getQueryData<PrDetail>(queryKeys.pr(prKey));
  if (before) qc.setQueryData<PrDetail>(queryKeys.pr(prKey), fn(before));
  return before;
}

const withTasks = (d: PrDetail, tasks: Task[]): PrDetail => ({ ...d, tasks, taskCount: openCount(tasks) });

interface TasksCtx {
  before: PrDetail | undefined;
}

function restore(qc: QueryClient, prKey: string, ctx: TasksCtx | undefined) {
  if (ctx?.before) qc.setQueryData(queryKeys.pr(prKey), ctx.before);
}

// ---- hooks --------------------------------------------------------------------------------

export const useTags = (enabled = true) => useQuery({ queryKey: tagsKey, queryFn: getTags, enabled });

/** Which forge a `pr_key` belongs to (`github:...` or `bitbucket:...`). */
export const forgeOfKey = (prKey: string): "github" | "bitbucket" | undefined =>
  prKey.startsWith("github:") ? "github" : prKey.startsWith("bitbucket:") ? "bitbucket" : undefined;

/**
 * Counts after `prev` tags became `next` on one PR: +1 for added, -1 for removed, zero-count tags drop out.
 * `forge` (from the PR's key) keeps the per-forge split in step.
 */
export function recount(tags: TagsReply["tags"], prev: string[], next: string[], forge?: "github" | "bitbucket"): TagsReply["tags"] {
  const added = next.filter((t) => !prev.includes(t));
  const removed = prev.filter((t) => !next.includes(t));
  const step = (t: string) => (added.includes(t) ? 1 : 0) - (removed.includes(t) ? 1 : 0);
  const out = tags
    .map((t) => {
      const d = step(t.tag);
      return { ...t, count: t.count + d, github: t.github + (forge === "github" ? d : 0), bitbucket: t.bitbucket + (forge === "bitbucket" ? d : 0) };
    })
    .filter((t) => t.count > 0);
  for (const t of added)
    if (!out.some((o) => o.tag === t)) out.push({ tag: t, count: 1, github: forge === "github" ? 1 : 0, bitbucket: forge === "bitbucket" ? 1 : 0 });
  return out.sort((a, b) => a.tag.localeCompare(b.tag));
}

/** Set the tags of one PR. Optimistic on the PR detail and the tag list, rolled back on error. */
export function useSetPrTags(prKey: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (tags: string[]) => setPrTags(prKey, tags),
    onMutate: async (tags) => {
      await qc.cancelQueries({ queryKey: queryKeys.pr(prKey) });
      await qc.cancelQueries({ queryKey: tagsKey });
      const before = patchPr(qc, prKey, (d) => ({ ...d, localTags: tags }));
      const tagsBefore = qc.getQueryData<TagsReply>(tagsKey);
      if (before && tagsBefore) qc.setQueryData<TagsReply>(tagsKey, { tags: recount(tagsBefore.tags, before.localTags, tags, forgeOfKey(prKey)) });
      return { before, tagsBefore };
    },
    onError: (_e, _tags, ctx) => {
      if (ctx?.before) qc.setQueryData(queryKeys.pr(prKey), ctx.before);
      if (ctx?.tagsBefore) qc.setQueryData(tagsKey, ctx.tagsBefore);
    },
    onSuccess: (reply) => {
      patchPr(qc, prKey, (d) => ({ ...d, localTags: reply.tags }));
    },
    onSettled: () => {
      void qc.invalidateQueries({ queryKey: tagsKey });
      void qc.invalidateQueries({ queryKey: queryKeys.inbox });
    },
  });
}

/** A rename or delete changes tags on many PRs: refetch the tag list, every inbox and every PR detail. */
function invalidateAllTags(qc: QueryClient) {
  void qc.invalidateQueries({ queryKey: tagsKey });
  void qc.invalidateQueries({ queryKey: queryKeys.inbox });
  void qc.invalidateQueries({ queryKey: ["pr"] });
}

/** Rename a tag everywhere. Not optimistic: the server decides (name clash, validation). */
export function useRenameTag() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (v: { tag: string; name: string }) => renameTag(v.tag, v.name),
    onSettled: () => invalidateAllTags(qc),
  });
}

/** Delete a tag everywhere. */
export function useDeleteTag() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (tag: string) => deleteTag(tag),
    onSettled: () => invalidateAllTags(qc),
  });
}

let tempId = 0;

/** Create a task. The task shows at once under a temporary id; the server's task replaces it. */
export function useCreateTask(prKey: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: NewTaskInput) => createTask(prKey, input),
    onMutate: async (input) => {
      await qc.cancelQueries({ queryKey: queryKeys.pr(prKey) });
      const id = `tmp-${++tempId}`;
      const before = patchPr(qc, prKey, (d) => {
        const task: Task = {
          id,
          body: input.body,
          state: "open",
          author: { login: d.viewer, isBot: false, avatarUrl: null },
          createdAt: new Date().toISOString(),
          commentId: input.commentId,
        };
        return withTasks(d, [...d.tasks, task]);
      });
      return { before, id };
    },
    onError: (_e, _v, ctx) => restore(qc, prKey, ctx),
    onSuccess: (task, _v, ctx) => {
      patchPr(qc, prKey, (d) => withTasks(d, d.tasks.map((t) => (t.id === ctx?.id ? task : t))));
    },
    onSettled: () => void qc.invalidateQueries({ queryKey: queryKeys.pr(prKey) }),
  });
}

/** Resolve, reopen or reword a task. Optimistic, rolled back on error. */
export function useUpdateTask(prKey: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (v: { id: string; state?: EditTaskInput["state"]; body?: string }) => {
      const { id, ...input } = v;
      return updateTask(prKey, id, input);
    },
    onMutate: async (v) => {
      await qc.cancelQueries({ queryKey: queryKeys.pr(prKey) });
      const before = patchPr(qc, prKey, (d) =>
        withTasks(
          d,
          d.tasks.map((t) => {
            if (t.id !== v.id) return t;
            const next: Task = { ...t };
            if (v.state !== undefined) next.state = v.state;
            if (v.body !== undefined) next.body = v.body;
            return next;
          }),
        ),
      );
      return { before };
    },
    onError: (_e, _v, ctx) => restore(qc, prKey, ctx),
    onSuccess: (task) => {
      patchPr(qc, prKey, (d) => withTasks(d, d.tasks.map((t) => (t.id === task.id ? task : t))));
    },
    onSettled: () => void qc.invalidateQueries({ queryKey: queryKeys.pr(prKey) }),
  });
}

/** Delete a task. It leaves the list at once and comes back when the server refuses. */
export function useDeleteTask(prKey: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => deleteTask(prKey, id),
    onMutate: async (id) => {
      await qc.cancelQueries({ queryKey: queryKeys.pr(prKey) });
      const before = patchPr(qc, prKey, (d) =>
        withTasks(
          d,
          d.tasks.filter((t) => t.id !== id),
        ),
      );
      return { before };
    },
    onError: (_e, _v, ctx) => restore(qc, prKey, ctx),
    onSettled: () => void qc.invalidateQueries({ queryKey: queryKeys.pr(prKey) }),
  });
}
