import { useEffect, useRef, type ReactNode } from "react";
import { CartesianGrid, Line, LineChart, ResponsiveContainer, Scatter, ScatterChart, Tooltip, XAxis, YAxis } from "recharts";
import type { DepthSpeedPoint } from "../../generated/DepthSpeedPoint";
import type { TimeInReviewPoint } from "../../generated/TimeInReviewPoint";
import { formatDay, formatDuration, formatPercent, shortRepo } from "./format";

const HEIGHT = 204;
const HOUR = 3_600_000;
const MIN = 60_000;
/** Axis labels take the colour of the `data-ui="chart"` wrapper. Axis lines and ticks stay off: the grid carries them. */
const TICK = { fill: "currentColor", fontSize: 11 } as const;
const MARGIN = { top: 8, right: 12, bottom: 0, left: 0 } as const;

/**
 * Wrapper for a Recharts chart. Recharts draws its own `div`s without a way to pass attributes, so they are
 * tagged here (data-prr, THEMING.md); the shapes inside the svg are exempt and carry data-ui from the props.
 */
function ChartFrame({ prr, label, children }: { prr: string; label: string; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const tag = () => {
      const parts: Array<[string, string]> = [
        [".recharts-responsive-container", "frame"],
        [".recharts-responsive-container > div", "viewport"],
        [".recharts-wrapper", "canvas"],
        [".recharts-tooltip-wrapper", "tooltip-frame"],
      ];
      for (const [sel, name] of parts) {
        el.querySelectorAll(sel).forEach((n) => {
          if (!n.hasAttribute("data-prr")) n.setAttribute("data-prr", `${prr}.${name}`);
        });
      }
    };
    tag();
    const mo = new MutationObserver(tag);
    mo.observe(el, { childList: true, subtree: true });
    return () => mo.disconnect();
  }, [prr]);
  return (
    <div ref={ref} role="img" aria-label={label} data-ui="chart" data-prr={prr}>
      {children}
    </div>
  );
}

const Legend = ({ prr, items }: { prr: string; items: ReadonlyArray<{ key: string; label: string; muted?: boolean }> }) => (
  <div className="legend" data-prr={`${prr}.legend`}>
    {items.map((i) => (
      <span key={i.key} className="legend-item" data-prr={`${prr}.legend.item`}>
        <svg width="24" height="8" aria-hidden="true" data-ui="chart" data-prr={`${prr}.legend.item.swatch`}>
          <line
            data-ui="chart-line"
            data-tone={i.muted ? "muted" : undefined}
            data-prr={`${prr}.legend.item.swatch.line`}
            x1="0"
            x2="24"
            y1="4"
            y2="4"
            strokeWidth={i.muted ? 2 : 2.5}
            strokeDasharray={i.muted ? "5 4" : undefined}
          />
        </svg>
        <span data-text="secondary" data-prr={`${prr}.legend.item.label`}>{i.label}</span>
      </span>
    ))}
  </div>
);

const TipBox = ({ prr, children }: { prr: string; children: ReactNode }) => (
  <div className="tip" data-ui="card" data-surface="raised" data-prr={prr}>{children}</div>
);

interface TrendRow {
  day: string;
  p50: number | null;
  p75: number | null;
}

function TrendTip({ active, payload }: { active?: boolean; payload?: ReadonlyArray<{ payload?: TrendRow }> }) {
  const row = payload?.[0]?.payload;
  if (!active || !row) return null;
  return (
    <TipBox prr="metrics.trend.tooltip">
      <div data-prr="metrics.trend.tooltip.day">{formatDay(row.day)}</div>
      <div data-text="secondary" data-prr="metrics.trend.tooltip.p75">P75 · {formatDuration(row.p75 == null ? null : row.p75 * HOUR)}</div>
      <div data-text="secondary" data-prr="metrics.trend.tooltip.p50">P50 · {formatDuration(row.p50 == null ? null : row.p50 * HOUR)}</div>
    </TipBox>
  );
}

