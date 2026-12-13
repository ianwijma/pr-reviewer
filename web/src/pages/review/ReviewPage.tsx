import { useNavigate, useSearch } from "@tanstack/react-router";
import { useEffect, useMemo, useRef, useState } from "react";
import { ApiError } from "../../api/client";
import { useReviewSummary } from "../../api/ai";
import { useCluster } from "../../api/clusters";
import { useCommentWrites } from "../../api/comments";
import { PR_POLL_MS, usePr, usePrFiles, useSaveSettings, useSetViewed, useSettings, useAppState } from "../../api/hooks";
import type { DiffViewHandle } from "../../diff/DiffView";
import { countHunks, hunkRanges, type HunkRanges } from "../../diff/patch";
import type { DiffRangeKind } from "../../generated/DiffRangeKind";
import type { PrDetail } from "../../generated/PrDetail";
import type { Settings } from "../../generated/Settings";
import { useKeyHandlers, useScope } from "../../keys/KeysProvider";
import { useMetrics } from "../../metrics/useMetrics";
import { usePrefetchQueue, useQueueNav } from "../../queue/queue";
import { StaleMarker, type Freshness } from "../../shell/StaleMarker";
import { useNow } from "../../shell/time";
import { ChecksTab } from "./ChecksTab";
import { ConversationTab } from "./ConversationTab";
import { ReviewWriteContext, currentTarget, runFocusOp } from "./context";
import { FilesTab, type FilesActions } from "./FilesTab";
import { CheckoutBanner } from "./CheckoutBanner";
import { Header } from "./Header";
import {
  DEFAULT_TAB,
  REVIEW_TABS,
  applyPatches,
  lazyWanted,
  needsPatch,
  filterFiles,
  isViewed,
  nextUnviewed,
  prepareFiles,
  reviewTabs,
  stepFile,
  guidedOrder,
  hasConcernFiles,
  concernJumpTarget,
  toggleKey,
  treeGroups,
  visibleFiles,
  type ReviewTab,
} from "./model";
import { useLazyPatches } from "./lazyPatches";
import { TasksTab, type TaskRequest, type TasksActions } from "./TasksTab";
import { OverviewTab } from "./OverviewTab";
import { SecretsWarning } from "./SecretsWarning";
import { DraftTray } from "./DraftTray";
import { ChatProvider } from "./chatContext";
import { ChatDrawer } from "./ChatDrawer";
import { StaleDrafts } from "./StaleDrafts";
import { StartAiDialog } from "../ai/StartAiDialog";
import { MergeDialog } from "./MergeDialog";
import { SubmitDialog } from "./SubmitDialog";
import { viewerIsAuthor } from "./writeModel";
import type { ReviewVerdict } from "../../generated/ReviewVerdict";

/** Used until /api/state has loaded; the server's text (AppState.disclosureNote) wins. */
const DEFAULT_DISCLOSURE = "_Posted with prr · AI-assisted review_";

const SKELETON_WIDTHS =["60%", "40%", "80%", "55%"];

function Loading() {
  return (
    <div className="phead" aria-busy="true" aria-label="Loading pull request" data-prr="review.state.loading">
      <div className="p-2 flex flex-col gap-3" data-prr="review.state.loading.rows">
        {SKELETON_WIDTHS.map((w, i) => (
          <div key={i} className="skl" style={{ width: w }} data-ui="skeleton" data-prr="review.state.loading.row" />
        ))}
      </div>
    </div>
  );
}

function Failed({ error, onRetry }: { error: unknown; onRetry: () => void }) {
  return (
    <div className="m-3 p-2" role="alert" style={{ fontSize: 12 }} data-ui="notice" data-tone="bad" data-prr="review.state.error">
      <b data-prr="review.state.error.title">Could not load this pull request.</b>{" "}
      <span data-prr="review.state.error.message">{error instanceof Error ? error.message : "Unknown error"}</span>{" "}
      <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onRetry} data-prr="review.state.error.action">Retry</button>
    </div>
  );
}

function NotFound({ onBack }: { onBack: () => void }) {
  return (
    <div className="emp m-3" data-ui="empty" data-prr="review.state.not-found">
      <b data-prr="review.state.not-found.title">Pull request not found</b>
      <span data-prr="review.state.not-found.hint">It may have been deleted, or it is not in a repository you can see.</span>
      <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onBack} data-prr="review.state.not-found.action">Back to inbox</button>
    </div>
  );
}

