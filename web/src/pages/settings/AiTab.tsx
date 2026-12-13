import { useEffect, useId, useState } from "react";
import { useEnginesRecheck } from "../../api/ai";
import { ENGINE_LABEL, ENGINES, useAiEngineChoice, useAiSettings } from "../../api/aiChoice";
import { FolderPicker } from "../../components/FolderPicker";
import { EngineDetail, EngineRadio, EngineSegmented, RecheckButton, RecheckResult, Switch } from "../../components/AiEngineParts";
import type { AiLimits } from "../../generated/AiLimits";
import type { EngineId } from "../../generated/EngineId";
import { isTypingTarget } from "../../keys/scopes";

const P = "settings.ai";
const MAX_CONCURRENT = [1, 2, 3, 4, 5, 6, 7, 8];

/** Whole number input that saves on blur or Enter, only when it is a whole number in range. */
function NumberField({ label, value, min, max, unit, onCommit, prr }: { label: string; value: number; min: number; max: number; unit: string; onCommit: (n: number) => void; prr: string }) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  const commit = () => {
    const n = Number(text);
    if (Number.isInteger(n) && n >= min && n <= max) {
      if (n !== value) onCommit(n);
    } else {
      setText(String(value));
    }
  };
  return (
    <div className="opt numopt" data-prr={prr}>
      <label className="d" htmlFor={`${prr}.input`} data-prr={`${prr}.text`}>{label}</label>
      <input
        id={`${prr}.input`}
        className="inp numinp"
        data-ui="input"
        data-surface="well"
        inputMode="numeric"
        value={text}
        onChange={(e) => setText(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            commit();
          }
        }}
        data-prr={`${prr}.input`}
      />
      <span className="numunit" data-text="secondary" data-prr={`${prr}.unit`}>{unit}</span>
    </div>
  );
}

/** Text input that saves on blur or Enter; empty saves `null`. */
function PathField({ label, value, placeholder, onCommit, prr, folder }: { label: string; value: string | null; placeholder: string; onCommit: (v: string | null) => void; prr: string; folder?: boolean }) {
  const [text, setText] = useState(value ?? "");
  const [browsing, setBrowsing] = useState(false);
  const id = useId();
  useEffect(() => setText(value ?? ""), [value]);
  const commit = () => {
    const v = text.trim() || null;
    if (v !== value) onCommit(v);
  };
  return (
    <div className="opt pathopt" data-prr={prr}>
      <label className="d" htmlFor={id} data-prr={`${prr}.text`}>{label}</label>
      <input
        id={id}
        className="inp"
        data-ui="input"
        data-surface="well"
        spellCheck={false}
        autoComplete="off"
        placeholder={placeholder}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            commit();
          }
        }}
        data-prr={`${prr}.input`}
      />
      {folder && (
        <button
          type="button"
          className="btn sm"
          data-ui="button"
          data-size="sm"
          aria-label={`Browse for ${label.toLowerCase()}`}
          onClick={() => setBrowsing(true)}
          data-prr={`${prr}.browse`}
        >
          Browse…
        </button>
      )}
      {browsing && (
        <FolderPicker
          title={label}
          initialPath={value}
          onClose={() => setBrowsing(false)}
          onChoose={(p) => {
            setBrowsing(false);
            setText(p);
            if (p !== value) onCommit(p);
          }}
          prr={`${prr}.picker`}
        />
      )}
    </div>
  );
}

const SETUP_KEY = { "claude-code": "claude", codex: "codex" } as const;
const CONFIG_ENV = { "claude-code": "CLAUDE_CONFIG_DIR", codex: "CODEX_HOME" } as const;

