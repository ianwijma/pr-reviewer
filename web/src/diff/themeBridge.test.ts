import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { BASE_SHEET, buildDiffCss, diffSelectors, translateSelector, translateThemeCss } from "./themeBridge";

const THEMES = join(__dirname, "../../public/themes");
const files = readdirSync(THEMES).filter((f) => f.endsWith(".css"));

const sel = (s: string) => translateSelector(s)?.map((t) => t.selector);

describe("translateSelector (translation table)", () => {
  it.each([
    ['[data-prr$="diff.line"]', ["[data-line]", "[data-column-number]"]],
    ['[data-prr$="diff.line"][data-kind="add"]', ['[data-line][data-line-type="change-addition"]', '[data-column-number][data-line-type="change-addition"]']],
    ['[data-prr$="diff.line"][data-kind="del"]', ['[data-line][data-line-type="change-deletion"]', '[data-column-number][data-line-type="change-deletion"]']],
    ['[data-prr$="diff.line"][data-kind="hunk"]', ["[data-separator]"]],
    ['[data-prr$="diff.line"][data-current]', ["[data-line][data-selected-line]", "[data-column-number][data-selected-line]"]],
    ['[data-prr$="diff.line"][data-selected]', ["[data-line][data-selected-line]", "[data-column-number][data-selected-line]"]],
    ['[data-prr$="diff.line.old-number"]', ["[data-column-number]"]],
    ['[data-prr$="diff.line.new-number"]', ["[data-column-number]"]],
    ['[data-prr$="diff.line.code"]', ["[data-line]"]],
    ['[data-ui="gutter"]', ["[data-column-number]"]],
    ['[data-prr$="diff.line"][data-kind="add"] [data-prr$="diff.line.code"]', ['[data-line][data-line-type="change-addition"]']],
    ['[data-prr$="diff.line"][data-kind="add"] [data-prr$="diff.line.new-number"]', ['[data-column-number][data-line-type="change-addition"]']],
    ['[data-prr$="diff.line"][data-kind="del"] [data-ui="diff-mark"]', ['[data-line][data-line-type="change-deletion"] [data-diff-span]']],
  ])("%s", (input, expected) => {
    expect(sel(input)).toEqual(expected);
  });

  it("sign rules keep only colour and target ::before", () => {
    const t = translateSelector('[data-prr$="diff.line"][data-kind="add"] [data-prr$="diff.line.sign"]');
    expect(t).toEqual([{ selector: '[data-line][data-line-type="change-addition"]::before', colorOnly: true }]);
  });

  it("syntax tokens match the inline variable and win with important", () => {
    const t = translateSelector('[data-ui="syn"][data-syn="keyword"]');
    expect(t).toEqual([{ selector: '[data-line] [style*="--syn-kw"]', important: true }]);
  });

  it("selectors it cannot map are null", () => {
    expect(translateSelector('[data-prr$="diff.line"][data-kind="hunk"] [data-prr$="diff.line.code"]')).toBeNull();
    expect(translateSelector('[data-ui="syn"][data-syn="unknown-kind"]')).toBeNull();
    expect(translateSelector('[data-prr$="diff.line"] a b c')).toBeNull();
  });
});

describe("translateThemeCss", () => {
  it("rewrites declarations, colour-only sign and important syntax rules", () => {
    const css = `
      [data-prr$="diff.line"][data-kind="add"] { background: red; }
      [data-prr$="diff.line"][data-kind="add"] [data-prr$="diff.line.sign"] { color: green; background: blue; }
      [data-ui="syn"][data-syn="string"] { color: teal; }
      .unrelated { color: pink; }
    `;
    const { css: out, dropped } = translateThemeCss(css);
    expect(dropped).toEqual([]);
    expect(out).toContain('[data-line][data-line-type="change-addition"]');
    expect(out).toMatch(/::before \{ color: green; \}/);
    expect(out).not.toContain("blue");
    expect(out).toContain("color: teal !important");
    expect(out).not.toContain("pink");
  });

  it("keeps rules inside @media", () => {
    const { css } = translateThemeCss('@media (prefers-color-scheme: dark) { [data-prr$="diff.line"][data-kind="del"] { background: black; } }');
    expect(css).toContain("@media (prefers-color-scheme: dark)");
    expect(css).toContain("change-deletion");
  });

  it("buildDiffCss starts with the base sheet", () => {
    expect(buildDiffCss("").startsWith(BASE_SHEET)).toBe(true);
  });
});

/** Known, intended drops (spec 6.3): rows of kind hunk with descendants have no library element to hit. */
const isKnownDrop = (s: string) => /data-kind="hunk"\][^,]*\s.*\[data-prr\$="diff\.line\./.test(s) || /data-kind="hunk"\]\s/.test(s);

describe("every diff selector in public/themes/*.css", () => {
  it("finds theme files", () => {
    expect(files.length).toBeGreaterThanOrEqual(10);
  });

  for (const f of files) {
    it(`${f}: each diff selector translates or is a known drop`, () => {
      const css = readFileSync(join(THEMES, f), "utf8");
      const found = diffSelectors(css);
      const { dropped } = translateThemeCss(css);
      for (const s of found) {
        if (dropped.includes(s)) expect({ s, known: isKnownDrop(s) }).toEqual({ s, known: true });
        else {
          // Selectors in the stylesheet that are not dropped must translate to something.
          expect(translateSelector(s), s).not.toBeNull();
        }
      }
      // The translated sheet only holds library attributes, never the hook vocabulary.
      expect(translateThemeCss(css).css).not.toMatch(/data-prr\$=|data-kind=|data-ui=/);
    });
  }
});
