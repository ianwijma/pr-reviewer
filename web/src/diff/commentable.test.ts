import { describe, expect, it } from "vitest";
import { buildDiffOptions } from "./DiffView";
import { commentableLine, hunkRanges, inHunks } from "./patch";

// PR diff of src/a.ts: old lines 10-13 and 40 (deleted), new lines 10-14 and 41-42.
const patch = ["@@ -10,4 +10,5 @@", " a", "-b", "+B", "+B2", " c", " d", "@@ -40,1 +41,2 @@", " x", "+y", ""].join("\n");
const ranges = new Map([["src/a.ts", hunkRanges(patch)]]);
const ok = (since: boolean, side: "left" | "right", line: number, path = "src/a.ts") => commentableLine(ranges, since, path, side, line);

describe("which lines take a comment", () => {
  it("reads the covered line ranges of each side from the hunk headers", () => {
    expect(hunkRanges(patch)).toEqual({
      left: [
        [10, 13],
        [40, 40],
      ],
      right: [
        [10, 14],
        [41, 42],
      ],
    });
    expect(hunkRanges("")).toEqual({ left: [], right: [] });
    expect(hunkRanges("@@ -3,0 +4,2 @@\n+a\n+b").left).toEqual([]);
  });

  it("allows lines inside a hunk of the PR diff, on both sides", () => {
    expect(ok(false, "right", 10)).toBe(true);
    expect(ok(false, "right", 14)).toBe(true);
    expect(ok(false, "left", 13)).toBe(true);
    expect(ok(false, "right", 42)).toBe(true);
  });

  it("refuses expanded context and full-file lines outside every hunk", () => {
    expect(ok(false, "right", 9)).toBe(false); // context expanded above the first hunk
    expect(ok(false, "right", 25)).toBe(false); // between the hunks
    expect(ok(false, "left", 14)).toBe(false);
    expect(ok(false, "right", 43)).toBe(false); // below the last hunk
  });

  it("refuses a file the PR diff has no patch for", () => {
    expect(ok(false, "right", 10, "src/other.ts")).toBe(false);
    expect(commentableLine(undefined, false, "src/a.ts", "right", 10)).toBe(false);
    expect(inHunks(undefined, "right", 1)).toBe(false);
  });

  it("in the since-my-review view never allows a LEFT line, and a RIGHT line only inside a PR hunk", () => {
    expect(ok(true, "left", 11)).toBe(false);
    expect(ok(true, "left", 40)).toBe(false);
    expect(ok(true, "right", 12)).toBe(true);
    expect(ok(true, "right", 25)).toBe(false);
  });
});

describe("the diff options track the hovered line", () => {
  it("passes the file, side and line of the entered line on", () => {
    const seen: unknown[] = [];
    const o = buildDiffOptions({ layout: "unified", continuous: false, css: "", onHover: (...a) => seen.push(a) });
    o.onLineEnter?.({ lineNumber: 7, annotationSide: "deletions" }, { item: { id: "src/a.ts" } } as never);
    o.onLineEnter?.({ lineNumber: 8, annotationSide: "additions" }, { item: { id: "src/a.ts" } } as never);
    expect(seen).toEqual([
      ["src/a.ts", "left", 7],
      ["src/a.ts", "right", 8],
    ]);
  });

  it("has no hover hook unless asked for", () => {
    expect("onLineEnter" in buildDiffOptions({ layout: "unified", continuous: false, css: "" })).toBe(false);
  });
});
