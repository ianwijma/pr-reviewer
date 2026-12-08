import type { UiStore } from "./ui";

export type ShortcutScope = "global" | "inbox" | "palette" | "overlay";

/** What a global shortcut can do. Pages add their own handlers through useKeyHandlers. */
export interface KeyContext {
  navigate: (to: string) => void;
  sync: () => void;
  cycleMode: () => void;
  focusSearch: () => boolean;
  ui: UiStore;
}

export interface Shortcut {
  id: string;
  /** tinykeys syntax: `g i` (chord), `Shift+T`, `$mod+K`, `?`. */
  keys: string;
  label: string;
  scope: ShortcutScope;
  /** Heading in the overlay and in Settings > Keyboard. */
  group: string;
  /** Listed as "later": never bound, does nothing in M1. */
  later?: boolean;
  /** Fires even while typing in a field (only Esc and Mod+K). */
  allowTyping?: boolean;
  /** Stays active while an overlay owns the scope (only Esc and Mod+K). */
  inOverlay?: boolean;
  run?: (ctx: KeyContext) => void;
}

const nav = (id: string, keys: string, label: string, to: string): Shortcut => ({
  id,
  keys,
  label,
  scope: "global",
  group: "Global",
  run: (ctx) => ctx.navigate(to),
});

export const GLOBAL_GROUP = "Global";
export const INBOX_GROUP = "Inbox";

const sections = [
  "Review requested",
  "Changes since my review",
  "Mine",
  "Watched",
  "Done",
  "Snoozed",
];

/** The single list behind the overlay, the palette hints and Settings > Keyboard. */
export const shortcuts: ReadonlyArray<Shortcut> = [
  { id: "help.open", keys: "?", label: "Show keyboard shortcuts", scope: "global", group: GLOBAL_GROUP, run: (c) => c.ui.toggleShortcuts() },
  { id: "palette.open", keys: "$mod+K", label: "Open command palette", scope: "global", group: GLOBAL_GROUP, allowTyping: true, inOverlay: true, run: (c) => c.ui.togglePalette() },
  { id: "search.focus", keys: "/", label: "Search", scope: "global", group: GLOBAL_GROUP, run: (c) => void c.focusSearch() },
  nav("nav.inbox", "g i", "Go to Inbox", "/inbox"),
  nav("nav.bulk", "g b", "Go to Bulk", "/bulk"),
  nav("nav.jobs", "g j", "Go to AI jobs", "/jobs"),
  nav("nav.metrics", "g m", "Go to Metrics", "/metrics"),
  nav("nav.audit", "g l", "Go to Audit log", "/audit"),
  nav("nav.settings", "g s", "Go to Settings", "/settings/accounts"),
  { id: "sync.refresh", keys: "g r", label: "Refresh now", scope: "global", group: GLOBAL_GROUP, run: (c) => c.sync() },
  { id: "theme.cycle", keys: "Shift+T", label: "Cycle light / dark / system", scope: "global", group: GLOBAL_GROUP, run: (c) => c.cycleMode() },
  { id: "overlay.close", keys: "Escape", label: "Close overlay or go back", scope: "global", group: GLOBAL_GROUP, allowTyping: true, inOverlay: true, run: (c) => c.ui.closeTop() },

  // Inbox: definitions only; the inbox page supplies the handlers (useKeyHandlers).
  { id: "inbox.next", keys: "j", label: "Next PR", scope: "inbox", group: INBOX_GROUP },
  { id: "inbox.prev", keys: "k", label: "Previous PR", scope: "inbox", group: INBOX_GROUP },
  { id: "inbox.done", keys: "e", label: "Mark done / undone", scope: "inbox", group: INBOX_GROUP },
  { id: "inbox.snooze", keys: "s", label: "Snooze", scope: "inbox", group: INBOX_GROUP },
  { id: "inbox.filters", keys: "f", label: "Open on GitHub", scope: "inbox", group: INBOX_GROUP },
  ...sections.map<Shortcut>((name, i) => ({
    id: `inbox.section.${i + 1}`,
    keys: String(i + 1),
    label: `Section: ${name}`,
    scope: "inbox",
    group: INBOX_GROUP,
  })),

  // Later keys: listed as "later", never bound (decision 73: Enter and o do nothing).
  ...(
    [
      ["inbox.select", "x", "Select PR"],
      ["inbox.select-range", "Space", "Select and move down"],
      ["inbox.ai-review", "Shift+I", "Start AI review"],
      ["inbox.approve", "Shift+A", "Approve"],
      ["inbox.request-changes", "Shift+R", "Request changes"],
      ["inbox.merge", "Shift+M", "Merge"],
      ["inbox.comment", "c", "Comment"],
      ["inbox.label", "l", "Label"],
      ["inbox.pin", "p", "Pin"],
      ["inbox.open", "Enter", "Open PR"],
      ["inbox.open-alt", "o", "Open PR"],
    ] as const
  ).map<Shortcut>(([id, keys, label]) => ({ id, keys, label, scope: "inbox", group: INBOX_GROUP, later: true })),
];

const isMac = () => typeof navigator !== "undefined" && /Mac|iPod|iPhone|iPad/.test(navigator.platform);

/** `$mod+K` becomes the cap text: `⌘K` on macOS, `Ctrl K` elsewhere; `Shift+T` becomes `⇧T`. */
export function displayKeys(keys: string): string {
  return keys
    .split(" ")
    .map((press) =>
      press
        .replace(/^\$mod\+/, isMac() ? "⌘" : "Ctrl ")
        .replace(/Shift\+/, "⇧")
        .replace("Escape", "Esc"),
    )
    .join(" ");
}

export function shortcutsByGroup(list: ReadonlyArray<Shortcut> = shortcuts): Array<{ group: string; items: Shortcut[] }> {
  const out: Array<{ group: string; items: Shortcut[] }> = [];
  for (const s of list) {
    let g = out.find((x) => x.group === s.group);
    if (!g) out.push((g = { group: s.group, items: [] }));
    g.items.push(s);
  }
  return out;
}

export function shortcutById(id: string): Shortcut | undefined {
  return shortcuts.find((s) => s.id === id);
}
