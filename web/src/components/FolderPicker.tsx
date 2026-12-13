import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { fsApi } from "../api/checkout";
import { ApiError } from "../api/client";
import type { FsDir } from "../generated/FsDir";
import { useScope } from "../keys/KeysProvider";
import "./folderPicker.css";

/** `/a/b` to `[{name:"/",path:"/"},{name:"a",path:"/a"},{name:"b",path:"/a/b"}]`. */
export function breadcrumbs(path: string): Array<{ name: string; path: string }> {
  const out = [{ name: "/", path: "/" }];
  let acc = "";
  for (const seg of path.split("/").filter(Boolean)) {
    acc += `/${seg}`;
    out.push({ name: seg, path: acc });
  }
  return out;
}

/** The folder above `path` (null at the root). */
export function parentOf(path: string): string | null {
  if (!path || path === "/") return null;
  const i = path.lastIndexOf("/");
  return i <= 0 ? "/" : path.slice(0, i);
}

/** Folders whose name contains `filter` (case-insensitive). An empty filter keeps all. */
export function filterDirs(dirs: FsDir[], filter: string): FsDir[] {
  const f = filter.trim().toLowerCase();
  return f ? dirs.filter((d) => d.name.toLowerCase().includes(f)) : dirs;
}

/** Index of the first folder after `from` (wrapping) whose name starts with `prefix`; -1 when none. */
export function typeAheadIndex(names: string[], prefix: string, from: number): number {
  const p = prefix.toLowerCase();
  if (!p || names.length === 0) return -1;
  for (let k = 0; k < names.length; k++) {
    const n = names.length;
    const i = (((from + 1 + k) % n) + n) % n;
    if (names[i]!.toLowerCase().startsWith(p)) return i;
  }
  return -1;
}

type Problem = { kind: "missing" | "denied" | "other"; title: string };

/** Sorts a failed listing by the server's stable error `code` (`GET /api/fs/dirs`), never by its message. */
export function classifyError(e: unknown): Problem {
  const code = e instanceof ApiError && e.body && typeof e.body === "object" ? (e.body as { code?: unknown }).code : undefined;
  switch (code) {
    case "fsNotFound":
      return { kind: "missing", title: "Folder not found" };
    case "fsDenied":
      return { kind: "denied", title: "No access to this folder" };
    case "fsNotFolder":
      return { kind: "other", title: "That is not a folder" };
    case "fsRelative":
      return { kind: "other", title: "Enter a full path" };
    default:
      return { kind: "other", title: "Could not read this folder" };
  }
}

/** One format for every row, e.g. "13 Dec 2026, 16:28" (the order follows the browser's language). */
export function formatModified(sec: number | null): string {
  if (sec == null) return "";
  return new Date(sec * 1000).toLocaleString(undefined, { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" });
}

type IconName = "back" | "up" | "home" | "edit" | "folder" | "search" | "alert" | "close";
const ICONS: Record<IconName, string> = {
  back: "M15 5l-7 7 7 7",
  up: "M5 15l7-7 7 7",
  home: "M4 11l8-7 8 7M6 10v9h4v-5h4v5h4v-9",
  edit: "M4 20h4L19 9l-4-4L4 16v4zM13 7l4 4",
  folder: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z",
  search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4",
  alert: "M12 4l9 16H3L12 4zM12 10v4M12 17.5v.01",
  close: "M6 6l12 12M18 6L6 18",
};
function Icon({ name, prr, size = 16 }: { name: IconName; prr: string; size?: number }) {
  const filled = name === "folder";
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} aria-hidden="true" focusable="false" className="fpicon" data-prr={`${prr}.icon`}>
      <path
        d={ICONS[name]}
        fill={filled ? "currentColor" : "none"}
        fillOpacity={filled ? 0.9 : undefined}
        stroke={filled ? "none" : "currentColor"}
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
        data-prr={`${prr}.icon.path`}
      />
    </svg>
  );
}

/**
 * Folder chooser dialog, in the style of a desktop file picker (native modal, Escape closes).
 * Mount it while open; it starts at `initialPath` (or the home folder).
 *
 * Mouse: click selects, double-click opens, breadcrumbs and Back/Up/Home navigate.
 * Keyboard: arrows move, Enter or Right opens, Backspace or Left goes up, type to jump to a name,
 * Ctrl+L edits the path, Ctrl+F filters, Alt+Left goes back, Alt+Up goes up.
 * "Select folder" takes the selected folder, or the open one when nothing is selected.
 */
