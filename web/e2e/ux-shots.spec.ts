import { expect, test, type BrowserContext, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { aiAppUrl, FAKE_TOKEN, openApp, setAiScenario } from "./support";

// UX before/after screenshots. Run alone:
//   UX_SHOT_DIR=<dir> UX_SHOT_TAG=before SHOTS=1 pnpm -C web exec playwright test e2e/ux-shots.spec.ts
// Files: `NN-<tag>.png` (tag default "before"). Each capture is its own test; the first one needs the fresh first-run server.
test.describe.configure({ mode: "serial" });

const dir = process.env.UX_SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const tag = process.env.UX_SHOT_TAG ?? "before";
const shot = async (page: Page, name: string, clip?: { x: number; y: number; width: number; height: number }) => {
  fs.mkdirSync(dir, { recursive: true });
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(dir, `${name}-${tag}.png`), clip });
};

const q = (page: Page, hook: string) => page.locator(`[data-prr="${hook}"]`);
const PR1 = "github:github.com/ianwijma/prr-sandbox#1";
const enc = encodeURIComponent;

// ---- main prr: fresh, first-run ----

test("@shots ux 01: connect step 1 (GitHub token, Bitbucket form)", async ({ browser }) => {
  const { context, page } = await openApp(browser, "light");
  await expect(q(page, "connect.welcome.title")).toBeVisible();
  await shot(page, "01");
  const bb = q(page, "connect.bitbucket");
  await bb.scrollIntoViewIfNeeded();
  await expect(bb).toBeVisible();
  await shot(page, "01b");
  await context.close();
});

// ---- AI prr: fake claude/codex, own fake GitHub ----

let context: BrowserContext;
let page: Page;
const origin = () => new URL(aiAppUrl()).origin;
const api = (method: string, url: string, data?: unknown) =>
  page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });

