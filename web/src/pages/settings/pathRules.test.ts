import { describe, expect, it } from "vitest";
import { addGlob, effectiveGlobs, globLabel, removeGlob } from "./PathRules";

const DEFAULTS = ["word:auth", "infra/**", "**/go.sum"];

describe("path rules", () => {
  it("shows word globs as words", () => {
    expect(globLabel("word:auth")).toBe("auth (word)");
    expect(globLabel("infra/**")).toBe("infra/**");
  });
  it("effective list is defaults minus remove plus add", () => {
    expect(effectiveGlobs(DEFAULTS, undefined)).toEqual(DEFAULTS);
    const list = effectiveGlobs(DEFAULTS, { add: ["**/*.sql"], remove: ["**/go.sum"] });
    expect(list).not.toContain("**/go.sum");
    expect(list.at(-1)).toBe("**/*.sql");
  });
  it("removing a default records it, removing an added glob drops it", () => {
    const r1 = removeGlob(DEFAULTS, undefined, "infra/**");
    expect(r1).toEqual({ add: [], remove: ["infra/**"] });
    expect(addGlob(DEFAULTS, r1, "infra/**")).toEqual({ add: [], remove: [] });
    expect(removeGlob(DEFAULTS, { add: ["x/**"], remove: [] }, "x/**")).toEqual({ add: [], remove: [] });
  });
});
