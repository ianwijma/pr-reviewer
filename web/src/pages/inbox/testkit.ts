import type { PrSummary } from "../../generated/PrSummary";
import type { Section } from "../../generated/Section";

export const NOW = Date.parse("2026-12-08T12:00:00Z");
const ago = (ms: number) => new Date(NOW - ms).toISOString();
export const HOUR = 3_600_000;
export const DAY_MS = 86_400_000;

/** A PR summary with sensible defaults; override what the test cares about. */
export function makePr(n: number, over: Partial<PrSummary> & { section?: Section } = {}): PrSummary {
  const { section, ...rest } = over;
  const repo = rest.repo ?? "acme/web";
  const [owner, name] = repo.split("/") as [string, string];
  return {
    prKey: `github:github.com:${owner}:${name}:${n}`,
    ref: { forge: "github", host: "github.com", owner, repo: name, number: n },
    id: `node${n}`,
    url: `https://github.com/${repo}/pull/${n}`,
    repo,
    title: `PR number ${n}`,
    author: { login: "octo", isBot: false, avatarUrl: null },
    state: "open",
    draft: false,
    createdAt: ago(2 * DAY_MS),
    updatedAt: ago(HOUR),
    headSha: `sha${n}`,
    baseSha: "base",
    additions: 10,
    deletions: 5,
    filesCount: 2,
    commentsCount: 3,
    ciState: "success",
    reviewDecision: "none",
    myState: "new",
    labels: [],
    sections: [section ?? "reviewRequested"],
    watchedBy: [],
    localTags: [],
    externalContributor: false,
    ...rest,
  };
}