/** Route component of `/pr/$key` (B1). The key is the M1 `pr_key`, already decoded by the router. */
export function ReviewPage({ prKey }: { prKey: string }) {
  useScope("review");
  const navigate = useNavigate();
  const pr = usePr(prKey);
  const back = () => void navigate({ to: "/inbox", search: { focus: prKey } } as never);
  const queue = useQueueNav(prKey);
  usePrefetchQueue(prKey);
  useKeyHandlers({ "review.back": back, "review.queue-next": queue.goNext, "review.queue-prev": queue.goPrev });

  let content: React.ReactNode;
  const fresh: Freshness = {
    updatedAt: pr.dataUpdatedAt,
    intervalMs: PR_POLL_MS,
    failures: pr.isRefetchError ? Math.max(1, pr.errorUpdateCount) : 0,
    onRefresh: () => void pr.refetch(),
  };
  if (pr.data) content = <ReviewLoaded key={prKey} prKey={prKey} detail={pr.data} fresh={fresh} />;
  else if (pr.isPending) content = <Loading />;
  else if (pr.error instanceof ApiError && pr.error.status === 404) content = <NotFound onBack={back} />;
  else content = <Failed error={pr.error} onRetry={() => void pr.refetch()} />;

  return (
    <div className="col" data-prr="review.body">
      {content}
    </div>
  );
}

