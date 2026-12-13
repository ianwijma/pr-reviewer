import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useRef, useState } from "react";
import type { AcceptReply } from "../generated/AcceptReply";
import type { AiJobSummary } from "../generated/AiJobSummary";
import type { ChatDraftReply } from "../generated/ChatDraftReply";
import type { ChatList } from "../generated/ChatList";
import type { ChatSelection } from "../generated/ChatSelection";
import type { ChatSent } from "../generated/ChatSent";
import type { DismissReason } from "../generated/DismissReason";
import type { DraftTextStarted } from "../generated/DraftTextStarted";
import type { EngineId } from "../generated/EngineId";
import type { EnginesStatus } from "../generated/EnginesStatus";
import type { FindingItem } from "../generated/FindingItem";
import type { JobDetail } from "../generated/JobDetail";
import type { Origin } from "../generated/Origin";
import type { PrAiStatus } from "../generated/PrAiStatus";
import type { ReviewVerdict } from "../generated/ReviewVerdict";
import type { RunState } from "../generated/RunState";
import type { SecretHit } from "../generated/SecretHit";
import type { StartResult } from "../generated/StartResult";
import type { SummaryReply } from "../generated/SummaryReply";
import { request } from "./client";

/** Body of POST /api/ai/reviews. */
export interface StartReviewsBody {
  prKeys: string[];
  engine: EngineId;
  model?: string;
  origin: Origin;
  /** PRs reviewed at this head already that the user wants run again (decision 129). */
  rerun?: string[];
}

/** Body of POST /api/prs/:key/chat. */
export interface ChatBody {
  sessionId?: number;
  text: string;
  selection?: ChatSelection;
  findingId?: number;
  engine: EngineId;
  model?: string;
}

const enc = encodeURIComponent;
const prPath = (prKey: string) => `/api/prs/${enc(prKey)}`;

export const aiKeys = {
  engines: ["ai", "engines"] as const,
  jobs: ["ai", "jobs"] as const,
  jobList: (state?: RunState, pr?: string) => ["ai", "jobs", "list", state ?? null, pr ?? null] as const,
  job: (id: number) => ["ai", "jobs", "detail", id] as const,
  /** Under the jobs key: every job event refreshes it too. */
  prStatus: ["ai", "jobs", "pr-status"] as const,
  findings: (prKey: string) => ["ai", "findings", prKey] as const,
  summary: (prKey: string) => ["ai", "summary", prKey] as const,
  secrets: (prKey: string) => ["ai", "secrets", prKey] as const,
  chat: (prKey: string) => ["ai", "chat", prKey] as const,
};

/** Plain fetch functions, one per route. */
export const aiApi = {
  engines: () => request<EnginesStatus>("GET", "/api/ai/engines"),
  refreshEngines: () => request<EnginesStatus>("POST", "/api/ai/engines/refresh"),
  startReviews: (body: StartReviewsBody) => request<StartResult>("POST", "/api/ai/reviews", body),
  jobs: (state?: RunState, pr?: string) => {
    const q = new URLSearchParams();
    if (state) q.set("state", state);
    if (pr) q.set("pr", pr);
    const qs = q.toString();
    return request<AiJobSummary[]>("GET", `/api/ai/jobs${qs ? `?${qs}` : ""}`);
  },
  job: (id: number) => request<JobDetail>("GET", `/api/ai/jobs/${id}`),
  prStatus: () => request<PrAiStatus[]>("GET", "/api/ai/pr-status"),
  cancel: (id: number) => request<void>("POST", `/api/ai/jobs/${id}/cancel`),
  retry: (id: number) => request<AiJobSummary>("POST", `/api/ai/jobs/${id}/retry`),
  pause: (engine?: EngineId) => request<EnginesStatus>("POST", "/api/ai/queue/pause", engine ? { engine } : {}),
  resume: (engine?: EngineId) => request<EnginesStatus>("POST", "/api/ai/queue/resume", engine ? { engine } : {}),
  findings: (prKey: string) => request<FindingItem[]>("GET", `${prPath(prKey)}/findings`),
  accept: (id: number, body?: string) => request<AcceptReply>("POST", `/api/findings/${id}/accept`, body === undefined ? {} : { body }),
  dismiss: (id: number, reason: DismissReason, note?: string) =>
    request<FindingItem>("POST", `/api/findings/${id}/dismiss`, note ? { reason, note } : { reason }),
  reopen: (id: number) => request<FindingItem>("POST", `/api/findings/${id}/reopen`, {}),
  /** Starts the draft-text run for the submit dialog's summary (M6). The text arrives in the run's `summary`. */
  draftReviewText: (prKey: string, verdict: ReviewVerdict) =>
    request<DraftTextStarted>("POST", `${prPath(prKey)}/review-draft/ai`, { verdict }),
  summary: (prKey: string) => request<SummaryReply>("GET", `${prPath(prKey)}/summary`),
  secrets: (prKey: string) => request<SecretHit[]>("GET", `${prPath(prKey)}/secrets`),
  chat: (prKey: string) => request<ChatList>("GET", `${prPath(prKey)}/chat`),
  sendChat: (prKey: string, body: ChatBody) => request<ChatSent>("POST", `${prPath(prKey)}/chat`, body),
  deleteChat: (sessionId: number) => request<void>("DELETE", `/api/chat/${sessionId}`),
  messageToDraft: (messageId: number, selection?: ChatSelection) =>
    request<ChatDraftReply>("POST", `/api/chat/messages/${messageId}/draft`, selection ? { selection } : {}),
};

