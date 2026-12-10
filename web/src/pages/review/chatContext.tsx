import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import type { DiffLineRange } from "../../diff/DiffView";
import type { ChatSelection } from "../../generated/ChatSelection";
import type { FindingItem } from "../../generated/FindingItem";
import { useKeyHandlers } from "../../keys/KeysProvider";
import { askCurrentFinding } from "./useFindingActions";

/** What the drawer should pick up when it opens: a finding to ask about and/or a code selection. */
export interface OpenChatRequest {
  finding?: FindingItem;
  selection?: ChatSelection;
}

/** A request with a counter, so asking twice about the same thing still reaches the drawer. */
export interface PendingChatRequest extends OpenChatRequest {
  nonce: number;
}

export interface ChatApi {
  open: boolean;
  /** The latest `openChat` call that carried a finding or selection. */
  request: PendingChatRequest | null;
  /** The diff selection right now (null when there is none). */
  selection: ChatSelection | null;
  openChat: (req?: OpenChatRequest) => void;
  closeChat: () => void;
  reportSelection: (r: DiffLineRange | null) => void;
  /** Show a file (and line) of the PR in the Files tab; the chat's "Go to file" action. */
  goToFile?: (path: string, line?: number) => void;
}

// Whether the chat drawer is open, for the hint bar (it sits outside the review screen's provider).
let chatOpen = false;
const chatOpenListeners = new Set<() => void>();
export function setChatOpen(v: boolean) {
  if (chatOpen === v) return;
  chatOpen = v;
  chatOpenListeners.forEach((l) => l());
}
/** True while the chat drawer is open. */
export function useChatOpen(): boolean {
  return useSyncExternalStore(
    (cb) => {
      chatOpenListeners.add(cb);
      return () => chatOpenListeners.delete(cb);
    },
    () => chatOpen,
    () => false,
  );
}

export const ChatContext = createContext<ChatApi | null>(null);

/** `openChat({ finding?, selection? })` for the findings rail and the diff. A no-op outside the review screen. */
export function useOpenChat(): (req?: OpenChatRequest) => void {
  const api = useContext(ChatContext);
  return api?.openChat ?? noop;
}

export const useChatApi = () => useContext(ChatContext);

/** The diff view reports its line selection here; stable, and a no-op outside the review screen. */
export function useReportChatSelection(): (r: DiffLineRange | null) => void {
  return useContext(ChatContext)?.reportSelection ?? noopReport;
}

const noop = () => {};
const noopReport = () => {};

/** Diff range to the shape the chat API takes. */
export function toChatSelection(r: DiffLineRange): ChatSelection {
  return { path: r.path, side: r.side, startLine: Math.min(r.start, r.end), endLine: Math.max(r.start, r.end) };
}

/** "L40-58", or "L40" for one line. */
export const selectionLabel = (s: ChatSelection) => (s.startLine === s.endLine ? `L${s.startLine}` : `L${s.startLine}-${s.endLine}`);

/**
 * Holds whether the chat drawer is open, the live diff selection and the pending "ask about" request,
 * and owns the chat keys: `.` opens or closes the drawer, `Shift+.` asks about the selection.
 */
export function ChatProvider({ children, onGoToFile }: { children?: ReactNode; onGoToFile?: (path: string, line?: number) => void }) {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    setChatOpen(open);
    return () => setChatOpen(false);
  }, [open]);
  const [request, setRequest] = useState<PendingChatRequest | null>(null);
  const [selection, setSelection] = useState<ChatSelection | null>(null);
  const selRef = useRef<ChatSelection | null>(null);
  const nonce = useRef(0);

  const openChat = useCallback((req?: OpenChatRequest) => {
    if (req && (req.finding || req.selection)) setRequest({ ...req, nonce: ++nonce.current });
    setOpen(true);
  }, []);
  const closeChat = useCallback(() => setOpen(false), []);
  const reportSelection = useCallback((r: DiffLineRange | null) => {
    const next = r ? toChatSelection(r) : null;
    selRef.current = next;
    setSelection(next);
  }, []);

  useKeyHandlers({
    "review.chat": () => setOpen((o) => !o),
    // No code selected and an AI finding current in the rail: ask about the finding (WP13).
    "review.ask": () => {
      if (!selRef.current && askCurrentFinding()) return;
      openChat(selRef.current ? { selection: selRef.current } : undefined);
    },
  });

  const value = useMemo<ChatApi>(
    () => ({ open, request, selection, openChat, closeChat, reportSelection, goToFile: onGoToFile }),
    [open, request, selection, openChat, closeChat, reportSelection, onGoToFile],
  );
  return <ChatContext.Provider value={value}>{children}</ChatContext.Provider>;
}
