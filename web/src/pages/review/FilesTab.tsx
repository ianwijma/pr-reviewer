import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState, type KeyboardEvent, type Ref } from "react";
import { useCreateDraft, useDrafts } from "../../api/drafts";
import { fetchFileSides, useFileSides, useReloadPr, type FileSidesRequest } from "../../api/hooks";
import { DiffView, type DiffAnnotationInput, type DiffFile, type DiffLineRange, type DiffViewHandle } from "../../diff/DiffView";
import { commentableLine, commentableRange, hunkStarts, type HunkRanges } from "../../diff/patch";
import type { DiffLayout } from "../../generated/DiffLayout";
import type { FileOrder } from "../../generated/FileOrder";
import type { DiffRange } from "../../generated/DiffRange";
import type { DiffRangeKind } from "../../generated/DiffRangeKind";
import type { PrDetail } from "../../generated/PrDetail";
import type { Thread } from "../../generated/Thread";
import { newSideLines, rangeTarget, targetLabel, type CommentTarget } from "./compose";
import { Composer } from "./Composer";
import { useOpenChat, useReportChatSelection } from "./chatContext";
import { useReviewWrite } from "./context";
import { DraftBox } from "./DraftBox";
import { FileTree } from "./FileTree";
import { FindingAnnotation } from "../../diff/FindingAnnotation";
import { useFindings } from "../../api/ai";
import type { FindingItem } from "../../generated/FindingItem";
import { DEFAULT_FILTERS, filterFindings, placeFindings, sortFindings, type FindingFilters } from "./findingsModel";
import { FindingsRail, useRailOpen } from "./FindingsRail";
import { registerAskCurrentFinding, useFindingActions } from "./useFindingActions";
import { forgeName } from "../inbox/ForgeLogo";
import {
  fileNotice,
  filesUrl,
  needsPatch,
  outdatedThreads,
  STATUS_CLASS,
  STATUS_LETTER,
  type PreparedFile,
  type TreeGroup,
} from "./model";
import type { LazyStatus } from "./lazyPatches";
import { Stat } from "./parts";
import { ThreadBox } from "./ThreadBox";

const activate = (fn: () => void) => (e: KeyboardEvent) => {
  if (e.key === "Enter" || e.key === " ") {
    e.preventDefault();
    fn();
  }
};

function Segment({
  prr,
  on,
  disabled,
  title,
  onClick,
  children,
}: {
  prr: string;
  on: boolean;
  disabled?: boolean;
  title?: string;
  onClick: () => void;
  children: string;
}) {
  return (
    <span
      className={on ? "on" : undefined}
      role="button"
      tabIndex={disabled ? -1 : 0}
      aria-pressed={on}
      aria-disabled={disabled ? "true" : undefined}
      data-selected={on ? "" : undefined}
      data-disabled={disabled ? "" : undefined}
      title={title}
      data-ui="segment"
      onClick={disabled ? undefined : onClick}
      onKeyDown={disabled ? undefined : activate(onClick)}
      data-prr={prr}
    >
      {children}
    </span>
  );
}

function ToggleChip({ prr, keyHint, onClick, children, title }: { prr: string; keyHint?: string; onClick: () => void; children: string; title?: string }) {
  return (
    <span
      className="chip outline cursor-pointer"
      role="button"
      tabIndex={0}
      title={title}
      data-ui="chip"
      data-tone="outline"
      onClick={onClick}
      onKeyDown={activate(onClick)}
      data-prr={prr}
    >
      {children}
      {keyHint && (
        <>
          {" "}
          <span className="kbd" data-ui="keycap" data-prr={`${prr}.key`}>{keyHint}</span>
        </>
      )}
    </span>
  );
}

function Notice({ prr, tone, children }: { prr: string; tone?: "warn" | "bad"; children: React.ReactNode }) {
  return (
    <div className="m-2 p-2" role="status" style={{ fontSize: 12 }} data-ui="notice" data-tone={tone} data-prr={prr}>
      {children}
    </div>
  );
}

