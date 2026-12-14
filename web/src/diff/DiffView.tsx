/**
 * DiffView: our own diff component (B7). The only module that imports `@pierre/diffs`.
 * Props and the ref API are ours, no library type leaks out. Virtualized through `CodeView`,
 * highlighted with the trimmed Shiki `prr` theme, themed through the bridge (themeBridge.ts).
 */
import { parseDiffFromFile, parsePatchFiles } from "@pierre/diffs";
import { CodeView } from "@pierre/diffs/react";
import type { CodeViewHandle, CodeViewItem, DiffLineAnnotation } from "@pierre/diffs/react";
import type { FileDiffContentsLoader } from "@pierre/diffs";
import { useCallback, useEffect, useImperativeHandle, useMemo, useRef, useSyncExternalStore, type ReactNode, type Ref } from "react";
import { langFor } from "./language";
import { hunkStarts, toGitPatch, type DiffFile } from "./patch";
import { useDiffThemeCss } from "./themeBridge";

export type { DiffFile } from "./patch";

export interface DiffAnnotationInput {
  path: string;
  /** `left` = old side (deletions), `right` = new side (additions). */
  side: "left" | "right";
  line: number;
  node: ReactNode;
}

export interface DiffViewHandle {
  scrollToHunk(index: number): void;
  scrollToFile(path: string): void;
  /** Bring a line of a file into view (the `]` / `[` finding keys). */
  scrollToLine(path: string, side: "left" | "right", line: number): void;
  hunkCount(path: string): number;
}

/** Both sides of a file as text; `null` = the side does not exist (added / removed file). */
export interface DiffFileSides {
  oldText: string | null;
  newText: string | null;
}

export interface DiffViewProps {
  files: DiffFile[];
  layout: "unified" | "split";
  /**
   * Fetches both sides of a file. Called lazily, only when the reader expands hidden context of that file.
   * A rejection leaves the patch as is (the separator shows the error).
   */
  loadFiles?: (file: DiffFile) => Promise<DiffFileSides>;
  /** Show this file whole, changes marked, from its full contents. */
  fullFile?: { path: string } & DiffFileSides;
  /** Continuous scroll: every file is an item. Otherwise only `currentPath` is shown. */
  continuous: boolean;
  currentPath?: string;
  annotations?: DiffAnnotationInput[];
  /** Continuous mode: the file at the top of the viewport changed. */
  onVisibleFileChange?: (path: string) => void;
  /**
   * Can GitHub place a comment on this line? The gutter "+" and line selection exist only where it says yes.
   * Omitted = every line.
   */
  commentable?: (path: string, side: "left" | "right", line: number) => boolean;
  /** Can GitHub take a comment on the lines `start`..`end` of one side? A range must lie inside one hunk. Omitted = yes. */
  commentableRange?: (path: string, side: "left" | "right", start: number, end: number) => boolean;
  /** The gutter "+" was clicked: comment on this line (or on the selected range it sits in). */
  onComment?: (range: DiffLineRange) => void;
  /** The line selection changed (click or drag on the line numbers); `null` = cleared. */
  onSelectionChange?: (range: DiffLineRange | null) => void;
  ref?: Ref<DiffViewHandle>;
}

/** A line or a range of lines of one file; `left` = old side, `right` = new side. */
export interface DiffLineRange {
  path: string;
  side: "left" | "right";
  start: number;
  end: number;
  endSide: "left" | "right";
}

type LibSide = "additions" | "deletions" | undefined;
const sideOf = (s: LibSide): "left" | "right" => (s === "deletions" ? "left" : "right");

type Meta = ReactNode;
type Parsed = NonNullable<ReturnType<typeof parsePatchFiles>[number]["files"][number]>;

const cache = new Map<string, Parsed | null>();

function parseFile(file: DiffFile): Parsed | null {
  const key = `${file.status}\0${file.oldPath ?? ""}\0${file.path}\0${file.patch}`;
  const hit = cache.get(key);
  if (hit !== undefined) return hit;
  let parsed: Parsed | null = null;
  try {
    parsed = parsePatchFiles(toGitPatch(file))[0]?.files[0] ?? null;
    if (parsed) {
      // Unlisted languages render as plain text instead of failing the highlighter.
      parsed.lang = (file.lang ?? langFor(file.path)) as typeof parsed.lang;
      parsed.cacheKey = key;
    }
  } catch {
    parsed = null;
  }
  if (cache.size > 400) cache.clear();
  cache.set(key, parsed);
  return parsed;
}

