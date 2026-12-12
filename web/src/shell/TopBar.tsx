import * as Popover from "@radix-ui/react-popover";
import { Link, useRouterState } from "@tanstack/react-router";
import { useLive } from "../api/events";
import { useMemo } from "react";
import type { RepoCap } from "../generated/RepoCap";
import { useAppState, useInbox } from "../api/hooks";
import type { Forge } from "../generated/Forge";
import type { RateBudget } from "../generated/RateBudget";
import { reviewPrKey } from "../keys/reviewKey";
import { useUi, useUiStore } from "../keys/ui";
import { useQueueNav } from "../queue/queue";
import { useTheme } from "../theme/switch";
import { clockTime, relativeAgo, relativeIn, useNow } from "./time";

const NAV = [
  { to: "/inbox", label: "Inbox", key: "g i", prefix: "/inbox" },
  { to: "/bulk", label: "Bulk", key: "g b", prefix: "/bulk" },
  { to: "/jobs", label: "AI jobs", key: "g j", prefix: "/jobs" },
  { to: "/metrics", label: "Metrics", key: "g m", prefix: "/metrics" },
  { to: "/audit", label: "Audit log", key: "g l", prefix: "/audit" },
  { to: "/settings", label: "Settings", key: "g s", prefix: "/settings" },
] as const;

const FORGE_ORDER: ReadonlyArray<Forge> = ["github", "bitbucket"];

const TONE = { green: undefined, amber: "warn", red: "bad" } as const;

/** GitHub keeps its first hook names; Bitbucket gets the same shape under `bitbucket-rate`. */
const RATE = {
  github: { prr: "app.topbar.status.github-rate", short: "GH", name: "GitHub" },
  bitbucket: { prr: "app.topbar.status.bitbucket-rate", short: "BB", name: "Bitbucket" },
} as const;

