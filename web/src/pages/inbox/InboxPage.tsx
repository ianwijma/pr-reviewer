import * as Popover from "@radix-ui/react-popover";
import { useQueryClient } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { useEffect, useMemo, useRef, useState } from "react";
import { usePrAiStatus } from "../../api/ai";
import { ENGINE_LABEL, useAiEngineChoice } from "../../api/aiChoice";
import { useBulkLocal } from "../../api/bulk";
import { useLive } from "../../api/events";
import { queryKeys, useAppState, useInbox, useSaveSettings, useSettings, useSync, useUpdateLocal } from "../../api/hooks";
import type { InboxResponse } from "../../generated/InboxResponse";
import type { LocalUpdate } from "../../generated/LocalUpdate";
import type { PrSummary } from "../../generated/PrSummary";
import type { Section } from "../../generated/Section";
import { useKeyHandlers, useScope } from "../../keys/KeysProvider";
import { useUi, useUiStore } from "../../keys/ui";
import { saveQueue } from "../../queue/queue";
import { useNow } from "../../shell/time";
import { WatchAuthorList } from "../../people/WatchAuthor";
import { TagPopover, type TagTarget } from "../../tags/TagPopover";
import { StartAiDialog } from "../ai/StartAiDialog";
import { BulkDialog } from "../bulk/BulkDialog";
import type { BulkForgeAction } from "../bulk/bulkModel";
import "./inbox.css";
import { Row } from "./Row";
import { Sidebar } from "./Sidebar";
import { Toolbar } from "./Toolbar";
import {
  NO_FILTERS,
  RISK_CHIP,
  groupByCluster,
  pruneSelection,
  rangeKeys,
  tagCalls,
  type ClusterGroup,
  SECTIONS,
  nextReviewable,
  pickInitialSection,
  applyLocal,
  authorOptions,
  filtersActive,
  inSection,
  isStale,
  repoCounts,
  sectionCounts,
  snoozeChoices,
  renameInTagFilter,
  tagCounts,
  truncatedNames,
  visiblePrs,
  type Filters,
} from "./model";

const ROW_H = 31;
const SKELETON_WIDTHS = ["80%", "60%", "70%", "90%", "55%", "75%", "65%", "85%"];

const HINTS: Record<Section, string> = {
  reviewRequested: "Nothing needs your review right now.",
  changesSinceReview: "No PR changed since you reviewed it.",
  mine: "You have no open pull requests.",
  watched: "No other open pull requests in the watched repos.",
  watchedAuthor: "No open pull requests from the people you watch.",
  done: "Nothing marked done.",
  snoozed: "Nothing snoozed.",
};

const tagTarget = (pr: PrSummary): TagTarget => ({
  prKey: pr.prKey,
  ref: `${pr.repo} #${pr.ref.number}`,
  forge: pr.ref.forge,
  tags: pr.localTags,
  labels: pr.labels,
});

/** One line of the list: a cluster heading (group-by Cluster) or a PR row. `list` indexes the PR rows only. */
type Entry =
  | { type: "header"; group: ClusterGroup; collapsed: boolean }
  | { type: "row"; pr: PrSummary; list: number; group: number | null | undefined }
  | { type: "more"; group: ClusterGroup; hidden: number };

/** Rows a cluster group shows before the "+ N more in this cluster" line (docs/designs/inbox.html). */
const GROUP_LIMIT = 4;

const BULK_FORGE: ReadonlyArray<{ id: BulkForgeAction; label: string }> = [
  { id: "approve", label: "Approve…" },
  { id: "request_changes", label: "Request changes…" },
  { id: "comment", label: "Comment…" },
];

function ListState({ children }: { children: React.ReactNode }) {
  return <div className="flex-1 min-h-0 overflow-hidden" data-prr="inbox.list.state">{children}</div>;
}

