import { expect, test, type BrowserContext, type Locator, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { aiAppUrl, FAKE_TOKEN, openApp, setAiScenario, type Watch } from "./support";

// M5 AI reviews against fake-github + fake-claude + fake-codex, on the second prr of the run (see global-setup.ts):
// it has its own state, so it can connect an account, merge and submit without touching the other specs.
// Scenarios switch per run through the scenario file the fakes read on every invocation (setAiScenario).
// Findings: Row.tsx (in sandbox #1 and #2) has one finding in the diff, one outside it that relates to the change,
// and one on the whole file. Sandbox #5 holds a fake AWS key for the secrets warning.
// Screenshots: `SHOTS=1 SHOTS_DIR=<dir> pnpm -C web exec playwright test ai.spec -g "@shots"`.
test.describe.configure({ mode: "serial" });

const PR1 = "github:github.com/ianwijma/prr-sandbox#1";
const PR2 = "github:github.com/ianwijma/prr-sandbox#2";
const PR5 = "github:github.com/ianwijma/prr-sandbox#5";
const T1 = "Small change: two files";
const T2 = "Threads: inline review conversation";
const T5 = "Bump lodash from 4.17.20 to 4.17.21";
const enc = encodeURIComponent;

const dir = process.env.SHOTS_DIR ?? process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
// The fake forges stamp their data 2026-12-09T12:00Z; "now" is a little later, so ages do not drift.
const FIXED_NOW = new Date("2026-12-09T15:00:00Z");

const shot = async (page: Page, name: string) => {
  fs.mkdirSync(dir, { recursive: true });
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(dir, `${name}.png`) });
};

const q = (page: Page, hook: string) => page.locator(`[data-prr="${hook}"]`);

/** Same-origin API call as the page itself. */
const api = (page: Page, method: string, url: string, data?: unknown) =>
  page.request.fetch(`${new URL(aiAppUrl()).origin}${url}`, { method, data, headers: { Origin: new URL(aiAppUrl()).origin } });

