import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { EnginesStatus } from "../../generated/EnginesStatus";
import { enginesOk, stubAiServer } from "../../test/aiHarness";
import { baseAi } from "../../test/harness";
import { expectAllHooked } from "../../test/hooks";
import { StepAi } from "./StepAi";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function setup(engines: EnginesStatus = enginesOk) {
  const server = stubAiServer({ engines });
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  // Settings are loaded before the step shows in the real app.
  queryClient.setQueryData(["settings"], server.settings());
  render(
    <QueryClientProvider client={queryClient}>
      <StepAi accounts={[{ forge: "github", login: "octo" }]} repoCount={2} />
    </QueryClientProvider>,
  );
  return server;
}

const items = () => [...document.querySelectorAll<HTMLElement>('[data-prr="connect-ai.engines.item"]')];

describe("connect step 3: AI engines", () => {
  it("shows the Bitbucket badge for a Bitbucket login and no GitHub one", async () => {
    const server = stubAiServer({ engines: enginesOk });
    const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    queryClient.setQueryData(["settings"], server.settings());
    render(
      <QueryClientProvider client={queryClient}>
        <StepAi accounts={[{ forge: "bitbucket", login: "ianw" }]} repoCount={1} />
      </QueryClientProvider>,
    );
    const row = (await screen.findByText("ianw · connected")).closest(".row") as HTMLElement;
    expect(within(row).getByRole("img", { name: "Bitbucket" })).toBeInTheDocument();
    expect(within(row).queryByRole("img", { name: "GitHub" })).toBeNull();
  });

  it("shows one row per connected forge, and the GitHub hint with none", async () => {
    const server = stubAiServer({ engines: enginesOk });
    const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    queryClient.setQueryData(["settings"], server.settings());
    const both = render(
      <QueryClientProvider client={queryClient}>
        <StepAi
          accounts={[
            { forge: "github", login: "octo" },
            { forge: "bitbucket", login: "ianw" },
          ]}
          repoCount={1}
        />
      </QueryClientProvider>,
    );
    const gh = (await screen.findByText("octo · connected")).closest(".row") as HTMLElement;
    const bb = screen.getByText("ianw · connected").closest(".row") as HTMLElement;
    expect(within(gh).getByRole("img", { name: "GitHub" })).toBeInTheDocument();
    expect(within(bb).getByRole("img", { name: "Bitbucket" })).toBeInTheDocument();
    both.unmount();
    render(
      <QueryClientProvider client={queryClient}>
        <StepAi accounts={[]} repoCount={0} />
      </QueryClientProvider>,
    );
    const none = (await screen.findByText("No GitHub account connected yet")).closest(".row") as HTMLElement;
    expect(within(none).getByRole("img", { name: "GitHub" })).toBeInTheDocument();
  });

  it("lists both engines with version and login state, Claude Code selected", async () => {
    setup();
    await waitFor(() => expect(items()[0]).toHaveTextContent("v2.1.4"));
    expect(items()).toHaveLength(2);
    expect(items()[0]).toHaveTextContent("logged in");
    expect(items()[0]).toHaveAttribute("data-selected");
    expect(items()[1]).toHaveTextContent("not logged in");
    expect(items()[1]).toHaveTextContent("codex login");
    expect(items()[1]).not.toHaveAttribute("data-selected");
    expectAllHooked(document.querySelector('[data-prr="connect-ai.content"]')!);
  });

  it("shows install help for a missing engine and links to the install docs", async () => {
    const missing: EnginesStatus = {
      ...enginesOk,
      engines: enginesOk.engines.map((e) => (e.engine === "codex" ? { ...e, detect: { installed: false, version: null, loggedIn: false, binary: null, error: null } } : e)),
    };
    setup(missing);
    await waitFor(() => expect(items()[1]).toHaveTextContent("not installed"));
    const links = screen.getAllByRole("link", { name: /Install docs/ });
    expect(links).toHaveLength(2);
    expect(links[1]).toHaveAttribute("href", expect.stringContaining("openai/codex"));
  });

  it("Re-check posts a refresh, also with the r key", async () => {
    const user = userEvent.setup();
    const { calls } = setup();
    await waitFor(() => expect(items()[0]).toHaveTextContent("v2.1.4"));
    await user.click(within(items()[0]!).getByRole("button", { name: /Re-check/ }));
    await waitFor(() => expect(calls.filter((c) => c.method === "POST" && c.path === "/api/ai/engines/refresh")).toHaveLength(1));
    await user.keyboard("r");
    await waitFor(() => expect(calls.filter((c) => c.path === "/api/ai/engines/refresh")).toHaveLength(2));
  });

  it("the selector saves the engine into settings.ai", async () => {
    const user = userEvent.setup();
    const { calls, settings } = setup();
    await waitFor(() => expect(items()[0]).toHaveTextContent("v2.1.4"));
    await screen.findByText("Claude Code is the default engine");
    const group = screen.getByRole("radiogroup", { name: "AI engine" });
    await user.click(within(group).getByRole("radio", { name: "Codex" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT" && c.path === "/api/settings")).toBe(true));
    expect(settings().ai).toEqual({ ...baseAi, engine: "codex" });
    await screen.findByText("Codex is the default engine");
  });
});
