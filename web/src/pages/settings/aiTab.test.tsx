import { cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { uiStore } from "../../keys/ui";
import { renderAi } from "../../test/aiHarness";
import { baseAi, baseSettings } from "../../test/harness";
import { expectAllHooked } from "../../test/hooks";

afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
});

async function openTab(tab: string, opts: Parameters<typeof renderAi>[0] = {}) {
  const r = renderAi({ path: `/settings/${tab}`, ...opts });
  await waitFor(() => expect(document.querySelector(`[data-prr="settings.content"][data-tab="${tab}"]`)).not.toBeNull());
  return r;
}

const puts = (calls: Array<{ method: string; path: string; body: unknown }>) =>
  calls.filter((c) => c.method === "PUT" && c.path === "/api/settings").map((c) => (c.body as typeof baseSettings).ai);

describe("settings > AI engines", () => {
  it("shows both engines with their state and every control hooked", async () => {
    await openTab("ai");
    const items = await waitFor(() => {
      const found = document.querySelectorAll('[data-prr="settings.ai.engine.item"]');
      expect(found).toHaveLength(2);
      return found;
    });
    await waitFor(() => expect(items[0]).toHaveTextContent("v2.1.4"));
    expect(items[0]).toHaveTextContent("logged in");
    expect(items[1]).toHaveTextContent("not logged in");
    expect(items[1]).toHaveTextContent("codex login");
    expect(items[0]).toHaveAttribute("data-selected");
    expectAllHooked(document.querySelector('[data-prr="settings.content"]')!);
  });

  it("Re-check shows Checking… while it runs, then an inline result line that stays", async () => {
    const user = userEvent.setup();
    const { calls } = await openTab("ai");
    const btn = await screen.findByRole("button", { name: /Re-check/ });
    const status = document.querySelector('[data-prr="settings.ai.engine.header.result"]')!;
    expect(status).toHaveAttribute("role", "status");
    expect(status).toHaveTextContent("");
    await user.click(btn);
    const busy = await screen.findByRole("button", { name: /Checking…/ });
    expect(busy).toHaveAttribute("aria-busy", "true");
    expect(busy).toBeEnabled();
    for (const item of document.querySelectorAll('[data-prr="settings.ai.engine.item"]')) expect(item).toHaveTextContent("Checking…");
    await waitFor(() => expect(status).toHaveTextContent("Checked just now: Claude Code ready (v2.1.4) · Codex not logged in"));
    expect(screen.getByRole("button", { name: /Re-check/ })).toHaveAttribute("aria-busy", "false");
    expect(calls.filter((c) => c.path === "/api/ai/engines/refresh")).toHaveLength(1);
  });

  it("Re-check shows the error message when the check fails", async () => {
    const user = userEvent.setup();
    const { calls } = await openTab("ai");
    const btn = await screen.findByRole("button", { name: /Re-check/ });
    const real = globalThis.fetch;
    vi.stubGlobal("fetch", (input: RequestInfo | URL, init?: RequestInit) =>
      String(input).includes("/api/ai/engines/refresh")
        ? Promise.resolve(new Response("boom: cannot run claude", { status: 500 }))
        : real(input, init),
    );
    await user.click(btn);
    const status = document.querySelector('[data-prr="settings.ai.engine.header.result"]')!;
    await waitFor(() => expect(status).toHaveTextContent(/Could not check: .*boom/));
    expect(calls).toBeDefined();
  });

  it("where the CLIs live: detected dropdown, custom path and config folder save into settings.ai", async () => {
    const user = userEvent.setup();
    const { calls } = await openTab("ai");
    const detected = (await screen.findAllByLabelText("Detected on PATH"))[0] as HTMLSelectElement;
    await waitFor(() => expect(detected.options.length).toBe(3));
    expect([...detected.options].map((o) => o.value)).toEqual(["", "/usr/bin/claude", "/opt/bin/claude2"]);
    await user.selectOptions(detected, "/opt/bin/claude2");
    await waitFor(() => expect(puts(calls).at(-1)?.claude).toEqual({ binaryPath: "/opt/bin/claude2", configDir: null }));

    const [claudeBinary] = screen.getAllByLabelText("Custom path");
    await user.clear(claudeBinary!);
    await user.type(claudeBinary!, "~/bin/claude{Enter}");
    await waitFor(() => expect(puts(calls).at(-1)?.claude.binaryPath).toBe("~/bin/claude"));

    const [claudeConfig, codexConfig] = screen.getAllByLabelText("Config folder");
    await user.type(claudeConfig!, "~/.claude-work{Enter}");
    await waitFor(() => expect(puts(calls).at(-1)?.claude.configDir).toBe("~/.claude-work"));
    await user.type(codexConfig!, "/data/codex");
    await user.tab();
    await waitFor(() => expect(puts(calls).at(-1)?.codex).toEqual({ binaryPath: null, configDir: "/data/codex" }));
    // The binary in use comes from the status.
    expect(document.querySelector('[data-prr="settings.ai.setup.item.inuse.path"]')).toHaveTextContent("/usr/bin/claude");
    expectAllHooked(document.querySelector('[data-prr="settings.ai.setup"]')!);
  });

  it("model dropdown lists Default first and saves the pick per engine", async () => {
    const user = userEvent.setup();
    const { calls } = await openTab("ai");
    const select = (await screen.findByLabelText("Model for Claude Code")) as HTMLSelectElement;
    await waitFor(() => expect(select.options.length).toBe(3));
    expect([...select.options].map((o) => o.textContent)).toEqual(["Default", "Sonnet", "Opus"]);
    expect(select.value).toBe("");
    await user.selectOptions(select, "opus");
    await waitFor(() => expect(puts(calls)).toHaveLength(1));
    expect(puts(calls)[0]!.models).toEqual({ claudeCode: "opus" });
    // Back to Default drops the key.
    await user.selectOptions(select, "");
    await waitFor(() => expect(puts(calls)).toHaveLength(2));
    expect(puts(calls)[1]!.models).toEqual({});
  });

  it("run limit rows share one three-column layout with a framed number input (C7)", async () => {
    await openTab("ai");
    const rows = await waitFor(() => {
      const r = document.querySelectorAll('[data-prr="settings.ai.limits.body"] .numopt');
      expect(r).toHaveLength(4);
      return Array.from(r);
    });
    for (const row of rows) {
      const input = row.querySelector("input")!;
      expect(input).toHaveClass("numinp");
      expect(input).toHaveAttribute("data-surface", "well");
      expect(row.querySelector(".numunit")).not.toBeNull();
    }
  });

  it("picking Codex saves it as the engine", async () => {
    const user = userEvent.setup();
    const { calls } = await openTab("ai");
    await screen.findByLabelText("Model for Codex");
    const group = screen.getByRole("radiogroup", { name: "AI engine" });
    await user.click(within(group).getByRole("radio", { name: "Codex" }));
    await waitFor(() => expect(puts(calls).at(-1)?.engine).toBe("codex"));
  });

  it("MCP switch is on by default and saves claudeStrictMcp", async () => {
    const user = userEvent.setup();
    const { calls } = await openTab("ai");
    const sw = await screen.findByRole("switch", { name: /ignore my MCP servers/ });
    expect(sw).toHaveAttribute("aria-checked", "true");
    await user.click(sw);
    await waitFor(() => expect(puts(calls)).toHaveLength(1));
    expect(puts(calls)[0]!.claudeStrictMcp).toBe(false);
    await waitFor(() => expect(sw).toHaveAttribute("aria-checked", "false"));
  });

  it("hand-over is off by default; verify is on and saves ai.verify", async () => {
    const user = userEvent.setup();
    const { calls } = await openTab("ai");
    const hand = await screen.findByRole("switch", { name: /Hand over to the other engine/ });
    expect(hand).toHaveAttribute("aria-checked", "false");
    const verify = screen.getByRole("switch", { name: /Verify pass/ });
    expect(verify).toBeEnabled();
    expect(verify).toHaveAttribute("aria-checked", "true");
    await user.click(hand);
    await waitFor(() => expect(puts(calls)[0]?.handOver).toBe(true));
  });

  it("the verify switch saves ai.verify", async () => {
    const user = userEvent.setup();
    const { calls } = await openTab("ai");
    await user.click(await screen.findByRole("switch", { name: /Verify pass/ }));
    await waitFor(() => expect(puts(calls)[0]?.verify).toBe(false));
  });

  it("max concurrent runs saves the chosen number", async () => {
    const user = userEvent.setup();
    const { calls } = await openTab("ai");
    const select = await screen.findByLabelText("Max concurrent runs");
    expect(select).toHaveValue("2");
    await user.selectOptions(select, "4");
    await waitFor(() => expect(puts(calls)[0]?.maxConcurrent).toBe(4));
  });

  it("run limits save on Enter, and an invalid value goes back without saving", async () => {
    const user = userEvent.setup();
    const { calls } = await openTab("ai");
    const turns = (await screen.findByLabelText("Review: max turns")) as HTMLInputElement;
    expect(turns.value).toBe("60");
    await user.clear(turns);
    await user.type(turns, "80{Enter}");
    await waitFor(() => expect(puts(calls)).toHaveLength(1));
    expect(puts(calls)[0]!.limits).toEqual({ ...baseAi.limits, reviewTurns: 80 });

    const chat = (await screen.findByLabelText("Chat: max time")) as HTMLInputElement;
    await user.clear(chat);
    await user.type(chat, "0");
    await user.tab();
    await waitFor(() => expect(chat.value).toBe("10"));
    expect(puts(calls)).toHaveLength(1);
  });

  it("has no daily cap field", async () => {
    await openTab("ai");
    await screen.findByLabelText("Review: max turns");
    expect(screen.queryByText(/daily/i, { selector: "label, h2, b" })).toBeNull();
  });
});

