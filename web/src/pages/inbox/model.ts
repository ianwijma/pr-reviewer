import type { AccountView } from "../../generated/AccountView";
import type { CiState } from "../../generated/CiState";
import type { Forge } from "../../generated/Forge";
import type { InboxSort } from "../../generated/InboxSort";
import type { LocalUpdate } from "../../generated/LocalUpdate";
import type { PrSummary } from "../../generated/PrSummary";
import type { RiskTier } from "../../generated/RiskTier";
import type { Section } from "../../generated/Section";

/** Sidebar order; keys `1`-`7` jump to the same index (decision 71). */
export const SECTIONS: ReadonlyArray<{ id: Section; label: string }> = [
  { id: "reviewRequested", label: "Review requested" },
  { id: "changesSinceReview", label: "Changes since my review" },
  { id: "mine", label: "Mine" },
  { id: "watched", label: "Watched" },
  { id: "watchedAuthor", label: "People" },
  { id: "done", label: "Done" },
  { id: "snoozed", label: "Snoozed" },
];

const SEARCH_LABEL: Record<string, string> = {
  reviewRequested: "Review requested",
  authored: "Mine",
  reviewedBy: "Reviewed by me",
  watched: "Watched repos",
  people: "People",
};

/** "The Review requested and Watched repos searches were" for InboxResponse.truncated. */
export function truncatedNames(names: ReadonlyArray<string>): string {
  const labels = names.map((n) => SEARCH_LABEL[n] ?? n);
  const list = labels.length > 1 ? `${labels.slice(0, -1).join(", ")} and ${labels[labels.length - 1]}` : (labels[0] ?? "");
  return labels.length > 1 ? `The ${list} searches were` : `The ${list} search was`;
}

export const SORTS: ReadonlyArray<{ id: InboxSort; label: string }> = [
  { id: "risk", label: "Risk + age" },
  { id: "newestActivity", label: "Updated" },
  { id: "oldest", label: "Oldest waiting" },
  { id: "size", label: "Size" },
  { id: "repo", label: "Repo" },
];

export type SizeBucket = "S" | "M" | "L" | "XL";
export type AgeBucket = "day" | "week" | "older";
export type Tri = "any" | "only" | "hide";

export interface Filters {
  forge: Forge | null;
  repo: string | null;
  author: string | null;
  bot: Tri;
  size: SizeBucket | null;
  ci: CiState | null;
  draft: Tri;
  age: AgeBucket | null;
  /** Risk tier of the PR; PRs without a score never match a chosen tier. */
  risk: RiskTier | null;
  /** Local tags (multi-select, matches any, case-insensitive). */
  tags: string[];
  /** The "No tag" entry of the Tag filter: PRs without any local tag. */
  noTag: boolean;
  search: string;
}

export const NO_FILTERS: Filters = {
  forge: null,
  repo: null,
  author: null,
  bot: "any",
  size: null,
  ci: null,
  draft: "any",
  age: null,
  risk: null,
  tags: [],
  noTag: false,
  search: "",
};

const DAY = 86_400_000;

export const linesChanged = (pr: PrSummary): number => pr.additions + pr.deletions;

/** S < 50, M < 250, L < 1000, XL otherwise (lines changed). */
export function sizeBucket(pr: PrSummary): SizeBucket {
  const n = linesChanged(pr);
  if (n < 50) return "S";
  if (n < 250) return "M";
  if (n < 1000) return "L";
  return "XL";
}

/** < 1 day, < 1 week, older; measured from creation. */
export function ageBucket(pr: PrSummary, now: number): AgeBucket {
  const age = now - Date.parse(pr.createdAt);
  if (age < DAY) return "day";
  if (age < 7 * DAY) return "week";
  return "older";
}

export function filtersActive(f: Filters): boolean {
  return (Object.keys(NO_FILTERS) as Array<keyof Filters>).some((k) => (k === "tags" ? f.tags.length > 0 : f[k] !== NO_FILTERS[k]));
}

/** The Tag filter: with tags and/or "No tag" selected a PR must match any of them; none selected keeps every PR. */
export function matchesTags(pr: PrSummary, f: Pick<Filters, "tags" | "noTag">): boolean {
  if (f.tags.length === 0 && !f.noTag) return true;
  if (f.noTag && pr.localTags.length === 0) return true;
  const wanted = f.tags.map((t) => t.toLowerCase());
  return pr.localTags.some((t) => wanted.includes(t.toLowerCase()));
}

