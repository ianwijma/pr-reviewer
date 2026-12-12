import type { ClusterDetail } from "../../generated/ClusterDetail";
import { samplingHint } from "./clusterModel";

export interface SamplePanelProps {
  detail: ClusterDetail;
  busy: boolean;
  /** Step the size by `delta` (buttons and `[` `]`). */
  onStep: (delta: number) => void;
  onUseSuggested: () => void;
  onRepick: () => void;
}

/** The sampling panel (bulk.html): my sample size, the suggestion and the re-pick. Size is mine (decision 173). */
export function SamplePanel({ detail, busy, onStep, onUseSuggested, onRepick }: SamplePanelProps) {
  const size = detail.sampleSize;
  const pool = detail.samplePool;
  const picked = detail.members.filter((m) => m.sampled).length;
  const atMin = (size ?? 0) <= 0;
  const atMax = (size ?? 0) >= pool;
  return (
    <div className="card sampling" data-ui="card" data-prr="bulk.detail.sampling">
      <div style={{ flex: "none" }} data-prr="bulk.detail.sampling.text">
        <b data-prr="bulk.detail.sampling.text.title">Sampling</b>
        <div data-text="secondary" style={{ fontSize: 12 }} data-prr="bulk.detail.sampling.text.hint">{samplingHint(detail)}</div>
      </div>
      <div className="stepper" role="group" aria-label="Sample size" data-ui="stepper" data-prr="bulk.detail.sampling.stepper">
        <button type="button" className="sb" aria-label="Smaller sample" disabled={busy || atMin} onClick={() => onStep(-1)} data-prr="bulk.detail.sampling.stepper.minus">−</button>
        <span className="sv" aria-live="polite" data-prr="bulk.detail.sampling.stepper.value">{size ?? "–"}</span>
        <button type="button" className="sb" aria-label="Larger sample" disabled={busy || atMax || pool === 0} onClick={() => onStep(1)} data-prr="bulk.detail.sampling.stepper.plus">+</button>
      </div>
      <span className="kbd" data-ui="keycap" data-prr="bulk.detail.sampling.key">[</span>
      <span className="kbd" data-ui="keycap" data-prr="bulk.detail.sampling.key">]</span>
      <span data-text="secondary" style={{ fontSize: 12 }} data-prr="bulk.detail.sampling.suggested">
        Suggested: {detail.suggestedSample} (10%, min 2){" "}
        {size !== detail.suggestedSample && pool > 0 && (
          <button type="button" className="linkbtn" data-ui="link" disabled={busy} onClick={onUseSuggested} data-prr="bulk.detail.sampling.suggested.action">
            Use suggested
          </button>
        )}
      </span>
      <span className="spacer" style={{ flex: 1 }} data-prr="bulk.detail.sampling.spacer" />
      <span data-text="secondary" style={{ fontSize: 12 }} data-prr="bulk.detail.sampling.picked">
        Picked: {picked === 0 ? "none" : detail.sampleForced > 0 ? `${picked} (${picked - detail.sampleForced} random, ${detail.sampleForced} sensitive)` : `${picked} random`}{" "}
        <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled={busy || picked === 0} onClick={onRepick} data-prr="bulk.detail.sampling.picked.repick">
          Re-pick ↻
        </button>
      </span>
    </div>
  );
}
