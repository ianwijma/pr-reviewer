import { useNavigate } from "@tanstack/react-router";
import { useClusters } from "../../api/clusters";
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
  const clusters = Array.isArray(list.data) ? list.data : [];
  const current = id ?? clusters[0]?.id ?? null;
  return (
    <>
      <ClusterList clusters={clusters} currentId={current} onSelect={(c) => void navigate({ to: "/bulk/$id", params: { id: String(c) } })} />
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