/**
 * A tag was renamed (`to` = the new name) or deleted (`to` = null) on all PRs: the Tag filter follows it, so the
 * list does not go empty on a name that no longer exists. Returns the same object when the filter does not name it.
 */
export function renameInTagFilter<F extends Pick<Filters, "tags">>(f: F, from: string, to: string | null): F {
  const hit = (t: string) => t.toLowerCase() === from.toLowerCase();
  if (!f.tags.some(hit)) return f;
  const next: string[] = [];
  for (const t of f.tags) {
    const name = hit(t) ? to : t;
    if (name !== null && !next.some((n) => n.toLowerCase() === name.toLowerCase())) next.push(name);
  }
  return { ...f, tags: next };
}

/** Tags on the given PRs with how many PRs carry each (spelling of the first PR that has it), sorted by name. */
export function tagCounts(prs: ReadonlyArray<PrSummary>): { tags: Array<{ tag: string; count: number }>; none: number } {
  const map = new Map<string, { tag: string; count: number }>();
  let none = 0;
  for (const pr of prs) {
    if (pr.localTags.length === 0) none += 1;
    for (const tag of new Set(pr.localTags.map((t) => t.toLowerCase()))) {
      const spelled = pr.localTags.find((t) => t.toLowerCase() === tag) ?? tag;
      const hit = map.get(tag);
      if (hit) hit.count += 1;
      else map.set(tag, { tag: spelled, count: 1 });
    }
  }
  return { tags: [...map.values()].sort((a, b) => a.tag.localeCompare(b.tag)), none };
}

function matchesSearch(pr: PrSummary, query: string): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  const hay = `${pr.title} ${pr.repo} ${pr.author.login} #${pr.ref.number} ${pr.repo}#${pr.ref.number}`.toLowerCase();
  return q.split(/\s+/).every((word) => hay.includes(word));
}

const triOk = (mode: Tri, value: boolean) => mode === "any" || (mode === "only" ? value : !value);

/** Filters and search only; the section is chosen separately (`inSection`). */
export function filterPrs(prs: ReadonlyArray<PrSummary>, f: Filters, now: number): PrSummary[] {
  return prs.filter(
    (pr) =>
      (f.forge === null || pr.ref.forge === f.forge) &&
      (f.repo === null || pr.repo === f.repo) &&
      (f.author === null || pr.author.login === f.author) &&
      triOk(f.bot, pr.author.isBot) &&
      (f.size === null || sizeBucket(pr) === f.size) &&
      (f.ci === null || pr.ciState === f.ci) &&
      triOk(f.draft, pr.draft) &&
      (f.age === null || ageBucket(pr, now) === f.age) &&
      (f.risk === null || pr.risk?.tier === f.risk) &&
      matchesTags(pr, f) &&
      matchesSearch(pr, f.search),
  );
}

export const inSection = (prs: ReadonlyArray<PrSummary>, section: Section): PrSummary[] =>
  prs.filter((pr) => pr.sections.includes(section));

const time = (iso: string) => {
  const t = Date.parse(iso);
  return Number.isNaN(t) ? 0 : t;
};

/**
 * Risk + age (default): score desc (unknown last), then createdAt asc, then updatedAt desc. Updated: updatedAt desc.
 * Oldest waiting: createdAt asc. Size: lines desc. Repo: name asc, then newest.
 */
export function sortPrs(prs: ReadonlyArray<PrSummary>, sort: InboxSort): PrSummary[] {
  const newest = (a: PrSummary, b: PrSummary) => time(b.updatedAt) - time(a.updatedAt);
  const oldest = (a: PrSummary, b: PrSummary) => time(a.createdAt) - time(b.createdAt);
  const cmp: Record<InboxSort, (a: PrSummary, b: PrSummary) => number> = {
    risk: (a, b) => (b.risk?.score ?? -1) - (a.risk?.score ?? -1) || oldest(a, b),
    newestActivity: newest,
    oldest,
    size: (a, b) => linesChanged(b) - linesChanged(a),
    repo: (a, b) => a.repo.localeCompare(b.repo) || newest(a, b),
  };
  const by = cmp[sort] ?? newest;
  return [...prs].sort((a, b) => by(a, b) || newest(a, b) || a.prKey.localeCompare(b.prKey));
}

/** Risk chip data: tone class and short label (`—` when the PR has no score). */
export const RISK_CHIP: Record<RiskTier, { cls: "low" | "med" | "high"; short: string; long: string }> = {
  low: { cls: "low", short: "Low", long: "Low" },
  medium: { cls: "med", short: "Med", long: "Medium" },
  high: { cls: "high", short: "High", long: "High" },
};

