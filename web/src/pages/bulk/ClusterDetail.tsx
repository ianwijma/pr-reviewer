import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { useBulkLocal } from "../../api/bulk";
import { clusterKeys, useCheckCluster, useCluster, useRemoveClusterMember, useRepickCluster, useUpdateCluster } from "../../api/clusters";
import type { ClusterMemberView } from "../../generated/ClusterMemberView";
import { isTypingTarget } from "../../keys/scopes";
import { ForgeLogo } from "../inbox/ForgeLogo";
import { BulkDialog } from "./BulkDialog";
import { heldText, type BulkForgeAction } from "./bulkModel";
import { bumpText, clampSample, firstDeviation, JUMP_LABEL, KIND_LABEL, memberRef, safetyText, steps } from "./clusterModel";
import { MemberTable } from "./MemberTable";
import { PatternBox } from "./PatternBox";
import { SamplePanel } from "./SamplePanel";

/** Opens the review screen of a member in cluster mode (`?cluster=<id>`), as the Enter key and the rep card do. */
export function useOpenMember(clusterId: number) {
  const navigate = useNavigate();
  return (m: Pick<ClusterMemberView, "prKey">) => void navigate({ to: "/pr/$key", params: { key: m.prKey }, search: { cluster: clusterId } });
}

type Ask = { action: BulkForgeAction; prKeys: string[] };

