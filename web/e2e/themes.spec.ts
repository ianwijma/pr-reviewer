import { expect, test, type BrowserContext, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { configDir, openApp, origin, type Watch } from "./support";

// Runs after flow.spec.ts (same server, account already set up).
test.describe.configure({ mode: "serial" });

const repoRoot = path.resolve(import.meta.dirname, "..", "..");
let context: BrowserContext;
let page: Page;
let w: Watch;

test.beforeAll(async ({ browser }) => {
  ({ context, page, w } = await openApp(browser));
  await page.goto("/inbox");
});
test.afterAll(async () => {
  await context.close();
});

const link = () => page.locator("link#prr-theme");
const html = () => page.locator("html");

test("palette theme step switches to linear and reload keeps it", async () => {
  await expect(link()).toHaveAttribute("href", "/themes/raycast.css");
  await page.keyboard.press("ControlOrMeta+K");
  await page.getByRole("option", { name: /Switch theme/ }).click();
  await page.getByRole("option", { name: /Theme: Linear/ }).click();
  await expect(link()).toHaveAttribute("href", "/themes/linear.css");
  await page.reload();
  await expect(link()).toHaveAttribute("href", "/themes/linear.css");
});

test("Shift+T cycles the mode; each theme keeps its own mode", async () => {
  // Back to raycast through the palette, then cycle: system -> light -> dark.
  await page.keyboard.press("ControlOrMeta+K");
  await page.getByRole("option", { name: /Switch theme/ }).click();
  await page.getByRole("option", { name: /Theme: Raycast/ }).click();
  await expect(link()).toHaveAttribute("href", "/themes/raycast.css");
  await expect(html()).not.toHaveAttribute("data-theme", /.+/);
  await page.keyboard.press("Shift+T");
  await expect(html()).toHaveAttribute("data-theme", "light");
  await page.keyboard.press("Shift+T");
  await expect(html()).toHaveAttribute("data-theme", "dark");

  // Linear still has its own mode (system), raycast gets dark back (decision 78).
  await page.keyboard.press("ControlOrMeta+K");
  await page.getByRole("option", { name: /Switch theme/ }).click();
  await page.getByRole("option", { name: /Theme: Linear/ }).click();
  await expect(link()).toHaveAttribute("href", "/themes/linear.css");
  await expect(html()).not.toHaveAttribute("data-theme", /.+/);
  await page.keyboard.press("ControlOrMeta+K");
  await page.getByRole("option", { name: /Switch theme/ }).click();
  await page.getByRole("option", { name: /Theme: Raycast/ }).click();
  await expect(link()).toHaveAttribute("href", "/themes/raycast.css");
  await expect(html()).toHaveAttribute("data-theme", "dark");
});

test("a dropped-in user theme shows up in Settings > Appearance", async () => {
  const dir = path.join(configDir(), "themes");
  fs.mkdirSync(dir, { recursive: true });
  fs.copyFileSync(path.join(repoRoot, "docs", "designs", "themes", "user", "twitch.css"), path.join(dir, "twitch.css"));
  await page.goto("/settings/appearance");
  await page.locator('[data-prr="settings.appearance.folder.actions.reload"]').click();
  await expect(page.locator("[data-theme-id]").filter({ hasText: /twitch/i })).toBeVisible();
});

const lastSheetId = () =>
  page.evaluate(() => {
    const sheets = Array.from(document.head.querySelectorAll('link[rel="stylesheet"], style'));
    return sheets[sheets.length - 1]?.id;
  });

test("the theme link is the last stylesheet, so an Aqua card gets Aqua's radius, not base's", async () => {
  await page.goto("/inbox");
  expect(await lastSheetId()).toBe("prr-theme");

  const o = origin();
  const settings = await (await page.request.get(`${o}/api/settings`)).json();
  const put = (theme: string) =>
    page.request.fetch(`${o}/api/settings`, { method: "PUT", data: { ...settings, theme, modes: {} }, headers: { Origin: o } });
  expect((await put("aqua")).ok()).toBe(true);
  try {
    await page.goto("/settings/appearance");
    await expect(link()).toHaveAttribute("href", "/themes/aqua.css");
    expect(await lastSheetId()).toBe("prr-theme");
    const { card, aqua, base } = await page.evaluate(() => {
      const px = (v: string) => {
        const d = document.createElement("div");
        d.style.borderRadius = v;
        document.body.appendChild(d);
        const r = getComputedStyle(d).borderTopLeftRadius;
        d.remove();
        return r;
      };
      const el = document.querySelector('[data-ui="card"]') as HTMLElement;
      // aqua.css: `[data-ui="card"] { border-radius: var(--r-md) }`; base.css says var(--r-lg).
      return { card: getComputedStyle(el).borderTopLeftRadius, aqua: px("var(--r-md)"), base: px("var(--r-lg)") };
    });
    expect(card).toBe(aqua);
    expect(aqua).not.toBe(base);
  } finally {
    await put("raycast");
  }
});

test("no console errors and no foreign requests", () => {
  expect(w.consoleErrors).toEqual([]);
  expect(w.foreignRequests).toEqual([]);
});
