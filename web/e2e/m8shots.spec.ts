import { test, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { aiAppUrl, FAKE_TOKEN, openApp, setAiScenario } from "./support";

// M8 before/after screenshots, light and dark, on the AI server (fake GitHub + fake claude).
// Run: `SHOTS=1 SHOT_DIR=<dir> SHOT_PREFIX=before|after pnpm -C web exec playwright test m8shots`.
// Files: `${SHOT_PREFIX}-<name>-<theme>.png`. Screenshots only: no assertions on M8 UI.
// With `SHOT_PREFIX=after` the sandbox repo gets a local clone (long path, a temp git repo whose remote matches it)
// and acme/widgets stays without one, so both "Checkout" and "API only" show up side by side.
test.describe.configure({ mode: "serial" });

const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const prefix = process.env.SHOT_PREFIX ?? "shot";
const after = prefix === "after";
const FIXED_NOW = new Date("2026-12-09T15:00:00Z");
const PR1 = "github:github.com/ianwijma/prr-sandbox#1";
const PR_API = "github:github.com/acme/widgets#12";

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

/** A throwaway clone with a long path whose `origin` is the sandbox repo; returns its path. */
const makeClone = (): string => {
  const parent = fs.mkdtempSync(path.join(os.tmpdir(), "prr-m8-"));
  const d = path.join(parent, "someone/projects/company/very-long-repository-name");
  fs.mkdirSync(d, { recursive: true });
  const git = (...args: string[]) => execFileSync("git", ["-C", d, ...args], { stdio: "ignore" });
  git("init", "-q");
  git("remote", "add", "origin", "https://github.com/ianwijma/prr-sandbox.git");
  return d;
};

for (const theme of ["light", "dark"] as const) {
  test(`@shots m8 ${theme}: review header chip and banner, settings repos and data, jobs, start dialog`, async ({ browser }) => {
    test.setTimeout(240_000);
    const ctx = await openApp(browser, theme, aiAppUrl());
    const p = ctx.page;
    await p.clock.setFixedTime(FIXED_NOW);
    setAiScenario("findings");
    await api(p, "POST", "/api/accounts/github", { token: FAKE_TOKEN });
    await api(p, "PUT", "/api/watched-repos", {
      repos: [
        { forge: "github", owner: "ianwijma", name: "prr-sandbox" },
        { forge: "github", owner: "acme", name: "widgets" },
      ],
    });

    // After: the sandbox repo gets a local clone, widgets does not.
    if (after) {
      const repos = (await (await api(p, "GET", "/api/checkout/repos")).json()) as { repoId: number; repo: string }[];
      const id = repos.find((r) => r.repo === "prr-sandbox")?.repoId;
      if (id !== undefined) await api(p, "PUT", `/api/watched-repos/${id}/checkout-path`, { path: makeClone() });
    }

    // Finished fake reviews, so the jobs panel has a row of each mode.
    await api(p, "POST", "/api/ai/reviews", { prKeys: [PR1, PR_API], engine: "claude-code", origin: "pr", rerun: [PR1, PR_API] });
    for (let i = 0; i < 60; i++) {
      const res = await api(p, "GET", "/api/ai/jobs");
      const js = res.ok() ? ((await res.json()) as { kind: string; state: string }[]) : [];
      const r = js.filter((j) => j.kind === "review");
      if (r.length >= 2 && r.every((j) => j.state === "done")) break;
      await p.waitForTimeout(500);
    }

    // 1. Review header: mode chip (checkout) and the API-only banner variant.
    // The fake review cannot fetch a real PR head into the clone (the stored status says "Fetch failed"), so the
    // status answer for this PR is faked as checkout for the shot of the Checkout chip.
    if (after) {
      await p.route(/\/api\/prs\/[^/]+\/checkout$/, (route) =>
        decodeURIComponent(route.request().url()).includes("prr-sandbox")
          ? route.fulfill({ json: { mode: "checkout", reason: null, sparse: false, path: "/home/someone/projects/company/very-long-repository-name" } })
          : route.continue(),
      );
    }
    // The fake review cannot fetch a real PR head into the clone (the stored status says "Fetch failed"), so the
    // status answer for this PR is faked as checkout for the shot of the Checkout chip.
    if (after) {
      await p.route(/\/api\/prs\/[^/]+\/checkout$/, (route) =>
        decodeURIComponent(route.request().url()).includes("prr-sandbox")
          ? route.fulfill({ json: { mode: "checkout", reason: null, sparse: false, path: "/home/someone/projects/company/very-long-repository-name" } })
          : route.continue(),
      );
    }
    await p.goto(`/pr/${encodeURIComponent(PR1)}?tab=overview`);
    if (after) await q(p, "review.header.mode").waitFor({ timeout: 20_000 });
    await p.waitForTimeout(800);
    await shot(p, "review", theme);
    if (after) {
      await p.goto(`/pr/${encodeURIComponent(PR_API)}?tab=overview`);
      await q(p, "review.checkout-banner").waitFor({ timeout: 20_000 });
      await p.waitForTimeout(500);
      await shot(p, "review-api", theme);
    }

    // 2. Settings > Repos, with the long clone path.
    await p.goto("/settings/repos");
    await q(p, "settings.repos.watched").waitFor({ timeout: 15_000 });
    await p.waitForTimeout(600);
    await shot(p, "settings-repos", theme);

    // 2b. States the real data cannot show: "(sparse)", the "Use <detected path>" button and the inline path error.
    if (after) {
      const mk = (repoId: number, repo: string, over: Record<string, unknown>) => ({
        repoId, forge: "github", owner: "acme", repo, checkoutPath: null, detectedPath: null,
        mode: "api", reason: `no local checkout set for acme/${repo}`, sparse: false, ...over,
      });
      const LONG = "/home/someone/projects/company/very-long-repository-name";
      let list: ReturnType<typeof mk>[] = [];
      await p.route("**/api/checkout/repos", (route) => route.fulfill({ json: list }));
      await p.route(/\/api\/watched-repos\/102\/checkout-path$/, (route) =>
        route.fulfill({ status: 400, json: { message: `Not a git repository: ${LONG}` } }),
      );
      const show = async (hook: string) => {
        await p.goto("/settings/repos");
        await q(p, hook).first().waitFor({ timeout: 15_000 });
        await p.waitForTimeout(300);
      };
      // Sparse: a sparse checkout row next to a plain one.
      list = [
        mk(101, "api", { checkoutPath: LONG, mode: "checkout", reason: null, sparse: true }),
        mk(103, "web", { checkoutPath: "/home/someone/code/web", mode: "checkout", reason: null }),
      ];
      await show("settings.repos.checkout.list.item.sparse");
      await shot(p, "settings-repos-sparse", theme);
      // Detected: the "Use <path>" button with a long path, next to the mode chip.
      const own = mk(101, "api", { checkoutPath: "/home/someone/code/api", mode: "checkout", reason: null });
      list = [own, mk(103, "web", { detectedPath: LONG })];
      await show("settings.repos.checkout.list.item.detected");
      await shot(p, "settings-repos-detected", theme);
      // Error: the same button, saved, and the server says no.
      list = [own, mk(102, "billing", { detectedPath: LONG })];
      await show("settings.repos.checkout.list.item.detected");
      await q(p, "settings.repos.checkout.list.item.detected").first().click();
      await q(p, "settings.repos.checkout.list.item.error").waitFor({ timeout: 10_000 });
      await shot(p, "settings-repos-error", theme);
      await p.unroute("**/api/checkout/repos");
    }

    // 3. Settings > Data: no worktrees (disabled button), then some (enabled button, listing faked).
    await p.goto("/settings/data");
    await p.waitForTimeout(800);
    await shot(p, "settings-data", theme);
    if (after) {
      await p.route("**/api/worktrees", (route) =>
        route.request().method() === "GET"
          ? route.fulfill({ json: { count: 3, bytes: 199 * 1024 * 1024, root: "/home/someone/.cache/prr/worktrees" } })
          : route.continue(),
      );
      await p.goto("/settings/data");
      await p.getByText(/Deletes 3 worktrees/).waitFor({ timeout: 10_000 });
      await shot(p, "settings-data-enabled", theme);
      await p.unroute("**/api/worktrees");
    }

    // 4. Jobs: a Checkout and an API only row.
    // The fake review cannot build a real worktree (the clone is not the real repo), so the jobs answer is
    // rewritten for the shot: sandbox jobs say "checkout", widgets keeps "api".
    if (after) {
      await p.route("**/api/ai/jobs", async (route) => {
        const res = await route.fetch();
        const js = (await res.json()) as { prKey: string; mode?: string }[];
        await route.fulfill({ response: res, json: js.map((j) => (j.prKey.includes("prr-sandbox") ? { ...j, mode: "checkout" } : j)) });
      });
    }
    await p.goto("/jobs");
    await q(p, "ai-jobs.table.row").first().waitFor({ timeout: 15_000 });
    await shot(p, "jobs", theme);
    if (after) await p.unroute("**/api/ai/jobs");

    // 5. Start AI dialog with a mixed selection: "Checkout for 1 of 2".
    if (after) {
      await p.goto("/inbox");
      await q(p, "inbox.list.row").first().waitFor({ timeout: 20_000 });
      for (const name of [/Select .*prr-sandbox #2/, /Select .*widgets #12/]) {
        await p.getByRole("checkbox", { name }).first().click();
      }
      await q(p, "inbox.bulkbar.action.ai-review").click();
      await q(p, "ai-confirm.prs").waitFor({ timeout: 10_000 }).catch(() => {});
      await p.getByText(/Checkout for \d+ of \d+/).waitFor({ timeout: 10_000 });
      await shot(p, "start-dialog", theme);
    }

    await ctx.context.close();
  });
}
