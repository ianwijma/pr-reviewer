import { useMutation, useQueryClient } from "@tanstack/react-query";
import { queryKeys } from "../api/hooks";
import { forgeOfKey, setPrTags, tagsKey, recount } from "../api/tagsTasks";
import type { InboxResponse } from "../generated/InboxResponse";
import type { PrDetail } from "../generated/PrDetail";
import type { TagsReply } from "../generated/TagsReply";

/** One PR whose tag list changes: the list it had and the list it gets. */
export interface TagChange {
  prKey: string;
  prev: string[];
  next: string[];
}

/**
 * Set the tags of one or many PRs at once (the popover has no Save button). The inbox rows, the open
 * PR details and the tag counts change at once; an error puts them back, then everything refetches.
 */
export function useSetTags() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async (changes: TagChange[]) => {
      await Promise.all(changes.map((c) => setPrTags(c.prKey, c.next)));
    },
    onMutate: async (changes) => {
      await qc.cancelQueries({ queryKey: queryKeys.inbox });
      await qc.cancelQueries({ queryKey: tagsKey });
      const byKey = new Map(changes.map((c) => [c.prKey, c.next]));
      const inboxBefore = qc.getQueriesData<InboxResponse>({ queryKey: queryKeys.inbox });
      qc.setQueriesData<InboxResponse>({ queryKey: queryKeys.inbox }, (old) =>
        old ? { ...old, prs: old.prs.map((p) => (byKey.has(p.prKey) ? { ...p, localTags: byKey.get(p.prKey) ?? p.localTags } : p)) } : old,
      );
      const details = changes.map((c) => [c.prKey, qc.getQueryData<PrDetail>(queryKeys.pr(c.prKey))] as const);
      for (const [key, d] of details) if (d) qc.setQueryData<PrDetail>(queryKeys.pr(key), { ...d, localTags: byKey.get(key) ?? d.localTags });
      const tagsBefore = qc.getQueryData<TagsReply>(tagsKey);
      if (tagsBefore?.tags) {
        let tags = tagsBefore.tags;
        for (const c of changes) tags = recount(tags, c.prev, c.next, forgeOfKey(c.prKey));
        qc.setQueryData<TagsReply>(tagsKey, { tags });
      }
      return { inboxBefore, details, tagsBefore };
    },
    onError: (_e, _changes, ctx) => {
      if (!ctx) return;
      for (const [key, data] of ctx.inboxBefore) qc.setQueryData(key, data);
      for (const [key, d] of ctx.details) if (d) qc.setQueryData(queryKeys.pr(key), d);
      if (ctx.tagsBefore) qc.setQueryData(tagsKey, ctx.tagsBefore);
    },
    onSettled: (_d, _e, changes) => {
      void qc.invalidateQueries({ queryKey: tagsKey });
      void qc.invalidateQueries({ queryKey: queryKeys.inbox });
      for (const c of changes) void qc.invalidateQueries({ queryKey: queryKeys.pr(c.prKey) });
    },
  });
}
