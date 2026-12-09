import { useQuery } from "@tanstack/react-query";
import type { AuditAction } from "../generated/AuditAction";
import type { AuditPageReply } from "../generated/AuditPageReply";
import type { AuditResult } from "../generated/AuditResult";
import { ApiError } from "./client";

export interface AuditFilters {
  action?: AuditAction;
  result?: AuditResult;
  bulkId?: string;
}

export const AUDIT_LIMIT = 200;

export const auditKey = (f: AuditFilters) => ["audit", f.action ?? "", f.result ?? "", f.bulkId ?? ""] as const;

export async function fetchAudit(f: AuditFilters, limit = AUDIT_LIMIT): Promise<AuditPageReply> {
  const q = new URLSearchParams();
  if (f.action) q.set("action", f.action);
  if (f.result) q.set("result", f.result);
  if (f.bulkId) q.set("bulk_id", f.bulkId);
  q.set("limit", String(limit));
  let res: Response;
  try {
    res = await fetch(`/api/audit?${q}`, { credentials: "include", headers: { accept: "application/json" } });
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
  return body as AuditPageReply;
}

/** The newest entries matching the filters. Refetched on the SSE `prChanged` event (see events.tsx). */
export const useAudit = (f: AuditFilters) => useQuery({ queryKey: auditKey(f), queryFn: () => fetchAudit(f) });
