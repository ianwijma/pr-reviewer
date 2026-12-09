import * as Dialog from "@radix-ui/react-dialog";
import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { ApiError, isHeadChanged } from "../../api/client";
import { queryKeys } from "../../api/hooks";
import { mergeOptionsKey, useMerge, useMergeOptions } from "../../api/review";
import type { MergeMethod } from "../../generated/MergeMethod";
import type { MergeOptionsReply } from "../../generated/MergeOptionsReply";
import type { PrDetail } from "../../generated/PrDetail";
import { useScope } from "../../keys/KeysProvider";
import { ForgeLogo, forgeName } from "../inbox/ForgeLogo";
import { CONTENTS_WRITE_MESSAGE, METHOD_NAME, methodHint, methodUsesMessage, textKey } from "./writeModel";
import "./write.css";

const MERGE_TITLE: Record<MergeMethod, string> = {
  squash: "Squash and merge",
  rebase: "Rebase and merge",
  merge: "Create merge commit",
  fastForward: "Fast-forward merge",
  squashFastForward: "Squash and fast-forward",
  rebaseFastForward: "Rebase and fast-forward",
  rebaseMerge: "Rebase and create merge commit",
};

/** The head the merge options describe is not the head the reader is looking at. */
const headMoved = (o: MergeOptionsReply, d: PrDetail) => o.headSha !== d.headSha;

export const HEAD_MOVED_MESSAGE = "New commits were pushed since you loaded this PR. Reload to see them.";

/** Something stops the merge: a blocker from the forge, a token that cannot write contents, or a moved head. */
const isBlocked = (o: MergeOptionsReply, d: PrDetail) =>
  o.blockers.length > 0 || o.contentsWrite === "no" || headMoved(o, d);

interface Gate {
  key: string;
  tone: "bad" | "warn";
  title: string;
  detail?: string;
  reload?: boolean;
}

export interface MergeDialogProps {
  prKey: string;
  detail: PrDetail;
  onClose: () => void;
}

