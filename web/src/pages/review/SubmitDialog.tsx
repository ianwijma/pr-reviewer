import * as Dialog from "@radix-ui/react-dialog";
import { useEffect, useMemo, useRef, useState } from "react";
import { isHeadChanged } from "../../api/client";
import { useAppState, useReloadPr } from "../../api/hooks";
import { useDrafts } from "../../api/drafts";
import { useReviewDraft, useSaveReviewDraft, useSubmitReview } from "../../api/review";
import type { Draft } from "../../generated/Draft";
import type { PrDetail } from "../../generated/PrDetail";
import type { ReviewVerdict } from "../../generated/ReviewVerdict";
import type { SubmitResult } from "../../generated/SubmitResult";
import { useScope } from "../../keys/KeysProvider";
import { ForgeLogo, forgeName } from "../inbox/ForgeLogo";
import { useDraftReviewText, useJob } from "../../api/ai";
import { useAiEngineChoice } from "../../api/aiChoice";
import {
  asVerdict,
  draftLocation,
  firstLine,
  isFailed,
  isTyping,
  mergeDraftText,
  noteText,
  OWN_PR_TIP,
  sequence,
  STALE_REASON,
  submitLabel,
  VERDICT_KEY,
  VERDICT_LABEL,
  VERDICT_STEP_LABEL,
  viewerIsAuthor,
} from "./writeModel";
import "./write.css";

const VERDICTS: ReviewVerdict[] = ["approve", "requestChanges", "comment"];
const SAVE_DEBOUNCE_MS = 600;

type Phase = "form" | "posting" | "result";
type RowState = "posting" | "posted" | "failed" | "notPosted";

interface Row {
  key: string;
  title: string;
  detail: string;
  state: RowState;
  error?: string;
}

const CHIP: Record<RowState, { text: string; tone: string; cls: string }> = {
  posting: { text: "Posting", tone: "outline", cls: "chip outline" },
  posted: { text: "Posted", tone: "low", cls: "chip low" },
  failed: { text: "Failed", tone: "high", cls: "chip high" },
  notPosted: { text: "Not posted", tone: "outline", cls: "chip outline" },
};

export interface SubmitDialogProps {
  prKey: string;
  detail: PrDetail;
  /** Header Approve / Request changes open it preselected; `⇧S` leaves it to the saved draft. */
  initialVerdict?: ReviewVerdict;
  onClose: () => void;
}

/**
 * Submit review (confirm.html, confirm-progress.html). A forge with an atomic review (GitHub) posts it as one
 * review; one without (`caps.atomicReview` false, Bitbucket) posts the steps one by one and Retry resumes.
 */
