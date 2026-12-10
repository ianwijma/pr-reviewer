import { ENGINE_LABEL } from "../../api/aiChoice";
import type { AiJobSummary } from "../../generated/AiJobSummary";
import type { ErrorKind } from "../../generated/ErrorKind";
import type { Forge } from "../../generated/Forge";
import type { PrSummary } from "../../generated/PrSummary";
import type { RunKind } from "../../generated/RunKind";
import type { RunState } from "../../generated/RunState";

export const KIND_LABEL: Record<RunKind, string> = { review: "Review", chat: "Chat" };

export const STATE_LABEL: Record<RunState, string> = {
  queued: "Queued",
  running: "Running",
  done: "Done",
  failed: "Failed",
  cancelled: "Cancelled",
};

/** Chip tone per state, as the mockup: running is AI colour, done ok, failed bad, the rest outline. */
export const STATE_TONE: Record<RunState, string> = {
  queued: "outline",
  running: "ai",
  done: "low",
  failed: "high",
  cancelled: "outline",
};

export const ERROR_TITLE: Record<ErrorKind, string> = {
  limit: "The engine hit its usage limit",
  auth: "The engine is not logged in",
  missing: "The engine is not installed",
  timeout: "The run took too long",
  invalid_output: "The engine returned output prr could not use",
  process: "The engine stopped unexpectedly",
  cancelled: "Cancelled",
  restarted: "prr restarted",
};

export const engineModel = (j: Pick<AiJobSummary, "engine" | "model">) => `${ENGINE_LABEL[j.engine]} · ${j.model ?? "default"}`;

/** "2m 14s". */
export function duration(startedAt: string | undefined, finishedAt: string | undefined, now: number): string | null {
  if (!startedAt) return null;
  const start = Date.parse(startedAt);
  const end = finishedAt ? Date.parse(finishedAt) : now;
  if (Number.isNaN(start) || Number.isNaN(end)) return null;
  const s = Math.max(0, Math.round((end - start) / 1000));
  return `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, "0")}s`;
}

/** Input plus output tokens, "38.2k"; null when the engine reported none. */
export function tokens(j: Pick<AiJobSummary, "usage">): string | null {
  const n = (j.usage.inputTokens ?? 0) + (j.usage.outputTokens ?? 0);
  if (n <= 0) return null;
  return n < 1000 ? String(n) : `${(n / 1000).toFixed(1)}k`;
}

export const cost = (j: Pick<AiJobSummary, "usage">): string | null => (j.usage.costUsd === undefined ? null : `$${j.usage.costUsd.toFixed(2)}`);

export interface PrLabel {
  forge: Forge;
  ref: string;
  title: string;
}

/** Label of a job's PR: from the inbox when known, else read from the key (`forge:host:owner:repo:number`). */
export function prLabel(prKey: string, pr: PrSummary | undefined): PrLabel {
  if (pr) return { forge: pr.ref.forge, ref: `${pr.repo} #${pr.ref.number}`, title: pr.title };
  const p = prKey.split(":");
  const forge: Forge = p[0] === "bitbucket" ? "bitbucket" : "github";
  const n = p[p.length - 1];
  return p.length >= 5 ? { forge, ref: `${p[2]}/${p[3]} #${n}`, title: "" } : { forge, ref: prKey, title: "" };
}

/** Queue position (1-based) of each queued job: priority first, then the order they were queued. */
export function queuePositions(jobs: AiJobSummary[]): Map<number, number> {
  const queued = jobs
    .filter((j) => j.state === "queued")
    .sort((a, b) => a.priority - b.priority || Date.parse(a.queuedAt) - Date.parse(b.queuedAt) || a.id - b.id);
  return new Map(queued.map((j, i) => [j.id, i + 1]));
}
