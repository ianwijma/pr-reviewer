import { useMemo, useState } from "react";
import { StaleMarker, SYNC_POLL_MS } from "../../shell/StaleMarker";
import { METRICS_PERIODS, useMetrics, type MetricsDays, type MetricsForge } from "../../api/metrics";
import { ENGINE_LABEL } from "../../api/aiChoice";
import type { MetricsReport } from "../../generated/MetricsReport";
import type { PrecisionRow } from "../../generated/PrecisionRow";
import { useKeyHandlers, useScope } from "../../keys/KeysProvider";
import { ForgeLogo } from "../inbox/ForgeLogo";
import { DepthSpeedChart, TrendChart } from "./Charts";
import { daysAfterText, deltaText, formatDuration, formatPercent, formatRange, parsePrKey, shortRepo, windowText } from "./format";
import "./metrics.css";

const FORGES: ReadonlyArray<[MetricsForge, string]> = [
  ["github", "GitHub"],
  ["bitbucket", "Bitbucket"],
];

const engineName = (e: string) => (e in ENGINE_LABEL ? ENGINE_LABEL[e as keyof typeof ENGINE_LABEL] : e);
const capitalise = (s: string) => (s ? s[0]!.toUpperCase() + s.slice(1) : s);
const WINDOW_SHOWN = 5;
const round1 = (n: number) => Math.round(n * 10) / 10;

function Tile({ label, value, sub }: { label: string; value: string; sub?: string | null }) {
  return (
    <div className="tl" data-ui="tile" data-prr="metrics.tile">
      <span data-text="secondary" className="s" data-prr="metrics.tile.label">{label}</span>
      <span className="v" data-prr="metrics.tile.value">{value}</span>
      {sub ? <span data-text="secondary" className="s" data-prr="metrics.tile.delta">{sub}</span> : null}
    </div>
  );
}

function Card({ prr, title, hint, badge, wide, children }: { prr: string; title: string; hint: string; badge?: boolean; wide?: boolean; children: React.ReactNode }) {
  return (
    <div className={`card ${wide ? "wide" : "half"}`} data-ui="card" data-prr={prr}>
      <div className="ch" data-ui="card-header" data-prr={`${prr}.header`}>
        {badge ? <span className="chip ai" data-ui="chip" data-tone="ai" data-prr={`${prr}.header.badge`}>AI</span> : null}
        <h2 data-prr={`${prr}.header.title`}>{title}</h2>
        <span className="spacer" data-prr={`${prr}.header.spacer`} />
        <span data-text="secondary" className="hint" data-prr={`${prr}.header.hint`}>{hint}</span>
      </div>
      <div className="cb" data-prr={`${prr}.body`}>{children}</div>
    </div>
  );
}

function Tiles({ report, days }: { report: MetricsReport; days: MetricsDays }) {
  const { tiles: t, previous: p } = report;
  const depthSub = ["of files viewed per PR"];
  if (t.commentsPer100Lines != null) depthSub.push(`${round1(t.commentsPer100Lines)} comments / 100 lines`);
  return (
    <>
      <Tile label="P75 time in review" value={formatDuration(t.p75ReviewMs)} sub={deltaText(t.p75ReviewMs, p.p75ReviewMs, days)} />
      <Tile label="P75 time to first action" value={formatDuration(t.p75FirstActionMs)} sub={deltaText(t.p75FirstActionMs, p.p75FirstActionMs, days)} />
      <Tile label="PRs reviewed" value={String(t.prsReviewed)} sub={`${t.prsReviewedByForge.github} GitHub · ${t.prsReviewedByForge.bitbucket} Bitbucket`} />
      <Tile label="Median depth" value={formatPercent(t.medianDepth)} sub={depthSub.join(" · ")} />
    </>
  );
}

function Precision({ rows }: { rows: ReadonlyArray<PrecisionRow> }) {
  const groups = useMemo(() => {
    const out: Array<{ category: string; rows: PrecisionRow[] }> = [];
    for (const r of rows) {
      let g = out.find((x) => x.category === r.category);
      if (!g) out.push((g = { category: r.category, rows: [] }));
      g.rows.push(r);
    }
    return out;
  }, [rows]);
  if (groups.length === 0) {
    return <span data-text="secondary" data-prr="metrics.precision.none">No AI findings decided in this period.</span>;
  }
  return (
    <div className="prec" data-prr="metrics.precision.rows">
      {groups.map((g, gi) => (
        <PrecisionGroup key={g.category} group={g} last={gi === groups.length - 1} />
      ))}
    </div>
  );
}

