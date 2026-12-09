import { expect, test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { FAKE_TOKEN, openApp, origin } from "./support";

// Audit log screen. It runs after review.spec.ts, whose writes (against the fake GitHub) are logged,
// so the real log has rows; the empty state is checked with /api/audit routed in the browser.
// The file name sorts after flow.spec.ts on purpose: the flow spec needs a server with no account yet.
test.describe.configure({ mode: "serial" });

test("audit log lists the writes of the review run", async ({ browser }) => {
  const { context, page, w } = await openApp(browser);
  await page.goto("/audit");
  await expect(page.locator('[data-prr="audit.header.title"]')).toHaveText("Audit log");
  const rows = page.locator('[data-prr="audit.table.row"]');
  await expect(rows.first()).toBeVisible();
  await expect(page.locator('[data-prr="audit.header.count"]')).toHaveText(`${await rows.count()} entries`);
  expect(w.consoleErrors).toEqual([]);
  await context.close();
});

const api = (page: Page, method: "POST" | "PUT", url: string, data: unknown) =>
  page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });

const connect = async (page: Page) => {
  expect((await api(page, "POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
  expect(
    (await api(page, "PUT", "/api/watched-repos", { repos: [{ owner: "ianwijma", name: "prr-sandbox" }] })).ok(),
  ).toBe(true);
};

test("audit log shows the empty state", async ({ browser }) => {
  const { context, page, w } = await openApp(browser);
  await connect(page);
  await page.route("**/api/audit*", (route) => route.fulfill({ json: { entries: [], total: 0 } }));
  await page.goto("/audit");
  await expect(page.locator('[data-prr="audit.header.title"]')).toHaveText("Audit log");
  await expect(page.locator('[data-prr="audit.header.count"]')).toHaveText("0 entries");
  await expect(page.locator('[data-prr="audit.table.empty"]')).toHaveText(
    "No actions yet. Everything prr posts for you shows up here.",
  );
  expect(w.consoleErrors).toEqual([]);
  await context.close();
});

const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");

const entry = (id: number, at: string, over: Record<string, unknown>) => ({
  id,
  at,
  forge: "github",
  prKey: "github:github.com/acme/api#4412",
  repo: "acme/api",
  number: 4412,
  action: "comment.line",
  summary: "Line comment posted (auth/refresh.ts:95)",
  result: "ok",
  url: "https://github.com/acme/api/pull/4412",
  ...over,
});

for (const scheme of ["light", "dark"] as const) {
test(`@shots audit log screenshot ${scheme}`, async ({ browser }) => {
  const { context, page } = await openApp(browser, scheme);
  await connect(page);
  const entries = [
    entry(5, "2026-12-08T10:42:18", {}),
    entry(4, "2026-12-08T10:31:07", { number: 4398, summary: "Approved", action: "review.approve" }),
    entry(3, "2026-12-08T10:14:55", {
      number: 4409,
      summary: "Approved",
      action: "review.approve",
      result: "failed",
      detail: "GitHub answered 403",
      bulkId: "bulk-0007",
    }),
    entry(2, "2026-12-08T09:40:12", { number: 4376, summary: "Merged with squash, source branch deleted", action: "pr.merge" }),
    entry(1, "2026-12-07T16:05:09", { number: 316, repo: "acme/infra", summary: "Comment posted on the PR", action: "comment.pr" }),
  ];
  await page.route("**/api/audit*", (route) => route.fulfill({ json: { entries, total: entries.length } }));
  await page.goto("/audit");
  // AUDIT_SHOT names another output (used once to capture the old placeholder page).
  if (!process.env.AUDIT_SHOT) await expect(page.locator('[data-prr="audit.table.row"]').first()).toBeVisible();
  else await expect(page.locator('[data-prr^="audit."]').first()).toBeVisible();
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(300);
  fs.mkdirSync(dir, { recursive: true });
  await page.screenshot({ path: path.join(dir, `${process.env.AUDIT_SHOT ?? "audit-log"}${scheme === "dark" ? "-dark" : ""}.png`) });
  await context.close();
});
}
