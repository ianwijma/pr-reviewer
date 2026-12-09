import { expect, test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { FAKE_TOKEN, openApp, origin } from "./support";

// Before / after screenshots of the diff (M3 work package D). Run alone:
// `SHOTS=1 SHOT_DIR=<dir> SHOT_PREFIX=diff-before pnpm -C web exec playwright test diffshots`.
const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const prefix = process.env.SHOT_PREFIX ?? "diff-after";
const REVIEW_URL = `/pr/${encodeURIComponent("github:github.com/ianwijma/prr-sandbox#1")}`;

const shot = async (page: Page, name: string) => {
  fs.mkdirSync(dir, { recursive: true });
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(400);
  await page.screenshot({ path: path.join(dir, `${name}.png`) });
};

/** Pixels between the bottom of the diff scroll area top and the first `[data-line]` row, plus the first file header. */
const topGap = (page: Page) =>
  page.evaluate(() => {
    const host = document.querySelector("diffs-container");
    // First row: a separator above the first hunk counts as a row, blank space does not.
    const line = host?.shadowRoot?.querySelector("[data-separator], [data-line]") ?? host?.querySelector("[data-separator], [data-line]");
    const header = host?.shadowRoot?.querySelector("[data-diffs-header]") ?? host?.querySelector("[data-diffs-header]");
    const scroll = document.querySelector('[data-prr="review.viewer.diff"]')!.getBoundingClientRect();
    const l = line?.getBoundingClientRect();
    return { scrollTop: scroll.top, firstLine: l?.top ?? null, fromScrollTop: l ? l.top - scroll.top : null, headerBottom: header?.getBoundingClientRect().bottom ?? null };
  });

async function open(page: Page, mode: "single" | "continuous") {
  await api(page, "POST", "/api/accounts/github", { token: FAKE_TOKEN });
  await api(page, "PUT", "/api/watched-repos", { repos: [{ owner: "ianwijma", name: "prr-sandbox" }] });
  await page.goto(`${REVIEW_URL}?tab=files`);
  await expect(page.locator('[data-prr="review.header.title"]')).toBeVisible();
  await page.locator('[data-prr="review.files.file"]').filter({ hasText: "lib.rs" }).click();
  if (mode === "continuous") await page.locator('[data-prr="review.viewer.toolbar.continuous"]').click();
  await expect(page.locator("diffs-container [data-line]").first()).toBeVisible();
  await page.waitForTimeout(600);
}

const api = (page: Page, method: "POST" | "PUT", url: string, data: unknown) =>
  page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });

test("@shots diff single file", async ({ browser }) => {
  const { context, page } = await openApp(browser, "light");
  await open(page, "single");
  console.log("GAP single", JSON.stringify(await topGap(page)));
  await shot(page, prefix);
  await context.close();
});

for (const scheme of ["light", "dark"] as const) {
  test(`@shots diff expanded and full file, ${scheme}`, async ({ browser }) => {
    test.skip(prefix === "diff-before", "controls do not exist before the change");
    const { context, page } = await openApp(browser, scheme);
    await open(page, "single");
    const suffix = scheme === "dark" ? "-dark" : "";
    await shot(page, `${prefix}${suffix}-separators`);
    await page.locator("diffs-container [data-expand-button]").first().click();
    await expect(page.locator("diffs-container").getByText("// unchanged line 27")).toBeVisible();
    await shot(page, `${prefix}-expanded${suffix}`);
    await page.locator('[data-prr="review.file.action.fullfile"]').click();
    await expect(page.locator("diffs-container [data-separator]")).toHaveCount(0);
    await shot(page, `${prefix}-fullfile${suffix}`);
    await context.close();
  });
}

test("@shots diff continuous", async ({ browser }) => {
  const { context, page } = await openApp(browser, "light");
  await open(page, "continuous");
  console.log("GAP continuous", JSON.stringify(await topGap(page)));
  await shot(page, `${prefix}-continuous`);
  await context.close();
});
