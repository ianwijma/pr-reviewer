import { useNavigate, useRouter } from "@tanstack/react-router";
import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { createKeybindingsHandler } from "tinykeys";
import { useSync } from "../api/hooks";
import { useTheme } from "../theme/switch";
import { reviewPrKey } from "./reviewKey";
import { shortcuts, type KeyContext, type ShortcutScope } from "./registry";
import { isTypingTarget, ScopeManager } from "./scopes";
import { UiContext, uiStore as defaultUiStore, type UiStore, useUi } from "./ui";

type Handler = () => void;

interface KeysApi {
  scopes: ScopeManager;
  handlers: Map<string, Handler>;
}

const KeysContext = createContext<KeysApi | null>(null);

/** tinykeys needs the Shift modifier marked optional for keys that are typed with Shift. */
const bindingFor = (keys: string) => (keys === "?" ? "[Shift]+?" : keys === "Shift+." ? "Shift+Period" : keys);

/**
 * One tinykeys listener for the whole registry. Whether a key fires is decided when it is
 * pressed: scope stack first, then the typing check, then a page handler or the registry `run`.
 */
export function KeysProvider({ children, ui = defaultUiStore }: { children?: ReactNode; ui?: UiStore }) {
  const navigate = useNavigate();
  const router = useRouter();
  const theme = useTheme();
  const syncMutation = useSync();
  const uiStore = ui;
  const api = useMemo<KeysApi>(() => ({ scopes: new ScopeManager(), handlers: new Map() }), []);

  const ctxRef = useRef<KeyContext>(null as unknown as KeyContext);
  ctxRef.current = {
    navigate: (to) => {
      // From the review screen, the Inbox shortcut keeps focus on that PR (B1), like `b`.
      const focus = to === "/inbox" ? reviewPrKey(router.state.location.pathname) : undefined;
      void navigate((focus ? { to, search: { focus } } : { to }) as never);
    },
    sync: () => syncMutation.mutate(),
    cycleMode: theme.cycleMode,
    focusSearch: () => {
      const el = document.querySelector<HTMLElement>('[data-prr-focus="search"]');
      el?.focus();
      return !!el;
    },
    ui: uiStore,
  };

  useEffect(() => {
    const map: Record<string, (e: KeyboardEvent) => void> = {};
    // Chords go first: tinykeys tries the bindings in insertion order, so a single key that
    // ends a chord (`c` after `g`) must not be registered before the chord (`g c`) and win.
    const distinct = new Set(
      shortcuts
        .filter((s) => !s.later)
        .map((s) => s.keys)
        .sort((a, b) => Number(b.includes(" ")) - Number(a.includes(" "))),
    );
    for (const keys of distinct) {
      map[bindingFor(keys)] = (event) => {
        const typing = isTypingTarget(event.target);
        // Enter (and Space) on a focused button or link activates that control, not a page shortcut.
        if ((keys === "Enter" || keys === "Space") && event.target instanceof HTMLElement && event.target.closest("button, a[href], summary, [role='button']")) return;
        // Escape inside a native modal dialog belongs to the dialog: our preventDefault would cancel its close.
        if (keys === "Escape" && event.target instanceof Element && event.target.closest("dialog[open]")) return;
        for (const s of shortcuts) {
          if (s.later || s.keys !== keys || !api.scopes.isActive(s)) continue;
          if (typing && !s.allowTyping) continue;
          const page = api.handlers.get(s.id);
          const run = page ?? (s.run ? () => s.run?.(ctxRef.current) : undefined);
          if (!run) continue;
          event.preventDefault();
          run();
          return;
        }
      };
    }
    // tinykeys 4.0.1 leaves the other chords of a shared first key half-armed after one fires
    // (`g i` then `g b` loses the second `g`). A fresh handler after every fired key resets it.
    const make = () => createKeybindingsHandler(map, { ignore: (e) => e.repeat || e.isComposing });
    let handler: EventListener;
    let fired = false;
    for (const k of Object.keys(map)) {
      const inner = map[k];
      map[k] = (e) => {
        fired = true;
        inner?.(e);
      };
    }
    handler = make();
    const onKeyDown = (e: Event) => {
      handler(e);
      if (fired) {
        fired = false;
        handler = make();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [api]);

  // Open overlays own the scope: push while open.
  // (This component provides the UI context, so it reads the store directly.)
  const { paletteOpen, shortcutsOpen } = useSyncExternalStore(uiStore.subscribe, uiStore.getState, uiStore.getState);
  useEffect(() => {
    if (paletteOpen) return api.scopes.push("palette");
    if (shortcutsOpen) return api.scopes.push("overlay");
  }, [api, paletteOpen, shortcutsOpen]);

  return (
    <UiContext.Provider value={uiStore}>
      <KeysContext.Provider value={api}>{children}</KeysContext.Provider>
    </UiContext.Provider>
  );
}

function useKeysApi(): KeysApi {
  const api = useContext(KeysContext);
  if (!api) throw new Error("keys hooks must be used inside KeysProvider");
  return api;
}

/** Push a scope while the component is mounted (a page like `inbox`, or a dialog's `overlay`). */
export function useScope(scope: ShortcutScope, active = true) {
  const api = useKeysApi();
  useEffect(() => (active ? api.scopes.push(scope) : undefined), [api, scope, active]);
}

/** Pages supply the behaviour of registry entries they own, by shortcut id. */
export function useKeyHandlers(handlers: Record<string, Handler>) {
  const api = useKeysApi();
  const ref = useRef(handlers);
  ref.current = handlers;
  const ids = Object.keys(handlers).join("|");
  useEffect(() => {
    const own = ids ? ids.split("|") : [];
    for (const id of own) api.handlers.set(id, () => ref.current[id]?.());
    return () => {
      for (const id of own) api.handlers.delete(id);
    };
  }, [api, ids]);
}

export { useUi };
