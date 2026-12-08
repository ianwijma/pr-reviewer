import { describe, expect, it } from "vitest";
import { hideWhitespaceChanges } from "./whitespace";

describe("hideWhitespaceChanges", () => {
  it("turns a whitespace-only replacement into context and recomputes counts", () => {
    const patch = ["@@ -1,3 +1,3 @@", " a", "-  b", "+b", " c", ""].join("\n");
    const r = hideWhitespaceChanges(patch);
    expect(r.whitespaceOnly).toBe(true);
    expect(r.changes).toBe(0);
    expect(r.originalChanges).toBe(2);
    expect(r.patch).toBe("");
  });

  it("keeps real changes and drops whitespace-only hunks", () => {
    const patch = [
      "@@ -1,2 +1,2 @@",
      "-x  =  1",
      "+x = 1",
      " y",
      "@@ -10,2 +10,2 @@",
      " keep",
      "-old",
      "+new",
      "",
    ].join("\n");
    const r = hideWhitespaceChanges(patch);
    expect(r.whitespaceOnly).toBe(false);
    expect(r.changes).toBe(2);
    expect(r.originalChanges).toBe(4);
    expect(r.patch).toBe(["@@ -10,2 +10,2 @@", " keep", "-old", "+new", ""].join("\n"));
  });

  it("converts a matching pair inside a hunk with other changes and fixes the header", () => {
    const patch = ["@@ -1,4 +1,5 @@", " a", "-b  ", "+b", " c", "+added", ""].join("\n");
    const r = hideWhitespaceChanges(patch);
    expect(r.patch).toBe(["@@ -1,3 +1,4 @@", " a", " b", " c", "+added", ""].join("\n"));
    expect(r.changes).toBe(1);
  });

  it("does not pair runs of different length", () => {
    const patch = ["@@ -1,2 +1,3 @@", "-a", "+a", "+a2", " z", ""].join("\n");
    const r = hideWhitespaceChanges(patch);
    expect(r.changes).toBe(3);
    expect(r.whitespaceOnly).toBe(false);
  });

  it("counts removed lines that start with dashes", () => {
    const patch = ["@@ -1,1 +0,0 @@", "-- sql comment", ""].join("\n");
    const r = hideWhitespaceChanges(patch);
    expect(r.originalChanges).toBe(1);
    expect(r.changes).toBe(1);
  });

  it("an empty patch is not whitespace-only", () => {
    const r = hideWhitespaceChanges("");
    expect(r.whitespaceOnly).toBe(false);
    expect(r.patch).toBe("");
  });
});