function PrecisionGroup({ group, last }: { group: { category: string; rows: PrecisionRow[] }; last: boolean }) {
  const span = group.rows.length + group.rows.filter((r) => r.alarm).length;
  return (
    <>
      {group.rows.map((r, i) => (
        <PrecisionRowView key={r.engine} row={r} category={i === 0 ? group.category : null} span={span} />
      ))}
      {last ? null : <span className="gap" data-prr="metrics.precision.gap" />}
    </>
  );
}

function PrecisionRowView({ row, category, span }: { row: PrecisionRow; category: string | null; span: number }) {
  const n = row.accepted + row.dismissed;
  return (
    <>
      {category != null ? (
        <span className="cat" style={{ gridRow: `span ${span}` }} data-prr="metrics.precision.cat">{capitalise(category)}</span>
      ) : null}
      <span className="eng" data-text="secondary" data-prr="metrics.precision.engine" style={category == null ? { gridColumn: 2 } : undefined}>
        {engineName(row.engine)}
      </span>
      <span className="bar" data-ui="meter" data-prr="metrics.precision.bar">
        <i style={{ width: `${Math.round((row.precision ?? 0) * 100)}%` }} data-ui="progress-fill" data-prr="metrics.precision.bar.fill" />
      </span>
      <span className="pct" data-prr="metrics.precision.value">
        {formatPercent(row.precision)} <span data-text="tertiary" data-prr="metrics.precision.value.n">n {n}</span>
      </span>
      {row.alarm ? (
        <span className="alarm" data-ui="warn-text" data-prr="metrics.precision.alarm">
          Over 70% of these findings were dismissed
        </span>
      ) : null}
    </>
  );
}

function PrRef({ prKey, prr }: { prKey: string; prr: string }) {
  const { forge, ref } = parsePrKey(prKey);
  return (
    <>
      <ForgeLogo forge={forge} prr={`${prr}.forge`} />
      <span className="mono" data-prr={`${prr}.ref`}>{ref}</span>
    </>
  );
}

function Reverts({ reverts }: { reverts: MetricsReport["reverts"] }) {
  const total = reverts.approvedMerged;
  const hit = new Set(reverts.followups.map((f) => f.prKey)).size;
  // Fewest days left first (the window end is merge + 14 days), then a "+N more" line.
  const windowShown = [...reverts.inWindow].sort((a, b) => a.windowEnds.localeCompare(b.windowEnds)).slice(0, WINDOW_SHOWN);
  const pct = total > 0 ? ` (${round1((hit / total) * 100)}%)` : "";
  return (
    <>
      <div className="rv" data-prr="metrics.reverts.summary">
        <span className="big" data-prr="metrics.reverts.summary.value">{hit} of {total}</span>
        <span data-text="secondary" data-prr="metrics.reverts.summary.text">
          merged PRs that I approved needed a revert or a fix-up PR in the 14 days after the merge{pct}.
          {reverts.approvedNotMerged > 0 ? (
            <span data-prr="metrics.reverts.summary.pending">
              {" "}{reverts.approvedNotMerged} approved {reverts.approvedNotMerged === 1 ? "PR is" : "PRs are"} not merged yet.
            </span>
          ) : null}
        </span>
      </div>
      {reverts.followups.length > 0 ? (
        <div className="rvl" data-ui="list" data-prr="metrics.reverts.list">
          {reverts.followups.map((f) => (
            <div key={`${f.prKey}-${f.kind}-${f.otherCreatedAt}-${f.otherTitle}`} data-kind={f.kind} data-prr="metrics.reverts.list.item">
              <PrRef prKey={f.prKey} prr="metrics.reverts.list.item" />
              <span data-prr="metrics.reverts.list.item.title">{f.title}</span>
              <span className="spacer" style={{ flex: 1 }} data-prr="metrics.reverts.list.item.spacer" />
              <span
                className={`chip ${f.kind === "revert" ? "high" : "med"}`}
                data-ui="chip"
                data-tone={f.kind === "revert" ? "high" : "med"}
                data-prr="metrics.reverts.list.item.kind"
              >
                {f.kind === "revert" ? "Reverted" : "Fix-up"}
              </span>
              {f.otherUrl ? (
                <a href={f.otherUrl} target="_blank" rel="noopener noreferrer" data-ui="link" data-prr="metrics.reverts.list.item.other">{f.otherTitle}</a>
              ) : (
                <span data-prr="metrics.reverts.list.item.other">{f.otherTitle}</span>
              )}
              <span data-text="secondary" data-prr="metrics.reverts.list.item.when">{daysAfterText(f.mergedAt, f.otherCreatedAt)}</span>
            </div>
          ))}
        </div>
      ) : null}
      <div className="sec-h" data-text="tertiary" data-prr="metrics.reverts.window-title">
        Still inside the 14-day window ({reverts.inWindow.length})
      </div>
      {reverts.inWindow.length > 0 ? (
        <div className="rvl" style={{ marginTop: 0 }} data-ui="list" data-prr="metrics.reverts.window">
          {windowShown.map((w) => (
            <div key={w.prKey} data-prr="metrics.reverts.window.item">
              <PrRef prKey={w.prKey} prr="metrics.reverts.window.item" />
              <span data-prr="metrics.reverts.window.item.title">{w.title}</span>
              <span className="spacer" style={{ flex: 1 }} data-prr="metrics.reverts.window.item.spacer" />
              <span data-text="secondary" data-prr="metrics.reverts.window.item.when">{windowText(w.mergedAt, w.windowEnds)}</span>
            </div>
          ))}
          {reverts.inWindow.length > WINDOW_SHOWN ? (
            <div data-text="secondary" data-prr="metrics.reverts.window.more">+{reverts.inWindow.length - WINDOW_SHOWN} more</div>
          ) : null}
        </div>
      ) : null}
    </>
  );
}

