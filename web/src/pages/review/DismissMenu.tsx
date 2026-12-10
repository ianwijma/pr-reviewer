import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { DismissReason } from "../../generated/DismissReason";
import { DISMISS_REASONS } from "./findingsModel";

const EDGE = 8;

/**
 * Where a popup of `pop` size goes under (or, when it does not fit, above) the `anchor` rect, kept
 * fully inside a `vw` x `vh` viewport. Pure, so the flip and clamp are unit-tested.
 */
export function placePopup(
  anchor: { left: number; top: number; bottom: number },
  pop: { width: number; height: number },
  vw: number,
  vh: number,
): { left: number; top: number } {
  const left = Math.max(EDGE, Math.min(anchor.left, vw - pop.width - EDGE));
  let top = anchor.bottom + 2;
  if (top + pop.height > vh - EDGE) top = anchor.top - pop.height - 2;
  top = Math.max(EDGE, Math.min(top, vh - pop.height - EDGE));
  return { left, top };
}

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

  // The menu is fixed to the viewport and rendered inside the screen root, so the findings rail's scroll
  // box cannot clip it; it flips above the button and slides left when it would leave the window.
  const button = useRef<HTMLButtonElement>(null);
  const pop = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState<{ left: number; top: number } | null>(null);
  useLayoutEffect(() => {
    if (!open) {
      setAt(null);
      return;
    }
    const place = () => {
      const b = button.current?.getBoundingClientRect();
      const p = pop.current?.getBoundingClientRect();
      if (b && p) setAt(placePopup(b, p, window.innerWidth, window.innerHeight));
    };
    place();
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [open, other]);
  const root = button.current?.closest("[data-screen]") ?? document.body;

  return (
    <span className="fmenu" data-prr={`${prr}.dismiss`}>
      <button
        ref={button}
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
      {open &&
        createPortal(
        <div
          ref={pop}
          className="pop fpop"
          style={at ? { left: at.left, top: at.top } : { left: 0, top: 0, visibility: "hidden" }}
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
        </div>,
          root,
        )}
    </span>
  );
}
