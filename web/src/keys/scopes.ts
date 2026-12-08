import type { Shortcut, ShortcutScope } from "./registry";

const OVERLAY_SCOPES: ReadonlySet<ShortcutScope> = new Set(["palette", "overlay"]);

/**
 * Stack of active scopes. `global` is always at the bottom. A page pushes its own (`inbox`);
 * an overlay or dialog pushes `palette` / `overlay`, which silences everything below it
 * except shortcuts marked `inOverlay` (Esc, Mod+K).
 */
export class ScopeManager {
  private stack: ShortcutScope[] = ["global"];

  push(scope: ShortcutScope): () => void {
    const entry = scope;
    this.stack.push(entry);
    return () => {
      const i = this.stack.lastIndexOf(entry);
      if (i > 0) this.stack.splice(i, 1);
    };
  }

  top(): ShortcutScope {
    return this.stack[this.stack.length - 1] ?? "global";
  }

  isActive(s: Pick<Shortcut, "scope" | "inOverlay">): boolean {
    const top = this.top();
    if (OVERLAY_SCOPES.has(top)) return s.scope === top || (s.scope === "global" && !!s.inOverlay);
    return this.stack.includes(s.scope);
  }
}

/** True for fields where typing must not trigger shortcuts. */
export function isTypingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  return target.matches("input, textarea, select, [contenteditable]:not([contenteditable='false'])");
}
