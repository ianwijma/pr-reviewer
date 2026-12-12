import * as Tooltip from "@radix-ui/react-tooltip";
import type { ReactElement } from "react";
import type { AuthorChipKind } from "./authorChips";

/** Name and one-line meaning of each chip, plus its icon (one outline path, 24 x 24). The name is the tooltip and the accessible label. */
const CHIPS: Record<AuthorChipKind, { label: string; hint: string; tone: "outline" | "ai"; path: string }> = {
  bot: {
    label: "Bot",
    hint: "Opened by an automated account",
    tone: "outline",
    // Robot head: antenna, face, two eyes.
    path: "M12 8V4M4 11a3 3 0 0 1 3-3h10a3 3 0 0 1 3 3v6a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3zM9 14v.01M15 14v.01",
  },
  external: {
    label: "External contributor",
    hint: "Author is not a member of this repo",
    tone: "outline",
    // Person with a plus: someone from outside who joins in.
    path: "M6 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M2.5 20a7.5 7.5 0 0 1 15 0M19 8v6M16 11h6",
  },
  ai: {
    label: "AI-assisted (detected)",
    hint: "Guessed from the author name, not confirmed",
    tone: "ai",
    // Sparkles.
    path: "M10 3l1.9 5.1L17 10l-5.1 1.9L10 17l-1.9-5.1L3 10l5.1-1.9zM19 15l.8 2.2L22 18l-2.2.8L19 21l-.8-2.2L16 18l2.2-.8z",
  },
};

function Icon({ kind, prr }: { kind: AuthorChipKind; prr: string }) {
  return (
    <svg
      width="12"
      height="12"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.2"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
      data-prr={`${prr}.icon`}
    >
      <path d={CHIPS[kind].path} data-prr={`${prr}.icon.shape`} />
    </svg>
  );
}

/**
 * One author chip (decision 208). `icon`: the inbox row, an icon whose name shows in a tooltip on hover and keyboard
 * focus. `full`: the review header, the same icon plus the full text. The same icon stands for the chip everywhere.
 * `prr` is the hook of the chip; the tooltip is `${prr}.tooltip`.
 */
export function AuthorChip({ kind, variant, prr }: { kind: AuthorChipKind; variant: "icon" | "full"; prr: string }) {
  const c = CHIPS[kind];
  if (variant === "full") {
    return (
      <span className={`chip ${c.tone}`} data-ui="chip" data-tone={c.tone} data-chip-kind={kind} title={c.hint} data-prr={prr}>
        <Icon kind={kind} prr={prr} />
        <span data-prr={`${prr}.text`}>{c.label}</span>
      </span>
    );
  }
  // No tab stop: the chip sits inside a listbox row, which is one stop. Its aria-label is part of the row's accessible name.
  return (
    <Tip label={c.label} prr={prr}>
      <span className={`chip ${c.tone} icon`} data-ui="chip" data-tone={c.tone} data-chip-kind={kind} role="img" aria-label={c.label} data-prr={prr}>
        <Icon kind={kind} prr={prr} />
      </span>
    </Tip>
  );
}

/** Hover tooltip (Radix) around one element. The tooltip hook is `${prr}.tooltip`. */
export function Tip({ label, prr, children }: { label: string; prr: string; children: ReactElement }) {
  return (
    <Tooltip.Provider delayDuration={200} skipDelayDuration={100}>
      <Tooltip.Root>
        <Tooltip.Trigger asChild>{children}</Tooltip.Trigger>
        <Tooltip.Portal>
          <Tooltip.Content side="top" sideOffset={6} className="z-50 px-2 py-1 text-xs" data-ui="card" data-surface="raised" data-prr={`${prr}.tooltip`}>
            {label}
          </Tooltip.Content>
        </Tooltip.Portal>
      </Tooltip.Root>
    </Tooltip.Provider>
  );
}