// ---- engines ----

/** Detect, models, pause state and the runs-today count. Pushed fresh by the `aiEngines` event. */
export const useEngines = (enabled = true) =>
  useQuery({ queryKey: aiKeys.engines, queryFn: aiApi.engines, enabled, staleTime: 30_000 });

/** Re-detect now; the answer replaces the cache. */
export function useRefreshEngines() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: aiApi.refreshEngines,
    onSuccess: (data) => qc.setQueryData(aiKeys.engines, data),
  });
}

/** The "Checking…" state stays visible at least this long, so a fast answer is still seen. */
export const RECHECK_MIN_PENDING_MS = 400;

/**
 * Re-check with feedback: `busy` is true while the check runs and for at least `RECHECK_MIN_PENDING_MS`.
 * `result` (the answer) and `error` (its message) stay until the next check starts, and are null while `busy`.
 */
export function useEnginesRecheck() {
  const m = useRefreshEngines();
  const [busy, setBusy] = useState(false);
  const running = useRef(0);
  const { mutateAsync } = m;
  const run = useCallback(() => {
    running.current += 1;
    setBusy(true);
    const wait = new Promise<void>((r) => setTimeout(r, RECHECK_MIN_PENDING_MS));
    void Promise.all([mutateAsync().catch(() => undefined), wait]).then(() => {
      running.current -= 1;
      if (running.current === 0) setBusy(false);
    });
  }, [mutateAsync]);
  return {
    run,
    busy,
    result: !busy && m.isSuccess ? m.data : null,
    error: !busy && m.isError ? m.error.message : null,
  };
}

// ---- reviews and jobs ----

export function useStartReviews() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: StartReviewsBody) => aiApi.startReviews(body),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: aiKeys.jobs });
      void qc.invalidateQueries({ queryKey: aiKeys.engines });
    },
  });
}

export const useJobs = (state?: RunState, pr?: string) =>
  useQuery({ queryKey: aiKeys.jobList(state, pr), queryFn: () => aiApi.jobs(state, pr) });

export const useJob = (id: number | null) =>
  useQuery({ queryKey: aiKeys.job(id ?? -1), queryFn: () => aiApi.job(id as number), enabled: id !== null });

/** Latest AI review state of every PR, by PR key (inbox AI column, PR header chip). */
export function usePrAiStatus() {
  const q = useQuery({ queryKey: aiKeys.prStatus, queryFn: aiApi.prStatus });
  const byKey = new Map((Array.isArray(q.data) ? q.data : []).map((s) => [s.prKey, s]));
  return { byKey, status: (prKey: string) => byKey.get(prKey) };
}

