import * as Dialog from "@radix-ui/react-dialog";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { useEngines, useJobs, useSecrets, useStartReviews } from "../../api/ai";
import { ENGINE_LABEL, ENGINES, engineProblem, useAiEngineChoice, useAiSettings } from "../../api/aiChoice";
import { useCheckoutModes } from "../../api/checkout";
import { ApiError } from "../../api/client";
import { EngineSegmented } from "../../components/AiEngineParts";
import type { EngineId } from "../../generated/EngineId";
import type { Origin } from "../../generated/Origin";
import type { PrSummary } from "../../generated/PrSummary";
import type { SkipReason } from "../../generated/SkipReason";
import type { StartResult } from "../../generated/StartResult";
import { useScope } from "../../keys/KeysProvider";
import { displayKeys } from "../../keys/registry";
import { ForgeLogo } from "../inbox/ForgeLogo";
import "./ai.css";

export interface StartAiDialogProps {
  /** The PRs to review: the selection, the whole list, or the one on the PR screen. */
  prs: PrSummary[];
  origin: Origin;
  /** PRs whose "Run again" tick starts on (Run again from the jobs panel, decision 129). */
  rerun?: string[];
  onClose: () => void;
}

const SKIP_TEXT: Record<SkipReason, string> = {
  queued: "already queued or running at this head",
  "already-reviewed": "already reviewed at this head",
  "load-failed": "could not load the PR",
};

const prRef = (pr: PrSummary) => `${pr.repo} #${pr.ref.number}`;

/** Secrets found in the added lines of one PR: the file list only, never a value (decisions 127, C18). */
function SecretsNote({ prKey }: { prKey: string }) {
  const hits = useSecrets(prKey).data ?? [];
  if (hits.length === 0) return null;
  const files = [...new Set(hits.map((h) => h.path))];
  return (
    <div className="secrets" role="alert" data-ui="notice" data-tone="warn" data-prr="ai-confirm.prs.list.item.secrets">
      <b data-prr="ai-confirm.prs.list.item.secrets.title">This PR seems to contain committed credentials</b>
      <span data-prr="ai-confirm.prs.list.item.secrets.text">They are masked before the AI sees them. Files:</span>
      <span className="mono" data-prr="ai-confirm.prs.list.item.secrets.files">{files.join(", ")}</span>
    </div>
  );
}

