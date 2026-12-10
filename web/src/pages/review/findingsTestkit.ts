import type { FindingItem } from "../../generated/FindingItem";

export const KEY = "github:o/r#1";

/** A finding as the API returns it; override what the test cares about. */
export const finding = (over: Partial<FindingItem> = {}): FindingItem => ({
  outdated: false,
  id: 1,
  runId: 1,
  prKey: KEY,
  path: "a.ts",
  side: "right",
  anchor: "line",
  startLine: 10,
  endLine: 12,
  severity: "high",
  category: "security",
  title: "Title",
  body: "Body text",
  evidence: "evidence",
  confidence: 0.8,
  inDiff: true,
  status: "open",
  createdAt: "2026-12-10T10:00:00Z",
  updatedAt: "2026-12-10T10:00:00Z",
  runEngine: "claude-code",
  runHeadSha: "abc",
  ...over,
});