export interface FilesTabProps {
  prKey: string;
  detail: PrDetail;
  /** All files of the current range, prepared (whitespace transform applied). */
  prepared: PreparedFile[];
  /** After the noise filter. */
  visible: PreparedFile[];
  /** After the text filter (what the tree lists). */
  listed: PreparedFile[];
  /** The tree's groups of `listed`: folders, or AI concerns in guided order. */
  groups: TreeGroup[];
  order: FileOrder;
  /** The latest summary for this head has concern files. */
  concernAvailable: boolean;
  onOrder: (o: FileOrder) => void;
  /** Keys of the tree groups that are collapsed, and the toggle. */
  collapsed: ReadonlySet<string>;
  onToggleGroup: (key: string) => void;
  /** The AI concern of the current file, when the tree is by concern. */
  concern: { n: number; title: string } | undefined;
  noiseCount: number;
  filesState: "loading" | "error" | "ready";
  onRetry: () => void;
  /** Lazy files (Bitbucket) whose patch is loading or failed. */
  lazyStatus: ReadonlyMap<string, LazyStatus>;
  onRetryPatch: (path: string) => void;
  shown: number;
  changedFiles: number;
  range: DiffRange | undefined;
  rangeKind: DiffRangeKind;
  rangeNotice: string | null;
  interdiffDisabled: string | null;
  onRange: (r: DiffRangeKind) => void;
  layout: DiffLayout;
  continuous: boolean;
  hideNoise: boolean;
  hideWhitespace: boolean;
  onLayout: (l: DiffLayout) => void;
  onContinuous: () => void;
  onNoise: () => void;
  onWhitespace: () => void;
  current: PreparedFile | undefined;
  currentIndex: number;
  onSelect: (path: string) => void;
  onVisibleFileChange: (path: string) => void;
  onToggleViewed: (path: string, viewed: boolean) => void;
  onViewedNext: () => void;
  filter: string;
  onFilter: (q: string) => void;
  hunk: { index: number; count: number };
  diffRef: Ref<DiffViewHandle>;
  /** What the keys `c`, Shift+C and `s` call. */
  actionsRef?: Ref<FilesActions>;
  threads: Thread[];
  /** Hunk ranges of the PR diff (base..head) per file: the only lines GitHub takes a comment on. */
  prRanges: ReadonlyMap<string, HunkRanges>;
  now: number;
  /**
   * Ask the AI about a finding (the Ask button and `Shift+.` with a finding current). Default: open the chat
   * drawer on that finding (`useOpenChat`).
   */
  onAsk?: (finding: FindingItem) => void;
  /** The "Start AI review" button of the findings rail (same as Shift+I). Omitted: the button is disabled. */
  onStartAi?: () => void;
}

/** Comment keys of the files tab (`c`, Shift+C, `s`) and the finding keys, called by the review page. */
export interface FilesActions {
  comment(): void;
  commentFile(): void;
  suggest(): void;
  /** `]` and `[`: the next or previous finding of the rail. */
  findingNext(): void;
  findingPrev(): void;
  /** Enter: accept the current finding to a draft. */
  findingAccept(): void;
  /** `d`: open the dismiss menu of the current finding. */
  findingDismiss(): void;
  /** `e`: accept the current finding and open its draft editor. Returns false when no finding is current. */
  findingEdit(): boolean;
  /** `Shift+.`: ask about the current finding. Returns false when no finding is current. */
  findingAsk(): boolean;
}

interface ComposerState {
  target: CommentTarget;
  suggest: boolean;
}

const NOTICE_TITLE = {
  binary: "Binary file not shown",
  tooLarge: "Diff too large to show here",
  noContent: "No content changes",
} as const;

/** GitHub lists at most this many files in a comparison (the range "since my review"). */
const COMPARE_FILE_CAP = 300;

function threadCounts(threads: Thread[]): Record<string, number> {
  const out: Record<string, number> = {};
  for (const t of threads) out[t.path] = (out[t.path] ?? 0) + 1;
  return out;
}

