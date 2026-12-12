import { useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { useClusters } from "../../api/clusters";
import { useUi, useUiStore } from "../../keys/ui";
import { SYNC_POLL_MS } from "../../shell/StaleMarker";
import { filterClusters } from "./clusterModel";
import { ClusterDetail } from "./ClusterDetail";
import { ClusterList } from "./ClusterList";
import "./bulkPage.css";

/**
 * The Bulk screen (bulk.html): the cluster list and the open cluster. `/bulk` opens the first cluster
 * without changing the address; `/bulk/:id` is the one to share with the review screen's "Back to cluster".
 */
export function BulkPage({ id }: { id?: number }) {
  const navigate = useNavigate();
  const list = useClusters();
  const all = Array.isArray(list.data) ? list.data : [];
  // The top bar's box ("Filter clusters…") writes the shared text; it is cleared when the page closes.
  const { inboxSearch } = useUi();
  const ui = useUiStore();
  useEffect(() => () => ui.setInboxSearch(""), [ui]);
  const clusters = filterClusters(all, inboxSearch);
  const current = id ?? all[0]?.id ?? null;
  return (
    <>
      <ClusterList
        fresh={{ updatedAt: list.dataUpdatedAt, intervalMs: SYNC_POLL_MS, failures: list.isRefetchError ? Math.max(1, list.errorUpdateCount) : 0, onRefresh: () => void list.refetch() }}
        clusters={clusters} filtered={clusters.length !== all.length} currentId={current} onSelect={(c) => void navigate({ to: "/bulk/$id", params: { id: String(c) } })} />
      {current !== null ? (
        <ClusterDetail key={current} id={current} />
      ) : (
        <section className="detail" data-prr="bulk.detail">
          <div className="dh" data-prr="bulk.detail.header">
            <span data-text="secondary" data-prr="bulk.detail.header.title">{list.isLoading ? "Loading clusters…" : "Select a cluster"}</span>
          </div>
        </section>
      )}
    </>
  );
}