/** Merge dialog (merge.html, merge-blocked.html). Only the strategies the repository allows. */
export function MergeDialog({ prKey, detail, onClose }: MergeDialogProps) {
  const opts = useMergeOptions(prKey, true);
  const ref = useRef<HTMLDivElement>(null);
  // The blocked mockup has its own hook family (merge-blocked.*); the screen is known once the options are in.
  const p = opts.data && isBlocked(opts.data, detail) ? "merge-blocked" : "merge";
  /** The form's key handler; it sits on the dialog itself because the dialog is what holds focus. */
  const keys = useRef<(e: React.KeyboardEvent) => void>(undefined);
  const s = detail.summary;
  return (
    <Dialog.Root open onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="scrim wscrim" data-ui="scrim" data-prr={`${p}.scrim`} />
        <div className="stage wstage" data-prr={`${p}.stage`}>
          <Dialog.Content
            ref={ref}
            className="modal dlg wdlg merge"
            data-ui="dialog"
            aria-describedby={undefined}
            data-prr={`${p}.dialog`}
            onKeyDown={(e) => keys.current?.(e)}
            onOpenAutoFocus={(e) => {
              e.preventDefault();
              ref.current?.focus();
            }}
          >
            <Dialog.Title className="sr-only" data-prr={`${p}.title`}>Merge pull request</Dialog.Title>
            {opts.data ? (
              <MergeForm prKey={prKey} detail={detail} opts={opts.data} onClose={onClose} keys={keys} />
            ) : (
              <>
                <div className="dh" data-ui="dialog-header" data-prr="merge.header">
                  <ForgeLogo forge={s.ref.forge} prr="merge.header.forge" />
                  <h2 data-prr="merge.header.title">Merge · {s.repo} #{s.ref.number}</h2>
                </div>
                {opts.isError ? (
                  <div className="db" data-prr="merge.body">
                    <div role="alert" style={{ fontSize: 12, padding: "6px 10px" }} data-ui="notice" data-tone="bad" data-prr="merge.error">
                      <b data-prr="merge.error.title">Could not check this merge.</b>{" "}
                      <span data-prr="merge.error.message">{opts.error instanceof Error ? opts.error.message : "Unknown error"}</span>{" "}
                      <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => void opts.refetch()} data-prr="merge.error.retry">Retry</button>
                    </div>
                  </div>
                ) : (
                  <div className="db" aria-busy="true" data-text="secondary" data-prr="merge.loading">Checking what {forgeName(s.ref.forge)} allows…</div>
                )}
                <div className="df" data-ui="dialog-footer" data-prr="merge.footer">
                  <span className="spacer" style={{ flex: 1 }} data-prr="merge.footer.spacer" />
                  <button type="button" className="btn" data-ui="button" onClick={onClose} data-prr="merge.footer.cancel">
                    Cancel <span className="kbd" data-ui="keycap" data-prr="merge.footer.cancel.key">Esc</span>
                  </button>
                </div>
              </>
            )}
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function MergeForm({
  prKey,
  detail,
  opts,
  onClose,
  keys,
}: {
  prKey: string;
  detail: PrDetail;
  opts: MergeOptionsReply;
  onClose: () => void;
  keys: React.RefObject<((e: React.KeyboardEvent) => void) | undefined>;
}) {
  useScope("overlay");
  const merge = useMerge(prKey);
  const s = detail.summary;
  const initial = opts.allowed.includes(opts.defaultMethod) ? opts.defaultMethod : opts.allowed[0];
  const [picked, setPicked] = useState<MergeMethod | undefined>(undefined);
  const method: MergeMethod | undefined = picked && opts.allowed.includes(picked) ? picked : initial;
  const [edits, setEdits] = useState<Partial<Record<MergeMethod, { headline: string; body: string }>>>({});
  const [deleteBranch, setDeleteBranch] = useState(opts.deleteBranchDefault);
  const [warning, setWarning] = useState<string | null>(null);

  const qc = useQueryClient();
  const reload = () => {
    void qc.invalidateQueries({ queryKey: queryKeys.pr(prKey) });
    void qc.invalidateQueries({ queryKey: mergeOptionsKey(prKey) });
  };
  const noContents = opts.contentsWrite === "no";
  const moved = headMoved(opts, detail);
  const gates: Gate[] = [
    ...(moved ? [{ key: "head", tone: "bad" as const, title: HEAD_MOVED_MESSAGE, reload: true }] : []),
    ...opts.blockers.map<Gate>((b, i) => ({ key: `b${i}`, tone: "bad", title: b.label, detail: b.detail })),
    ...(noContents ? [{ key: "contents", tone: "bad" as const, title: CONTENTS_WRITE_MESSAGE }] : []),
  ];
  const blocking = gates.length;
  const warnings = opts.warnings;
  const blocked = isBlocked(opts, detail);
  const noMethod = method === undefined;
  const disabled = blocked || noMethod || merge.isPending;
  const p = blocked ? "merge-blocked" : "merge";

  const text = method ? (edits[method] ?? { headline: opts.headlines[textKey(method)], body: opts.bodies[textKey(method)] }) : { headline: "", body: "" };
  const setText = (patch: Partial<{ headline: string; body: string }>) =>
    method && setEdits((e) => ({ ...e, [method]: { ...text, ...patch } }));
  const usesMessage = method !== undefined && methodUsesMessage(method);
  const bitbucket = s.ref.forge === "bitbucket";

  const run = () => {
    if (disabled || !method) return;
    merge.mutate(
      {
        method,
        // A fast-forward or plain rebase writes no commit: send Bitbucket no message for it.
        commitHeadline: bitbucket && !usesMessage ? "" : text.headline,
        commitBody: bitbucket && !usesMessage ? "" : text.body,
        deleteBranch: opts.canDeleteBranch && deleteBranch,
        // The head the reader is looking at, never the one the options happen to describe.
        expectedHeadSha: detail.headSha,
      },
      {
        onSuccess: (r) => {
          if (r.warning) setWarning(r.warning);
          else onClose();
        },
      },
    );
  };

  const err = merge.error;
  const errText = err instanceof ApiError ? err.message : err instanceof Error ? err.message : null;
  const commits = detail.commits.length;

  const gateRows = (
    <div data-prr={`${p}.gates`}>
      <div className="lbl" data-text="tertiary" data-prr={`${p}.gates.label`}>
        {blocked ? `Blocking this merge (${blocking})` : "Nothing is blocking this merge"}
      </div>
      {(blocked || warnings.length > 0) && (
        <div className="gate" data-ui="list" data-prr={`${p}.gates.list`}>
          {gates.map((g) => (
            <div key={g.key} data-tone="bad" data-prr={`${p}.gates.item`}>
              <span className="ci fail" data-ui="ci" data-ci="fail" data-prr={`${p}.gates.item.icon`}>✕</span>
              <span data-prr={`${p}.gates.item.text`}><b data-prr={`${p}.gates.item.title`}>{g.title}</b></span>
              <span className="spacer" style={{ flex: 1 }} data-prr={`${p}.gates.item.spacer`} />
              {g.detail && <span data-text="secondary" data-prr={`${p}.gates.item.detail`}>{g.detail}</span>}
              {g.reload && (
                <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={reload} data-prr={`${p}.gates.item.reload`}>
                  Reload
                </button>
              )}
            </div>
          ))}
          {warnings.map((w, i) => (
            <div key={`w${i}`} data-tone="warn" data-prr={`${p}.gates.item`}>
              <span className="ci" data-ui="ci" data-ci="pending" data-prr={`${p}.gates.item.icon`}>!</span>
              <span data-prr={`${p}.gates.item.text`}>{w}</span>
            </div>
          ))}
        </div>
      )}
      {blocked && (
        <div className="hint" data-text="secondary" data-prr={`${p}.gates.hint`}>
          Merge stays disabled until {blocking === 1 ? "this item is" : "these items are"} resolved. prr has no override and no auto-merge.
        </div>
      )}
    </div>
  );

  keys.current = (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
      e.preventDefault();
      if (warning) onClose();
      else run();
    }
  };

  return (
    <div className="contents" role="presentation" data-prr={`${p}.content`}>
      <div className="dh" data-ui="dialog-header" data-prr={`${p}.header`}>
        <ForgeLogo forge={s.ref.forge} prr={`${p}.header.forge`} />
        <h2 data-prr={`${p}.header.title`}>Merge · {s.repo} #{s.ref.number}</h2>
        <span className="spacer" style={{ flex: 1 }} data-prr={`${p}.header.spacer`} />
        <span className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${p}.header.branches`}>{detail.headRef} → {detail.baseRef}</span>
      </div>

      <div className="db" data-prr={`${p}.body`}>
        {warning ? (
          <div role="status" style={{ fontSize: 12, padding: "6px 10px" }} data-ui="notice" data-tone="warn" data-prr="merge.result">
            <b data-prr="merge.result.title">Merged.</b> <span data-prr="merge.result.warning">{warning}</span>
          </div>
        ) : (
          <>
            {blocked && gateRows}
            <div data-prr={`${p}.strategy`}>
              <div className="lbl" data-text="tertiary" data-prr={`${p}.strategy.label`}>Merge strategy · allowed on this repo</div>
              <div className="strat" role="radiogroup" aria-label="Merge strategy" data-prr={`${p}.strategy.options`}>
                {opts.allowed.map((m) => {
                  const on = m === method;
                  return (
                    <button
                      key={m}
                      type="button"
                      role="radio"
                      aria-checked={on}
                      className="vo"
                      data-ui="option"
                      data-selected={on ? "" : undefined}
                      data-method={m}
                      onClick={() => setPicked(m)}
                      data-prr={`${p}.strategy.option`}
                    >
                      <span className="radio" data-ui="radio" data-prr={`${p}.strategy.option.radio`} />
                      <div data-prr={`${p}.strategy.option.text`}>
                        <b data-prr={`${p}.strategy.option.name`}>{METHOD_NAME[m]}</b>
                        <small data-text="secondary" data-prr={`${p}.strategy.option.hint`}>{methodHint(m, commits, detail.baseRef)}</small>
                      </div>
                    </button>
                  );
                })}
                {noMethod && (
                  <span data-text="secondary" style={{ fontSize: 12 }} data-prr={`${p}.strategy.none`}>This repository allows no merge method.</span>
                )}
              </div>
            </div>

            {usesMessage && (
              <div data-prr={`${p}.message`}>
                <div className="lbl" data-text="tertiary" data-prr={`${p}.message.label`}>Commit message · filled in for {method}</div>
                <input
                  className="inp"
                  data-ui="field"
                  aria-label="Commit title"
                  value={text.headline}
                  onChange={(e) => setText({ headline: e.target.value })}
                  data-prr={`${p}.message.title`}
                />
                <textarea
                  className="box"
                  data-ui="field"
                  aria-label="Commit message"
                  value={text.body}
                  onChange={(e) => setText({ body: e.target.value })}
                  data-prr={`${p}.message.body`}
                />
              </div>
            )}

            <div className="opts" data-prr={`${p}.options`}>
              {opts.canDeleteBranch && (
                <div className="opt" data-prr={`${p}.options.option`}>
                  <div className="d" data-prr={`${p}.options.option.text`}>
                    {bitbucket ? "Close the source branch" : "Delete the source branch"}
                    <small data-text="secondary" data-prr={`${p}.options.option.hint`}>
                      {bitbucket ? "Closes" : "Removes"} <span className="mono" data-prr={`${p}.options.option.code`}>{detail.headRef}</span>{" "}
                      {bitbucket ? "after the merge." : "from the remote after the merge."}
                    </small>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={deleteBranch}
                    aria-label={bitbucket ? "Close the source branch" : "Delete the source branch"}
                    className={`toggle${deleteBranch ? " on" : ""}`}
                    data-ui="toggle"
                    data-checked={deleteBranch ? "" : undefined}
                    onClick={() => setDeleteBranch((v) => !v)}
                    data-prr={`${p}.options.option.toggle`}
                  />
                </div>
              )}
            </div>

            {!blocked && gateRows}

            {errText && (
              <div role="alert" style={{ fontSize: 12, padding: "6px 10px" }} data-ui="notice" data-tone="bad" data-prr={`${p}.error`}>
                <b data-prr={`${p}.error.title`}>Could not merge.</b>{" "}
                <span data-prr={`${p}.error.message`}>{isHeadChanged(err) ? HEAD_MOVED_MESSAGE : errText}</span>
                {isHeadChanged(err) && (
                  <>
                    {" "}
                    <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={reload} data-prr={`${p}.error.reload`}>
                      Reload
                    </button>
                  </>
                )}
              </div>
            )}
          </>
        )}
      </div>

      <div className="df" data-ui="dialog-footer" data-prr={`${p}.footer`}>
        <span data-text="secondary" style={{ fontSize: 12 }} data-prr={`${p}.footer.note`}>
          {warning
            ? "The merge went through."
            : blocked
              ? `Merge is disabled while ${blocking} ${blocking === 1 ? "item blocks" : "items block"} it.`
              : "Merges this one PR only. Bulk merging does not exist."}
        </span>
        <span className="spacer" style={{ flex: 1 }} data-prr={`${p}.footer.spacer`} />
        {warning ? (
          <button type="button" className="btn primary" data-ui="button" data-variant="primary" onClick={onClose} data-prr={`${p}.footer.close`}>
            Close <span className="kbd" data-ui="keycap" data-prr={`${p}.footer.close.key`}>⌘↵</span>
          </button>
        ) : (
          <>
            <button type="button" className="btn" data-ui="button" onClick={onClose} data-prr={`${p}.footer.cancel`}>
              Cancel <span className="kbd" data-ui="keycap" data-prr={`${p}.footer.cancel.key`}>Esc</span>
            </button>
            <button
              type="button"
              className="btn primary"
              data-ui="button"
              data-variant="primary"
              disabled={disabled}
              aria-disabled={disabled || undefined}
              data-disabled={disabled ? "" : undefined}
              onClick={run}
              data-prr={`${p}.footer.merge`}
            >
              {merge.isPending ? "Merging…" : method ? MERGE_TITLE[method] : "Merge"}{" "}
              <span className="kbd" data-ui="keycap" data-prr={`${p}.footer.merge.key`}>⌘↵</span>
            </button>
          </>
        )}
      </div>
    </div>
  );
}