/** Tooltip of a risk chip: the reasons joined by ", " (plus a note when the file list was not loaded). */
export function riskTitle(risk: PrSummary["risk"]): string {
  if (!risk) return "Risk not known yet";
  const text = risk.reasons.length > 0 ? risk.reasons.map((r) => r.label).join(", ") : "No risk factors";
  return risk.pathsKnown ? text : `${text}. Files not loaded yet`;
}

/** The PR `Space` opens: first in the list not reviewed at its current head, not a draft, not mine (decision 146). */
export function nextReviewable(
  prs: ReadonlyArray<PrSummary>,
  accounts: ReadonlyArray<Pick<AccountView, "forge" | "host" | "login">>,
): PrSummary | undefined {
  // Mine = the author is the signed-in login of that PR's forge account. The "mine" section
  // is not used: a done or snoozed PR leaves it.
  const mine = (p: PrSummary) =>
    accounts.some((a) => a.forge === p.ref.forge && a.host === p.ref.host && a.login === p.author.login);
  return prs.find((p) => p.myState !== "reviewed" && !p.draft && !mine(p));
}

export function sectionCounts(prs: ReadonlyArray<PrSummary>): Record<Section, number> {
  const out = Object.fromEntries(SECTIONS.map((s) => [s.id, 0])) as Record<Section, number>;
  for (const pr of prs) for (const s of new Set(pr.sections)) out[s] += 1;
  return out;
}

/**
 * The section to open on when the user has not picked one: Review requested, unless it is empty,
 * then the first non-empty one in sidebar order. Done and Snoozed are skipped (they hold PRs the
 * user put away). Null means keep Review requested.
 */
export function pickInitialSection(counts: Record<Section, number>): Section | null {
  if (counts.reviewRequested > 0) return null;
  const hit = SECTIONS.find((s) => s.id !== "done" && s.id !== "snoozed" && counts[s.id] > 0);
  return hit ? hit.id : null;
}

/** Open PR counts per `owner/name`, over the PRs given (callers pass the active section). */
export function repoCounts(prs: ReadonlyArray<PrSummary>): Array<{ repo: string; count: number; forge: Forge }> {
  const map = new Map<string, { count: number; forge: Forge }>();
  for (const pr of prs) {
    const key = `${pr.ref.forge}:${pr.repo}`;
    map.set(key, { count: (map.get(key)?.count ?? 0) + 1, forge: pr.ref.forge });
  }
  return [...map.entries()]
    .map(([key, v]) => ({ repo: key.slice(key.indexOf(":") + 1), ...v }))
    .sort((a, b) => a.repo.localeCompare(b.repo));
}

export function authorOptions(prs: ReadonlyArray<PrSummary>): string[] {
  return [...new Set(prs.map((p) => p.author.login))].sort((a, b) => a.localeCompare(b));
}

/** The list the page shows: section, then filters and search, then sort. */
export function visiblePrs(
  prs: ReadonlyArray<PrSummary>,
  section: Section,
  f: Filters,
  sort: InboxSort,
  now: number,
): PrSummary[] {
  return sortPrs(filterPrs(inSection(prs, section), f, now), sort);
}

/** Heading of the group-by-cluster list for rows that are in no cluster. */
export const NOT_IN_CLUSTER = "Not in a cluster";

/** Cluster badge of a row: the first cluster's title, `+N` for the others, all titles for the tooltip. */
export function clusterBadge(
  pr: PrSummary,
  /** Grouped view: the cluster whose group header already names it, left out of the chip. */
  exclude?: number | null,
): { text: string; more: number; all: string } | null {
  const list = (pr.clusters ?? []).filter((c) => exclude == null || c.id !== exclude);
  const first = list[0];
  if (!first) return null;
  return { text: first.title, more: list.length - 1, all: list.map((c) => c.title).join("\n") };
}

export interface ClusterGroup {
  /** Cluster id; null for the "Not in a cluster" group. */
  id: number | null;
  title: string;
  prs: PrSummary[];
}

/**
 * Group-by `Cluster` (decision 160 style): a row is listed under each of its clusters; rows without one go
 * last under "Not in a cluster". Groups keep the order in which they first appear in `prs`.
 */
