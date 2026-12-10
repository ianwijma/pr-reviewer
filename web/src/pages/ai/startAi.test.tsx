import { cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { Settings } from "../../generated/Settings";
import { uiStore } from "../../keys/ui";
import { renderAi } from "../../test/aiHarness";
import { baseAi } from "../../test/harness";
import { expectAllHooked } from "../../test/hooks";
import { makePr } from "../inbox/testkit";
import { aiExtra, job, type AiFixture } from "./testkit";

beforeAll(() => {
  // jsdom has no layout: give every element a size so the virtual list renders rows.
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 600 });
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 1000 });
});

afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
});

const prs = [makePr(1), makePr(2), makePr(3)];
const key = (n: number) => `github:github.com:acme:web:${n}`;

async function openFromInbox(fixture: AiFixture = {}, settings?: Partial<Settings>) {
  const r = renderAi({ path: "/inbox", settings, extra: aiExtra({ prs, ...fixture }) });
  const button = await screen.findByRole("button", { name: /Start AI review/ });
  await waitFor(() => expect(button).not.toBeDisabled());
  return { ...r, button };
}

const dialog = () => screen.findByRole("dialog", { name: "Start AI review" });
const posts = (calls: Array<{ method: string; path: string; body: unknown }>) =>
  calls.filter((c) => c.method === "POST" && c.path === "/api/ai/reviews").map((c) => c.body as Record<string, unknown>);