/** A whole-file diff: every unchanged line is context, so nothing is collapsed. */
const FULL_CONTEXT = 1_000_000;

function parseFull(file: DiffFile, sides: DiffFileSides): Parsed | null {
  try {
    const lang = (file.lang ?? langFor(file.path)) as Parsed["lang"];
    const parsed = parseDiffFromFile(
      sides.oldText === null ? null : { name: file.oldPath ?? file.path, contents: sides.oldText },
      sides.newText === null ? null : { name: file.path, contents: sides.newText },
      { context: FULL_CONTEXT },
    );
    parsed.lang = lang;
    return parsed;
  } catch {
    return null;
  }
}

/**
 * Options of the library's CodeView. Hunk separators carry the hidden-line count and expand controls
 * (`line-info`); the layout and item paddings are 0 so the first line sits right under the header
 * (the library defaults add 8px + 8px above the first row).
 */
export function buildDiffOptions(o: {
  layout: "unified" | "split";
  continuous: boolean;
  css: string;
  loadDiffFiles?: FileDiffContentsLoader;
  /** A pointer entered a line of a file (`path`, which side, line number). */
  onHover?: (path: string, side: "left" | "right", line: number) => void;
}) {
  const hover = o.onHover;
  return {
    ...(hover
      ? {
          onLineEnter: (p: { lineNumber: number; annotationSide?: LibSide }, ctx: { item: { id: string } }) =>
            hover(ctx.item.id, sideOf(p.annotationSide), p.lineNumber),
        }
      : {}),
    diffStyle: o.layout,
    lineDiffType: "word" as const,
    overflow: "scroll" as const,
    theme: "prr",
    themeType: "system" as const,
    diffIndicators: "classic" as const,
    hunkSeparators: "line-info" as const,
    // "+" in the gutter and drag-select on the line numbers: both start a comment (M3).
    enableGutterUtility: true,
    enableLineSelection: true,
    expansionLineCount: 20,
    layout: { paddingTop: 0, paddingBottom: 8, gap: 8 },
    itemMetrics: { paddingTop: 0 },
    disableFileHeader: !o.continuous,
    tokenizeMaxLineLength: 0,
    unsafeCSS: o.css,
    loadDiffFiles: o.loadDiffFiles,
  };
}

