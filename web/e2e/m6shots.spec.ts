import { expect, test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { aiAppUrl, FAKE_TOKEN, openApp, setAiScenario } from "./support";

// M6 before/after screenshots, light theme, on the AI server (fake GitHub + fake claude).
// Run: `SHOTS=1 SHOT_DIR=<dir> SHOT_PREFIX=before|after pnpm -C web exec playwright test m6shots`.
// Files: `${SHOT_PREFIX}-<name>.png`. Only hooks that exist before and after M6 are asserted.
test.describe.configure({ mode: "serial" });

const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const prefix = process.env.SHOT_PREFIX ?? "shot";
const FIXED_NOW = new Date("2026-12-09T15:00:00Z");
const PR1 = "github:github.com/ianwijma/prr-sandbox#1";
const T1 = "Small change: two files";
const enc = encodeURIComponent;

const shot = async (page: Page, name: string) => {
  fs.mkdirSync(dir, { recursive: true });
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(dir, `${prefix}-${name}.png`) });
};

const q = (page: Page, hook: string) => page.locator(`[data-prr="${hook}"]`);
const base = () => new URL(aiAppUrl()).origin;
const api = (page: Page, method: string, url: string, data?: unknown) =>
  page.request.fetch(`${base()}${url}`, { method, data, headers: { Origin: base() } });

test("@shots m6 light: inbox, overview, files with findings, submit dialog, settings AI", async ({ browser }) => {
  test.setTimeout(180_000);
  const ctx = await openApp(browser, "light", aiAppUrl());
  const p = ctx.page;
  await p.clock.setFixedTime(FIXED_NOW);
  setAiScenario("findings");
  expect((await api(p, "POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
  expect(
    (await api(p, "PUT", "/api/watched-repos", { repos: [{ forge: "github", owner: "ianwijma", name: "prr-sandbox" }] })).ok(),
  ).toBe(true);

  // Fake AI review, finished.
  const res = await api(p, "POST", "/api/ai/reviews", { prKeys: [PR1], engine: "claude-code", origin: "pr", rerun: [PR1] });
  expect(res.ok()).toBe(true);
  await expect
    .poll(async () => {
      const js = (await (await api(p, "GET", "/api/ai/jobs")).json()) as { kind: string; state: string }[];
      const r = js.filter((j) => j.kind === "review");
      return r.length > 0 && r.every((j) => j.state === "done");
    }, { timeout: 20_000 })
    .toBe(true);

  // 1. Inbox
  await p.goto("/inbox");
  await q(p, "app.sidebar.item").filter({ hasText: "Watched" }).first().click();
  await expect(q(p, "inbox.list.row").filter({ hasText: T1 })).toHaveCount(1, { timeout: 20_000 });
  await shot(p, "inbox");

  // 1b. Open the first row: the list becomes the queue ("N of M in queue" in the top bar). M6 only.
  if (prefix !== "before") {
    await q(p, "inbox.list.row").nth(1).click();
    await p.keyboard.press("Enter");
    await expect(q(p, "app.topbar.status.queue")).toContainText("in queue", { timeout: 15_000 });
    await expect(q(p, "review.header.title")).toBeVisible();
    await shot(p, "review-queue");
  }

  // 2. Review header + Overview
  await p.goto(`/pr/${enc(PR1)}?tab=overview`);
  await expect(q(p, "review.header.title")).toBeVisible();
  await expect(q(p, "review.overview.summary.markdown")).toContainText("The row change is small");
  await expect(q(p, "review.header.ai-status")).toContainText("AI review done", { timeout: 15_000 });
  if (prefix !== "before" && prefix !== "before2") {
    await expect(q(p, "review.overview.intent.result.verdict")).toBeVisible({ timeout: 15_000 });
  }
  await shot(p, "review-overview");

  // 2b. Files tab, tree by concern with groups (M6 only).
  if (prefix !== "before" && prefix !== "before2") {
    await p.goto(`/pr/${enc(PR1)}?tab=files`);
    await expect(q(p, "review.header.title")).toBeVisible();
    await expect(q(p, "review.files.group").first()).toBeVisible({ timeout: 15_000 });
    await expect(q(p, "review.files.group.step").first()).toBeVisible();
    await shot(p, "files-guided");
  }

  // 3. Files tab with the findings rail
  await p.goto(`/pr/${enc(PR1)}?tab=files`);
  await expect(q(p, "review.header.title")).toBeVisible();
  await q(p, "review.files.file")
    .filter({ has: p.locator('[data-prr="review.files.file.name"]', { hasText: /^Row\.tsx$/ }) })
    .first()
    .click();
  await expect(q(p, "review.findings.item").first()).toBeVisible({ timeout: 15_000 });
  await expect(q(p, "review.viewer.ai-comment").first()).toBeVisible({ timeout: 15_000 });
  await shot(p, "files-findings");

  // 4. Submit review dialog (needs a draft: accept one finding)
  await q(p, "review.findings.item")
    .first()
    .locator('[data-prr="review.findings.item.actions.accept"]')
    .click();
  await expect(q(p, "review.drafts.title")).toHaveText("Drafts 1");
  await p.keyboard.press("Shift+S");
  await expect(q(p, "confirm.dialog")).toBeVisible();
  await shot(p, "submit-dialog");
  await p.keyboard.press("Escape");

  // 5. Settings > AI
  await p.goto("/settings/ai");
  await expect(q(p, "settings.ai.engine")).toBeVisible();
  await expect(q(p, "settings.ai.engine.item").first()).toBeVisible();
  await shot(p, "settings-ai");

  // 6. Settings > Repos (watched repo row; path rules live there after M6)
  await p.goto("/settings/repos");
  await expect(q(p, "settings.content")).toHaveAttribute("data-tab", "repos");
  await expect(q(p, "settings.repos.watched.item").first()).toBeVisible({ timeout: 15_000 });
  await shot(p, "settings-repos");

  // 7. Settings > Review
  await p.goto("/settings/review");
  await expect(q(p, "settings.content")).toHaveAttribute("data-tab", "review");
  await shot(p, "settings-review");

  await ctx.context.close();
});
