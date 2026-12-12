import * as Popover from "@radix-ui/react-popover";
import { useEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode } from "react";
import { ApiError } from "../api/client";
import { useDeleteTag, useRenameTag, useTags } from "../api/tagsTasks";
import type { Forge } from "../generated/Forge";
import type { Label } from "../generated/Label";
import { useScope } from "../keys/KeysProvider";
import { LabelChip, TagChip } from "./TagChips";
import {
  MAX_TAG,
  have,
  haveText,
  popoverView,
  prCount,
  renameProblem,
  sameTag,
  tagLength,
  toggled,
  type Entry,
} from "./model";
import { useSetTags, type TagChange } from "./useSetTags";
import "./tags.css";

/** One PR the popover edits: one for `l` on a row or the review header, several for a selection. */
export interface TagTarget {
  prKey: string;
  /** "acme/api #4412" */
  ref: string;
  forge: Forge;
  tags: string[];
  labels: Label[];
}

type Measurable = { getBoundingClientRect(): DOMRect };

type Mode =
  | { kind: "list" }
  | { kind: "menu"; tag: string; idx: number; top: number }
  | { kind: "rename"; tag: string; value: string; server: string | null }
  | { kind: "delete"; tag: string };

const FORGE_SHORT: Record<Forge, string> = { github: "GH", bitbucket: "BB" };

const kbd = (prr: string, key: string) => (
  <span className="kbd" data-ui="keycap" data-prr={prr}>
    {key}
  </span>
);

/** Split a tag at the first case-insensitive hit of the query so the hit can be marked. */
function Marked({ text, query }: { text: string; query: string }) {
  const at = query ? text.toLowerCase().indexOf(query.toLowerCase()) : -1;
  if (at < 0) return <>{text}</>;
  return (
    <>
      {text.slice(0, at)}
      <mark data-ui="match" data-prr="tags.popover.item.match">
        {text.slice(at, at + query.length)}
      </mark>
      {text.slice(at + query.length)}
    </>
  );
}

const ROW_H = 30;
const SHOWN_ROWS = 4;

/**
 * The tag popover (decision 101): filter-or-create input, your tags with counts, native labels, and
 * the manage menu (rename or delete a tag on all PRs, decision 106). Changes apply at once.
 * `anchor` is whatever the popover hangs from (a row, the "+ Tag" button).
 */
export function TagPopover({
  open,
  onOpenChange,
  anchor,
  targets,
  align = "start",
  alignOffset = 0,
  onRenamed,
  onDeleted,
  save,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  anchor: { current: Measurable | null };
  targets: TagTarget[];
  align?: "start" | "center" | "end";
  alignOffset?: number;
  /** A tag was renamed / deleted on all PRs: lets a page fix state that names it (the inbox Tag filter). */
  onRenamed?: (from: string, to: string) => void;
  onDeleted?: (tag: string) => void;
  /** Replaces the default per-PR save (the inbox bulk bar saves through the bulk local call). */
  save?: (changes: TagChange[]) => Promise<void>;
}) {
  return (
    <Popover.Root open={open} onOpenChange={onOpenChange}>
      <Popover.Anchor virtualRef={anchor} />
      <Popover.Portal>
        <TagContent targets={targets} align={align} alignOffset={alignOffset} onRenamed={onRenamed} onDeleted={onDeleted} save={save} />
      </Popover.Portal>
    </Popover.Root>
  );
}

