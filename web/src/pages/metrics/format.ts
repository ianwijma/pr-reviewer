import type { MetricsDays } from "../../api/metrics";

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const two = (n: number) => String(n).padStart(2, "0");
const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;

/** "7 h 40 m", "2 h 05 m", "42 m", "<1 m". No value gives an en dash. */
export function formatDuration(ms: number | null | undefined): string {
  if (ms == null) return "–";
  const minutes = Math.round(ms / MIN);
  if (minutes < 1) return ms > 0 ? "<1 m" : "0 m";
  const h = Math.floor(minutes / 60);
  return h === 0 ? `${minutes} m` : `${h} h ${two(minutes % 60)} m`;
}

export const formatPercent = (v: number | null | undefined): string => (v == null ? "–" : `${Math.round(v * 100)}%`);

/** "Nov 8" for a `YYYY-MM-DD` day or an ISO timestamp, in UTC (the report is UTC). */
export function formatDay(iso: string): string {
  const d = new Date(iso.length === 10 ? `${iso}T00:00:00Z` : iso);
  if (Number.isNaN(d.getTime())) return iso;
  return `${MONTHS[d.getUTCMonth()]} ${d.getUTCDate()}`;
}

/** "Nov 8 – Dec 8, 2026". */
export function formatRange(from: string, to: string): string {
  const a = new Date(from);
  const b = new Date(to);
  if (Number.isNaN(a.getTime()) || Number.isNaN(b.getTime())) return "";
  return `${formatDay(from)} – ${formatDay(to)}, ${b.getUTCFullYear()}`;
}

/**
 * "12% faster than the 30 days before" / "8 min slower than the 30 days before".
 * Lower is better. Nothing when either period has no data.
 */
export function deltaText(current: number | null, previous: number | null, days: MetricsDays): string | null {
  if (current == null || previous == null) return null;
  const diff = current - previous;
  const before = `the ${days} days before`;
  if (Math.abs(diff) < MIN) return `same as ${before}`;
  const word = diff < 0 ? "faster" : "slower";
  if (Math.abs(diff) < HOUR || previous <= 0) return `${Math.round(Math.abs(diff) / MIN)} min ${word} than ${before}`;
  return `${Math.round((Math.abs(diff) / previous) * 100)}% ${word} than ${before}`;
}

/** "merged today · 14 days left", "merged 2 days ago · 12 days left". */
export function windowText(mergedAt: string, windowEnds: string, now: number = Date.now()): string {
  const merged = new Date(mergedAt).getTime();
  const ends = new Date(windowEnds).getTime();
  if (Number.isNaN(merged) || Number.isNaN(ends)) return "";
  const ago = Math.max(0, Math.floor((now - merged) / DAY));
  const left = Math.max(0, Math.ceil((ends - now) / DAY));
  const plural = (n: number) => `${n} ${n === 1 ? "day" : "days"}`;
  return `merged ${ago === 0 ? "today" : `${plural(ago)} ago`} · ${plural(left)} left`;
}

/** `github:github.com/acme/api#4120` -> forge, "acme/api #4120". */
export function parsePrKey(prKey: string): { forge: "github" | "bitbucket"; ref: string } {
  const [forgePart = "", rest = prKey] = prKey.split(/:(.*)/s);
  const hash = rest.lastIndexOf("#");
  const repo = hash >= 0 ? rest.slice(0, hash) : rest;
  const number = hash >= 0 ? rest.slice(hash) : "";
  const parts = repo.split("/");
  const short = parts.length >= 3 ? parts.slice(1).join("/") : repo;
  return { forge: forgePart === "bitbucket" ? "bitbucket" : "github", ref: `${short} ${number}`.trim() };
}

/** `host/owner/repo` -> `owner/repo`. */
export const shortRepo = (repo: string): string => {
  const parts = repo.split("/");
  return parts.length >= 3 ? parts.slice(1).join("/") : repo;
};
