import * as Popover from "@radix-ui/react-popover";
import { useState } from "react";
import type { CiState } from "../../generated/CiState";
import type { Forge } from "../../generated/Forge";
import type { InboxSort } from "../../generated/InboxSort";
import type { RiskTier } from "../../generated/RiskTier";
import { useScope } from "../../keys/KeysProvider";
import { TagFilter } from "../../tags/TagFilter";
import { relativeAgo } from "../../shell/time";
import {
  type AgeBucket,
  type Filters,
  NO_FILTERS,
  SORTS,
  type SizeBucket,
  type Tri,
  filtersActive,
} from "./model";

interface Opt {
  key: string;
  label: string;
}

/** A filter chip that opens a small list. `value` "" means no filter. */
function Menu({
  title,
  prr,
  options,
  value,
  onChange,
  anyLabel = "Any",
}: {
  title: string;
  prr: string;
  options: ReadonlyArray<Opt>;
  value: string;
  onChange: (key: string) => void;
  anyLabel?: string;
}) {
  const [open, setOpen] = useState(false);
  useScope("overlay", open);
  const current = options.find((o) => o.key === value);
  const all: Opt[] = [{ key: "", label: anyLabel }, ...options];
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger asChild>
        <button
          type="button"
          className={current ? "chip acc" : "chip filter"}
          data-ui="chip"
          data-tone={current ? "accent" : "filter"}
          data-prr={prr}
        >
          {current ? `${title}: ${current.label}` : title} ▾
        </button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          align="start"
          sideOffset={6}
          className="z-50 p-2 flex flex-col gap-1 min-w-40 max-h-72 overflow-auto"
          data-ui="card"
          data-surface="raised"
          data-prr={`${prr}.menu`}
        >
          {all.map((o) => (
            <button
              key={o.key || "any"}
              type="button"
              role="menuitemradio"
              aria-checked={o.key === value}
              className="btn sm"
              data-ui="button"
              data-size="sm"
              data-selected={o.key === value ? "" : undefined}
              onClick={() => {
                onChange(o.key);
                setOpen(false);
              }}
              data-prr={`${prr}.menu.item`}
            >
              {o.label}
            </button>
          ))}
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

const SIZES: Opt[] = [
  { key: "S", label: "S (< 50 lines)" },
  { key: "M", label: "M (< 250)" },
  { key: "L", label: "L (< 1000)" },
  { key: "XL", label: "XL (1000+)" },
];
const CIS: Opt[] = [
  { key: "success", label: "Passing" },
  { key: "failure", label: "Failing" },
  { key: "pending", label: "Running" },
  { key: "error", label: "Error" },
  { key: "none", label: "No CI" },
];
const AGES: Opt[] = [
  { key: "day", label: "< 1 day" },
  { key: "week", label: "< 1 week" },
  { key: "older", label: "Older" },
];
const BOTS: Opt[] = [
  { key: "only", label: "Bots only" },
  { key: "hide", label: "Hide bots" },
];
const DRAFTS: Opt[] = [
  { key: "only", label: "Drafts only" },
  { key: "hide", label: "Hide drafts" },
];

const FORGE_OPTS: Opt[] = [
  { key: "github", label: "GitHub" },
  { key: "bitbucket", label: "Bitbucket" },
];

const RISKS: Opt[] = [
  { key: "low", label: "Low" },
  { key: "medium", label: "Med" },
  { key: "high", label: "High" },
];

const LATER_FILTERS = ["AI review"] as const;

export function Toolbar({
  filters,
  setFilters,
  repos,
  authors,
  tagOptions,
  sort,
  setSort,
  staleSince,
  now,
  groupByCluster,
  setGroupByCluster,
}: {
  /** Group by `Cluster` is on: a row is listed under each of its clusters. */
  groupByCluster: boolean;
  setGroupByCluster: (on: boolean) => void;
  filters: Filters;
  setFilters: (f: Filters) => void;
  repos: string[];
  authors: string[];
  /** Local tags of the PRs in the current view, with counts (the Tag filter list). */
  tagOptions: { tags: Array<{ tag: string; count: number }>; none: number };
  sort: InboxSort;
  setSort: (s: InboxSort) => void;
  /** ms of the last sync when it is older than two poll intervals, else null. */
  staleSince: number | null;
  now: number;
}) {
  const set = <K extends keyof Filters>(k: K, v: Filters[K]) => setFilters({ ...filters, [k]: v });
  const [sortOpen, setSortOpen] = useState(false);
  useScope("overlay", sortOpen);
  const sortLabel = SORTS.find((s) => s.id === sort)?.label ?? "";

  return (
    <div className="toolbar flex-wrap" data-prr="inbox.toolbar">
      <Menu title="Forge" prr="inbox.toolbar.filter" value={filters.forge ?? ""} options={FORGE_OPTS} onChange={(k) => set("forge", (k || null) as Forge | null)} />
      <Menu title="Repo" prr="inbox.toolbar.filter" value={filters.repo ?? ""} options={repos.map((r) => ({ key: r, label: r }))} onChange={(k) => set("repo", k || null)} />
      <Menu title="Author" prr="inbox.toolbar.filter" value={filters.author ?? ""} options={authors.map((a) => ({ key: a, label: a }))} onChange={(k) => set("author", k || null)} />
      <Menu title="Bot" prr="inbox.toolbar.filter" value={filters.bot === "any" ? "" : filters.bot} options={BOTS} onChange={(k) => set("bot", (k || "any") as Tri)} />
      <Menu title="Size" prr="inbox.toolbar.filter" value={filters.size ?? ""} options={SIZES} onChange={(k) => set("size", (k || null) as SizeBucket | null)} />
      <Menu title="CI" prr="inbox.toolbar.filter" value={filters.ci ?? ""} options={CIS} onChange={(k) => set("ci", (k || null) as CiState | null)} />
      <Menu title="Draft" prr="inbox.toolbar.filter" value={filters.draft === "any" ? "" : filters.draft} options={DRAFTS} onChange={(k) => set("draft", (k || "any") as Tri)} />
      <Menu title="Age" prr="inbox.toolbar.filter" value={filters.age ?? ""} options={AGES} onChange={(k) => set("age", (k || null) as AgeBucket | null)} />
      <Menu title="Risk" prr="inbox.toolbar.filter" value={filters.risk ?? ""} options={RISKS} onChange={(k) => set("risk", (k || null) as RiskTier | null)} />
      {LATER_FILTERS.map((name) => (
        <span key={name} className="chip filter" data-ui="chip" data-tone="filter" data-disabled="" aria-disabled="true" data-prr="inbox.toolbar.filter">
          {name} ▾
        </span>
      ))}
      <TagFilter value={{ tags: filters.tags, noTag: filters.noTag }} options={tagOptions} onChange={(v) => setFilters({ ...filters, tags: v.tags, noTag: v.noTag })} />
      {filtersActive(filters) && (
        <button type="button" className="chip outline" data-ui="chip" data-tone="outline" onClick={() => setFilters(NO_FILTERS)} data-prr="inbox.toolbar.filter-clear">
          Clear
        </button>
      )}
      {staleSince !== null && (
        <span className="chip warn" data-ui="chip" data-tone="warn" role="status" data-prr="inbox.toolbar.stale">
          Stale: synced {relativeAgo(staleSince, now)}
        </span>
      )}
      <span className="spacer flex-1" data-prr="inbox.toolbar.spacer" />
      {/* One block: when the toolbar wraps, Group by and Sort move together and the sort control stays beside "Sort". */}
      <div className="flex items-center gap-1.5 flex-none ml-auto" data-prr="inbox.toolbar.view">
      <span data-text="secondary" data-prr="inbox.toolbar.group-label">Group by</span>
      <button
        type="button"
        className={groupByCluster ? "chip acc" : "chip filter"}
        data-ui="chip"
        data-tone={groupByCluster ? "accent" : "filter"}
        aria-pressed={groupByCluster}
        title={groupByCluster ? "Grouped by cluster; click to ungroup" : "Group the list by cluster"}
        onClick={() => setGroupByCluster(!groupByCluster)}
        data-prr="inbox.toolbar.group-value"
      >
        Cluster ▾
      </button>
      <span className="chip acc" data-ui="chip" data-tone="accent" data-disabled="" aria-disabled="true" data-prr="inbox.toolbar.group-value">Risk ▾</span>
      <span data-text="secondary" data-prr="inbox.toolbar.sort-label">Sort</span>
      <Popover.Root open={sortOpen} onOpenChange={setSortOpen}>
        <Popover.Trigger asChild>
          <button type="button" className="chip outline" data-ui="chip" data-tone="outline" data-prr="inbox.toolbar.sort-value">
            {sortLabel} ▾
          </button>
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Content align="end" sideOffset={6} className="z-50 p-2 flex flex-col gap-1 min-w-40" data-ui="card" data-surface="raised" data-prr="inbox.toolbar.sort-value.menu">
            {SORTS.map((s) => (
              <button
                key={s.id}
                type="button"
                role="menuitemradio"
                aria-checked={s.id === sort}
                className="btn sm"
                data-ui="button"
                data-size="sm"
                data-selected={s.id === sort ? "" : undefined}
                onClick={() => {
                  setSort(s.id);
                  setSortOpen(false);
                }}
                data-prr="inbox.toolbar.sort-value.menu.item"
              >
                {s.label}
              </button>
            ))}
          </Popover.Content>
        </Popover.Portal>
      </Popover.Root>
      </div>
    </div>
  );
}
