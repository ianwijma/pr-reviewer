import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import { displayKeys } from "../../keys/registry";
import { aiKeys, useCancelJob, useChat, useChatToDraft, useDeleteChat, useJob, useSendChat } from "../../api/ai";
import { ENGINE_LABEL, ENGINES, engineProblem, useAiEngineChoice } from "../../api/aiChoice";
import { modeTooltip, useCheckoutStatus } from "../../api/checkout";
import { useAiStream } from "../../api/events";
import { EngineSegmented } from "../../components/AiEngineParts";
import type { ChatMessage } from "../../generated/ChatMessage";
import type { ChatSelection } from "../../generated/ChatSelection";
import type { EngineId } from "../../generated/EngineId";
import type { FindingItem } from "../../generated/FindingItem";
import { useChatApi, selectionLabel, type OpenChatRequest } from "./chatContext";
import { Markdown } from "./Markdown";
import "./chat.css";

const SUGGESTIONS = ["Explain this change", "What could break?", "Draft a review summary"];

interface Live {
  runId: number;
  sessionId: number;
}

interface Stream {
  text: string;
  tools: string[];
}

/**
 * Where "Go to file" takes you for an answer: the lines the question was about, else the first
 * `path/to/file.ext:12` the answer mentions. Undefined when it names no file.
 */
export function answerTarget(answer: string, asked?: ChatSelection): { path: string; line?: number } | undefined {
  if (asked) return { path: asked.path, line: asked.startLine };
  const m = /([\w@.-]+(?:\/[\w@.-]+)+\.\w+):(\d+)/.exec(answer);
  return m ? { path: m[1]!, line: Number(m[2]) } : undefined;
}

const baseName = (p: string) => p.split("/").pop() ?? p;

function GoTo({ target, onGo }: { target?: { path: string; line?: number }; onGo?: (path: string, line?: number) => void }) {
  if (!target || !onGo) return null;
  return (
    <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => onGo(target.path, target.line)} data-prr="chat.drawer.message.text.actions.goto">
      Go to {baseName(target.path)}
      {target.line ? `:${target.line}` : ""}
    </button>
  );
}

const selKey = (s: ChatSelection) => `${s.path}:${s.side}:${s.startLine}-${s.endLine}`;

const cost = (usd: number | undefined) => (usd == null ? "no cost yet" : `est. $${usd.toFixed(2)}`);

const timeLabel = (iso: string) => {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? "" : d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
};

/**
 * The AI chat drawer on the PR screen (`chat.html`, C11). Always mounted so a running answer keeps
 * streaming while the drawer is closed; renders nothing until opened. It never posts anything.
 */
