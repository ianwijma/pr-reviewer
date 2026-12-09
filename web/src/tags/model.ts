import type { Label } from "../generated/Label";

/** Tag text is 1 to 32 characters once trimmed (spec section 8). */
export const MAX_TAG = 32;

export type TagError = "empty" | "long";

/** Length of the trimmed name in characters (code points), the way the server counts: "😀" is 1, not 2. */
export const tagLength = (name: string): number => Array.from(name.trim()).length;

export const tagError = (name: string): TagError | null => {
  const n = tagLength(name);
  if (n === 0) return "empty";
  return n > MAX_TAG ? "long" : null;
};

export const sameTag = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

export const hasTag = (tags: ReadonlyArray<string>, name: string) => tags.some((t) => sameTag(t, name));

export const findTag = (tags: ReadonlyArray<string>, name: string): string | undefined => tags.find((t) => sameTag(t, name));

export const prCount = (n: number) => `${n} ${n === 1 ? "PR" : "PRs"}`;

/** What the popover shows for one tag: how many of the target PRs carry it. */
export type Have = "none" | "some" | "all";

export function have(per: ReadonlyArray<ReadonlyArray<string>>, tag: string): { state: Have; n: number } {
  const n = per.filter((tags) => hasTag(tags, tag)).length;
  return { state: n === 0 ? "none" : n === per.length ? "all" : "some", n };
}

/** The count text of a popover row: "6 PRs" for one PR, "all 3" / "1 of 3" / "none" for a selection. */
export function haveText(per: ReadonlyArray<ReadonlyArray<string>>, tag: string, total: number): string {
  if (per.length <= 1) return prCount(total);
  const { state, n } = have(per, tag);
  return state === "all" ? `all ${per.length}` : state === "none" ? "none" : `${n} of ${per.length}`;
}

/** Add `tag` to every list, or remove it from every list when all of them have it (mixed adds). */
export function toggled(per: ReadonlyArray<ReadonlyArray<string>>, tag: string): string[][] {
  const all = have(per, tag).state === "all";
  return per.map((tags) => {
    if (all) return tags.filter((t) => !sameTag(t, tag));
    return hasTag(tags, tag) ? [...tags] : [...tags, tag];
  });
}

/** One entry of the popover list. `create` is always last. */
export type Entry = { kind: "tag"; tag: string } | { kind: "create"; name: string };

export interface PopoverView {
  entries: Entry[];
  /** The index Enter acts on before the user moves: the create row, else the exact match, else the first row. */
  start: number;
  /** The existing tag the query names with other letter case (the "same tag" note). */
  sameAs: string | null;
  error: TagError | null;
  query: string;
}

/** Rows for a query: tags that contain it (case-insensitive), then the create row when the name is new. */
export function popoverView(known: ReadonlyArray<string>, queryRaw: string): PopoverView {
  const query = queryRaw.trim();
  const q = query.toLowerCase();
  const error = query.length === 0 ? null : tagError(query);
  const entries: Entry[] = known.filter((t) => t.toLowerCase().includes(q)).map((tag) => ({ kind: "tag", tag }));
  const exact = findTag(known, query);
  if (query.length > 0 && !exact && error === null) entries.push({ kind: "create", name: query });
  let start = 0;
  if (query.length > 0) {
    const last = entries[entries.length - 1];
    if (last?.kind === "create") start = entries.length - 1;
    else if (exact) start = Math.max(0, entries.findIndex((e) => e.kind === "tag" && e.tag === exact));
  }
  return { entries, start, sameAs: exact && exact !== query ? exact : null, error, query };
}

/** Rename check against the other tags: null when fine. A case-only change of the same tag is allowed. */
export function renameProblem(known: ReadonlyArray<string>, from: string, to: string): "empty" | "long" | "exists" | null {
  const err = tagError(to);
  if (err) return err;
  const clash = known.some((t) => t !== from && sameTag(t, to));
  return clash ? "exists" : null;
}

/** Local tags first, then native labels; rows show at most 2 items (one chip and "+N" beyond that). */
export interface RowChips {
  shown: Array<{ kind: "tag"; name: string } | { kind: "label"; name: string; color: string }>;
  more: { n: number; title: string } | null;
}

export function rowChips(tags: ReadonlyArray<string>, labels: ReadonlyArray<Label>): RowChips {
  const all: Array<{ kind: "tag"; name: string } | { kind: "label"; name: string; color: string }> = [
    ...tags.map((name) => ({ kind: "tag" as const, name })),
    ...labels.map((l) => ({ kind: "label" as const, name: l.name, color: l.color })),
  ];
  if (all.length <= 2) return { shown: all, more: null };
  const hidden = all.slice(1);
  const onlyLabels = hidden.every((h) => h.kind === "label");
  return {
    shown: all.slice(0, 1),
    more: { n: hidden.length, title: `${hidden.map((h) => h.name).join(", ")}${onlyLabels ? " (GitHub labels)" : ""}` },
  };
}

/** A GitHub label colour is 6 hex digits without "#"; anything else falls back to the neutral border colour. */
export const labelColor = (color: string): string | undefined => (/^[0-9a-f]{3,8}$/i.test(color) ? `#${color}` : undefined);
