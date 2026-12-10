import type { ReactNode } from "react";
import { ENGINE_LABEL, ENGINES } from "../api/aiChoice";
import type { EngineId } from "../generated/EngineId";
import type { EngineStatus } from "../generated/EngineStatus";

export const INSTALL_DOCS: Record<EngineId, string> = {
  "claude-code": "https://docs.claude.com/en/docs/claude-code/setup",
  codex: "https://github.com/openai/codex#installing-and-running-codex-cli",
};

export const LOGIN_COMMAND: Record<EngineId, string> = { "claude-code": "claude login", codex: "codex login" };

/** The engine picker (segmented control), as in `connect-ai.html` and `settings-ai.html`. */
export function EngineSegmented({
  value,
  onChange,
  prr,
  keyHint,
}: {
  value: EngineId;
  onChange: (e: EngineId) => void;
  prr: string;
  /** A key that switches to the other engine; shown as a keycap on the engine that is not selected. */
  keyHint?: string;
}) {
  return (
    <div className="engsel" role="radiogroup" aria-label="AI engine" style={{ width: "max-content" }} data-ui="segmented" data-prr={prr}>
      {ENGINES.map((e) => {
        const on = e === value;
        return (
          <span
            key={e}
            role="radio"
            aria-checked={on}
            tabIndex={0}
            className={on ? "on" : undefined}
            data-selected={on ? "" : undefined}
            data-ui="segment"
            onClick={() => onChange(e)}
            onKeyDown={(ev) => {
              if (ev.key === "Enter" || ev.key === " ") {
                ev.preventDefault();
                onChange(e);
              }
            }}
            data-prr={`${prr}.option`}
          >
            {ENGINE_LABEL[e]}
            {keyHint && !on && (
              <>
                {" "}
                <span className="kbd" data-ui="keycap" data-prr={`${prr}.key`}>{keyHint}</span>
              </>
            )}
          </span>
        );
      })}
    </div>
  );
}

/** One line of detect text: "Installed · v2.1.4 · logged in", or what to do. `prr` is the row's hook path. */
export function EngineDetail({ engine, status, prr, usesSubscription = false }: { engine: EngineId; status: EngineStatus | undefined; prr: string; usesSubscription?: boolean }) {
  if (!status) {
    return <span data-prr={`${prr}.detail.checking`}>Checking…</span>;
  }
  const d = status.detect;
  if (!d.installed) {
    return (
      <>
        <span data-ui="warn-text" style={{ color: "var(--warn)", fontWeight: 600 }} data-prr={`${prr}.warning`}>not installed</span>
        {" · see the install docs"}
      </>
    );
  }
  return (
    <>
      {d.version ? `v${d.version.replace(/^v/, "")}` : "Installed"}
      {" · "}
      {d.loggedIn ? (
        <span data-prr={`${prr}.state`}>logged in{usesSubscription ? " · uses your own subscription" : ""}</span>
      ) : (
        <>
          <span data-ui="warn-text" style={{ color: "var(--warn)", fontWeight: 600 }} data-prr={`${prr}.warning`}>not logged in</span>
          {" · run "}
          <span className="mono" data-prr={`${prr}.code`}>{LOGIN_COMMAND[engine]}</span>
        </>
      )}
    </>
  );
}

/** Radio dot of an engine tile. */
export function EngineRadio({ on, prr }: { on: boolean; prr: string }) {
  return <span className={`radio${on ? " on" : ""}`} data-ui="radio" data-checked={on ? "" : undefined} data-prr={prr} />;
}

/** A switch as in the settings mockups: `role="switch"`, thumb drawn by the theme. */
export function Switch({ on, onChange, label, prr, disabled }: { on: boolean; onChange?: (v: boolean) => void; label: string; prr: string; disabled?: boolean }): ReactNode {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      disabled={disabled}
      className={`toggle${on ? " on" : ""}`}
      data-ui="toggle"
      data-checked={on ? "" : undefined}
      data-disabled={disabled ? "" : undefined}
      onClick={() => onChange?.(!on)}
      data-prr={prr}
    />
  );
}
