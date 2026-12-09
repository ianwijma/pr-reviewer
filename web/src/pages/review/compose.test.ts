import { describe, expect, it } from "vitest";
import { hasSuggestion, newSideLines, rangeTarget, shownBody, stripDisclosure, targetLabel, withoutSuggestion, withSuggestion } from "./compose";

const NOTE = "_Posted with prr · AI-assisted review_";

describe("rangeTarget", () => {
  it("a single line has no start line", () => {
    expect(rangeTarget({ path: "a.ts", side: "right", start: 5, end: 5, endSide: "right" })).toEqual({ subject: "line", path: "a.ts", line: 5, side: "right" });
  });
  it("a range puts the last line in `line` and the first in `startLine`, whichever way it was dragged", () => {
    const down = { subject: "line", path: "a.ts", line: 9, side: "right", startLine: 5, startSide: "right" };
    expect(rangeTarget({ path: "a.ts", side: "right", start: 5, end: 9, endSide: "right" })).toEqual(down);
    expect(rangeTarget({ path: "a.ts", side: "right", start: 9, end: 5, endSide: "right" })).toEqual(down);
  });
  it("labels", () => {
    expect(targetLabel({ subject: "line", path: "a.ts", line: 9, startLine: 5 })).toBe("a.ts:5-9");
    expect(targetLabel({ subject: "line", path: "a.ts", line: 9 })).toBe("a.ts:9");
    expect(targetLabel({ subject: "file", path: "a.ts" })).toBe("a.ts");
  });
});

describe("newSideLines", () => {
  const patch = "@@ -1,3 +1,4 @@\n a\n-old\n+new\n+more\n z\n";
  it("reads the new side of the patch, skipping deletions", () => {
    expect(newSideLines(patch, 2, 3)).toBe("new\nmore");
    expect(newSideLines(patch, 1, 1)).toBe("a");
  });
  it("is null when a line is outside every hunk", () => {
    expect(newSideLines(patch, 3, 9)).toBeNull();
  });
});

describe("suggestion block", () => {
  it("adds and removes the block", () => {
    const b = withSuggestion("Please change", "x = 1");
    expect(b).toBe("Please change\n\n```suggestion\nx = 1\n```");
    expect(hasSuggestion(b)).toBe(true);
    expect(withoutSuggestion(b)).toBe("Please change");
    expect(withSuggestion("", "x")).toBe("```suggestion\nx\n```");
  });
});

describe("stripDisclosure", () => {
  it("removes the footer the server added, and only that", () => {
    expect(stripDisclosure(`Hello\n\n---\n${NOTE}`, NOTE)).toBe("Hello");
    expect(stripDisclosure("Hello", NOTE)).toBe("Hello");
    expect(stripDisclosure(`${NOTE} first`, NOTE)).toBe(`${NOTE} first`);
  });
  it("also removes a footer written without underscores, and shows no footer in the body", () => {
    expect(stripDisclosure("Hello\n\n---\nPosted with prr · AI-assisted review")).toBe("Hello");
    expect(shownBody({ body: `Hello\n\n---\n${NOTE}`, hasDisclosure: true })).toBe("Hello");
    expect(shownBody({ body: "Hello", hasDisclosure: false })).toBe("Hello");
  });
});
