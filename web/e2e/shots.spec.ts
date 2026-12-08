import { expect, test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { FAKE_TOKEN, openApp, origin } from "./support";

// Screenshots for the visual check. Run alone: `SHOTS=1 pnpm -C web exec playwright test`.
// Output folder: SHOT_DIR, default web/e2e/.shots. Needs a fresh server (connect step 1 comes first).
test.describe.configure({ mode: "serial" });

const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const shot = async (page: Page, name: string) => {
  fs.mkdirSync(dir, { recursive: true });
  // Let fonts and the theme preview frames settle.
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(dir, `${name}.png`) });
};

const api = (page: Page, method: "POST" | "PUT", url: string, data: unknown) =>
  page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });

const rows = (page: Page) => page.locator('[data-prr="inbox.list.row"]');

test("@shots raycast light: connect, inbox, settings, palette theme step, shortcuts", async ({ browser }) => {
  const { context, page, w } = await openApp(browser, "light");
  await expect(page.locator('[data-prr="connect.welcome.title"]')).toBeVisible();
  await shot(page, "raycast-light-connect");

  expect((await api(page, "POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
  expect(
    (await api(page, "PUT", "/api/watched-repos", { repos: [{ owner: "ianwijma", name: "prr-sandbox" }, { owner: "acme", name: "widgets" }] })).ok(),
  ).toBe(true);

  await page.goto("/inbox");
  await expect(rows(page).first()).toBeVisible();
  await shot(page, "raycast-light-inbox");

  await page.goto("/settings/appearance");
  await expect(page.locator("[data-theme-id]").first()).toBeVisible();
  await shot(page, "raycast-light-settings-appearance");

  await page.goto("/inbox");
  await expect(rows(page).first()).toBeVisible();
  await page.keyboard.press("ControlOrMeta+K");
  await page.getByRole("option", { name: /Switch theme/ }).click();
  await expect(page.getByRole("option", { name: /Theme: Linear/ })).toBeVisible();
  await shot(page, "raycast-light-palette-theme");
  await page.keyboard.press("Escape");

  await page.keyboard.press("?");
  await expect(page.locator('[data-prr="shortcuts.header"]')).toBeVisible();
  await shot(page, "raycast-light-shortcuts");

  expect(w.consoleErrors).toEqual([]);
  expect(w.foreignRequests).toEqual([]);
  await context.close();
});

test("@shots raycast dark: inbox", async ({ browser }) => {
  const { context, page } = await openApp(browser, "dark");
  await page.goto("/inbox");
  await expect(rows(page).first()).toBeVisible();
  await shot(page, "raycast-dark-inbox");
  await context.close();
});

test("@shots linear light and dark: inbox", async ({ browser }) => {
  for (const scheme of ["light", "dark"] as const) {
    const { context, page } = await openApp(browser, scheme);
    const settings = await (await page.request.get(`${origin()}/api/settings`)).json();
    expect((await api(page, "PUT", "/api/settings", { ...settings, theme: "linear", modes: {} })).ok()).toBe(true);
    await page.goto("/inbox");
    await expect(page.locator("link#prr-theme")).toHaveAttribute("href", "/themes/linear.css");
    await expect(rows(page).first()).toBeVisible();
    await shot(page, `linear-${scheme}-inbox`);
    await context.close();
  }
});
