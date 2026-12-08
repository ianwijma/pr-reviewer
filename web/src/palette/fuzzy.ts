/** Is every char of `needle` in `hay`, in order? */
function subsequence(needle: string, hay: string): boolean {
  let i = 0;
  for (const ch of hay) {
    if (ch === needle[i] && ++i === needle.length) return true;
  }
  return needle.length === 0;
}

/**
 * Score a query against searchable fields (the first one is the label). 0 = no match.
 * Every whitespace-separated token must be a substring of some field (`#4412`, `acme/api`);
 * a token of 3+ characters may also match the label as a loose subsequence.
 */
export function fuzzyScore(query: string, fields: readonly string[]): number {
  const q = query.trim().toLowerCase();
  if (!q) return 1;
  const hay = fields.map((f) => f.toLowerCase());
  let total = 0;
  for (const token of q.split(/\s+/)) {
    let best = 0;
    hay.forEach((h, i) => {
      const at = h.indexOf(token);
      if (at >= 0) best = Math.max(best, 100 - Math.min(at, 50) + (at === 0 ? 20 : 0) + (i === 0 ? 10 : 0));
      else if (i === 0 && token.length >= 3 && subsequence(token, h)) best = Math.max(best, 10);
    });
    if (best === 0) return 0;
    total += best;
  }
  return total;
}

/** Split `label` around the first query token found in it, for the `<mark>` highlight. */
export function matchRange(label: string, query: string): [number, number] | null {
  const token = query.trim().toLowerCase().split(/\s+/)[0];
  if (!token) return null;
  const at = label.toLowerCase().indexOf(token);
  return at >= 0 ? [at, at + token.length] : null;
}
