import type { UiStore } from "./ui";

export type ShortcutScope = "global" | "inbox" | "review" | "audit" | "metrics" | "jobs" | "bulk" | "palette" | "overlay";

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
export const REVIEW_GROUP = "PR review";
export const AUDIT_GROUP = "Audit log";
export const METRICS_GROUP = "Metrics";
export const TAGS_GROUP = "Tag popover";
export const JOBS_GROUP = "AI jobs";
export const BULK_GROUP = "Bulk";
export const AI_CONFIRM_GROUP = "Start AI review";

const sections = [
  "Review requested",
  "Changes since my review",
  "Mine",
  "Watched",
  "People",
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
  { id: "inbox.watch-author", keys: "w", label: "Watch the author (add to a people group)", scope: "inbox", group: INBOX_GROUP },
  { id: "inbox.filters", keys: "f", label: "Open on GitHub", scope: "inbox", group: INBOX_GROUP },
  // Local tags (M4, decision 101): `l` opens the tag popover on the current row (or the selection).
  { id: "inbox.tag", keys: "l", label: "Tag the PR (local tags)", scope: "inbox", group: INBOX_GROUP },
  ...sections.map<Shortcut>((name, i) => ({
    id: `inbox.section.${i + 1}`,
    keys: String(i + 1),
    label: `Section: ${name}`,
    scope: "inbox",
    group: INBOX_GROUP,
  })),

  // Enter and o open the review screen (M2, B1; the inbox page supplies the handlers).
  { id: "inbox.open", keys: "Enter", label: "Open PR", scope: "inbox", group: INBOX_GROUP },
  { id: "inbox.open-alt", keys: "o", label: "Open PR", scope: "inbox", group: INBOX_GROUP },
  // AI review (M5, C3): `Shift+I` opens the confirm for the selection, or the whole list when nothing is selected.
  { id: "inbox.ai-review", keys: "Shift+I", label: "Start AI review (selection or whole list)", scope: "inbox", group: INBOX_GROUP },

  // Next reviewable (M6, plan 3.2): `Space` opens the first PR in the list that is not reviewed and not a draft.
  { id: "inbox.next-reviewable", keys: "Space", label: "Open next reviewable PR", scope: "inbox", group: INBOX_GROUP },

  // Bulk (M7, spec A1 and A4): `x` ticks the current row, `c` opens the row's first cluster.
  { id: "inbox.select", keys: "x", label: "Select PR", scope: "inbox", group: INBOX_GROUP },
  { id: "inbox.cluster", keys: "c", label: "Open the PR's cluster", scope: "inbox", group: INBOX_GROUP },
  { id: "inbox.cluster-review", keys: "Shift+G", label: "Review the PR's cluster as a group", scope: "inbox", group: INBOX_GROUP },

  // Later keys: listed as "later", never bound.
  ...(
    [
      ["inbox.approve", "Shift+A", "Approve"],
      ["inbox.request-changes", "Shift+R", "Request changes"],
      ["inbox.merge", "Shift+M", "Merge"],
      ["inbox.pin", "p", "Pin"],
    ] as const
  ).map<Shortcut>(([id, keys, label]) => ({ id, keys, label, scope: "inbox", group: INBOX_GROUP, later: true })),

  // Tag popover (M4, decision 106): `→` on a tag row opens Rename / Delete for that tag on all PRs. The popover
  // handles the key itself (it only acts at the end of the text box), so this entry is listed, never bound.
  { id: "tags.actions", keys: "ArrowRight", label: "Tag popover: actions for the tag (rename, delete)", scope: "overlay", group: TAGS_GROUP },

  // Audit log (M3): the page supplies the handlers. `/` focuses the action filter through the
  // page's own handler for `search.focus`.
  { id: "audit.next", keys: "j", label: "Next entry", scope: "audit", group: AUDIT_GROUP },
  { id: "audit.prev", keys: "k", label: "Previous entry", scope: "audit", group: AUDIT_GROUP },
  { id: "audit.open", keys: "Enter", label: "Open PR", scope: "audit", group: AUDIT_GROUP },

  // Metrics (M9): the page supplies the handlers; `[` picks the shorter period, `]` the longer one.
  { id: "metrics.prev", keys: "[", label: "Previous period (7 / 30 / 90 days)", scope: "metrics", group: METRICS_GROUP },
  { id: "metrics.next", keys: "]", label: "Next period (7 / 30 / 90 days)", scope: "metrics", group: METRICS_GROUP },

  // AI jobs panel (M5, C12): the page supplies the handlers.
  { id: "jobs.next", keys: "j", label: "Next job", scope: "jobs", group: JOBS_GROUP },
  { id: "jobs.prev", keys: "k", label: "Previous job", scope: "jobs", group: JOBS_GROUP },
  { id: "jobs.open", keys: "Enter", label: "Open job details", scope: "jobs", group: JOBS_GROUP },
  { id: "jobs.cancel", keys: "Shift+Backspace", label: "Cancel job", scope: "jobs", group: JOBS_GROUP },
  { id: "jobs.pause", keys: "Shift+P", label: "Pause / resume queue", scope: "jobs", group: JOBS_GROUP },

  // Bulk (M7, spec A1): the cluster detail listens for these itself (ClusterDetail), no scope is pushed;
  // they are listed for the overview and Settings > Keyboard.
  { id: "bulk.next", keys: "j", label: "Next member", scope: "bulk", group: BULK_GROUP },
  { id: "bulk.prev", keys: "k", label: "Previous member", scope: "bulk", group: BULK_GROUP },
  { id: "bulk.open", keys: "Enter", label: "Open member", scope: "bulk", group: BULK_GROUP },
  { id: "bulk.select", keys: "x", label: "Select member", scope: "bulk", group: BULK_GROUP },
  { id: "bulk.open-rep", keys: "o", label: "Open representative", scope: "bulk", group: BULK_GROUP },
  { id: "bulk.sample-down", keys: "[", label: "Smaller sample", scope: "bulk", group: BULK_GROUP },
  { id: "bulk.sample-up", keys: "]", label: "Larger sample", scope: "bulk", group: BULK_GROUP },
  { id: "bulk.approve", keys: "Shift+A", label: "Approve eligible…", scope: "bulk", group: BULK_GROUP },
  { id: "bulk.request-changes", keys: "Shift+R", label: "Request changes…", scope: "bulk", group: BULK_GROUP },
  { id: "bulk.comment", keys: "Shift+C", label: "Comment…", scope: "bulk", group: BULK_GROUP },
  { id: "bulk.done", keys: "e", label: "Mark done", scope: "bulk", group: BULK_GROUP },
  { id: "bulk.remove", keys: "Delete", label: "Remove from cluster", scope: "bulk", group: BULK_GROUP },

  // AI confirm (M5, C3): the dialog handles its own keys, these are listed for the overview.
  { id: "ai-confirm.engine", keys: "Alt+E", label: "Switch AI engine", scope: "overlay", group: AI_CONFIRM_GROUP },
  { id: "ai-confirm.start", keys: "$mod+Enter", label: "Start the AI review", scope: "overlay", group: AI_CONFIRM_GROUP },

  // PR review (M2, B19): definitions only; the review page supplies the handlers (useKeyHandlers).
  { id: "review.hunk-next", keys: "j", label: "Next hunk", scope: "review", group: REVIEW_GROUP },
  { id: "review.hunk-prev", keys: "k", label: "Previous hunk", scope: "review", group: REVIEW_GROUP },
  { id: "review.file-next", keys: "Shift+J", label: "Next file", scope: "review", group: REVIEW_GROUP },
  { id: "review.file-prev", keys: "Shift+K", label: "Previous file", scope: "review", group: REVIEW_GROUP },
  { id: "review.back", keys: "b", label: "Back to inbox", scope: "review", group: REVIEW_GROUP },
  ...(["Overview", "Files", "Conversation", "Checks", "Tasks (Bitbucket)"] as const).map<Shortcut>((name, i) => ({
    id: `review.tab.${i + 1}`,
    keys: String(i + 1),
    label: `Tab: ${name}`,
    scope: "review",
    group: REVIEW_GROUP,
  })),
  // Tasks (M4, decision 105; Bitbucket only). The chord comes before `t` (filter files), as `g c` does before `c`.
  { id: "review.task-new", keys: "g t", label: "New task (on the focused comment, Bitbucket)", scope: "review", group: REVIEW_GROUP },
  // Local tags (M4, decision 101): `l` works on every tab; the popover is the same as in the inbox.
  { id: "review.tag", keys: "l", label: "Tag the PR (local tags)", scope: "review", group: REVIEW_GROUP },
  { id: "review.viewed", keys: "v", label: "Mark file viewed, jump to next unviewed", scope: "review", group: REVIEW_GROUP },
  { id: "review.interdiff", keys: "i", label: "Toggle since my review / all", scope: "review", group: REVIEW_GROUP },
  { id: "review.layout", keys: "u", label: "Toggle split / unified", scope: "review", group: REVIEW_GROUP },
  { id: "review.whitespace", keys: "w", label: "Toggle whitespace", scope: "review", group: REVIEW_GROUP },
  { id: "review.noise", keys: "h", label: "Toggle hidden noise", scope: "review", group: REVIEW_GROUP },
  { id: "review.filter", keys: "t", label: "Filter files (type to filter)", scope: "review", group: REVIEW_GROUP },
  { id: "review.github", keys: "f", label: "Open on GitHub", scope: "review", group: REVIEW_GROUP },
  // Comments (M3). The review page supplies the handlers; `$mod+Enter` is handled by the text box itself.
  // The chord comes first: tinykeys fires the first match, so `g c` must be tried before `c`.
  { id: "review.comment-pr", keys: "g c", label: "Comment on the PR", scope: "review", group: REVIEW_GROUP },
  { id: "review.comment", keys: "c", label: "Comment on current line", scope: "review", group: REVIEW_GROUP },
  { id: "review.comment-file", keys: "Shift+C", label: "Comment on whole file", scope: "review", group: REVIEW_GROUP },
  { id: "review.suggest", keys: "s", label: "Suggested change on selection", scope: "review", group: REVIEW_GROUP },
  { id: "review.edit", keys: "e", label: "Edit draft, AI finding or task (on the Tasks tab)", scope: "review", group: REVIEW_GROUP },
  { id: "review.reply", keys: "r", label: "Reply on focused thread", scope: "review", group: REVIEW_GROUP },
  { id: "review.resolve", keys: "Shift+X", label: "Resolve / unresolve thread (or task, on the Tasks tab)", scope: "review", group: REVIEW_GROUP },
  { id: "review.send", keys: "$mod+Enter", label: "Send / save in any text box", scope: "review", group: REVIEW_GROUP },
  // Submit, approve, request changes and merge open their dialogs (M3).
  { id: "review.submit", keys: "Shift+S", label: "Submit review", scope: "review", group: REVIEW_GROUP },
  { id: "review.approve", keys: "Shift+A", label: "Approve", scope: "review", group: REVIEW_GROUP },
  { id: "review.request-changes", keys: "Shift+R", label: "Request changes", scope: "review", group: REVIEW_GROUP },
  { id: "review.merge", keys: "Shift+M", label: "Merge", scope: "review", group: REVIEW_GROUP },
  // AI review (M5, C3): opens the confirm for this PR.
  { id: "review.ai-review", keys: "Shift+I", label: "Start AI review", scope: "review", group: REVIEW_GROUP },
  // AI chat (M5, C11). The chat provider supplies the handlers; `Shift+.` is bound by key code (KeysProvider).
  { id: "review.chat", keys: ".", label: "Open / close chat drawer", scope: "review", group: REVIEW_GROUP },
  { id: "review.ask", keys: "Shift+.", label: "Ask about selection (or the current finding)", scope: "review", group: REVIEW_GROUP },
  // The chat drawer handles its own keys (Esc closes, Ctrl+Enter sends); Alt+E is listed here for the overview.
  { id: "chat.engine", keys: "Alt+E", label: "Switch engine in the chat drawer", scope: "overlay", group: REVIEW_GROUP },
  // AI findings (M5, C6): the review page supplies the handlers; `e` (edit) also edits the current finding.
  { id: "review.finding-next", keys: "]", label: "Next AI finding", scope: "review", group: REVIEW_GROUP },
  { id: "review.finding-prev", keys: "[", label: "Previous AI finding", scope: "review", group: REVIEW_GROUP },
  { id: "review.accept", keys: "Enter", label: "Accept finding to draft", scope: "review", group: REVIEW_GROUP },
  { id: "review.dismiss", keys: "d", label: "Dismiss finding (choose a reason)", scope: "review", group: REVIEW_GROUP },
  // Queue (M6, A5): the review page supplies the handlers; they do nothing outside a queue.
  { id: "review.queue-next", keys: "n", label: "Next PR in queue", scope: "review", group: REVIEW_GROUP },
  { id: "review.queue-prev", keys: "Shift+N", label: "Previous PR in queue", scope: "review", group: REVIEW_GROUP },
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
        .replace("Escape", "Esc")
        .replace("ArrowRight", "→"),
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