function useJobsChanged() {
  const qc = useQueryClient();
  return () => {
    void qc.invalidateQueries({ queryKey: aiKeys.jobs });
    void qc.invalidateQueries({ queryKey: aiKeys.engines });
  };
}

/** "Draft with AI" in the submit dialog: queues the run; follow it with `useJob(runId)`. */
export function useDraftReviewText(prKey: string) {
  const changed = useJobsChanged();
  return useMutation({
    mutationFn: (verdict: ReviewVerdict) => aiApi.draftReviewText(prKey, verdict),
    onSuccess: changed,
  });
}

export function useCancelJob() {
  const changed = useJobsChanged();
  return useMutation({ mutationFn: (id: number) => aiApi.cancel(id), onSuccess: changed });
}

export function useRetryJob() {
  const changed = useJobsChanged();
  return useMutation({ mutationFn: (id: number) => aiApi.retry(id), onSuccess: changed });
}

/** Pause the whole queue, or one engine. The answer is the fresh engines status. */
export function usePauseQueue() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (engine?: EngineId) => aiApi.pause(engine),
    onSuccess: (data) => qc.setQueryData(aiKeys.engines, data),
  });
}

export function useResumeQueue() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (engine?: EngineId) => aiApi.resume(engine),
    onSuccess: (data) => qc.setQueryData(aiKeys.engines, data),
  });
}

// ---- findings, summary, secrets ----

export const useFindings = (prKey: string, enabled = true) =>
  useQuery({ queryKey: aiKeys.findings(prKey), queryFn: () => aiApi.findings(prKey), enabled });

export const useReviewSummary = (prKey: string, enabled = true) =>
  useQuery({ queryKey: aiKeys.summary(prKey), queryFn: () => aiApi.summary(prKey), enabled });

export const useSecrets = (prKey: string, enabled = true) =>
  useQuery({ queryKey: aiKeys.secrets(prKey), queryFn: () => aiApi.secrets(prKey), enabled, staleTime: 5 * 60_000 });

/** A finding change also changes the drafts (accept) and the findings list. */
function useFindingsChanged(prKey: string) {
  const qc = useQueryClient();
  return () => {
    void qc.invalidateQueries({ queryKey: aiKeys.findings(prKey) });
    void qc.invalidateQueries({ queryKey: aiKeys.prStatus });
    void qc.invalidateQueries({ queryKey: ["drafts", prKey] });
  };
}

/** Accept a finding into a draft comment; `body` replaces the default text. */
export function useAcceptFinding(prKey: string) {
  const changed = useFindingsChanged(prKey);
  return useMutation({ mutationFn: (v: { id: number; body?: string }) => aiApi.accept(v.id, v.body), onSuccess: changed });
}

export function useDismissFinding(prKey: string) {
  const changed = useFindingsChanged(prKey);
  return useMutation({
    mutationFn: (v: { id: number; reason: DismissReason; note?: string }) => aiApi.dismiss(v.id, v.reason, v.note),
    onSuccess: changed,
  });
}

export function useReopenFinding(prKey: string) {
  const changed = useFindingsChanged(prKey);
  return useMutation({ mutationFn: (id: number) => aiApi.reopen(id), onSuccess: changed });
}

// ---- chat ----

export const useChat = (prKey: string, enabled = true) =>
  useQuery({ queryKey: aiKeys.chat(prKey), queryFn: () => aiApi.chat(prKey), enabled });

export function useSendChat(prKey: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: ChatBody) => aiApi.sendChat(prKey, body),
    onSuccess: () => void qc.invalidateQueries({ queryKey: aiKeys.chat(prKey) }),
  });
}

export function useDeleteChat(prKey: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (sessionId: number) => aiApi.deleteChat(sessionId),
    onSuccess: () => void qc.invalidateQueries({ queryKey: aiKeys.chat(prKey) }),
  });
}

/** Turn an AI message into a draft: a line draft on the selection, else part of the review summary draft. */
export function useChatToDraft(prKey: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (v: { messageId: number; selection?: ChatSelection }) => aiApi.messageToDraft(v.messageId, v.selection),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: ["drafts", prKey] });
      void qc.invalidateQueries({ queryKey: ["reviewDraft", prKey] });
    },
  });
}