function ReviewLoaded({ prKey, detail, fresh }: { prKey: string; detail: PrDetail; fresh: Freshness }) {
  const navigate = useNavigate();
  const search = useSearch({ strict: false }) as { tab?: unknown; cluster?: unknown };
  const tab: ReviewTab = reviewTabs(detail.caps).find((t) => t === search.tab) ?? DEFAULT_TAB;
  // Cluster mode (M7 A14): the Bulk screen opened this PR with `?cluster=<id>`; the tab links keep it.
  const clusterId = typeof search.cluster === "number" && search.cluster > 0 ? search.cluster : null;
  const clusterTitle = useCluster(clusterId).data?.summary?.title;
  const now = useNow(60_000);
  const metrics = useMetrics(prKey);
  const diffRef = useRef<DiffViewHandle>(null);

  const setTab = (t: ReviewTab) => void navigate({ to: "/pr/$key", params: { key: prKey }, search: { tab: t, ...(clusterId ? { cluster: clusterId } : {}) }, replace: true });
  const backToCluster = () => void navigate({ to: "/bulk/$id", params: { id: String(clusterId) } });

  // ---- settings (saved) ---------------------------------------------------------------------
  const settings = useSettings();
  const appState = useAppState();
  const save = useSaveSettings();
  const base = settings.data ?? appState.data?.settings;
  const eff: Settings | undefined = save.isPending && save.variables ? save.variables : base;
  const layout = eff?.diffLayout ?? "unified";
  const continuous = eff?.diffContinuous ?? false;
  const hideNoise = eff?.hideNoise ?? true;
  const hideWhitespace = eff?.hideWhitespace ?? false;
  const fileOrder = eff?.fileOrder ?? "concern";
  const update = (patch: Partial<Settings>) => {
    if (eff) save.mutate({ ...eff, ...patch });
  };

  // ---- data ---------------------------------------------------------------------------------
  const [range, setRange] = useState<DiffRangeKind>("all");
  const interdiffDisabled = !detail.myLastReviewSha
    ? "No earlier review of yours on this PR"
    : detail.myLastReviewSha === detail.headSha
      ? "Nothing changed since your review"
      : null;
  const wantSince = range === "sinceReview" && interdiffDisabled == null;
  const allQ = usePrFiles(prKey, detail.headSha, "all");
  const sinceQ = usePrFiles(prKey, detail.headSha, "sinceReview", wantSince);
  const sinceGone = wantSince && sinceQ.error instanceof ApiError && sinceQ.error.status === 404;
  const useSince = wantSince && !sinceGone;
  const active = useSince ? sinceQ : allQ;
  const resp = active.data;
  const rangeKind: DiffRangeKind = useSince ? "sinceReview" : "all";

  let rangeNotice: string | null = null;
  if (sinceGone) rangeNotice = "Your review commit no longer exists; showing all changes.";
  else if (useSince && resp?.range.compareStatus && resp.range.compareStatus !== "ahead") {
    rangeNotice = `The commits since your review are ${resp.range.compareStatus}: changes may include commits from the base branch.`;
  }

  // Lazy diffs (Bitbucket): the shown file and the next two fetch their patch; the rest wait until shown.
  const [currentPath, setCurrentPath] = useState<string | undefined>(undefined);
  const listed0 = resp?.files;
  // Guided file order (M6 10.5): by concern only while the summary for this head lists files per concern.
  const summaryData = useReviewSummary(prKey).data;
  const concernAvailable = !!summaryData && !summaryData.outdated && hasConcernFiles(summaryData.concernFiles ?? []);
  const concerns = useMemo(() => (concernAvailable ? (summaryData?.concerns ?? []) : []), [concernAvailable, summaryData]);
  const concernFiles = useMemo(() => (concernAvailable ? (summaryData?.concernFiles ?? []) : []), [concernAvailable, summaryData]);
  const order0 = useMemo(
    () => treeGroups(visibleFiles(prepareFiles(listed0 ?? [], false), hideNoise), fileOrder, concerns, concernFiles).flatMap((g) => g.files).map((p) => p.file),
    [listed0, hideNoise, fileOrder, concerns, concernFiles],
  );
  // "Since my review" fetches the two-commit diff (`from` = the reviewed head, C10).
  const sinceFrom = useSince ? (resp?.range.fromSha ?? detail.myLastReviewSha) : undefined;
  const shown = currentPath ?? order0[0]?.path;
  const lazy = useLazyPatches(prKey, detail.headSha, lazyWanted(order0, shown), sinceFrom);
  // The PR's own diff (base..head) still decides which lines take a comment: in the since range
  // only the shown file is fetched for it.
  const shownInAll = allQ.data?.files.find((f) => f.path === shown);
  const lazyPr = useLazyPatches(
    prKey,
    detail.headSha,
    sinceFrom && shown && shownInAll && needsPatch(shownInAll) ? [shown] : [],
    undefined,
  );
  const lazyAll = sinceFrom ? lazyPr : lazy;
  const files = useMemo(() => applyPatches(listed0 ?? [], lazy.results), [listed0, lazy.results]);
  const allFiles = useMemo(() => applyPatches(allQ.data?.files ?? [], lazyAll.results), [allQ.data, lazyAll.results]);

  const prepared = useMemo(() => prepareFiles(files, hideWhitespace), [files, hideWhitespace]);
  const groupsAll = useMemo(
    () => treeGroups(visibleFiles(prepared, hideNoise), fileOrder, concerns, concernFiles),
    [prepared, hideNoise, fileOrder, concerns, concernFiles],
  );
  const visible = useMemo(() => groupsAll.flatMap((g) => g.files), [groupsAll]);
  // Per concern, the files of its group in the Files tab (same grouping); unknown until the files load.
  const concernCounts = useMemo(() => {
    if (!concernAvailable || prepared.length === 0) return undefined;
    const groups = guidedOrder(visibleFiles(prepared, hideNoise), concerns, concernFiles);
    return concerns.map((_, i) => groups.find((g) => g.concern === i + 1)?.files.length ?? 0);
  }, [concernAvailable, prepared, hideNoise, concerns, concernFiles]);
  const [filter, setFilter] = useState("");
  const listedGroups = useMemo(
    () => groupsAll.map((g) => ({ ...g, files: filterFiles(g.files, filter) })).filter((g) => g.files.length > 0),
    [groupsAll, filter],
  );
  const listedFiles = useMemo(() => listedGroups.flatMap((g) => g.files), [listedGroups]);
  // The PR diff (base..head), whichever range is on screen: only lines inside its hunks take a comment.
  const prRanges = useMemo(() => {
    const m = new Map<string, HunkRanges>();
    for (const f of allFiles) if (f.patch && !f.binary) m.set(f.path, hunkRanges(f.patch));
    return m;
  }, [allFiles]);
  const noiseCount = useMemo(() => prepared.filter((f) => f.noise).length, [prepared]);

  const current = visible.find((f) => f.file.path === currentPath) ?? visible[0];
  const currentIndex = current ? visible.indexOf(current) : -1;
  const currentGroup = current ? groupsAll.find((g) => g.files.includes(current)) : undefined;
  const currentConcern = currentGroup?.concern != null ? { n: currentGroup.concern, title: currentGroup.title } : undefined;
  const [hunkIndex, setHunkIndex] = useState(0);
  const hunkCount = current?.patch ? countHunks(current.patch) : 0;
  const currentKey = current?.file.path;
  useEffect(() => setHunkIndex(0), [currentKey]);

  // Collapsed tree groups, kept in memory for this PR view. Moving to a file (j/k, a click elsewhere)
  // expands the group that holds it.
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(() => new Set());
  const toggleGroup = (key: string) => setCollapsed((c) => toggleKey(c, key));
  const currentGroupKey = currentGroup?.key;
  useEffect(() => {
    if (currentGroupKey == null) return;
    setCollapsed((c) => {
      if (!c.has(currentGroupKey)) return c;
      const next = new Set(c);
      next.delete(currentGroupKey);
      return next;
    });
  }, [currentKey, currentGroupKey]);

  const select = (path: string) => {
    setCurrentPath(path);
    setHunkIndex(0);
  };
  // Overview concern link: Files tab, ordered by concern, on the concern's first file.
  const openConcern = (index: number) => {
    const path = concernJumpTarget(visibleFiles(prepared, hideNoise), concerns, concernFiles, index);
    if (fileOrder !== "concern") update({ fileOrder: "concern" });
    if (path) select(path);
    setTab("files");
  };

  const setViewed = useSetViewed(prKey);
  const toggleViewed = (path: string, viewed: boolean) => {
    setViewed.mutate({ path, viewed });
    if (viewed) metrics.fileView(path);
  };
  const viewedNext = () => {
    if (!current) return;
    const path = current.file.path;
    if (!isViewed(current.file)) toggleViewed(path, true);
    const order = visible.map((f) => (f.file.path === path ? { ...f.file, viewed: "viewed" as const } : f.file));
    const next = nextUnviewed(order, path);
    if (next) select(next);
  };

  // ---- "updated" notice (B16) ---------------------------------------------------------------
  const [ackSha, setAckSha] = useState(detail.headSha);

  // ---- comments (M3) ------------------------------------------------------------------------
  const writes = useCommentWrites(prKey);
  const disclosureNote = appState.data?.disclosureNote ?? DEFAULT_DISCLOSURE;
  // Tasks (M4, Bitbucket only): a request opens the new-task form on the Tasks tab (g t, New task, a comment's Create task).
  const hasTasks = detail.caps.tasks;
  const [taskRequest, setTaskRequest] = useState<TaskRequest | null>(null);
  const tasksActions = useRef<TasksActions>(null);
  const requestRef = useRef<(commentId?: string) => void>(() => undefined);
  requestRef.current = (commentId) => {
    setTaskRequest((r) => ({ token: (r?.token ?? 0) + 1, commentId }));
    setTab("tasks");
  };
  const goTaskRef = useRef<(id: string) => void>(() => undefined);
  goTaskRef.current = (id) => {
    setTaskRequest((r) => ({ token: (r?.token ?? 0) + 1, focusId: id }));
    setTab("tasks");
  };
  const requestTask = useMemo(() => (commentId?: string) => requestRef.current(commentId), []);
  const clearTaskRequest = useMemo(() => () => setTaskRequest(null), []);
  const writeCtx = useMemo(
    () => ({
      prKey,
      writes,
      disclosureNote,
      createTask: hasTasks ? (id: string) => requestTask(id) : undefined,
      tasks: hasTasks ? detail.tasks : undefined,
      goToTask: hasTasks ? (id: string) => goTaskRef.current(id) : undefined,
    }),
    [prKey, writes, disclosureNote, hasTasks, requestTask, detail.tasks],
  );
  const filesActions = useRef<FilesActions>(null);
  const [prCommentToken, setPrCommentToken] = useState(0);
  const commentOnPr = () => {
    setPrCommentToken((n) => n + 1);
    if (tab !== "conversation") setTab("conversation");
  };

  // ---- keys (B19) ---------------------------------------------------------------------------
  const inFiles = tab === "files";
  const inTasks = tab === "tasks";
  const focusFileFilter = () => {
    if (inFiles) document.querySelector<HTMLElement>('[data-prr-focus="file-filter"]')?.focus();
  };
  const moveHunk = (delta: 1 | -1) => {
    if (inTasks) return tasksActions.current?.move(delta);
    if (!inFiles || hunkCount === 0) return;
    const next = Math.max(0, Math.min(hunkCount - 1, hunkIndex + delta));
    setHunkIndex(next);
    diffRef.current?.scrollToHunk(next);
  };
  const moveFile = (delta: 1 | -1) => {
    if (!inFiles) return;
    const path = stepFile(
      visible.map((f) => f.file),
      current?.file.path,
      delta,
    );
    if (path) select(path);
  };
  const toggleRange = () => {
    if (!inFiles || interdiffDisabled) return;
    setRange(rangeKind === "all" ? "sinceReview" : "all");
  };
  // Submit and merge dialogs (M3). They open only from a key or a click; nothing is sent until their own button.
  const [dialog, setDialog] = useState<{ kind: "submit"; verdict?: ReviewVerdict } | { kind: "merge" } | { kind: "ai" } | null>(null);
  const isOpen = detail.summary.state === "open";
  const own = viewerIsAuthor(detail);
  const openSubmit = (verdict?: ReviewVerdict) => isOpen && setDialog({ kind: "submit", verdict });
  const openVerdict = (verdict: ReviewVerdict) => !own && openSubmit(verdict);
  const openMerge = () => isOpen && setDialog({ kind: "merge" });
  const closeDialog = () => setDialog(null);
  useKeyHandlers({
    "review.submit": () => openSubmit(),
    "review.approve": () => openVerdict("approve"),
    "review.request-changes": () => openVerdict("requestChanges"),
    "review.merge": openMerge,
    "review.ai-review": () => isOpen && setDialog({ kind: "ai" }),
    "review.hunk-next": () => moveHunk(1),
    "review.hunk-prev": () => moveHunk(-1),
    "review.file-next": () => moveFile(1),
    "review.file-prev": () => moveFile(-1),
    ...Object.fromEntries(REVIEW_TABS.map((t, i) => [`review.tab.${i + 1}`, () => (t !== "tasks" || hasTasks) && setTab(t)])),
    // `g t`: a task on the focused comment, else on the PR (Bitbucket only, decision 105).
    // Without tasks the chord `g t` is not ours: the `t` after the `g` filters the files, as it always did.
    "review.task-new": () => (hasTasks ? (currentTarget("task")?.task ?? requestTask)() : focusFileFilter()),
    "review.viewed": () => inFiles && viewedNext(),
    "review.interdiff": toggleRange,
    "review.layout": () => inFiles && update({ diffLayout: layout === "unified" ? "split" : "unified" }),
    "review.whitespace": () => inFiles && update({ hideWhitespace: !hideWhitespace }),
    "review.noise": () => inFiles && update({ hideNoise: !hideNoise }),
    "review.filter": focusFileFilter,
    "review.github": () => {
      window.open(detail.url, "_blank", "noopener,noreferrer");
    },
    // Comments (M3). Each key only opens a box; nothing is sent until a button or Mod+Enter in the box.
    "review.comment": () => (inFiles ? filesActions.current?.comment() : commentOnPr()),
    "review.comment-file": () => inFiles && filesActions.current?.commentFile(),
    "review.comment-pr": commentOnPr,
    "review.suggest": () => inFiles && filesActions.current?.suggest(),
    "review.reply": () => runFocusOp("reply"),
    "review.resolve": () => (inTasks ? tasksActions.current?.toggle() : runFocusOp("resolve")),
    // `e`: the focused draft or task first; else the current AI finding (accept, then edit the draft).
    "review.edit": () => (inTasks ? tasksActions.current?.edit() : currentTarget("edit") || !inFiles ? runFocusOp("edit") : filesActions.current?.findingEdit()),
    // AI findings (M5, C6): the keys act on the findings rail of the Files tab.
    "review.finding-next": () => inFiles && filesActions.current?.findingNext(),
    "review.finding-prev": () => inFiles && filesActions.current?.findingPrev(),
    "review.accept": () => inFiles && filesActions.current?.findingAccept(),
    "review.dismiss": () => inFiles && filesActions.current?.findingDismiss(),
  });

  const filesState = active.isError && !resp ? "error" : !resp ? "loading" : "ready";
  const viewedDone = visible.filter((f) => isViewed(f.file)).length;

  return (
    <ReviewWriteContext.Provider value={writeCtx}>
    <ChatProvider
      onGoToFile={(path, line) => {
        select(path);
        setTab("files");
        if (line) window.setTimeout(() => diffRef.current?.scrollToLine(path, "right", line), 150);
      }}
    >
      <Header
        detail={detail}
        prKey={prKey}
        tab={tab}
        onTab={setTab}
        cluster={clusterId ? { title: clusterTitle ?? `#${clusterId}`, onBack: backToCluster } : undefined}
        now={now}
        viewed={{ done: viewedDone, total: visible.length }}
        updated={detail.headSha !== ackSha}
        onAckUpdated={() => setAckSha(detail.headSha)}
        onApprove={() => openVerdict("approve")}
        onRequestChanges={() => openVerdict("requestChanges")}
        onMerge={openMerge}
      />
      {tab !== "checks" && (
        <div className="flex items-center gap-2 empty:hidden" data-prr="review.freshness">
          <StaleMarker fresh={fresh} prr="review.freshness.stale" />
        </div>
      )}
      <CheckoutBanner prKey={prKey} />
      <SecretsWarning prKey={prKey} />
      {tab === "overview" && <OverviewTab detail={detail} now={now} prKey={prKey} onOpenConcern={openConcern} concernCounts={concernCounts} />}
      {tab === "conversation" && <ConversationTab detail={detail} now={now} onTab={setTab} focusToken={prCommentToken} />}
      {tab === "tasks" && (
        <TasksTab detail={detail} prKey={prKey} now={now} onTab={setTab} request={taskRequest} onRequestHandled={clearTaskRequest} actionsRef={tasksActions} />
      )}
      {tab === "checks" && (
        <ChecksTab
          detail={detail}
          fresh={fresh}
          files={allFiles}
          onOpenFile={(path) => {
            select(path);
            setTab("files");
          }}
        />
      )}
      {tab === "files" && (
        <FilesTab
          prKey={prKey}
          detail={detail}
          prepared={prepared}
          visible={visible}
          listed={listedFiles}
          groups={listedGroups}
          order={fileOrder}
          concernAvailable={concernAvailable}
          onOrder={(o) => update({ fileOrder: o })}
          collapsed={collapsed}
          onToggleGroup={toggleGroup}
          concern={currentConcern}
          noiseCount={noiseCount}
          filesState={filesState}
          onRetry={() => void active.refetch()}
          lazyStatus={lazy.status}
          onRetryPatch={lazy.retry}
          shown={resp?.shown ?? 0}
          changedFiles={resp?.changedFiles ?? 0}
          range={resp?.range}
          rangeKind={rangeKind}
          rangeNotice={rangeNotice}
          interdiffDisabled={interdiffDisabled}
          onRange={setRange}
          layout={layout}
          continuous={continuous}
          hideNoise={hideNoise}
          hideWhitespace={hideWhitespace}
          onLayout={(l) => update({ diffLayout: l })}
          onContinuous={() => update({ diffContinuous: !continuous })}
          onNoise={() => update({ hideNoise: !hideNoise })}
          onWhitespace={() => update({ hideWhitespace: !hideWhitespace })}
          current={current}
          currentIndex={currentIndex}
          onSelect={select}
          onVisibleFileChange={(path) => setCurrentPath(path)}
          onToggleViewed={toggleViewed}
          onViewedNext={viewedNext}
          filter={filter}
          onFilter={setFilter}
          hunk={{ index: hunkIndex, count: hunkCount }}
          diffRef={diffRef}
          actionsRef={filesActions}
          threads={detail.threads}
          prRanges={prRanges}
          now={now}
          onStartAi={isOpen ? () => setDialog({ kind: "ai" }) : undefined}
        />
      )}
      <StaleDrafts prKey={prKey} headSha={detail.headSha} />
      <DraftTray prKey={prKey} onSubmit={() => openSubmit()} />
      {dialog?.kind === "submit" && <SubmitDialog prKey={prKey} detail={detail} initialVerdict={dialog.verdict} onClose={closeDialog} />}
      {dialog?.kind === "merge" && <MergeDialog prKey={prKey} detail={detail} onClose={closeDialog} />}
      {dialog?.kind === "ai" && <StartAiDialog prs={[detail.summary]} origin="pr" onClose={closeDialog} />}
      <ChatDrawer prKey={prKey} />
    </ChatProvider>
    </ReviewWriteContext.Provider>
  );
}
