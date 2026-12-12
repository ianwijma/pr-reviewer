import { cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { uiStore } from "../../keys/ui";
import { expectAllHooked } from "../../test/hooks";
import { bbKey, bulkRun, ghKey, item, preview, renderBulk, step, target, type Call } from "./testkit";

afterEach(() => {
  cleanup();
  while (uiStore.closeTop());
  vi.unstubAllGlobals();
});

const dialog = () => screen.findByRole("dialog");
const hook = (d: HTMLElement, prr: string) => d.querySelector<HTMLElement>(`[data-prr="${prr}"]`);
const hooks = (d: HTMLElement, prr: string) => Array.from(d.querySelectorAll<HTMLElement>(`[data-prr="${prr}"]`));
const startCalls = (calls: Call[]) => calls.filter((c) => c.method === "POST" && c.path === "/api/bulk/runs");
const runButton = (d: HTMLElement) => hook(d, "bulk-confirm.footer.run") as HTMLButtonElement;
const keys = (n: number) => Array.from({ length: n }, (_, i) => ghKey(i + 1));
const many = (n: number) => preview({ targets: keys(n).map((_, i) => target(i + 1)), posting: { github: n, bitbucket: 0 } });

describe("bulk confirm form", () => {
  it("lists targets with forge, CI, risk, action and note, and the left-out list with reasons", async () => {
    renderBulk(
      { action: "approve", prKeys: [ghKey(1), bbKey(590), ghKey(9), ghKey(10)], clusterTitle: "Bump lodash" },
      {
        preview: preview({
          targets: [
            target(1, { note: "Done" }),
            target(590, { prKey: bbKey(590), forge: "bitbucket", repo: "payco/mobile", ci: "failure", risk: "high", note: "Snoozed" }),
          ],
          excluded: [
            { prKey: ghKey(9), reason: "ci_failing" },
            { prKey: ghKey(10), reason: "sensitive_path", detail: "infra/**" },
          ],
          posting: { github: 1, bitbucket: 1 },
        }),
      },
    );
    const d = await dialog();
    await screen.findByText("Approve 2 pull requests");
    const rows = hooks(d, "bulk-confirm.targets.table.row");
    expect(rows).toHaveLength(2);
    expect(rows[0]!.textContent).toContain("acme/web #1");
    expect(rows[0]!.textContent).toContain("Done");
    expect(rows[0]!.textContent).toContain("Approve");
    // Bitbucket approve also posts a note comment (decision 11); the note column says so next to the server note.
    expect(rows[1]!.textContent).toContain("payco/mobile #590");
    expect(rows[1]!.textContent).toContain("Snoozed · + note comment");
    expect(rows[1]!.textContent).toContain("High");
    expect(hook(d, "bulk-confirm.targets.label")!.textContent).toContain('cluster "Bump lodash"');
    expect(hook(d, "bulk-confirm.excluded.label")!.textContent).toBe("Left out (2) · cannot be forced in");
    const left = hooks(d, "bulk-confirm.excluded.item");
    expect(left.map((l) => hook(l, "bulk-confirm.excluded.item.reason")!.textContent)).toEqual(["CI failing", "Sensitive path: infra/**"]);
    // What will be posted, per forge.
    expect(hooks(d, "bulk-confirm.posts.item.text").map((t) => t.textContent)).toEqual([
      "1 approval, sent at a paced rate",
      "1 approval, each followed by the same short note as a comment",
    ]);
    expectAllHooked(d);
  });

  it("looks neutral for Approve and main for the other actions", async () => {
    renderBulk({ action: "approve", prKeys: keys(2) });
    const d = await dialog();
    await waitFor(() => expect(runButton(d)).not.toBeDisabled());
    expect(runButton(d).className).not.toContain("primary");
    expect(runButton(d).hasAttribute("data-variant")).toBe(false);
    cleanup();
    renderBulk({ action: "comment", prKeys: keys(2) });
    const d2 = await dialog();
    expect(runButton(d2).className).toContain("primary");
  });

  it("needs the typed phrase above 10 targets before it runs", async () => {
    const user = userEvent.setup();
    const { calls } = renderBulk(
      { action: "approve", prKeys: keys(11) },
      { preview: { ...many(11), confirmPhrase: "approve 11" } },
    );
    const d = await dialog();
    await screen.findByText("Approve 11 pull requests");
    expect(runButton(d)).toBeDisabled();
    const input = within(d).getByLabelText("Type the phrase to confirm");
    await user.type(input, "approve 10");
    expect(runButton(d)).toBeDisabled();
    await user.clear(input);
    await user.type(input, "approve 11");
    expect(runButton(d)).not.toBeDisabled();
    await user.click(runButton(d));
    await waitFor(() => expect(startCalls(calls)).toHaveLength(1));
    expect((startCalls(calls)[0]!.body as { confirm: string }).confirm).toBe("approve 11");
  });

  it("asks for the phrase of the action: request changes and comment too", async () => {
    renderBulk(
      { action: "request_changes", prKeys: keys(12) },
      { preview: { ...many(12), confirmPhrase: "request changes 12" } },
    );
    const d = await dialog();
    await screen.findByLabelText("Type the phrase to confirm");
    expect(hook(d, "bulk-confirm.typed.label.code")!.textContent).toBe("request changes 12");
  });

  it("sends the left-outs the dialog listed so the run can show them as held back", async () => {
    const user = userEvent.setup();
    const { calls } = renderBulk(
      { action: "approve", prKeys: [ghKey(1), ghKey(9), ghKey(10)] },
      {
        preview: preview({
          targets: [target(1)],
          excluded: [
            { prKey: ghKey(9), reason: "ci_failing" },
            { prKey: ghKey(10), reason: "sensitive_path", detail: "infra/**" },
          ],
        }),
      },
    );
    const d = await dialog();
    await waitFor(() => expect(runButton(d)).not.toBeDisabled());
    await user.click(runButton(d));
    await waitFor(() => expect(startCalls(calls)).toHaveLength(1));
    expect((startCalls(calls)[0]!.body as { leftOut: unknown }).leftOut).toEqual([
      { prKey: ghKey(9), reason: "ci_failing" },
      { prKey: ghKey(10), reason: "sensitive_path" },
    ]);
  });

  it("needs no phrase for ten or fewer targets and says so", async () => {
    const { calls } = renderBulk({ action: "approve", prKeys: keys(2) });
    const d = await dialog();
    await waitFor(() => expect(runButton(d)).not.toBeDisabled());
    expect(hook(d, "bulk-confirm.typed.label")!.textContent).toContain("Not needed for 2");
    expect(within(d).queryByLabelText("Type the phrase to confirm")).toBeNull();
    expect(startCalls(calls)).toHaveLength(0);
  });

  it("runs on Mod+Enter and sends the targets with their heads and the shared comment", async () => {
    const user = userEvent.setup();
    const { calls } = renderBulk({ action: "approve", prKeys: keys(2), clusterId: 4 });
    const d = await dialog();
    await waitFor(() => expect(runButton(d)).not.toBeDisabled());
    await user.type(within(d).getByLabelText("Shared comment"), "Patch bump reviewed");
    expect(hook(d, "bulk-confirm.comment.input.disclosure")!.textContent).toBe("Posted with prr · AI-assisted review");
    fireEvent.keyDown(d, { key: "Enter", ctrlKey: true });
    await waitFor(() => expect(startCalls(calls)).toHaveLength(1));
    expect(startCalls(calls)[0]!.body).toEqual({
      action: "approve",
      clusterId: 4,
      targets: [
        { prKey: ghKey(1), headSha: "sha1" },
        { prKey: ghKey(2), headSha: "sha2" },
      ],
      leftOut: [],
      body: "Patch bump reviewed",
    });
  });

  it("does not run on Mod+Enter while a phrase is missing", async () => {
    const { calls } = renderBulk({ action: "approve", prKeys: keys(11) }, { preview: { ...many(11), confirmPhrase: "approve 11" } });
    const d = await dialog();
    await screen.findByLabelText("Type the phrase to confirm");
    fireEvent.keyDown(d, { key: "Enter", ctrlKey: true });
    await new Promise((r) => setTimeout(r, 20));
    expect(startCalls(calls)).toHaveLength(0);
  });

  it("closes on Esc", async () => {
    const { onClose } = renderBulk({ action: "approve", prKeys: keys(2) });
    const d = await dialog();
    fireEvent.keyDown(d, { key: "Escape" });
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it.each(["request_changes", "comment"] as const)("requires a comment for %s", async (action) => {
    const user = userEvent.setup();
    const { calls } = renderBulk({ action, prKeys: keys(2) });
    const d = await dialog();
    await screen.findByLabelText("Shared comment");
    expect(runButton(d)).toBeDisabled();
    fireEvent.keyDown(d, { key: "Enter", ctrlKey: true });
    expect(startCalls(calls)).toHaveLength(0);
    await user.type(within(d).getByLabelText("Shared comment"), "Please rebase");
    expect(runButton(d)).not.toBeDisabled();
  });

  it("shows the server's refusal and stays in the form", async () => {
    const user = userEvent.setup();
    renderBulk({ action: "approve", prKeys: keys(2) }, { start: { status: 409, body: { error: "another bulk run is in progress" } } });
    const d = await dialog();
    await waitFor(() => expect(runButton(d)).not.toBeDisabled());
    await user.click(runButton(d));
    expect(await screen.findByText("another bulk run is in progress")).toBeInTheDocument();
    expect(runButton(d)).toBeInTheDocument();
  });
});

describe("bulk run and result", () => {
  const failedRun = () =>
    bulkRun(
      [
        item(1, "posted", [step("verdict", "posted")]),
        item(2, "failed", [step("verdict", "posted"), step("note", "failed", { error: "Bitbucket answered 429" })], { prKey: bbKey(590) }),
        item(3, "left_out", [], { leftOut: "ci_failing" }),
      ],
      { id: 7 },
    );

  it("goes from the form to the result: progress, chips, per-PR result, held back, run id", async () => {
    const user = userEvent.setup();
    renderBulk({ action: "approve", prKeys: keys(2) }, { runs: [failedRun()] });
    const d = await dialog();
    await waitFor(() => expect(runButton(d)).not.toBeDisabled());
    await user.click(runButton(d));
    await screen.findByText("Approve 2 pull requests · finished");
    expect(hook(d, "bulk-run.header.done")!.textContent).toBe("1 posted");
    expect(hook(d, "bulk-run.header.failed")!.textContent).toBe("1 needs a retry");
    expect(hook(d, "bulk-run.progress.text")!.textContent).toBe("2 of 2 processed · 11 s");
    const rows = hooks(d, "bulk-run.results.table.row");
    expect(rows).toHaveLength(2);
    expect(rows[0]!.textContent).toContain("Approved");
    expect(rows[0]!.textContent).toContain("chore(deps): bump lodash 1");
    expect(rows[1]!.textContent).toContain("Note failed");
    expect(rows[1]!.textContent).toContain("approved · Bitbucket answered 429");
    expect(hook(d, "bulk-run.held")!.textContent).toContain("acme/web #3 (ci failing)");
    expect(hook(d, "bulk-run.footer.note")!.textContent).toBe("Run bulk-0007 · saved to the audit log");
    expect(screen.queryByText(/merge/i)).toBeNull();
    expectAllHooked(d);
  });

  it("retries failed steps only: the Retry button and `r`", async () => {
    const user = userEvent.setup();
    const { calls } = renderBulk({ runId: 7 }, { runs: [failedRun()] });
    const d = await dialog();
    const retry = (await screen.findByRole("button", { name: /^Retry/ })) as HTMLButtonElement;
    expect(retry).not.toBeDisabled();
    await user.click(retry);
    await waitFor(() => expect(calls.filter((c) => c.path === "/api/bulk/runs/7/retry")).toHaveLength(1));
    fireEvent.keyDown(d, { key: "r" });
    await waitFor(() => expect(calls.filter((c) => c.path === "/api/bulk/runs/7/retry")).toHaveLength(2));
  });

  it("keeps Retry off when nothing failed", async () => {
    renderBulk({ runId: 7 }, { runs: [bulkRun([item(1, "posted", [step("verdict", "posted")])])] });
    const d = await dialog();
    await screen.findByText("Approve 1 pull request · finished");
    expect(hook(d, "bulk-run.failed")).toBeNull();
    fireEvent.keyDown(d, { key: "r" });
    await new Promise((r) => setTimeout(r, 20));
  });

  it("warns on an unknown step and Check reads the PR", async () => {
    const user = userEvent.setup();
    const unknown = bulkRun([item(1, "unknown", [step("verdict", "unknown")])], { state: "interrupted" });
    const resolved = bulkRun([item(1, "posted", [step("verdict", "posted")])]);
    let current = unknown;
    const { calls } = renderBulk(
      { runId: 7 },
      {
        runs: () => [current],
        check: () => (current = resolved),
      },
    );
    const d = await dialog();
    await screen.findByText("may have been posted, check the PR");
    expect(hook(d, "bulk-run.interrupted")).not.toBeNull();
    expect(hook(d, "bulk-run.header.unknown")!.textContent).toBe("1 to check");
    // Retry stays off: there is no failed step yet.
    expect(hook(d, "bulk-run.failed")).toBeNull();
    await user.click(await screen.findByRole("button", { name: "Check" }));
    await waitFor(() => expect(calls.filter((c) => c.path === "/api/bulk/runs/7/check")).toHaveLength(1));
    await waitFor(() => expect(screen.queryByText("may have been posted, check the PR")).toBeNull());
    expect(hook(d, "bulk-run.header.done")!.textContent).toBe("1 posted");
    expectAllHooked(d);
  });

  it("Open audit entry goes to the audit filtered on the run", async () => {
    const user = userEvent.setup();
    const { router, onClose } = renderBulk({ runId: 7 }, { runs: [failedRun()] });
    await screen.findByText(/finished/);
    await user.click(await screen.findByRole("button", { name: /Open audit entry/ }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/audit"));
    expect(router.state.location.search).toMatchObject({ bulk: "bulk-0007" });
    expect(onClose).toHaveBeenCalled();
  });
});
