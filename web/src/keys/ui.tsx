import { createContext, useContext, useSyncExternalStore } from "react";

export interface UiState {
  paletteOpen: boolean;
  shortcutsOpen: boolean;
  /** Current first-run wizard step (1 to 3); the top bar shows "Step N of 3". */
  connectStep: number;
  /** The inbox search text. The field lives in the top bar (as in the mockup); the inbox list filters by it. */
  inboxSearch: string;
}

/**
 * Open state of the two overlays (decision 26: separate). The overlay components come later;
 * until then this store is all that exists of them.
 */
export class UiStore {
  private state: UiState = { paletteOpen: false, shortcutsOpen: false, connectStep: 1, inboxSearch: "" };
  private listeners = new Set<() => void>();

  getState = (): UiState => this.state;

  subscribe = (fn: () => void): (() => void) => {
    this.listeners.add(fn);
    return () => {
      this.listeners.delete(fn);
    };
  };

  private set(patch: Partial<UiState>) {
    this.state = { ...this.state, ...patch };
    this.listeners.forEach((l) => l());
  }

  setInboxSearch = (inboxSearch: string) => this.set({ inboxSearch });
  setConnectStep =(connectStep: number) => this.set({ connectStep });
  openPalette =() => this.set({ paletteOpen: true, shortcutsOpen: false });
  closePalette = () => this.set({ paletteOpen: false });
  togglePalette = () => (this.state.paletteOpen ? this.closePalette() : this.openPalette());
  openShortcuts = () => this.set({ shortcutsOpen: true, paletteOpen: false });
  closeShortcuts = () => this.set({ shortcutsOpen: false });
  toggleShortcuts = () => (this.state.shortcutsOpen ? this.closeShortcuts() : this.openShortcuts());

  /** Esc: close the topmost overlay. Returns whether one was open. */
  closeTop = (): boolean => {
    if (this.state.paletteOpen) {
      this.closePalette();
      return true;
    }
    if (this.state.shortcutsOpen) {
      this.closeShortcuts();
      return true;
    }
    return false;
  };
}

/** The app-wide instance (the overlay components of T13 read it through useUi). */
export const uiStore = new UiStore();

export const UiContext =createContext<UiStore | null>(null);

export function useUiStore(): UiStore {
  const s = useContext(UiContext);
  if (!s) throw new Error("useUiStore must be used inside KeysProvider");
  return s;
}

export function useUi(): UiState {
  const store = useUiStore();
  return useSyncExternalStore(store.subscribe, store.getState, store.getState);
}