export function FilesTab(p: FilesTabProps) {
  const qc = useQueryClient();
  const cur = p.current;
  const forge = p.detail.summary.ref.forge;
  const forgeLabel = forgeName(forge);
  const caps = p.detail.caps;
  const githubFilesUrl = filesUrl(p.detail);

  // Contents of a file's two sides: the old side is the base, or the commit of my last review in the interdiff.
  const oldSha = p.rangeKind === "sinceReview" && p.range?.fromSha ? p.range.fromSha : p.detail.baseSha;
  const newSha = p.detail.headSha;
  const prKey = p.prKey;
  // Only when the reader expands hidden context (DiffView calls this lazily, once per file; react-query caches it).
  const loadFiles = useCallback(
    (f: DiffFile) => {
      const req: FileSidesRequest = { path: f.path, oldPath: f.oldPath, status: f.status, oldSha, newSha };
      return fetchFileSides(qc, prKey, req);
    },
    [qc, prKey, oldSha, newSha],
  );

  // Full-file view: per file, a toggle in the file header. Fetches only while it is on.
  const [fullPaths, setFullPaths] = useState<ReadonlySet<string>>(new Set());
  const curPath = cur?.file.path;
  const canFull = !!cur && !cur.file.binary && !!cur.patch && cur.file.status !== "added" && cur.file.status !== "removed";
  const fullOn = canFull && curPath !== undefined && fullPaths.has(curPath);
  const sides = useFileSides(
    prKey,
    cur && curPath ? { path: curPath, oldPath: cur.file.oldPath, status: cur.file.status, oldSha, newSha } : undefined,
    fullOn,
  );
  const fullFile = fullOn && sides.data && curPath ? { path: curPath, ...sides.data } : undefined;
  const toggleFull = () => {
    if (!curPath) return;
    const next = new Set(fullPaths);
    if (!next.delete(curPath)) next.add(curPath);
    setFullPaths(next);
  };
  // Memoized: DiffView re-parses and re-versions its items whenever these identities change.
  const diffFiles = useMemo<DiffFile[]>(() => {
    const out: DiffFile[] = [];
    for (const f of p.visible) {
      const base = { path: f.file.path, status: f.file.status, oldPath: f.file.oldPath };
      if (f.patch && !f.file.binary) {
        out.push({ ...base, patch: f.patch });
        continue;
      }
      // Continuous scroll lists a file without a text diff as a per-file notice (B15).
      const n = p.continuous ? fileNotice(f.file) : null;
      if (n) {
        out.push({ ...base, patch: "", notice: { text: NOTICE_TITLE[n], href: n === "noContent" ? undefined : githubFilesUrl, forgeName: forgeLabel } });
      } else if (p.continuous && needsPatch(f.file)) {
        // A lazy diff that has not arrived: the file keeps its place in the scroll.
        out.push({ ...base, patch: "", notice: { text: p.lazyStatus.get(f.file.path) === "error" ? "Could not load this diff" : "Loading diff…" } });
      }
    }
    return out;
  }, [p.visible, p.continuous, githubFilesUrl, p.lazyStatus]);
  // ---- comments (M3): composer, drafts, selection -------------------------------------------
  const rw = useReviewWrite();
  const draftsQ = useDrafts(prKey);
  const drafts = useMemo(() => (Array.isArray(draftsQ.data) ? draftsQ.data : []), [draftsQ.data]);
  const createDraft = useCreateDraft(prKey);
  const reloadPr = useReloadPr(prKey);
  const [composer, setComposer] = useState<ComposerState | null>(null);
  const [selection, setSelection] = useState<DiffLineRange | null>(null);
  // The chat drawer asks about this selection (`Shift+.`); it is cleared when the Files tab goes away.
  const reportChatSelection = useReportChatSelection();
  useEffect(() => () => reportChatSelection(null), [reportChatSelection]);

  // ---- AI findings (M5): rail, in-diff annotations, keys -------------------------------------
  const findingsQ = useFindings(prKey);
  const allFindings = useMemo(() => (Array.isArray(findingsQ.data) ? findingsQ.data : []), [findingsQ.data]);
  const [filters, setFilters] = useState<FindingFilters>(DEFAULT_FILTERS);
  const [railOpen, toggleRail] = useRailOpen();
  const fileOrder = useMemo(() => p.prepared.map((f) => f.file.path), [p.prepared]);
  const shownFindings = useMemo(() => sortFindings(filterFindings(allFindings, filters), fileOrder), [allFindings, filters, fileOrder]);
  const [curFindingId, setCurFindingId] = useState<number | null>(null);
  const curFinding = shownFindings.find((f) => f.id === curFindingId) ?? null;
  const openChat = useOpenChat();
  const askFinding = p.onAsk ?? ((f: FindingItem) => openChat({ finding: f }));
  const findingActions = useFindingActions(prKey, askFinding);
  const localDiff = useRef<DiffViewHandle | null>(null);
  const setDiffRef = useCallback(
    (h: DiffViewHandle | null) => {
      localDiff.current = h;
      const r = p.diffRef;
      if (typeof r === "function") r(h);
      else if (r) (r as { current: DiffViewHandle | null }).current = h;
    },
    [p.diffRef],
  );
  // Show a finding: select its file, then scroll to its line once that file is the current one.
  const [scrollToId, setScrollToId] = useState<number | null>(null);
  const goToFinding = (f: FindingItem) => {
    setCurFindingId(f.id);
    if (f.path !== curPath) p.onSelect(f.path);
    setScrollToId(f.id);
  };
  useEffect(() => {
    if (scrollToId == null) return;
    const f = allFindings.find((x) => x.id === scrollToId);
    if (!f) return setScrollToId(null);
    if (f.path !== curPath) return;
    setScrollToId(null);
    if (f.anchor === "line" && f.inDiff && f.endLine != null) {
      const line = f.endLine;
      const t = setTimeout(() => localDiff.current?.scrollToLine(f.path, f.side, line), 0);
      return () => clearTimeout(t);
    }
  }, [scrollToId, curPath, allFindings]);
  const stepFinding = (dir: 1 | -1) => {
    if (shownFindings.length === 0) return;
    const i = curFinding ? shownFindings.indexOf(curFinding) : -1;
    const next = i < 0 ? (dir === 1 ? 0 : shownFindings.length - 1) : (i + dir + shownFindings.length) % shownFindings.length;
    const target = shownFindings[next];
    if (target) goToFinding(target);
  };
  const latestFinding = useRef({ curFinding, findingActions });
  latestFinding.current = { curFinding, findingActions };
  useEffect(
    () =>
      registerAskCurrentFinding(() => {
        const { curFinding: f, findingActions: a } = latestFinding.current;
        if (!f) return false;
        a.ask(f);
        return true;
      }),
    [],
  );
  const placed = useMemo(() => placeFindings(shownFindings), [shownFindings]);
  const patchOf = useCallback((path: string) => p.visible.find((f) => f.file.path === path)?.patch ?? "", [p.visible]);

  const open = (target: CommentTarget, suggest = false) => {
    if (rw) setComposer({ target, suggest });
  };
  const openRange = (r: DiffLineRange, suggest = false) => open(rangeTarget(r), suggest);
  /** The line `c` acts on: the selection, else the first line of the current hunk. */
  const sinceReview = p.rangeKind === "sinceReview";
  const commentable = useCallback(
    (path: string, side: "left" | "right", line: number) => commentableLine(p.prRanges, sinceReview, path, side, line),
    [p.prRanges, sinceReview],
  );
  const commentableSpan = useCallback(
    (path: string, side: "left" | "right", start: number, end: number) =>
      commentableRange(p.prRanges, sinceReview, path, side, start, end),
    [p.prRanges, sinceReview],
  );
  const keyRange = ():DiffLineRange | null => {
    if (selection && selection.path === curPath) return selection;
    const start = cur?.patch ? hunkStarts(cur.patch)[p.hunk.index] : undefined;
    if (!cur || !start) return null;
    const side = start.side === "deletions" ? "left" : "right";
    if (!commentable(cur.file.path, side, start.line)) return null;
    return { path: cur.file.path, side, start: start.line, end: start.line, endSide: side };
  };
  useImperativeHandle(
    p.actionsRef,
    () => ({
      comment() {
        const r = keyRange();
        if (r) openRange(r);
      },
      commentFile() {
        if (cur && caps.fileComments) open({ subject: "file", path: cur.file.path });
      },
      suggest() {
        const r = keyRange();
        // Also without caps.suggestions: the server posts the block as a labelled code block (spec 7.3).
        if (r && rangeTarget(r).side === "right" && (rangeTarget(r).startSide ?? "right") === "right") openRange(r, true);
      },
      findingNext: () => stepFinding(1),
      findingPrev: () => stepFinding(-1),
      findingAccept() {
        if (curFinding) findingActions.accept(curFinding);
      },
      findingDismiss() {
        if (curFinding && curFinding.status === "open") findingActions.openMenu(curFinding, railOpen ? "rail" : "diff");
      },
      findingEdit() {
        if (!curFinding) return false;
        goToFinding(curFinding);
        findingActions.edit(curFinding);
        return true;
      },
      findingAsk() {
        if (!curFinding) return false;
        findingActions.ask(curFinding);
        return true;
      },
    }),
  );

  const draftOf = (t: CommentTarget) => ({
    subject: t.subject,
    path: t.path,
    side: t.side,
    line: t.line,
    startLine: t.startLine,
    startSide: t.startSide,
  });
  const composerNode = (c: ComposerState): React.ReactNode => {
    if (!rw) return null;
    const t = c.target;
    const canSuggest = t.subject === "line" && t.side === "right" && (t.startSide ?? "right") === "right";
    const seed = canSuggest ? (newSideLines(patchOf(t.path), t.startLine ?? t.line ?? 0, t.line ?? 0) ?? "") : undefined;
    return (
      <Composer
        title={`Comment on ${targetLabel(t)}`}
        disclosureNote={rw.disclosureNote}
        stashKey={`${prKey}|${targetLabel(t)}|${t.side ?? ""}`}
        suggestionSeed={seed}
        suggestAsCode={!caps.suggestions}
        startWithSuggestion={c.suggest}
        onDraft={async (body) => {
          await createDraft.mutateAsync({ ...draftOf(t), body, expectedHeadSha: newSha });
          setComposer(null);
        }}
        onPost={async (body) => {
          await rw.writes.post({ ...draftOf(t), body, expectedHeadSha: newSha });
          setComposer(null);
        }}
        onReload={reloadPr}
        onCancel={() => setComposer(null)}
      />
    );
  };

  const annotations = useMemo<DiffAnnotationInput[]>(() => {
    const inDiff = (path: string) => diffFiles.some((f) => f.path === path);
    const out: DiffAnnotationInput[] = p.threads
      .filter((t) => !t.outdated && t.line != null && inDiff(t.path))
      .map((t) => ({ path: t.path, side: t.side, line: t.line ?? 0, node: <ThreadBox thread={t} now={p.now} /> }));
    for (const d of drafts) {
      if (d.subject === "line" && d.line != null && inDiff(d.path)) {
        out.push({
          path: d.path,
          side: d.side ?? "right",
          line: d.line,
          node: <DraftBox draft={d} prKey={prKey} autoEdit={d.id === findingActions.editDraftId} onEditEnd={findingActions.clearEdit} />,
        });
      }
    }
    // AI findings inside the diff, at their end line (the library mounts them only near the viewport).
    for (const x of placed.inline) {
      if (!inDiff(x.path)) continue;
      out.push({
        path: x.path,
        side: x.side,
        line: x.line,
        node: <FindingAnnotation f={x.finding} actions={findingActions} current={x.finding.id === curFindingId} onAsk={askFinding} />,
      });
    }
    if (composer && composer.target.subject === "line" && composer.target.line != null && inDiff(composer.target.path)) {
      out.push({ path: composer.target.path, side: composer.target.side ?? "right", line: composer.target.line, node: composerNode(composer) });
    }
    return out;
    // composerNode closes over rw, createDraft and patchOf; they are stable or change with these deps.
  },[p.threads, diffFiles, p.now, drafts, composer, rw, prKey, patchOf, placed, findingActions, curFindingId, p.onAsk, openChat]);
  const topFindings = cur ? (placed.top.get(cur.file.path) ?? []) : [];
  const fileDrafts = cur ? drafts.filter((d) => d.subject === "file" && d.path === cur.file.path) : [];
  const fileComposer = composer && cur && composer.target.subject === "file" && composer.target.path === cur.file.path ? composer : null;
  const notice = cur ? fileNotice(cur.file) : null;
  const outdated = cur ? outdatedThreads(p.threads, cur.file.path) : [];
  const githubFiles = githubFilesUrl;
  // Continuous scroll shows files without a text diff inside the list; one-file mode shows them as the body.
  const perFile = p.continuous && diffFiles.length > 0;
  const empty = p.filesState === "ready" && p.prepared.length === 0;
  const allNoise = p.filesState === "ready" && p.prepared.length > 0 && p.visible.length === 0;

  let body: React.ReactNode;
  if (p.filesState === "loading") {
    body = (
      <div className="p-3 flex flex-col gap-3" aria-busy="true" aria-label="Loading files" data-prr="review.state.loading">
        {["80%", "60%", "70%", "90%", "55%", "75%"].map((w, i) => (
          <div key={i} className="skl" style={{ width: w }} data-ui="skeleton" data-prr="review.state.loading.row" />
        ))}
      </div>
    );
  } else if (p.filesState === "error") {
    body = (
      <div className="m-3 p-2" role="alert" style={{ fontSize: 12 }} data-ui="notice" data-tone="bad" data-prr="review.state.error">
        <b data-prr="review.state.error.title">Could not load the files.</b>{" "}
        <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={p.onRetry} data-prr="review.state.error.action">Retry</button>
      </div>
    );
  } else if (empty) {
    body = (
      <div className="emp" data-ui="empty" data-prr="review.state.empty">
        <b data-prr="review.state.empty.title">No changed files</b>
        <span data-prr="review.state.empty.hint">This pull request has no file changes{p.rangeKind === "sinceReview" ? " since your review" : ""}.</span>
      </div>
    );
  } else if (allNoise) {
    body = (
      <div className="emp" data-ui="empty" data-prr="review.state.noise">
        <b data-prr="review.state.noise.title">All {p.prepared.length} files are hidden as noise</b>
        <span data-prr="review.state.noise.hint">Lock files, generated and vendored files{p.hideWhitespace ? ", whitespace-only files" : ""}.</span>
        <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={p.onNoise} data-prr="review.state.noise.action">Show them</button>
      </div>
    );
  } else if (!perFile && cur && needsPatch(cur.file)) {
    // Lazy diff (Bitbucket): the patch of this file is on its way.
    body =
      p.lazyStatus.get(cur.file.path) === "error" ? (
        <div className="m-3 p-2" role="alert" style={{ fontSize: 12 }} data-ui="notice" data-tone="bad" data-prr="review.viewer.patch-error">
          <b data-prr="review.viewer.patch-error.title">Could not load this diff.</b>{" "}
          <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => p.onRetryPatch(cur.file.path)} data-prr="review.viewer.patch-error.action">Retry</button>
        </div>
      ) : (
        <div className="p-3 flex flex-col gap-3" aria-busy="true" aria-label="Loading diff" data-prr="review.viewer.patch-loading">
          {["80%", "60%", "70%"].map((w, i) => (
            <div key={i} className="skl" style={{ width: w }} data-ui="skeleton" data-prr="review.viewer.patch-loading.row" />
          ))}
        </div>
      );
  } else if (!perFile && cur && notice) {
    body = (
      <div className="emp" data-ui="empty" data-prr="review.viewer.notice">
        <b data-prr="review.viewer.notice.title">{NOTICE_TITLE[notice]}</b>
        <span data-prr="review.viewer.notice.hint">
          {notice === "tooLarge" ? `${forgeLabel} did not return a patch for this file.` : notice === "binary" ? "There is no text diff for this file." : "The file was renamed or its mode changed."}
        </span>
        {notice !== "noContent" && (
          <a className="btn sm" href={githubFiles} target="_blank" rel="noopener noreferrer" data-ui="button" data-size="sm" data-prr="review.viewer.notice.action">
            Open on {forgeLabel} ↗
          </a>
        )}
      </div>
    );
  } else if (!perFile && cur && !cur.patch) {
    body = (
      <div className="emp" data-ui="empty" data-prr="review.viewer.notice">
        <b data-prr="review.viewer.notice.title">Only whitespace changes</b>
        <span data-prr="review.viewer.notice.hint">Whitespace is hidden. Press w to show these changes.</span>
        <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={p.onWhitespace} data-prr="review.viewer.notice.action">Show whitespace</button>
      </div>
    );
  } else {
    body = (
      <DiffView
        ref={setDiffRef}
        files={diffFiles}
        layout={p.layout}
        loadFiles={loadFiles}
        fullFile={fullFile}
        continuous={p.continuous}
        currentPath={cur?.file.path}
        annotations={annotations}
        commentable={commentable}
        commentableRange={commentableSpan}
        onVisibleFileChange={p.onVisibleFileChange}
        onComment={(r) => openRange(r)}
        onSelectionChange={(r) => {
          setSelection(r);
          reportChatSelection(r);
        }}
      />
    );
  }

  return (
    <>
      <div className="grid files" data-prr="review.grid">
        <FileTree
          groups={p.groups}
          order={p.order}
          concernAvailable={p.concernAvailable}
          onOrder={p.onOrder}
          collapsed={p.collapsed}
          onToggleGroup={p.onToggleGroup}
          fileCount={p.listed.length}
          currentPath={cur?.file.path}
          threadCounts={threadCounts(p.threads)}
          noiseCount={p.noiseCount}
          noiseHidden={p.hideNoise}
          totalFiles={p.prepared.length}
          filter={p.filter}
          onFilter={p.onFilter}
          onSelect={p.onSelect}
          onToggleViewed={p.onToggleViewed}
          onToggleNoise={p.onNoise}
          viewedLocal={!caps.viewedFiles}
        />

        <div className="viewer" data-surface="panel" data-prr="review.viewer">
          <div className="dtool" data-prr="review.viewer.toolbar">
            <div className="seg" role="group" aria-label="Diff layout" data-ui="segmented" data-prr="review.viewer.toolbar.layout">
              <Segment prr="review.viewer.toolbar.layout.option" on={p.layout === "unified"} onClick={() => p.onLayout("unified")}>Unified</Segment>
              <Segment prr="review.viewer.toolbar.layout.option" on={p.layout === "split"} onClick={() => p.onLayout("split")}>Split</Segment>
            </div>
            <span className="kbd" data-ui="keycap" data-prr="review.viewer.toolbar.layout.key">u</span>
            <div className="seg" role="group" aria-label="Range" data-ui="segmented" data-prr="review.viewer.toolbar.range">
              <Segment prr="review.viewer.toolbar.range.option" on={p.rangeKind === "all"} onClick={() => p.onRange("all")}>All</Segment>
              <Segment
                prr="review.viewer.toolbar.range.option"
                on={p.rangeKind === "sinceReview"}
                disabled={p.interdiffDisabled != null}
                title={p.interdiffDisabled ?? undefined}
                onClick={() => p.onRange("sinceReview")}
              >
                {p.detail.myLastReviewSha ? `Since my review at ${p.detail.myLastReviewSha.slice(0, 7)}` : "Since my review"}
              </Segment>
            </div>
            <span className="kbd" data-ui="keycap" data-prr="review.viewer.toolbar.range.key">i</span>
            <ToggleChip prr="review.viewer.toolbar.whitespace" keyHint="w" onClick={p.onWhitespace}>
              {p.hideWhitespace ? "Whitespace hidden" : "Whitespace shown"}
            </ToggleChip>
            <ToggleChip prr="review.viewer.toolbar.noise" keyHint="h" onClick={p.onNoise}>
              {p.hideNoise ? "Noise hidden" : "Noise shown"}
            </ToggleChip>
            <ToggleChip prr="review.viewer.toolbar.continuous" onClick={p.onContinuous} title="One file at a time, or all files in one scroll">
              {p.continuous ? "Continuous scroll" : "One file at a time"}
            </ToggleChip>
            <span className="spacer flex-1" data-prr="review.viewer.toolbar.spacer" />
            <span data-text="secondary" style={{ fontSize: 12 }} data-prr="review.viewer.toolbar.hunk-position">
              {p.hunk.count > 0 ? `Hunk ${p.hunk.index + 1}/${p.hunk.count}` : "No hunks"}
            </span>
            <span className="kbd" data-ui="keycap" data-prr="review.viewer.toolbar.hunk-key">j</span>
            <span className="kbd" data-ui="keycap" data-prr="review.viewer.toolbar.hunk-key">k</span>
            <button type="button" className="btn sm soft" data-ui="button" data-variant="soft" data-size="sm" disabled={!cur} onClick={p.onViewedNext} data-prr="review.viewer.toolbar.viewed-next">
              Viewed, next file <span className="kbd" data-ui="keycap" data-prr="review.viewer.toolbar.viewed-next.key">v</span>
            </button>
          </div>

          {p.rangeNotice && <Notice prr="review.viewer.range-notice" tone="warn">{p.rangeNotice}</Notice>}
          {p.shown < p.changedFiles && p.rangeKind === "all" && (
            <Notice prr="review.viewer.paging-notice" tone="warn">
              {p.shown.toLocaleString("en-US")} of {p.changedFiles.toLocaleString("en-US")} files shown.{" "}
              <a href={githubFiles} target="_blank" rel="noopener noreferrer" data-ui="link" data-prr="review.viewer.paging-notice.link">Open on {forgeLabel} ↗</a>
            </Notice>
          )}
          {forge === "github" && p.rangeKind === "sinceReview" && p.shown >= COMPARE_FILE_CAP && (
            <Notice prr="review.viewer.compare-notice" tone="warn">
              {p.shown.toLocaleString("en-US")} of at most {Math.max(p.changedFiles, p.shown).toLocaleString("en-US")} files shown: GitHub lists
              at most {COMPARE_FILE_CAP} files in a comparison.{" "}
              <a href={githubFiles} target="_blank" rel="noopener noreferrer" data-ui="link" data-prr="review.viewer.compare-notice.link">Open on GitHub ↗</a>
            </Notice>
          )}

          {cur && (
            <div className="fhead" data-prr="review.viewer.file-header">
              <span className={`st ${STATUS_CLASS[cur.file.status]}`} data-status={cur.file.status} data-prr="review.viewer.file-header.status">{STATUS_LETTER[cur.file.status]}</span>
              <span className="mono" style={{ fontWeight: 600 }} data-prr="review.viewer.file-header.path">
                {cur.file.oldPath && cur.file.oldPath !== cur.file.path ? `${cur.file.oldPath} → ${cur.file.path}` : cur.file.path}
              </span>
              <Stat add={cur.file.additions} del={cur.file.deletions} prr="review.viewer.file-header" />
              {cur.file.viewed === "dismissed" && (
                <span className="chip outline" data-ui="chip" data-tone="outline" title={caps.viewedFiles ? undefined : "Saved in prr only"} data-prr="review.viewer.file-header.dismissed">changed since viewed</span>
              )}
              <span className="spacer flex-1" data-prr="review.viewer.file-header.spacer" />
              {fullOn && sides.isError && (
                <span data-text="secondary" style={{ fontSize: 12 }} role="status" data-prr="review.file.fullfile-error">
                  Full file not available, showing the patch
                </span>
              )}
              {canFull && (
                <button
                  type="button"
                  className="btn sm soft"
                  data-ui="button"
                  data-variant="soft"
                  data-size="sm"
                  aria-pressed={fullOn}
                  data-selected={fullOn ? "" : undefined}
                  title="Show the whole file with the changes marked"
                  onClick={toggleFull}
                  data-prr="review.file.action.fullfile"
                >
                  {fullOn ? (sides.isPending ? "Loading file…" : "Changes only") : "Full file"}
                </button>
              )}
              {rw && caps.fileComments && (
                <button
                  type="button"
                  className="btn sm"
                  data-ui="button"
                  data-size="sm"
                  onClick={() => open({ subject: "file", path: cur.file.path })}
                  data-prr="review.file.action.comment"
                >
                  Comment on file <span className="kbd" data-ui="keycap" data-prr="review.file.action.comment.key">⇧C</span>
                </button>
              )}
              {(() => {
                const text = `File ${p.currentIndex + 1} of ${p.visible.length}${p.concern ? ` · concern ${p.concern.n}: ${p.concern.title}` : ""}`;
                return (
                  <span
                    data-text="secondary"
                    title={text}
                    style={{ fontSize: 12, minWidth: 0, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}
                    data-prr="review.viewer.file-header.position"
                  >
                    {text}
                  </span>
                );
              })()}
            </div>
          )}

          {topFindings.length > 0 && (
            <div className="filec" data-prr="review.viewer.file-findings">
              {topFindings.map((f) => (
                <FindingAnnotation key={f.id} f={f} actions={findingActions} current={f.id === curFindingId} onAsk={askFinding} placement="top" />
              ))}
            </div>
          )}

          {(fileComposer || fileDrafts.length > 0) && (
            <div className="filec" data-prr="review.viewer.file-comments">
              {fileDrafts.map((d) => (
                <DraftBox key={d.id} draft={d} prKey={prKey} autoEdit={d.id === findingActions.editDraftId} onEditEnd={findingActions.clearEdit} />
              ))}
              {fileComposer && composerNode(fileComposer)}
            </div>
          )}

          {outdated.length > 0 && (
            <div className="outdated" data-prr="review.viewer.outdated">
              {outdated.map((t) => (
                <ThreadBox key={t.id} thread={t} now={p.now} prr="review.viewer.outdated.thread" variant="outdated" />
              ))}
            </div>
          )}

          <div className="dscroll diff" data-ui="scroll" data-prr="review.viewer.diff">
            {body}
          </div>
        </div>

        <FindingsRail
          all={allFindings}
          shown={shownFindings}
          filters={filters}
          onFilters={setFilters}
          currentId={curFinding?.id ?? null}
          onSelect={goToFinding}
          actions={findingActions}
          onAsk={askFinding}
          state={findingsQ.isError ? "error" : findingsQ.isPending ? "loading" : "ready"}
          open={railOpen}
          onToggle={toggleRail}
          startSlot={
            <button
              type="button"
              className="btn sm ai"
              data-ui="button"
              data-variant="ai"
              data-size="sm"
              disabled={!p.onStartAi}
              data-disabled={p.onStartAi ? undefined : ""}
              onClick={p.onStartAi}
              data-prr="review.findings.engine-row.start"
            >
              Start AI review…{" "}
              <span className="kbd" data-ui="keycap" data-prr="review.findings.engine-row.start.key">⇧I</span>
            </button>
          }
        />
      </div>
    </>
  );
}