export function SubmitDialog({ prKey, detail, initialVerdict, onClose }: SubmitDialogProps) {
  const rd = useReviewDraft(prKey);
  const ref = useRef<HTMLDivElement>(null);
  /** The form's key handler; it must sit on the dialog itself because the dialog is what holds focus. */
  const keys = useRef<(e: React.KeyboardEvent) => void>(undefined);
  const [locked, setLocked] = useState(false);
  return (
    <Dialog.Root open onOpenChange={(o) => !o && !locked && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="scrim wscrim" data-ui="scrim" data-prr="confirm.scrim" />
        <div className="stage wstage" data-prr="confirm.stage">
          <Dialog.Content
            ref={ref}
            className="modal dlg wdlg submit"
            data-ui="dialog"
            aria-describedby={undefined}
            data-prr="confirm.dialog"
            onKeyDown={(e) => keys.current?.(e)}
            onOpenAutoFocus={(e) => {
              e.preventDefault();
              ref.current?.focus();
            }}
          >
            <Dialog.Title className="sr-only" data-prr="confirm.title">Submit review</Dialog.Title>
            {rd.isPending ? (
              <div className="db" aria-busy="true" data-text="secondary" data-prr="confirm.loading">Loading…</div>
            ) : (
              <SubmitForm
                prKey={prKey}
                detail={detail}
                initialVerdict={initialVerdict ?? asVerdict(rd.data?.verdict)}
                initialSummary={rd.data?.summary ?? ""}
                onClose={onClose}
                onLock={setLocked}
                keys={keys}
              />
            )}
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function SubmitForm({
  prKey,
  detail,
  initialVerdict,
  initialSummary,
  onClose,
  onLock,
  keys,
}: {
  keys: React.RefObject<((e: React.KeyboardEvent) => void) | undefined>;
  prKey: string;
  detail: PrDetail;
  initialVerdict?: ReviewVerdict;
  initialSummary: string;
  onClose: () => void;
  onLock: (locked: boolean) => void;
}) {
  useScope("overlay");
  const own = viewerIsAuthor(detail);
  const note = noteText(useAppState().data?.disclosureNote);
  const drafts = useDrafts(prKey).data ?? [];
  const save = useSaveReviewDraft(prKey);
  const submitMutation = useSubmitReview(prKey);

  const [verdict, setVerdict] = useState<ReviewVerdict>(() =>
    own && initialVerdict !== "comment" ? "comment" : (initialVerdict ?? "comment"),
  );
  const [summary, setSummary] = useState(initialSummary);
  const [unchecked, setUnchecked] = useState<Set<number>>(new Set());
  const [phase, setPhase] = useState<Phase>("form");
  const [result, setResult] = useState<SubmitResult | null>(null);
  const [netError, setNetError] = useState<string | null>(null);
  const [headChanged, setHeadChanged] = useState(false);
  const reloadPr = useReloadPr(prKey);
  const [snapshot, setSnapshot] = useState<Draft[]>([]);

  // ---- debounced review-draft save (summary and verdict) --------------------------------------
  const latest = useRef({ verdict, summary });
  latest.current = { verdict, summary };
  const dirty = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const saveRef = useRef(save.mutateAsync);
  saveRef.current = save.mutateAsync;
  const flush = () => {
    clearTimeout(timer.current);
    if (!dirty.current) return Promise.resolve();
    dirty.current = false;
    return saveRef.current({ verdict: latest.current.verdict, summary: latest.current.summary }).then(
      () => undefined,
      () => undefined,
    );
  };
  const touch = () => {
    dirty.current = true;
    clearTimeout(timer.current);
    timer.current = setTimeout(() => void flush(), SAVE_DEBOUNCE_MS);
  };
  useEffect(
    () => () => {
      if (dirty.current) void flush();
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  );

  // ---- Draft with AI (M6 A8) ------------------------------------------------------------------
  const choice = useAiEngineChoice();
  const draftStart = useDraftReviewText(prKey);
  const [draftRun, setDraftRun] = useState<number | null>(null);
  const [draftError, setDraftError] = useState<string | null>(null);
  const draftJob = useJob(draftRun);
  const drafting = draftStart.isPending || draftRun !== null;
  const draftProblem = choice.problem;
  const startDraft = () => {
    if (drafting || draftProblem) return;
    setDraftError(null);
    draftStart.mutate(verdict, {
      onSuccess: (r) => setDraftRun(r.runId),
      onError: (e) => setDraftError(e instanceof Error ? e.message : "Could not start the draft"),
    });
  };
  const run = draftJob.data?.run;
  useEffect(() => {
    if (draftRun === null || !run || run.id !== draftRun) return;
    if (run.state === "done") {
      // Read the box as it is now: the reviewer may have typed while the run went.
      setSummary(mergeDraftText(latest.current.summary, run.summary ?? ""));
      touch();
      setDraftRun(null);
    } else if (run.state === "failed" || run.state === "cancelled") {
      setDraftError(run.error ?? "The draft was cancelled");
      setDraftRun(null);
    }
    // `touch` only reads refs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [run, draftRun]);

  const chooseVerdict = (v: ReviewVerdict) => {
    if (own && v !== "comment") return;
    setVerdict(v);
    touch();
  };

  // ---- what will be posted --------------------------------------------------------------------
  // A stale draft is never posted: it stays unticked until it is moved to the new head.
  const selected = useMemo(() => drafts.filter((d) => !d.stale && !unchecked.has(d.id)), [drafts, unchecked]);
  const hasSummary = summary.trim() !== "";
  const canSubmit = verdict === "approve" || hasSummary || selected.length > 0;
  const forge = detail.summary.ref.forge;
  const seq = !detail.caps.atomicReview;
  const plan = sequence(verdict, selected.length, hasSummary);

  const submit = () => {
    // A retry re-sends the same request: the drafts already posted are gone from the list by now.
    const retrying = phase === "result";
    if (phase === "posting" || (!retrying && !canSubmit)) return;
    const sent = retrying ? snapshot : selected;
    setSnapshot(sent);
    setPhase("posting");
    setResult(null);
    setNetError(null);
    setHeadChanged(false);
    onLock(true);
    const body = { verdict, summary, draftIds: sent.map((d) => d.id), expectedHeadSha: detail.headSha };
    void flush().then(() =>
      submitMutation.mutate(body, {
        onSuccess: (r) => {
          setResult(r);
          setHeadChanged(r.headChanged);
          setPhase("result");
          onLock(false);
        },
        onError: (e) => {
          setHeadChanged(isHeadChanged(e));
          setNetError(e instanceof Error ? e.message : "Could not reach prr");
          setPhase("result");
          onLock(false);
        },
      }),
    );
  };

  const ok = phase === "result" && result?.ok === true;
  const failed = phase === "result" && !ok;

  const onKeyDown = (e: React.KeyboardEvent) => {
    if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
      e.preventDefault();
      if (ok) onClose();
      else submit();
      return;
    }
    if (phase !== "form" || e.metaKey || e.ctrlKey || e.altKey || isTyping(e.target)) return;
    const hit = VERDICTS.find((v) => VERDICT_KEY[v] === e.key);
    if (hit) {
      e.preventDefault();
      chooseVerdict(hit);
    }
  };

  keys.current = onKeyDown;

  const label = submitLabel(verdict, seq ? plan.comments : selected.length);
  const title = `${phase === "form" ? "Submit review" : "Posting review"} · ${detail.summary.repo} #${detail.summary.ref.number}`;
  const where = forgeName(forge);
  const chipName = forge === "bitbucket" ? "Bitbucket Cloud" : where;

  return (
    <div
      className="contents"
      role="presentation"
      data-prr="confirm.content"
    >
      <div className="dh" data-ui="dialog-header" data-prr={phase === "form" ? "confirm.header" : "confirm-progress.header"}>
        <ForgeLogo forge={forge} prr={phase === "form" ? "confirm.header.forge" : "confirm-progress.header.forge"} />
        <h2 data-prr={phase === "form" ? "confirm.header.title" : "confirm-progress.header.title"}>{title}</h2>
        <span className="spacer" style={{ flex: 1 }} data-prr={phase === "form" ? "confirm.header.spacer" : "confirm-progress.header.spacer"} />
        {phase === "form" && (
          <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="confirm.header.forge-name">{chipName}</span>
        )}
        {phase === "posting" && (
          <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="confirm-progress.header.state">Posting</span>
        )}
        {ok && <span className="chip low" data-ui="chip" data-tone="low" data-prr="confirm-progress.header.state">Posted</span>}
        {failed && <span className="chip high" data-ui="chip" data-tone="high" data-prr="confirm-progress.header.state">Failed</span>}
      </div>

      {phase === "form" ? (
        <FormBody
          verdict={verdict}
          own={own}
          onVerdict={chooseVerdict}
          summary={summary}
          onSummary={(s) => {
            setSummary(s);
            touch();
          }}
          note={note}
          drafts={drafts}
          unchecked={unchecked}
          onToggle={(id) =>
            setUnchecked((s) => {
              const n = new Set(s);
              if (n.has(id)) n.delete(id);
              else n.add(id);
              return n;
            })
          }
          selectedCount={selected.length}
          forge={where}
          seq={seq}
          drafting={drafting}
          draftProblem={draftProblem}
          draftError={draftError}
          onDraftAi={startDraft}
        />
      ) : (
        <ProgressBody
          seq={seq}
          forge={where}
          note={note}
          phase={phase}
          verdict={verdict}
          summary={summary}
          drafts={snapshot}
          result={result}
          netError={netError}
          onRetry={submit}
          onReload={
            headChanged
              ? () => {
                  reloadPr();
                  setHeadChanged(false);
                  setNetError(null);
                  setPhase("form");
                }
              : undefined
          }
        />
      )}

      <div className="df" data-ui="dialog-footer" data-prr={phase === "form" ? "confirm.footer" : "confirm-progress.footer"}>
        <span data-text="secondary" style={{ fontSize: 12 }} data-prr={phase === "form" ? "confirm.footer.note" : "confirm-progress.footer.note"}>
          {phase === "form" && (canSubmit ? "Nothing is posted until you confirm." : "Add a summary or select at least one draft.")}
          {phase === "posting" && `Sending to ${where}. Please keep this open.`}
          {ok && (
            <>
              Your review is on {where}.{" "}
              {result?.reviewUrl && (
                <a href={result.reviewUrl} target="_blank" rel="noopener noreferrer" data-ui="link" data-prr="confirm-progress.footer.link">View it ↗</a>
              )}
            </>
          )}
          {failed &&
            (seq
              ? `Closing keeps your drafts. What is already on ${where} stays there; Retry continues where it stopped.`
              : "Closing keeps your drafts. Nothing was published.")}
        </span>
        <span className="spacer" style={{ flex: 1 }} data-prr={phase === "form" ? "confirm.footer.spacer" : "confirm-progress.footer.spacer"} />
        {phase === "form" && (
          <>
            <button type="button" className="btn" data-ui="button" onClick={onClose} data-prr="confirm.footer.cancel">
              Cancel <span className="kbd" data-ui="keycap" data-prr="confirm.footer.cancel.key">Esc</span>
            </button>
            <button
              type="button"
              className="btn primary"
              data-ui="button"
              data-variant="primary"
              disabled={!canSubmit}
              onClick={submit}
              data-prr="confirm.footer.submit"
            >
              {label} <span className="kbd" data-ui="keycap" data-prr="confirm.footer.submit.key">⌘↵</span>
            </button>
          </>
        )}
        {phase !== "form" && (
          <>
            <button type="button" className="btn" data-ui="button" disabled={phase === "posting"} onClick={onClose} data-prr="confirm-progress.footer.close">
              Close <span className="kbd" data-ui="keycap" data-prr="confirm-progress.footer.close.key">Esc</span>
            </button>
            {failed && (
              <button type="button" className="btn primary" data-ui="button" data-variant="primary" onClick={submit} data-prr="confirm-progress.footer.retry">
                Retry <span className="kbd" data-ui="keycap" data-prr="confirm-progress.footer.retry.key">⌘↵</span>
              </button>
            )}
          </>
        )}
      </div>
    </div>
  );
}

function FormBody({
  verdict,
  own,
  onVerdict,
  summary,
  onSummary,
  note,
  drafts,
  unchecked,
  onToggle,
  selectedCount,
  forge,
  seq,
  drafting,
  draftProblem,
  draftError,
  onDraftAi,
}: {
  /** A draft-text run is queued or running. */
  drafting: boolean;
  /** Why the saved engine cannot run, or null. */
  draftProblem: string | null;
  draftError: string | null;
  onDraftAi: () => void;
  forge: string;
  /** No atomic review: the steps are posted one by one (Bitbucket). */
  seq: boolean;
  verdict: ReviewVerdict;
  own: boolean;
  onVerdict: (v: ReviewVerdict) => void;
  summary: string;
  onSummary: (s: string) => void;
  note: string;
  drafts: Draft[];
  unchecked: Set<number>;
  onToggle: (id: number) => void;
  selectedCount: number;
}) {
  const hasSummary = summary.trim() !== "";
  const plan = sequence(verdict, selectedCount, hasSummary);
  let step = 0;
  return (
    <div className="db" data-prr="confirm.body">
      <div className="verd" role="radiogroup" aria-label="Verdict" data-prr="confirm.verdict">
        {VERDICTS.map((v) => {
          const blocked = own && v !== "comment";
          const on = v === verdict;
          return (
            <button
              key={v}
              type="button"
              role="radio"
              aria-checked={on}
              aria-disabled={blocked || undefined}
              title={blocked ? OWN_PR_TIP : undefined}
              className={`vo${on ? " on" : ""}`}
              data-ui="option"
              data-selected={on ? "" : undefined}
              data-disabled={blocked ? "" : undefined}
              onClick={() => onVerdict(v)}
              data-prr="confirm.verdict.option"
            >
              <span className="radio" data-ui="radio" data-prr="confirm.verdict.option.radio" />
              <span data-prr="confirm.verdict.option.label">{VERDICT_LABEL[v]}</span>
              <span className="kbd" data-ui="keycap" data-prr="confirm.verdict.option.key">{VERDICT_KEY[v]}</span>
            </button>
          );
        })}
      </div>

      <div data-prr="confirm.summary">
        <div className="lbl" data-prr="confirm.summary.label">
          <span data-prr="confirm.summary.label.text">Summary</span>
          <span className="spacer" style={{ flex: 1 }} data-prr="confirm.summary.label.spacer" />
          <button
            type="button"
            className="btn sm ai"
            data-ui="button"
            data-variant="ai"
            data-size="sm"
            data-state={drafting ? "drafting" : "idle"}
            disabled={drafting || draftProblem !== null}
            data-disabled={drafting || draftProblem !== null ? "" : undefined}
            aria-busy={drafting || undefined}
            title={draftProblem ?? "Write a summary from your drafts and accepted findings"}
            onClick={onDraftAi}
            data-prr="confirm.summary.draft-ai"
          >
            {drafting ? "Drafting…" : "Draft with AI"}
          </button>
        </div>
        <div className="box" data-ui="field" style={{ padding: 0 }} data-prr="confirm.summary.input">
          <textarea
            className="box"
            aria-label="Review summary"
            placeholder="Optional for Approve. Needed for Comment only and Request changes when there are no drafts."
            value={summary}
            onChange={(e) => onSummary(e.target.value)}
            style={{ border: 0 }}
            data-prr="confirm.summary.input.text"
          />
          {hasSummary && (
            <div className="disclosure" style={{ padding: "0 10px 6px" }} data-prr="confirm.summary.input.disclosure">{note}</div>
          )}
        </div>
        {draftError && (
          <div role="alert" style={{ fontSize: 12, padding: "6px 10px", marginTop: 6 }} data-ui="notice" data-tone="bad" data-prr="confirm.summary.error">
            {draftError}
          </div>
        )}
      </div>

      <div data-prr="confirm.drafts">
        <div className="lbl" data-prr="confirm.drafts.label">Drafts to post ({selectedCount})</div>
        {drafts.length === 0 && (
          <span data-text="secondary" style={{ fontSize: 12 }} data-prr="confirm.drafts.empty">No drafts. Only the summary and verdict are posted.</span>
        )}
        {drafts.map((d, i) => {
          const stale = d.stale;
          const checked = !stale && !unchecked.has(d.id);
          return (
            <div key={d.id} data-prr="confirm.drafts.entry">
            <button
              type="button"
              role="checkbox"
              aria-checked={checked}
              aria-disabled={stale || undefined}
              title={stale ? STALE_REASON : undefined}
              className="dr"
              data-ui="draft"
              data-alt={i % 2 ? "" : undefined}
              data-stale={stale ? "" : undefined}
              data-disabled={stale ? "" : undefined}
              onClick={() => !stale && onToggle(d.id)}
              data-prr="confirm.drafts.item"
            >
              <span className="cbx" data-ui="checkbox" data-checked={checked ? "" : undefined} data-prr="confirm.drafts.item.checkbox">✓</span>
              <span className="mono" style={{ fontSize: 12 }} data-prr="confirm.drafts.item.location">{draftLocation(d)}</span>
              <span className="txt" data-prr="confirm.drafts.item.text">{firstLine(d.body)}</span>
              <span className="spacer" style={{ flex: 1 }} data-prr="confirm.drafts.item.spacer" />
              {stale && (
                <span data-text="secondary" style={{ fontSize: 12 }} data-prr="confirm.drafts.item.stale">{STALE_REASON}</span>
              )}
              {isFailed(d) && (
                <span className="chip high" data-ui="chip" data-tone="high" title={d.error} data-prr="confirm.drafts.item.failed">Failed before</span>
              )}
              {d.origin === "ai" ? (
                <span className="chip ai" data-ui="chip" data-tone="ai" data-prr="confirm.drafts.item.source">AI-accepted</span>
              ) : (
                <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="confirm.drafts.item.source">me</span>
              )}
            </button>
            <div className="disclosure" data-text="tertiary" style={{ padding: "0 8px 4px", marginTop: 0, fontSize: 11.5 }} data-prr="confirm.drafts.item.disclosure">{note}</div>
            </div>
          );
        })}
      </div>

      <div data-prr="confirm.post-order">
        <div className="lbl" data-prr="confirm.post-order.label">What will be posted on {forge}</div>
        {seq ? (
          <>
            <div className="order" data-ui="list" data-prr="confirm.post-order.list">
              <div data-prr="confirm.post-order.list.step">
                <span className="n" data-prr="confirm.post-order.list.step.number">{++step}</span>
                <span data-prr="confirm.post-order.list.step.text">
                  {selectedCount} {selectedCount === 1 ? "line comment" : "line comments"}, each ending with the note
                </span>
              </div>
              {hasSummary && (
                <div data-prr="confirm.post-order.list.step">
                  <span className="n" data-prr="confirm.post-order.list.step.number">{++step}</span>
                  <span data-prr="confirm.post-order.list.step.text">Summary as a PR comment, ending with the note</span>
                </div>
              )}
              {plan.verdict && (
                <div className="hl" data-highlight="" data-prr="confirm.post-order.list.step">
                  <span className="n" data-prr="confirm.post-order.list.step.number">{++step}</span>
                  <b data-prr="confirm.post-order.list.step.text">{VERDICT_STEP_LABEL[verdict]}</b>
                </div>
              )}
              {plan.note && (
                <div className="hl" data-highlight="" data-prr="confirm.post-order.list.step">
                  <span className="n" data-prr="confirm.post-order.list.step.number">{++step}</span>
                  <b data-prr="confirm.post-order.list.step.text">
                    {verdict === "approve" ? "Approval" : "Change request"} note as a short comment:
                  </b>{" "}
                  <i data-prr="confirm.post-order.list.step.note">{note}</i>
                </div>
              )}
              {!plan.verdict && (
                <div className="hl" data-highlight="" data-prr="confirm.post-order.list.step">
                  <span className="n" data-prr="confirm.post-order.list.step.number">{++step}</span>
                  <b data-prr="confirm.post-order.list.step.text">{VERDICT_LABEL[verdict]}</b>
                </div>
              )}
            </div>
            <div className="hint" data-text="secondary" data-prr="confirm.post-order.hint">
              {forge} has no review with a body, so approving also leaves a short comment. Posts are sent one by one. If one fails you can retry it.
            </div>
          </>
        ) : (
        <>
        <div className="order" data-ui="list" data-prr="confirm.post-order.list">
          <div data-prr="confirm.post-order.list.step">
            <span className="n" data-prr="confirm.post-order.list.step.number">1</span>
            <span data-prr="confirm.post-order.list.step.text">
              {selectedCount} {selectedCount === 1 ? "line or file comment" : "line or file comments"}, each ending with the note
            </span>
          </div>
          {hasSummary && (
            <div data-prr="confirm.post-order.list.step">
              <span className="n" data-prr="confirm.post-order.list.step.number">2</span>
              <span data-prr="confirm.post-order.list.step.text">Summary, ending with the note</span>
            </div>
          )}
          <div className="hl" data-highlight="" data-prr="confirm.post-order.list.step">
            <span className="n" data-prr="confirm.post-order.list.step.number">{hasSummary ? 3 : 2}</span>
            <b data-prr="confirm.post-order.list.step.text">{VERDICT_LABEL[verdict]}</b>
          </div>
        </div>
        <div className="hint" data-text="secondary" data-prr="confirm.post-order.hint">
          Posted as one review. If any part fails, nothing is published and you can retry.
        </div>
        </>
        )}
      </div>
    </div>
  );
}

const STEP_ORDER = ["comment", "summary", "verdict", "note"] as const;

/**
 * Rows of a run posted step by step (no atomic review): the drafts, then summary, verdict and verdict
 * note as far as the plan has them. The server reports the step that stopped the run (`failedAt`);
 * everything before it is posted, everything after it is not.
 */
function sequencedRows({
  phase,
  verdict,
  summary,
  drafts,
  result,
  note,
  netError,
}: {
  phase: Phase;
  verdict: ReviewVerdict;
  summary: string;
  drafts: Draft[];
  result: SubmitResult | null;
  note: string;
  netError: string | null;
}): Row[] {
  const plan = sequence(verdict, drafts.length, summary.trim() !== "");
  const ok = result?.ok === true;
  const stopped = result?.failedAt ? STEP_ORDER.indexOf(result.failedAt as (typeof STEP_ORDER)[number]) : -1;
  const stepError = result?.error ?? netError ?? undefined;
  const stateOf = (idx: number): RowState => {
    if (phase === "posting") return "posting";
    if (ok) return "posted";
    if (stopped < 0) return "notPosted";
    return idx < stopped ? "posted" : idx === stopped ? "failed" : "notPosted";
  };
  const out: Row[] = drafts.map((d) => {
    const it = result?.items.find((x) => x.draftId === d.id);
    const state: RowState =
      phase === "posting" || ok
        ? stateOf(0)
        : it?.error
          ? "failed"
          : it?.ok || stopped > 0
            ? "posted"
            : "notPosted";
    return {
      key: `d${d.id}`,
      title: `${d.subject === "file" ? "File comment" : "Line comment"} · ${draftLocation(d)}`,
      detail: it?.error ?? firstLine(d.body),
      state,
      error: it?.error,
    };
  });
  const step = (key: string, idx: number, title: string, detail: string) => {
    const state = stateOf(idx);
    out.push({ key, title, detail: state === "failed" && stepError ? stepError : detail, state, error: state === "failed" ? stepError : undefined });
  };
  if (plan.summary) step("summary", 1, "Summary as a PR comment", firstLine(summary));
  if (plan.verdict) step("verdict", 2, VERDICT_STEP_LABEL[verdict], `Your ${VERDICT_LABEL[verdict].toLowerCase()} on the pull request`);
  if (plan.note) step("note", 3, `${verdict === "approve" ? "Approval" : "Change request"} note`, note);
  if (!plan.verdict && !plan.summary && drafts.length === 0) step("empty", 0, VERDICT_LABEL[verdict], "Nothing to post");
  return out;
}

function ProgressBody({
  phase,
  verdict,
  summary,
  drafts,
  result,
  netError,
  onRetry,
  onReload,
  seq,
  forge,
  note,
}: {
  seq: boolean;
  forge: string;
  note: string;
  phase: Phase;
  verdict: ReviewVerdict;
  summary: string;
  drafts: Draft[];
  result: SubmitResult | null;
  netError: string | null;
  onRetry: () => void;
  /** Set when the PR changed under the review: refetch it (drafts are kept). */
  onReload?: () => void;
}) {
  const rows = useMemo<Row[]>(() => {
    const ok = result?.ok === true;
    if (seq) return sequencedRows({ phase, verdict, summary, drafts, result, note, netError });
    const anyItemError = result?.items.some((i) => i.error) ?? false;
    const base = (failedState: RowState): RowState => (phase === "posting" ? "posting" : ok ? "posted" : failedState);
    const out: Row[] = drafts.map((d) => {
      const it = result?.items.find((x) => x.draftId === d.id);
      const state: RowState = phase === "posting" ? "posting" : ok ? "posted" : it?.error ? "failed" : "notPosted";
      return {
        key: `d${d.id}`,
        title: `${d.subject === "file" ? "File comment" : "Line comment"} · ${draftLocation(d)}`,
        detail: it?.error ?? firstLine(d.body),
        state,
        error: it?.error,
      };
    });
    const reviewFailed = !ok && phase === "result" && !anyItemError;
    const reviewError = netError ?? result?.error;
    out.push({
      key: "review",
      title: `${VERDICT_LABEL[verdict]} review${summary.trim() ? " with summary" : ""}`,
      detail: reviewFailed && reviewError ? reviewError : "Posted together with the comments above",
      state: base(reviewFailed ? "failed" : "notPosted"),
      error: reviewFailed ? reviewError : undefined,
    });
    return out;
  }, [seq, note, phase, drafts, result, netError, verdict, summary]);

  const posted = rows.filter((r) => r.state === "posted").length;
  const pct = phase === "posting" ? 50 : Math.round((posted / rows.length) * 100);
  const topError =
    result && !result.ok
      ? (result.error ?? (result.headChanged ? "New commits were pushed since you loaded this PR. Reload to see them." : undefined))
      : netError;

  return (
    <div className="db" data-prr="confirm-progress.body">
      <div className="sum" data-prr="confirm-progress.summary">
        <b data-prr="confirm-progress.summary.count">
          {posted} of {rows.length} posted
        </b>
        <span className="progress bar" data-ui="progress" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100} data-prr="confirm-progress.summary.bar">
          <i data-ui="progress-fill" style={{ width: `${pct}%` }} data-prr="confirm-progress.summary.bar.fill" />
        </span>
        <span data-text="secondary" style={{ fontSize: 12 }} data-prr="confirm-progress.summary.note">{seq ? "Posted one by one" : "Sent as one review"}</span>
      </div>
      {topError && (
        <div role="alert" style={{ fontSize: 12, padding: "6px 10px" }} data-ui="notice" data-tone="bad" data-prr="confirm-progress.error">
          <b data-prr="confirm-progress.error.title">Could not post the review.</b>{" "}
          <span data-prr="confirm-progress.error.message">{topError}</span>
          {onReload && (
            <>
              {" "}
              <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onReload} data-prr="confirm-progress.error.reload">
                Reload
              </button>
            </>
          )}
        </div>
      )}
      <div className="list" data-ui="list" data-prr="confirm-progress.list">
        {rows.map((r, i) => {
          const chip = CHIP[r.state];
          const icon = r.state === "posted" ? "✓" : r.state === "failed" ? "!" : String(i + 1);
          return (
            <div
              key={r.key}
              className="it"
              data-ui="draft"
              data-alt={i % 2 ? "" : undefined}
              data-tone={r.state === "failed" ? "bad" : r.state === "notPosted" ? "muted" : undefined}
              data-prr="confirm-progress.list.item"
            >
              <span className="n" data-ui="tick" data-prr="confirm-progress.list.item.icon">{icon}</span>
              <div className="t" data-prr="confirm-progress.list.item.text">
                <b data-prr="confirm-progress.list.item.title">{r.title}</b>
                <span data-text={r.error ? undefined : "secondary"} data-prr="confirm-progress.list.item.detail">{r.detail}</span>
              </div>
              <div className="r" data-prr="confirm-progress.list.item.result">
                <span className={chip.cls} data-ui="chip" data-tone={chip.tone} data-prr="confirm-progress.list.item.state">{chip.text}</span>
                {r.state === "failed" && (
                  <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onRetry} data-prr="confirm-progress.list.item.retry">Retry</button>
                )}
              </div>
            </div>
          );
        })}
      </div>
      <div className="hint" data-text="secondary" data-prr="confirm-progress.hint">
        {seq
          ? `Nothing is posted twice. What is already on ${forge} stays there, and Retry continues with the first step that is not posted.`
          : "Nothing is posted twice. A failed review publishes nothing, so Retry sends it again as a whole."}
      </div>
    </div>
  );
}
