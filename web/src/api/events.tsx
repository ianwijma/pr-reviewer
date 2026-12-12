import { useQueryClient } from "@tanstack/react-query";
import { createContext, useContext, useEffect, useRef, useSyncExternalStore, type ReactNode } from "react";
import type { BannerKind } from "../generated/BannerKind";
import type { Forge } from "../generated/Forge";
import type { RateBudget } from "../generated/RateBudget";
import type { ServerEvent } from "../generated/ServerEvent";
import { aiKeys } from "./ai";
import { bulkKeys } from "./bulk";
import { clusterKeys } from "./clusters";
import { queryKeys } from "./hooks";

export interface BannerState {
  kind: BannerKind;
  message: string;
  url?: string;
  /** Which forge the banner is about. The banner event may carry it (step 4); GitHub when it does not. */
  forge: Forge;
}

export interface LiveState {
  banner: BannerState | null;
  syncing: boolean;
  syncError: string | null;
  /** ms since epoch of the last syncDone seen on this page; null before any. */
  lastSyncAt: number | null;
  /** The latest budget event of any forge. */
  budget: RateBudget | null;
  /** The latest budget event per forge (decision 100: one chip per connected forge). */
  budgets: Partial<Record<Forge, RateBudget>>;
  connected: boolean;
}

const initial: LiveState = {
  banner: null,
  syncing: false,
  syncError: null,
  lastSyncAt: null,
  budget: null,
  budgets: {},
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
        this.set({ budget: ev.budget, budgets: { ...this.state.budgets, [ev.budget.forge ?? "github"]: ev.budget } });
        break;
      case "banner": {
        const forge: Forge = ev.forge === "bitbucket" ? "bitbucket" : "github";
        this.set({ banner: { kind: ev.kind, message: ev.message, url: ev.url, forge } });
        break;
      }
      case "bannerCleared":
        this.set({ banner: null });
        break;
      case "aiJobLog":
      case "aiChatDelta":
        this.streamListeners.forEach((l) => l(ev));
        break;
      case "inboxChanged":
      case "prChanged":
      case "aiJob":
      case "aiFindings":
      case "aiEngines":
      case "clusterCheck":
      case "bulkProgress":
        break;
    }
  }

  private streamListeners = new Set<(ev: AiStreamEvent) => void>();

  /** Live AI streams (job log lines, chat deltas). They are not state: a late subscriber sees only what comes next. */
  subscribeStream = (fn: (ev: AiStreamEvent) => void): (() => void) => {
    this.streamListeners.add(fn);
    return () => {
      this.streamListeners.delete(fn);
    };
  };
}

/** The two streamed AI events (decision 125: the log is in memory only). */
export type AiStreamEvent = Extract<ServerEvent, { type: "aiJobLog" | "aiChatDelta" }>;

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

/**
 * Subscribe to the streamed AI events (`aiJobLog`, `aiChatDelta`) while mounted, for the jobs drawer
 * and the chat. The handler may change every render; the subscription does not.
 */
export function useAiStream(handler: (ev: AiStreamEvent) => void) {
  const store = useLiveStore();
  const ref = useRef(handler);
  ref.current = handler;
  useEffect(() => store.subscribeStream((ev) => ref.current(ev)), [store]);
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
  "aiJob",
  "aiJobLog",
  "aiFindings",
  "aiChatDelta",
  "aiEngines",
  "clusterCheck",
  "bulkProgress",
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
      if (ev.type === "syncDone") {
        // Clusters are recomputed after each sync.
        void qcRef.current.invalidateQueries({ queryKey: clusterKeys.list });
        // The metrics panel refreshes with the sync too (its stale marker counts from the last refresh).
        void qcRef.current.invalidateQueries({ queryKey: ["metrics"] });
      }
      if (ev.type === "clusterCheck") {
        void qcRef.current.invalidateQueries({ queryKey: clusterKeys.list });
        void qcRef.current.invalidateQueries({ queryKey: clusterKeys.detail(ev.clusterId) });
      }
      if (ev.type === "bulkProgress") {
        void qcRef.current.invalidateQueries({ queryKey: bulkKeys.runs });
        void qcRef.current.invalidateQueries({ queryKey: bulkKeys.run(ev.runId) });
        void qcRef.current.invalidateQueries({ queryKey: ["audit"] });
        if (ev.state !== "running") void qcRef.current.invalidateQueries({ queryKey: queryKeys.inbox });
      }
      if (ev.type === "prChanged") {
        void qcRef.current.invalidateQueries({ queryKey: queryKeys.pr(ev.key) });
        void qcRef.current.invalidateQueries({ queryKey: ["drafts", ev.key] });
        void qcRef.current.invalidateQueries({ queryKey: ["audit"] });
      }
      if (ev.type === "aiJob") {
        void qcRef.current.invalidateQueries({ queryKey: aiKeys.jobs });
        void qcRef.current.invalidateQueries({ queryKey: aiKeys.engines });
        // A finished review changes the summary and the inbox AI column.
        if (ev.job.state === "done") {
          void qcRef.current.invalidateQueries({ queryKey: aiKeys.summary(ev.job.prKey) });
          void qcRef.current.invalidateQueries({ queryKey: aiKeys.chat(ev.job.prKey) });
        }
      }
      if (ev.type === "aiFindings") {
        void qcRef.current.invalidateQueries({ queryKey: aiKeys.findings(ev.prKey) });
        void qcRef.current.invalidateQueries({ queryKey: aiKeys.prStatus });
        void qcRef.current.invalidateQueries({ queryKey: aiKeys.summary(ev.prKey) });
        void qcRef.current.invalidateQueries({ queryKey: ["drafts", ev.prKey] });
      }
      if (ev.type === "aiEngines") {
        void qcRef.current.invalidateQueries({ queryKey: aiKeys.engines });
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
