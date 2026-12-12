import { test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { aiAppUrl, FAKE_TOKEN, openApp, setAiScenario } from "./support";

// Bulk screen screenshots, light and dark, on the AI server (fake GitHub + fake claude).
// Needs the look-alike PRs: `PRR_FAKE_CLUSTERS=1 SHOTS=1 SHOT_DIR=<dir> pnpm -C web exec playwright test bulkshots`.
// Files: `${SHOT_PREFIX}-bulk-<theme>.png`.
test.describe.configure({ mode: "serial" });

const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const prefix = process.env.SHOT_PREFIX ?? "after";
const FIXED_NOW = new Date("2026-12-09T15:00:00Z");

const q = (page: Page, hook: string) => page.locator(`[data-prr="${hook}"]`);
const base = () => new URL(aiAppUrl()).origin;
const api = (page: Page, method: string, url: string, data?: unknown) =>
  page.request.fetch(`${base()}${url}`, { method, data, headers: { Origin: base() } });

const REPOS = ["ianwijma/prr-sandbox", "acme/widgets", "acme/web", "acme/api", "acme/docs", "acme/infra", "acme/web-admin", "acme/mobile"].map((r) => {
  const [owner, name] = r.split("/");
  return { forge: "github", owner, name };
});

for (const theme of ["light", "dark"] as const) {
  test(`@shots bulk ${theme}: cluster screen`, async ({ browser }) => {
    test.setTimeout(180_000);
    const ctx = await openApp(browser, theme, aiAppUrl());
    const p = ctx.page;
    await p.clock.setFixedTime(FIXED_NOW);
    setAiScenario("findings");
    await api(p, "POST", "/api/accounts/github", { token: FAKE_TOKEN });
    await api(p, "PUT", "/api/watched-repos", { repos: REPOS });

    await p.goto("/inbox");
    await q(p, "inbox.list.row").first().waitFor({ timeout: 20_000 });
    await p.goto("/bulk");
    await q(p, "bulk.clusters.item").first().waitFor({ timeout: 20_000 });
    // The bump cluster first.
    await q(p, "bulk.clusters.item").filter({ hasText: "lodash" }).first().click();
    await q(p, "bulk.detail.members.table.row").first().waitFor({ timeout: 15_000 });

    await q(p, "bulk.detail.members.header.check").click();
    await p.waitForTimeout(2500);
    await q(p, "bulk.detail.sampling.suggested.action").click({ timeout: 3000 }).catch(() => {});
    await p.waitForTimeout(800);

    // AI summary through the confirm.
    await q(p, "bulk.detail.summary.action").click();
    await q(p, "ai-confirm.footer.start").click();
    await q(p, "bulk.detail.summary.body.text").waitFor({ timeout: 30_000 }).catch(() => {});

    fs.mkdirSync(dir, { recursive: true });
    await p.evaluate(() => document.fonts.ready);
    await p.waitForTimeout(500);
    await p.screenshot({ path: path.join(dir, `${prefix}-bulk-${theme}.png`) });
    await ctx.context.close();
  });
}