test.describe("with account", () => {
  test.beforeAll(async ({ browser }) => {
    ({ context, page } = await openApp(browser, "light", aiAppUrl()));
    setAiScenario("findings");
    expect((await api("POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
    expect((await api("PUT", "/api/watched-repos", { repos: [{ forge: "github", owner: "ianwijma", name: "prr-sandbox" }] })).ok()).toBe(true);
  });
  test.afterAll(async () => {
    await context.close();
  });

  test("@shots ux 04: settings repos with the picker open", async () => {
    await page.goto("/settings/repos");
    await q(page, "settings.repos.watched.header.add").click();
    await expect(q(page, "settings.repos.picker")).toBeVisible();
    await expect(q(page, "settings.repos.picker.item").first()).toBeVisible({ timeout: 15_000 });
    await shot(page, "04");
    // The toolbar after a shift-click range (no-op on the before build: its checks just toggle).
    const checks = q(page, "settings.repos.picker.item.check");
    const n = await checks.count();
    if (n >= 2) {
      await checks.first().click();
      await checks.nth(Math.min(3, n - 1)).click({ modifiers: ["Shift"] });
    }
    await shot(page, "04b");
    // Keyboard focus: from the filter, Arrow Down a few times; the focused row must be visibly marked.
    await q(page, "settings.repos.picker.filter.input").focus();
    for (let i = 0; i < 3; i++) await page.keyboard.press("ArrowDown");
    await shot(page, "04c");
  });

  test("@shots ux 05: settings AI engines right after Re-check", async () => {
    await page.goto("/settings/ai");
    await expect(q(page, "settings.ai.engine.item").first()).toBeVisible();
    await q(page, "settings.ai.engine.header.recheck").click();
    await page.waitForTimeout(100);
    await shot(page, "05");
    await page.waitForTimeout(2000);
    await shot(page, "05b");
    await expect(q(page, "settings.ai.engine.header.result")).toContainText("Checked", { timeout: 10_000 }).catch(() => {});
    await shot(page, "05c");
  });

  test("@shots ux 05d: settings AI engines in the middle of Checking…", async () => {
    await page.goto("/settings/ai");
    await expect(q(page, "settings.ai.engine.item").first()).toBeVisible();
    // Hold the answer so the busy state stays on screen.
    await page.route("**/api/ai/engines/refresh", async (route) => {
      await new Promise((r) => setTimeout(r, 5000));
      await route.continue();
    });
    await q(page, "settings.ai.engine.header.recheck").click();
    await page.waitForTimeout(500);
    await shot(page, "05d");
    await expect(q(page, "settings.ai.engine.header.result")).toContainText("Checked", { timeout: 15_000 }).catch(() => {});
    await page.unroute("**/api/ai/engines/refresh");
  });

  test("@shots ux 06: inbox empty state and right after Refresh", async () => {
    await page.goto("/inbox");
    await page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: "Done" }).first().click();
    await expect(q(page, "inbox.list.state.empty")).toBeVisible({ timeout: 20_000 });
    await shot(page, "06");
    await q(page, "inbox.list.state.empty.action").last().click();
    await page.waitForTimeout(100);
    await shot(page, "06b");
    await expect(q(page, "inbox.list.state.empty.status")).toBeVisible({ timeout: 20_000 }).catch(() => {});
    await shot(page, "06c");
    // Mid refresh: the sync request is held for a few seconds.
    await page.route("**/api/sync", async (route) => {
      if (route.request().method() !== "POST") return route.fallback();
      await new Promise((r) => setTimeout(r, 4000));
      await route.continue();
    });
    await q(page, "inbox.list.state.empty.action").last().click();
    await page.waitForTimeout(500);
    await shot(page, "06d");
    await expect(q(page, "inbox.list.state.empty.status")).toBeVisible({ timeout: 20_000 }).catch(() => {});
    await page.unroute("**/api/sync");
  });

  test("@shots ux 06e: inbox with every section empty lists the likely causes", async () => {
    await page.route("**/api/inbox*", async (route) => {
      if (route.request().method() !== "GET") return route.fallback();
      await route.fulfill({
        json: { prs: [], sectionCounts: {}, repoCounts: {}, syncedAt: new Date().toISOString(), budget: null, budgets: [], repoCaps: [], truncated: [] },
      });
    });
    // Show every cause at once: no repos watched and a fine-grained token.
    await page.route("**/api/state", async (route) => {
      const res = await route.fetch();
      const state = (await res.json()) as { accounts: { tokenKind: string }[]; watchedRepoCount: number };
      state.watchedRepoCount = 0;
      state.accounts = state.accounts.map((a) => ({ ...a, tokenKind: "fineGrained" }));
      await route.fulfill({ response: res, json: state });
    });
    await page.goto("/inbox");
    await expect(q(page, "inbox.list.state.empty.causes")).toBeVisible({ timeout: 20_000 });
    await shot(page, "06e");
    await page.unroute("**/api/inbox*");
    await page.unroute("**/api/state");
  });

  test("@shots ux 07: review overview concerns and files grouped by concern", async () => {
    const res = await api("POST", "/api/ai/reviews", { prKeys: [PR1], engine: "claude-code", origin: "pr", rerun: [PR1] });
    expect(res.ok(), `start review: ${res.status()}`).toBe(true);
    await expect
      .poll(async () => {
        const jobs = (await (await api("GET", "/api/ai/jobs")).json()) as { kind: string; state: string }[];
        return jobs.some((j) => j.kind === "review" && j.state === "done");
      }, { timeout: 25_000 })
      .toBe(true);
    await page.goto(`/pr/${enc(PR1)}?tab=overview`);
    await expect(q(page, "review.header.title")).toBeVisible();
    await expect(q(page, "review.overview.summary.concern").first()).toBeVisible({ timeout: 15_000 });
    await shot(page, "07");
    await page.goto(`/pr/${enc(PR1)}?tab=files`);
    await expect(q(page, "review.files")).toBeVisible();
    await q(page, "review.files.mode.option").filter({ hasText: "Concern" }).click();
    await page.waitForTimeout(300);
    await shot(page, "07b");
    // One group folded (no-op on the before build, where groups do not fold).
    await q(page, "review.files.group").first().click();
    await page.waitForTimeout(300);
    await shot(page, "07c");
  });

  test("@shots ux 09: settings repos, find local clones and the folder picker", async () => {
    await page.goto("/settings/repos");
    const find = q(page, "settings.repos.checkout.find.title");
    await expect(find).toBeVisible({ timeout: 15_000 });
    await find.scrollIntoViewIfNeeded();
    await shot(page, "09");
    await q(page, "settings.repos.checkout.find.add.browse").click();
    await expect(page.locator("dialog[open]")).toBeVisible();
    await expect(page.locator("dialog[open] [data-prr$='.item']").first()).toBeVisible({ timeout: 10_000 }).catch(() => {});
    await shot(page, "09b");
    await page.keyboard.press("Escape");
    await expect(page.locator("dialog[open]")).toHaveCount(0);
  });

  test("@shots ux 09c: checkout settings after Scan for clones", async () => {
    // A clone of the watched repo under a scan root of its own.
    const scanRoot = fs.mkdtempSync(path.join(os.tmpdir(), "prr-scan-"));
    const repo = path.join(scanRoot, "prr-sandbox");
    fs.mkdirSync(repo);
    execFileSync("git", ["init", "-q", repo]);
    execFileSync("git", ["-C", repo, "remote", "add", "origin", "https://github.com/ianwijma/prr-sandbox.git"]);
    try {
      await page.goto("/settings/repos");
      const find = q(page, "settings.repos.checkout.find.title");
      await expect(find).toBeVisible({ timeout: 15_000 });
      await q(page, "settings.repos.checkout.find.add.input").fill(scanRoot);
      await q(page, "settings.repos.checkout.find.add.button").click();
      await q(page, "settings.repos.checkout.find.scan").click();
      await expect(q(page, "settings.repos.checkout.find.result")).toContainText("Found 1 clone", { timeout: 20_000 });
      await find.scrollIntoViewIfNeeded();
      await shot(page, "09c");
    } finally {
      fs.rmSync(scanRoot, { recursive: true, force: true });
    }
  });

  test("@shots ux 10: settings appearance with theme previews", async () => {
    await page.goto("/settings/appearance");
    await expect(page.locator("[data-theme-id]").first()).toBeVisible();
    await page.waitForTimeout(700);
    await shot(page, "10");
    await q(page, "settings.appearance.themes.item.preview").first().click();
    await expect(page.locator("dialog[open], [role=dialog]").first()).toBeVisible();
    await page.waitForTimeout(700);
    await shot(page, "10b");
  });
});