export function ChatDrawer({ prKey }: { prKey: string }) {
  const chat = useChatApi();
  const open = chat?.open ?? false;
  const qc = useQueryClient();
  const choice = useAiEngineChoice();
  const chatQ = useChat(prKey, open);
  const checkout = useCheckoutStatus(prKey, open).data;
  const send = useSendChat(prKey);
  const remove = useDeleteChat(prKey);
  const toDraft = useChatToDraft(prKey);
  const cancel = useCancelJob();

  const sessions = chatQ.data?.sessions ?? [];
  const [chosen, setChosen] = useState<number | null | undefined>(undefined);
  const activeId = chosen === undefined ? (sessions[0]?.session.id ?? null) : chosen;
  const active = sessions.find((s) => s.session.id === activeId);
  const [engineSel, setEngineSel] = useState<EngineId | undefined>(undefined);
  const engine: EngineId = engineSel ?? active?.session.engine ?? choice.engine;
  const [modelSel, setModelSel] = useState<string | null | undefined>(undefined);
  const model = modelSel === undefined ? (active?.session.model ?? choice.modelFor(engine)) : (modelSel ?? undefined);
  const problem = engineProblem(choice.statusFor(engine));

  // ---- streaming ----------------------------------------------------------------------------
  const [streams, setStreams] = useState<Record<number, Stream>>({});
  const [live, setLive] = useState<Live | null>(null);
  useAiStream((ev) => {
    if (ev.type !== "aiChatDelta") return;
    setStreams((prev) => {
      const cur = prev[ev.sessionId] ?? { text: "", tools: [] };
      return { ...prev, [ev.sessionId]: { text: cur.text + ev.delta, tools: ev.tool ? [...cur.tools, ev.tool] : cur.tools } };
    });
  });
  const job = useJob(live?.runId ?? null);
  const stored = live && sessions.some((s) => s.messages.some((m) => m.role === "assistant" && m.runId === live.runId));
  const runState = job.data?.run.state;
  const finished = runState === "done" || runState === "failed" || runState === "cancelled";
  useEffect(() => {
    if (!live || !(stored || finished)) return;
    const id = live.sessionId;
    setLive(null);
    setStreams(({ [id]: _gone, ...rest }) => rest);
    void qc.invalidateQueries({ queryKey: aiKeys.chat(prKey) });
  }, [live, stored, finished, qc, prKey]);

  // ---- what the next question is about -------------------------------------------------------
  const [asked, setAsked] = useState<OpenChatRequest | null>(null);
  const [dropped, setDropped] = useState<string | null>(null);
  const request = chat?.request;
  useEffect(() => {
    if (request) setAsked({ finding: request.finding, selection: request.selection });
  }, [request]);
  const liveSel = chat?.selection ?? null;
  const selection = asked?.selection ?? (liveSel && selKey(liveSel) !== dropped ? liveSel : null);
  const finding: FindingItem | undefined = asked?.finding;
  const dropSelection = () => {
    if (liveSel) setDropped(selKey(liveSel));
    setAsked((a) => (a ? { ...a, selection: undefined } : a));
  };

  // ---- composer ------------------------------------------------------------------------------
  const [text, setText] = useState("");
  const box = useRef<HTMLTextAreaElement>(null);
  const msgs = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (open) box.current?.focus();
  }, [open, request]);
  const liveStream = live ? streams[live.sessionId] : undefined;
  const messageCount = active?.messages.length ?? 0;
  useEffect(() => {
    const el = msgs.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [messageCount, liveStream?.text, liveStream?.tools.length, activeId]);

  const running = live !== null || send.isPending;
  const canSend = !running && !problem;
  const submit = (raw: string) => {
    const body = raw.trim();
    if (!body || !canSend) return;
    send.mutate(
      {
        sessionId: activeId ?? undefined,
        text: body,
        selection: selection ?? undefined,
        findingId: finding?.id,
        engine,
        model,
      },
      {
        onSuccess: (r) => {
          setChosen(r.session.id);
          setEngineSel(r.session.engine);
          setLive({ runId: r.runId, sessionId: r.session.id });
          setText("");
          setAsked((a) => (a ? { ...a, finding: undefined } : a));
        },
      },
    );
  };

  const switchEngine = (e: EngineId) => {
    if (e === engine) return;
    // Decision 133: a new engine starts a new session; the old one stays in the session list.
    choice.setEngine(e);
    setEngineSel(e);
    setModelSel(undefined);
    setChosen(null);
  };
  const pickSession = (id: number) => {
    const s = sessions.find((x) => x.session.id === id);
    if (!s) return;
    setChosen(id);
    setEngineSel(s.session.engine);
    setModelSel(undefined);
  };
  const clear = () => {
    if (activeId == null) return;
    remove.mutate(activeId, {
      onSuccess: () => {
        setChosen(null);
        setEngineSel(undefined);
      },
    });
  };

  // ---- make draft ----------------------------------------------------------------------------
  const [notes, setNotes] = useState<Record<number, string>>({});
  const makeDraft = (m: ChatMessage, list: ChatMessage[]) => {
    // The range the question was about: the selection of the user message just before this answer.
    const i = list.findIndex((x) => x.id === m.id);
    const before = list.slice(0, i).reverse().find((x) => x.role === "user");
    const sel = before?.selection;
    toDraft.mutate(
      { messageId: m.id, selection: sel },
      {
        onSuccess: (r) =>
          setNotes((n) => ({
            ...n,
            [m.id]: r.draft && sel ? `Draft saved on ${selectionLabel(sel)}. Review it before posting.` : "Added to your review summary draft.",
          })),
        onError: (e) => setNotes((n) => ({ ...n, [m.id]: `Could not make a draft: ${e instanceof Error ? e.message : "error"}` })),
      },
    );
  };

  const targetFor = (m: ChatMessage, list: ChatMessage[]) => {
    const i = list.findIndex((x) => x.id === m.id);
    const before = list.slice(0, i).reverse().find((x) => x.role === "user");
    return answerTarget(m.content, before?.selection ?? undefined);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLElement>) => {
    if (e.key === "Escape") {
      e.preventDefault();
      chat?.closeChat();
    } else if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      submit(text);
    } else if ((e.metaKey || e.ctrlKey) && e.key === ".") {
      e.preventDefault();
      if (live) cancel.mutate(live.runId);
    } else if (e.altKey && e.code === "KeyE") {
      e.preventDefault();
      switchEngine(ENGINES.find((x) => x !== engine) ?? engine);
    }
  };

  if (!open || !chat) return null;

  const messages = active?.messages ?? [];
  const showStream = live && live.sessionId === activeId;
  const options = choice.optionsFor(engine);
  // The drawer sits beside the PR column inside the shell's `.main` row (chat.html), so the viewer shrinks.
  const host = document.querySelector('[data-prr="app.main"]');
  const wrap = (el: React.ReactElement) => (host ? createPortal(el, host) : el);
  return wrap(
    <aside className="pane chatd" aria-label="AI chat" data-surface="panel" data-prr="chat.drawer" onKeyDown={onKeyDown}>
      <div className="dh" data-ui="panel-header" data-prr="chat.drawer.header">
        <b data-prr="chat.drawer.header.title">Chat about this PR</b>
        <span className="spacer" data-prr="chat.drawer.header.spacer" />
        <EngineSegmented value={engine} onChange={switchEngine} prr="chat.drawer.header.engine" keyHint={displayKeys("Alt+E").replace("Alt+", "⌥")} />
        <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled={activeId == null || remove.isPending} onClick={clear} data-prr="chat.drawer.header.clear">
          Clear chat
        </button>
        <button type="button" className="kbd" data-ui="keycap" aria-label="Close chat" onClick={chat.closeChat} data-prr="chat.drawer.header.close-key">
          Esc
        </button>
      </div>
      {sessions.length > 0 && (
        <div className="ctx" data-ui="subbar" role="tablist" aria-label="Chat sessions" data-prr="chat.drawer.sessions">
          {sessions.map((s) => {
            const on = s.session.id === activeId;
            return (
              <button
                key={s.session.id}
                type="button"
                role="tab"
                aria-selected={on}
                className="chip"
                data-ui="chip"
                data-tone={on ? "accent" : undefined}
                data-selected={on ? "" : undefined}
                onClick={() => pickSession(s.session.id)}
                data-prr="chat.drawer.sessions.item"
              >
                {ENGINE_LABEL[s.session.engine]} · {timeLabel(s.session.updatedAt)}
              </button>
            );
          })}
          {activeId != null && (
            <button type="button" className="chip filter" data-ui="chip" data-tone="filter" onClick={() => setChosen(null)} data-prr="chat.drawer.sessions.new">
              New chat
            </button>
          )}
        </div>
      )}
      <div className="ctx" data-ui="subbar" data-prr="chat.drawer.context">
        <span data-text="secondary" className="lbl" data-prr="chat.drawer.context.label">Context</span>
        <span className="chip" data-ui="chip" data-prr="chat.drawer.context.item">PR diff</span>
        {selection && (
          <span className="chip acc" data-ui="chip" data-tone="accent" title={selection.path} data-prr="chat.drawer.context.item">
            Selected lines {selectionLabel(selection)}
            <button type="button" className="x" aria-label="Remove selection" onClick={dropSelection} data-prr="chat.drawer.context.remove">
              ✕
            </button>
          </span>
        )}
        {finding && (
          <span className="chip acc" data-ui="chip" data-tone="accent" title={finding.title} data-prr="chat.drawer.context.item">
            Finding: {finding.title}
            <button
              type="button"
              className="x"
              aria-label="Remove finding"
              onClick={() => setAsked((a) => (a ? { ...a, finding: undefined } : a))}
              data-prr="chat.drawer.context.remove"
            >
              ✕
            </button>
          </span>
        )}
        <span
          className="chip"
          data-ui="chip"
          title={checkout ? modeTooltip(checkout) : "API only"}
          data-prr="chat.drawer.context.item"
        >
          {checkout?.mode === "checkout" ? "Checkout: yes" : "Checkout: no"}
        </span>
        <select
          className="chip"
          data-ui="select"
          aria-label="Model"
          value={model ?? ""}
          onChange={(e) => setModelSel(e.target.value || null)}
          data-prr="chat.drawer.context.model"
        >
          {options.map((o) => (
            <option key={o.value ?? "default"} value={o.value ?? ""} data-prr="chat.drawer.context.model.option">
              {o.value ? o.label : `Model: ${o.label}`}
            </option>
          ))}
        </select>
      </div>
      <div className="ctx note" data-ui="subbar" data-prr="chat.drawer.engine-note">
        <span data-text="secondary" data-prr="chat.drawer.engine-note.text">
          {problem ?? `Engine: ${ENGINE_LABEL[engine]}. Your last choice is remembered for the next chat.`}
        </span>
      </div>
      <div className="msgs" ref={msgs} data-ui="scroll" aria-live="polite" data-prr="chat.drawer.messages">
        {messages.length === 0 && !showStream && (
          <span data-text="secondary" data-prr="chat.drawer.messages.empty">
            Ask about this PR, or about the lines you selected. The AI reads the diff and never posts.
          </span>
        )}
        {messages.map((m) =>
          m.role === "user" ? (
            <div key={m.id} className="m me" data-ui="message" data-author="me" data-prr="chat.drawer.message">
              {m.selection && (
                <span className="mono" data-text="secondary" data-prr="chat.drawer.message.selection">
                  {selectionLabel(m.selection)}{" "}
                </span>
              )}
              {m.content}
            </div>
          ) : (
            <div key={m.id} className="m ai" data-author="ai" data-prr="chat.drawer.message">
              <div className="who" data-prr="chat.drawer.message.author">{ENGINE_LABEL[active?.session.engine ?? engine]}</div>
              {(m.tools ?? []).map((t, i) => (
                <div key={i} className="tool" data-prr="chat.drawer.message.activity">{t}</div>
              ))}
              <div className="txt" data-ui="message" data-author="ai" data-prr="chat.drawer.message.text">
                <Markdown text={m.content} prr="chat.drawer.message.text" />
                <div className="acts" data-prr="chat.drawer.message.text.actions">
                  <button
                    type="button"
                    className="btn sm soft"
                    data-ui="button"
                    data-variant="soft"
                    data-size="sm"
                    disabled={toDraft.isPending}
                    onClick={() => makeDraft(m, messages)}
                    data-prr="chat.drawer.message.text.actions.draft"
                  >
                    Make draft
                  </button>
                  <button
                    type="button"
                    className="btn sm"
                    data-ui="button"
                    data-size="sm"
                    onClick={() => void navigator.clipboard?.writeText(m.content)}
                    data-prr="chat.drawer.message.text.actions.copy"
                  >
                    Copy
                  </button>
                  <GoTo target={targetFor(m, messages)} onGo={chat.goToFile} />
                </div>
                {notes[m.id] && (
                  <div className="disclosure" role="status" data-prr="chat.drawer.message.text.status">
                    {notes[m.id]}
                  </div>
                )}
              </div>
            </div>
          ),
        )}
        {showStream && (
          <div className="m ai" data-author="ai" data-prr="chat.drawer.message">
            <div className="who" data-prr="chat.drawer.message.author">
              {ENGINE_LABEL[engine]} <span data-text="tertiary" style={{ fontWeight: 400 }} data-prr="chat.drawer.message.duration">· streaming…</span>
            </div>
            {(liveStream?.tools ?? []).map((t, i) => (
              <div key={i} className="tool" data-prr="chat.drawer.message.activity">{t}</div>
            ))}
            <div className="txt" data-ui="message" data-author="ai" data-prr="chat.drawer.message.text">
              {liveStream?.text ? <Markdown text={liveStream.text} prr="chat.drawer.message.text" /> : null}
              <span className="typing" data-prr="chat.drawer.message.text.cursor" />
            </div>
          </div>
        )}
        {send.isError && (
          <span role="alert" data-ui="warn-text" style={{ color: "var(--warn)" }} data-prr="chat.drawer.messages.error">
            {send.error instanceof Error ? send.error.message : "Could not send the question"}
          </span>
        )}
      </div>
      <div className="input" data-prr="chat.drawer.composer">
        {!running && (
          <div className="sug" data-prr="chat.drawer.composer.suggestions">
            {SUGGESTIONS.map((s) => (
              <button key={s} type="button" className="chip filter" data-ui="chip" data-tone="filter" disabled={!canSend} onClick={() => submit(s)} data-prr="chat.drawer.composer.suggestions.item">
                {s}
              </button>
            ))}
          </div>
        )}
        <textarea
          ref={box}
          className="box"
          data-ui="field"
          data-surface="well"
          rows={2}
          aria-label="Ask the AI"
          placeholder={finding ? "Ask about this finding…" : selection ? `Ask about ${selectionLabel(selection)}, or the whole PR…` : "Ask about the PR…"}
          value={text}
          onChange={(e) => setText(e.target.value)}
          data-prr="chat.drawer.composer.input"
        />
        <div className="foot" data-prr="chat.drawer.composer.footer">
          <span data-prr="chat.drawer.composer.footer.usage">This chat: {cost(active?.session.lastTotalCostUsd)}</span>
          <span className="spacer" style={{ flex: 1 }} data-prr="chat.drawer.composer.footer.spacer" />
          {live && (
            <button
              type="button"
              className="btn sm danger"
              data-ui="button"
              data-variant="danger"
              data-size="sm"
              disabled={cancel.isPending}
              onClick={() => cancel.mutate(live.runId)}
              data-prr="chat.drawer.composer.footer.stop"
            >
              Stop <span className="kbd" data-ui="keycap" data-prr="chat.drawer.composer.footer.stop.key">{displayKeys("$mod+.")}</span>
            </button>
          )}
          <button
            type="button"
            className="btn sm primary"
            data-ui="button"
            data-variant="primary"
            data-size="sm"
            disabled={!canSend || !text.trim()}
            onClick={() => submit(text)}
            data-prr="chat.drawer.composer.footer.send"
          >
            Send <span className="kbd" data-ui="keycap" data-prr="chat.drawer.composer.footer.send.key">Ctrl ↵</span>
          </button>
        </div>
      </div>
    </aside>,
  );
}