function Skeleton() {
  return (
    <>
      {[0, 1, 2, 3].map((i) => (
        <div key={i} className="tl" data-ui="tile" data-prr="metrics.loading.tile">
          <span className="skl" style={{ width: "60%" }} data-ui="skeleton" data-prr="metrics.loading.tile.label" />
          <span className="skl big" data-ui="skeleton" data-prr="metrics.loading.tile.value" />
          <span className="skl" style={{ width: "75%" }} data-ui="skeleton" data-prr="metrics.loading.tile.delta" />
        </div>
      ))}
      {["trend", "depth", "precision", "reverts"].map((k) => (
        <div key={k} className="card half" data-ui="card" data-prr="metrics.loading.card">
          <div className="ch" data-ui="card-header" data-prr="metrics.loading.card.header">
            <span className="skl" style={{ width: "40%" }} data-ui="skeleton" data-prr="metrics.loading.card.header.title" />
          </div>
          <div className="cb" data-prr="metrics.loading.card.body">
            {[90, 70, 80, 50].map((w, i) => (
              <span key={i} className="skl" style={{ display: "block", width: `${w}%` }} data-ui="skeleton" data-prr="metrics.loading.card.body.row" />
            ))}
          </div>
        </div>
      ))}
    </>
  );
}

const isEmpty = (r: MetricsReport) =>
  r.tiles.prsReviewed === 0 &&
  r.precision.length === 0 &&
  r.reverts.approvedMerged === 0 &&
  r.reverts.followups.length === 0 &&
  r.reverts.inWindow.length === 0;

