import { QueryClient } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { render } from "@testing-library/react";
import { act } from "react";
import { vi } from "vitest";
import { LiveStore } from "../api/events";
import { App } from "../App";
import type { EnginesStatus } from "../generated/EnginesStatus";
import type { ServerEvent } from "../generated/ServerEvent";
import type { Settings } from "../generated/Settings";
import { makeRouter } from "../router";
import { baseSettings, baseState, checkoutDefaults, emptyInbox, FakeEventSource } from "./harness";

export const enginesOk: EnginesStatus = {
  engines: [
    {
      engine: "claude-code",
      detect: { installed: true, version: "2.1.4", loggedIn: true, binary: "/usr/bin/claude", error: null },
      models: [
        { value: null, label: "Default" },
        { value: "sonnet", label: "Sonnet" },
        { value: "opus", label: "Opus" },
      ],
      paused: false,
      pausedUntil: null,
      pauseReason: null,
      running: 0,
      queued: 0,
      pathCandidates: [
        { name: "claude", path: "/usr/bin/claude" },
        { name: "claude2", path: "/opt/bin/claude2" },
      ],
    },
    {
      engine: "codex",
      detect: { installed: true, version: "0.9.2", loggedIn: false, binary: "/usr/bin/codex", error: null },
      models: [
        { value: null, label: "Default" },
        { value: "gpt-5", label: "GPT-5" },
      ],
      paused: false,
      pausedUntil: null,
      pauseReason: null,
      running: 0,
      queued: 0,
      pathCandidates: [],
    },
  ],
  pausedAll: false,
  runsToday: 3,
};

export interface AiRender {
  calls: Array<{ method: string; path: string; body: unknown }>;
  emit: (ev: ServerEvent) => void;
  /** The settings as the fake server holds them (changes with every PUT). */
  settings: () => Settings;
  utils: ReturnType<typeof render>;
}

export interface AiServerOpts {
  settings?: Partial<Settings>;
  engines?: EnginesStatus;
  watched?: Array<{ forge: "github" | "bitbucket"; owner: string; name: string }>;
  extra?: (method: string, path: string, body: unknown) => unknown | undefined;
}

/** Stubs `fetch` and `EventSource` with a fake server that knows settings, the AI engines and the watched repos. */
export function stubAiServer(opts: AiServerOpts = {}) {
  const calls: AiRender["calls"] = [];
  let settings: Settings = { ...baseSettings, ...opts.settings };
  const engines = opts.engines ?? enginesOk;
  FakeEventSource.instances = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, path, body });
      let data: unknown = checkoutDefaults(method, path) ?? {};
      const extra = opts.extra?.(method, path, body);
      if (extra !== undefined) data = extra;
      else if (method === "GET" && path === "/api/state") data = { ...baseState, settings };
      else if (method === "GET" && path === "/api/inbox") data = emptyInbox;
      else if (method === "GET" && path === "/api/watched-repos") data = (opts.watched ?? []).map((r) => ({ ...r, enabled: true }));
      else if (method === "GET" && path === "/api/settings") data = settings;
      else if (method === "PUT" && path === "/api/settings") {
        settings = body as Settings;
        data = settings;
      } else if (method === "GET" && path === "/api/ai/engines") data = engines;
      else if (method === "POST" && path === "/api/ai/engines/refresh") data = engines;
      return new Response(JSON.stringify(data), { status: 200, headers: { "content-type": "application/json" } });
    }),
  );
  return { calls, settings: () => settings };
}

/** Renders the app against the fake server of `stubAiServer`. */
export function renderAi(opts: AiServerOpts & { path?: string } = {}): AiRender {
  const { calls, settings } = stubAiServer(opts);
  const router = makeRouter(createMemoryHistory({ initialEntries: [opts.path ?? "/inbox"] }));
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const utils = render(<App router={router} queryClient={queryClient} live={new LiveStore()} />);
  return {
    calls,
    utils,
    settings,
    emit: (ev) => {
      const src = FakeEventSource.instances.at(-1);
      act(() => {
        src?.onmessage?.(new MessageEvent("message", { data: JSON.stringify(ev) }));
      });
    },
  };
}