export function InboxPage() {
  useScope("inbox");
  const qc = useQueryClient();
  const inbox = useInbox();
  const settings = useSettings();
  const appState = useAppState();
  const saveSettings = useSaveSettings();
  const updateLocal = useUpdateLocal();
  const sync = useSync();
  const live = useLive();
  const now = useNow(10_000);
  const aiStatus = usePrAiStatus();

  const [section, setSectionRaw] = useState<Section>("reviewRequested");
  // The choice is not saved anywhere: it is per page visit. Until the user (or a palette link)
  // picks one, the page may move off an empty Review requested on its own.
  const sectionPicked = useRef(false);

  // Refresh feedback: busy until the sync cycle ends (syncDone/syncError event), 60 s at most.
  type Refresh = { phase: "idle" } | { phase: "busy"; start: number } | { phase: "ok" } | { phase: "error"; message: string };
  const [refresh, setRefresh] = useState<Refresh>({ phase: "idle" });
  const sawSyncStart = useRef(false);
  const startRefresh = () => {
    sawSyncStart.current = false;
    setRefresh({ phase: "busy", start: Date.now() });
    sync.mutate(undefined, {
      onError: (e) => setRefresh({ phase: "error", message: e instanceof Error ? e.message : "Sync failed" }),
    });
  };
  // The search text lives in the top bar (the UI store); the other filters stay here.
  const ui = useUiStore();
  const { inboxSearch } = useUi();
  const [baseFilters, setBaseFilters] = useState<Filters>(NO_FILTERS);
  const filters = useMemo<Filters>(() => ({ ...baseFilters, search: inboxSearch }), [baseFilters, inboxSearch]);
  const setFilters = (f: Filters) => {
    // Keep the same state object when nothing but the search text differs, so effects that
    // depend on the filters do not loop.
    const next: Filters = { ...f, search: "" };
    setBaseFilters((prev) => ((Object.keys(next) as (keyof Filters)[]).every((k) => prev[k] === next[k]) ? prev : next));
    ui.setInboxSearch(f.search);
  };
  useEffect(() => () => ui.setInboxSearch(""), [ui]);
  const [focusIdx, setFocusIdx] = useState(0);
  const [snoozeOpen, setSnoozeOpen] = useState(false);
  const [snoozeTarget, setSnoozeTarget] = useState<PrSummary | null>(null);
  /** The snooze popover was opened from the bulk bar: it applies to the ticked rows. */
  const [snoozeBulk, setSnoozeBulk] = useState(false);
  useScope("overlay", snoozeOpen);

  // "Watch author" (decision 157/158): pick a people group for the author of the current row.
  const [watchOpen, setWatchOpen] = useState(false);
  const [watchTarget, setWatchTarget] = useState<PrSummary | null>(null);
  const watchAnchor = useRef<{ getBoundingClientRect(): DOMRect } | null>(null);
  useScope("overlay", watchOpen);

  // Tag popover (decision 101): on the current row, or on the ticked rows from the bulk bar.
  const [tagOpen, setTagOpen] = useState(false);
  const [tagTargets, setTagTargets] = useState<TagTarget[]>([]);
  const [tagBulk, setTagBulk] = useState(false);
  const tagButton = useRef<HTMLButtonElement>(null);
  const tagAnchor = useRef<{ getBoundingClientRect(): DOMRect } | null>(null);

  const baseSettings = settings.data ?? appState.data?.settings;
  const sort =
    saveSettings.isPending && saveSettings.variables
      ? saveSettings.variables.sort
      : (baseSettings?.sort ?? "risk");

  const data = inbox.data;
  const allPrs = useMemo(() => data?.prs ?? [], [data]);
  const counts = useMemo(() => sectionCounts(allPrs), [allPrs]);
  const sectionPrs = useMemo(() => inSection(allPrs, section), [allPrs, section]);
  const repos = useMemo(() => {
    const list = repoCounts(sectionPrs);
    if (filters.repo && !list.some((r) => r.repo === filters.repo)) list.push({ repo: filters.repo, count: 0, forge: filters.forge ?? "github" });
    return list;
  }, [sectionPrs, filters.repo, filters.forge]);
  const authors = useMemo(() => authorOptions(allPrs), [allPrs]);
  const tagOptions = useMemo(() => tagCounts(sectionPrs), [sectionPrs]);
  const rows = useMemo(() => visiblePrs(allPrs, section, filters, sort, now), [allPrs, section, filters, sort, now]);

  useEffect(() => setFocusIdx(0), [inboxSearch]);

  // Group by Cluster (A4): a PR is listed under each of its clusters, so `list` (what j/k walk) can hold a PR twice.
  const [groupCluster, setGroupCluster] = useState(false);
  // Collapsed groups (chevron) are page state; "none" is the Not in a cluster group.
  const [collapsedGroups, setCollapsedGroups] = useState<ReadonlySet<number | "none">>(() => new Set());
  const toggleGroup = (id: number | null) =>
    setCollapsedGroups((prev) => {
      const next = new Set(prev);
      const key = id ?? "none";
      if (!next.delete(key)) next.add(key);
      return next;
    });
  const entries = useMemo<Entry[]>(() => {
    if (!groupCluster) return rows.map((pr, i) => ({ type: "row", pr, list: i, group: undefined }));
    const out: Entry[] = [];
    let n = 0;
    for (const group of groupByCluster(rows)) {
      const collapsed = collapsedGroups.has(group.id ?? "none");
      out.push({ type: "header", group, collapsed });
      if (collapsed) continue;
      const shown = group.id === null ? group.prs : group.prs.slice(0, GROUP_LIMIT);
      for (const pr of shown) out.push({ type: "row", pr, list: n++, group: group.id });
      if (shown.length < group.prs.length) out.push({ type: "more", group, hidden: group.prs.length - shown.length });
    }
    return out;
  }, [rows, groupCluster, collapsedGroups]);
  const list = useMemo(() => entries.flatMap((e) => (e.type === "row" ? [e.pr] : [])), [entries]);
  const entryOfList = useMemo(() => entries.flatMap((e, i) => (e.type === "row" ? [i] : [])), [entries]);

  const idx = Math.max(0, Math.min(focusIdx, list.length - 1));
  const focused: PrSummary | undefined = list[idx];
  const focusedEntry = entries[entryOfList[idx] ?? -1];
  /** Cluster of the focused line: the group it sits in, else the row's first cluster. */
  const focusedCluster = focusedEntry?.type === "row" && typeof focusedEntry.group === "number" ? focusedEntry.group : focused?.clusters?.[0]?.id;

  // Selection (A1). AI review (C3, decision 40) uses the ticked rows, or the whole current list when none is ticked.
  const [selected, setSelected] = useState<ReadonlySet<string>>(() => new Set());
  const anchorKey = useRef<string | null>(null);
  const [aiOpen, setAiOpen] = useState(false);
  /** The bulk confirm dialog; the keys are fixed at open so the dialog survives rows leaving the list. */
  const [bulkDialog, setBulkDialog] = useState<{ action: BulkForgeAction; prKeys: string[] } | null>(null);
  const aiChoice = useAiEngineChoice();
  // A filter, search, section, collapse or "+N more" limit drops ticked rows that are no longer shown.
  useEffect(() => setSelected((s) => pruneSelection(s, list)), [list]);
  const shownKeys = useMemo(() => new Set(list.map((p) => p.prKey)), [list]);
  /** Click or `x` on a row; with `range` (Shift+click) every row from the last ticked one to this one is ticked. */
  const tickRow = (key: string, range: boolean) => {
    const anchor = anchorKey.current;
    anchorKey.current = key;
    setSelected((s) => {
      const next = new Set(s);
      if (range && anchor !== null) for (const k of rangeKeys(list, anchor, key)) next.add(k);
      else if (!next.delete(key)) next.add(key);
      return next;
    });
  };
  const allTicked = list.length > 0 && list.every((p) => selected.has(p.prKey));
  const toggleAll = () => setSelected(allTicked ? new Set() : new Set(list.map((p) => p.prKey)));
  const ticked = useMemo(() => rows.filter((p) => selected.has(p.prKey) && shownKeys.has(p.prKey)), [rows, selected, shownKeys]);
  const aiTargets = useMemo(
    () => (ticked.length > 0 ? { selected: true, prs: ticked } : { selected: false, prs: rows }),
    [rows, ticked],
  );

  const scrollRef = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: entries.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_H,
    overscan: 8,
    initialRect: { width: 1000, height: 600 },
  });
  useEffect(() => {
    if (list.length > 0) virtualizer.scrollToIndex(entryOfList[idx] ?? 0);
  }, [idx, list.length, entryOfList, virtualizer]);

  // Done / Snooze / Tag on the ticked rows act at once, no confirm (decision 179).
  const bulkLocal = useBulkLocal();
  const [hint, setHint] = useState<string | null>(null);
  useEffect(() => {
    if (hint === null) return;
    const t = window.setTimeout(() => setHint(null), 3000);
    return () => window.clearTimeout(t);
  }, [hint]);
  const bulkDone = (): void => {
    const prKeys = ticked.map((p) => p.prKey);
    if (prKeys.length === 0) return;
    const done = section !== "done";
    for (const k of prKeys) qc.setQueryData<InboxResponse>(queryKeys.inbox, (old) => (old ? { ...old, prs: applyLocal(old.prs, k, { done }) } : old));
    bulkLocal.mutate({ prKeys, done }, { onError: () => void qc.invalidateQueries({ queryKey: queryKeys.inbox }) });
  };
  const bulkSnooze = (body: LocalUpdate): void => {
    const prKeys = ticked.map((p) => p.prKey);
    if (prKeys.length === 0) return;
    for (const k of prKeys) qc.setQueryData<InboxResponse>(queryKeys.inbox, (old) => (old ? { ...old, prs: applyLocal(old.prs, k, body) } : old));
    const onError = () => void qc.invalidateQueries({ queryKey: queryKeys.inbox });
    if (body.snooze && "until" in body.snooze) bulkLocal.mutate({ prKeys, snoozeUntil: body.snooze.until }, { onError });
    // Unsnooze has no bulk call: it goes through the per-PR update.
    else for (const k of prKeys) updateLocal.mutate({ prKey: k, body }, { onError });
  };
  const saveBulkTags = async (changes: Array<{ prKey: string; prev: string[]; next: string[] }>) => {
    for (const c of tagCalls(changes)) await bulkLocal.mutateAsync({ prKeys: c.prKeys, tags: { add: c.add, remove: c.remove } });
  };

  const setSection = (s: Section) => {
    sectionPicked.current = true;
    setSectionRaw(s);
    setFocusIdx(0);
  };

  // Palette links: /inbox?focus=<prKey>, ?repo=owner/name, ?section=<Section>. Applied once the
  // inbox is loaded, then removed from the URL so the same link works again.
  const search = useSearch({ strict: false }) as { focus?: unknown; repo?: unknown; section?: unknown };
  const navigate = useNavigate();
  const focusParam = typeof search.focus === "string" ? search.focus : undefined;
  const repoParam = typeof search.repo === "string" && search.repo ? search.repo : undefined;
  const sectionParam = SECTIONS.find((s) => s.id === search.section)?.id;
  const wantsLink = focusParam !== undefined || repoParam !== undefined || sectionParam !== undefined;
  useEffect(() => {
    if (!wantsLink || !data) return;
    let nextSection = sectionParam ?? section;
    let nextFilters: Filters = repoParam ? { ...filters, repo: repoParam } : filters;
    let nextIdx = 0;
    const target = focusParam ? allPrs.find((p) => p.prKey === focusParam) : undefined;
    if (target) {
      if (!sectionParam && !target.sections.includes(nextSection)) nextSection = target.sections[0] ?? nextSection;
      const find = () =>
        visiblePrs(allPrs, nextSection, nextFilters, sort, now).findIndex((p) => p.prKey === target.prKey);
      let at = find();
      if (at < 0) {
        nextFilters = NO_FILTERS;
        at = find();
      }
      nextIdx = Math.max(0, at);
    }
    sectionPicked.current = true;
    setSectionRaw(nextSection);
    setFilters(nextFilters);
    setFocusIdx(nextIdx);
    void navigate({ to: "/inbox", search: {}, replace: true } as never);
  }, [wantsLink, data, focusParam, repoParam, sectionParam, allPrs, section, filters, sort, now, navigate]);

  /** Enter, o and a click on the title open the review screen (B1). */
  const openPr = (pr: PrSummary | undefined) => {
    if (!pr) return;
    // The list as shown now (section, filters, sort) becomes the queue of the review screen.
    saveQueue({ keys: rows.map((p) => p.prKey), label: SECTIONS.find((s) => s.id === section)?.label ?? "" });
    void navigate({ to: "/pr/$key", params: { key: pr.prKey } });
  };
  const accounts = appState.data?.accounts;
  // Likely causes of an all-empty inbox. The one-owner note only fits fine-grained GitHub tokens (kept when unknown).
  const noReposCause = (appState.data?.watchedRepoCount ?? 1) === 0;
  const oneOwnerCause = !accounts || accounts.length === 0 || accounts.some((a) => a.forge === "github" && a.tokenKind === "fineGrained");
  const nextUp = useMemo(() => nextReviewable(rows, accounts ?? []), [rows, accounts]);

  /** Optimistic move, then the server call; a failure refetches the truth. */
  const act = (pr: PrSummary, body: LocalUpdate) => {
    qc.setQueryData<InboxResponse>(queryKeys.inbox, (old) =>
      old ? { ...old, prs: applyLocal(old.prs, pr.prKey, body) } : old,
    );
    updateLocal.mutate(
      { prKey: pr.prKey, body },
      { onError: () => void qc.invalidateQueries({ queryKey: queryKeys.inbox }) },
    );
  };

  useKeyHandlers({
    "inbox.next": () => setFocusIdx(Math.min(list.length - 1, idx + 1)),
    "inbox.prev": () => setFocusIdx(Math.max(0, idx - 1)),
    "inbox.select": () => {
      if (focused) tickRow(focused.prKey, false);
    },
    "inbox.cluster": () => {
      if (!focused) return;
      if (focusedCluster === undefined) {
        setHint("This PR is not in a cluster");
        return;
      }
      void navigate({ to: `/bulk/${focusedCluster}` } as never);
    },
    "inbox.cluster-review": () => {
      if (!focused) return;
      if (focusedCluster === undefined) {
        setHint("This PR is not in a cluster");
        return;
      }
      void navigate({ to: `/bulk/${focusedCluster}` } as never);
    },
    "inbox.done": () => {
      if (focused) act(focused, { done: section !== "done" });
    },
    "inbox.snooze": () => {
      if (!focused) return;
      setSnoozeBulk(false);
      setSnoozeTarget(focused);
      setSnoozeOpen(true);
    },
    "inbox.watch-author": () => {
      // Your own pull request: you cannot watch yourself (the PR screen's menu hides it too).
      // Own = the author is the signed-in login of that PR's forge account.
      if (!focused) return;
      if (accounts?.some((a) => a.forge === focused.ref.forge && a.host === focused.ref.host && a.login === focused.author.login)) return;
      const row = scrollRef.current?.querySelector<HTMLElement>(`[data-key="${CSS.escape(focused.prKey)}"] [data-prr="inbox.list.row.author"]`);
      watchAnchor.current = row ?? null;
      setWatchTarget(focused);
      setWatchOpen(true);
    },
    "inbox.filters": () => {
      if (focused) window.open(focused.url, "_blank", "noopener,noreferrer");
    },
    "inbox.tag": () => {
      if (!focused) return;
      // Hang the popover on the title cell of the current row (rows are virtual, so look it up now).
      const row = scrollRef.current?.querySelector<HTMLElement>(`[data-key="${CSS.escape(focused.prKey)}"] [data-prr="inbox.list.row.title"]`);
      tagAnchor.current = row ?? null;
      setTagTargets([tagTarget(focused)]);
      setTagBulk(false);
      setTagOpen(true);
    },
    "inbox.ai-review": () => {
      if (aiTargets.prs.length > 0) setAiOpen(true);
    },
    "inbox.open": () => openPr(focused),
    "inbox.open-alt": () => openPr(focused),
    "inbox.next-reviewable": () => openPr(nextUp),
    ...Object.fromEntries(SECTIONS.map((s, i) => [`inbox.section.${i + 1}`, () => setSection(s.id)])),
  });

  const syncedMs = Math.max(data?.syncedAt ? Date.parse(data.syncedAt) : 0, live.lastSyncAt ?? 0);
  const staleSince = syncedMs > 0 && isStale(syncedMs, now) ? syncedMs : null;

  const firstSync = inbox.isPending || (!!data && !data.syncedAt && allPrs.length === 0);
  const failed = inbox.isError && !data;
  const refine = filtersActive(filters);
  /** Other sections that hold PRs, for the empty-state links. */
  const otherSections = SECTIONS.filter((s) => s.id !== section && s.id !== "done" && s.id !== "snoozed" && counts[s.id] > 0);
  // First sync failed: no sync has ever completed, nothing to show, and the server reported why.
  const firstSyncError = firstSync && !failed && !live.syncing && !(data?.syncedAt) ? live.syncError : null;

  // Open on the first non-empty section when Review requested is empty (once, until the user picks).
  const loaded = !!data && !firstSync;
  useEffect(() => {
    if (!loaded || sectionPicked.current) return;
    if (allPrs.length > 0 || data?.syncedAt) sectionPicked.current = true;
    const next = pickInitialSection(counts);
    if (next) {
      setSectionRaw(next);
      setFocusIdx(0);
    }
  }, [loaded, allPrs, counts, data?.syncedAt]);

  // End of a manual refresh: the sync cycle finished (or failed), or 60 s passed.
  useEffect(() => {
    if (refresh.phase !== "busy") return;
    if (live.syncing) sawSyncStart.current = true;
    else if (live.syncError && sawSyncStart.current) setRefresh({ phase: "error", message: live.syncError });
    else if ((live.lastSyncAt ?? 0) >= refresh.start) setRefresh({ phase: "ok" });
  }, [refresh, live.syncing, live.syncError, live.lastSyncAt]);
  useEffect(() => {
    if (refresh.phase !== "busy") return;
    const t = window.setTimeout(() => setRefresh({ phase: "idle" }), 60_000);
    return () => window.clearTimeout(t);
  }, [refresh]);

  const choices = snoozeChoices(new Date(now));
  const snoozeButtons =
    section === "snoozed"
      ? [{ id: "unsnooze", label: "Unsnooze", body: { snooze: null } as LocalUpdate }]
      : snoozeBulk
        ? choices.filter((c) => c.id !== "update") // "until the PR updates" has no bulk call
        : choices;

  return (
    <>
      <Sidebar
        section={section}
        setSection={setSection}
        counts={counts}
        repos={repos}
        repo={filters.repo}
        setRepo={(r) => {
          setFilters({ ...filters, repo: r });
          setFocusIdx(0);
        }}
      />
      <div className="content" data-prr="inbox.content">
        <section className="center" aria-label="Pull requests" data-prr="inbox.center">
          {data && data.truncated.length > 0 && (
            <div className="banner warn" data-ui="banner" data-tone="warn" role="status" data-prr="inbox.truncated">
              <div className="t flex-1 min-w-0" data-prr="inbox.truncated.text">
                <b className="block" data-prr="inbox.truncated.title">Some results are missing</b>
                <span data-prr="inbox.truncated.body">
                  GitHub returns at most 1,000 pull requests per search. {truncatedNames(data.truncated)} cut off, so some pull
                  requests are not listed.
                </span>
              </div>
            </div>
          )}
          <Toolbar
            filters={filters}
            setFilters={(f) => {
              setFilters(f);
              setFocusIdx(0);
            }}
            repos={repos.map((r) => r.repo)}
            authors={authors}
            tagOptions={tagOptions}
            sort={sort}
            setSort={(s) => {
              if (baseSettings) saveSettings.mutate({ ...baseSettings, sort: s });
            }}
            staleSince={staleSince}
            now={now}
            groupByCluster={groupCluster}
            setGroupByCluster={(on) => {
              setGroupCluster(on);
              setFocusIdx(0);
            }}
          />
          <div className="nextup" data-disabled={nextUp ? undefined : ""} aria-disabled={nextUp ? undefined : true} data-prr="inbox.nextup">
            <span className="kbd" data-ui="keycap" data-prr="inbox.nextup.key">Space</span>
            <span data-prr="inbox.nextup.target">
              {nextUp ? (
                <>
                  <b data-prr="inbox.nextup.target.label">Next reviewable:</b>{" "}
                  <span className="mono" data-prr="inbox.nextup.target.ref">{nextUp.repo} #{nextUp.ref.number}</span>
                  {nextUp.risk && ` · ${RISK_CHIP[nextUp.risk.tier].long} risk`}
                </>
              ) : (
                <b data-prr="inbox.nextup.target.label">Nothing left to review</b>
              )}
            </span>
            <span className="spacer flex-1" data-prr="inbox.nextup.spacer" />
            <span className="mini" data-text="secondary" data-prr="inbox.nextup.hint">
              Not reviewed by AI yet · <span className="kbd" data-ui="keycap" data-prr="inbox.nextup.hint.key">⌘A</span>{" "}
              <span className="kbd" data-ui="keycap" data-prr="inbox.nextup.hint.key">⇧I</span>
            </span>
          </div>

          <Popover.Root open={snoozeOpen} onOpenChange={setSnoozeOpen}>
            <div className="list flex flex-col min-h-0" data-ui="scroll" data-prr="inbox.list">
              <Popover.Anchor asChild>
                <div className="colh" data-prr="inbox.list.header">
                  <span data-prr="inbox.list.header.cell">
                    <span
                      className={`cb${allTicked ? " on" : ""}`}
                      role="checkbox"
                      aria-checked={allTicked ? true : ticked.length > 0 ? "mixed" : false}
                      aria-label="Select all visible"
                      title="Select all visible"
                      data-ui="checkbox"
                      data-checked={allTicked ? "" : undefined}
                      onClick={toggleAll}
                      data-prr="inbox.list.header.checkbox"
                    >
                      {allTicked && <span data-prr="inbox.list.header.checkbox.glyph">✓</span>}
                    </span>
                  </span>
                  <span data-prr="inbox.list.header.cell" />
                  <span data-prr="inbox.list.header.cell">Pull request</span>
                  <span data-prr="inbox.list.header.cell">Author</span>
                  <span data-prr="inbox.list.header.cell">Size</span>
                  <span data-prr="inbox.list.header.cell">Risk</span>
                  <span data-prr="inbox.list.header.cell">CI</span>
                  <span data-prr="inbox.list.header.cell">AI review · me</span>
                  <span data-prr="inbox.list.header.cell" style={{ textAlign: "right" }}>Age</span>
                  <span data-prr="inbox.list.header.cell" />
                </div>
              </Popover.Anchor>

              {failed ? (
                <ListState>
                  <div className="m-3 p-2" role="alert" style={{ fontSize: 12 }} data-ui="notice" data-tone="bad" data-prr="inbox.list.state.error">
                    <b data-prr="inbox.list.state.error.title">Could not load the inbox.</b>{" "}
                    <span data-prr="inbox.list.state.error.message">{inbox.error instanceof Error ? inbox.error.message : "Unknown error"}</span>{" "}
                    <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => void inbox.refetch()} data-prr="inbox.list.state.error.action">
                      Retry
                    </button>
                  </div>
                </ListState>
              ) : firstSyncError ? (
                <ListState>
                  <div className="emp" data-ui="empty" role="alert" data-prr="inbox.list.state.syncerror">
                    <b data-prr="inbox.list.state.syncerror.title">The first sync failed</b>
                    <span data-prr="inbox.list.state.syncerror.message">{firstSyncError}</span>
                    <div className="acts" data-prr="inbox.list.state.syncerror.actions">
                      <button
                        type="button"
                        className="btn sm"
                        data-ui="button"
                        data-size="sm"
                        disabled={refresh.phase === "busy"}
                        onClick={startRefresh}
                        data-prr="inbox.list.state.syncerror.action"
                      >
                        {refresh.phase === "busy" ? "Retrying…" : "Retry"}
                      </button>
                    </div>
                  </div>
                </ListState>
              ) : firstSync ? (
                <ListState>
                  <div className="p-3 flex flex-col gap-3" aria-busy="true" aria-label="Loading pull requests" data-prr="inbox.list.state.loading">
                    {SKELETON_WIDTHS.map((w, i) => (
                      <div key={i} className="skl" style={{ width: w }} data-ui="skeleton" data-prr="inbox.list.state.loading.row" />
                    ))}
                  </div>
                </ListState>
              ) : rows.length === 0 ? (
                <ListState>
                  <div className="emp" data-ui="empty" data-prr="inbox.list.state.empty">
                    <b data-prr="inbox.list.state.empty.title">{refine ? "No matches" : "Inbox zero"}</b>
                    <span data-prr="inbox.list.state.empty.hint">
                      {refine ? "Try a shorter query or clear the filters." : HINTS[section]}
                    </span>
                    {!refine && allPrs.length === 0 && (
                      <div className="causes" data-prr="inbox.list.state.empty.causes">
                        <span data-text="secondary" data-prr="inbox.list.state.empty.causes.title">Nothing here at all. Likely causes:</span>
                        <ul data-prr="inbox.list.state.empty.causes.list">
                          {live.syncing && <li data-prr="inbox.list.state.empty.causes.item">Sync running now. Pull requests appear when it finishes.</li>}
                          {noReposCause && (
                            <li data-prr="inbox.list.state.empty.causes.item">
                              No repos watched yet.{" "}
                              <button type="button" className="lnk" data-ui="link" onClick={() => void navigate({ to: "/settings/$tab", params: { tab: "repos" } } as never)} data-prr="inbox.list.state.empty.causes.link">
                                Settings &gt; Repos
                              </button>
                            </li>
                          )}
                          {!live.syncing && !noReposCause && !oneOwnerCause && (
                            <li data-prr="inbox.list.state.empty.causes.item">None of your watched repos has an open pull request that involves you yet.</li>
                          )}
                          {oneOwnerCause && (
                            <li data-prr="inbox.list.state.empty.causes.item">
                              Your GitHub token may only cover one owner (fine-grained tokens).{" "}
                              <button type="button" className="lnk" data-ui="link" onClick={() => void navigate({ to: "/settings/$tab", params: { tab: "accounts" } } as never)} data-prr="inbox.list.state.empty.causes.link">
                                Settings &gt; Accounts
                              </button>
                            </li>
                          )}
                        </ul>
                      </div>
                    )}
                    {!refine && otherSections.length > 0 && (
                      <span className="others" data-prr="inbox.list.state.empty.others">
                        {otherSections.map((s, i) => (
                          <span key={s.id} data-prr="inbox.list.state.empty.others.item">
                            {i > 0 && " · "}
                            <button type="button" className="lnk" data-ui="link" onClick={() => setSection(s.id)} data-prr="inbox.list.state.empty.others.link">
                              {counts[s.id]} in {s.label}
                            </button>
                          </span>
                        ))}
                      </span>
                    )}
                    <div className="acts" data-prr="inbox.list.state.empty.actions">
                      {refine ? (
                        <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => setFilters(NO_FILTERS)} data-prr="inbox.list.state.empty.action">
                          Clear filters
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="btn sm"
                          data-ui="button"
                          data-size="sm"
                          disabled={refresh.phase === "busy"}
                          aria-busy={refresh.phase === "busy"}
                          onClick={startRefresh}
                          data-prr="inbox.list.state.empty.action"
                        >
                          {refresh.phase === "busy" ? "Refreshing…" : "Refresh"}
                        </button>
                      )}
                    </div>
                    {!refine && (refresh.phase === "ok" || refresh.phase === "error") && (
                      <span
                        className="mini"
                        role="status"
                        data-text={refresh.phase === "error" ? undefined : "secondary"}
                        data-tone={refresh.phase === "error" ? "bad" : undefined}
                        data-prr="inbox.list.state.empty.status"
                      >
                        {refresh.phase === "ok"
                          ? `Updated just now · ${allPrs.length} pull ${allPrs.length === 1 ? "request" : "requests"}`
                          : refresh.message}
                      </span>
                    )}
                  </div>
                </ListState>
              ) : (
                <div ref={scrollRef} className="flex-1 min-h-0 overflow-auto" data-ui="scroll" data-prr="inbox.list.scroll">
                  <div role="listbox" aria-label="Pull requests" className="relative w-full" style={{ height: virtualizer.getTotalSize() }} data-prr="inbox.list.rows">
                    {virtualizer.getVirtualItems().map((v) => {
                      const entry = entries[v.index];
                      if (!entry) return null;
                      const style = { position: "absolute", top: 0, left: 0, right: 0, height: ROW_H, transform: `translateY(${v.start}px)` } as const;
                      if (entry.type === "header") {
                        const g = entry.group;
                        const open = () => void navigate({ to: `/bulk/${g.id}` } as never);
                        return (
                          <div
                            key={`h:${g.id ?? "none"}`}
                            className="gh-row"
                            style={style}
                            data-cluster={g.id ?? "none"}
                            data-expanded={entry.collapsed ? undefined : ""}
                            data-prr="inbox.list.cluster"
                          >
                            <button
                              type="button"
                              className="cursor-pointer"
                              aria-expanded={!entry.collapsed}
                              aria-label={`${entry.collapsed ? "Expand" : "Collapse"} ${g.title}`}
                              onClick={() => toggleGroup(g.id)}
                              data-prr="inbox.list.cluster.toggle"
                            >
                              {entry.collapsed ? "▸" : "▾"}
                            </button>
                            <span className="chip acc" data-ui="chip" data-tone="accent" data-prr="inbox.list.cluster.badge">Cluster</span>
                            <span data-prr="inbox.list.cluster.title">{g.title}</span>
                            <span className="mini" data-text="secondary" data-prr="inbox.list.cluster.meta">
                              {g.prs.length} {g.prs.length === 1 ? "PR" : "PRs"}{entry.collapsed ? " · collapsed" : ""}
                            </span>
                            <span className="spacer flex-1" data-prr="inbox.list.cluster.spacer" />
                            {g.id !== null && (
                              <>
                                <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={open} data-prr="inbox.list.cluster.action">
                                  Review as group… <span className="kbd" data-ui="keycap" data-prr="inbox.list.cluster.action.key">⇧G</span>
                                </button>
                                <span className="kbd" data-ui="keycap" data-prr="inbox.list.cluster.key">c</span>
                                <button type="button" className="mini cursor-pointer" data-text="secondary" onClick={open} data-prr="inbox.list.cluster.state">open</button>
                              </>
                            )}
                          </div>
                        );
                      }
                      if (entry.type === "more") {
                        const g = entry.group;
                        return (
                          <div
                            key={`m:${g.id ?? "none"}`}
                            className="gh-row"
                            style={{ ...style, fontWeight: 500 }}
                            data-cluster={g.id ?? "none"}
                            data-prr="inbox.list.cluster-more"
                          >
                            <span style={{ width: 18 }} data-prr="inbox.list.cluster-more.indent" />
                            <span data-prr="inbox.list.cluster-more.label">+ {entry.hidden} more in this cluster</span>
                            <span className="spacer flex-1" data-prr="inbox.list.cluster-more.spacer" />
                            <span className="kbd" data-ui="keycap" data-prr="inbox.list.cluster-more.key">c</span>
                            <button type="button" className="mini cursor-pointer" onClick={() => void navigate({ to: `/bulk/${g.id}` } as never)} data-prr="inbox.list.cluster-more.action">
                              see all {g.prs.length}
                            </button>
                          </div>
                        );
                      }
                      const pr = entry.pr;
                      return (
                        <Row
                          key={`${entry.group ?? "-"}:${pr.prKey}`}
                          pr={pr}
                          ai={aiStatus.status(pr.prKey)}
                          group={entry.group}
                          index={entry.list}
                          focused={entry.list === idx}
                          now={now}
                          style={style}
                          onFocus={() => setFocusIdx(entry.list)}
                          onOpen={() => openPr(pr)}
                          checked={selected.has(pr.prKey)}
                          onToggle={(range) => tickRow(pr.prKey, range)}
                        />
                      );
                    })}
                  </div>
                </div>
              )}
            </div>
            <Popover.Portal>
              <Popover.Content align="center" sideOffset={4} className="z-50 p-2 flex flex-col gap-1 min-w-48" data-ui="card" data-surface="raised" aria-label="Snooze" data-prr="inbox.snooze">
                {snoozeButtons.map((c) => (
                  <button
                    key={c.id}
                    type="button"
                    className="btn sm"
                    data-ui="button"
                    data-size="sm"
                    onClick={() => {
                      if (snoozeBulk) bulkSnooze(c.body);
                      else if (snoozeTarget) act(snoozeTarget, c.body);
                      setSnoozeOpen(false);
                    }}
                    data-prr="inbox.snooze.item"
                  >
                    {c.label}
                  </button>
                ))}
              </Popover.Content>
            </Popover.Portal>
          </Popover.Root>

          <Popover.Root open={watchOpen} onOpenChange={setWatchOpen}>
            <Popover.Anchor virtualRef={watchAnchor} />
            <Popover.Portal>
              <Popover.Content align="start" sideOffset={4} className="z-50 p-2 min-w-56" data-ui="card" data-surface="raised" aria-label="Watch author" data-prr="inbox.watch">
                {watchTarget && (
                  <WatchAuthorList pr={watchTarget.ref} author={watchTarget.author} onDone={() => setWatchOpen(false)} prr="inbox" />
                )}
              </Popover.Content>
            </Popover.Portal>
          </Popover.Root>

          <TagPopover open={tagOpen} onOpenChange={setTagOpen} anchor={tagAnchor}
            targets={tagTargets}
            save={tagBulk ? saveBulkTags : undefined}
            alignOffset={tagBulk ? 0 : 150}
            onRenamed={(from, to) => setBaseFilters((f) => renameInTagFilter(f, from, to))}
            onDeleted={(tag) => setBaseFilters((f) => renameInTagFilter(f, tag, null))}
          />

          <div className="bulkbar" role="toolbar" aria-label="Bulk actions" data-prr="inbox.bulkbar">
            <b data-prr="inbox.bulkbar.count">{aiTargets.selected ? `${aiTargets.prs.length} selected` : "0 selected"}</b>
            <span className="spacer flex-1" data-prr="inbox.bulkbar.spacer" />
            <span className="eng" data-prr="inbox.bulkbar.engine">{ENGINE_LABEL[aiChoice.engine]}</span>
            <button
              type="button"
              disabled={aiTargets.prs.length === 0}
              className="btn sm primary"
              data-ui="button"
              data-variant="primary"
              data-size="sm"
              title={aiTargets.selected ? "Start AI review for the selected PRs" : "Start AI review for every PR in this list"}
              onClick={() => setAiOpen(true)}
              data-prr="inbox.bulkbar.action.ai-review"
            >
              <span data-prr="inbox.bulkbar.action.ai-review.badge" data-ui="ai-badge">AI</span> Start AI review…{!aiTargets.selected && aiTargets.prs.length > 0 ? ` (all ${aiTargets.prs.length})` : ""} <span className="kbd" data-ui="keycap" data-prr="inbox.bulkbar.action.ai-review.key">⇧I</span>
            </button>
            {hint && (
              <span className="mini" data-text="secondary" role="status" data-prr="inbox.bulkbar.hint">{hint}</span>
            )}
            {(
              [
                ["done", "Done", "e", () => bulkDone()],
                [
                  "snooze",
                  "Snooze",
                  "s",
                  () => {
                    setSnoozeTarget(null);
                    setSnoozeBulk(true);
                    setSnoozeOpen(true);
                  },
                ],
                [
                  "tag",
                  "Tag",
                  "l",
                  () => {
                    tagAnchor.current = tagButton.current;
                    setTagTargets(ticked.map(tagTarget));
                    setTagBulk(true);
                    setTagOpen(true);
                  },
                ],
              ] as const
            ).map(([id, label, key, run]) => (
              <button
                key={id}
                ref={id === "tag" ? tagButton : undefined}
                type="button"
                disabled={ticked.length === 0}
                className="btn sm"
                data-ui="button"
                data-size="sm"
                title={ticked.length === 0 ? "Tick pull requests first" : undefined}
                onClick={run}
                data-prr={`inbox.bulkbar.action.${id}`}
              >
                {label} <span className="kbd" data-ui="keycap" data-prr={`inbox.bulkbar.action.${id}.key`}>{key}</span>
              </button>
            ))}
            {BULK_FORGE.map((a) => (
              <button
                key={a.id}
                type="button"
                disabled={ticked.length === 0}
                className="btn sm"
                data-ui="button"
                data-size="sm"
                title={ticked.length === 0 ? "Tick pull requests first" : undefined}
                onClick={() => setBulkDialog({ action: a.id, prKeys: ticked.map((p) => p.prKey) })}
                data-prr={`inbox.bulkbar.action.${a.id === "request_changes" ? "request-changes" : a.id}`}
              >
                {a.label}
              </button>
            ))}
          </div>
          {aiOpen && aiTargets.prs.length > 0 && <StartAiDialog prs={aiTargets.prs} origin="list" onClose={() => setAiOpen(false)} />}
          {bulkDialog && <BulkDialog action={bulkDialog.action} prKeys={bulkDialog.prKeys} onClose={() => setBulkDialog(null)} />}
        </section>
      </div>
    </>
  );
}
