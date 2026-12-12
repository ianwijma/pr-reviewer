import * as Dialog from "@radix-ui/react-dialog";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useMemo, useRef, useState } from "react";
import { useBulkPreview, useBulkRun, useCheckBulkRun, useRetryBulkRun, useStartBulkRun } from "../../api/bulk";
import { useAppState } from "../../api/hooks";
import type { BulkItem } from "../../generated/BulkItem";
import type { BulkPreview } from "../../generated/BulkPreview";
import type { BulkRun } from "../../generated/BulkRun";
import { useScope } from "../../keys/KeysProvider";
import { ForgeLogo } from "../inbox/ForgeLogo";
import { isTyping, noteText } from "../review/writeModel";
import {
  actionInfo,
  type BulkForgeAction,
  CI_VIEW,
  CONFIRM_ABOVE,
  elapsedSeconds,
  failedStep,
  leftOutText,
  postingText,
  prCount,
  refOfKey,
  RISK_VIEW,
  STEP_FAILED,
  tally,
  targetNote,
} from "./bulkModel";
import "../review/write.css";
import "./bulk.css";

export interface BulkDialogProps {
  /** The forge action to confirm. Ignored when `runId` is given. */
  action?: BulkForgeAction;
  prKeys?: string[];
  /** Judge approve in this cluster only (cluster screen). */
  clusterId?: number;
  clusterTitle?: string;
  /** Open an existing run in the result phase (audit entry, retry after a restart). */
  runId?: number;
  onClose: () => void;
}

/** What the run phase knows of the PRs from the preview (titles; the run itself stores none). */
type Known = Map<string, { title: string }>;

/**
 * Bulk confirm and run dialog (bulk-confirm.html, bulk-run.html). Phases: form (preview, shared comment,
 * typed confirm) then running then result (per-PR result, Check for `unknown` steps, Retry for failed ones).
 * There is no merge here (decision 12).
 */