export function DiffView({
  files,
  layout,
  loadFiles,
  fullFile,
  continuous,
  currentPath,
  annotations,
  onVisibleFileChange,
  commentable,
  commentableRange,
  onComment,
  onSelectionChange,
  ref,
}: DiffViewProps) {
  const handle = useRef<CodeViewHandle<Meta, undefined> | null>(null);
  const commentRef = useRef(onComment);
  commentRef.current = onComment;
  const commentableRef = useRef(commentable);
  commentableRef.current = commentable;
  const rangeRef = useRef(commentableRange);
  rangeRef.current = commentableRange;
  // A range of one side must sit in one hunk; a range across both sides is checked at its two ends only.
  const canCommentRange = (r: DiffLineRange) =>
    canComment(r.path, r.side, r.start) &&
    canComment(r.path, r.endSide, r.end) &&
    (r.side !== r.endSide || r.start === r.end || (rangeRef.current?.(r.path, r.side, r.start, r.end) ?? true));
  const canComment = (path: string, side: "left" | "right", line: number) => commentableRef.current?.(path, side, line) ?? true;
  // Whether the line under the pointer takes a comment; the gutter "+" hides itself when it does not.
  const hoverStore = useMemo(() => {
    let ok = true;
    const listeners = new Set<() => void>();
    return {
      get: () => ok,
      set(next: boolean) {
        if (next === ok) return;
        ok = next;
        listeners.forEach((l) => l());
      },
      subscribe(l: () => void) {
        listeners.add(l);
        return () => void listeners.delete(l);
      },
    };
  }, []);
  const onHover = useCallback(
    (path: string, side: "left" | "right", line: number) => hoverStore.set(commentableRef.current?.(path, side, line) ?? true),
    [hoverStore],
  );
  const selectionRef = useRef<DiffLineRange | null>(null);
  const selectionCbRef = useRef(onSelectionChange);
  selectionCbRef.current = onSelectionChange;
  const css = useDiffThemeCss();
  const lastReported = useRef<string | undefined>(undefined);
  const version = useRef(0);
  // The library keeps the first loader it was given per option set; read the latest props through refs.
  const filesRef = useRef(files);
  filesRef.current = files;
  const loadRef = useRef(loadFiles);
  loadRef.current = loadFiles;

  const current = files.find((f) => f.path === currentPath) ?? files[0];

  const items = useMemo(() => {
    version.current += 1;
    const shown = continuous ? files : current ? [current] : [];
    const out: CodeViewItem<Meta>[] = [];
    for (const f of shown) {
      const fileDiff = fullFile && fullFile.path === f.path ? (parseFull(f, fullFile) ?? parseFile(f)) : parseFile(f);
      if (!fileDiff) continue;
      const mine: DiffLineAnnotation<Meta>[] = (annotations ?? [])
        .filter((a) => a.path === f.path)
        .map((a) => ({ side: a.side === "left" ? "deletions" : "additions", lineNumber: a.line, metadata: a.node }));
      out.push({ id: f.path, type: "diff", fileDiff, annotations: mine, version: version.current });
    }
    return out;
  }, [files, current, continuous, annotations, fullFile]);

  const hasLoader = !!loadFiles;
  const options = useMemo(
    () =>
      buildDiffOptions({
        layout,
        continuous,
        css,
        onHover,
        loadDiffFiles: hasLoader
          ? async (fileDiff) => {
              const f = filesRef.current.find((x) => x.path === fileDiff.name);
              const load = loadRef.current;
              if (!f || !load) throw new Error("no contents for " + fileDiff.name);
              const sides = await load(f);
              return {
                oldFile: sides.oldText === null ? null : { name: fileDiff.prevName ?? fileDiff.name, contents: sides.oldText },
                newFile: { name: fileDiff.name, contents: sides.newText ?? "" },
              };
            }
          : undefined,
      }),
    [layout, continuous, css, hasLoader, onHover],
  );

  useImperativeHandle(
    ref,
    () => ({
      scrollToHunk(index) {
        const f = continuous ? (files.find((x) => x.path === currentPath) ?? files[0]) : current;
        const start = f ? hunkStarts(f.patch)[index] : undefined;
        if (!f || !start) return;
        handle.current?.scrollTo({ type: "line", id: f.path, lineNumber: start.line, side: start.side, align: "start" });
      },
      scrollToFile(path) {
        handle.current?.scrollTo({ type: "item", id: path, align: "start" });
      },
      scrollToLine(path, side, line) {
        handle.current?.scrollTo({ type: "line", id: path, lineNumber: line, side: side === "left" ? "deletions" : "additions", align: "start" });
      },
      hunkCount(path) {
        const f = files.find((x) => x.path === path);
        return f ? hunkStarts(f.patch).length : 0;
      },
    }),
    [files, continuous, currentPath, current],
  );

  // Programmatic file changes (tree click, Shift+J / K, v): continuous mode scrolls to the file,
  // single mode starts at the top. A change reported by our own scroll handler is not scrolled again.
  const syncKey = `${continuous ? "c" : "s"}:${current?.path ?? ""}`;
  const lastSync = useRef("");
  const attach = useCallback(
    (node: CodeViewHandle<Meta, undefined> | null) => {
      handle.current = node;
      if (!node || lastSync.current === syncKey) return;
      lastSync.current = syncKey;
      if (continuous) {
        if (current && lastReported.current !== current.path) node.scrollTo({ type: "item", id: current.path, align: "start" });
      } else {
        node.scrollTo({ type: "position", position: 0 });
      }
    },
    [syncKey, continuous, current],
  );

  const onScroll = useCallback(() => {
    if (!continuous) return;
    const anchor = handle.current?.captureScrollAnchor();
    if (!anchor || anchor.type === "position") return;
    if (anchor.id !== lastReported.current) {
      lastReported.current = anchor.id;
      onVisibleFileChange?.(anchor.id);
    }
  }, [continuous, onVisibleFileChange]);

  const hookRoot = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const root = hookRoot.current;
    if (!root) return;
    const tag = () => tagLibraryDom(root);
    tag();
    const mo = new MutationObserver(tag);
    mo.observe(root, { childList: true, subtree: true });
    return () => mo.disconnect();
  }, []);

  return (
    <div ref={hookRoot} style={{ height: "100%" }} data-prr="review.viewer.diff.view">
      <CodeView<Meta>
        ref={attach as never}
        items={items}
        options={options}
        onScroll={onScroll}
        onSelectedLinesChange={(sel) => {
          let next: DiffLineRange | null = sel
            ? { path: sel.id, side: sideOf(sel.range.side), start: sel.range.start, end: sel.range.end, endSide: sideOf(sel.range.endSide ?? sel.range.side) }
            : null;
          // A selection that touches a line GitHub cannot take a comment on is dropped.
          if (next && !canCommentRange(next)) {
            handle.current?.clearSelectedLines();
            next = null;
          }
          selectionRef.current = next;
          selectionCbRef.current?.(next);
        }}
        renderGutterUtility={(getHoveredLine, item) => (
          <GutterButton
            store={hoverStore}
            onClick={() => {
              const hovered = getHoveredLine() as { lineNumber: number; side?: LibSide } | undefined;
              if (!hovered) return;
              const side = sideOf(hovered.side);
              if (!canComment(item.id, side, hovered.lineNumber)) return;
              const sel = selectionRef.current;
              // A click inside the selected range comments on the whole range.
              if (sel && sel.path === item.id && sel.start !== sel.end) {
                const lo = Math.min(sel.start, sel.end);
                const hi = Math.max(sel.start, sel.end);
                if (hovered.lineNumber >= lo && hovered.lineNumber <= hi) {
                  commentRef.current?.(sel);
                  return;
                }
              }
              commentRef.current?.({ path: item.id, side, start: hovered.lineNumber, end: hovered.lineNumber, endSide: side });
            }}
          />
        )}
        style={{ height: "100%", overflow: "auto" }}
        renderAnnotation={(...args) => args[0].metadata as ReactNode}
        renderHeaderMetadata={(item) => {
          const n = files.find((f) => f.path === item.id)?.notice;
          if (!n) return null;
          return (
            <span data-text="secondary" data-prr="review.viewer.diff.file-notice">
              {n.text}
              {n.href && (
                <>
                  {" "}
                  <a href={n.href} target="_blank" rel="noopener noreferrer" data-ui="link" data-prr="review.viewer.diff.file-notice.link">
                    Open on {n.forgeName ?? "GitHub"} ↗
                  </a>
                </>
              )}
            </span>
          );
        }}
      />
    </div>
  );
}