export function MetricsPage() {
  useScope("metrics");
  const [days, setDays] = useState<MetricsDays>(30);
  const [forge, setForge] = useState<MetricsForge | "">("");
  const [repo, setRepo] = useState("");
  const metrics = useMetrics({ days, forge: forge || undefined, repo: repo || undefined });
  const report = metrics.data;
  const stale = !!report && (metrics.isPlaceholderData || metrics.isFetching);

  const step = (d: -1 | 1) => {
    const i = METRICS_PERIODS.indexOf(days) + d;
    const next = METRICS_PERIODS[Math.max(0, Math.min(METRICS_PERIODS.length - 1, i))]!;
    setDays(next);
  };
  useKeyHandlers({ "metrics.prev": () => step(-1), "metrics.next": () => step(1) });

  // The repo list is the report's, unfiltered; the Forge chip narrows what the Repo chip offers.
  const repoOptions = useMemo(
    () => (report?.repos ?? []).filter((r) => !forge || r.forge === forge),
    [report, forge],
  );

  const chip = (id: "forge" | "repo", label: string, value: string, set: (v: string) => void, all: string, options: ReadonlyArray<[string, string]>) => (
    <span className="chip filter" data-ui="chip" data-tone="filter" data-prr={`metrics.toolbar.${id}`}>
      <label data-prr={`metrics.toolbar.${id}.label`}>
        {label}:{" "}
        <select value={value} onChange={(e) => set(e.target.value)} aria-label={label} data-prr={`metrics.toolbar.${id}.select`}>
          <option value="" data-prr={`metrics.toolbar.${id}.option`}>{all}</option>
          {options.map(([v, text]) => (
            <option key={v} value={v} data-prr={`metrics.toolbar.${id}.option`}>{text}</option>
          ))}
        </select>
      </label>
    </span>
  );

  const body = (() => {
    if (!report) {
      if (metrics.isError) {
        return (
          <div className="notice p-2" role="alert" data-ui="notice" data-tone="bad" data-prr="metrics.state.error">
            <b data-prr="metrics.state.error.title">Could not load the metrics.</b>{" "}
            <span data-prr="metrics.state.error.message">{metrics.error instanceof Error ? metrics.error.message : "Unknown error"}</span>{" "}
            <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => void metrics.refetch()} data-prr="metrics.state.error.action">
              Retry
            </button>
          </div>
        );
      }
      return <Skeleton />;
    }
    if (isEmpty(report)) {
      return (
        <div className="emp" data-ui="empty" data-prr="metrics.state.empty">
          <b data-prr="metrics.state.empty.title">No reviews in this period</b>
          <div data-prr="metrics.state.empty.hint">Approve, comment or request changes on a PR and it shows up here.</div>
        </div>
      );
    }
    return (
      <>
        <Tiles report={report} days={days} />
        <Card prr="metrics.trend" title="Time in review" hint="focused time per PR, on the day of my last verdict">
          <TrendChart points={report.timeInReview} days={days} p75Ms={report.tiles.p75ReviewMs} p50Ms={report.tiles.p50ReviewMs} />
        </Card>
        <Card prr="metrics.depth" title="Depth vs speed" hint="one dot per PR · shown for you, never as a warning">
          <DepthSpeedChart points={report.depthSpeed} />
        </Card>
        <Card prr="metrics.precision" title="AI precision" hint="findings I accepted, of all I decided on" badge>
          <Precision rows={report.precision} />
        </Card>
        <Card prr="metrics.reverts" title="Reverts after my approval" hint="revert or fix-up PR within 14 days of the merge">
          <Reverts reverts={report.reverts} />
        </Card>
      </>
    );
  })();

  return (
    <div className="mx" data-state={stale ? "stale" : undefined} aria-busy={stale || undefined} data-prr="metrics.content">
      <div className="bar4" data-prr="metrics.toolbar">
        <h1 data-prr="metrics.toolbar.title">Metrics</h1>
        {report && (
          <StaleMarker
            fresh={{ updatedAt: metrics.dataUpdatedAt, intervalMs: SYNC_POLL_MS, failures: metrics.isRefetchError ? Math.max(1, metrics.errorUpdateCount) : 0, onRefresh: () => void metrics.refetch() }}
            prr="metrics.toolbar.stale"
          />
        )}
        <div className="seg" role="radiogroup" aria-label="Period" data-ui="segmented" data-prr="metrics.toolbar.period">
          {METRICS_PERIODS.map((d) => (
            <span
              key={d}
              role="radio"
              aria-checked={d === days}
              tabIndex={0}
              className={d === days ? "on" : undefined}
              data-selected={d === days ? "" : undefined}
              data-ui="segment"
              onClick={() => setDays(d)}
              onKeyDown={(e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  setDays(d);
                }
              }}
              data-prr="metrics.toolbar.period.option"
            >
              {d} days
            </span>
          ))}
        </div>
        <span className="kbd" data-ui="keycap" data-prr="metrics.toolbar.key">[</span>
        <span className="kbd" data-ui="keycap" data-prr="metrics.toolbar.key">]</span>
        {chip("forge", "Forge", forge, (v) => {
          const f = v as MetricsForge | "";
          setForge(f);
          if (f && repo && !(report?.repos ?? []).some((r) => r.repo === repo && r.forge === f)) setRepo("");
        }, "all", FORGES)}
        {chip("repo", "Repo", repo, setRepo, `all ${repoOptions.length}`, repoOptions.map((r) => [r.repo, shortRepo(r.repo)]))}
        <span className="spacer" style={{ flex: 1 }} data-prr="metrics.toolbar.spacer" />
        <span data-text="secondary" className="hint" data-prr="metrics.toolbar.range">
          {report ? `${formatRange(report.range.from, report.range.to)} · ` : ""}local data only
        </span>
      </div>
      {metrics.isError && report ? (
        <div className="notice p-2" role="alert" data-ui="notice" data-tone="bad" data-prr="metrics.state.error">
          <b data-prr="metrics.state.error.title">Could not refresh the metrics.</b>{" "}
          <span data-prr="metrics.state.error.message">{metrics.error instanceof Error ? metrics.error.message : "Unknown error"}</span>{" "}
          <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => void metrics.refetch()} data-prr="metrics.state.error.action">
            Retry
          </button>
        </div>
      ) : null}
      {body}
    </div>
  );
}