/** Binary and config folder of one engine (Settings > AI engines > "Where the CLIs live"). */
function EngineSetupRows({ engine }: { engine: EngineId }) {
  const choice = useAiEngineChoice();
  const { ai, update } = useAiSettings();
  const key = SETUP_KEY[engine];
  const setup = ai?.[key];
  const status = choice.statusFor(engine);
  const prr = `${P}.setup.item`;
  if (!ai || !setup) return null;
  const set = (patch: Partial<typeof setup>) => update((a) => ({ ...a, [key]: { ...a[key], ...patch } }));
  const candidates = status?.pathCandidates ?? [];
  const current = setup.binaryPath ?? "";
  // The dropdown shows a candidate only when the saved path is exactly that one; anything else is "Custom".
  const picked = candidates.find((c) => c.path === current)?.path ?? (current ? "__custom" : "");
  return (
    <div className="setup" data-engine={engine} data-prr={prr}>
      <b data-prr={`${prr}.name`}>{ENGINE_LABEL[engine]}</b>
      <div className="opt" data-prr={`${prr}.detected`}>
        <label className="d" htmlFor={`${prr}.detected.select.${engine}`} data-prr={`${prr}.detected.text`}>Detected on PATH</label>
        <select
          id={`${prr}.detected.select.${engine}`}          className="chip filter"
          data-ui="select"
          value={picked}
          onChange={(e) => {
            if (e.target.value !== "__custom") set({ binaryPath: e.target.value || null });
          }}
          data-prr={`${prr}.detected.select`}
        >
          <option value="" data-prr={`${prr}.detected.select.option`}>Default (first on PATH)</option>
          {candidates.map((c) => (
            <option key={c.path} value={c.path} data-prr={`${prr}.detected.select.option`}>{c.name} ({c.path})</option>
          ))}
          {picked === "__custom" && <option value="__custom" data-prr={`${prr}.detected.select.option`}>Custom path</option>}
        </select>
      </div>
      <PathField label="Custom path" value={setup.binaryPath} placeholder={`/path/to/${engine === "claude-code" ? "claude" : "codex"} or a name on PATH`} onCommit={(v) => set({ binaryPath: v })} prr={`${prr}.binary`} />
      <PathField label="Config folder" value={setup.configDir} placeholder={`Default (${CONFIG_ENV[engine]})`} onCommit={(v) => set({ configDir: v })} prr={`${prr}.config`} folder />
      <div data-text="secondary" style={{ fontSize: 12 }} data-prr={`${prr}.inuse`}>
        {status?.detect.error ? (
          <span data-ui="warn-text" style={{ color: "var(--warn)", fontWeight: 600 }} data-prr={`${prr}.inuse.error`}>{status.detect.error}</span>
        ) : status?.detect.binary ? (
          <>In use: <span className="mono" data-prr={`${prr}.inuse.path`}>{status.detect.binary}</span></>
        ) : (
          "No program found yet."
        )}
      </div>
    </div>
  );
}

