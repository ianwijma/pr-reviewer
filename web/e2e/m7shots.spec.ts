import { test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { aiAppUrl, FAKE_TOKEN, openApp, setAiScenario } from "./support";

// M7 before/after screenshots, light and dark, on the AI server (fake GitHub + fake claude).
// Run: `SHOTS=1 SHOT_DIR=<dir> SHOT_PREFIX=before|after pnpm -C web exec playwright test m7shots`.
// Files: `${SHOT_PREFIX}-<name>-<theme>.png`. Screenshots only: no assertions on M7 UI.
test.describe.configure({ mode: "serial" });

const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const prefix = process.env.SHOT_PREFIX ?? "shot";
const FIXED_NOW = new Date("2026-12-09T15:00:00Z");
const PR1 = "github:github.com/ianwijma/prr-sandbox#1";

const q = (page: Page, hook: string) => page.locator(`[data-prr="${hook}"]`);
const base = () => new URL(aiAppUrl()).origin;
const api = (page: Page, method: string, url: string, data?: unknown) =>
  page.request.fetch(`${base()}${url}`, { method, data, headers: { Origin: base() } });

const shot = async (page: Page, name: string, theme: string) => {
  fs.mkdirSync(dir, { recursive: true });
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(400);
  await page.screenshot({ path: path.join(dir, `${prefix}-${name}-${theme}.png`) });
};

const openWatchedInbox = async (page: Page) => {
  await page.goto("/inbox");
  await q(page, "app.sidebar.item").filter({ hasText: "Watched" }).first().click();
  await q(page, "inbox.list.row").first().waitFor({ timeout: 20_000 });
  await page.waitForTimeout(300);
};

for (const theme of ["light", "dark"] as const) {
  test(`@shots m7 ${theme}: inbox with and without selection, bulk, audit, jobs`, async ({ browser }) => {
    test.setTimeout(180_000);
    const ctx = await openApp(browser, theme, aiAppUrl());
    const p = ctx.page;
    await p.clock.setFixedTime(FIXED_NOW);
    setAiScenario("findings");
    await api(p, "POST", "/api/accounts/github", { token: FAKE_TOKEN });
    await api(p, "PUT", "/api/watched-repos", { repos: [{ forge: "github", owner: "ianwijma", name: "prr-sandbox" }] });

    // A finished fake review, so the jobs panel and audit log have content.
    await api(p, "POST", "/api/ai/reviews", { prKeys: [PR1], engine: "claude-code", origin: "pr", rerun: [PR1] });
    for (let i = 0; i < 40; i++) {
      const res = await api(p, "GET", "/api/ai/jobs");
      const js = res.ok() ? ((await res.json()) as { kind: string; state: string }[]) : [];
      const r = js.filter((j) => j.kind === "review");
      if (r.length > 0 && r.every((j) => j.state === "done")) break;
      await p.waitForTimeout(500);
    }

    // 2. Inbox, no selection
    await openWatchedInbox(p);
    await shot(p, "inbox", theme);

    // 1. Inbox, three rows ticked (row checkbox exists before M7)
    for (let i = 0; i < 3; i++) await q(p, "inbox.list.row").nth(i).locator('[data-prr="inbox.list.row.checkbox"]').click();
    await shot(p, "inbox-selected", theme);

    // 3. Bulk page
    await p.goto("/bulk");
    await shot(p, "bulk", theme);

    // 4. Audit log
    await p.goto("/audit");
    await q(p, "audit.header.title").waitFor({ timeout: 15_000 });
    await shot(p, "audit", theme);

    // 5. AI jobs panel
    await p.goto("/jobs");
    await q(p, "ai-jobs.table.row").first().waitFor({ timeout: 15_000 });
    await shot(p, "jobs", theme);

    await ctx.context.close();
  });
}
