import { useEffect } from "react";
import { useRefreshEngines } from "../../api/ai";
import { ENGINE_LABEL, ENGINES, useAiEngineChoice } from "../../api/aiChoice";
import { EngineDetail, EngineRadio, EngineSegmented, INSTALL_DOCS } from "../../components/AiEngineParts";
import { isTypingTarget } from "../../keys/scopes";
import { ForgeBadge } from "./ForgeBadge";

const P = "connect-ai";

/** Connect step 3: detect Claude Code and Codex, re-check, install links and the engine selector (`connect-ai.html`). */
export function StepAi({ login, repoCount, error }: { login?: string; repoCount: number; error?: string }) {
  const choice = useAiEngineChoice();
  const recheck = useRefreshEngines();
  const { mutate } = recheck;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "r" || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey || e.repeat || isTypingTarget(e.target)) return;
      e.preventDefault();
      mutate();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [mutate]);

  return (
    <div className="wi" data-prr={`${P}.content`}>
      <div data-prr={`${P}.intro`}>
        <h1 data-prr={`${P}.intro.title`}>Check your AI engines</h1>
        <div data-text="secondary" style={{ marginTop: 3, fontSize: 13 }} data-prr={`${P}.intro.text`}>
          prr runs the Claude Code and Codex command line tools you already have, on your own login. The AI never posts, approves or merges, and it never starts by itself.
        </div>
      </div>

      <div className="two ai" data-prr={`${P}.layout`}>
        <div className="card" data-ui="card" data-prr={`${P}.engines`}>
          <div className="ch" data-ui="card-header" data-prr={`${P}.engines.header`}>
            <h2 data-prr={`${P}.engines.header.title`}>Engines found on this machine</h2>
          </div>
          <div className="cb" data-prr={`${P}.engines.body`}>
            {ENGINES.map((e) => {
              const on = e === choice.engine;
              return (
                <div
                  key={e}
                  className="eng"
                  data-ui="tile"
                  data-selected={on ? "" : undefined}
                  data-engine={e}
                  onClick={() => choice.setEngine(e)}
                  data-prr={`${P}.engines.item`}
                >
                  <EngineRadio on={on} prr={`${P}.engines.item.radio`} />
                  <div style={{ flex: 1 }} data-prr={`${P}.engines.item.info`}>
                    <b data-prr={`${P}.engines.item.name`}>{ENGINE_LABEL[e]}</b>{" "}
                    {e === "claude-code" && <span className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${P}.engines.item.badge`}>default</span>}
                    <div data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.engines.item.detail`}>
                      <EngineDetail engine={e} status={choice.statusFor(e)} prr={`${P}.engines.item`} usesSubscription />
                    </div>
                  </div>
                  <div className="acts" data-prr={`${P}.engines.item.actions`}>
                    <a href={INSTALL_DOCS[e]} target="_blank" rel="noreferrer" data-ui="link" style={{ fontSize: 12 }} onClick={(ev) => ev.stopPropagation()} data-prr={`${P}.engines.item.docs`}>
                      Install docs ↗
                    </a>
                    <button
                      type="button"
                      className="btn sm"
                      data-ui="button"
                      data-size="sm"
                      disabled={recheck.isPending}
                      onClick={(ev) => {
                        ev.stopPropagation();
                        recheck.mutate();
                      }}
                      data-prr={`${P}.engines.item.recheck`}
                    >
                      Re-check <span className="kbd" data-ui="keycap" data-prr={`${P}.engines.item.recheck.key`}>r</span>
                    </button>
                  </div>
                </div>
              );
            })}
            {recheck.isError && (
              <div data-ui="notice" data-tone="bad" style={{ padding: "6px 8px", fontSize: 12 }} data-prr={`${P}.engines.error`}>
                <b data-prr={`${P}.engines.error.title`}>Could not check the engines.</b> {recheck.error.message}
              </div>
            )}
            <div className="field" data-prr={`${P}.engines.select`}>
              <label data-ui="field-label" data-prr={`${P}.engines.select.label`}>Engine used for AI reviews and chat</label>
              <EngineSegmented value={choice.engine} onChange={choice.setEngine} prr={`${P}.engines.select.options`} />
            </div>
            <div data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.engines.help`}>
              The engine you pick later in the inbox, in a PR or in chat is remembered and used next time.
            </div>
          </div>
        </div>

        <div className="card" data-ui="card" data-prr={`${P}.summary`}>
          <div className="ch" data-ui="card-header" data-prr={`${P}.summary.header`}>
            <h2 data-prr={`${P}.summary.header.title`}>Ready to start</h2>
          </div>
          <div className="cb" data-prr={`${P}.summary.body`}>
            <div className="sum" data-prr={`${P}.summary.list`}>
              <div className="row" data-prr={`${P}.summary.row`}>
                <ForgeBadge forge="gh" prr={`${P}.summary.row.forge`} />
                <span data-prr={`${P}.summary.row.text`}>{login ? `${login} · connected` : "No GitHub account connected yet"}</span>
              </div>
              <div className="row" data-prr={`${P}.summary.row`}>
                <span data-prr={`${P}.summary.row.text`}>{repoCount} {repoCount === 1 ? "repo" : "repos"} watched</span>
              </div>
              <div className="row" data-prr={`${P}.summary.row`}>
                <span className="chip ai" data-ui="chip" data-tone="ai" data-prr={`${P}.summary.row.badge`}>AI</span>
                <span data-prr={`${P}.summary.row.text`}>{ENGINE_LABEL[choice.engine]} is the default engine</span>
              </div>
            </div>
            <div data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.summary.note`}>
              Finish opens the inbox and starts the first sync. You can change everything later in Settings.
            </div>
            {error && (
              <div data-ui="notice" data-tone="bad" style={{ padding: "6px 8px", fontSize: 12 }} data-prr={`${P}.summary.error`}>
                <b data-prr={`${P}.summary.error.title`}>Could not finish.</b> {error}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
