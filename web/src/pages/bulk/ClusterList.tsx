import type { ClusterSummary } from "../../generated/ClusterSummary";
import { StaleMarker, type Freshness } from "../../shell/StaleMarker";
import { ciBar, forgeShort, KIND_LABEL, statusText } from "./clusterModel";

export interface ClusterListProps {
  clusters: ClusterSummary[];
  currentId: number | null;
  /** True while the filter hides some clusters (changes the empty text). */
  filtered?: boolean;
  onSelect: (id: number) => void;
  /** When the list is older than its refresh interval a marker shows under the header. */
  fresh?: Freshness;
}

/** The cluster list on the left (bulk.html): title, kind, size, forges, CI bar and status per cluster. */
export function ClusterList({ clusters, currentId, filtered, onSelect, fresh }: ClusterListProps) {
  const total = clusters.reduce((n, c) => n + c.memberCount, 0);
  return (
    <aside className="clist" aria-label="Clusters" data-ui="scroll" data-surface="panel" data-prr="bulk.clusters">
      <div className="pane-h" data-ui="panel-header" data-prr="bulk.clusters.header">
        <span data-prr="bulk.clusters.header.title">Clusters</span>{" "}
        <span className="chip" data-ui="chip" data-prr="bulk.clusters.header.count">{clusters.length}</span>
        <span className="spacer" data-prr="bulk.clusters.header.spacer" />
        <span data-text="secondary" style={{ fontSize: 12 }} data-prr="bulk.clusters.header.total">{total} PRs</span>
      </div>
      {fresh && (
        <div className="flex flex-wrap items-center gap-2 px-2 empty:hidden" data-prr="bulk.clusters.stale">
          <StaleMarker fresh={fresh} prr="bulk.clusters.stale.marker" />
        </div>
      )}
      {clusters.length === 0 && (
        <div className="cl-empty" data-text="secondary" data-prr="bulk.clusters.empty">{filtered ? "No cluster matches the filter." : "No look-alike PRs yet. Clusters appear after a sync when two or more PRs match."}</div>
      )}
      {clusters.map((c) => {
        const current = c.id === currentId;
        return (
          <a
            key={c.id}
            href={`/bulk/${c.id}`}
            className={`cl${current ? " cur" : ""}`}
            aria-current={current ? "true" : undefined}
            data-current={current ? "" : undefined}
            data-status={c.status}
            onClick={(e) => {
              e.preventDefault();
              onSelect(c.id);
            }}
            data-prr="bulk.clusters.item"
          >
            <div className="t" data-prr="bulk.clusters.item.title">{c.title}</div>
            <div className="m" data-text="secondary" data-prr="bulk.clusters.item.meta">
              <span className="chip acc" data-ui="chip" data-tone="accent" data-prr="bulk.clusters.item.kind">{KIND_LABEL[c.kind]}</span> {c.memberCount} PRs ·{" "}
              {c.forges.map((f) => (
                <span key={f} className={`forge ${f === "bitbucket" ? "bb" : "gh"}`} data-ui="forge" data-forge={f === "bitbucket" ? "bb" : "gh"} data-prr="bulk.clusters.item.forge">
                  {forgeShort(f)}
                </span>
              ))}
            </div>
            <div className="bar" data-ui="meter" data-prr="bulk.clusters.item.bar">
              {ciBar(c.ciMix).map((s) => (
                <i key={s.tone} style={{ width: `${s.pct}%` }} data-tone={s.tone} data-ui="progress-fill" data-prr="bulk.clusters.item.bar.segment" />
              ))}
            </div>
            <div className="m" data-text="secondary" data-prr="bulk.clusters.item.status">{statusText(c)}</div>
          </a>
        );
      })}
    </aside>
  );
}