async function connect(page: Page): Promise<void> {
  expect((await api(page, "POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
  expect(
    (await api(page, "PUT", "/api/watched-repos", { repos: [{ forge: "github", owner: "ianwijma", name: "prr-sandbox" }] })).ok(),
  ).toBe(true);
}

interface Job {
  id: number;
  prKey: string;
  state: string;
  kind: string;
}

const jobs = async (page: Page): Promise<Job[]> => (await (await api(page, "GET", "/api/ai/jobs")).json()) as Job[];

/** Queue reviews through the API, also for PRs that were reviewed at this head already. */
async function startReviews(page: Page, prKeys: string[]): Promise<void> {
  const res = await api(page, "POST", "/api/ai/reviews", { prKeys, engine: "claude-code", origin: "pr", rerun: prKeys });
  expect(res.ok(), `start reviews: ${res.status()} ${await res.text()}`).toBe(true);
}

/** Start reviews through the API (the UI path is covered by the first test) and wait until every one of them is done. */
async function reviewDone(page: Page, prKeys: string[]): Promise<void> {
  const before = new Set((await jobs(page)).map((j) => j.id));
  await startReviews(page, prKeys);
  await expect
    .poll(async () => {
      const fresh = (await jobs(page)).filter((j) => !before.has(j.id) && j.kind === "review");
      return fresh.length === prKeys.length && fresh.every((j) => j.state === "done");
    }, { timeout: 20_000 })
    .toBe(true);
}

async function openInboxWatched(page: Page): Promise<void> {
  await page.goto("/inbox");
  await page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: "Watched" }).first().click();
  await expect(q(page, "inbox.list.row").filter({ hasText: T1 })).toHaveCount(1, { timeout: 20_000 });
}

const row = (page: Page, title: string): Locator => q(page, "inbox.list.row").filter({ hasText: title });
async function selectRows(page: Page, titles: string[]): Promise<void> {
  for (const t of titles) await row(page, t).locator('[data-prr="inbox.list.row.checkbox"]').click();
}

async function openPr(page: Page, key: string, tab: string): Promise<void> {
  await page.goto(`/pr/${enc(key)}?tab=${tab}`);
  await expect(q(page, "review.header.title")).toBeVisible();
}

/** Files tab with Row.tsx open, so its three findings are in the rail and the in-diff one is under its line. */
async function openRowDiff(page: Page, key: string, open = 3): Promise<void> {
  await openPr(page, key, "files");
  await q(page, "review.files.file").filter({ has: page.locator('[data-prr="review.files.file.name"]', { hasText: /^Row\.tsx$/ }) }).first().click();
  await expect(q(page, "review.findings.item")).toHaveCount(open, { timeout: 15_000 });
  await expect(q(page, "review.viewer.ai-comment").first()).toBeVisible({ timeout: 15_000 });
}

const card = (page: Page, title: string): Locator => q(page, "review.findings.item").filter({ hasText: title });
const IN_DIFF = "Missing guard on the repo label";
const OUTSIDE = "Caller outside the diff ignores the new wrapper";

// ---- the flow ----

let context: BrowserContext;
let page: Page;
let w: Watch;

test.describe("flow", () => {
  test.beforeAll(async ({ browser }) => {
    ({ context, page, w } = await openApp(browser, "light", aiAppUrl()));
    setAiScenario("findings");
    await connect(page);
    // The verify pass defaults on and would hide the rejected finding; this flow counts the raw ones.
    const settings = (await (await api(page, "GET", "/api/settings")).json()) as { ai: Record<string, unknown> };
    settings.ai.verify = false;
    expect((await api(page, "PUT", "/api/settings", settings)).ok()).toBe(true);
  });
  test.afterAll(async () => {
    await context.close();
  });
  test.afterEach(async ({}, info) => {
    if (info.status !== info.expectedStatus && w.consoleErrors.length) console.log(`console errors:\n${w.consoleErrors.join("\n")}`);
  });

  test("inbox: select two PRs, confirm, the jobs panel lists them and both finish", async () => {
    await openInboxWatched(page);
    await selectRows(page, [T1, T2]);
    await page.keyboard.press("Shift+I");
    await expect(q(page, "ai-confirm.dialog")).toBeVisible();
    await expect(q(page, "ai-confirm.header.title")).toContainText("Start AI review for 2 PRs");
    await expect(q(page, "ai-confirm.prs.list.item")).toHaveCount(2);
    await q(page, "ai-confirm.footer.start").click();
    await expect(q(page, "ai-confirm.result.queued.value")).toHaveText("2 reviews queued");
    await q(page, "ai-confirm.footer.jobs").click();
    await expect(page).toHaveURL(/\/jobs$/);
    await expect(q(page, "ai-jobs.table.row")).toHaveCount(2);
    await expect(q(page, "ai-jobs.table.state")).toHaveText(["Done", "Done"], { timeout: 20_000 });
  });

  test("findings show in the rail and in the diff, and the Start button opens the confirm", async () => {
    await openRowDiff(page, PR1);
    await expect(card(page, IN_DIFF).locator('[data-prr="review.findings.item.severity"]')).toHaveText("High");
    await expect(card(page, OUTSIDE).locator('[data-prr="review.findings.item.location"]')).toContainText("Row.tsx");
    await expect(q(page, "review.viewer.ai-comment").filter({ hasText: IN_DIFF })).toBeVisible();
    await q(page, "review.findings.engine-row.start").click();
    await expect(q(page, "ai-confirm.dialog")).toBeVisible();
    await expect(q(page, "ai-confirm.prs.list.item")).toHaveCount(1);
    await page.keyboard.press("Escape");
    await expect(q(page, "ai-confirm.dialog")).toHaveCount(0);
  });

  test("overview shows the AI summary", async () => {
    await openPr(page, PR1, "overview");
    await expect(q(page, "review.overview.summary.markdown")).toContainText("The row change is small");
  });

  test("the PR header chip and the inbox AI column show the real run state (C4)", async () => {
    await openPr(page, PR1, "overview");
    await expect(q(page, "review.header.ai-status")).toContainText("AI review done · 3 findings · Claude Code", { timeout: 15_000 });
    await openInboxWatched(page);
    await expect(row(page, T1).locator('[data-prr="inbox.list.row.ai.badge"]')).toHaveText("3 findings", { timeout: 15_000 });
    await expect(row(page, T5).locator('[data-prr="inbox.list.row.ai.unreviewed"]')).toBeVisible();
  });

  test("accept a finding: the draft carries the AI badge, then submit the review", async () => {
    await openRowDiff(page, PR1);
    await card(page, IN_DIFF).locator('[data-prr="review.findings.item.actions.accept"]').click();
    // The rail lists open findings by default: the accepted one leaves it.
    await expect(q(page, "review.findings.item")).toHaveCount(2);
    await expect(q(page, "review.drafts.title")).toHaveText("Drafts 1");
    await q(page, "review.drafts.toggle").click();
    await expect(q(page, "review.drafts.row.source")).toHaveText("AI-accepted");
    await q(page, "review.drafts.toggle").click();
    await page.keyboard.press("Shift+S");
    await expect(q(page, "confirm.dialog")).toBeVisible();
    await q(page, "confirm.summary.input.text").fill("One finding from the AI review, checked by me.");
    const submit = page.waitForResponse((r) => r.url().endsWith("/review") && r.request().method() === "POST");
    await page.keyboard.press("Control+Enter");
    const answer = (await (await submit).json()) as { ok: boolean; items: { ok: boolean }[] };
    expect(answer.ok).toBe(true);
    expect(answer.items).toHaveLength(1);
    await expect(q(page, "confirm-progress.header.state")).toHaveText("Posted");
    await q(page, "confirm-progress.footer.close").click();
    await expect(q(page, "review.drafts.title")).toHaveText("Drafts 0");
  });

  test("dismiss a finding with a reason, then reopen it", async () => {
    await openRowDiff(page, PR1, 2);
    const c = card(page, OUTSIDE);
    await c.locator('[data-prr="review.findings.item.actions.dismiss.button"]').click();
    await q(page, "review.findings.item.actions.dismiss.menu.reason").filter({ hasText: "Not important" }).click();
    await expect(q(page, "review.findings.item")).toHaveCount(1);
    await q(page, "review.findings.filters.status").selectOption("dismissed");
    await expect(c).toHaveAttribute("data-status", "dismissed");
    await expect(c.locator('[data-prr="review.findings.item.actions.dismissed"]')).toContainText("Not important");
    await c.locator('[data-prr="review.findings.item.actions.reopen"]').click();
    await q(page, "review.findings.filters.status").selectOption("open");
    await expect(c).toHaveAttribute("data-status", "open");
  });

  test("chat: two turns, answers stream in", async () => {
    setAiScenario("ok");
    await openPr(page, PR1, "files");
    await page.keyboard.press(".");
    await expect(q(page, "chat.drawer")).toBeVisible();
    const input = q(page, "chat.drawer.composer.input");
    for (const [i, text] of ["What does this change do?", "Is anything risky?"].entries()) {
      await input.fill(text);
      await page.keyboard.press("Control+Enter");
      await expect(q(page, "chat.drawer.message.text").filter({ hasText: "Fake answer from fake-claude." })).toHaveCount(i + 1, { timeout: 15_000 });
    }
    await expect(page.locator('[data-prr="chat.drawer.message"][data-author="me"]')).toHaveCount(2);
  });

  test("cancel a slow job from the drawer", async () => {
    setAiScenario("slow");
    await startReviews(page, [PR2]);
    await page.goto("/jobs");
    const running = q(page, "ai-jobs.table.row").filter({ has: page.locator('[data-prr="ai-jobs.table.state"]', { hasText: "Running" }) });
    await expect(running).toHaveCount(1, { timeout: 15_000 });
    await running.click();
    await expect(q(page, "ai-jobs.drawer")).toBeVisible();
    await q(page, "ai-jobs.drawer.footer.cancel").click();
    await expect(q(page, "ai-jobs.table.state").filter({ hasText: "Cancelled" })).toHaveCount(1, { timeout: 15_000 });
    await expect(running).toHaveCount(0);
  });

  test("a usage limit pauses the queue and shows the banner", async () => {
    setAiScenario("limit");
    await startReviews(page, [PR2]);
    await page.goto("/inbox");
    const banner = page.locator('[data-prr="app.banners.item"][data-kind="aiLimit"]');
    await expect(banner).toBeVisible({ timeout: 15_000 });
    await expect(banner).toContainText("Claude");
    // Put the queue back so later runs on this server start again.
    expect((await api(page, "POST", "/api/ai/queue/resume", {})).ok()).toBe(true);
    setAiScenario("findings");
  });

  test("secrets: the review page and the confirm dialog warn, and never show the key", async () => {
    await openPr(page, PR5, "overview");
    const warn = q(page, "review.secrets");
    await expect(warn).toBeVisible({ timeout: 15_000 });
    await expect(q(page, "review.secrets.item")).toContainText("deploy/aws.env:3");
    expect(await warn.innerText()).not.toContain("AKIAFAKEFAKEFAKE0000");

    await openInboxWatched(page);
    await selectRows(page, [T5]);
    await page.keyboard.press("Shift+I");
    await expect(q(page, "ai-confirm.dialog")).toBeVisible();
    await expect(q(page, "ai-confirm.prs.list.item.secrets")).toHaveCount(1);
    await page.keyboard.press("Escape");
    await expect(q(page, "ai-confirm.dialog")).toHaveCount(0);
  });

  test("no request left the local server", async () => {
    expect(w.foreignRequests).toEqual([]);
  });
});

// ---- screenshots, Raycast light and dark ----

test.describe("shots", () => {
  for (const scheme of ["light", "dark"] as const) {
    test(`@shots ai ${scheme}: confirm, settings, findings, dismiss, accept, chat, jobs, overview, secrets`, async ({ browser }) => {
      test.setTimeout(180_000);
      const ctx = await openApp(browser, scheme, aiAppUrl());
      const p = ctx.page;
      await p.clock.setFixedTime(FIXED_NOW);
      setAiScenario("findings");
      await connect(p);
      // Both scheme runs share one server, and a second review of a PR adds its findings to the first one's.
      // So each scheme reviews its own PR and both start from the same state: three open findings, no drafts.
      const [target, title] = scheme === "light" ? [PR1, T1] : [PR2, T2];
      await reviewDone(p, [target]);

      // AI confirm dialog: two selected PRs (the engine row and the model list are in it).
      await openInboxWatched(p);
      await selectRows(p, [title, T5]);
      await p.keyboard.press("Shift+I");
      await expect(q(p, "ai-confirm.dialog")).toBeVisible();
      await expect(q(p, "ai-confirm.prs.list.item")).toHaveCount(2);
      await shot(p, `${scheme}-ai-confirm`);
      await p.keyboard.press("Escape");

      // Settings > AI: engine cards with the model selector.
      await p.goto("/settings/ai");
      await expect(q(p, "settings.ai.engine")).toBeVisible();
      await expect(q(p, "settings.ai.engine.item").first()).toBeVisible();
      await shot(p, `${scheme}-ai-settings-engine`);
      await q(p, "settings.ai.limits").scrollIntoViewIfNeeded();
      await shot(p, `${scheme}-ai-settings-limits`);

      // Inbox AI column: the reviewed PR shows its finding count (C4).
      await openInboxWatched(p);
      await shot(p, `${scheme}-ai-inbox-column`);

      // Findings rail and the finding under its line.
      await openRowDiff(p, target);
      await q(p, "review.viewer.ai-comment").first().scrollIntoViewIfNeeded();
      await shot(p, `${scheme}-ai-findings-rail`);

      // Dismiss menu open on the outside-the-diff finding.
      await card(p, OUTSIDE).locator('[data-prr="review.findings.item.actions.dismiss.button"]').click();
      await expect(q(p, "review.findings.item.actions.dismiss.menu").first()).toBeVisible();
      await shot(p, `${scheme}-ai-dismiss-menu`);
      await q(p, "review.findings.item.actions.dismiss.menu.reason").filter({ hasText: "Not important" }).click();

      // Accept: the draft tray lists it with the AI badge.
      await card(p, IN_DIFF).locator('[data-prr="review.findings.item.actions.accept"]').click();
      await expect(q(p, "review.drafts.title")).toHaveText("Drafts 1");
      await q(p, "review.drafts.toggle").click();
      await expect(q(p, "review.drafts.row.source")).toHaveText("AI-accepted");
      await shot(p, `${scheme}-ai-accepted-draft`);

      // Chat with a streamed answer.
      setAiScenario("ok");
      await p.keyboard.press(".");
      await expect(q(p, "chat.drawer")).toBeVisible();
      await q(p, "chat.drawer.composer.input").fill("What does this change do?");
      await p.keyboard.press("Control+Enter");
      await expect(q(p, "chat.drawer.message.text").filter({ hasText: "Fake answer from fake-claude." })).toHaveCount(1, { timeout: 15_000 });
      await shot(p, `${scheme}-ai-chat`);
      setAiScenario("findings");

      // Jobs panel with the drawer open.
      await p.goto("/jobs");
      await expect(q(p, "ai-jobs.table.row").first()).toBeVisible();
      await q(p, "ai-jobs.table.row").first().click();
      await expect(q(p, "ai-jobs.drawer")).toBeVisible();
      await shot(p, `${scheme}-ai-jobs-drawer`);

      // Overview: the summary card.
      await openPr(p, target, "overview");
      await expect(q(p, "review.overview.summary.markdown")).toContainText("The row change is small");
      await shot(p, `${scheme}-ai-overview-summary`);
      // The PR header AI chip shows the real run state.
      await expect(q(p, "review.header.ai-status")).toContainText("AI review done", { timeout: 15_000 });
      await shot(p, `${scheme}-ai-header-chip`);

      // Secrets warning on the PR with the fake key.
      await openPr(p, PR5, "overview");
      await expect(q(p, "review.secrets")).toBeVisible({ timeout: 15_000 });
      await shot(p, `${scheme}-ai-secrets-warning`);

      await ctx.context.close();
    });
  }
});
