/** Pure selection logic for the repo picker. Keys are `watchKey` strings; `visible` is the flat list of rows shown. */

/** Set every key in `keys` to `on`. Returns a new set. */
export function setMany(picked: ReadonlySet<string>, keys: ReadonlyArray<string>, on: boolean): Set<string> {
  const next = new Set(picked);
  for (const k of keys) {
    if (on) next.add(k);
    else next.delete(k);
  }
  return next;
}

/** Select all: only the rows currently shown (all rows when no filter is active). */
export const selectAllVisible = (picked: ReadonlySet<string>, visible: ReadonlyArray<string>) => setMany(picked, visible, true);

/** Select none: only the rows currently shown. */
export const selectNoneVisible = (picked: ReadonlySet<string>, visible: ReadonlyArray<string>) => setMany(picked, visible, false);

/**
 * Range select: every visible row between `anchor` and `target` (inclusive, either direction) takes `on`.
 * An anchor that is not visible (e.g. after a filter change) degrades to a single-row toggle of `target`.
 */
export function selectRange(
  picked: ReadonlySet<string>,
  visible: ReadonlyArray<string>,
  anchor: string | null,
  target: string,
  on: boolean,
): Set<string> {
  const a = anchor === null ? -1 : visible.indexOf(anchor);
  const b = visible.indexOf(target);
  if (b < 0) return setMany(picked, [target], on);
  if (a < 0) return setMany(picked, [target], on);
  const [lo, hi] = a < b ? [a, b] : [b, a];
  return setMany(picked, visible.slice(lo, hi + 1), on);
}

/** Tri-state of a group: all, none or some of its keys picked. */
export function groupState(picked: ReadonlySet<string>, keys: ReadonlyArray<string>): "all" | "none" | "some" {
  let n = 0;
  for (const k of keys) if (picked.has(k)) n++;
  if (n === 0) return "none";
  return n === keys.length ? "all" : "some";
}

/** Keys of repos whose owner equals `login` (case-insensitive). Empty when login is unknown. */
export function mineKeys<T extends { owner: string }>(
  groups: ReadonlyArray<T>,
  login: string | undefined,
  keyOf: (owner: string, group: T) => string[],
): string[] {
  if (!login) return [];
  const l = login.toLowerCase();
  return groups.filter((g) => g.owner.toLowerCase() === l).flatMap((g) => keyOf(g.owner, g));
}
