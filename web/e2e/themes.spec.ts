import { expect, test, type BrowserContext, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { configDir, openApp, type Watch } from "./support";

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

test("no console errors and no foreign requests", () => {
  expect(w.consoleErrors).toEqual([]);
  expect(w.foreignRequests).toEqual([]);
});
