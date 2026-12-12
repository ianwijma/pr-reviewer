import { relativeAgo, useNow } from "./time";

/** What a panel knows about its own data: the query's last good fetch and how often it refreshes. */
export interface Freshness {
  /** ms since epoch of the last good fetch (react-query `dataUpdatedAt`); 0 when none. */
  updatedAt: number;
  /** How often the panel refreshes; the marker shows once the data is older than two of these. */
  intervalMs: number;
  /** Refreshes that failed since the last good one. */
  failures: number;
  onRefresh: () => void;
}

/** The background sync polls every 60 s; clusters and metrics refresh when a sync finishes. */
export const SYNC_POLL_MS = 60_000;

/** Stale after two missed refreshes (docs/designs/banners.html, plan 3.14). */
export const isOlderThanInterval = (updatedAt: number, intervalMs: number, now: number): boolean =>
  updatedAt > 0 && now - updatedAt > 2 * intervalMs;

/**
 * The stale-data marker of plan 3.14: a chip in the panel header plus a Refresh (or Retry) button.
 * The data stays visible. Renders nothing while the data is fresh.
 * `prr` is the hook prefix of the panel; the chip is `${prr}` and the button `${prr}.action`.
 */
export function StaleMarker({ fresh, prr }: { fresh: Freshness; prr: string }) {
  const now = useNow(30_000);
  if (!isOlderThanInterval(fresh.updatedAt, fresh.intervalMs, now)) return null;
  const failed = fresh.failures > 0;
  const text = failed
    ? `Stale · refresh failed${fresh.failures > 1 ? ` ${fresh.failures} times` : ""}`
    : `Stale · last synced ${relativeAgo(fresh.updatedAt, now)}`;
  return (
    <>
      <span
        className={`chip ${failed ? "bad" : "warn"}`}
        data-ui="chip"
        data-tone={failed ? "bad" : "warn"}
        role="status"
        title={`Last synced ${relativeAgo(fresh.updatedAt, now)}`}
        data-prr={prr}
      >
        {text}
      </span>
      <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={fresh.onRefresh} data-prr={`${prr}.action`}>
        {failed ? "Retry" : "Refresh"}
      </button>
    </>
  );
}