function BudgetStatus({ budget, cap, now }: { budget: RateBudget; cap?: RepoCap | null; now: number }) {
  const r = RATE[budget.forge];
  const tone = TONE[budget.level];
  const pct = budget.limit > 0 ? Math.round((budget.remaining / budget.limit) * 100) : 0;
  const reset = Date.parse(budget.resetAt);
  const approx = budget.estimated ? "~" : "";
  return (
    <Popover.Root>
      <Popover.Trigger asChild>
        <span role="button" tabIndex={0} className="cursor-pointer" aria-label={`${r.name} rate budget details`} data-forge={budget.forge} data-prr={r.prr}>
          <i className={`dot${tone ? ` ${tone}` : ""}`} data-ui="dot" data-tone={tone} data-level={budget.level} data-prr={`${r.prr}.dot`} />
          <span data-prr={`${r.prr}.label`}>{r.short} {approx}{budget.remaining.toLocaleString("en-US")} left</span>
          {budget.estimated && (
            <>
              {" "}
              <span data-text="secondary" data-prr={`${r.prr}.estimated`}>estimated</span>
            </>
          )}
        </span>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content align="end" sideOffset={6} className="z-50 p-3 min-w-56" data-ui="card" data-surface="raised" data-prr={`${r.prr}.popover`}>
          <b data-prr={`${r.prr}.popover.title`}>{r.name} rate budget</b>
          <div data-prr={`${r.prr}.popover.remaining`}>
            {approx}{budget.remaining.toLocaleString("en-US")} of {budget.limit.toLocaleString("en-US")} left ({pct}%)
          </div>
          {budget.estimated && (
            <div data-text="secondary" data-prr={`${r.prr}.popover.estimated`}>
              {r.name} does not report this. prr counts its own calls, so the number is an estimate.
            </div>
          )}
          {!Number.isNaN(reset) && (
            <div data-text="secondary" data-prr={`${r.prr}.popover.reset`}>
              Resets at {clockTime(reset)} ({relativeIn(reset, now)})
            </div>
          )}
          {cap && cap.forge === budget.forge && (
            <div data-text="secondary" data-prr={`${r.prr}.popover.cap`}>{repoCapText(cap)}</div>
          )}
          <div data-text="secondary" data-prr={`${r.prr}.popover.note`}>
            Refresh slows down as the budget falls and pauses below 15%.
          </div>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** "Bitbucket: 30 of 45 repos per cycle" (spec 5.4). */
const repoCapText = (cap: RepoCap) => `${RATE[cap.forge].name}: ${cap.polled} of ${cap.total} repos per cycle`;

export function TopBar() {
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const live = useLive();
  const inbox = useInbox();
  const appState = useAppState();
  const theme = useTheme();
  const now = useNow();
  const { connectStep, inboxSearch } = useUi();
  const uiStore = useUiStore();
  // The settings mockups show only the theme toggle in the status area.
  const settingsScreen = pathname.startsWith("/settings");
  const inboxScreen =pathname.startsWith("/inbox");
  // The bulk screen shows the same box ("Filter clusters…", bulk.html) and shares its text with the page.
  const bulkScreen = pathname.startsWith("/bulk");
  const reviewScreen = pathname.startsWith("/pr/");
  const reviewKey = reviewPrKey(pathname);
  const queue = useQueueNav(reviewKey);

  // One chip per connected forge (decision 100): the live budget wins over the one in the inbox answer.
  const budgets = useMemo(() => {
    const all: Partial<Record<Forge, RateBudget>> = {};
    for (const b of inbox.data?.budgets ?? []) all[b.forge ?? "github"] = b;
    return { ...all, ...live.budgets };
  }, [inbox.data?.budgets, live.budgets]);
  const connected = appState.data?.accounts.map((a) => a.forge);
  const chips = FORGE_ORDER.filter((f) => budgets[f] && (connected === undefined || connected.includes(f)));
  const repoCaps = (inbox.data?.repoCaps ?? []).filter((c) => connected?.includes(c.forge));
  const syncedAtMs = live.lastSyncAt ?? (inbox.data?.syncedAt ? Date.parse(inbox.data.syncedAt) : NaN);
  let syncText = "Not synced yet";
  if (live.syncing) syncText = "Syncing…";
  else if (live.syncError) syncText = "Sync failed";
  else if (!Number.isNaN(syncedAtMs)) syncText = `Synced ${relativeAgo(syncedAtMs, now)}`;

  const firstRun = pathname.startsWith("/connect");
  const themeToggle = (
    <span
      className="chip filter cursor-pointer"
      data-ui="chip"
      data-tone="filter"
      role="button"
      tabIndex={0}
      title={`Theme: ${theme.theme}, ${theme.mode}`}
      onClick={theme.cycleMode}
      data-prr="app.topbar.status.theme-toggle"
    >
      <span data-prr="app.topbar.status.theme-toggle.label">Theme</span>{" "}
      <span className="kbd" data-ui="keycap" data-prr="app.topbar.status.theme-toggle.key">⇧T</span>
    </span>
  );

  if (firstRun) {
    // First-run bar of the connect mockups: brand, "First run", then "Step N of 3" and the theme toggle.
    return (
      <header className="topbar" data-prr="app.topbar">
        <span data-prr="app.topbar.lights" data-ui="lights" aria-hidden="true" />
        <span data-prr="app.topbar.decoration" aria-hidden="true" />
        <div className="brand" data-prr="app.topbar.brand">
          <i data-prr="app.topbar.brand.mark" />
          <span data-prr="app.topbar.brand.name">prr</span>
        </div>
        <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="connect.topbar.badge">First run</span>
        <div className="spacer" data-prr="app.topbar.spacer" />
        <div className="status" data-prr="app.topbar.status">
          <span data-text="secondary" data-prr="app.topbar.status.sync">Step {connectStep} of 3</span>
          {themeToggle}
        </div>
      </header>
    );
  }

  return (
    <header className="topbar" data-prr="app.topbar">
      <span data-prr="app.topbar.lights" data-ui="lights" aria-hidden="true" />
      <span data-prr="app.topbar.decoration" aria-hidden="true" />
      <div className="brand" data-prr="app.topbar.brand">
        <i data-prr="app.topbar.brand.mark" />
        <span data-prr="app.topbar.brand.name">prr</span>
      </div>
      <nav className="nav" aria-label="Main" data-prr="app.topbar.nav">
        {NAV.map((n) => (
          <Link key={n.to} to={n.to} search={n.to === "/inbox" && reviewKey ? ({ focus: reviewKey } as never) : undefined} data-prr="app.topbar.nav.item" data-ui="nav-item" data-current={pathname.startsWith(n.prefix) ? "" : undefined}>
            <span data-prr="app.topbar.nav.item.label">{n.label}</span>{" "}
            <span className="kbd" data-ui="keycap" data-prr="app.topbar.nav.item.key">{n.key}</span>
          </Link>
        ))}
      </nav>
      {inboxScreen || bulkScreen ? (
        <div className="search" role="search" data-surface="well" data-prr="app.topbar.search">
          <input
            type="text"
            className="flex-1 min-w-0 outline-none"
            style={{ border: 0 }}
            placeholder={bulkScreen ? "Filter clusters…" : "Filter or search PRs…"}
            aria-label={bulkScreen ? "Filter clusters" : "Search pull requests"}
            value={inboxSearch}
            onChange={(e) => uiStore.setInboxSearch(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") (e.target as HTMLInputElement).blur();
            }}
            data-prr-focus="search"
            data-prr="app.topbar.search.label"
          />
          <span className="kbd" data-ui="keycap" data-prr="app.topbar.search.key">/</span>
        </div>
      ) : (
        <div className="spacer" data-prr="app.topbar.spacer" />
      )}
      <div className="status" data-prr="app.topbar.status">
        {reviewScreen && queue.pos && (
          <>
            <span className="chip outline" data-ui="chip" data-tone="outline" title={queue.pos.label ? `Queue: ${queue.pos.label}` : undefined} data-prr="app.topbar.status.queue">
              {queue.pos.index} of {queue.pos.total} in queue
            </span>
            <span data-prr="app.topbar.status.prev">
              <button type="button" disabled={!queue.pos.prev} data-disabled={queue.pos.prev ? undefined : ""} onClick={queue.goPrev} className="btn sm" data-ui="button" data-size="sm" data-prr="app.topbar.status.prev.button">
                ‹ Prev <span className="kbd" data-ui="keycap" data-prr="app.topbar.status.prev.key">⇧N</span>
              </button>
            </span>
            <span data-prr="app.topbar.status.next">
              <button type="button" disabled={!queue.pos.next} data-disabled={queue.pos.next ? undefined : ""} onClick={queue.goNext} className="btn sm" data-ui="button" data-size="sm" data-prr="app.topbar.status.next.button">
                Next PR › <span className="kbd" data-ui="keycap" data-prr="app.topbar.status.next.key">n</span>
              </button>
            </span>
          </>
        )}
        {!settingsScreen && !reviewScreen && (
          <>
            {chips.map((f) => (
              <BudgetStatus key={f} budget={budgets[f]!} cap={repoCaps.find((c) => c.forge === f) ?? null} now={now} />
            ))}
            {repoCaps.map((c) => (
              <span key={c.forge} data-text="secondary" data-prr="app.topbar.status.repo-cap">{repoCapText(c)}</span>
            ))}
            <span data-prr="app.topbar.status.sync" data-text="secondary" data-syncing={live.syncing ? "" : undefined}>{syncText}</span>
            <span className="chip ai" data-ui="chip" data-tone="ai" data-prr="app.topbar.status.ai-jobs">AI jobs</span>
          </>
        )}
        {themeToggle}
      </div>
    </header>
  );
}
