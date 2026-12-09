import { expect, test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { FAKE_BB_EMAIL, FAKE_BB_TOKEN, FAKE_TOKEN, openApp, origin } from "./support";

// M4 UI screenshots (tags + tasks), raycast light and dark. Used for before and after comparisons.
// Every UI step tolerates a missing element so the same spec runs on the state before the UI exists.
// Run alone: `SHOTS=1 SHOT_DIR=<dir> pnpm -C web exec playwright test m4uishots`.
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

const BB_KEY = "bitbucket:bitbucket.org/prr-sandbox/api#1";

for (const scheme of ["light", "dark"] as const) {
  test(`@shots m4 ui ${scheme}: inbox, tags, review header, tasks`, async ({ browser }) => {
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

    // Seed local tags: one Bitbucket PR and every GitHub row, so rows carry chips in the after state.
    const tagsRes = await api(page, "PUT", `/api/prs/${encodeURIComponent(BB_KEY)}/tags`, { tags: ["urgent", "needs-follow-up"] });
    expect(tagsRes.ok()).toBe(true);
    const ghKeys = await page
      .locator('[data-prr="inbox.list.row"][data-forge="gh"]')
      .evaluateAll((rows) => rows.map((r) => r.getAttribute("data-key") ?? r.getAttribute("data-pr-key") ?? ""));
    for (const k of ghKeys.filter(Boolean)) await api(page, "PUT", `/api/prs/${encodeURIComponent(k)}/tags`, { tags: ["urgent"] });
    await page.reload();
    await expect(q("inbox.list.row").filter({ hasText: "Add session token refresh" })).toHaveCount(1, { timeout: 20_000 });

    // inbox: list with a Bitbucket and a GitHub row; both carry tag chips (seeded above).
    await expect(q("inbox.list.row.tags.tag").first()).toBeVisible({ timeout: 10_000 }).catch(() => {});
    await shot(page, `${scheme}-inbox`);

    // tags-popover: press `l` on the current row.
    await page.locator("body").click({ position: { x: 5, y: 5 } }).catch(() => {});
    await page.keyboard.press("l");
    await page.waitForTimeout(300);
    await shot(page, `${scheme}-tags-popover`);

    // tags-manage: open the "⋯" menu (Rename, Delete) on a tag row when it exists, else same as popover.
    const manage = q("tags.popover.item.actions").first();
    if (await manage.isVisible().catch(() => false)) {
      await manage.click().catch(() => {});
      await q("tags.popover.menu").waitFor({ timeout: 2000 }).catch(() => {});
    }
    await shot(page, `${scheme}-tags-manage`);
    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");

    // review-header: Bitbucket PR, Conversation tab.
    await page.goto(`/pr/${encodeURIComponent(BB_KEY)}?tab=conversation`);
    await expect(q("review.header.title")).toContainText("Add session token refresh");
    await page.waitForTimeout(500);
    await shot(page, `${scheme}-review-header`);

    // tasks-tab: whatever renders for ?tab=tasks before the tab exists.
    await page.goto(`/pr/${encodeURIComponent(BB_KEY)}?tab=tasks`);
    await expect(q("review.header.title")).toContainText("Add session token refresh");
    await q("review.tasks").waitFor({ timeout: 3000 }).catch(() => {});
    // After: the form open on the PR with some text, as the mockup frame shows it.
    const newTask = q("review.tasks.header.new");
    if (await newTask.isVisible().catch(() => false)) {
      await newTask.click();
      await q("review.tasks.composer.input.field").fill("Check that the proration credit is shown on the invoice preview");
    }
    await page.waitForTimeout(500);
    await shot(page, `${scheme}-tasks-tab`);
    await context.close();
  });
}
