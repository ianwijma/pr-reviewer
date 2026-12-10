import type { FindingItem } from "../generated/FindingItem";
import { FindingButtons, FindingMarks, OutdatedConfirm, VerifiedMark, VerifyNote } from "../pages/review/FindingCard";
import { findingLocation, SEVERITY_LABEL, SEVERITY_TONE } from "../pages/review/findingsModel";
import { Markdown } from "../pages/review/Markdown";
import type { FindingActions } from "../pages/review/useFindingActions";

export interface FindingAnnotationProps {
  f: FindingItem;
  actions: FindingActions;
  current?: boolean;
  onAsk?: (f: FindingItem) => void;
  /** Where it sits: under its line, or at the top of its file (then the location is spelled out). */
  placement?: "line" | "top";
}

/**
 * An AI finding in the diff: the inline comment frame with the AI left accent and the "AI" tag (C6).
 * The library mounts annotation nodes only for rows near the viewport, so a PR with many findings
 * renders only the visible ones; DiffView passes this as a ready element and never walks the list itself.
 */
export function FindingAnnotation({ f, actions, current, onAsk, placement = "line" }: FindingAnnotationProps) {
  const prr = "review.viewer.ai-comment";
  const tone = SEVERITY_TONE[f.severity];
  return (
    <div
      className="inl ai"
      role="group"
      aria-label="AI finding"
      data-ui="inline-comment"
      data-tone="ai"
      data-author="ai"
      data-finding-id={f.id}
      data-status={f.status}
      data-current={current ? "" : undefined}
      data-placement={placement}
      data-prr={prr}
    >
      <div className="h" data-prr={`${prr}.header`}>
        <span className="chip ai" data-ui="chip" data-tone="ai" data-prr={`${prr}.badge`}>AI</span>
        <span className={`chip ${tone}`} data-ui="chip" data-tone={tone} data-prr={`${prr}.severity`}>{SEVERITY_LABEL[f.severity]}</span>
        <FindingMarks f={f} prr={prr} />
        <b data-prr={`${prr}.title`}>{f.title}</b>
        <span className="spacer" style={{ flex: 1 }} data-prr={`${prr}.spacer`} />
        <span data-text="secondary" style={{ fontSize: 11.5 }} data-prr={`${prr}.confidence`}>confidence {f.confidence.toFixed(2)}</span>
        <VerifiedMark verified={f.verified} prr={`${prr}.verified`} />
      </div>
      <div className="b" data-prr={`${prr}.body`}>
        <VerifyNote note={f.verifyNote} prr={`${prr}.verify-note`} />
        {placement === "top" && (
          <div className="mono" data-text="secondary" style={{ fontSize: 11.5 }} data-prr={`${prr}.location`}>{findingLocation(f)}</div>
        )}
        <div className="md" data-prr={`${prr}.markdown`}>
          <Markdown text={f.body} prr={`${prr}.markdown`} />
        </div>
        {f.evidence && (
          <div className="quote mono" data-ui="quote" data-prr={`${prr}.body.quote`}>{f.evidence}</div>
        )}
      </div>
      {actions.warnId === f.id && <OutdatedConfirm f={f} a={actions} prr={prr} />}
      <div className="f" data-ui="inline-comment-footer" data-prr={`${prr}.footer`}>
        <FindingButtons f={f} a={actions} place="diff" prr={`${prr}.footer`} onAsk={onAsk} acceptLabel="Accept to draft" />
        {actions.error && actions.busyId == null && current && (
          <span role="alert" data-tone="bad" style={{ fontSize: 12 }} data-prr={`${prr}.error`}>{actions.error}</span>
        )}
      </div>
    </div>
  );
}
