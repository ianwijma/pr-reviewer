import type { AiJobSummary } from "../../generated/AiJobSummary";
import type { EnginesStatus } from "../../generated/EnginesStatus";
import type { JobDetail } from "../../generated/JobDetail";
import type { PrAiStatus } from "../../generated/PrAiStatus";
import type { PrSummary } from "../../generated/PrSummary";
import type { SecretHit } from "../../generated/SecretHit";
import type { StartResult } from "../../generated/StartResult";
import { emptyInbox } from "../../test/harness";
import type { AiServerOpts } from "../../test/aiHarness";

/** Test data and fake routes shared by the confirm dialog and jobs panel tests. */
export interface AiFixture {
  prs?: PrSummary[];
  jobs?: AiJobSummary[];
  prStatus?: PrAiStatus[];
  details?: Record<number, Partial<JobDetail>>;
  secrets?: Record<string, SecretHit[]>;
  start?: StartResult;
  engines?: EnginesStatus;
}

export const job = (id: number, over: Partial<AiJobSummary> = {}): AiJobSummary => ({
  id,
  prKey: "github:github.com:acme:web:1",
  headSha: "sha1",
  engine: "claude-code",
  model: "sonnet",
  kind: "review",
  priority: 3,
  state: "done",
  queuedAt: "2026-12-10T10:00:00Z",
  startedAt: "2026-12-10T10:00:01Z",
  finishedAt: "2026-12-10T10:02:15Z",
  usage: { inputTokens: 30_000, outputTokens: 8_200, costUsd: 0.41 },
  mode: "api",
  ...over,
});

export function aiExtra(f: AiFixture): NonNullable<AiServerOpts["extra"]> {
  return (method, path) => {
    if (method === "GET" && path === "/api/inbox") return { ...emptyInbox, prs: f.prs ?? [] };
    if (method === "GET" && path === "/api/ai/jobs") return f.jobs ?? [];
    if (method === "GET" && path === "/api/ai/pr-status") return f.prStatus ?? [];
    const detail = path.match(/^\/api\/ai\/jobs\/(\d+)$/);
    if (method === "GET" && detail) {
      const id = Number(detail[1]);
      const j = (f.jobs ?? []).find((x) => x.id === id) ?? job(id);
      return { run: { ...j }, maskedSecrets: 0, droppedFindings: null, log: [], ...f.details?.[id] } satisfies JobDetail;
    }
    const secrets = path.match(/^\/api\/prs\/(.+)\/secrets$/);
    if (method === "GET" && secrets) return f.secrets?.[decodeURIComponent(secrets[1]!)] ?? [];
    if (method === "POST" && path === "/api/ai/reviews") return f.start ?? { queued: [], skipped: [] };
    if (method === "POST" && /^\/api\/ai\/jobs\/\d+\/(cancel|retry)$/.test(path)) return {};
    if (method === "POST" && path === "/api/ai/queue/pause" && f.engines) return { ...f.engines, pausedAll: true };
    if (method === "POST" && path === "/api/ai/queue/resume" && f.engines) return { ...f.engines, pausedAll: false };
    return undefined;
  };
}
