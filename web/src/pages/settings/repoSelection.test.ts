import { describe, expect, it } from "vitest";
import { groupState, mineKeys, selectAllVisible, selectNoneVisible, selectRange } from "./repoSelection";

const vis = ["a", "b", "c", "d", "e"];

describe("repoSelection", () => {
  it("range forward", () => {
    expect([...selectRange(new Set(), vis, "b", "d", true)].sort()).toEqual(["b", "c", "d"]);
  });
  it("range backward", () => {
    expect([...selectRange(new Set(), vis, "d", "b", true)].sort()).toEqual(["b", "c", "d"]);
  });
  it("range unticks with the target's new state", () => {
    const p = new Set(vis);
    expect([...selectRange(p, vis, "a", "c", false)].sort()).toEqual(["d", "e"]);
  });
  it("anchor no longer visible after a filter change toggles only the target", () => {
    expect([...selectRange(new Set(), ["c", "d"], "a", "d", true)]).toEqual(["d"]);
    expect([...selectRange(new Set(), vis, null, "d", true)]).toEqual(["d"]);
  });
  it("select all / none respect the filter", () => {
    const p = new Set(["x"]);
    expect([...selectAllVisible(p, ["a", "b"])].sort()).toEqual(["a", "b", "x"]);
    expect([...selectNoneVisible(new Set(["a", "b", "x"]), ["a", "b"])]).toEqual(["x"]);
  });
  it("does not mutate the input", () => {
    const p = new Set(["a"]);
    selectAllVisible(p, ["b"]);
    expect([...p]).toEqual(["a"]);
  });
  it("group tri-state", () => {
    expect(groupState(new Set(), ["a", "b"])).toBe("none");
    expect(groupState(new Set(["a"]), ["a", "b"])).toBe("some");
    expect(groupState(new Set(["a", "b"]), ["a", "b"])).toBe("all");
  });
  it("mine-only matches the login case-insensitively, none when unknown", () => {
    const groups = [{ owner: "Octo", n: ["1", "2"] }, { owner: "acme", n: ["3"] }];
    const keyOf = (_o: string, g: (typeof groups)[number]) => g.n;
    expect(mineKeys(groups, "octo", keyOf)).toEqual(["1", "2"]);
    expect(mineKeys(groups, undefined, keyOf)).toEqual([]);
    expect(mineKeys(groups, "nobody", keyOf)).toEqual([]);
  });
});
