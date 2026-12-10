import { useEffect, useState } from "react";
import type { DismissReason } from "../../generated/DismissReason";
import { DISMISS_REASONS } from "./findingsModel";

export interface DismissMenuProps {
  /** Hook prefix of the place it sits in (rail card or inline finding). */
  prr: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onDismiss: (reason: DismissReason, note?: string) => void;
  disabled?: boolean;
}

/** "Dismiss ▾" with the six reasons of decision 115. "Other" asks for a note first. */
export function DismissMenu({ prr, open, onOpenChange, onDismiss, disabled }: DismissMenuProps) {
  const [other, setOther] = useState(false);
  const [note, setNote] = useState("");
  useEffect(() => {
    if (!open) {
      setOther(false);
      setNote("");
    }
  }, [open]);

  const submitOther = () => {
    const n = note.trim();
    if (n) onDismiss("other", n);
  };

  return (
    <span className="fmenu" data-prr={`${prr}.dismiss`}>
      <button
        type="button"
        className="btn sm"
        data-ui="button"
        data-size="sm"
        aria-haspopup="menu"
        aria-expanded={open}
        disabled={disabled}
        onClick={() => onOpenChange(!open)}
        data-prr={`${prr}.dismiss.button`}
      >
        Dismiss ▾ <span className="kbd" data-ui="keycap" data-prr={`${prr}.dismiss.button.key`}>d</span>
      </button>
      {open && (
        <div
          className="pop"
          role="menu"
          aria-label="Dismiss reason"
          data-surface="panel"
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.stopPropagation();
              onOpenChange(false);
            }
          }}
          data-prr={`${prr}.dismiss.menu`}
        >
          {DISMISS_REASONS.map((r) =>
            r.value === "other" ? (
              <button
                key={r.value}
                type="button"
                role="menuitem"
                className="btn sm ghost"
                data-ui="button"
                data-variant="ghost"
                data-size="sm"
                aria-expanded={other}
                onClick={() => setOther(true)}
                data-prr={`${prr}.dismiss.menu.reason`}
              >
                {r.label}
              </button>
            ) : (
              <button
                key={r.value}
                type="button"
                role="menuitem"
                className="btn sm ghost"
                data-ui="button"
                data-variant="ghost"
                data-size="sm"
                onClick={() => onDismiss(r.value)}
                data-prr={`${prr}.dismiss.menu.reason`}
              >
                {r.label}
              </button>
            ),
          )}
          {other && (
            <div data-prr={`${prr}.dismiss.menu.other`}>
              <textarea
                autoFocus
                aria-label="Why dismiss this finding"
                placeholder="A short note (required)"
                value={note}
                onChange={(e) => setNote(e.target.value)}
                onKeyDown={(e) => {
                  if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
                    e.preventDefault();
                    submitOther();
                  }
                }}
                data-ui="field"
                data-prr={`${prr}.dismiss.menu.other.note`}
              />
              <button
                type="button"
                className="btn sm primary"
                data-ui="button"
                data-variant="primary"
                data-size="sm"
                disabled={!note.trim()}
                onClick={submitOther}
                data-prr={`${prr}.dismiss.menu.other.confirm`}
              >
                Dismiss
              </button>
            </div>
          )}
        </div>
      )}
    </span>
  );
}
