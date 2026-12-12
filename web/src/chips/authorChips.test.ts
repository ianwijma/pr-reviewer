import { describe, expect, it } from "vitest";
import { authorChips, isAiAuthor } from "./authorChips";

const pr = (login: string, isBot: boolean, externalContributor: boolean) => ({ author: { login, isBot }, externalContributor });

describe("authorChips", () => {
  it("gives a human outsider the external chip only", () => {
    expect(authorChips(pr("mallory", false, true))).toEqual(["external"]);
  });

  it("gives a member no chip", () => {
    expect(authorChips(pr("alice", false, false))).toEqual([]);
  });

  it("gives a bot the bot chip and never the external chip (decision 207)", () => {
    expect(authorChips(pr("dependabot[bot]", true, true))).toEqual(["bot"]);
  });

  it("adds the AI chip for a known AI agent, also when it is a bot", () => {
    expect(authorChips(pr("copilot-swe-agent[bot]", true, true))).toEqual(["bot", "ai"]);
    expect(authorChips(pr("Claude", true, false))).toEqual(["bot", "ai"]);
  });

  it("a human named Claude (or Codex, Cursor, Copilot) gets no AI chip", () => {
    for (const n of ["Claude", "codex", "cursor", "copilot"]) expect(authorChips(pr(n, false, true))).toEqual(["external"]);
  });

  it("matches the login whole, not by prefix or substring", () => {
    expect(isAiAuthor({ login: "copilot-swe-agent[bot]", isBot: false })).toBe(true);
    expect(isAiAuthor({ login: "claudette", isBot: true })).toBe(false);
    expect(isAiAuthor({ login: "dependabot[bot]", isBot: true })).toBe(false);
  });
});
