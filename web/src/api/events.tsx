import { useQueryClient } from "@tanstack/react-query";
import { createContext, useContext, useEffect, useRef, useSyncExternalStore, type ReactNode } from "react";
import type { BannerKind } from "../generated/BannerKind";
import type { RateBudget } from "../generated/RateBudget";
import type { ServerEvent } from "../generated/ServerEvent";
import { queryKeys } from "./hooks";

export interface BannerState {
  kind: BannerKind;
  message: string;
  url?: string;
}

export interface LiveState {
  banner: BannerState | null;
  syncing: boolean;
  syncError: string | null;
  /** ms since epoch of the last syncDone seen on this page; null before any. */
  lastSyncAt: number | null;
  budget: RateBudget | null;
  connected: boolean;
}

const initial: LiveState = {
  banner: null,
  syncing: false,
  syncError: null,
  lastSyncAt: null,
  budget: null,
  connected: false,
};

/** Tiny external store so non-React code (tests, the SSE hook) can feed the shell. */
export class LiveStore {
  private state: LiveState = initial;
  private listeners = new Set<() => void>();

  getState = (): LiveState => this.state;

  subscribe = (fn: () => void): (() => void) => {
    this.listeners.add(fn);
    return () => {
      this.listeners.delete(fn);
    };
  };

  private set(patch: Partial<LiveState>) {
    this.state = { ...this.state, ...patch };
    this.listeners.forEach((l) => l());
  }

  setConnected(connected: boolean) {
    if (this.state.connected !== connected) this.set({ connected });
  }

  /** Fold one server event into the state. `inboxChanged` is handled by the hook. */
  apply(ev: ServerEvent) {
    switch (ev.type) {
      case "syncStarted":
        this.set({ syncing: true });
        break;
      case "syncDone":
        this.set({ syncing: false, syncError: null, lastSyncAt: Date.now() });
        break;
      case "syncError":
        this.set({ syncing: false, syncError: ev.message });
        break;
      case "budget":
        this.set({ budget: ev.budget });
        break;
      case "banner":
        this.set({ banner: { kind: ev.kind, message: ev.message, url: ev.url } });
        break;
      case "bannerCleared":
        this.set({ banner: null });
        break;
      case "inboxChanged":
      case "prChanged":
        break;
    }
  }
}

const LiveContext = createContext<LiveStore | null>(null);

export function LiveProvider({ store, children }: { store: LiveStore; children?: ReactNode }) {
  return <LiveContext.Provider value={store}>{children}</LiveContext.Provider>;
}

export function useLiveStore(): LiveStore {
  const s = useContext(LiveContext);
  if (!s) throw new Error("useLiveStore must be used inside LiveProvider");
  return s;
}

export function useLive(): LiveState {
  const store = useLiveStore();
  return useSyncExternalStore(store.subscribe, store.getState, store.getState);
}

const EVENT_TYPES: ReadonlyArray<ServerEvent["type"]> = [
  "syncStarted",
  "syncDone",
  "syncError",
  "inboxChanged",
  "budget",
  "banner",
  "bannerCleared",
  "prChanged",
];

function parse(raw: MessageEvent, fallbackType: string): ServerEvent | null {
  try {
    const data = JSON.parse(String(raw.data)) as Record<string, unknown>;
    const type = typeof data.type === "string" ? data.type : fallbackType;
    return { ...data, type } as ServerEvent;
  } catch {
    return null;
  }
}

/**
 * Subscribe to /api/events. The payload is JSON with a `type` discriminator; it is accepted
 * as an unnamed `message` or as a named SSE event of the same name.
 */
export function useServerEvents(path = "/api/events") {
  const store = useLiveStore();
  const qc = useQueryClient();
  const qcRef = useRef(qc);
  qcRef.current = qc;

  useEffect(() => {
    if (typeof EventSource === "undefined") return;
    const es = new EventSource(path, { withCredentials: true });
    const handle = (ev: ServerEvent) => {
      store.apply(ev);
      if (ev.type === "inboxChanged" || ev.type === "syncDone") {
        void qcRef.current.invalidateQueries({ queryKey: queryKeys.inbox });
      }
      if (ev.type === "prChanged") {
        void qcRef.current.invalidateQueries({ queryKey: queryKeys.pr(ev.key) });
        void qcRef.current.invalidateQueries({ queryKey: ["drafts", ev.key] });
        void qcRef.current.invalidateQueries({ queryKey: ["audit"] });
      }
    };
    const onMessage = (m: Event) => {
      const ev = parse(m as MessageEvent, (m as MessageEvent).type);
      if (ev) handle(ev);
    };
    es.onopen = () => store.setConnected(true);
    es.onerror = () => store.setConnected(false);
    es.onmessage = onMessage;
    for (const t of EVENT_TYPES) es.addEventListener(t, onMessage);
    return () => es.close();
  }, [path, store]);
}