/** The open cluster: header, step bar, pattern box, representative, sampling, members and the group actions. */
export function ClusterDetail({ id }: { id: number }) {
  const q = useCluster(id);
  const d = q.data && Array.isArray(q.data.members) ? q.data : undefined;
  const qc = useQueryClient();
  const open = useOpenMember(id);
  const update = useUpdateCluster(id);
  const repick = useRepickCluster(id);
  const check = useCheckCluster(id);
  const remove = useRemoveClusterMember(id);
  const local = useBulkLocal();
  const [focusKey, setFocusKey] = useState<string | null>(null);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [ask, setAsk] = useState<Ask | null>(null);

  // A new cluster starts with an empty selection; a focus that left the table moves to the first row.
  useEffect(() => setSelected(new Set()), [id]);
  const members = d?.members ?? [];
  const focus = members.find((m) => m.prKey === focusKey) ?? members[0];
  const focusIdx = focus ? members.indexOf(focus) : -1;

  const eligible = members.filter((m) => m.eligible);
  const held = members.filter((m) => !m.eligible && m.exclude);
  const rep = members.find((m) => m.isRepresentative);
  const chosen = members.filter((m) => selected.has(m.prKey));
  const busy = update.isPending || repick.isPending || check.isPending;

  const toggle = (key: string) =>
    setSelected((s) => {
      const n = new Set(s);
      if (!n.delete(key)) n.add(key);
      return n;
    });
  const stepSample = (delta: number) => {
    if (!d) return;
    update.mutate({ sampleSize: clampSample((d.sampleSize ?? 0) + delta, d.samplePool) });
  };
  const useSuggested = () => d && update.mutate({ sampleSize: d.suggestedSample });
  // Done and remove act on the selection, or on the row under the cursor.
  const actOn = chosen.length > 0 ? chosen : focus ? [focus] : [];
  const markDone = () => {
    if (actOn.length === 0) return;
    local.mutate(
      { prKeys: actOn.map((m) => m.prKey), done: true },
      { onSuccess: () => void qc.invalidateQueries({ queryKey: clusterKeys.detail(id) }) },
    );
    setSelected(new Set());
  };
  const removeMembers = () => {
    for (const m of actOn) remove.mutate(m.prKey);
    setSelected(new Set());
  };
  // Request changes and comment go to the selection, or to everyone in the cluster.
  const groupKeys = (chosen.length > 0 ? chosen : members).map((m) => m.prKey);
  // Approve also sends the held members: the server re-checks each one and lists them as left out. Nothing is forced in.
  const approve = () => eligible.length > 0 && setAsk({ action: "approve", prKeys: groupKeys });
  const group = (action: BulkForgeAction) => groupKeys.length > 0 && setAsk({ action, prKeys: groupKeys });

  // Page keys (spec 10). Written out here, not in the registry, so the inbox worker's file stays alone.
  const keys = useRef<(e: KeyboardEvent) => void>(() => {});
  keys.current = (e) => {
    if (!d || ask || e.ctrlKey || e.metaKey || e.altKey || isTypingTarget(e.target) || document.querySelector('[role="dialog"]')) return;
    const move = (to: number) => {
      const m = members[Math.max(0, Math.min(members.length - 1, to))];
      if (m) setFocusKey(m.prKey);
    };
    const handled = (fn: () => void) => {
      e.preventDefault();
      fn();
    };
    switch (e.key) {
      case "j":
        return handled(() => move(focusIdx + 1));
      case "k":
        return handled(() => move(focusIdx - 1));
      case "Enter":
        if (focus && !(e.target instanceof HTMLButtonElement || e.target instanceof HTMLAnchorElement)) handled(() => open(focus));
        return;
      case "x":
        return focus ? handled(() => toggle(focus.prKey)) : undefined;
      case "o":
        return rep ? handled(() => open(rep)) : undefined;
      case "[":
        return handled(() => stepSample(-1));
      case "]":
        return handled(() => stepSample(1));
      case "A":
        return handled(approve);
      case "R":
        return handled(() => group("request_changes"));
      case "C":
        return handled(() => group("comment"));
      case "e":
        return handled(markDone);
      case "Delete":
        return handled(removeMembers);
    }
  };
  useEffect(() => {
    const on = (e: KeyboardEvent) => keys.current(e);
    window.addEventListener("keydown", on);
    return () => window.removeEventListener("keydown", on);
  }, []);

  if (!d) {
    return (
      <section className="detail" data-prr="bulk.detail">
        <div className="dh" data-prr="bulk.detail.header">
          <span data-text="secondary" data-prr="bulk.detail.header.title">{q.isError ? "This cluster is gone. A sync can remove a cluster that has fewer than two PRs." : "Loading cluster…"}</span>
        </div>
      </section>
    );
  }

  const s = d.summary;
  const authors = [...new Set(members.map((m) => m.author))].slice(0, 3).join(", ");
  const jump = d.bump ? JUMP_LABEL[d.bump.jump] : null;
  const dev = firstDeviation(members);
  const repProgress = d.representativeProgress;
  const checks = d.safety;

  return (
    <section className="detail" data-prr="bulk.detail">
      <div className="dh" data-prr="bulk.detail.header">
        <h1 data-prr="bulk.detail.header.title">{s.title}</h1>
        <span className="chip acc" data-ui="chip" data-tone="accent" data-prr="bulk.detail.header.kind">{KIND_LABEL[s.kind]}</span>
        {d.bump && jump && (
          <>
            <span className={`chip ${jump.tone}`} data-ui="chip" data-tone={jump.tone} data-prr="bulk.detail.header.risk">{jump.text}</span>
            <span className="mono" data-prr="bulk.detail.header.bump">{bumpText(d.bump)}</span>
          </>
        )}
        <span data-text="secondary" data-prr="bulk.detail.header.authors">{authors}</span>
        <span className="spacer" data-prr="bulk.detail.header.spacer" />
        {d.bump?.changelogUrl && (
          <a href={d.bump.changelogUrl} target="_blank" rel="noreferrer noopener" data-ui="link" data-prr="bulk.detail.header.changelog">Changelog ↗</a>
        )}
      </div>

      <div className="steps" data-prr="bulk.detail.steps">
        {steps(d).map((st) => (
          <div
            key={st.n}
            className={st.state === "done" ? "done" : st.state === "current" ? "now" : undefined}
            data-state={st.state === "todo" ? undefined : st.state}
            data-current={st.state === "current" ? "" : undefined}
            data-prr="bulk.detail.steps.step"
          >
            <span className="n" data-prr="bulk.detail.steps.step.number">{st.state === "done" ? "✓" : st.n}</span>
            <span data-prr="bulk.detail.steps.step.label">{st.n < 4 ? `${st.n} ${st.label}` : st.label}</span>
          </div>
        ))}
      </div>

      <div className="cols" data-prr="bulk.detail.body">
        <div className="left" data-prr="bulk.detail.main">
          <PatternBox detail={d} />

          {rep && (
            <div className="card rep" data-ui="card" data-prr="bulk.detail.representative">
              {repProgress && repProgress.total > 0 && repProgress.viewed >= repProgress.total ? (
                <span className="tick" data-ui="tick" data-prr="bulk.detail.representative.tick">✓</span>
              ) : (
                <span className="tick" data-ui="tick" data-state="todo" style={{ opacity: 0.35 }} data-prr="bulk.detail.representative.tick">·</span>
              )}
              <ForgeLogo forge={rep.forge === "bitbucket" ? "bitbucket" : "github"} prr="bulk.detail.representative.forge" />
              <div data-prr="bulk.detail.representative.text">
                <b data-prr="bulk.detail.representative.text.label">Representative</b> ·{" "}
                <span className="mono" data-prr="bulk.detail.representative.text.ref">{memberRef(rep)}</span>
                <div data-text="secondary" style={{ fontSize: 12 }} data-prr="bulk.detail.representative.text.status">
                  {repProgress
                    ? repProgress.viewed >= repProgress.total && repProgress.total > 0
                      ? `Reviewed in full · ${repProgress.viewed} of ${repProgress.total} files viewed`
                      : `${repProgress.viewed} of ${repProgress.total} files viewed`
                    : "Not opened yet"}
                </div>
              </div>
              <span className="spacer" style={{ flex: 1 }} data-prr="bulk.detail.representative.spacer" />
              <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => open(rep)} data-prr="bulk.detail.representative.open">
                Open again <span className="kbd" data-ui="keycap" data-prr="bulk.detail.representative.open.key">o</span>
              </button>
            </div>
          )}

          <SamplePanel detail={d} busy={busy} onStep={stepSample} onUseSuggested={useSuggested} onRepick={() => repick.mutate()} />

          <div className="card members" data-ui="card" data-prr="bulk.detail.members">
            <div className="ch" data-ui="card-header" data-prr="bulk.detail.members.header">
              <span data-prr="bulk.detail.members.header.title">Members</span>{" "}
              <span className="chip" data-ui="chip" data-prr="bulk.detail.members.header.count">{members.length}</span>
              <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled={check.isPending} onClick={() => check.mutate()} data-prr="bulk.detail.members.header.check">
                {check.isPending ? "Checking…" : "Check equivalence"}
              </button>
              <span className="spacer" data-prr="bulk.detail.members.header.spacer" />
              <span data-text="secondary" style={{ fontSize: 12 }} data-prr="bulk.detail.members.header.hint">
                <span className="kbd" data-ui="keycap" data-prr="bulk.detail.members.header.hint.key">j</span>
                <span className="kbd" data-ui="keycap" data-prr="bulk.detail.members.header.hint.key">k</span> move ·{" "}
                <span className="kbd" data-ui="keycap" data-prr="bulk.detail.members.header.hint.key">x</span> select ·{" "}
                <span className="kbd" data-ui="keycap" data-prr="bulk.detail.members.header.hint.key">⏎</span> open
              </span>
            </div>
            <div className="mscroll" data-prr="bulk.detail.members.scroll">
              <MemberTable members={members} focusKey={focus?.prKey ?? null} selected={selected} onFocus={setFocusKey} onToggle={toggle} onOpen={open} />
            </div>
            {dev && (
              <div data-text="secondary" style={{ padding: "6px 8px", fontSize: 12 }} data-prr="bulk.detail.members.note">
                <span className="eq-dev" data-ui="status-text" data-tone="bad" data-prr="bulk.detail.members.note.label">Deviates:</span> {memberRef(dev)}: {dev.reason}
              </div>
            )}
          </div>
        </div>

        <aside className="right" aria-label="Safety checks and confirm" data-ui="panel" data-surface="panel" data-prr="bulk.confirm">
          <h3 data-prr="bulk.confirm.title">Safety checks</h3>
          {checks.map((c) => (
            <div className="rule" key={c.id} data-ok={c.ok ? "" : undefined} data-prr="bulk.confirm.rule">
              <span className="tick" data-ui="tick" data-state={c.ok ? "ok" : "fail"} data-prr="bulk.confirm.rule.tick">{c.ok ? "✓" : "✕"}</span>
              <span data-prr="bulk.confirm.rule.text">{safetyText(c, d)}</span>
            </div>
          ))}
          <div className="sec-h" style={{ margin: "6px 0 2px" }} data-prr="bulk.confirm.section-title">Will happen: Approve {eligible.length}</div>
          <div className="t2" data-ui="list" data-prr="bulk.confirm.targets">
            {eligible.length === 0 && <div data-text="secondary" data-prr="bulk.confirm.targets.empty">Nothing is eligible yet.</div>}
            {eligible.map((m) => (
              <div key={m.prKey} data-prr="bulk.confirm.targets.item">
                <ForgeLogo forge={m.forge === "bitbucket" ? "bitbucket" : "github"} prr="bulk.confirm.targets.item.forge" />
                <span className="mono" data-prr="bulk.confirm.targets.item.ref">{memberRef(m)}</span>
                <span className="spacer" style={{ flex: 1 }} data-prr="bulk.confirm.targets.item.spacer" />
                <span data-text="secondary" data-prr="bulk.confirm.targets.item.action">approve</span>
              </div>
            ))}
          </div>
          {held.length > 0 && (
            <div className="held-b" data-ui="notice" data-tone="bad" data-prr="bulk.confirm.held">
              <b data-prr="bulk.confirm.held.title">Held, {held.length}:</b>{" "}
              {held.map((m) => `#${m.number} ${heldText(m.exclude!)}`).join(" · ")}. Review one by one.
            </div>
          )}
          <div data-text="secondary" style={{ fontSize: 12 }} data-prr="bulk.confirm.pacing">
            GitHub posts are paced. Approve is only for the eligible PRs above; the checks have no override. An optional shared comment is entered in the confirm step.
          </div>
          <span className="spacer" style={{ flex: 1 }} data-prr="bulk.confirm.spacer" />
          <button type="button" className="btn primary runbtn" data-ui="button" data-variant="primary" disabled={eligible.length === 0} onClick={approve} data-prr="bulk.confirm.action.approve">
            Approve {eligible.length} eligible… <span className="kbd" data-ui="keycap" data-prr="bulk.confirm.action.approve.key">⇧A</span>
          </button>
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }} data-prr="bulk.confirm.actions">
            <button type="button" className="btn sm danger" data-ui="button" data-variant="danger" data-size="sm" style={{ flex: "1 1 45%", justifyContent: "center" }} onClick={() => group("request_changes")} data-prr="bulk.confirm.actions.request-changes">
              Request changes… <span className="kbd" data-ui="keycap" data-prr="bulk.confirm.actions.request-changes.key">⇧R</span>
            </button>
            <button type="button" className="btn sm" data-ui="button" data-size="sm" style={{ flex: "1 1 45%", justifyContent: "center" }} onClick={() => group("comment")} data-prr="bulk.confirm.actions.comment">
              Comment… <span className="kbd" data-ui="keycap" data-prr="bulk.confirm.actions.comment.key">⇧C</span>
            </button>
            <button type="button" className="btn sm" data-ui="button" data-size="sm" style={{ flex: "1 1 45%", justifyContent: "center" }} disabled={actOn.length === 0 || local.isPending} onClick={markDone} data-prr="bulk.confirm.actions.done">
              Mark done <span className="kbd" data-ui="keycap" data-prr="bulk.confirm.actions.done.key">e</span>
            </button>
            <button type="button" className="btn sm" data-ui="button" data-size="sm" style={{ flex: "1 1 45%", justifyContent: "center" }} disabled={actOn.length === 0} onClick={removeMembers} data-prr="bulk.confirm.actions.remove">
              Remove from cluster <span className="kbd" data-ui="keycap" data-prr="bulk.confirm.actions.remove.key">Del</span>
            </button>
          </div>
          <div data-text="secondary" style={{ fontSize: 11.5 }} data-prr="bulk.confirm.audit">
            Merging is done one PR at a time. Every run is written to the audit log <span className="kbd" data-ui="keycap" data-prr="bulk.confirm.audit.key">g l</span>.
          </div>
        </aside>
      </div>
      {ask && <BulkDialog action={ask.action} prKeys={ask.prKeys} clusterId={id} clusterTitle={s.title} onClose={() => setAsk(null)} />}
    </section>
  );
}