describe("settings > repos > AI rules file", () => {
  const watched = [{ forge: "github" as const, owner: "acme", name: "api" }];

  it("is off by default and saves the switch under <forge>:<owner>/<repo>", async () => {
    const user = userEvent.setup();
    const { calls } = await openTab("repos", { watched });
    const sw = await screen.findByRole("switch", { name: "Send a rules file for acme/api" });
    expect(sw).toHaveAttribute("aria-checked", "false");
    expect(screen.getByLabelText("Rules file path for acme/api")).toBeDisabled();
    await user.click(sw);
    await waitFor(() => expect(puts(calls)).toHaveLength(1));
    expect(puts(calls)[0]!.rules).toEqual({ "github:acme/api": { enabled: true, path: "" } });
  });

  it("saves the path on Enter", async () => {
    const user = userEvent.setup();
    const { calls } = await openTab("repos", {
      watched,
      settings: { ai: { ...baseAi, rules: { "github:acme/api": { enabled: true, path: "" } } } },
    });
    const input = await screen.findByLabelText("Rules file path for acme/api");
    await waitFor(() => expect(input).toBeEnabled());
    await user.type(input, ".prr/rules.md{Enter}");
    await waitFor(() => expect(puts(calls)).toHaveLength(1));
    expect(puts(calls)[0]!.rules).toEqual({ "github:acme/api": { enabled: true, path: ".prr/rules.md" } });
    expectAllHooked(document.querySelector('[data-prr="settings.repos.ai-rules"]')!);
  });
});