/** Settings > AI engines (`settings-ai.html`, decisions 15, 119, 120, 121, 130, 131). */
export function AiTab() {
  const choice = useAiEngineChoice();
  const { ai, update } = useAiSettings();
  const recheck = useEnginesRecheck();
  const { run: refresh } = recheck;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "r" || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey || e.repeat || isTypingTarget(e.target)) return;
      e.preventDefault();
      refresh();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [refresh]);

  if (!ai) {
    return (
      <div className="card wide" data-ui="card" data-prr={`${P}.loading`}>
        <div className="cb" data-prr={`${P}.loading.body`}>
          <span data-text="secondary" data-prr={`${P}.loading.text`}>Loading…</span>
        </div>
      </div>
    );
  }

  const limit = (k: keyof AiLimits) => (n: number) => update((a) => ({ ...a, limits: { ...a.limits, [k]: n } }));
  const modelChip = (e: EngineId) => {
    const options = choice.optionsFor(e);
    const current = choice.modelFor(e) ?? "";
    // A saved model the CLI list no longer has stays selectable, so the dropdown never lies.
    const known = options.some((o) => (o.value ?? "") === current);
    return (
      <label className="chip filter" data-ui="chip" data-tone="filter" onClick={(ev) => ev.stopPropagation()} data-prr={`${P}.engine.item.model`}>
        <span data-prr={`${P}.engine.item.model.label`}>Model:</span>{" "}
        <select
          aria-label={`Model for ${ENGINE_LABEL[e]}`}
          value={current}
          onChange={(ev) => choice.setModel(e, ev.target.value || null)}
          style={{ background: "transparent", border: 0, color: "inherit", font: "inherit" }}
          data-ui="select"
          data-prr={`${P}.engine.item.model.select`}
        >
          {!known && <option value={current} data-prr={`${P}.engine.item.model.select.option`}>{current}</option>}
          {options.map((o) => (
            <option key={o.value ?? "default"} value={o.value ?? ""} data-prr={`${P}.engine.item.model.select.option`}>
              {o.label}
            </option>
          ))}
        </select>
      </label>
    );
  };

  return (
    <>
      <div className="card" data-ui="card" data-prr={`${P}.engine`}>
        <div className="ch" data-ui="card-header" data-prr={`${P}.engine.header`}>
          <h2 data-prr={`${P}.engine.header.title`}>Engine</h2>
          <span className="spacer" data-prr={`${P}.engine.header.spacer`} />
          <RecheckButton busy={recheck.busy} onClick={refresh} prr={`${P}.engine.header.recheck`} />
        </div>
        <div className="recheck-result-row" data-prr={`${P}.engine.resultrow`}>
          <RecheckResult result={recheck.result} error={recheck.error} prr={`${P}.engine.header.result`} />
        </div>
        <div className="cb" data-prr={`${P}.engine.body`}>
          <div className="field" data-prr={`${P}.engine.select`}>
            <label data-ui="field-label" data-prr={`${P}.engine.select.label`}>Engine used for AI reviews and chat</label>
            <EngineSegmented value={choice.engine} onChange={choice.setEngine} prr={`${P}.engine.select.options`} />
          </div>
          <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr={`${P}.engine.help`}>
            Default is Claude Code. The engine you pick in the inbox, in a PR or in chat is remembered and used next time.
          </div>
          {ENGINES.map((e) => {
            const on = e === choice.engine;
            return (
              <div key={e} className="eng def" data-ui="tile" data-selected={on ? "" : undefined} data-engine={e} onClick={() => choice.setEngine(e)} data-prr={`${P}.engine.item`}>
                <EngineRadio on={on} prr={`${P}.engine.item.radio`} />
                <div style={{ flex: 1 }} data-prr={`${P}.engine.item.info`}>
                  <b data-prr={`${P}.engine.item.name`}>{ENGINE_LABEL[e]}</b>{" "}
                  {on && <span className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${P}.engine.item.badge`}>selected</span>}
                  <div data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.engine.item.detail`}>
                    <EngineDetail engine={e} status={choice.statusFor(e)} prr={`${P}.engine.item`} usesSubscription={e === "claude-code"} checking={recheck.busy} />
                  </div>
                </div>
                {modelChip(e)}
              </div>
            );
          })}
        </div>
      </div>

      <div className="card" data-ui="card" data-prr={`${P}.setup`}>
        <div className="ch" data-ui="card-header" data-prr={`${P}.setup.header`}>
          <h2 data-prr={`${P}.setup.header.title`}>Where the CLIs live</h2>
        </div>
        <div className="cb" data-prr={`${P}.setup.body`}>
          <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr={`${P}.setup.help`}>
            Use this when you have more than one install (say <span className="mono" data-prr={`${P}.setup.help.code`}>claude</span> and <span className="mono" data-prr={`${P}.setup.help.code2`}>claude2</span>) or a separate config folder. Leave empty for the usual lookup. Shell aliases do not work here: give the real path or a name on your PATH. Saving checks the engines again.
          </div>
          {ENGINES.map((e) => (
            <EngineSetupRows key={e} engine={e} />
          ))}
        </div>
      </div>

      <div className="card" data-ui="card" data-prr={`${P}.runs`}>
        <div className="ch" data-ui="card-header" data-prr={`${P}.runs.header`}>
          <h2 data-prr={`${P}.runs.header.title`}>Runs</h2>
        </div>
        <div className="cb" data-prr={`${P}.runs.body`}>
          <div className="banner info" style={{ display: "block", border: 0, borderRadius: 10, lineHeight: 1.7 }} data-ui="banner" data-tone="info" data-author="ai" data-prr={`${P}.runs.notice`}>
            AI reviews never start by themselves. You start them with <span className="kbd" data-ui="keycap" data-prr={`${P}.runs.notice.key`}>⇧I</span> on a PR or on selected PRs in the inbox, and prr always asks you to confirm first, also for one PR.
          </div>
          <div className="opt" data-prr={`${P}.runs.verify`}>
            <div className="d" data-prr={`${P}.runs.verify.text`}>
              Verify pass
              <small data-text="secondary" data-prr={`${P}.runs.verify.hint`}>A second run re-checks every finding.</small>
            </div>
            <Switch on={ai.verify} onChange={(v) => update((a) => ({ ...a, verify: v }))} label="Verify pass" prr={`${P}.runs.verify.toggle`} />
          </div>
          <div className="opt" data-prr={`${P}.runs.concurrent`}>
            <label className="d" htmlFor={`${P}.runs.concurrent.select`} data-prr={`${P}.runs.concurrent.text`}>Max concurrent runs</label>
            <select
              id={`${P}.runs.concurrent.select`}
              className="chip filter"
              data-ui="select"
              value={ai.maxConcurrent}
              onChange={(e) => update((a) => ({ ...a, maxConcurrent: Number(e.target.value) }))}
              data-prr={`${P}.runs.concurrent.select`}
            >
              {MAX_CONCURRENT.map((n) => (
                <option key={n} value={n} data-prr={`${P}.runs.concurrent.select.option`}>{n}</option>
              ))}
            </select>
          </div>
          <div className="opt" data-prr={`${P}.runs.handover`}>
            <div className="d" data-prr={`${P}.runs.handover.text`}>
              Hand over to the other engine at a usage limit
              <small data-text="secondary" data-prr={`${P}.runs.handover.hint`}>Off by default. Without it, the run stops and you choose what to do.</small>
            </div>
            <Switch on={ai.handOver} onChange={(v) => update((a) => ({ ...a, handOver: v }))} label="Hand over to the other engine at a usage limit" prr={`${P}.runs.handover.toggle`} />
          </div>
          <div className="opt" data-prr={`${P}.runs.mcp`}>
            <div className="d" data-prr={`${P}.runs.mcp.text`}>
              Claude: ignore my MCP servers
              <small data-text="secondary" data-prr={`${P}.runs.mcp.hint`}>Runs Claude Code with <span className="mono" data-prr={`${P}.runs.mcp.hint.code`}>--strict-mcp-config</span>, so your own MCP servers are not loaded in AI runs. On by default.</small>
            </div>
            <Switch on={ai.claudeStrictMcp} onChange={(v) => update((a) => ({ ...a, claudeStrictMcp: v }))} label="Claude: ignore my MCP servers (--strict-mcp-config)" prr={`${P}.runs.mcp.toggle`} />
          </div>
        </div>
      </div>

      <div className="card" data-ui="card" data-prr={`${P}.limits`}>
        <div className="ch" data-ui="card-header" data-prr={`${P}.limits.header`}>
          <h2 data-prr={`${P}.limits.header.title`}>Run limits</h2>
        </div>
        <div className="cb" data-prr={`${P}.limits.body`}>
          <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr={`${P}.limits.help`}>
            A run stops at the first limit it reaches. There is no daily cap.
          </div>
          <NumberField label="Review: max turns" value={ai.limits.reviewTurns} min={1} max={10000} unit="turns" onCommit={limit("reviewTurns")} prr={`${P}.limits.review-turns`} />
          <NumberField label="Review: max time" value={ai.limits.reviewMinutes} min={1} max={10000} unit="minutes" onCommit={limit("reviewMinutes")} prr={`${P}.limits.review-minutes`} />
          <NumberField label="Chat: max turns" value={ai.limits.chatTurns} min={1} max={10000} unit="turns" onCommit={limit("chatTurns")} prr={`${P}.limits.chat-turns`} />
          <NumberField label="Chat: max time" value={ai.limits.chatMinutes} min={1} max={10000} unit="minutes" onCommit={limit("chatMinutes")} prr={`${P}.limits.chat-minutes`} />
        </div>
      </div>
    </>
  );
}
