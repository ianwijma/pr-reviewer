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
// `PRR_FAKE_CLUSTERS=1` adds look-alike PRs and the cluster screens; unset keeps the old five screens.
const CLUSTERS = !!process.env.PRR_FAKE_CLUSTERS && process.env.PRR_FAKE_CLUSTERS !== "0";
const REPOS = ["ianwijma/prr-sandbox", "acme/widgets", "acme/web", "acme/api", "acme/docs", "acme/infra", "acme/web-admin", "acme/mobile"].map((r) => {
  const [owner, name] = r.split("/");
  return { forge: "github", owner, name };
});
const PR1 ="github:github.com/ianwijma/prr-sandbox#1";

const q = (page: Page, hook: string) => page.locator(`[data-prr="${hook}"]`);
const base = () => new URL(aiAppUrl()).origin;
const api = (page: Page, method: string, url: string, data?: unknown) =>
  page.request.fetch(`${base()}${url}`, { method, data, headers: { Origin: base() } });

// The next write to this PR answers with `status` once (see the fail-once control of the fake forge).
const FAIL_PR = "acme/web#2301";
const failOnce = async (page: Page, pr: string | null, status = 500) => {
  const res = await page.request.post(`${process.env.PRR_E2E_AI_FAKE}/__control/fail-once`, { data: { pr, status } });
  if (res.status() !== 204) throw new Error(`fail-once: ${res.status()}`);
};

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

    if (CLUSTERS) await api(p, "PUT", "/api/watched-repos", { repos: REPOS });

    // 2. Inbox, no selection
    await openWatchedInbox(p);
    await shot(p, "inbox", theme);

    if (CLUSTERS) {
      // Grouped by cluster, then back to the flat list.
      const group = q(p, "inbox.toolbar.group-value").first();
      await group.click();
      await q(p, "inbox.list.cluster").first().waitFor({ timeout: 10_000 }).catch(() => {});
      await shot(p, "inbox-grouped", theme);
      await group.click();
      await p.waitForTimeout(300);
    }

    // 1. Inbox, three rows ticked (row checkbox exists before M7); the cluster rows when there are some
    const clusterRows = q(p, "inbox.list.row").filter({ has: q(p, "inbox.list.row.title.cluster") });
    const pick = CLUSTERS && (await clusterRows.count()) >= 3 ? clusterRows : q(p, "inbox.list.row");
    for (let i = 0; i < 3; i++) await pick.nth(i).locator('[data-prr="inbox.list.row.checkbox"]').click();
    await shot(p, "inbox-selected", theme);

    // 3. Bulk page
    await p.goto("/bulk");
    if (CLUSTERS) {
      await q(p, "bulk.clusters.item").first().waitFor({ timeout: 20_000 });
      await q(p, "bulk.clusters.item").filter({ hasText: "lodash" }).first().click();
      await q(p, "bulk.detail.members.table.row").first().waitFor({ timeout: 15_000 });
      await q(p, "bulk.detail.members.header.check").click();
      await p.waitForTimeout(2500);
      await q(p, "bulk.detail.sampling.suggested.action").click({ timeout: 3000 }).catch(() => {});
      await q(p, "bulk.detail.summary.action").click();
      await q(p, "ai-confirm.footer.start").click();
      await q(p, "bulk.detail.summary.body.text").waitFor({ timeout: 30_000 }).catch(() => {});
    }
    await shot(p, "bulk", theme);

    if (CLUSTERS) {
      // Review in cluster mode (the representative), then back to the cluster.
      await q(p, "bulk.detail.representative.open").click();
      await q(p, "review.header.cluster").waitFor({ timeout: 20_000 });
      await shot(p, "review-cluster", theme);
      await q(p, "review.header.cluster.back").click();
      await q(p, "bulk.confirm.action.approve").waitFor({ timeout: 15_000 });

      // Confirm dialog, then the run.
      await q(p, "bulk.confirm.action.approve").click();
      await q(p, "bulk-confirm.footer.run").waitFor({ timeout: 15_000 });
      await shot(p, "bulk-confirm", theme);
      // The first write to one PR fails once: a 502 leaves an unknown step.
      await failOnce(p, FAIL_PR, 502);
      await q(p, "bulk-confirm.footer.run").click();
      await q(p, "bulk-run.footer.audit").waitFor({ timeout: 30_000 });
      await q(p, "bulk-run.header.title").filter({ hasText: "finished" }).waitFor({ timeout: 60_000 });
      await q(p, "bulk-run.results.table.result.check").first().waitFor({ timeout: 10_000 });
      await shot(p, "bulk-run-unknown", theme);
      // Check finds nothing on the PR: the step becomes failed, with Retry.
      await q(p, "bulk-run.results.table.result.check").first().click();
      await q(p, "bulk-run.failed.retry").waitFor({ timeout: 20_000 });
      await shot(p, "bulk-run-failed", theme);
      await q(p, "bulk-run.footer.audit").click();
    } else {
      await p.goto("/audit");
    }

    // 4. Audit log (filtered on the run when there is one)
    await q(p, "audit.header.title").waitFor({ timeout: 15_000 });
    if (CLUSTERS) {
      // The run still has a failed step: its Retry button sits in the header.
      await q(p, "audit.header.retry").waitFor({ timeout: 15_000 });
      await shot(p, "audit-retry", theme);
      await q(p, "audit.header.retry").click();
      await q(p, "bulk-run.failed.retry").click();
      await q(p, "bulk-run.header.title").filter({ hasText: "finished" }).waitFor({ timeout: 60_000 });
      await q(p, "bulk-run.failed").waitFor({ state: "detached", timeout: 30_000 });
      await shot(p, "bulk-run-retried", theme);
      await p.keyboard.press("Escape");
      await q(p, "bulk-run.content").waitFor({ state: "detached", timeout: 10_000 }).catch(() => {});
    }
    await shot(p, "audit", theme);

    // 5. AI jobs panel
    await p.goto("/jobs");
    await q(p, "ai-jobs.table.row").first().waitFor({ timeout: 15_000 });
    await shot(p, "jobs", theme);

    await ctx.context.close();
  });
}
