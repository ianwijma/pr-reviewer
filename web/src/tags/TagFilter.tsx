import * as Popover from "@radix-ui/react-popover";
import { useMemo, useState, type KeyboardEvent } from "react";
import { useScope } from "../keys/KeysProvider";
import { TagChip } from "./TagChips";
import "./tags.css";

export interface TagFilterValue {
  tags: string[];
  noTag: boolean;
}

/** The Toolbar "Tag" filter (multi-select, matches any). `options` count the PRs of the current view. */
export function TagFilter({
  value,
  options,
  onChange,
}: {
  value: TagFilterValue;
  options: { tags: Array<{ tag: string; count: number }>; none: number };
  onChange: (v: TagFilterValue) => void;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [cur, setCur] = useState(0);
  useScope("overlay", open);
  const active = value.tags.length + (value.noTag ? 1 : 0);
  const on = (tag: string) => value.tags.some((t) => t.toLowerCase() === tag.toLowerCase());

  // A selected tag stays in the list even when the current view has no PR with it.
  const rows = useMemo(() => {
    const list = [...options.tags];
    for (const t of value.tags) if (!list.some((o) => o.tag.toLowerCase() === t.toLowerCase())) list.push({ tag: t, count: 0 });
    const q = query.trim().toLowerCase();
    const shown: Array<{ kind: "tag"; tag: string; count: number } | { kind: "none"; count: number }> = list
      .filter((o) => o.tag.toLowerCase().includes(q))
      .sort((a, b) => a.tag.localeCompare(b.tag))
      .map((o) => ({ kind: "tag", ...o }));
    if (!q || "no tag".includes(q)) shown.push({ kind: "none", count: options.none });
    return shown;
  }, [options, value.tags, query]);

  const toggle = (r: (typeof rows)[number]) => {
    if (r.kind === "none") return onChange({ ...value, noTag: !value.noTag });
    onChange({ ...value, tags: on(r.tag) ? value.tags.filter((t) => t.toLowerCase() !== r.tag.toLowerCase()) : [...value.tags, r.tag] });
  };
  const at = Math.max(0, Math.min(cur, rows.length - 1));
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (rows.length > 0) setCur((at + (e.key === "ArrowDown" ? 1 : rows.length - 1)) % rows.length);
    } else if (e.key === "Enter") {
      e.preventDefault();
      const r = rows[at];
      if (r) toggle(r);
    }
  };

  return (
    <Popover.Root
      open={open}
      onOpenChange={(o) => {
        setOpen(o);
        if (!o) {
          setQuery("");
          setCur(0);
        }
      }}
    >
      <Popover.Trigger asChild>
        <button
          type="button"
          className={active > 0 ? "chip acc" : "chip filter"}
          data-ui="chip"
          data-tone={active > 0 ? "accent" : "filter"}
          data-prr="inbox.toolbar.filter-tag"
        >
          {active > 0 ? `Tag: ${active}` : "Tag"} ▾
        </button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          align="start"
          sideOffset={6}
          className="tagfilter z-50"
          role="dialog"
          aria-label="Filter by tag"
          data-ui="dialog"
          onKeyDown={onKeyDown}
          data-prr="tags.filter"
        >
          <div className="pin" data-ui="field" data-surface="well" data-prr="tags.filter.input">
            <span data-text="tertiary" aria-hidden="true" data-prr="tags.filter.input.glyph">#</span>
            <input
              className="q"
              value={query}
              placeholder="Find a tag…"
              aria-label="Find a tag"
              spellCheck={false}
              autoComplete="off"
              onChange={(e) => {
                setQuery(e.target.value);
                setCur(0);
              }}
              data-prr="tags.filter.input.field"
            />
          </div>
          <div className="scr" role="listbox" aria-label="Tags" aria-multiselectable="true" data-ui="scroll" data-prr="tags.filter.list">
            {rows.map((r, i) => {
              const checked = r.kind === "none" ? value.noTag : on(r.tag);
              return (
                <div
                  key={r.kind === "none" ? "none" : r.tag}
                  className="it"
                  role="option"
                  aria-selected={checked}
                  data-ui="palette-item"
                  data-current={i === at ? "" : undefined}
                  onMouseMove={() => setCur(i)}
                  onClick={() => toggle(r)}
                  data-prr="tags.filter.item"
                >
                  <span className="cb" data-ui="checkbox" data-checked={checked ? "" : undefined} aria-hidden="true" data-prr="tags.filter.item.checkbox">
                    {checked && <span data-prr="tags.filter.item.checkbox.glyph">✓</span>}
                  </span>
                  {r.kind === "none" ? (
                    <span data-text="secondary" data-prr="tags.filter.item.label">No tag</span>
                  ) : (
                    <TagChip name={r.tag} prr="tags.filter.item.chip" />
                  )}
                  <span className="n" data-text="secondary" data-prr="tags.filter.item.count">{r.count}</span>
                </div>
              );
            })}
            {rows.length === 0 && (
              <div className="none" data-text="secondary" data-prr="tags.filter.empty">No tag matches.</div>
            )}
          </div>
          <div className="pfoot" data-ui="dialog-footer" data-prr="tags.filter.footer">
            <span data-prr="tags.filter.footer.item">Matches any selected tag</span>
            <span className="grow" data-prr="tags.filter.footer.item">
              <button
                type="button"
                className="btn sm ghost"
                data-ui="button"
                data-variant="ghost"
                data-size="sm"
                disabled={active === 0}
                onClick={() => onChange({ tags: [], noTag: false })}
                data-prr="tags.filter.footer.clear"
              >
                Clear
              </button>
            </span>
          </div>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
