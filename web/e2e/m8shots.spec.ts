import { test, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { aiAppUrl, FAKE_TOKEN, openApp, setAiScenario } from "./support";

// M8 before/after screenshots, light and dark, on the AI server (fake GitHub + fake claude).
// Run: `SHOTS=1 SHOT_DIR=<dir> SHOT_PREFIX=before|after pnpm -C web exec playwright test m8shots`.
// Files: `${SHOT_PREFIX}-<name>-<theme>.png`. Screenshots only: no assertions on M8 UI.
// With `SHOT_PREFIX=after` the repo gets a local clone path (a temp git repo whose remote matches it).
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

/** A throwaway clone whose `origin` is the sandbox repo; returns its path. */
const makeClone = (): string => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "prr-m8-clone-"));
  const git = (...args: string[]) => execFileSync("git", ["-C", d, ...args], { stdio: "ignore" });
  git("init", "-q");
  git("remote", "add", "origin", "https://github.com/ianwijma/prr-sandbox.git");
  return d;
};

for (const theme of ["light", "dark"] as const) {
  test(`@shots m8 ${theme}: review header chip and banner, settings repos and data, jobs`, async ({ browser }) => {
    test.setTimeout(180_000);
    const ctx = await openApp(browser, theme, aiAppUrl());
    const p = ctx.page;
    await p.clock.setFixedTime(FIXED_NOW);
    setAiScenario("findings");
    await api(p, "POST", "/api/accounts/github", { token: FAKE_TOKEN });
    await api(p, "PUT", "/api/watched-repos", { repos: [{ forge: "github", owner: "ianwijma", name: "prr-sandbox" }] });

    // A finished fake review, so the jobs panel has a row.
    await api(p, "POST", "/api/ai/reviews", { prKeys: [PR1], engine: "claude-code", origin: "pr", rerun: [PR1] });
    for (let i = 0; i < 40; i++) {
      const res = await api(p, "GET", "/api/ai/jobs");
      const js = res.ok() ? ((await res.json()) as { kind: string; state: string }[]) : [];
      const r = js.filter((j) => j.kind === "review");
      if (r.length > 0 && r.every((j) => j.state === "done")) break;
      await p.waitForTimeout(500);
    }

    // 1. Review header: mode chip and the API-only banner.
    await p.goto(`/pr/${encodeURIComponent(PR1)}?tab=overview`);
    await q(p, "review.header.mode").waitFor({ timeout: 20_000 });
    await p.waitForTimeout(500);
    await shot(p, "review", theme);

    // 2. Settings > Repos; after: a local clone is set for the repo.
    if (prefix === "after") {
      const repos = await (await api(p, "GET", "/api/checkout/repos")).json();
      const id = (repos as { repoId: number }[])[0]?.repoId;
      if (id !== undefined) await api(p, "PUT", `/api/watched-repos/${id}/checkout-path`, { path: makeClone() });
    }
    await p.goto("/settings/repos");
    await q(p, "settings.repos.watched").waitFor({ timeout: 15_000 });
    await shot(p, "settings-repos", theme);

    // 3. Settings > Data
    await p.goto("/settings/data");
    await p.waitForTimeout(500);
    await shot(p, "settings-data", theme);

    // 4. Jobs
    await p.goto("/jobs");
    await q(p, "ai-jobs.table.row").first().waitFor({ timeout: 15_000 });
    await shot(p, "jobs", theme);

    await ctx.context.close();
  });
}
