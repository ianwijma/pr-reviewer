import { expect, test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { FAKE_TOKEN, openApp, origin } from "./support";

// Screenshots of the author chips (decisions 203, 207, 208): inbox rows, one tooltip, review header.
// Run alone: `SHOTS=1 CHIP_PHASE=before|after SHOT_DIR=<dir> pnpm -C web exec playwright test chipshots`.
test.describe.configure({ mode: "serial" });

const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const phase = process.env.CHIP_PHASE ?? "after";

const THEMES: { theme: string; scheme: "light" | "dark" }[] = [
  { theme: "raycast", scheme: "light" },
  { theme: "raycast", scheme: "dark" },
];

const api = (page: Page, method: "POST" | "PUT", url: string, data: unknown) =>
  page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });

test("@shots author chips: inbox rows, tooltip and review header", async ({ browser }) => {
  for (const { theme, scheme } of THEMES) {
    const { context, page, w } = await openApp(browser, scheme);
    expect((await api(page, "POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
    expect(
      (await api(page, "PUT", "/api/watched-repos", { repos: [{ owner: "ianwijma", name: "prr-sandbox" }, { owner: "acme", name: "widgets" }] })).ok(),
    ).toBe(true);
    const settings = await (await page.request.get(`${origin()}/api/settings`)).json();
    expect((await api(page, "PUT", "/api/settings", { ...settings, theme, modes: {} })).ok()).toBe(true);

    const name = (what: string) => path.join(dir, `${phase}-${scheme}-${what}.png`);
    fs.mkdirSync(dir, { recursive: true });
    const settle = async () => {
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(300);
    };

    // The fake forge has no AI author: the small PR is made one on the way (after only; before has no AI chip).
    await page.route("**/api/inbox**", async (route) => {
      const res = await route.fetch();
      const body = await res.json();
      for (const pr of body.prs) {
        if (pr.title.startsWith("Small change") && phase === "after") {
          pr.author = { ...pr.author, login: "copilot-swe-agent[bot]", isBot: true };
          pr.externalContributor = false;
        }
      }
      await route.fulfill({ response: res, json: body });
    });
    await page.goto("/inbox");
    await page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: "Watched" }).first().click();
    const row = page.locator('[data-prr="inbox.list.row"]').filter({ hasText: "Big lines" });
    await expect(row).toBeVisible();
    await settle();
    const list = page.locator('[data-prr="inbox.list"]').first();
    await list.screenshot({ path: name("inbox") });

    // One row with the tooltip visible (after only: the old `ext` chip had the browser title).
    if (phase === "after") {
      await row.locator('[data-prr="inbox.list.row.author.external"]').hover();
      await expect(page.locator('[data-prr="inbox.list.row.author.external.tooltip"]')).toBeVisible();
      await page.waitForTimeout(250);
      const box = (await row.boundingBox())!;
      await page.screenshot({ path: name("hover"), clip: { x: box.x, y: Math.max(0, box.y - 40), width: box.width, height: box.height + 50 } });
    }

    // A long author name: cut with an ellipsis, the full login in a hover tooltip.
    if (phase === "after") {
      const long = page.locator('[data-prr="inbox.list.row"]').filter({ hasText: "Small change" });
      await long.locator('[data-prr="inbox.list.row.author.name"]').hover();
      await expect(page.locator('[data-prr="inbox.list.row.author.name.tooltip"]')).toBeVisible();
      await page.waitForTimeout(250);
      const box = (await long.boundingBox())!;
      await page.screenshot({ path: name("hover-longname"), clip: { x: box.x, y: Math.max(0, box.y - 40), width: box.width, height: box.height + 50 } });
    }

    const header = async (key: string, what: string, flag: boolean) => {
      const handler = async (route: import("@playwright/test").Route) => {
        if (route.request().url().includes("/files") || route.request().method() !== "GET") return route.continue();
        const res = await route.fetch();
        const body = await res.json();
        if (flag) body.summary.externalContributor = true;
        await route.fulfill({ response: res, json: body });
      };
      await page.route("**/api/prs/*", handler);
      await page.goto(`/pr/${encodeURIComponent(key)}?tab=overview`);
      await expect(page.locator('[data-prr="review.header.title"]')).toBeVisible();
      await settle();
      await page.locator('[data-prr="review.header"]').screenshot({ path: name(what) });
      await page.unroute("**/api/prs/*", handler);
    };
    await header("github:github.com/ianwijma/prr-sandbox#2", "header-external", true);
    await header("github:github.com/ianwijma/prr-sandbox#5", "header-bot", true);

    expect(w.consoleErrors).toEqual([]);
    await context.close();
  }
});
