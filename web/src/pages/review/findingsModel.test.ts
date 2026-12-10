import { afterEach, describe, expect, it, vi } from "vitest";
import {
  DEFAULT_FILTERS,
  filterFindings,
  findingLocation,
  loadRailOpen,
  placeFindings,
  saveRailOpen,
  shortBody,
  sortFindings,
} from "./findingsModel";
import { finding } from "./findingsTestkit";

afterEach(() => {
  vi.unstubAllGlobals();
  localStorage.clear();
});

describe("sortFindings", () => {
  it("sorts severity first, then the file order, then the line", () => {
    const list = [
      finding({ id: 1, severity: "low", path: "a.ts" }),
      finding({ id: 2, severity: "high", path: "b.ts", endLine: 5 }),
      finding({ id: 3, severity: "high", path: "a.ts", endLine: 30 }),
      finding({ id: 4, severity: "medium", path: "a.ts" }),
      finding({ id: 5, severity: "high", path: "a.ts", endLine: 8 }),
    ];
    // b.ts comes before a.ts in the file list.
    expect(sortFindings(list, ["b.ts", "a.ts"]).map((f) => f.id)).toEqual([2, 5, 3, 4, 1]);
    expect(sortFindings(list, ["a.ts", "b.ts"]).map((f) => f.id)).toEqual([5, 3, 2, 4, 1]);
  });

  it("puts files that are not in the list last and keeps file findings before line findings of the same file", () => {
    const list = [
      finding({ id: 1, path: "zzz.ts" }),
      finding({ id: 2, path: "a.ts" }),
      finding({ id: 3, path: "a.ts", anchor: "file", startLine: undefined, endLine: undefined }),
    ];
    expect(sortFindings(list, ["a.ts"]).map((f) => f.id)).toEqual([3, 2, 1]);
  });
});

describe("filterFindings", () => {
  const list = [
    finding({ id: 1, severity: "high", status: "open" }),
    finding({ id: 2, severity: "low", status: "open" }),
    finding({ id: 3, severity: "high", status: "dismissed" }),
    finding({ id: 4, severity: "medium", status: "accepted" }),
  ];
  it("shows open findings by default", () => {
    expect(filterFindings(list, DEFAULT_FILTERS).map((f) => f.id)).toEqual([1, 2]);
  });
  it("filters by severity and status", () => {
    expect(filterFindings(list, { ...DEFAULT_FILTERS, severity: "high", status: "all" }).map((f) => f.id)).toEqual([1, 3]);
    expect(filterFindings(list, { ...DEFAULT_FILTERS, severity: "all", status: "dismissed" }).map((f) => f.id)).toEqual([3]);
    expect(filterFindings(list, { ...DEFAULT_FILTERS, severity: "medium", status: "open" })).toEqual([]);
  });
  it("hides rejected findings until shown, and verified only keeps valid ones", () => {
    const v = [
      finding({ id: 1, verified: "valid" }),
      finding({ id: 2, verified: "invalid" }),
      finding({ id: 3, verified: "unsure" }),
      finding({ id: 4 }),
    ];
    expect(filterFindings(v, DEFAULT_FILTERS).map((f) => f.id)).toEqual([1, 3, 4]);
    expect(filterFindings(v, { ...DEFAULT_FILTERS, showRejected: true }).map((f) => f.id)).toEqual([1, 2, 3, 4]);
    expect(filterFindings(v, { ...DEFAULT_FILTERS, verifiedOnly: true }).map((f) => f.id)).toEqual([1]);
  });
});

describe("placeFindings", () => {
  it("puts in-diff line findings inline at end_line on their side, the others at the top of their file", () => {
    const inDiff = finding({ id: 1, side: "left", endLine: 12 });
    const outside = finding({ id: 2, inDiff: false, path: "b.ts" });
    const fileLevel = finding({ id: 3, anchor: "file", startLine: undefined, endLine: undefined, path: "b.ts" });
    const placed = placeFindings([inDiff, outside, fileLevel]);
    expect(placed.inline).toEqual([{ path: "a.ts", side: "left", line: 12, finding: inDiff }]);
    expect(placed.top.get("b.ts")).toEqual([outside, fileLevel]);
    expect(placed.top.has("a.ts")).toBe(false);
  });
});

describe("labels", () => {
  it("spells the location of a line, a range and a file finding", () => {
    expect(findingLocation(finding({ startLine: 10, endLine: 12 }))).toBe("a.ts:10-12");
    expect(findingLocation(finding({ startLine: 12, endLine: 12 }))).toBe("a.ts:12");
    expect(findingLocation(finding({ startLine: undefined, endLine: 7 }))).toBe("a.ts:7");
    expect(findingLocation(finding({ anchor: "file", startLine: undefined, endLine: undefined }))).toBe("a.ts");
  });
  it("shortens a long body", () => {
    expect(shortBody("a\n\nb")).toBe("a b");
    expect(shortBody("x".repeat(300)).length).toBe(140);
  });
});

describe("rail collapse memory", () => {
  it("is open by default and remembers a collapse", () => {
    expect(loadRailOpen()).toBe(true);
    saveRailOpen(false);
    expect(loadRailOpen()).toBe(false);
    saveRailOpen(true);
    expect(loadRailOpen()).toBe(true);
  });
  it("stays open when storage throws", () => {
    vi.stubGlobal("localStorage", {
      getItem: () => {
        throw new Error("blocked");
      },
      setItem: () => {
        throw new Error("blocked");
      },
    });
    expect(loadRailOpen()).toBe(true);
    expect(() => saveRailOpen(false)).not.toThrow();
  });
});
