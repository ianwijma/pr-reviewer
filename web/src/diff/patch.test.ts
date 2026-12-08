import { describe, expect, it } from "vitest";
import { countHunks, hunkStarts, toGitPatch } from "./patch";

const patch = ["@@ -1,2 +1,3 @@", " a", "+b", " c", "@@ -20,2 +0,0 @@", "-x", "-y", ""].join("\n");

describe("patch helpers", () => {
  it("finds hunk starts and the side to scroll to", () => {
    expect(hunkStarts(patch)).toEqual([
      { line: 1, side: "additions" },
      { line: 20, side: "deletions" },
    ]);
    expect(countHunks(patch)).toBe(2);
    expect(countHunks("")).toBe(0);
  });

  it("wraps a modified file in a git header", () => {
    const out = toGitPatch({ path: "a.ts", status: "modified", patch });
    expect(out.startsWith("diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@")).toBe(true);
    expect(out.endsWith("\n")).toBe(true);
  });

  it("turns an empty line inside a hunk into a blank context line", () => {
    const out = toGitPatch({ path: "a.ts", status: "modified", patch: ["@@ -1,3 +1,4 @@", " a", "", "+b", " c", ""].join("\n") });
    expect(out.endsWith("@@ -1,3 +1,4 @@\n a\n \n+b\n c\n")).toBe(true);
  });

  it("marks added, removed and renamed files", () => {
    expect(toGitPatch({ path: "n.ts", status: "added", patch })).toContain("new file mode");
    expect(toGitPatch({ path: "n.ts", status: "added", patch })).toContain("--- /dev/null");
    expect(toGitPatch({ path: "d.ts", status: "removed", patch })).toContain("+++ /dev/null");
    const r = toGitPatch({ path: "new.ts", oldPath: "old.ts", status: "renamed", patch });
    expect(r).toContain("rename from old.ts");
    expect(r).toContain("rename to new.ts");
  });
});
