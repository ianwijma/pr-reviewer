import type { Draft } from "../../generated/Draft";
import type { FindingItem } from "../../generated/FindingItem";
import type { Verdict } from "../../generated/Verdict";
import { useFindings } from "../../api/ai";
import { DismissMenu } from "./DismissMenu";
import { DISMISS_REASONS, findingLocation, isLineFinding, OUTDATED_WARNING, SEVERITY_LABEL, SEVERITY_TONE, shortBody } from "./findingsModel";
import type { FindingActions, FindingPlace } from "./useFindingActions";

const reasonLabel = (f: FindingItem) => DISMISS_REASONS.find((r) => r.value === f.dismissReason)?.label ?? f.dismissReason ?? "";

/** The "not in diff", "outdated" and "file" marks of a finding (C6). */
export function FindingMarks({ f, prr }: { f: FindingItem; prr: string }) {
  return (
    <>
      {!f.inDiff && (
        <span className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${prr}.not-in-diff`}>not in diff</span>
      )}
      {f.outdated && (
        <span className="chip warn" data-ui="chip" data-tone="warn" title={OUTDATED_WARNING} data-prr={`${prr}.outdated`}>outdated</span>
      )}
      {!isLineFinding(f) && (
        <span className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${prr}.file`}>file</span>
      )}
    </>
  );
}

/** Verify pass mark: valid is "✓ verified", unsure is "unverified", not checked (or rejected) shows nothing. */
export function VerifiedMark({ verified, prr }: { verified?: Verdict; prr: string }) {
  if (verified === "valid") {
    return (
      <span data-text="secondary" style={{ fontSize: 11.5 }} title="The verify pass confirmed this finding" data-verified="valid" data-prr={prr}>
        ✓ verified
      </span>
    );
  }
  if (verified === "unsure") {
    return (
      <span data-text="secondary" style={{ fontSize: 11.5 }} title="The verify pass could not confirm this finding" data-verified="unsure" data-prr={prr}>
        unverified
      </span>
    );
  }
  if (verified === "invalid") {
    return (
      <span data-text="secondary" style={{ fontSize: 11.5 }} title="Rejected by the verify pass" data-verified="invalid" data-prr={prr}>
        rejected
      </span>
    );
  }
  return null;
}

/** The verify pass's evidence under the mark (decision 143): secondary text, 2 lines, full text in the title. */
export function VerifyNote({ note, prr }: { note?: string; prr: string }) {
  if (!note) return null;
  return (
    <div
      data-text="secondary"
      title={note}
      style={{
        fontSize: 11.5,
        display: "-webkit-box",
        WebkitLineClamp: 2,
        WebkitBoxOrient: "vertical",
        overflow: "hidden",
        overflowWrap: "anywhere",
      }}
      data-prr={prr}
    >
      {note}
    </div>
  );
}

/** The outdated warning before an accept (decision 118): the accept waits for "Accept anyway". */
function OutdatedConfirm({ f, a, prr }: { f: FindingItem; a: FindingActions; prr: string }) {
  return (
    <div className="warn-line" role="alert" data-ui="notice" data-tone="warn" data-prr={`${prr}.warning`}>
      <span data-prr={`${prr}.warning.text`}>{OUTDATED_WARNING}.</span>{" "}
      <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => a.confirmWarn(f)} data-prr={`${prr}.warning.confirm`}>
        Accept anyway
      </button>{" "}
      <button type="button" className="btn sm ghost" data-ui="button" data-variant="ghost" data-size="sm" onClick={a.cancelWarn} data-prr={`${prr}.warning.cancel`}>
        Cancel
      </button>
    </div>
  );
}

