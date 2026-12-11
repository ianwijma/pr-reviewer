import * as Popover from "@radix-ui/react-popover";
import { useQueryClient } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { useEffect, useMemo, useRef, useState } from "react";
import { usePrAiStatus } from "../../api/ai";
import { ENGINE_LABEL, useAiEngineChoice } from "../../api/aiChoice";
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
import "./inbox.css";
import { Row } from "./Row";
import { Sidebar } from "./Sidebar";
import { Toolbar } from "./Toolbar";
import {
  NO_FILTERS,
  RISK_CHIP,
  SECTIONS,
  nextReviewable,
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
  useScope("overlay", snoozeOpen);

  // "Watch author" (decision 157/158): pick a people group for the author of the current row.
  const [watchOpen, setWatchOpen] = useState(false);
  const [watchTarget, setWatchTarget] = useState<PrSummary | null>(null);
  const watchAnchor = useRef<{ getBoundingClientRect(): DOMRect } | null>(null);
  useScope("overlay", watchOpen);

  // Tag popover (decision 101): on the current row; a selection would pass several targets (none exists yet).
  const [tagOpen, setTagOpen] = useState(false);
  const [tagTargets, setTagTargets] = useState<TagTarget[]>([]);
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

  const idx = Math.max(0,Math.min(focusIdx, rows.length - 1));
  const focused: PrSummary | undefined = rows[idx];

  // AI review (C3, decision 40): the ticked rows, or the whole current list when none is ticked.
  const [selected, setSelected] = useState<ReadonlySet<string>>(() => new Set());
  const [aiOpen, setAiOpen] = useState(false);
  const aiChoice = useAiEngineChoice();
  const toggleSelected = (key: string) =>
    setSelected((s) => {
      const next = new Set(s);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  const aiTargets = useMemo(() => {
    const ticked = rows.filter((p) => selected.has(p.prKey));
    return ticked.length > 0 ? { selected: true, prs: ticked } : { selected: false, prs: rows };
  }, [rows, selected]);

  const scrollRef = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_H,
    overscan: 8,
    initialRect: { width: 1000, height: 600 },
  });
  useEffect(() => {
    if (rows.length > 0) virtualizer.scrollToIndex(idx);
  }, [idx, rows.length, virtualizer]);

  const setSection = (s: Section) => {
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
    "inbox.next": () => setFocusIdx(Math.min(rows.length - 1, idx + 1)),
    "inbox.prev": () => setFocusIdx(Math.max(0, idx - 1)),
    "inbox.done": () => {
      if (focused) act(focused, { done: section !== "done" });
    },
    "inbox.snooze": () => {
      if (!focused) return;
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

  const choices = snoozeChoices(new Date(now));
  const snoozeButtons =
    section === "snoozed"
      ? [{ id: "unsnooze", label: "Unsnooze", body: { snooze: null } as LocalUpdate }]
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
                  <span data-prr="inbox.list.header.cell" />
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
                    {refine ? (
                      <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => setFilters(NO_FILTERS)} data-prr="inbox.list.state.empty.action">
                        Clear filters
                      </button>
                    ) : (
                      <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => sync.mutate()} data-prr="inbox.list.state.empty.action">
                        Refresh
                      </button>
                    )}
                  </div>
                </ListState>
              ) : (
                <div ref={scrollRef} className="flex-1 min-h-0 overflow-auto" data-ui="scroll" data-prr="inbox.list.scroll">
                  <div role="listbox" aria-label="Pull requests" className="relative w-full" style={{ height: virtualizer.getTotalSize() }} data-prr="inbox.list.rows">
                    {virtualizer.getVirtualItems().map((v) => {
                      const pr = rows[v.index];
                      if (!pr) return null;
                      return (
                        <Row
                          key={pr.prKey}
                          pr={pr}
                          ai={aiStatus.status(pr.prKey)}
                          index={v.index}
                          focused={v.index === idx}
                          now={now}
                          style={{ position: "absolute", top: 0, left: 0, right: 0, height: ROW_H, transform: `translateY(${v.start}px)` }}
                          onFocus={() => setFocusIdx(v.index)}
                          onOpen={() => openPr(pr)}
                          checked={selected.has(pr.prKey)}
                          onToggle={() => toggleSelected(pr.prKey)}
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
                      if (snoozeTarget) act(snoozeTarget, c.body);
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
            alignOffset={150}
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
            {(
              [
                ["done", "Done", "e"],
                ["snooze", "Snooze", "s"],
                ["tag", "Tag", "l"],
                ["approve", "Approve…", "⇧A"],
              ] as const
            ).map(([id, label, key]) => (
              <button key={id} type="button" disabled data-disabled="" className="btn sm" data-ui="button" data-size="sm" data-prr={`inbox.bulkbar.action.${id}`}>
                {label} <span className="kbd" data-ui="keycap" data-prr={`inbox.bulkbar.action.${id}.key`}>{key}</span>
              </button>
            ))}
          </div>
          {aiOpen && aiTargets.prs.length > 0 && <StartAiDialog prs={aiTargets.prs} origin="list" onClose={() => setAiOpen(false)} />}
        </section>
      </div>
    </>
  );
}
