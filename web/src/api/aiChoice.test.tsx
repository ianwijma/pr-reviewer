import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { enginesOk, stubAiServer } from "../test/aiHarness";
import { baseAi, baseSettings } from "../test/harness";
import { engineProblem, useAiEngineChoice } from "./aiChoice";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function setup(settings = baseSettings) {
  const server = stubAiServer({ settings });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>;
  const hook = renderHook(() => useAiEngineChoice(), { wrapper });
  return { ...server, hook };
}

describe("useAiEngineChoice", () => {
  it("defaults to Claude Code with no model and lists models with Default first", async () => {
    const { hook } = setup();
    await waitFor(() => expect(hook.result.current.ready).toBe(true));
    await waitFor(() => expect(hook.result.current.statusFor("codex")).toBeDefined());
    const c = hook.result.current;
    expect(c.engine).toBe("claude-code");
    expect(c.model).toBeUndefined();
    expect(c.optionsFor("claude-code").map((o) => o.label)).toEqual(["Default", "Sonnet", "Opus"]);
    expect(c.problem).toBeNull();
  });

  it("reads the saved engine and model", async () => {
    const { hook } = setup({ ...baseSettings, ai: { ...baseAi, engine: "codex", models: { codex: "gpt-5" } } });
    await waitFor(() => expect(hook.result.current.engine).toBe("codex"));
    expect(hook.result.current.model).toBe("gpt-5");
    expect(hook.result.current.modelFor("claude-code")).toBeUndefined();
  });

  it("setEngine and setModel save into settings.ai and keep the other engine's model", async () => {
    const { hook, settings } = setup();
    await waitFor(() => expect(hook.result.current.ready).toBe(true));
    act(() => hook.result.current.setModel("claude-code", "opus"));
    act(() => hook.result.current.setEngine("codex"));
    await waitFor(() => expect(settings().ai.engine).toBe("codex"));
    expect(settings().ai.models).toEqual({ claudeCode: "opus" });
    await waitFor(() => expect(hook.result.current.engine).toBe("codex"));
    act(() => hook.result.current.setModel("claude-code", null));
    await waitFor(() => expect(settings().ai.models).toEqual({}));
  });

  it("remember saves engine and model in one write", async () => {
    const { hook, settings, calls } = setup();
    await waitFor(() => expect(hook.result.current.ready).toBe(true));
    act(() => hook.result.current.remember("codex", "gpt-5"));
    await waitFor(() => expect(settings().ai).toEqual({ ...baseAi, engine: "codex", models: { codex: "gpt-5" } }));
    expect(calls.filter((c) => c.method === "PUT")).toHaveLength(1);
  });

  it("problem names why the saved engine cannot run", async () => {
    const { hook } = setup({ ...baseSettings, ai: { ...baseAi, engine: "codex" } });
    await waitFor(() => expect(hook.result.current.problem).toBe("Codex is not logged in"));
  });
});

describe("engineProblem", () => {
  it("is null while unknown, and says not installed before not logged in", () => {
    expect(engineProblem(undefined)).toBeNull();
    const [claude, codex] = enginesOk.engines;
    expect(engineProblem({ ...codex!, detect: { installed: false, version: null, loggedIn: false, binary: null, error: null } })).toBe("Codex is not installed");
    expect(engineProblem(claude)).toBeNull();
  });
});
