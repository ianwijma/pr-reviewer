import { expect, test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { FAKE_BB_EMAIL, FAKE_BB_TOKEN, FAKE_TOKEN, openApp, origin } from "./support";

// Screenshots of the Bitbucket inbox and review screen, raycast light and dark (M4 step 14).
// Run alone: `SHOTS=1 pnpm -C web exec playwright test bitbucketshots` (SHOT_DIR, default web/e2e/.shots).
test.describe.configure({ mode: "serial" });

const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const shot = async (page: Page, name: string) => {
  fs.mkdirSync(dir, { recursive: true });
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(dir, `${name}.png`) });
};
const api = (page: Page, method: string, url: string, data?: unknown) =>
  page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });

for (const scheme of ["light", "dark"] as const) {
  test(`@shots bitbucket ${scheme}: inbox and review screen`, async ({ browser }) => {
    const { context, page } = await openApp(browser, scheme);
    const q = (hook: string) => page.locator(`[data-prr="${hook}"]`);
    expect((await api(page, "POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
    expect((await api(page, "POST", "/api/accounts/bitbucket", { email: FAKE_BB_EMAIL, token: FAKE_BB_TOKEN })).ok()).toBe(true);
    expect(
      (
        await api(page, "PUT", "/api/watched-repos", {
          repos: [
            { forge: "github", owner: "ianwijma", name: "prr-sandbox" },
            { forge: "bitbucket", owner: "prr-sandbox", name: "api" },
            { forge: "bitbucket", owner: "prr-sandbox", name: "web" },
          ],
        })
      ).ok(),
    ).toBe(true);

    await page.goto("/inbox");
    await page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: "Watched" }).first().click();
    await expect(q("inbox.list.row").filter({ hasText: "Add session token refresh" })).toHaveCount(1, { timeout: 20_000 });
    await expect(page.locator('[data-prr="inbox.list.row"][data-forge="gh"]')).not.toHaveCount(0);
    await shot(page, `bitbucket-inbox-${scheme}`);

    const key = encodeURIComponent("bitbucket:bitbucket.org/prr-sandbox/api#1");
    await page.goto(`/pr/${key}?tab=files`);
    await expect(q("review.header.title")).toContainText("Add session token refresh");
    await expect(page.locator("diffs-container [data-line]").first()).toBeVisible();
    await shot(page, `bitbucket-review-${scheme}`);
    await context.close();
  });
}