export function BulkDialog(props: BulkDialogProps) {
  const ref = useRef<HTMLDivElement>(null);
  /** The active phase's key handler; it sits on the dialog because the dialog is what holds focus. */
  const keys = useRef<(e: React.KeyboardEvent) => void>(undefined);
  const [locked, setLocked] = useState(false);
  const [started, setStarted] = useState<number | null>(props.runId ?? null);
  const [known, setKnown] = useState<Known>(new Map());
  const phase = started === null ? "form" : "run";
  return (
    <Dialog.Root open onOpenChange={(o) => !o && !locked && props.onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="scrim wscrim" data-ui="scrim" data-prr={`bulk-${phase === "form" ? "confirm" : "run"}.scrim`} />
        <div className="stage wstage bstage" data-prr={`bulk-${phase === "form" ? "confirm" : "run"}.stage`}>
          <Dialog.Content
            ref={ref}
            className={`modal dlg wdlg bdlg ${phase === "form" ? "bconfirm" : "brun"}`}
            data-ui="dialog"
            data-phase={phase}
            aria-describedby={undefined}
            data-prr={`bulk-${phase === "form" ? "confirm" : "run"}.dialog`}
            onKeyDown={(e) => keys.current?.(e)}
            onOpenAutoFocus={(e) => {
              e.preventDefault();
              ref.current?.focus();
            }}
          >
            {started === null ? (
              <FormPhase
                action={props.action ?? "comment"}
                prKeys={props.prKeys ?? []}
                clusterId={props.clusterId}
                clusterTitle={props.clusterTitle}
                keys={keys}
                onLock={setLocked}
                onClose={props.onClose}
                onStarted={(id, preview) => {
                  setKnown(new Map(preview.targets.map((t) => [t.prKey, { title: t.title }])));
                  setStarted(id);
                }}
              />
            ) : (
              <RunPhase runId={started} known={known} keys={keys} onClose={props.onClose} />
            )}
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

// ---- form ---------------------------------------------------------------------------------------

function FormPhase({
  action,
  prKeys,
  clusterId,
  clusterTitle,
  keys,
  onLock,
  onClose,
  onStarted,
}: {
  action: BulkForgeAction;
  prKeys: string[];
  clusterId?: number;
  clusterTitle?: string;
  keys: React.RefObject<((e: React.KeyboardEvent) => void) | undefined>;
  onLock: (locked: boolean) => void;
  onClose: () => void;
  onStarted: (runId: number, preview: BulkPreview) => void;
}) {
  useScope("overlay");
  const info = actionInfo(action);
  const preview = useBulkPreview({ action, prKeys, clusterId });
  const start = useStartBulkRun();
  const note = noteText(useAppState().data?.disclosureNote);
  const [body, setBody] = useState("");
  const [typed, setTyped] = useState("");
  const [error, setError] = useState<string | null>(null);

  const data = preview.data;
  const targets = data?.targets ?? [];
  const excluded = data?.excluded ?? [];
  const phrase = data?.confirmPhrase;
  const needsBody = action !== "approve";
  const bodyOk = !needsBody || body.trim().length > 0;
  const phraseOk = !phrase || typed.trim() === phrase;
  const canRun = !!data && targets.length > 0 && bodyOk && phraseOk && !start.isPending;

  const run = () => {
    if (!canRun || !data) return;
    setError(null);
    onLock(true);
    start.mutate(
      {
        action,
        clusterId,
        targets: targets.map((t) => ({ prKey: t.prKey, headSha: t.headSha })),
        leftOut: excluded.map((x) => ({ prKey: x.prKey, reason: x.reason })),
        body: body.trim() || undefined,
        confirm: phrase ? typed.trim() : undefined,
      },
      {
        onSuccess: (r) => {
          onLock(false);
          onStarted(r.runId, data);
        },
        onError: (e) => {
          onLock(false);
          setError(e instanceof Error ? e.message : "Could not start the run");
        },
      },
    );
  };

  keys.current = (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
      e.preventDefault();
      run();
    }
  };

  const total = prKeys.length;
  const label = `${info.button} ${targets.length} ${targets.length === 1 ? "PR" : "PRs"}`;
  const title = `${info.verb} ${prCount(targets.length || total)}`;
  const forgeCounts = data?.posting ?? { github: 0, bitbucket: 0 };
  const side = (forge: "github" | "bitbucket", n: number) =>
    n > 0 && (
      <div data-prr="bulk-confirm.posts.item">
        <ForgeLogo forge={forge} prr="bulk-confirm.posts.item.forge" />
        <span data-prr="bulk-confirm.posts.item.text">{postingText(action, forge, n)}</span>
      </div>
    );

  return (
    <div className="contents" role="presentation" data-prr="bulk-confirm.content">
      <div className="dh" data-ui="dialog-header" data-prr="bulk-confirm.header">
        <Dialog.Title asChild>
          <h2 data-prr="bulk-confirm.header.title">{title}</h2>
        </Dialog.Title>
        {data && (
          <span className="chip" data-ui="chip" data-prr="bulk-confirm.header.count">
            {targets.length} of {targets.length + excluded.length} {clusterTitle ? "in the cluster" : "selected"}
          </span>
        )}
        <span className="spacer" style={{ flex: 1 }} data-prr="bulk-confirm.header.spacer" />
        {forgeCounts.github > 0 && (
          <>
            <ForgeLogo forge="github" prr="bulk-confirm.header.forge-gh" />
            <span data-text="secondary" data-prr="bulk-confirm.header.gh-count">{forgeCounts.github}</span>
          </>
        )}
        {forgeCounts.bitbucket > 0 && (
          <>
            <ForgeLogo forge="bitbucket" prr="bulk-confirm.header.forge-bb" />
            <span data-text="secondary" data-prr="bulk-confirm.header.bb-count">{forgeCounts.bitbucket}</span>
          </>
        )}
      </div>

      <div className="db" data-prr="bulk-confirm.body">
        {preview.isPending && (
          <div aria-busy="true" data-text="secondary" data-prr="bulk-confirm.loading">Checking the pull requests…</div>
        )}
        {preview.isError && (
          <div role="alert" style={{ fontSize: 12, padding: "6px 10px" }} data-ui="notice" data-tone="bad" data-prr="bulk-confirm.error">
            {preview.error instanceof Error ? preview.error.message : "Could not check the pull requests"}
          </div>
        )}
        {data && (
          <>
            <div data-prr="bulk-confirm.targets">
              <div className="lbl" data-text="tertiary" data-prr="bulk-confirm.targets.label">
                Will be {action === "approve" ? "approved" : action === "comment" ? "commented on" : "sent a change request"} ({targets.length})
                {clusterTitle ? ` · cluster "${clusterTitle}"` : ""}
              </div>
              {targets.length === 0 ? (
                <div className="emp" data-ui="empty" data-prr="bulk-confirm.targets.empty">
                  Nothing can be posted. Every pull request is left out.
                </div>
              ) : (
                <div className="tgt" data-ui="list" data-prr="bulk-confirm.targets.list">
                  <table className="t" data-ui="table" data-prr="bulk-confirm.targets.table">
                    <thead data-prr="bulk-confirm.targets.table.head">
                      <tr data-prr="bulk-confirm.targets.table.head.row">
                        {["", "Pull request", "Title", "CI", "Risk", "Action", "Note"].map((h, i) => (
                          <th key={i} data-prr="bulk-confirm.targets.table.head.cell">{h}</th>
                        ))}
                      </tr>
                    </thead>
                    <tbody data-prr="bulk-confirm.targets.table.body">
                      {targets.map((t, i) => {
                        const ci = CI_VIEW[t.ci];
                        const risk = t.risk ? RISK_VIEW[t.risk] : null;
                        const n = targetNote(action, t.forge, t.note);
                        return (
                          <tr key={t.prKey} data-alt={i % 2 === 1 ? "" : undefined} data-prr="bulk-confirm.targets.table.row">
                            <td data-ui="cell" data-first data-prr="bulk-confirm.targets.table.cell">
                              <ForgeLogo forge={t.forge === "bitbucket" ? "bitbucket" : "github"} prr="bulk-confirm.targets.table.forge" />
                            </td>
                            <td className="mono" data-ui="cell" data-prr="bulk-confirm.targets.table.cell">
                              {refOfKey(t.prKey).text}
                            </td>
                            <td className="ttl" data-ui="cell" title={t.title} data-prr="bulk-confirm.targets.table.cell">{t.title}</td>
                            <td data-ui="cell" data-prr="bulk-confirm.targets.table.cell">
                              <span className={`ci ${ci.cls}`} data-ui="ci" data-ci={ci.cls} title={ci.title} data-prr="bulk-confirm.targets.table.ci">{ci.glyph}</span>
                            </td>
                            <td data-ui="cell" data-prr="bulk-confirm.targets.table.cell">
                              {risk ? (
                                <span className={`chip ${risk.cls}`} data-ui="chip" data-tone={risk.cls} data-prr="bulk-confirm.targets.table.risk">{risk.text}</span>
                              ) : (
                                <span data-text="tertiary" data-prr="bulk-confirm.targets.table.risk-none">–</span>
                              )}
                            </td>
                            <td data-ui="cell" data-prr="bulk-confirm.targets.table.cell">{info.column}</td>
                            <td
                              data-ui="cell"
                              data-last
                              data-text={n ? "secondary" : "tertiary"}
                              data-prr="bulk-confirm.targets.table.cell"
                            >
                              {n || "–"}
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
              )}
            </div>

            <div className="col" data-prr="bulk-confirm.side">
              <div data-prr="bulk-confirm.excluded">
                <div className="lbl" data-text="tertiary" data-prr="bulk-confirm.excluded.label">
                  Left out ({excluded.length}) · cannot be forced in
                </div>
                {excluded.length === 0 ? (
                  <div data-text="secondary" style={{ fontSize: 12 }} data-prr="bulk-confirm.excluded.none">None. Every selected pull request is in.</div>
                ) : (
                  <div className="exc" data-ui="list" data-prr="bulk-confirm.excluded.list">
                    {excluded.map((x) => {
                      const r = refOfKey(x.prKey);
                      return (
                        <div key={x.prKey} data-prr="bulk-confirm.excluded.item">
                          <ForgeLogo forge={r.forge} prr="bulk-confirm.excluded.item.forge" />
                          <span className="mono" data-prr="bulk-confirm.excluded.item.ref">{r.text}</span>
                          <span className="spacer" style={{ flex: 1 }} data-prr="bulk-confirm.excluded.item.spacer" />
                          <span data-ui="status-text" data-tone="bad" data-prr="bulk-confirm.excluded.item.reason">
                            {leftOutText(x.reason, x.detail)}
                          </span>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>

              <div data-prr="bulk-confirm.comment">
                <div className="lbl" data-text="tertiary" data-prr="bulk-confirm.comment.label">
                  {needsBody ? "Shared comment (required)" : "Shared comment (optional)"}
                </div>
                <div className="box" data-ui="field" style={{ padding: 0 }} data-prr="bulk-confirm.comment.input">
                  <textarea
                    className="box"
                    aria-label="Shared comment"
                    placeholder={needsBody ? "Posted on every pull request." : "Optional. Posted with each approval."}
                    value={body}
                    onChange={(e) => setBody(e.target.value)}
                    style={{ border: 0 }}
                    data-prr="bulk-confirm.comment.input.text"
                  />
                  {body.trim() !== "" && (
                    <div className="disclosure" style={{ padding: "0 10px 6px" }} data-prr="bulk-confirm.comment.input.disclosure">{note}</div>
                  )}
                </div>
              </div>

              <div data-prr="bulk-confirm.posts">
                <div className="lbl" data-text="tertiary" data-prr="bulk-confirm.posts.label">What will be posted</div>
                <div className="exc" data-ui="list" data-prr="bulk-confirm.posts.list">
                  {side("github", forgeCounts.github)}
                  {side("bitbucket", forgeCounts.bitbucket)}
                  {targets.length === 0 && (
                    <div data-text="secondary" data-prr="bulk-confirm.posts.none">Nothing.</div>
                  )}
                </div>
              </div>

              <div data-prr="bulk-confirm.typed">
                {phrase ? (
                  <>
                    <label className="lbl" htmlFor="bulk-typed" data-text="secondary" style={{ fontSize: 12 }} data-prr="bulk-confirm.typed.label">
                      Above {CONFIRM_ABOVE} PRs you must type{" "}
                      <span className="mono" data-text="secondary" data-prr="bulk-confirm.typed.label.code">{phrase}</span>
                    </label>
                    <input
                      id="bulk-typed"
                      className="inp"
                      data-ui="field"
                      autoComplete="off"
                      spellCheck={false}
                      aria-label="Type the phrase to confirm"
                      placeholder={phrase}
                      value={typed}
                      onChange={(e) => setTyped(e.target.value)}
                      data-prr="bulk-confirm.typed.input"
                    />
                  </>
                ) : (
                  <div data-text="secondary" style={{ fontSize: 12 }} data-prr="bulk-confirm.typed.label">
                    Above {CONFIRM_ABOVE} PRs you must type{" "}
                    <span className="mono" data-text="secondary" data-prr="bulk-confirm.typed.label.code">{info.phrase} N</span>. Not needed for {targets.length}.
                  </div>
                )}
              </div>
              {error && (
                <div role="alert" style={{ fontSize: 12, padding: "6px 10px" }} data-ui="notice" data-tone="bad" data-prr="bulk-confirm.error">
                  {error}
                </div>
              )}
            </div>
          </>
        )}
      </div>

      <div className="df" data-ui="dialog-footer" data-prr="bulk-confirm.footer">
        <span data-text="secondary" style={{ fontSize: 12 }} data-prr="bulk-confirm.footer.note">
          {!bodyOk
            ? "Write the shared comment first."
            : !phraseOk
              ? `Type "${phrase}" to confirm.`
              : "Run id bulk-NNNN is assigned when you start · written to the audit log"}{" "}
          <span className="kbd" data-ui="keycap" data-prr="bulk-confirm.footer.note.key">g l</span>
        </span>
        <span className="spacer" style={{ flex: 1 }} data-prr="bulk-confirm.footer.spacer" />
        <button type="button" className="btn" data-ui="button" onClick={onClose} data-prr="bulk-confirm.footer.cancel">
          Cancel <span className="kbd" data-ui="keycap" data-prr="bulk-confirm.footer.cancel.key">Esc</span>
        </button>
        {/* Approve looks neutral (decision 39); the other two are the one main button. */}
        <button
          type="button"
          className={action === "approve" ? "btn" : "btn primary"}
          data-ui="button"
          data-variant={action === "approve" ? undefined : "primary"}
          disabled={!canRun}
          onClick={run}
          data-prr="bulk-confirm.footer.run"
        >
          {label} <span className="kbd" data-ui="keycap" data-prr="bulk-confirm.footer.run.key">⌘↵</span>
        </button>
      </div>
    </div>
  );
}

// ---- running and result ---------------------------------------------------------------------------

function RunPhase({
  runId,
  known,
  keys,
  onClose,
}: {
  runId: number;
  known: Known;
  keys: React.RefObject<((e: React.KeyboardEvent) => void) | undefined>;
  onClose: () => void;
}) {
  useScope("overlay");
  const navigate = useNavigate();
  const q = useBulkRun(runId);
  const run = q.data;
  const check = useCheckBulkRun();
  const retry = useRetryBulkRun();
  const [now, setNow] = useState(() => Date.now());
  const running = !run || run.state === "running";
  useEffect(() => {
    if (!running) return;
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, [running]);

  const t = tally(run);
  const info = actionInfo(run?.action ?? "comment");
  const items = useMemo(() => (run?.items ?? []).filter((i) => !i.leftOut), [run]);
  const heldBack = (run?.items ?? []).filter((i) => i.leftOut);
  const failedItems = items.filter((i) => i.state === "failed");
  const firstFailed = failedItems[0];
  const canRetry = !running && failedItems.length > 0 && !retry.isPending;
  const state = !run ? "running" : run.state;
  const [actionError, setActionError] = useState<string | null>(null);

  const doRetry = () => {
    if (!canRetry) return;
    setActionError(null);
    retry.mutate(runId, { onError: (e) => setActionError(e instanceof Error ? e.message : "Could not retry") });
  };
  const doCheck = () => {
    setActionError(null);
    check.mutate(runId, { onError: (e) => setActionError(e instanceof Error ? e.message : "Could not check") });
  };

  keys.current = (e) => {
    if (e.metaKey || e.ctrlKey || e.altKey || isTyping(e.target)) return;
    if (e.key === "r") {
      e.preventDefault();
      doRetry();
    }
  };

  const bulkId = run?.bulkId ?? "";
  const openAudit = () => {
    onClose();
    void navigate({ to: "/audit", search: { bulk: bulkId } as never });
  };
  const total = t.total || (known.size ? known.size : 0);
  const pct = (n: number) => (total ? `${(n / total) * 100}%` : "0%");
  const title = `${info.verb} ${prCount(total)} · ${state}`;

  return (
    <div className="contents" role="presentation" data-prr="bulk-run.content" data-state={state}>
      <div className="dh" data-ui="dialog-header" data-prr="bulk-run.header">
        <Dialog.Title asChild>
          <h2 data-prr="bulk-run.header.title">{title}</h2>
        </Dialog.Title>
        <span className="spacer" style={{ flex: 1 }} data-prr="bulk-run.header.spacer" />
        <span className="chip low" data-ui="chip" data-tone="low" data-prr="bulk-run.header.done">{t.posted} posted</span>
        {t.failed > 0 && (
          <span className="chip high" data-ui="chip" data-tone="high" data-prr="bulk-run.header.failed">{t.failed} needs a retry</span>
        )}
        {t.unknown > 0 && (
          <span className="chip med" data-ui="chip" data-tone="med" data-prr="bulk-run.header.unknown">{t.unknown} to check</span>
        )}
      </div>

      <div className="db" data-prr="bulk-run.body">
        <div className="prog" data-prr="bulk-run.progress">
          <div
            className="bar"
            role="progressbar"
            aria-valuenow={t.processed}
            aria-valuemax={total}
            aria-label={`${t.processed} of ${total} processed`}
            data-ui="meter"
            data-prr="bulk-run.progress.bar"
          >
            <i style={{ width: pct(t.posted) }} data-tone="ok" data-ui="progress-fill" data-prr="bulk-run.progress.bar.segment" />
            <i style={{ width: pct(t.failed + t.unknown) }} data-tone="bad" data-ui="progress-fill" data-prr="bulk-run.progress.bar.segment" />
          </div>
          <span data-text="secondary" style={{ fontSize: 12 }} data-prr="bulk-run.progress.text">
            {t.processed} of {total} processed · {elapsedSeconds(run, now)} s
          </span>
        </div>

        {state === "interrupted" && (
          <div className="fail" role="status" data-ui="notice" data-tone="warn" data-prr="bulk-run.interrupted">
            <b data-prr="bulk-run.interrupted.title">Interrupted.</b>
            <span data-prr="bulk-run.interrupted.text">
              The run stopped before it finished. Steps that were in flight are marked unknown: check them, then retry.
            </span>
          </div>
        )}

        {failedItems.length > 0 && (
          <div className="fail" role="alert" data-ui="notice" data-tone="bad" data-prr="bulk-run.failed">
            <b data-prr="bulk-run.failed.title">
              {firstFailed && failedItems.length === 1 ? `${refOfKey(firstFailed.prKey).text}:` : `${failedItems.length} pull requests:`}
            </b>
            <span data-prr="bulk-run.failed.text">
              {firstFailed && failedItems.length === 1 ? failedText(firstFailed, info.past) : "something failed."} Retry posts only what is missing.
            </span>
            <span className="spacer" style={{ flex: 1 }} data-prr="bulk-run.failed.spacer" />
            <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled={!canRetry} onClick={doRetry} data-prr="bulk-run.failed.retry">
              Retry <span className="kbd" data-ui="keycap" data-prr="bulk-run.failed.retry.key">r</span>
            </button>
          </div>
        )}
        {actionError && (
          <div role="alert" style={{ fontSize: 12, padding: "6px 10px" }} data-ui="notice" data-tone="bad" data-prr="bulk-run.error">{actionError}</div>
        )}

        <div className="tgt" data-ui="list" data-prr="bulk-run.results">
          <table className="t" data-ui="table" data-prr="bulk-run.results.table">
            <thead data-prr="bulk-run.results.table.head">
              <tr data-prr="bulk-run.results.table.head.row">
                {["", "Pull request", "Title", "Result"].map((h, i) => (
                  <th key={i} data-prr="bulk-run.results.table.head.cell">{h}</th>
                ))}
              </tr>
            </thead>
            <tbody data-prr="bulk-run.results.table.body">
              {items.map((it, i) => (
                <ResultRow
                  key={it.prKey}
                  item={it}
                  run={run}
                  title={known.get(it.prKey)?.title}
                  alt={i % 2 === 1}
                  checking={check.isPending}
                  onCheck={doCheck}
                />
              ))}
            </tbody>
          </table>
        </div>

        {heldBack.length > 0 && (
          <div data-text="secondary" style={{ fontSize: 12 }} data-prr="bulk-run.held">
            Held back, as chosen:{" "}
            {heldBack.map((h, i) => (
              <span key={h.prKey} data-prr="bulk-run.held.item">
                {i > 0 ? (i === heldBack.length - 1 ? " and " : ", ") : ""}
                {refOfKey(h.prKey).text} ({leftOutText(h.leftOut!).toLowerCase()})
              </span>
            ))}
            .
          </div>
        )}
      </div>

      <div className="df" data-ui="dialog-footer" data-prr="bulk-run.footer">
        <span data-text="secondary" style={{ fontSize: 12 }} data-prr="bulk-run.footer.note">
          Run {bulkId || "…"} · saved to the audit log
        </span>
        <span className="spacer" style={{ flex: 1 }} data-prr="bulk-run.footer.spacer" />
        <button type="button" className="btn" data-ui="button" disabled={!bulkId} onClick={openAudit} data-prr="bulk-run.footer.audit">
          Open audit entry <span className="kbd" data-ui="keycap" data-prr="bulk-run.footer.audit.key">g l</span>
        </button>
        <button type="button" className="btn primary" data-ui="button" data-variant="primary" onClick={onClose} data-prr="bulk-run.footer.close">
          Close <span className="kbd" data-ui="keycap" data-prr="bulk-run.footer.close.key">Esc</span>
        </button>
      </div>
    </div>
  );
}

/** "approved, but the note comment failed (429)" for the notice above the table. */
function failedText(item: BulkItem, past: string): string {
  const f = failedStep(item);
  const posted = item.steps.some((s) => s.state === "posted" && (s.kind === "review" || s.kind === "verdict"));
  const what = f ? STEP_FAILED[f.kind].toLowerCase() : "failed";
  return `${posted ? `${past}, but ` : ""}${what}${f?.error ? ` (${f.error})` : ""}.`;
}

function ResultRow({
  item,
  run,
  title,
  alt,
  checking,
  onCheck,
}: {
  item: BulkItem;
  run: BulkRun | undefined;
  title?: string;
  alt: boolean;
  checking: boolean;
  onCheck: () => void;
}) {
  const r = refOfKey(item.prKey);
  const info = actionInfo(run?.action ?? "comment");
  const f = failedStep(item);
  let chip: { cls: string; text: string };
  let detail = "";
  switch (item.state) {
    case "posted":
      chip = { cls: "low", text: info.done };
      if (item.steps.some((s) => s.kind === "note" && s.state === "posted")) detail = "+ note comment";
      else if (item.steps.some((s) => s.kind === "verdict") && item.steps.some((s) => s.kind === "comment" && s.state === "posted")) detail = "+ comment";
      break;
    case "failed": {
      chip = { cls: "high", text: f ? STEP_FAILED[f.kind] : "Failed" };
      const posted = item.steps.some((s) => s.state === "posted" && (s.kind === "review" || s.kind === "verdict"));
      detail = [posted ? info.past : "", f?.error ?? ""].filter(Boolean).join(" · ");
      break;
    }
    case "unknown":
      chip = { cls: "med", text: "Unknown" };
      detail = "may have been posted, check the PR";
      break;
    case "posting":
      chip = { cls: "outline", text: "Posting" };
      break;
    default:
      chip = { cls: "outline", text: "Waiting" };
  }
  return (
    <tr data-alt={alt ? "" : undefined} data-state={item.state} data-prr="bulk-run.results.table.row">
      <td data-ui="cell" data-first data-prr="bulk-run.results.table.cell">
        <ForgeLogo forge={r.forge} prr="bulk-run.results.table.forge" />
      </td>
      <td className="mono" data-ui="cell" data-prr="bulk-run.results.table.cell">{r.text}</td>
      <td className="ttl" data-ui="cell" data-prr="bulk-run.results.table.cell">{title ?? ""}</td>
      <td data-ui="cell" data-last data-prr="bulk-run.results.table.cell">
        <span className="res" data-prr="bulk-run.results.table.result">
          <span className={`chip ${chip.cls}`} data-ui="chip" data-tone={chip.cls} data-prr="bulk-run.results.table.result.chip">{chip.text}</span>
          {detail && <span data-text="secondary" data-prr="bulk-run.results.table.result.detail">{detail}</span>}
          {item.state === "unknown" && (
            <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled={checking} onClick={onCheck} data-prr="bulk-run.results.table.result.check">
              Check
            </button>
          )}
        </span>
      </td>
    </tr>
  );
}
