import { expect, test, type BrowserContext, type FrameLocator, type Page } from "@playwright/test";
import { openApp, origin } from "./support";

// Theme previews are sandboxed srcdoc frames. Firefox (and other non-Chromium engines) send `Origin: null` on
// their stylesheet requests, which the server's Origin guard rejects, so every preview came out unstyled (decision 214).
// This spec runs in the chromium, firefox and webkit projects (see playwright.config.ts).
test.describe.configure({ mode: "serial" });

let context: BrowserContext;
let page: Page;

test.beforeAll(async ({ browser }) => {
  ({ context, page } = await openApp(browser));
  await page.goto("/settings/appearance");
});
test.afterAll(async () => {
  await context.close();
});

const p = "settings.appearance.themes";

/** What a frame really loaded: its origin, whether both app sheets (base + theme) are readable, and theme-set values. */
async function loaded(frame: FrameLocator) {
  return frame.locator("html").evaluate((html) => {
    const rules = Array.from(document.styleSheets).map((s) => {
      try {
        return s.cssRules.length;
      } catch {
        return -1; // unreadable: the sheet did not load (or is cross-origin)
      }
    });
    return {
      // `window.origin` is the frame's security origin ("null" when sandboxed without allow-same-origin);
      // `location.origin` would say "null" for any about:srcdoc frame.
      origin: window.origin,
      rules,
      bg: getComputedStyle(document.body).backgroundColor,
      accent: getComputedStyle(html).getPropertyValue("--accent").trim(),
      row: document.querySelectorAll('[data-prr="inbox.list.row"]').length,
    };
  });
}

function expectStyled(s: Awaited<ReturnType<typeof loaded>>) {
  expect(s.origin).toBe(origin());
  expect(s.rules.length).toBeGreaterThanOrEqual(2);
  for (const n of s.rules) expect(n).toBeGreaterThan(0);
  expect(s.accent).not.toBe("");
  expect(s.bg).not.toBe("rgba(0, 0, 0, 0)");
  expect(s.row).toBeGreaterThan(0);
}

test("every theme card preview loads the app and theme stylesheets", async () => {
  const frames = page.locator(`[data-prr="${p}.item.preview.frame"]`);
  await expect(frames.first()).toBeVisible();
  const count = await frames.count();
  expect(count).toBeGreaterThanOrEqual(11);
  const bgs = new Set<string>();
  for (let i = 0; i < count; i++) {
    const f = page.frameLocator(`[data-prr="${p}.item.preview.frame"]`).nth(i);
    await expect.poll(async () => (await loaded(f)).accent, { message: `card ${i}` }).not.toBe("");
    const s = await loaded(f);
    expectStyled(s);
    bgs.add(s.bg);
  }
  // Different themes give different looks: they are not all the same default page.
  expect(bgs.size).toBeGreaterThan(3);
});

test("the enlarged preview dialog loads the stylesheets too", async () => {
  await page.locator(`[data-prr="${p}.item.preview"]`).first().click();
  const dialog = page.locator(`dialog[data-prr="${p}.dialog"]`);
  await expect(dialog).toBeVisible();
  const f = page.frameLocator(`[data-prr="${p}.dialog.frame"]`);
  await expect.poll(async () => (await loaded(f)).accent).not.toBe("");
  expectStyled(await loaded(f));
  await page.locator(`[data-prr="${p}.dialog.close"]`).click();
  await expect(dialog).toBeHidden();
});

test("Escape closes the enlarged preview dialog (the global key handler must not swallow it)", async () => {
  await page.locator(`[data-prr="${p}.item.preview"]`).first().click();
  const dialog = page.locator(`dialog[data-prr="${p}.dialog"]`);
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
});
