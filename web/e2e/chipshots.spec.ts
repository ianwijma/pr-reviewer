import { expect, test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { FAKE_TOKEN, openApp, origin } from "./support";

// Screenshots of the external contributor chip (decision 203): inbox row and review header.
// Run alone: `SHOTS=1 CHIP_PHASE=before|after SHOT_DIR=<dir> pnpm -C web exec playwright test chipshots`.
test.describe.configure({ mode: "serial" });

const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const phase = process.env.CHIP_PHASE ?? "after";

const THEMES: { theme: string; scheme: "light" | "dark" }[] = [
  { theme: "raycast", scheme: "light" },
  { theme: "raycast", scheme: "dark" },
  { theme: "discord", scheme: "dark" },
  { theme: "win95", scheme: "light" },
];

const api = (page: Page, method: "POST" | "PUT", url: string, data: unknown) =>
  page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });

test("@shots external contributor chip: inbox row and review header", async ({ browser }) => {
  for (const { theme, scheme } of THEMES) {
    const { context, page, w } = await openApp(browser, scheme);
    expect((await api(page, "POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
    expect(
      (await api(page, "PUT", "/api/watched-repos", { repos: [{ owner: "ianwijma", name: "prr-sandbox" }, { owner: "acme", name: "widgets" }] })).ok(),
    ).toBe(true);
    const settings = await (await page.request.get(`${origin()}/api/settings`)).json();
    expect((await api(page, "PUT", "/api/settings", { ...settings, theme, modes: {} })).ok()).toBe(true);

    const name = (what: string) => path.join(dir, `${phase}-${theme}-${scheme}-${what}.png`);
    fs.mkdirSync(dir, { recursive: true });
    const settle = async () => {
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(300);
    };

    await page.goto("/inbox");
    await page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: "Watched" }).first().click();
    const row = page.locator('[data-prr="inbox.list.row"]').filter({ hasText: "Big lines" });
    await expect(row).toBeVisible();
    await settle();
    await page.locator('[data-prr="inbox.list"]').first().screenshot({ path: name("inbox") });

    // The fake has no external PR with a detail fixture: the header shot flags sandbox #2 on the way (after only).
    if (phase === "after") {
      await page.route("**/api/prs/*", async (route) => {
        if (route.request().url().includes("/files") || route.request().method() !== "GET") return route.continue();
        const res = await route.fetch();
        const body = await res.json();
        body.summary.externalContributor = true;
        await route.fulfill({ response: res, json: body });
      });
    }
    await page.goto(`/pr/${encodeURIComponent("github:github.com/ianwijma/prr-sandbox#2")}?tab=overview`);
    await expect(page.locator('[data-prr="review.header.title"]')).toBeVisible();
    await settle();
    await page.locator('[data-prr="review.header"]').screenshot({ path: name("header") });

    expect(w.consoleErrors).toEqual([]);
    await context.close();
  }
});
