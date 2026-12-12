import * as Dialog from "@radix-ui/react-dialog";
import { useState } from "react";
import { ENGINE_LABEL, ENGINES, engineProblem, useAiEngineChoice } from "../../api/aiChoice";
import { ApiError } from "../../api/client";
import { useSummarizeCluster } from "../../api/clusters";
import { EngineSegmented } from "../../components/AiEngineParts";
import type { EngineId } from "../../generated/EngineId";
import { useScope } from "../../keys/KeysProvider";
import { displayKeys } from "../../keys/registry";
import "../ai/ai.css";

export interface SummarizeConfirmProps {
  clusterId: number;
  title: string;
  members: number;
  onClose: () => void;
}

/**
 * The AI confirm (ai-confirm.html, decision 27) before a cluster summary. One run, user-started,
 * on the saved engine and model (decision 15); a pick here is remembered when the run starts.
 */
export function SummarizeConfirm({ clusterId, title, members, onClose }: SummarizeConfirmProps) {
  useScope("overlay");
  const choice = useAiEngineChoice();
  const start = useSummarizeCluster(clusterId);
  const [pickedEngine, setPickedEngine] = useState<EngineId | undefined>(undefined);
  const [pickedModels, setPickedModels] = useState<Partial<Record<EngineId, string | null>>>({});

  const engine = pickedEngine ?? choice.engine;
  const model: string | null = engine in pickedModels ? (pickedModels[engine] ?? null) : (choice.modelFor(engine) ?? null);
  const problem = engineProblem(choice.statusFor(engine));
  const options = choice.optionsFor(engine);
  const known = model === null || options.some((o) => o.value === model);
  const disabled = start.isPending || !!problem;

  const run = () => {
    if (disabled) return;
    // The route reads the saved choice, so save the pick first, then start.
    choice.remember(engine, model);
    start.mutate(undefined, { onSuccess: onClose });
  };
  const cycle = () => setPickedEngine(ENGINES[(ENGINES.indexOf(engine) + 1) % ENGINES.length] ?? engine);
  const onKeyDown = (e: React.KeyboardEvent) => {
    if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
      e.preventDefault();
      run();
    } else if (e.altKey && e.key.toLowerCase() === "e") {
      e.preventDefault();
      cycle();
    }
  };
  const err = start.error instanceof ApiError || start.error instanceof Error ? start.error.message : null;

  return (
    <Dialog.Root open onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="scrim aiscrim" data-ui="scrim" data-prr="ai-confirm.scrim" />
        <div className="stage aistage" data-prr="ai-confirm.stage">
          <Dialog.Content className="modal dlg aidlg" data-ui="dialog" aria-describedby={undefined} onKeyDown={onKeyDown} data-prr="ai-confirm.dialog">
            <Dialog.Title className="sr-only" data-prr="ai-confirm.title">Summarize cluster with AI</Dialog.Title>
            <div className="dh" data-ui="dialog-header" data-prr="ai-confirm.header">
              <span className="chip ai" data-ui="chip" data-tone="ai" data-prr="ai-confirm.header.badge">AI</span>
              <h2 data-prr="ai-confirm.header.title">Summarize this cluster with AI?</h2>
              <span className="spacer" style={{ flex: 1 }} data-prr="ai-confirm.header.spacer" />
              <span className="chip" data-ui="chip" data-prr="ai-confirm.header.count">1 run</span>
            </div>
            <div className="db" data-prr="ai-confirm.body">
              <div data-prr="ai-confirm.engine">
                <div className="lbl" data-prr="ai-confirm.engine.label">Engine (your last choice is remembered)</div>
                <div className="engrow" data-prr="ai-confirm.engine.row">
                  <EngineSegmented value={engine} onChange={setPickedEngine} prr="ai-confirm.engine.options" />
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
              <div data-prr="ai-confirm.cluster">
                <div className="lbl" data-prr="ai-confirm.cluster.label">Cluster</div>
                <div data-prr="ai-confirm.cluster.text">
                  <b data-prr="ai-confirm.cluster.text.title">{title}</b>
                  <div data-text="secondary" style={{ fontSize: 12 }} data-prr="ai-confirm.cluster.text.note">
                    {members} PRs. The AI reads the representative&apos;s diff and the equivalence results. Its text is shown in the pattern box only and is never posted.
                  </div>
                </div>
              </div>
              {err && (
                <div role="alert" data-ui="notice" data-tone="bad" data-prr="ai-confirm.cluster.error">{err}</div>
              )}
            </div>
            <div className="df" data-ui="dialog-footer" data-prr="ai-confirm.footer">
              {problem ? (
                <span role="alert" data-ui="warn-text" style={{ color: "var(--warn)", fontWeight: 600, fontSize: 12 }} data-prr="ai-confirm.footer.problem">{problem}</span>
              ) : (
                <span data-text="secondary" style={{ fontSize: 12 }} data-prr="ai-confirm.footer.note">Runs on your own {ENGINE_LABEL[engine]} login.</span>
              )}
              <span className="spacer" style={{ flex: 1 }} data-prr="ai-confirm.footer.spacer" />
              <button type="button" className="btn" data-ui="button" onClick={onClose} data-prr="ai-confirm.footer.cancel">
                Cancel <span className="kbd" data-ui="keycap" data-prr="ai-confirm.footer.cancel.key">Esc</span>
              </button>
              <button type="button" className="btn primary" data-ui="button" data-variant="primary" disabled={disabled} onClick={run} data-prr="ai-confirm.footer.start">
                Summarize <span className="kbd" data-ui="keycap" data-prr="ai-confirm.footer.start.key">{displayKeys("$mod+Enter")}</span>
              </button>
            </div>
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
