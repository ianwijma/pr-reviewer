import { expect } from "vitest";

/**
 * Every element under `container` must carry a `data-prr` hook (A17, THEMING.md).
 * Reusable by later tasks: `expectAllHooked(container)`.
 */
export function expectAllHooked(container: Element): void {
  const missing: string[] = [];
  container.querySelectorAll("*").forEach((el) => {
    if (!el.hasAttribute("data-prr")) {
      missing.push(`<${el.tagName.toLowerCase()}${el.className ? ` class="${String(el.className)}"` : ""}> in ${el.parentElement?.getAttribute("data-prr") ?? "?"}`);
    }
  });
  expect(missing, `elements without data-prr:\n${missing.join("\n")}`).toEqual([]);
}
