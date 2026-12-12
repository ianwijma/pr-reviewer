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
    expect(authorChips(pr("Claude", false, true))).toEqual(["ai", "external"]);
  });

  it("matches the login whole, not by prefix or substring", () => {
    expect(isAiAuthor("copilot-swe-agent[bot]")).toBe(true);
    expect(isAiAuthor("claudette")).toBe(false);
    expect(isAiAuthor("dependabot[bot]")).toBe(false);
  });
});