/** P50 (dashed, muted) and P75 (solid, accent) of focused time per PR, in hours. A bucket without samples is a gap. */
export function TrendChart({
  points,
  days,
  p75Ms,
  p50Ms,
}: {
  points: ReadonlyArray<TimeInReviewPoint>;
  days: number;
  /** The period's overall P75 and P50 (the tile values), for the legend. */
  p75Ms: number | null;
  p50Ms: number | null;
}) {
  const data: TrendRow[] = points.map((p) => ({
    day: p.day,
    p50: p.p50Ms == null ? null : p.p50Ms / HOUR,
    p75: p.p75Ms == null ? null : p.p75Ms / HOUR,
  }));
  const axis = timeAxis(Math.max(0, ...data.flatMap((d) => [d.p50 ?? 0, d.p75 ?? 0])) * HOUR);
  const label = `P50 and P75 focused time in review per ${days === 90 ? "week" : "day"} over the last ${days} days`;
  return (
    <>
      <Legend
        prr="metrics.trend"
        items={[
          { key: "p75", label: `P75 · ${formatDuration(p75Ms)}` },
          { key: "p50", label: `P50 · ${formatDuration(p50Ms)}`, muted: true },
        ]}
      />
      <ChartFrame prr="metrics.trend.chart" label={label}>
        <ResponsiveContainer width="100%" height={HEIGHT}>
          <LineChart data={data} margin={MARGIN}>
            <CartesianGrid data-ui="chart-grid" vertical={false} />
            <XAxis dataKey="day" tickFormatter={formatDay} tick={TICK} axisLine={false} tickLine={false} minTickGap={24} />
            <YAxis domain={[0, axis.top / HOUR]} ticks={axis.ticks.map((t) => t / HOUR)} tickFormatter={(v: number) => axis.format(v * HOUR)} tick={TICK} axisLine={false} tickLine={false} width={44} />
            <Tooltip content={<TrendTip />} />
            <Line dataKey="p50" data-ui="chart-line" data-tone="muted" strokeWidth={2} strokeDasharray="5 4" dot={false} isAnimationActive={false} />
            <Line dataKey="p75" data-ui="chart-line" strokeWidth={2.5} dot={false} isAnimationActive={false} />
          </LineChart>
        </ResponsiveContainer>
      </ChartFrame>
    </>
  );
}

interface DotRow {
  minutes: number;
  depth: number;
  point: DepthSpeedPoint;
}

function DotTip({ active, payload }: { active?: boolean; payload?: ReadonlyArray<{ payload?: DotRow }> }) {
  const row = payload?.[0]?.payload;
  if (!active || !row) return null;
  const p = row.point;
  return (
    <TipBox prr="metrics.depth.tooltip">
      <div data-prr="metrics.depth.tooltip.title">{p.title}</div>
      <div data-text="secondary" className="mono" data-prr="metrics.depth.tooltip.ref">{shortRepo(p.repo)} #{p.number}</div>
      <div data-text="secondary" data-prr="metrics.depth.tooltip.time">Focused time · {formatDuration(p.focusMs)}</div>
      <div data-text="secondary" data-prr="metrics.depth.tooltip.depth">Files viewed · {formatPercent(p.depth)}</div>
      <div data-text="secondary" data-prr="metrics.depth.tooltip.comments">
        {p.commentsPer100Lines == null ? "No comment rate" : `${Math.round(p.commentsPer100Lines * 10) / 10} comments / 100 lines`}
      </div>
    </TipBox>
  );
}

/** One dot per PR: x focused minutes, y share of files viewed. No reference areas and no warning zone (decision 17). */
export function DepthSpeedChart({ points }: { points: ReadonlyArray<DepthSpeedPoint> }) {
  const data: DotRow[] = points
    .filter((p) => p.depth != null)
    .map((p) => ({ minutes: p.focusMs / MIN, depth: (p.depth ?? 0) * 100, point: p }));
  return (
    <ChartFrame prr="metrics.depth.chart" label="Files viewed percentage against minutes spent, one dot per PR">
      <ResponsiveContainer width="100%" height={HEIGHT}>
        <ScatterChart margin={MARGIN}>
          <CartesianGrid data-ui="chart-grid" vertical={false} />
          <XAxis type="number" dataKey="minutes" name="Focused minutes" domain={[0, "auto"]} tickFormatter={(v: number) => `${Math.round(v)} min`} tick={TICK} axisLine={false} tickLine={false} />
          <YAxis type="number" dataKey="depth" name="Files viewed" domain={[0, 100]} ticks={[0, 25, 50, 75, 100]} tickFormatter={(v: number) => `${v}%`} tick={TICK} axisLine={false} tickLine={false} width={44} />
          <Tooltip content={<DotTip />} cursor={false} />
          <Scatter
            data={data}
            isAnimationActive={false}
            shape={(p: { cx?: number; cy?: number }) => <circle data-ui="chart-dot" cx={p.cx} cy={p.cy} r={4} />}
          />
        </ScatterChart>
      </ResponsiveContainer>
    </ChartFrame>
  );
}