describe("start AI review confirm", () => {
  it("lists the PRs, the context line, the never-posts line and a plain runs-today count", async () => {
    const user = userEvent.setup();
    const { button } = await openFromInbox();
    await user.click(button);
    const d = await dialog();
    expect(within(d).getByText("Start AI review for 3 PRs?")).toBeInTheDocument();
    expect(d.querySelectorAll('[data-prr="ai-confirm.prs.list.item"]')).toHaveLength(3);
    expect(within(d).getByText("API only, no checkout")).toBeInTheDocument();
    expect(within(d).getByText(/It never posts, approves or merges/)).toBeInTheDocument();
    // decision 111: a plain count, no cap
    await waitFor(() => expect(within(d).getByText("3 runs today")).toBeInTheDocument());
    expect(d.textContent).not.toMatch(/of 60/);
    expectAllHooked(d);
  });

  it("starts the ticked PRs when some are selected, the whole list otherwise", async () => {
    const user = userEvent.setup();
    const { button } = await openFromInbox();
    await user.click(await screen.findByRole("checkbox", { name: "Select acme/web #2" }));
    await user.click(await screen.findByRole("checkbox", { name: "Select acme/web #3" }));
    await waitFor(() => expect(screen.getByText("2 selected")).toBeInTheDocument());
    await user.click(button);
    const d = await dialog();
    expect(within(d).getByText("Start AI review for 2 PRs?")).toBeInTheDocument();
    expect(within(d).queryByText("PR number 1")).toBeNull();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Start AI review" })).toBeNull());
    // untick both: back to the whole list
    await user.click(screen.getByRole("checkbox", { name: "Select acme/web #2" }));
    await user.click(screen.getByRole("checkbox", { name: "Select acme/web #3" }));
    await user.click(button);
    expect(await screen.findByText("Start AI review for 3 PRs?")).toBeInTheDocument();
  });

  it("Mod+Enter starts, sends the engine and origin, and shows what was queued and skipped", async () => {
    const user = userEvent.setup();
    const { button, calls } = await openFromInbox({
      start: {
        queued: [{ prKey: key(1), id: 7 }],
        skipped: [{ prKey: key(2), reason: "queued" }, { prKey: key(3), reason: "already-reviewed" }],
      },
    });
    await user.click(button);
    const d = await dialog();
    fireEvent.keyDown(d, { key: "Enter", code: "Enter", ctrlKey: true });
    await waitFor(() => expect(posts(calls)).toHaveLength(1));
    expect(posts(calls)[0]).toMatchObject({ prKeys: [key(1), key(2), key(3)], engine: "claude-code", origin: "list", rerun: [] });
    expect(await within(d).findByText("1 review queued")).toBeInTheDocument();
    expect(within(d).getByText("2 skipped")).toBeInTheDocument();
    expect(within(d).getByText("already queued or running at this head")).toBeInTheDocument();
    expect(within(d).getByText("already reviewed at this head")).toBeInTheDocument();
    expectAllHooked(d);
  });

  it("Esc cancels without starting", async () => {
    const user = userEvent.setup();
    const { button, calls } = await openFromInbox();
    await user.click(button);
    await dialog();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Start AI review" })).toBeNull());
    expect(posts(calls)).toHaveLength(0);
  });

  it("lists PRs already reviewed at this head, skips them, and sends the Run again ticks as rerun", async () => {
    const user = userEvent.setup();
    const { button, calls } = await openFromInbox({ jobs: [job(1, { prKey: key(1), headSha: "sha1" })] });
    await user.click(button);
    const d = await dialog();
    const list = await within(d).findByText(/Already reviewed at this head \(1\)/);
    expect(list).toBeInTheDocument();
    // a review of an older head does not count
    expect(within(d).queryByRole("checkbox", { name: "Run again acme/web #2" })).toBeNull();
    await user.click(within(d).getByRole("button", { name: /Start AI review/ }));
    await waitFor(() => expect(posts(calls)).toHaveLength(1));
    expect(posts(calls)[0]!.rerun).toEqual([]);
  });

  it("Run again tick is sent as rerun", async () => {
    const user = userEvent.setup();
    const { button, calls } = await openFromInbox({ jobs: [job(1, { prKey: key(1), headSha: "sha1" })] });
    await user.click(button);
    const d = await dialog();
    await user.click(await within(d).findByRole("checkbox", { name: "Run again acme/web #1" }));
    await user.click(within(d).getByRole("button", { name: /Start AI review/ }));
    await waitFor(() => expect(posts(calls)).toHaveLength(1));
    expect(posts(calls)[0]!.rerun).toEqual([key(1)]);
  });

  it("disables start when every PR was reviewed and nothing is ticked", async () => {
    const user = userEvent.setup();
    const { calls } = await openFromInbox({ jobs: [job(1, { prKey: key(1), headSha: "sha1" })], prs: [makePr(1)] });
    await user.click(screen.getByRole("button", { name: /Start AI review/ }));
    const d = await dialog();
    await within(d).findByRole("checkbox", { name: "Run again acme/web #1" });
    const start = within(d).getByRole("button", { name: /Start AI review/ });
    expect(start).toBeDisabled();
    await user.click(within(d).getByRole("checkbox", { name: "Run again acme/web #1" }));
    expect(start).not.toBeDisabled();
    expect(posts(calls)).toHaveLength(0);
  });

  it("starts on the saved engine and model, and remembers a changed pick", async () => {
    const user = userEvent.setup();
    const { button, calls, settings } = await openFromInbox({}, { ai: { ...baseAi, models: { claudeCode: "sonnet" } } });
    await user.click(button);
    const d = await dialog();
    const model = (await within(d).findByLabelText("Model")) as HTMLSelectElement;
    await waitFor(() => expect(model.value).toBe("sonnet"));
    await user.selectOptions(model, "opus");
    await user.click(within(d).getByRole("button", { name: /Start AI review/ }));
    await waitFor(() => expect(posts(calls)).toHaveLength(1));
    expect(posts(calls)[0]).toMatchObject({ engine: "claude-code", model: "opus" });
    await waitFor(() => expect(settings().ai.models).toEqual({ claudeCode: "opus" }));
    expect(settings().ai.engine).toBe("claude-code");
  });

  it("can choose Default over a remembered model: no model is sent and Default is remembered (B3)", async () => {
    const user = userEvent.setup();
    const { button, calls, settings } = await openFromInbox({}, { ai: { ...baseAi, models: { claudeCode: "sonnet" } } });
    await user.click(button);
    const d = await dialog();
    const model = (await within(d).findByLabelText("Model")) as HTMLSelectElement;
    await waitFor(() => expect(model.value).toBe("sonnet"));
    await user.selectOptions(model, "");
    expect(model.value).toBe("");
    await user.click(within(d).getByRole("button", { name: /Start AI review/ }));
    await waitFor(() => expect(posts(calls)).toHaveLength(1));
    expect(posts(calls)[0]).not.toHaveProperty("model");
    await waitFor(() => expect(settings().ai.models.claudeCode ?? null).toBeNull());
  });

  it("Alt+E switches the engine; a logged-out engine disables start with the reason", async () => {
    const user = userEvent.setup();
    const { button, calls } = await openFromInbox();
    await user.click(button);
    const d = await dialog();
    const group = within(d).getByRole("radiogroup", { name: "AI engine" });
    expect(within(group).getByRole("radio", { name: "Claude Code" })).toHaveAttribute("aria-checked", "true");
    fireEvent.keyDown(d, { key: "e", code: "KeyE", altKey: true });
    await waitFor(() => expect(within(group).getByRole("radio", { name: "Codex" })).toHaveAttribute("aria-checked", "true"));
    expect(await within(d).findByText("Codex is not logged in")).toBeInTheDocument();
    const start = within(d).getByRole("button", { name: /Start AI review/ });
    expect(start).toBeDisabled();
    fireEvent.keyDown(d, { key: "Enter", code: "Enter", ctrlKey: true });
    expect(posts(calls)).toHaveLength(0);
  });

  it("warns about committed credentials per PR with the file list and never a value", async () => {
    const user = userEvent.setup();
    const { button } = await openFromInbox({
      secrets: { [key(2)]: [{ path: "config/.env", line: 3, kind: "aws-access-key" }, { path: "config/.env", line: 9, kind: "github-token" }] },
    });
    await user.click(button);
    const d = await dialog();
    const warn = await within(d).findByText("This PR seems to contain committed credentials");
    const note = warn.closest('[data-prr="ai-confirm.prs.list.item.secrets"]')!;
    expect(note).toHaveTextContent("config/.env");
    expect(d.querySelectorAll('[data-prr="ai-confirm.prs.list.item.secrets"]')).toHaveLength(1);
    expect(note.closest('[data-prr="ai-confirm.prs.list.item"]')).toHaveTextContent("acme/web #2");
  });
});