/** The confirm before every AI review (decision 27, ai-confirm.html). */
export function StartAiDialog({ prs, origin, rerun, onClose }: StartAiDialogProps) {
  useScope("overlay");
  const navigate = useNavigate();
  const choice = useAiEngineChoice();
  const { ai } = useAiSettings();
  const engines = useEngines();
  const jobs = useJobs();
  const start = useStartReviews();
  const checkoutModes = useCheckoutModes(prs.map((p) => p.prKey));
  const withCheckout = checkoutModes.filter((m) => m === "checkout").length;
  const checkoutFact =
    withCheckout === 0
      ? "API only, no checkout"
      : withCheckout === prs.length
        ? "Checkout (worktree)"
        : `Checkout for ${withCheckout} of ${prs.length}`;

  // The last used engine and models come from the settings; a pick here only overrides them until Start.
  const [pickedEngine, setPickedEngine] = useState<EngineId | undefined>(undefined);
  const [pickedModels, setPickedModels] = useState<Partial<Record<EngineId, string | null>>>({});
  const [ticked, setTicked] = useState<Set<string>>(() => new Set(rerun ?? []));
  const [result, setResult] = useState<StartResult | null>(null);

  const engine = pickedEngine ?? choice.engine;
  // `null` in pickedModels means the user chose Default; only a missing key falls back to the remembered model.
  const model: string | null = engine in pickedModels ? (pickedModels[engine] ?? null) : (choice.modelFor(engine) ?? null);
  const problem = engineProblem(choice.statusFor(engine));
  const options = choice.optionsFor(engine);
  const known = model === null || options.some((o) => o.value === model);

  // A done review at the PR's current head: only a ticked "Run again" starts it again.
  const reviewed = prs.filter((pr) =>
    (jobs.data ?? []).some((j) => j.kind === "review" && j.state === "done" && j.prKey === pr.prKey && j.headSha === pr.headSha),
  );
  const reviewedKeys = new Set(reviewed.map((pr) => pr.prKey));
  const rerunKeys = [...ticked].filter((k) => reviewedKeys.has(k));
  const newRuns = prs.length - reviewed.length + rerunKeys.length;
  const runsToday = engines.data?.runsToday;

  const pickEngine = (e: EngineId) => setPickedEngine(e);
  const cycleEngine = () => pickEngine(ENGINES[(ENGINES.indexOf(engine) + 1) % ENGINES.length] ?? engine);

  const disabled = start.isPending || !!problem || newRuns === 0 || result !== null;
  const run = () => {
    if (disabled) return;
    start.mutate(
      { prKeys: prs.map((p) => p.prKey), engine, ...(model ? { model } : {}), origin, rerun: rerunKeys },
      {
        onSuccess: (r) => {
          choice.remember(engine, model);
          setResult(r);
        },
      },
    );
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
      e.preventDefault();
      if (result) onClose();
      else run();
    } else if (e.altKey && (e.code === "KeyE" || e.key.toLowerCase() === "e") && !result) {
      e.preventDefault();
      cycleEngine();
    }
  };

  const err = start.error;
  const errText = err instanceof ApiError || err instanceof Error ? err.message : null;
  const byKey = new Map(prs.map((p) => [p.prKey, p]));

  return (
    <Dialog.Root open onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="scrim aiscrim" data-ui="scrim" data-prr="ai-confirm.scrim" />
        <div className="stage aistage" data-prr="ai-confirm.stage">
          <Dialog.Content
            className="modal dlg aidlg"
            data-ui="dialog"
            aria-describedby={undefined}
            onKeyDown={onKeyDown}
            data-prr="ai-confirm.dialog"
          >
            <Dialog.Title className="sr-only" data-prr="ai-confirm.title">Start AI review</Dialog.Title>
            <div className="dh" data-ui="dialog-header" data-prr="ai-confirm.header">
              <span className="chip ai" data-ui="chip" data-tone="ai" data-prr="ai-confirm.header.badge">AI</span>
              <h2 data-prr="ai-confirm.header.title">
                {result ? "AI review started" : `Start AI review for ${prs.length} ${prs.length === 1 ? "PR" : "PRs"}?`}
              </h2>
              <span className="spacer" style={{ flex: 1 }} data-prr="ai-confirm.header.spacer" />
              <span className="chip" data-ui="chip" data-prr="ai-confirm.header.count">
                {prs.length} {prs.length === 1 ? "PR" : "selected"}
              </span>
            </div>

            {result ? (
              <div className="db" data-prr="ai-confirm.body">
                <div data-prr="ai-confirm.result">
                  <div className="lbl" data-prr="ai-confirm.result.label">Result</div>
                  <div className="facts" data-prr="ai-confirm.result.facts">
                    <div className="fact" data-ui="tile" data-prr="ai-confirm.result.queued">
                      <span data-text="secondary" style={{ fontSize: 12 }} data-prr="ai-confirm.result.queued.label">Queued</span>
                      <b data-prr="ai-confirm.result.queued.value">{result.queued.length} {result.queued.length === 1 ? "review" : "reviews"} queued</b>
                    </div>
                    <div className="fact" data-ui="tile" data-prr="ai-confirm.result.skipped">
                      <span data-text="secondary" style={{ fontSize: 12 }} data-prr="ai-confirm.result.skipped.label">Skipped</span>
                      <b data-prr="ai-confirm.result.skipped.value">{result.skipped.length} skipped</b>
                    </div>
                  </div>
                  {result.skipped.length > 0 && (
                    <div className="list" data-ui="list" style={{ marginTop: 8 }} data-prr="ai-confirm.result.list">
                      {result.skipped.map((s) => {
                        const pr = byKey.get(s.prKey);
                        return (
                          <div className="pr" key={s.prKey} data-prr="ai-confirm.result.list.item">
                            <span className="mono" style={{ fontSize: 12 }} data-prr="ai-confirm.result.list.item.ref">{pr ? prRef(pr) : s.prKey}</span>
                            <span className="spacer" style={{ flex: 1 }} data-prr="ai-confirm.result.list.item.spacer" />
                            <span data-text="secondary" data-prr="ai-confirm.result.list.item.reason">{s.message ?? SKIP_TEXT[s.reason]}</span>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </div>
              </div>
            ) : (
              <div className="db" data-prr="ai-confirm.body">
                <div data-prr="ai-confirm.engine">
                  <div className="lbl" data-prr="ai-confirm.engine.label">Engine (your last choice is remembered)</div>
                  <div className="engrow" data-prr="ai-confirm.engine.row">
                    <EngineSegmented value={engine} onChange={pickEngine} prr="ai-confirm.engine.options" />
                    <span className="kbd" data-ui="keycap" data-prr="ai-confirm.engine.key">Alt+E</span>
                    <select
                      aria-label="Model"
                      className="modelsel"
                      data-ui="select"
                      value={model ?? ""}
                      onChange={(e) => setPickedModels((m) => ({ ...m, [engine]: e.target.value || null }))}
                      data-prr="ai-confirm.engine.model"
                    >
                      {!known && model !== null && <option value={model} data-prr="ai-confirm.engine.model.option">{model}</option>}
                      {options.map((o) => (
                        <option key={o.value ?? "default"} value={o.value ?? ""} data-prr="ai-confirm.engine.model.option">{o.label}</option>
                      ))}
                    </select>
                  </div>
                </div>

                <div data-prr="ai-confirm.prs">
                  <div className="lbl" data-prr="ai-confirm.prs.label">Pull requests</div>
                  <div className="list" data-ui="list" data-prr="ai-confirm.prs.list">
                    {prs.map((pr) => (
                      <div className="pr" key={pr.prKey} data-prr="ai-confirm.prs.list.item">
                        <ForgeLogo forge={pr.ref.forge} prr="ai-confirm.prs.list.item.forge" />
                        <span className="mono" style={{ fontSize: 12 }} data-prr="ai-confirm.prs.list.item.ref">{prRef(pr)}</span>
                        <span className="ttl" data-prr="ai-confirm.prs.list.item.title">{pr.title}</span>
                        <span className="spacer" style={{ flex: 1 }} data-prr="ai-confirm.prs.list.item.spacer" />
                        <span className="add" data-ui="stat-add" data-prr="ai-confirm.prs.list.item.added">+{pr.additions}</span>{" "}
                        <span className="del" data-ui="stat-del" data-prr="ai-confirm.prs.list.item.removed">−{pr.deletions}</span>
                        <SecretsNote prKey={pr.prKey} />
                      </div>
                    ))}
                  </div>
                </div>

                {reviewed.length > 0 && (
                  <div data-prr="ai-confirm.reviewed">
                    <div className="lbl" data-prr="ai-confirm.reviewed.label">
                      Already reviewed at this head ({reviewed.length}): skipped unless you tick Run again
                    </div>
                    <div className="list" data-ui="list" data-prr="ai-confirm.reviewed.list">
                      {reviewed.map((pr) => (
                        <label className="pr" key={pr.prKey} data-prr="ai-confirm.reviewed.list.item">
                          <input
                            type="checkbox"
                            data-ui="checkbox"
                            aria-label={`Run again ${prRef(pr)}`}
                            checked={ticked.has(pr.prKey)}
                            onChange={(e) =>
                              setTicked((t) => {
                                const next = new Set(t);
                                if (e.target.checked) next.add(pr.prKey);
                                else next.delete(pr.prKey);
                                return next;
                              })
                            }
                            data-prr="ai-confirm.reviewed.list.item.tick"
                          />
                          <span className="mono" style={{ fontSize: 12 }} data-prr="ai-confirm.reviewed.list.item.ref">{prRef(pr)}</span>
                          <span className="ttl" data-prr="ai-confirm.reviewed.list.item.title">{pr.title}</span>
                          <span className="spacer" style={{ flex: 1 }} data-prr="ai-confirm.reviewed.list.item.spacer" />
                          <span data-text="secondary" data-prr="ai-confirm.reviewed.list.item.action">Run again</span>
                        </label>
                      ))}
                    </div>
                  </div>
                )}

                <div className="facts" data-prr="ai-confirm.facts">
                  <div className="fact" data-ui="tile" data-prr="ai-confirm.facts.item">
                    <span data-text="secondary" style={{ fontSize: 12 }} data-prr="ai-confirm.facts.item.label">Uses today</span>
                    <b data-prr="ai-confirm.facts.item.value">
                      {runsToday === undefined ? "…" : `${runsToday} ${runsToday === 1 ? "run" : "runs"} today`}
                    </b>
                  </div>
                  <div className="fact" data-ui="tile" data-prr="ai-confirm.facts.item">
                    <span data-text="secondary" style={{ fontSize: 12 }} data-prr="ai-confirm.facts.item.label">Context</span>
                    <b data-prr="ai-confirm.facts.item.value">{checkoutFact}</b>
                  </div>
                </div>
                <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr="ai-confirm.notice">
                  The AI reads the diff and drafts findings. It never posts, approves or merges. You decide on every finding. Runs up to{" "}
                  {ai?.maxConcurrent ?? 2} at a time.
                </div>
                {errText && (
                  <div role="alert" style={{ fontSize: 12, padding: "6px 10px" }} data-ui="notice" data-tone="bad" data-prr="ai-confirm.error">
                    <b data-prr="ai-confirm.error.title">Could not start the review.</b>{" "}
                    <span data-prr="ai-confirm.error.message">{errText}</span>
                  </div>
                )}
              </div>
            )}

            <div className="df" data-ui="dialog-footer" data-prr="ai-confirm.footer">
              {problem && !result ? (
                <span role="alert" data-ui="warn-text" style={{ color: "var(--warn)", fontWeight: 600, fontSize: 12 }} data-prr="ai-confirm.footer.problem">
                  {problem}
                </span>
              ) : (
                <span data-text="secondary" style={{ fontSize: 12 }} data-prr="ai-confirm.footer.note">
                  {result ? "Jobs run in the background." : `Runs on your own ${ENGINE_LABEL[engine]} login.`}
                </span>
              )}
              <span className="spacer" style={{ flex: 1 }} data-prr="ai-confirm.footer.spacer" />
              {result ? (
                <>
                  <button
                    type="button"
                    className="btn"
                    data-ui="button"
                    onClick={() => {
                      onClose();
                      void navigate({ to: "/jobs" });
                    }}
                    data-prr="ai-confirm.footer.jobs"
                  >
                    Open AI jobs
                  </button>
                  <button type="button" className="btn primary" data-ui="button" data-variant="primary" onClick={onClose} data-prr="ai-confirm.footer.close">
                    Close <span className="kbd" data-ui="keycap" data-prr="ai-confirm.footer.close.key">Esc</span>
                  </button>
                </>
              ) : (
                <>
                  <button type="button" className="btn" data-ui="button" onClick={onClose} data-prr="ai-confirm.footer.cancel">
                    Cancel <span className="kbd" data-ui="keycap" data-prr="ai-confirm.footer.cancel.key">Esc</span>
                  </button>
                  <button
                    type="button"
                    className="btn primary"
                    data-ui="button"
                    data-variant="primary"
                    disabled={disabled}
                    title={problem ?? (newRuns === 0 ? "Tick Run again to review these PRs once more" : undefined)}
                    onClick={run}
                    data-prr="ai-confirm.footer.start"
                  >
                    Start AI review <span className="kbd" data-ui="keycap" data-prr="ai-confirm.footer.start.key">{displayKeys("$mod+Enter")}</span>
                  </button>
                </>
              )}
            </div>
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
