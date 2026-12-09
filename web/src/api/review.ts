import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { DismissInput } from "../generated/DismissInput";
import type { MergeOptionsReply } from "../generated/MergeOptionsReply";
import type { MergeRequest } from "../generated/MergeRequest";
import type { PrStateAction } from "../generated/PrStateAction";
import type { ReviewDraft } from "../generated/ReviewDraft";
import type { ReviewDraftInput } from "../generated/ReviewDraftInput";
import type { SubmitResult } from "../generated/SubmitResult";
import type { SubmitReviewRequest } from "../generated/SubmitReviewRequest";
import type { WithdrawInput } from "../generated/WithdrawInput";
import type { WriteOk } from "../generated/WriteOk";
import { request } from "./client";
import { queryKeys } from "./hooks";

const pr = (prKey: string) => `/api/prs/${encodeURIComponent(prKey)}`;

export const reviewDraftKey = (prKey: string) => ["reviewDraft", prKey] as const;
export const mergeOptionsKey = (prKey: string) => ["mergeOptions", prKey] as const;

/** The batched review text and verdict (not on the forge until the user submits). */
export const useReviewDraft = (prKey: string, enabled = true) =>
  useQuery({
    queryKey: reviewDraftKey(prKey),
    queryFn: () => request<ReviewDraft>("GET", `${pr(prKey)}/review-draft`),
    enabled,
    staleTime: Infinity,
  });

/** PUT review-draft. The caller debounces; the cache is updated from the answer, no refetch. */
export function useSaveReviewDraft(prKey: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: ReviewDraftInput) => request<ReviewDraft>("PUT", `${pr(prKey)}/review-draft`, input),
    onSuccess: (saved) => qc.setQueryData(reviewDraftKey(prKey), saved),
  });
}

/** Everything a write can change: the PR (threads, reviews, state) and the local drafts. */
function useRefresh(prKey: string) {
  const qc = useQueryClient();
  return () => {
    void qc.invalidateQueries({ queryKey: queryKeys.pr(prKey) });
    void qc.invalidateQueries({ queryKey: ["drafts", prKey] });
    void qc.invalidateQueries({ queryKey: reviewDraftKey(prKey) });
    void qc.invalidateQueries({ queryKey: mergeOptionsKey(prKey) });
  };
}

/**
 * POST review. The forge refusing the review is a 200 with `ok: false` and per-draft items, so
 * `mutate` resolves; only transport and validation errors reject. Never retried automatically.
 */
export function useSubmitReview(prKey: string) {
  const refresh = useRefresh(prKey);
  return useMutation({
    mutationFn: (body: SubmitReviewRequest) => request<SubmitResult>("POST", `${pr(prKey)}/review`, body),
    retry: false,
    onSettled: refresh,
  });
}

/** Merge options and blockers; read only. Fetched fresh every time the dialog opens. */
export const useMergeOptions = (prKey: string, enabled: boolean) =>
  useQuery({
    queryKey: mergeOptionsKey(prKey),
    queryFn: () => request<MergeOptionsReply>("GET", `${pr(prKey)}/merge-options`),
    enabled,
    staleTime: 0,
    gcTime: 0,
    retry: false,
  });

export function useMerge(prKey: string) {
  const refresh = useRefresh(prKey);
  return useMutation({
    mutationFn: (body: MergeRequest) => request<WriteOk>("POST", `${pr(prKey)}/merge`, body),
    retry: false,
    onSettled: refresh,
  });
}

/** Withdraw the viewer's approval or change request by dismissing that review (decision 93). */
export function useDismissReview(prKey: string) {
  const refresh = useRefresh(prKey);
  return useMutation({
    mutationFn: ({ reviewId, message }: { reviewId: string; message: string }) =>
      request<WriteOk>("POST", `${pr(prKey)}/reviews/${encodeURIComponent(reviewId)}/dismiss`, {
        message,
      } satisfies DismissInput),
    retry: false,
    onSettled: refresh,
  });
}

/** Withdraw my approval or change request as its own call (forges without an atomic review). 409 `notWithdrawable` when my state moved. */
export function useWithdrawVerdict(prKey: string) {
  const refresh = useRefresh(prKey);
  return useMutation({
    mutationFn: (verdict: WithdrawInput["verdict"]) =>
      request<WriteOk>("POST", `${pr(prKey)}/withdraw`, { verdict } satisfies WithdrawInput),
    retry: false,
    onSettled: refresh,
  });
}

export function useSetPrState(prKey: string) {
  const refresh = useRefresh(prKey);
  return useMutation({
    mutationFn: (action: PrStateAction) => request<WriteOk>("POST", `${pr(prKey)}/state`, { action }),
    retry: false,
    onSettled: refresh,
  });
}