/** The gutter "+". Invisible (and inert) while the hovered line takes no comment. */
function GutterButton({ store, onClick }: { store: { get(): boolean; subscribe(l: () => void): () => void }; onClick: () => void }) {
  const ok = useSyncExternalStore(store.subscribe, store.get, store.get);
  return (
    <button
      type="button"
      aria-label="Add a comment on this line"
      title="Add a comment"
      hidden={!ok}
      style={{ position: "relative", zIndex: 4, display: ok ? "flex" : "none", alignItems: "center", justifyContent: "center", width: 18, height: 18, padding: 0, border: 0, borderRadius: 4, background: "var(--accent)", color: "var(--on-accent, #fff)", font: "700 13px/18px var(--font, sans-serif)", cursor: "pointer" }}
      onClick={onClick}
      data-prr="review.composer.gutter"
    >
      +
    </button>
  );
}

/**
 * The library builds its own scroll layers and one `diffs-container` per file with no hooks (B21).
 * Give each a hook; elements that already carry one (our annotation nodes) are left alone.
 */
function tagLibraryDom(root: HTMLElement) {
  for (const el of root.querySelectorAll("*")) {
    if (el.hasAttribute("data-prr")) continue;
    const tagName = el.tagName.toLowerCase();
    if (tagName === "diffs-container") el.setAttribute("data-prr", "review.viewer.diff.file");
    else if (tagName === "div") el.setAttribute("data-prr", "review.viewer.diff.layer");
  }
}
