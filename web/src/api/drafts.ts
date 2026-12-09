import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { Draft } from "../generated/Draft";
import type { MoveDraftsInput } from "../generated/MoveDraftsInput";
import type { MoveDraftsReply } from "../generated/MoveDraftsReply";
import type { NewDraftInput } from "../generated/NewDraftInput";
import { request } from "./client";

const base = (prKey: string) => `/api/prs/${encodeURIComponent(prKey)}/drafts`;

/** Local draft comments of a PR (state draft, posting or failed). Nothing here touches the forge. */
export const useDrafts = (prKey: string) =>
  useQuery({
    queryKey: ["drafts", prKey] as const,
    queryFn: () => request<Draft[]>("GET", base(prKey)),
  });

function useDraftMutation<V, R = unknown>(prKey: string, fn: (v: V) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => qc.invalidateQueries({ queryKey: ["drafts", prKey] }),
  });
}

export const useCreateDraft = (prKey: string) =>
  useDraftMutation<NewDraftInput, Draft>(prKey, (input) => request<Draft>("POST", base(prKey), input));

export const useUpdateDraft = (prKey: string) =>
  useDraftMutation<{ id: number; body: string }, Draft>(prKey, ({ id, body }) =>
    request<Draft>("PATCH", `${base(prKey)}/${id}`, { body }),
  );

export const useDeleteDraft = (prKey: string) =>
  useDraftMutation<number>(prKey, (id) => request<void>("DELETE", `${base(prKey)}/${id}`));

/** Move the stale drafts to the head the page shows, where their line still exists (decision 92). */
export const useMoveDrafts = (prKey: string) =>
  useDraftMutation<string, MoveDraftsReply>(prKey, (expectedHeadSha) =>
    request<MoveDraftsReply>("POST", `${base(prKey)}/move`, { expectedHeadSha } satisfies MoveDraftsInput),
  );

/** Delete the drafts written on an older commit than the head the page shows; the server refuses (409) if the head moved again. */
export const useDiscardStaleDrafts = (prKey: string) =>
  useDraftMutation<string>(prKey, (expectedHeadSha) =>
    request<void>("POST", `${base(prKey)}/discard-stale`, { expectedHeadSha } satisfies MoveDraftsInput),
  );

export const useDiscardDrafts = (prKey: string) =>
  useDraftMutation<void>(prKey, () => request<void>("DELETE", base(prKey)));