export function FolderPicker(props: {
  initialPath?: string | null;
  title?: string;
  onChoose: (path: string) => void;
  onClose: () => void;
  prr: string;
}) {
  const { prr } = props;
  const uid = useId();
  const ref = useRef<HTMLDialogElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const crumbsRef = useRef<HTMLOListElement>(null);
  const pathInput = useRef<HTMLInputElement>(null);
  const filterInput = useRef<HTMLInputElement>(null);
  const focused = useRef(false);
  const typed = useRef({ text: "", at: 0 });
  useScope("overlay");

  const [path, setPath] = useState<string | null>(props.initialPath?.startsWith("/") ? props.initialPath : null);
  const [back, setBack] = useState<string[]>([]);
  const [hidden, setHidden] = useState(false);
  const [filter, setFilter] = useState("");
  const [sel, setSel] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState("");

  const dirs = useQuery({
    queryKey: ["fs", "dirs", path, hidden],
    queryFn: () => fsApi.dirs(path, hidden),
    retry: false,
    placeholderData: keepPreviousData,
  });
  const loaded = dirs.data && !dirs.isPlaceholderData ? dirs.data : null;
  // The server answers with the real path (`~` and `..` expanded, symlinks resolved): show that one, keep asking with ours.
  const here = dirs.data?.path ?? path ?? "";
  const up = dirs.data?.parent ?? parentOf(here);
  const problem = dirs.isError ? classifyError(dirs.error) : null;
  // While the next folder loads the previous rows stay (dimmed, not interactive) so the list does not flash.
  const stale = !!dirs.data && dirs.isPlaceholderData;
  const rows = useMemo(() => (dirs.data ? filterDirs(dirs.data.dirs, filter) : []), [dirs.data, filter]);
  const names = rows.map((r) => r.name);
  const selIndex = sel == null ? -1 : names.indexOf(sel);
  const join = (name: string) => `${here === "/" ? "" : here}/${name}`;
  const rowId = (i: number) => `${uid}-row-${i}`;
  const title = props.title && props.title !== "Choose folder" ? props.title : null;

  // Focus goes back to whatever opened the dialog (the Browse button), also when the parent just unmounts us.
  const opener = useRef<HTMLElement | null>(null);
  useEffect(() => {
    const d = ref.current;
    if (!opener.current && document.activeElement instanceof HTMLElement && document.activeElement !== document.body) opener.current = document.activeElement;
    if (d && !d.open) {
      if (typeof d.showModal === "function") d.showModal();
      else d.setAttribute("open", "");
    }
    return () => {
      const o = opener.current;
      if (o?.isConnected) queueMicrotask(() => o.focus({ preventScroll: true }));
    };
  }, []);
  /** Close the native dialog (its `close` event reports to the parent); `then` runs after, for a choice. */
  const done = useRef(false);
  const finish = (then?: () => void) => {
    done.current = true;
    const d = ref.current;
    if (d?.open && typeof d.close === "function") d.close();
    then ? then() : props.onClose();
  };

  /** Go to `to`; `select` is the folder to highlight there (the one we came out of when going up). */
  const go = (to: string, select: string | null = null) => {
    if (to === here && !problem) return;
    if (here) setBack((b) => [...b.slice(-49), here]);
    setPath(to);
    setSel(select);
    setFilter("");
    setEditing(false);
  };
  const goUp = () => {
    if (up) go(up, here.split("/").filter(Boolean).pop() ?? null);
  };
  const goBack = () => {
    const prev = back[back.length - 1];
    if (prev === undefined) return;
    setBack((b) => b.slice(0, -1));
    setPath(prev);
    setSel(null);
    setFilter("");
    setEditing(false);
  };

  // After a listing arrives, focus goes back to the list unless the user is working in a field.
  useEffect(() => {
    if (!loaded) return;
    const a = document.activeElement;
    const d = ref.current;
    if (!focused.current) {
      focused.current = true;
      listRef.current?.focus();
    } else if (!a || a === document.body || a === d || (d && !d.contains(a)) || a === listRef.current) listRef.current?.focus();
  }, [loaded]);

  useEffect(() => {
    if (editing) {
      pathInput.current?.focus();
      pathInput.current?.select();
    }
  }, [editing]);

  useEffect(() => {
    const el = crumbsRef.current;
    if (el) el.scrollLeft = el.scrollWidth;
  }, [here, editing]);

  useEffect(() => {
    if (selIndex >= 0) document.getElementById(rowId(selIndex))?.scrollIntoView({ block: "nearest" });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selIndex]);

  const move = (i: number) => {
    const n = names.length;
    if (n === 0) return;
    setSel(names[Math.max(0, Math.min(n - 1, i))] ?? null);
  };
  const openSelected = () => {
    if (selIndex >= 0) go(join(names[selIndex]!));
  };

  const onListKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.ctrlKey || e.metaKey || e.altKey || stale) return;
    const k = e.key;
    if (k === "ArrowDown") move(selIndex < 0 ? 0 : selIndex + 1);
    else if (k === "ArrowUp") move(selIndex < 0 ? names.length - 1 : selIndex - 1);
    else if (k === "PageDown") move(selIndex < 0 ? 0 : selIndex + 8);
    else if (k === "PageUp") move(selIndex < 0 ? 0 : selIndex - 8);
    else if (k === "Home") move(0);
    else if (k === "End") move(names.length - 1);
    else if (k === "Enter" || k === "ArrowRight") openSelected();
    else if (k === "Backspace" || k === "ArrowLeft") goUp();
    else if (k.length === 1 && k !== " ") {
      const now = Date.now();
      const t = typed.current;
      t.text = now - t.at < 800 ? t.text + k : k;
      t.at = now;
      // The same letter pressed again cycles through the names that start with it.
      const same = t.text.length > 1 && [...t.text].every((c) => c === t.text[0]);
      const i = typeAheadIndex(names, same ? t.text[0]! : t.text, same ? selIndex : selIndex - 1);
      if (i >= 0) setSel(names[i]!);
    } else return;
    e.preventDefault();
  };

  const onDialogKey = (e: KeyboardEvent<HTMLDialogElement>) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "l") {
      setDraft(here);
      setEditing(true);
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") filterInput.current?.focus();
    else if (e.altKey && e.key === "ArrowLeft") goBack();
    else if (e.altKey && e.key === "ArrowUp") goUp();
    else return;
    e.preventDefault();
  };

  const target = selIndex >= 0 ? join(names[selIndex]!) : here;
  const targetName = selIndex >= 0 ? names[selIndex]! : (breadcrumbs(here).pop()?.name ?? "");
  const canChoose = !!loaded && !problem;
  const showList = !problem && rows.length > 0;

  // A soft fade at the bottom edge while more rows wait below the fold.
  const bodyRef = useRef<HTMLDivElement>(null);
  const [more, setMore] = useState(false);
  const measure = () => {
    const el = bodyRef.current;
    if (el) setMore(el.scrollHeight - el.scrollTop - el.clientHeight > 2);
  };
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(measure, [rows.length, problem, stale]);
  const crumbs = breadcrumbs(here);

  return (
    <dialog
      ref={ref}
      className="fp"
      data-ui="dialog"
      aria-labelledby={`${uid}-title`}
      onClose={() => {
        if (!done.current) props.onClose();
      }}
      onClick={(e) => {
        if (e.target === ref.current) finish();
      }}
      onKeyDown={onDialogKey}
      data-prr={prr}
    >
      <header className="fph" data-prr={`${prr}.header`}>
        <div className="fptitles" data-prr={`${prr}.titles`}>
          <h2 id={`${uid}-title`} data-prr={`${prr}.title`}>Choose folder</h2>
          {title && <p data-text="secondary" data-prr={`${prr}.subtitle`}>{title}</p>}
        </div>
        <button type="button" className="fpbtn" data-ui="button" data-variant="ghost" aria-label="Close" onClick={() => finish()} data-prr={`${prr}.close`}>
          <Icon name="close" prr={`${prr}.close`} />
        </button>
      </header>

      <div className="fptools" data-ui="dialog-subbar" data-prr={`${prr}.toolbar`}>
        <button type="button" className="fpbtn" data-ui="button" aria-label="Back" title="Back (Alt+Left)" disabled={back.length === 0} data-disabled={back.length === 0 || undefined} onClick={goBack} data-prr={`${prr}.back`}>
          <Icon name="back" prr={`${prr}.back`} />
        </button>
        <button type="button" className="fpbtn" data-ui="button" aria-label="Parent folder" title="Parent folder (Alt+Up)" disabled={!up} data-disabled={!up || undefined} onClick={goUp} data-prr={`${prr}.up`}>
          <Icon name="up" prr={`${prr}.up`} />
        </button>
        <button type="button" className="fpbtn" data-ui="button" aria-label="Home folder" title="Home folder" onClick={() => go("~")} data-prr={`${prr}.home`}>
          <Icon name="home" prr={`${prr}.home`} />
        </button>
        {editing ? (
          <form
            className="fppath"
            data-surface="well"
            onSubmit={(e) => {
              e.preventDefault();
              const v = draft.trim();
              if (v) go(v);
              else setEditing(false);
            }}
            data-prr={`${prr}.pathform`}
          >
            <input
              ref={pathInput}
              type="text"
              data-ui="input"
              aria-label="Path"
              value={draft}
              spellCheck={false}
              autoCapitalize="off"
              autoComplete="off"
              placeholder="Type or paste a path, then press Enter"
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  e.preventDefault();
                  e.stopPropagation();
                  setEditing(false);
                  listRef.current?.focus();
                }
              }}
              onBlur={(e) => {
                if (!e.currentTarget.form?.contains(e.relatedTarget as Node | null)) setEditing(false);
              }}
              data-prr={`${prr}.path`}
            />
          </form>
        ) : (
          <div
            className="fppath"
            data-surface="well"
            onClick={(e) => {
              if (e.target === e.currentTarget || (e.target as HTMLElement).tagName === "OL") {
                setDraft(here);
                setEditing(true);
              }
            }}
            data-prr={`${prr}.pathbar`}
          >
            <nav aria-label="Folder path" className="fpcrumbs" data-path={here} data-prr={`${prr}.crumbs`}>
              <ol ref={crumbsRef} data-prr={`${prr}.crumbs.list`}>
                {crumbs.map((c, i, all) => (
                  <li key={c.path} data-prr={`${prr}.crumb`}>
                    <button type="button" aria-current={i === all.length - 1 ? "location" : undefined} onClick={() => go(c.path)} data-prr={`${prr}.crumb.link`}>
                      {c.name}
                    </button>
                  </li>
                ))}
              </ol>
            </nav>
            <button
              type="button"
              className="fpedit"
              aria-label="Edit path"
              title="Edit path (Ctrl+L)"
              onClick={() => {
                setDraft(here);
                setEditing(true);
              }}
              data-prr={`${prr}.edit`}
            >
              <Icon name="edit" prr={`${prr}.edit`} size={14} />
            </button>
          </div>
        )}
      </div>

      <div className="fpfilter" data-prr={`${prr}.filterbar`}>
        <label className="fpsearch" data-surface="well" data-prr={`${prr}.search`}>
          <Icon name="search" prr={`${prr}.search`} size={14} />
          <input
            ref={filterInput}
            type="search"
            data-ui="input"
            aria-label="Filter folders"
            placeholder="Filter folders"
            value={filter}
            autoComplete="off"
            spellCheck={false}
            onChange={(e) => {
              setFilter(e.target.value);
              setSel(null);
            }}
            onKeyDown={(e) => {
              if (e.key === "Escape" && filter) {
                e.preventDefault();
                e.stopPropagation();
                setFilter("");
              } else if (e.key === "ArrowDown" || (e.key === "Enter" && rows.length > 0)) {
                e.preventDefault();
                listRef.current?.focus();
                if (selIndex < 0) move(0);
              }
            }}
            data-prr={`${prr}.filter`}
          />
        </label>
        <label className="fphidden" data-prr={`${prr}.hiddenlabel`}>
          <input type="checkbox" checked={hidden} onChange={(e) => setHidden(e.target.checked)} data-prr={`${prr}.hidden`} />
          <span data-prr={`${prr}.hiddentext`}>Show hidden folders</span>
        </label>
      </div>

      <div className="fpmain" data-prr={`${prr}.main`}>
      {showList && (
        <div className="fpcols" aria-hidden="true" data-text="secondary" data-prr={`${prr}.columns`}>
          <span data-prr={`${prr}.columns.name`}>Name</span>
          <span data-prr={`${prr}.columns.modified`}>Modified</span>
        </div>
      )}

      <div
        className="fpbody"
        data-ui="scroll"
        ref={bodyRef}
        onScroll={measure}
        data-more={more || undefined}
        aria-busy={dirs.isFetching || undefined}
        data-stale={stale || undefined}
        data-prr={`${prr}.body`}
      >
        {problem ? (
          <div className="fpstate" role="alert" data-prr={`${prr}.error`}>
            <span className="fpstate-icon" data-tone="bad" data-prr={`${prr}.error.mark`}><Icon name="alert" prr={`${prr}.error.mark`} size={26} /></span>
            <strong data-prr={`${prr}.error.title`}>{problem.title}</strong>
            <span data-text="secondary" data-prr={`${prr}.error.hint`}>
              {problem.kind === "missing"
                ? "Check the spelling, or go to a folder that exists."
                : problem.kind === "denied"
                  ? "prr is not allowed to read it. Pick another folder."
                  : "Try another folder."}
            </span>
            <span className="fpstate-actions" data-prr={`${prr}.error.actions`}>
              {up && <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => go(up)} data-prr={`${prr}.error.up`}>Go to parent folder</button>}
              <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => go("~")} data-prr={`${prr}.error.home`}>Go to home folder</button>
            </span>
          </div>
        ) : !dirs.data ? (
          <div className="fpskel" role="status" aria-label="Loading folders" data-prr={`${prr}.loading`}>
            {[62, 44, 70, 38, 54, 48].map((w, i) => (
              <span key={i} className="fpskel-row" data-prr={`${prr}.loading.row`}>
                <span className="fpskel-dot" data-prr={`${prr}.loading.dot`} />
                <span className="fpskel-bar" style={{ width: `${w}%` }} data-prr={`${prr}.loading.bar`} />
              </span>
            ))}
          </div>
        ) : rows.length === 0 ? (
          <div className="fpstate" role="status" data-prr={`${prr}.empty`}>
            <span className="fpstate-icon" data-prr={`${prr}.empty.mark`}><Icon name="folder" prr={`${prr}.empty.mark`} size={30} /></span>
            {filter ? (
              <>
                <strong data-prr={`${prr}.empty.title`}>No folder matches “{filter}”</strong>
                <span className="fpstate-actions" data-prr={`${prr}.empty.actions`}>
                  <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => setFilter("")} data-prr={`${prr}.empty.clear`}>Clear filter</button>
                </span>
              </>
            ) : (
              <>
                <strong data-prr={`${prr}.empty.title`}>No sub folders here</strong>
                <span data-text="secondary" data-prr={`${prr}.empty.hint`}>You can still select this folder.</span>
              </>
            )}
          </div>
        ) : (
          <div
            ref={listRef}
            className="fplist"
            role="listbox"
            tabIndex={0}
            aria-label={`Folders in ${here}`}
            aria-activedescendant={selIndex >= 0 ? rowId(selIndex) : undefined}
            onKeyDown={onListKey}
            data-prr={`${prr}.list`}
          >
            {rows.map((d, i) => (
              <div
                key={d.name}
                id={rowId(i)}
                role="option"
                aria-selected={i === selIndex}
                className="fprow"
                onClick={() => {
                  setSel(d.name);
                  listRef.current?.focus();
                }}
                onDoubleClick={() => go(join(d.name))}
                data-prr={`${prr}.row`}
              >
                <span className="fpname" data-prr={`${prr}.row.main`}>
                  <span className="fpfolder" data-prr={`${prr}.row.folder`}><Icon name="folder" prr={`${prr}.row.icon`} size={18} /></span>
                  <span className="fpnametext" title={d.name} data-prr={`${prr}.row.name`}>{d.name}</span>
                  {d.isGit && <span className="chip low" data-ui="chip" data-tone="low" title="This folder is a git repository" data-prr={`${prr}.row.git`}>git repo</span>}
                </span>
                <span className="fpdate" data-text="secondary" title={d.modified == null ? undefined : new Date(d.modified * 1000).toLocaleString()} data-prr={`${prr}.row.modified`}>
                  {formatModified(d.modified)}
                </span>
              </div>
            ))}
          </div>
        )}
      </div>
      {more && <div className="fpfade" aria-hidden="true" data-prr={`${prr}.fade`} />}
      </div>

      <footer className="fpfoot" data-ui="dialog-footer" data-prr={`${prr}.footer`}>
        <button type="button" className="btn" data-ui="button" onClick={() => finish()} data-prr={`${prr}.cancel`}>Cancel</button>
        <button
          type="button"
          className="btn primary"
          data-ui="button"
          data-variant="primary"
          disabled={!canChoose}
          data-disabled={!canChoose || undefined}
          aria-label={canChoose ? `Select folder “${targetName}”` : "Select folder"}
          onClick={() => canChoose && finish(() => props.onChoose(target))}
          data-prr={`${prr}.choose`}
        >
          <span data-prr={`${prr}.choose.label`}>Select folder</span>
          {canChoose && <span className="fpchosen" data-prr={`${prr}.choose.name`}>“{targetName}”</span>}
        </button>
      </footer>
    </dialog>
  );
}
