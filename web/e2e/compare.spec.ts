import { test } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";

// Side-by-side visual check: mockup (docs/designs/<screen>.html) left, app screenshot right.
// A tool, not a test: skipped unless COMPARE=1. Needs the app shots first (shots.spec.ts, SHOT_DIR).
// Run: `COMPARE=1 SHOT_DIR=<dir> pnpm -C web exec playwright test compare -g @compare`.
test.skip(!process.env.COMPARE, "set COMPARE=1 to build the comparison images");

const repo = path.resolve(import.meta.dirname, "..", "..");
const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");

const jobs = [
  { out: "compare-raycast-light-inbox", screen: "inbox", theme: "raycast", mode: "light", app: "raycast-light-inbox" },
  { out: "compare-raycast-dark-inbox", screen: "inbox", theme: "raycast", mode: "dark", app: "raycast-dark-inbox" },
  { out: "compare-linear-light-inbox", screen: "inbox", theme: "linear", mode: "light", app: "linear-light-inbox" },
  { out: "compare-review-light", screen: "review", theme: "raycast", mode: "light", app: "raycast-light-review" },
  { out: "compare-review-dark", screen: "review", theme: "raycast", mode: "dark", app: "raycast-dark-review" },
  { out: "compare-review-interdiff", screen: "review", theme: "raycast", mode: "light", app: "raycast-light-review-interdiff" },
  { out: "compare-review-overview", screen: "review-overview", theme: "raycast", mode: "light", app: "raycast-light-review-overview" },
  { out: "compare-review-conversation", screen: "review-conversation", theme: "raycast", mode: "light", app: "raycast-light-review-conversation" },
  { out: "compare-review-checks", screen: "review-checks", theme: "raycast", mode: "light", app: "raycast-light-review-checks" },
  { out: "compare-connect", screen: "connect", theme: "raycast", mode: "light", app: "raycast-light-connect" },
  { out: "compare-settings-appearance", screen: "settings-appearance", theme: "raycast", mode: "light", app: "raycast-light-settings-appearance" },
];

for (const job of jobs) {
  test(`@compare ${job.out}`, async ({ browser }) => {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: job.mode === "dark" ? "dark" : "light" });
    const page = await ctx.newPage();
    const url = `file://${path.join(repo, "docs", "designs", `${job.screen}.html`)}?theme=${job.theme}&mode=${job.mode}`;
    await page.goto(url);
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(500);
    const mock = (await page.screenshot()).toString("base64");
    const app = fs.readFileSync(path.join(dir, `${job.app}.png`)).toString("base64");

    const cmp = await ctx.newPage();
    await cmp.setViewportSize({ width: 2900, height: 960 });
    await cmp.setContent(`<!doctype html><body style="margin:0;background:#888;font:600 22px sans-serif;color:#fff">
      <div style="display:flex;gap:20px;padding:0 0 0 0">
        <figure style="margin:0"><figcaption style="padding:8px 12px;background:#222">Mockup</figcaption><img style="display:block;width:1440px;height:900px" src="data:image/png;base64,${mock}"></figure>
        <figure style="margin:0"><figcaption style="padding:8px 12px;background:#222">App</figcaption><img style="display:block;width:1440px;height:900px" src="data:image/png;base64,${app}"></figure>
      </div></body>`);
    await cmp.waitForTimeout(200);
    await cmp.screenshot({ path: path.join(dir, `${job.out}.png`), clip: { x: 0, y: 0, width: 2900, height: 960 } });
    await ctx.close();
  });
}
