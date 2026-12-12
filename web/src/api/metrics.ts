import { keepPreviousData, useQuery } from "@tanstack/react-query";
import type { MetricsReport } from "../generated/MetricsReport";
import { ApiError } from "./client";

export type MetricsDays = 7 | 30 | 90;
export const METRICS_PERIODS: ReadonlyArray<MetricsDays> = [7, 30, 90];
export type MetricsForge = "github" | "bitbucket";

export interface MetricsFilters {
  days: MetricsDays;
  forge?: MetricsForge;
  /** `host/owner/repo`. */
  repo?: string;
}

export const metricsKey = (f: MetricsFilters) => ["metrics", f.days, f.forge ?? "", f.repo ?? ""] as const;

export async function fetchMetrics(f: MetricsFilters): Promise<MetricsReport> {
  const q = new URLSearchParams();
  q.set("days", String(f.days));
  if (f.forge) q.set("forge", f.forge);
  if (f.repo) q.set("repo", f.repo);
  let res: Response;
  try {
    res = await fetch(`/api/metrics?${q}`, { credentials: "include", headers: { accept: "application/json" } });
  } catch (e) {
    throw new ApiError(0, e instanceof Error ? e.message : "Network error");
  }
  const text = await res.text();
  let body: unknown = text;
  try {
    body = text ? JSON.parse(text) : undefined;
  } catch {
    /* keep the raw text */
  }
  if (!res.ok) {
    const msg = body && typeof body === "object" && typeof (body as { error?: unknown }).error === "string"
      ? (body as { error: string }).error
      : `HTTP ${res.status}`;
    throw new ApiError(res.status, msg, body);
  }
  return body as MetricsReport;
}

/** The report for a period and filters. The previous report stays on screen while a new one loads (stale state). */
export const useMetrics = (f: MetricsFilters) =>
  useQuery({ queryKey: metricsKey(f), queryFn: () => fetchMetrics(f), placeholderData: keepPreviousData });