/** Accept, Edit, Dismiss, Reopen and Ask of one finding; the same buttons in the rail and in the diff. */
export function FindingButtons({
  f,
  a,
  place,
  prr,
  onAsk,
  acceptLabel = "Accept",
}: {
  f: FindingItem;
  a: FindingActions;
  place: FindingPlace;
  prr: string;
  onAsk?: (f: FindingItem) => void;
  acceptLabel?: string;
}) {
  const busy = a.busyId === f.id;
  const ask = onAsk && (
    <button type="button" className="btn sm ai" data-ui="button" data-variant="ai" data-size="sm" onClick={() => a.ask(f)} data-prr={`${prr}.ask`}>
      Ask <span className="kbd" data-ui="keycap" data-prr={`${prr}.ask.key`}>⇧.</span>
    </button>
  );
  if (f.status === "dismissed") {
    return (
      <>
        <span data-text="secondary" style={{ fontSize: 12 }} data-prr={`${prr}.dismissed`}>
          Dismissed{f.dismissReason ? ` · ${reasonLabel(f)}` : ""}
        </span>
        <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled={busy} onClick={() => a.reopen(f)} data-prr={`${prr}.reopen`}>
          Reopen
        </button>
        {ask}
      </>
    );
  }
  if (f.status === "accepted") {
    return (
      <>
        <span className="chip ok" data-ui="chip" data-tone="ok" data-prr={`${prr}.accepted`}>In draft</span>
        <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => a.edit(f)} data-prr={`${prr}.edit`}>
          Edit <span className="kbd" data-ui="keycap" data-prr={`${prr}.edit.key`}>e</span>
        </button>
        {ask}
      </>
    );
  }
  return (
    <>
      <button type="button" className="btn sm soft" data-ui="button" data-variant="soft" data-size="sm" disabled={busy} onClick={() => a.accept(f)} data-prr={`${prr}.accept`}>
        {acceptLabel} <span className="kbd" data-ui="keycap" data-prr={`${prr}.accept.key`}>⏎</span>
      </button>
      <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled={busy} onClick={() => a.edit(f)} data-prr={`${prr}.edit`}>
        Edit <span className="kbd" data-ui="keycap" data-prr={`${prr}.edit.key`}>e</span>
      </button>
      <DismissMenu
        prr={prr}
        disabled={busy}
        open={a.menu?.id === f.id && a.menu.place === place}
        onOpenChange={(o) => (o ? a.openMenu(f, place) : a.closeMenu())}
        onDismiss={(reason, note) => a.dismiss(f, reason, note)}
      />
      {ask}
    </>
  );
}

export interface FindingCardProps {
  f: FindingItem;
  actions: FindingActions;
  current: boolean;
  alt?: boolean;
  onSelect: (f: FindingItem) => void;
  onAsk?: (f: FindingItem) => void;
}

/** A finding in the rail (C6): severity, category, title, location, short body, confidence, marks, actions. */
export function FindingCard({ f, actions, current, alt, onSelect, onAsk }: FindingCardProps) {
  const prr = "review.findings.item";
  const tone = SEVERITY_TONE[f.severity];
  return (
    <div
      className={`fc ${tone}${current ? " cur" : ""}`}
      role="group"
      aria-label={`${SEVERITY_LABEL[f.severity]} finding: ${f.title}`}
      data-ui="tile"
      data-risk={tone}
      data-current={current ? "" : undefined}
      data-alt={alt ? "" : undefined}
      data-author="ai"
      data-finding-id={f.id}
      data-status={f.status}
      onClick={() => onSelect(f)}
      data-prr={prr}
    >
      <div className="fh" data-prr={`${prr}.header`}>
        <span className={`chip ${tone}`} data-ui="chip" data-tone={tone} data-prr={`${prr}.severity`}>{SEVERITY_LABEL[f.severity]}</span>
        <span className="chip" data-ui="chip" data-prr={`${prr}.category`}>{f.category}</span>
        <FindingMarks f={f} prr={prr} />
        <span className="spacer" style={{ flex: 1 }} data-prr={`${prr}.spacer`} />
        <VerifiedMark verified={f.verified} prr={`${prr}.verified`} />
      </div>
      <VerifyNote note={f.verifyNote} prr={`${prr}.verify-note`} />
      <div className="t" data-prr={`${prr}.title`}>{f.title}</div>
      <div className="mono" data-text="secondary" style={{ fontSize: 11.5, overflowWrap: "anywhere" }} data-prr={`${prr}.location`}>{findingLocation(f)}</div>
      <div className="why" data-text="secondary" data-prr={`${prr}.body`}>{shortBody(f.body)}</div>
      <div data-text="tertiary" style={{ fontSize: 11.5, marginTop: 2 }} data-prr={`${prr}.confidence`}>confidence {f.confidence.toFixed(2)}</div>
      {actions.warnId === f.id && <OutdatedConfirm f={f} a={actions} prr={prr} />}
      <div className="r" data-prr={`${prr}.actions`}>
        <FindingButtons f={f} a={actions} place="rail" prr={`${prr}.actions`} onAsk={onAsk} />
      </div>
    </div>
  );
}

/** The warning on a draft made from an outdated finding (DraftTray and the draft in the diff). */
export function DraftOutdatedNote({ prKey, draft, prr }: { prKey: string; draft: Draft; prr: string }) {
  const findings = useFindings(prKey, draft.origin === "ai" && draft.findingId != null).data;
  const f = Array.isArray(findings) ? findings.find((x) => String(x.id) === draft.findingId) : undefined;
  if (!f?.outdated) return null;
  return (
    <div className="warn-line" role="note" data-ui="notice" data-tone="warn" style={{ fontSize: 12, padding: "4px 8px" }} data-prr={prr}>
      {OUTDATED_WARNING}.
    </div>
  );
}

export { OutdatedConfirm };