function TagContent({
  targets,
  align,
  alignOffset,
  onRenamed,
  onDeleted,
  save,
}: {
  targets: TagTarget[];
  align: "start" | "center" | "end";
  alignOffset: number;
  onRenamed?: (from: string, to: string) => void;
  onDeleted?: (tag: string) => void;
  save?: (changes: TagChange[]) => Promise<void>;
}) {
  useScope("overlay");
  const bulk = targets.length > 1;
  const tagsQ = useTags();
  const setTags = useSetTags();
  const rename = useRenameTag();
  const del = useDeleteTag();

  // The lists the user sees while the popover is open; the server catches up behind them.
  const [local, setLocal] = useState<string[][]>(() => targets.map((t) => t.tags));
  const [query, setQuery] = useState("");
  const [mode, setMode] = useState<Mode>({ kind: "list" });
  const [cur, setCur] = useState(0);
  const [scroll, setScroll] = useState({ top: 0, height: 0 });

  const input = useRef<HTMLInputElement>(null);
  const renameInput = useRef<HTMLInputElement>(null);
  const cancelBtn = useRef<HTMLButtonElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const listEl = useRef<HTMLDivElement>(null);
  const rowEls = useRef(new Map<string, HTMLElement>());

  const counts = useMemo(() => new Map((tagsQ.data?.tags ?? []).map((t) => [t.tag.toLowerCase(), t.count])), [tagsQ.data]);
  const known = useMemo(() => {
    const out: string[] = [];
    for (const t of [...(tagsQ.data?.tags ?? []).map((x) => x.tag), ...local.flat()]) if (!out.some((o) => sameTag(o, t))) out.push(t);
    return out.sort((a, b) => a.localeCompare(b));
  }, [tagsQ.data, local]);
  const countOf = (tag: string) => counts.get(tag.toLowerCase()) ?? local.filter((l) => l.some((t) => sameTag(t, tag))).length;
  /** " (GH 4 · BB 2)": the PRs of the tag per forge, from the tag list; empty when the list has none. */
  const forgeSplit = (tag: string) => {
    const hit = (tagsQ.data?.tags ?? []).find((t) => sameTag(t.tag, tag));
    const parts = [hit?.github ? `GH ${hit.github}` : "", hit?.bitbucket ? `BB ${hit.bitbucket}` : ""].filter(Boolean);
    return parts.length > 0 ? ` (${parts.join(" · ")})` : "";
  };

  const view = useMemo(() => popoverView(known, query), [known, query]);
  const { entries } = view;
  const current = Math.max(0, Math.min(cur, entries.length - 1));
  // Typing moves the highlight to the row Enter should act on.
  useEffect(() => setCur(view.start), [view.start, view.query]);

  const single = targets.length === 1 ? targets[0] : undefined;
  const labels = single && single.forge === "github" ? single.labels : [];
  const tooLong = view.error === "long";
  const noTagsYet = known.length === 0 && view.query === "";

  // Saving: one request at a time. `desired` is what the user has chosen so far, `sent` what the server
  // has confirmed. Toggles made while a request is out are sent after it, newest state last, so an old
  // request can never land after a newer one. A failure puts the popover back to `sent` and says so.
  const desired = useRef<string[][]>(local);
  const sent = useRef<string[][]>(local);
  const flushing = useRef(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const flush = async () => {
    if (flushing.current) return;
    flushing.current = true;
    try {
      for (;;) {
        const want = desired.current;
        const changes = targets
          .map((t, i) => ({ prKey: t.prKey, prev: sent.current[i] ?? [], next: want[i] ?? [] }))
          .filter((c) => c.prev.join("\n") !== c.next.join("\n"));
        if (changes.length === 0) break;
        try {
          await (save ? save(changes) : setTags.mutateAsync(changes));
          sent.current = want;
        } catch (err) {
          desired.current = sent.current;
          setLocal(sent.current);
          setSaveError(err instanceof Error && err.message ? `Could not save the tags: ${err.message}` : "Could not save the tags.");
          break;
        }
      }
    } finally {
      flushing.current = false;
    }
  };
  /** A rename or delete changed tags on every PR: bring the lists, and what was sent, along. */
  const remap = (fn: (tags: string[]) => string[]) => {
    setLocal((l) => l.map(fn));
    desired.current = desired.current.map(fn);
    sent.current = sent.current.map(fn);
  };
  const apply = (next: string[][]) => {
    setLocal(next);
    desired.current = next;
    setSaveError(null);
    void flush();
  };
  const toggle = (tag: string) => apply(toggled(local, tag));
  const act = (e: Entry | undefined) => {
    if (!e) return;
    if (e.kind === "tag") return toggle(e.tag);
    apply(toggled(local, e.name));
    setQuery("");
  };

  useEffect(() => {
    if (mode.kind === "list") input.current?.focus();
    else if (mode.kind === "rename") {
      renameInput.current?.focus();
      renameInput.current?.select();
    } else if (mode.kind === "delete") cancelBtn.current?.focus();
  }, [mode.kind]);

  useEffect(() => {
    const e = entries[current];
    const el = e?.kind === "tag" ? rowEls.current.get(e.tag) : undefined;
    if (el && typeof el.scrollIntoView === "function") el.scrollIntoView({ block: "nearest" });
  }, [current, entries]);

  // Rename and delete open text under the row (a note, an error, the confirm): keep the row and that text in view.
  const editedTag = mode.kind === "rename" || mode.kind === "delete" ? mode.tag : null;
  const editedText = mode.kind === "rename" ? `${mode.server ?? ""}|${renameProblem(known, mode.tag, mode.value) ?? ""}` : "";
  useEffect(() => {
    const wrap = editedTag ? rowEls.current.get(editedTag)?.parentElement : null;
    if (wrap && typeof wrap.scrollIntoView === "function") wrap.scrollIntoView({ block: "nearest" });
  }, [editedTag, editedText]);

  const openMenu = (tag: string, idx = 0) => {
    const row = rowEls.current.get(tag);
    const box = content.current?.getBoundingClientRect();
    const top = row && box ? row.getBoundingClientRect().bottom - box.top : 120;
    setMode({ kind: "menu", tag, idx, top });
  };
  const startRename = (tag: string) => setMode({ kind: "rename", tag, value: tag, server: null });
  const startDelete = (tag: string) => {
    if (countOf(tag) === 0) return removeEverywhere(tag);
    setMode({ kind: "delete", tag });
  };
  const removeEverywhere = (tag: string) =>
    del.mutate(tag, {
      onSuccess: () => {
        remap((tags) => tags.filter((t) => !sameTag(t, tag)));
        onDeleted?.(tag);
        setMode({ kind: "list" });
      },
    });

  const renameProblemOf = (m: Extract<Mode, { kind: "rename" }>) => renameProblem(known, m.tag, m.value);
  const submitRename = (m: Extract<Mode, { kind: "rename" }>) => {
    const name = m.value.trim();
    if (renameProblemOf(m)) return;
    if (name === m.tag) return setMode({ kind: "list" });
    rename.mutate(
      { tag: m.tag, name },
      {
        onSuccess: () => {
          remap((tags) => tags.map((t) => (sameTag(t, m.tag) ? name : t)));
          onRenamed?.(m.tag, name);
          setMode({ kind: "list" });
        },
        onError: (err) => {
          const server = err instanceof ApiError && err.status === 409 ? "exists" : err instanceof Error ? err.message : "Could not rename";
          setMode({ ...m, server });
        },
      },
    );
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.nativeEvent.isComposing) return;
    if (mode.kind === "menu") {
      const stop = () => e.preventDefault();
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        stop();
        setMode({ ...mode, idx: mode.idx === 0 ? 1 : 0 });
      } else if (e.key === "Enter") {
        stop();
        if (mode.idx === 0) startRename(mode.tag);
        else startDelete(mode.tag);
      } else if (e.key === "ArrowLeft") {
        stop();
        setMode({ kind: "list" });
      } else if (e.key === "F2") {
        stop();
        startRename(mode.tag);
      }
      return;
    }
    if (mode.kind === "rename") {
      if (e.key === "Enter") {
        e.preventDefault();
        submitRename(mode);
      }
      return;
    }
    if (mode.kind === "delete") return;
    const entry = entries[current];
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (entries.length > 0) setCur((Math.max(0, Math.min(cur, entries.length - 1)) + (e.key === "ArrowDown" ? 1 : entries.length - 1)) % entries.length);
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (!tooLong) act(entry);
    } else if (e.key === "ArrowRight" && entry?.kind === "tag") {
      const el = e.target as HTMLInputElement;
      if (el.selectionStart === el.value.length && el.selectionEnd === el.value.length) {
        e.preventDefault();
        openMenu(entry.tag);
      }
    } else if (e.key === "F2" && entry?.kind === "tag") {
      e.preventDefault();
      startRename(entry.tag);
    }
  };

  const ref = bulk
    ? `${targets.length} selected PRs (${(["github", "bitbucket"] as const)
        .map((f) => [f, targets.filter((t) => t.forge === f).length] as const)
        .filter(([, n]) => n > 0)
        .map(([f, n]) => `${FORGE_SHORT[f]} ${n}`)
        .join(" · ")})`
    : (single?.ref ?? "");

  // "N more · scroll": rows below the visible part of the list.
  const hidden = scroll.height > 0 ? Math.max(0, entries.filter((e) => e.kind === "tag").length - Math.floor((scroll.top + scroll.height + 4) / ROW_H)) : Math.max(0, entries.filter((e) => e.kind === "tag").length - SHOWN_ROWS);
  const tagEntries = entries.filter((e): e is Extract<Entry, { kind: "tag" }> => e.kind === "tag");
  // Thin scroll thumb (the mockup's cue next to the cut-off row and "N more"): drawn here, so it shows in every browser; the list's own bar is hidden in CSS.
  const viewH = scroll.height > 0 ? scroll.height : SHOWN_ROWS * ROW_H + 18;
  const totalH = tagEntries.length * ROW_H;
  const thumb: CSSProperties | undefined = (() => {
    if (totalH <= viewH + 4) return undefined;
    const track = viewH - 12;
    const size = Math.max(20, Math.round((track * viewH) / totalH));
    const at = Math.min(1, Math.max(0, scroll.top / (totalH - viewH)));
    return { "--thumb-top": `${6 + Math.round(at * (track - size))}px`, "--thumb-h": `${size}px` } as CSSProperties;
  })();
  const createEntry = entries.find((e): e is Extract<Entry, { kind: "create" }> => e.kind === "create");
  const currentEntry = entries[current];

  const renderRow = (e: Extract<Entry, { kind: "tag" }>) => {
    const idx = entries.indexOf(e);
    const h = have(local, e.tag);
    const isCur = idx === current;
    const renaming = mode.kind === "rename" && mode.tag === e.tag ? mode : null;
    const confirm = mode.kind === "delete" && mode.tag === e.tag;
    const problem = renaming ? renameProblemOf(renaming) : null;
    const existing = renaming ? known.find((t) => t !== renaming.tag && sameTag(t, renaming.value)) : undefined;
    const invalid = !!renaming && (problem !== null || renaming.server !== null);
    return (
      <div key={e.tag}>
        <div
          className="it"
          role="option"
          aria-selected={h.state !== "none"}
          data-ui="palette-item"
          data-current={isCur ? "" : undefined}
          data-tag={e.tag}
          ref={(el) => {
            if (el) rowEls.current.set(e.tag, el);
            else rowEls.current.delete(e.tag);
          }}
          onMouseMove={() => idx !== cur && setCur(idx)}
          onClick={() => !renaming && mode.kind === "list" && toggle(e.tag)}
          data-prr="tags.popover.item"
        >
          <span className="cb" data-ui="checkbox" data-checked={h.state === "none" ? undefined : ""} data-mixed={h.state === "some" ? "" : undefined} aria-hidden="true" data-prr="tags.popover.item.checkbox">
            {h.state !== "none" && <span data-prr="tags.popover.item.checkbox.glyph">{h.state === "some" ? "–" : "✓"}</span>}
          </span>
          {renaming ? (
            <span className="ren" data-ui="field" data-invalid={invalid ? "" : undefined} data-surface="well" onClick={(ev) => ev.stopPropagation()} data-prr="tags.popover.rename">
              <span data-text="tertiary" aria-hidden="true" data-prr="tags.popover.rename.glyph">#</span>
              <input
                ref={renameInput}
                className="q"
                value={renaming.value}
                aria-label={`New name for tag ${renaming.tag}`}
                aria-invalid={invalid}
                spellCheck={false}
                autoComplete="off"
                onChange={(ev) => setMode({ ...renaming, value: ev.target.value, server: null })}
                data-prr="tags.popover.rename.value"
              />
              <span className="mini" data-text={invalid ? undefined : "tertiary"} data-ui={invalid ? "status-text" : undefined} data-tone={invalid ? "bad" : undefined} style={{ fontSize: 11.5 }} data-prr="tags.popover.rename.count">
                {tagLength(renaming.value)} / {MAX_TAG}
              </span>
            </span>
          ) : (
            <TagChip name={<Marked text={e.tag} query={view.query} />} prr="tags.popover.item.chip" />
          )}
          <span className="n" data-text="secondary" data-prr="tags.popover.item.count">
            {haveText(local, e.tag, countOf(e.tag))}
          </span>
          {!renaming && (
            <button
              type="button"
              className="btn sm ghost ra"
              data-ui="button"
              data-variant="ghost"
              data-size="sm"
              aria-label={`Actions for tag ${e.tag}`}
              aria-haspopup="menu"
              aria-expanded={mode.kind === "menu" && mode.tag === e.tag}
              onMouseDown={(ev) => ev.preventDefault()}
              onClick={(ev) => {
                ev.stopPropagation();
                openMenu(e.tag);
              }}
              data-prr="tags.popover.item.actions"
            >
              ⋯
            </button>
          )}
        </div>
        {renaming && (
          <>
            {problem && problem !== "exists" && (
              <div className="ferr" data-ui="field-error" role="alert" data-prr="tags.popover.error">
                Tags can be 1 to 32 characters. Shorten it to save it.
              </div>
            )}
            {(problem === "exists" || renaming.server === "exists") && (
              <div className="ferr" data-ui="field-error" role="alert" data-prr="tags.popover.error">
                “{existing ?? renaming.value.trim()}” already exists (names are compared without case). Pick another name.
              </div>
            )}
            {renaming.server && renaming.server !== "exists" && (
              <div className="ferr" data-ui="field-error" role="alert" data-prr="tags.popover.error">
                {renaming.server}
              </div>
            )}
            {!problem && !renaming.server && (
              <div className="fnote" data-text="secondary" data-prr="tags.popover.note">
                Renames “{renaming.tag}” on all {prCount(countOf(renaming.tag))}. Nothing is sent to GitHub or Bitbucket.
              </div>
            )}
          </>
        )}
        {confirm && (
          <div className="dconf" data-ui="notice" data-tone="bad" role="alertdialog" aria-label={`Delete tag ${e.tag}`} data-prr="tags.popover.delete-confirm">
            <span data-prr="tags.popover.delete-confirm.text">
              Delete <TagChip name={e.tag} prr="tags.popover.delete-confirm.chip" /> everywhere? It is removed from <b data-prr="tags.popover.delete-confirm.count">{prCount(countOf(e.tag))}</b>
              {forgeSplit(e.tag)} on this machine. GitHub and Bitbucket are not touched. This cannot be undone.
            </span>
            <div className="acts" data-prr="tags.popover.delete-confirm.actions">
              <button ref={cancelBtn} type="button" className="btn sm ghost" data-ui="button" data-variant="ghost" data-size="sm" onClick={() => setMode({ kind: "list" })} data-prr="tags.popover.delete-confirm.cancel">
                Cancel {kbd("tags.popover.delete-confirm.cancel.key", "Esc")}
              </button>
              <button type="button" className="btn sm danger" data-ui="button" data-variant="danger" data-size="sm" disabled={del.isPending} onClick={() => removeEverywhere(e.tag)} data-prr="tags.popover.delete-confirm.confirm">
                Delete tag {kbd("tags.popover.delete-confirm.confirm.key", "⏎")}
              </button>
            </div>
          </div>
        )}
      </div>
    );
  };

  let footer: ReactNode;
  const item = (children: ReactNode, grow = false) => (
    <span className={grow ? "grow" : undefined} data-prr="tags.popover.footer.item">
      {children}
    </span>
  );
  const k = (key: string) => kbd("tags.popover.footer.item.key", key);
  if (mode.kind === "rename") {
    const bad = renameProblemOf(mode) !== null || mode.server !== null;
    footer = (
      <>
        {item(<>{k("⏎")} {bad ? "save (unavailable)" : "save"}</>)}
        {item(<>{k("Esc")} cancel</>)}
      </>
    );
  } else if (mode.kind === "delete") {
    footer = (
      <>
        {item(<>{k("⇥")} switch button</>)}
        {item(<>{k("Esc")} keep it</>)}
      </>
    );
  } else if (mode.kind === "menu") {
    footer = (
      <>
        {item(<>{k("↑")}{k("↓")} move</>)}
        {item(<>{k("→")} actions</>)}
        {item(<span data-text="secondary" data-prr="tags.popover.footer.item.note">applies to all PRs</span>, true)}
      </>
    );
  } else if (tooLong) {
    footer = (
      <>
        {item(<>{k("⌫")} edit</>)}
        {item(<>{k("Esc")} close</>)}
      </>
    );
  } else if (noTagsYet) {
    footer = (
      <>
        {item(<>{k("⏎")} create and add</>)}
        {item(<>{k("Esc")} close</>)}
      </>
    );
  } else if (currentEntry?.kind === "create") {
    footer = (
      <>
        {item(<>{k("↑")}{k("↓")} move</>)}
        {item(<>{k("⏎")} create and add</>)}
      </>
    );
  } else if (bulk) {
    footer = (
      <>
        {item(<>{k("⏎")} toggle on all</>)}
        {item(<>{k("Esc")} close</>)}
      </>
    );
  } else if (view.query && currentEntry?.kind === "tag" && have(local, currentEntry.tag).state === "all") {
    footer = (
      <>
        {item(<>{k("↑")}{k("↓")} move</>)}
        {item(<>{k("⏎")} remove from this PR</>)}
      </>
    );
  } else {
    footer = (
      <>
        {item(<>{k("↑")}{k("↓")} move</>)}
        {item(<>{k("⏎")} toggle</>)}
        {item(<span data-text="secondary" data-prr="tags.popover.footer.item.note">type to filter or create</span>, true)}
      </>
    );
  }

  const placeholder = noTagsYet ? "Name your first tag…" : "Find or create a tag…";

  return (
    <Popover.Content
      ref={content}
      side="bottom"
      align={align}
      alignOffset={alignOffset}
      sideOffset={4}
      collisionPadding={8}
      className="tagpop z-50"
      role="dialog"
      aria-label={bulk ? `Tags for ${targets.length} selected PRs` : `Tags for ${ref}`}
      data-ui="dialog"
      // The row menu hangs over the list: keep the popover tall enough that it never covers the footer.
      style={mode.kind === "menu" ? { minHeight: mode.top + 112 } : undefined}
      onKeyDown={onKeyDown}
      onOpenAutoFocus={(e) => {
        e.preventDefault();
        input.current?.focus();
      }}
      onEscapeKeyDown={(e) => {
        if (mode.kind !== "list") {
          e.preventDefault();
          setMode({ kind: "list" });
        }
      }}
      data-prr="tags.popover"
    >
      <div className="ph" data-prr="tags.popover.header">
        <b data-prr="tags.popover.header.title">Tags</b>
        <span className={bulk ? undefined : "mono"} data-text="secondary" data-prr="tags.popover.header.ref">{ref}</span>
        <span className="spacer" style={{ flex: 1 }} data-prr="tags.popover.header.spacer" />
        {kbd("tags.popover.header.key", "Esc")}
      </div>
      <div className="pin" data-ui="field" data-invalid={tooLong ? "" : undefined} data-surface="well" data-prr="tags.popover.input">
        <span data-text="tertiary" aria-hidden="true" data-prr="tags.popover.input.glyph">#</span>
        <input
          ref={input}
          className="q"
          value={query}
          placeholder={placeholder}
          aria-label="Find or create a tag"
          aria-invalid={tooLong}
          spellCheck={false}
          autoComplete="off"
          onChange={(ev) => setQuery(ev.target.value)}
          data-prr-focus="tag-input"
          data-prr="tags.popover.input.field"
        />
        {tagLength(query) > 0 && (
          <span
            className="mini"
            data-text={tooLong ? undefined : "tertiary"}
            data-ui={tooLong ? "status-text" : undefined}
            data-tone={tooLong ? "bad" : undefined}
            style={{ fontSize: 11.5 }}
            data-prr="tags.popover.input.count"
          >
            {tagLength(query)} / {MAX_TAG}
          </span>
        )}
      </div>
      {saveError && (
        <div className="ferr" data-ui="field-error" role="alert" data-prr="tags.popover.save-error">
          {saveError}
        </div>
      )}
      {tooLong && (
        <div className="ferr" data-ui="field-error" role="alert" data-prr="tags.popover.error">
          Tags can be 1 to 32 characters. Shorten it to create it.
        </div>
      )}
      {view.sameAs && (
        <div className="fnote" data-text="secondary" data-prr="tags.popover.note">
          “{view.query}” is the same tag as “{view.sameAs}”. No duplicate is created.
        </div>
      )}
      {noTagsYet ? (
        <div className="empty" data-ui="empty" data-prr="tags.popover.empty">
          <b data-prr="tags.popover.empty.title">No tags yet</b>
          <span data-prr="tags.popover.empty.hint">
            Type a name and press {kbd("tags.popover.empty.key", "⏎")} to create one and add it to this PR. Tags stay on this machine; GitHub and Bitbucket never see them.
          </span>
        </div>
      ) : (
        tagEntries.length > 0 && (
          <>
            <div className="gl" data-text="tertiary" data-prr="tags.popover.group-title">
              {view.query ? "Your tags" : `Your tags · ${known.length}`}
              <span className="spacer" data-prr="tags.popover.group-title.spacer" />
              {!view.query && (
                <span style={{ textTransform: "none", letterSpacing: 0, fontWeight: "var(--fw-regular)" }} data-prr="tags.popover.group-title.note">
                  this machine only
                </span>
              )}
            </div>
            <div className="scrw" style={thumb} data-prr="tags.popover.list-wrap">
              <div
                ref={listEl}
                className="scr"
                role="listbox"
                aria-label="Your tags"
                aria-multiselectable="true"
                data-ui="scroll"
                data-editing={editedTag ? "" : undefined}
                onScroll={(ev) => setScroll({ top: ev.currentTarget.scrollTop, height: ev.currentTarget.clientHeight })}
                data-prr="tags.popover.list"
              >
                {tagEntries.map(renderRow)}
              </div>
              {thumb && <span className="sthumb" aria-hidden="true" data-prr="tags.popover.list.thumb" />}
            </div>
            {hidden > 0 && !editedTag && (
              <div className="more" data-text="tertiary" data-prr="tags.popover.more">
                <span aria-hidden="true" data-prr="tags.popover.more.arrow">▾</span>
                <span data-prr="tags.popover.more.text">{hidden} more · scroll</span>
              </div>
            )}
          </>
        )
      )}
      {(createEntry || tooLong) && (
        <>
          <div className="gl" data-text="tertiary" data-prr="tags.popover.group-title">New</div>
          {createEntry ? (
            <div
              className="it"
              role="button"
              tabIndex={-1}
              data-ui="palette-item"
              data-current={entries[current] === createEntry ? "" : undefined}
              onMouseMove={() => setCur(entries.indexOf(createEntry))}
              onClick={() => act(createEntry)}
              data-prr="tags.popover.item-create"
            >
              <span className="ic" data-text="secondary" aria-hidden="true" data-prr="tags.popover.item-create.icon">+</span>
              <span data-prr="tags.popover.item-create.label">Create</span>
              <TagChip name={createEntry.name} prr="tags.popover.item-create.chip" />
              <span className="n" data-prr="tags.popover.item-create.key">{kbd("tags.popover.item-create.key.cap", "⏎")}</span>
            </div>
          ) : (
            <div className="it" data-ui="palette-item" data-disabled="" aria-disabled="true" data-prr="tags.popover.item-create">
              <span className="ic" data-text="secondary" aria-hidden="true" data-prr="tags.popover.item-create.icon">+</span>
              <span data-prr="tags.popover.item-create.label">Create</span>
              <span data-text="secondary" data-prr="tags.popover.item-create.note">unavailable</span>
            </div>
          )}
        </>
      )}
      {labels.length > 0 && (
        <>
          <div className="gl" data-text="tertiary" data-prr="tags.popover.group-title">
            GitHub labels
            <span className="spacer" data-prr="tags.popover.group-title.spacer" />
            <span style={{ textTransform: "none", letterSpacing: 0, fontWeight: "var(--fw-regular)" }} data-prr="tags.popover.group-title.note">
              read-only
            </span>
          </div>
          <div className="ro" data-prr="tags.popover.labels">
            {labels.map((l) => (
              <LabelChip key={l.name} label={l} prr="tags.popover.labels.chip" />
            ))}
          </div>
        </>
      )}
      {mode.kind === "menu" && (
        <div className="rmenu" role="menu" aria-label={`Actions for tag ${mode.tag}`} data-ui="dialog" style={{ top: mode.top }} data-prr="tags.popover.menu">
          <div
            className="it"
            role="menuitem"
            data-ui="palette-item"
            data-current={mode.idx === 0 ? "" : undefined}
            onMouseDown={(ev) => ev.preventDefault()}
            onClick={() => startRename(mode.tag)}
            data-prr="tags.popover.menu.item"
          >
            <span data-prr="tags.popover.menu.item.label">Rename…</span>
            <span className="keys" data-prr="tags.popover.menu.item.keys">{kbd("tags.popover.menu.item.key", "F2")}</span>
          </div>
          <div
            className="it"
            role="menuitem"
            data-ui="palette-item"
            data-current={mode.idx === 1 ? "" : undefined}
            onMouseDown={(ev) => ev.preventDefault()}
            onClick={() => startDelete(mode.tag)}
            data-prr="tags.popover.menu.item"
          >
            <span data-ui="status-text" data-tone="bad" data-prr="tags.popover.menu.item.label">Delete tag…</span>
          </div>
        </div>
      )}
      <div className="pfoot" data-ui="dialog-footer" data-prr="tags.popover.footer">
        {footer}
      </div>
    </Popover.Content>
  );
}
