import { expect, test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { FAKE_TOKEN, openApp, origin } from "./support";

// Screenshots of the update notice (decisions 196 to 198): the offer in the inbox, the restart question, Settings > Data.
// The release server is not involved: GET /api/update is answered in the browser.
// Run alone: `SHOTS=1 UPDATE_PHASE=before|after SHOT_DIR=<dir> pnpm -C web exec playwright test updateshots`.
test.describe.configure({ mode: "serial" });

const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const phase = process.env.UPDATE_PHASE ?? "after";

const SCHEMES = ["light", "dark"] as const;

const OFFER = {
  current: "0.1.0",
  available: { version: "0.2.0", prerelease: false, notesUrl: "https://github.com/ianwijma/pr-reviewer/releases/tag/v0.2.0" },
  canInstall: true,
};
const RESTART = { current: "0.1.0", available: null, canInstall: true, installed: "0.2.0" };

const api = (page: Page, method: "POST" | "PUT", url: string, data: unknown) =>
  page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });

test("@shots update notice: offer, restart question, Settings > Data switch", async ({ browser }) => {
  fs.mkdirSync(dir, { recursive: true });
  for (const scheme of SCHEMES) {
    const { context, page, w } = await openApp(browser, scheme);
    expect((await api(page, "POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
    expect((await api(page, "PUT", "/api/watched-repos", { repos: [{ owner: "ianwijma", name: "prr-sandbox" }] })).ok()).toBe(true);
    const settings = await (await page.request.get(`${origin()}/api/settings`)).json();
    expect((await api(page, "PUT", "/api/settings", { ...settings, theme: "raycast", modes: {} })).ok()).toBe(true);

    const name = (what: string) => path.join(dir, `${phase}-raycast-${scheme}-${what}.png`);
    const settle = async () => {
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(400);
    };
    const answer = async (view: unknown) => {
      await page.unroute("**/api/update").catch(() => {});
      await page.route("**/api/update", (route) => (route.request().method() === "GET" ? route.fulfill({ json: view }) : route.fallback()));
    };
    const inboxTop = async (what: string, shown: string) => {
      await page.goto("/inbox");
      await page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: "Watched" }).first().click();
      await expect(page.locator('[data-prr="inbox.list.row"]').first()).toBeVisible();
      if (phase === "after") await expect(page.locator(`[data-prr="${shown}"]`)).toBeVisible();
      await settle();
      await page.screenshot({ path: name(what), clip: { x: 0, y: 0, width: 1440, height: 380 } });
    };

    // The offer: Install, Skip this version, Later.
    await answer(OFFER);
    await inboxTop("inbox-notice", "app.banners.update.actions.install");

    // After Install: Restart now, Later.
    await answer(RESTART);
    await inboxTop("restart-prompt", "app.banners.update.actions.restart");

    // Settings > Data with the switch (no notice in this shot).
    await answer({ current: "0.1.0", available: null, canInstall: true });
    await page.goto("/settings/data");
    await expect(page.locator('[data-prr="settings.content"][data-tab="data"]')).toBeVisible();
    if (phase === "after") await expect(page.locator('[data-prr="settings.data.updates.item.toggle"]')).toBeVisible();
    await settle();
    await page.locator('[data-prr="settings.data.column"]').screenshot({ path: name("settings-data") });

    expect(w.consoleErrors).toEqual([]);
    await context.close();
  }
});
