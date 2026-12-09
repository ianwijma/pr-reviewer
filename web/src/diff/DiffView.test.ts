import { describe, expect, it } from "vitest";
import { buildDiffOptions } from "./DiffView";
import { BASE_SHEET } from "./themeBridge";

describe("buildDiffOptions", () => {
  const base = { layout: "unified" as const, continuous: false, css: "/* theme */" };

  it("shows a separator row with expand controls between hunks, in both layouts", () => {
    expect(buildDiffOptions(base).hunkSeparators).toBe("line-info");
    expect(buildDiffOptions({ ...base, layout: "split" })).toMatchObject({ diffStyle: "split", hunkSeparators: "line-info" });
  });

  it("removes the top padding the library adds above the first row", () => {
    const o = buildDiffOptions(base);
    expect(o.layout.paddingTop).toBe(0);
    expect(o.itemMetrics.paddingTop).toBe(0);
    // The library's own `[data-code]` padding is zeroed in the injected sheet.
    expect(BASE_SHEET).toMatch(/\[data-code\]\s*\{\s*padding-top:\s*0/);
  });

  it("hides the library file header in one-file mode and shows it in continuous mode", () => {
    expect(buildDiffOptions(base).disableFileHeader).toBe(true);
    expect(buildDiffOptions({ ...base, continuous: true }).disableFileHeader).toBe(false);
  });

  it("passes the theme css and the lazy content loader through", () => {
    const loader = async () => ({ oldFile: null, newFile: { name: "a", contents: "" } });
    const o = buildDiffOptions({ ...base, loadDiffFiles: loader });
    expect(o.unsafeCSS).toBe("/* theme */");
    expect(o.loadDiffFiles).toBe(loader);
    expect(buildDiffOptions(base).loadDiffFiles).toBeUndefined();
  });

  it("styles the separator and expand controls with theme tokens only", () => {
    const sep = BASE_SHEET.split("\n").filter((l) => /data-separator|data-expand-button/.test(l)).join("\n");
    expect(sep).toContain("--diff-hunk");
    expect(sep).toContain("--accent");
    expect(sep).not.toMatch(/#[0-9a-f]{3,8}\b/i);
  });
});
