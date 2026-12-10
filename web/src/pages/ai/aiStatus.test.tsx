import { cleanup, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { PrAiStatus } from "../../generated/PrAiStatus";
import { uiStore } from "../../keys/ui";
import { renderAi } from "../../test/aiHarness";
import { makePr } from "../inbox/testkit";
import { aiRunText } from "./jobFormat";
import { aiExtra } from "./testkit";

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

const key = (n: number) => `github:github.com:acme:web:${n}`;
const status = (n: number, state: PrAiStatus["state"], openFindings = 0): PrAiStatus => ({
  prKey: key(n),
  state,
  engine: "claude-code",
  headSha: "sha1",
  openFindings,
});

describe("AI run state text (C4)", () => {
  it("says what the latest run is doing, with the finding count when done", () => {
    expect(aiRunText(undefined)).toBeNull();
    expect(aiRunText(status(1, "queued"))).toEqual({ inbox: "AI review queued", header: "AI review queued" });
    expect(aiRunText(status(1, "running"))?.inbox).toBe("AI review running…");
    expect(aiRunText(status(1, "done", 3))).toEqual({ inbox: "3 findings", header: "AI review done · 3 findings" });
    expect(aiRunText(status(1, "done", 1))?.inbox).toBe("1 finding");
    expect(aiRunText(status(1, "done", 0))).toEqual({ inbox: "0 findings", header: "AI review done · no findings" });
    expect(aiRunText(status(1, "failed"))?.inbox).toBe("AI review failed");
    // A cancelled run leaves the PR as not reviewed.
    expect(aiRunText(status(1, "cancelled"))).toBeNull();
  });
});

describe("inbox AI column (C4)", () => {
  it("follows the real run state of each PR and keeps 'not reviewed' for the rest", async () => {
    renderAi({
      path: "/inbox",
      extra: aiExtra({
        prs: [makePr(1), makePr(2), makePr(3), makePr(4), makePr(5)],
        prStatus: [status(1, "done", 3), status(2, "running"), status(3, "failed"), status(4, "queued")],
      }),
    });
    const rows = await waitFor(() => {
      const r = Array.from(document.querySelectorAll<HTMLElement>('[data-prr="inbox.list.row"]'));
      expect(r.length).toBe(5);
      return r;
    });
    const cell = (i: number) => rows[i]!.querySelector<HTMLElement>('[data-prr="inbox.list.row.ai"]')!;
    await waitFor(() => expect(cell(0)).toHaveTextContent("3 findings"));
    expect(cell(1)).toHaveTextContent("AI review running…");
    expect(cell(2)).toHaveTextContent("AI review failed");
    expect(cell(3)).toHaveTextContent("AI review queued");
    expect(cell(4)).toHaveTextContent("not reviewed by AI yet");
    expect(screen.queryAllByText("not reviewed by AI yet")).toHaveLength(1);
  });
});
