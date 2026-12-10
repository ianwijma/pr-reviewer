import { useQueryClient } from "@tanstack/react-query";
import { useCallback } from "react";
import type { AiModels } from "../generated/AiModels";
import type { AiSettings } from "../generated/AiSettings";
import type { EngineId } from "../generated/EngineId";
import type { EngineStatus } from "../generated/EngineStatus";
import type { ModelOption } from "../generated/ModelOption";
import type { Settings } from "../generated/Settings";
import { useEngines } from "./ai";
import { queryKeys, useSaveSettings, useSettings } from "./hooks";

export const ENGINE_LABEL: Record<EngineId, string> = { "claude-code": "Claude Code", codex: "Codex" };
export const ENGINES: ReadonlyArray<EngineId> = ["claude-code", "codex"];

/** Field of `settings.ai.models` that holds the model of an engine. */
const modelField = (e: EngineId): keyof AiModels => (e === "claude-code" ? "claudeCode" : "codex");

/** Why an engine cannot start a run, or null when it can (decision 121; C15 disables the start button with this text). */
export function engineProblem(s: EngineStatus | undefined): string | null {
  if (!s) return null;
  if (!s.detect.installed) return `${ENGINE_LABEL[s.engine]} is not installed`;
  if (!s.detect.loggedIn) return `${ENGINE_LABEL[s.engine]} is not logged in`;
  return null;
}

/** `settings.ai` and a saver that changes it and leaves the rest of the settings as loaded. */
export function useAiSettings() {
  const qc = useQueryClient();
  const settings = useSettings();
  const save = useSaveSettings();
  const { mutate } = save;
  const update = useCallback(
    (next: (a: AiSettings) => AiSettings) => {
      // Read the cache, not the render: two quick changes must both land.
      const cur = qc.getQueryData<Settings>(queryKeys.settings);
      if (!cur?.ai) return;
      const merged: Settings = { ...cur, ai: next(cur.ai) };
      qc.setQueryData(queryKeys.settings, merged);
      mutate(merged, { onError: () => void qc.invalidateQueries({ queryKey: queryKeys.settings }) });
    },
    [qc, mutate],
  );
  return { ai: settings.data?.ai, update, saving: save.isPending, error: save.error };
}

export interface AiEngineChoice {
  /** The saved engine (default Claude Code until settings load). */
  engine: EngineId;
  /** The saved model of the saved engine; undefined means the CLI default. */
  model: string | undefined;
  /** Saved model of any engine. */
  modelFor: (e: EngineId) => string | undefined;
  /** Dropdown entries of an engine, first entry is "Default". */
  optionsFor: (e: EngineId) => ModelOption[];
  statusFor: (e: EngineId) => EngineStatus | undefined;
  /** Why the saved engine cannot run, or null. */
  problem: string | null;
  /** Save the engine as the last used one (decision 15). */
  setEngine: (e: EngineId) => void;
  /** Save the model of an engine; undefined or null means Default. */
  setModel: (e: EngineId, model: string | null | undefined) => void;
  /** Save both at once, e.g. when a confirm dialog starts a run. */
  remember: (e: EngineId, model: string | null | undefined) => void;
  ready: boolean;
}

/**
 * Last engine and model per engine, kept in `settings.ai.engine` and `settings.ai.models`. Shared by the
 * confirm dialog, the chat drawer and Settings > AI so they all start from the same choice.
 */
export function useAiEngineChoice(): AiEngineChoice {
  const engines = useEngines();
  const { ai, update: patch } = useAiSettings();
  const engine: EngineId = ai?.engine ?? "claude-code";

  const withModel = (a: AiSettings, e: EngineId, model: string | null | undefined): AiSettings => {
    const models: AiModels = { ...a.models };
    if (model) models[modelField(e)] = model;
    else delete models[modelField(e)];
    return { ...a, models };
  };

  // Defensive: an unexpected answer shape must not break the screen.
  const statusFor = (e: EngineId) => (engines.data?.engines ?? []).find((x) => x.engine === e);
  const modelFor = (e: EngineId) => ai?.models?.[modelField(e)];

  return {
    engine,
    model: modelFor(engine),
    modelFor,
    optionsFor: (e) => statusFor(e)?.models ?? [{ value: null, label: "Default" }],
    statusFor,
    problem: engineProblem(statusFor(engine)),
    setEngine: (e) => {
      if (e !== engine) patch((a) => ({ ...a, engine: e }));
    },
    setModel: (e, model) => patch((a) => withModel(a, e, model)),
    remember: (e, model) => patch((a) => withModel({ ...a, engine: e }, e, model)),
    ready: !!ai,
  };
}
