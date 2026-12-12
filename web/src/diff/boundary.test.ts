import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { createHighlighterCore } from "shiki/core";
import { createJavaScriptRegexEngine } from "shiki/engine/javascript";
import { describe, expect, it } from "vitest";
import { prrShikiTheme } from "./prrTheme";

const SRC = join(__dirname, "..");

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });
}

describe("diff library boundary", () => {
  it("only src/diff/DiffView.tsx imports @pierre/diffs", () => {
    const users = walk(SRC)
      .filter((p) => /\.(tsx?|css)$/.test(p) && !p.includes("/generated/"))
      .filter((p) => !p.endsWith("boundary.test.ts"))
      .filter((p) => /from\s+["']@pierre\/diffs|import\(["']@pierre\/diffs|import\s+["']@pierre\/diffs/.test(readFileSync(p, "utf8")));
    expect(users.map((p) => p.slice(SRC.length + 1))).toEqual(["diff/DiffView.tsx"]);
  });
});

describe("prr Shiki theme", () => {
  it("emits CSS-variable colours for tokens", async () => {
    const hl = await createHighlighterCore({
      themes: [prrShikiTheme as never],
      langs: [import("shiki/langs/typescript.mjs")],
      engine: createJavaScriptRegexEngine(),
    });
    const html = hl.codeToHtml('const s = "x"; // note', {
      lang: "typescript",
      theme: "prr",
      // Shiki abandons a line after 500ms and emits the rest as plain text. The first
      // line also compiles the grammar's regexes lazily, so a loaded CI box can hit it.
      tokenizeTimeLimit: 60_000,
    });
    expect(html).toContain("var(--syn-kw)");
    expect(html).toContain("var(--syn-str)");
    expect(html).toContain("var(--syn-cm)");
  });
});