export function groupByCluster(prs: ReadonlyArray<PrSummary>): ClusterGroup[] {
  const groups = new Map<number, ClusterGroup>();
  const none: PrSummary[] = [];
  for (const pr of prs) {
    const list = pr.clusters ?? [];
    if (list.length === 0) none.push(pr);
    for (const c of list) {
      const g = groups.get(c.id) ?? { id: c.id, title: c.title, prs: [] };
      g.prs.push(pr);
      groups.set(c.id, g);
    }
  }
  const out = [...groups.values()];
  if (none.length > 0) out.push({ id: null, title: NOT_IN_CLUSTER, prs: none });
  return out;
}

/** Keep only the ticked keys that are still in the list; the same set when nothing drops. */
export function pruneSelection(selected: ReadonlySet<string>, prs: ReadonlyArray<PrSummary>): ReadonlySet<string> {
  if (selected.size === 0) return selected;
  const visible = new Set(prs.map((p) => p.prKey));
  const next = new Set([...selected].filter((k) => visible.has(k)));
  return next.size === selected.size ? selected : next;
}

/** Keys of the rows from `a` to `b` (either order, both included) in list order; just `b` when `a` is not in the list. */
export function rangeKeys(prs: ReadonlyArray<PrSummary>, a: string | null, b: string): string[] {
  const from = a === null ? -1 : prs.findIndex((p) => p.prKey === a);
  const to = prs.findIndex((p) => p.prKey === b);
  if (to < 0) return [];
  if (from < 0) return [b];
  return prs.slice(Math.min(from, to), Math.max(from, to) + 1).map((p) => p.prKey);
}

/**
 * Tag popover changes (one prev/next list per PR) as bulk calls: PRs that get the same additions and removals
 * share one call.
 */
export function tagCalls(changes: ReadonlyArray<{ prKey: string; prev: string[]; next: string[] }>): Array<{ prKeys: string[]; add: string[]; remove: string[] }> {
  const by = new Map<string, { prKeys: string[]; add: string[]; remove: string[] }>();
  for (const c of changes) {
    const add = c.next.filter((t) => !c.prev.includes(t));
    const remove = c.prev.filter((t) => !c.next.includes(t));
    if (add.length === 0 && remove.length === 0) continue;
    const sig = JSON.stringify([add, remove]);
    const hit = by.get(sig) ?? { prKeys: [], add, remove };
    hit.prKeys.push(c.prKey);
    by.set(sig, hit);
  }
  return [...by.values()];
}

/** Optimistic local effect of a done / snooze call, until the refetch confirms it. */
export function applyLocal(prs: ReadonlyArray<PrSummary>, prKey: string, body: LocalUpdate): PrSummary[] {
  return prs.map((pr) => {
    if (pr.prKey !== prKey) return pr;
    let sections = pr.sections;
    if (body.done === true) sections = ["done"];
    else if (body.done === false) sections = sections.filter((s) => s !== "done");
    if (body.snooze) sections = ["snoozed"];
    else if (body.snooze === null) sections = sections.filter((s) => s !== "snoozed");
    return { ...pr, sections };
  });
}

export interface SnoozeChoice {
  id: "hour" | "tomorrow" | "monday" | "update";
  label: string;
  body: LocalUpdate;
}

/** Local 09:00 on the given day offset. */
function at9(now: Date, addDays: number): Date {
  const d = new Date(now);
  d.setDate(d.getDate() + addDays);
  d.setHours(9, 0, 0, 0);
  return d;
}

export function snoozeChoices(now: Date): SnoozeChoice[] {
  const untilMonday = ((8 - now.getDay()) % 7) || 7; // strictly after today
  return [
    { id: "hour", label: "1 hour", body: { snooze: { until: new Date(now.getTime() + 3_600_000).toISOString() } } },
    { id: "tomorrow", label: "Tomorrow 9:00", body: { snooze: { until: at9(now, 1).toISOString() } } },
    { id: "monday", label: "Next Monday 9:00", body: { snooze: { until: at9(now, untilMonday).toISOString() } } },
    { id: "update", label: "Until the PR updates", body: { snooze: { untilUpdate: true } } },
  ];
}

/** "12 m", "5 h", "3 d". */
export function shortAge(iso: string, now: number): string {
  const m = Math.max(0, Math.round((now - Date.parse(iso)) / 60_000));
  if (m < 60) return `${m} m`;
  const h = Math.round(m / 60);
  if (h < 48) return `${h} h`;
  return `${Math.round(h / 24)} d`;
}

/** Stale when the last sync is older than two poll intervals (2 x 60 s). */
export const STALE_AFTER_MS = 2 * 60_000;
export const isStale = (syncedAtMs: number, now: number): boolean => now - syncedAtMs > STALE_AFTER_MS;
