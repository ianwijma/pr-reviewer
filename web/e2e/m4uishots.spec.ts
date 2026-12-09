import { expect, test, type Locator, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { FAKE_BB_EMAIL, FAKE_BB_TOKEN, FAKE_TOKEN, openApp, origin } from "./support";

// M4 UI screenshots (tags + tasks), raycast light and dark. Used for before and after comparisons.
// Every UI step tolerates a missing element so the same spec runs on the state before the UI exists
// (the shot is then taken of whatever the same page shows). A failed step is logged as SOFT-FAIL.
// Run alone: `SHOTS=1 SHOT_DIR=<dir> pnpm -C web exec playwright test m4uishots`.
// The browser clock is fixed, so relative ages ("3 h ago") do not drift between runs.
test.describe.configure({ mode: "serial" });
test.use({ actionTimeout: 4000 });

const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
// The fake forges stamp their data 2026-12-09T12:00Z; "now" is a little later.
const FIXED_NOW = new Date("2026-12-09T15:00:00Z");

const shot = async (page: Page, name: string) => {
  fs.mkdirSync(dir, { recursive: true });
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(dir, `${name}.png`) });
};
const soft = async (what: string, fn: () => Promise<unknown>) => {
  try {
    await fn();
  } catch (e) {
    console.log(`SOFT-FAIL ${what}: ${(e as Error).message.split("\n")[0]}`);
  }
};
const api = (page: Page, method: string, url: string, data?: unknown) =>
  page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });

const SEEDED_TASK = "Round the refresh window down, not up";
const BB_KEY = "bitbucket:bitbucket.org/prr-sandbox/api#1";
const MANY_TAGS = ["urgent", "billing", "flaky-test", "needs-follow-up", "security-review", "perf", "docs", "refactor", "release", "hotfix", "cleanup", "design"];

for (const scheme of ["light", "dark"] as const) {
  test(`@shots m4 ui ${scheme}: inbox, tags, review header, tasks`, async ({ browser }) => {
    test.setTimeout(120_000);
    const { context, page } = await openApp(browser, scheme);
    await page.clock.setFixedTime(FIXED_NOW);
    // The server stamps the sync time with the real clock; make it "20 s ago" on the fixed clock.
    await page.route(/\/api\/inbox(\?|$)/, async (route) => {
      try {
        const res = await route.fetch();
        const json = await res.json();
        if (json && typeof json === "object" && "syncedAt" in json) json.syncedAt = new Date(FIXED_NOW.getTime() - 20_000).toISOString();
        await route.fulfill({ response: res, json });
      } catch {
        await route.continue();
      }
    });
    const q = (hook: string) => page.locator(`[data-prr="${hook}"]`);
    const row = (forge: "gh" | "bb") => page.locator(`[data-prr="inbox.list.row"][data-forge="${forge}"]`);
    /** Make the first row of a forge the current one (`j` moves down from the top). */
    const focusRow = async (forge: "gh" | "bb") => {
      await page.locator("body").click({ position: { x: 5, y: 5 } }).catch(() => {});
      const want = await row(forge).first().getAttribute("data-key");
      for (let i = 0; i < 30; i++) {
        if ((await page.locator('[data-prr="inbox.list.row"][data-current]').first().getAttribute("data-key").catch(() => null)) === want) return;
        await page.keyboard.press("j");
      }
    };
    const popover = (): Locator => q("tags.popover");
    const closePopover = async () => {
      await page.keyboard.press("Escape");
      await page.keyboard.press("Escape");
      await page.waitForTimeout(150);
    };
    /** Open the manage menu of a tag row (hover reveals the "…" button). */
    const openMenu = async (tag: string) => {
      const item = q("tags.popover.item").filter({ hasText: tag }).first();
      await item.hover();
      await item.locator('[data-prr="tags.popover.item.actions"]').click();
      await q("tags.popover.menu").waitFor({ timeout: 2000 });
    };

    expect((await api(page, "POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
    expect((await api(page, "POST", "/api/accounts/bitbucket", { email: FAKE_BB_EMAIL, token: FAKE_BB_TOKEN })).ok()).toBe(true);
    expect(
      (
        await api(page, "PUT", "/api/watched-repos", {
          repos: [
            { forge: "github", owner: "ianwijma", name: "prr-sandbox" },
            { forge: "bitbucket", owner: "prr-sandbox", name: "api" },
            { forge: "bitbucket", owner: "prr-sandbox", name: "web" },
          ],
        })
      ).ok(),
    ).toBe(true);

    // Both scheme runs share one server: start each from the same state (no tags, no seeded task).
    await soft("reset tags", async () => {
      const reply = await (await api(page, "GET", "/api/tags")).json();
      for (const t of reply.tags ?? []) await api(page, "DELETE", `/api/tags/${encodeURIComponent(t.tag)}`);
    });
    await soft("reset task", async () => {
      const d = await (await api(page, "GET", `/api/prs/${encodeURIComponent(BB_KEY)}`)).json();
      for (const t of d.tasks ?? []) if (t.body === SEEDED_TASK) await api(page, "DELETE", `/api/prs/${encodeURIComponent(BB_KEY)}/tasks/${encodeURIComponent(t.id)}`);
    });

    await page.goto("/inbox");
    await page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: "Watched" }).first().click();
    await expect(q("inbox.list.row").filter({ hasText: "Add session token refresh" })).toHaveCount(1, { timeout: 20_000 });
    await expect(row("gh")).not.toHaveCount(0);

    // tags-empty (and the forge labels block): popover on a GitHub row while no tags exist yet.
    await soft("tags-empty", async () => {
      await focusRow("gh");
      await page.keyboard.press("l");
      await page.getByText("No tags yet").waitFor({ timeout: 3000 });
    });
    await shot(page, `${scheme}-tags-empty`);
    await closePopover();

    // Seed local tags: many tags over the Bitbucket PRs and every GitHub row, so rows carry chips and the popover scrolls.
    const bbKeys = (
      await row("bb").evaluateAll((rows) => rows.map((r) => r.getAttribute("data-key") ?? ""))
    ).filter(Boolean);
    const ghKeys = (await row("gh").evaluateAll((rows) => rows.map((r) => r.getAttribute("data-key") ?? ""))).filter(Boolean);
    const put = async (key: string, tags: string[]) =>
      expect((await api(page, "PUT", `/api/prs/${encodeURIComponent(key)}/tags`, { tags })).ok()).toBe(true);
    await put(BB_KEY, ["urgent", "needs-follow-up"]);
    const others = [...bbKeys.filter((k) => k !== BB_KEY), ...ghKeys];
    for (const [i, k] of others.entries()) {
      await put(k, ["urgent", ...MANY_TAGS.slice(1).filter((_, j) => (i + j) % 4 === 0)]);
    }
    // Make sure every tag exists at least once.
    await put(ghKeys[0]!, MANY_TAGS);
    await page.reload();
    await page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: "Watched" }).first().click();
    await expect(q("inbox.list.row").filter({ hasText: "Add session token refresh" })).toHaveCount(1, { timeout: 20_000 });

    // inbox: list with a Bitbucket and a GitHub row; both carry tag chips (seeded above).
    await expect(q("inbox.list.row.tags.tag").first()).toBeVisible({ timeout: 10_000 }).catch(() => {});
    await shot(page, `${scheme}-inbox`);

    // tags-popover: many tags, `l` on the Bitbucket PR row (scroll cue under the list).
    await focusRow("bb");
    await page.keyboard.press("l");
    await page.waitForTimeout(300);
    await shot(page, `${scheme}-tags-popover`);

    // tags-labels: GitHub row, list scrolled to the end so the read-only forge labels block shows.
    await closePopover();
    await focusRow("gh");
    await page.keyboard.press("l");
    await page.waitForTimeout(300);
    await soft("tags-labels", async () => {
      await q("tags.popover.list").evaluate((el) => {
        el.scrollTop = el.scrollHeight;
      });
      await q("tags.popover.labels").scrollIntoViewIfNeeded();
    });
    await shot(page, `${scheme}-tags-labels`);
    await closePopover();

    // tags-create: type a new name.
    await focusRow("bb");
    await page.keyboard.press("l");
    await page.waitForTimeout(300);
    await soft("tags-create", async () => {
      await q("tags.popover.input.field").fill("sec");
      await q("tags.popover.item-create").waitFor({ timeout: 2000 });
    });
    await shot(page, `${scheme}-tags-create`);
    await soft("tags-create clear", async () => q("tags.popover.input.field").fill(""));

    // tags-manage: open the "…" menu (Rename, Delete) on a tag row when it exists, else same as popover.
    await soft("tags-manage", async () => openMenu("flaky-test"));
    await shot(page, `${scheme}-tags-manage`);

    // tags-rename: inline field with the new name typed.
    await soft("tags-rename", async () => {
      await q("tags.popover.menu.item").filter({ hasText: "Rename" }).first().click();
      await q("tags.popover.rename.value").waitFor({ timeout: 2000 });
      await q("tags.popover.rename.value").fill("flaky-tests");
    });
    await shot(page, `${scheme}-tags-rename`);

    // tags-duplicate: the new name is the same as another tag, case-insensitive.
    await soft("tags-duplicate", async () => {
      await q("tags.popover.rename.value").fill("Billing");
      await page.keyboard.press("Enter");
      await q("tags.popover.error").waitFor({ timeout: 2000 });
    });
    await shot(page, `${scheme}-tags-duplicate`);
    await soft("tags-duplicate cancel", async () => {
      await page.keyboard.press("Escape");
      await page.waitForTimeout(150);
    });

    // tags-delete-confirm: "urgent" is on GitHub and Bitbucket PRs, so the confirm names both counts.
    await soft("tags-delete-confirm", async () => {
      await openMenu("urgent");
      await q("tags.popover.menu.item").filter({ hasText: "Delete" }).first().click();
      await q("tags.popover.delete-confirm").waitFor({ timeout: 2000 });
    });
    await shot(page, `${scheme}-tags-delete-confirm`);
    await closePopover();

    // review-header: Bitbucket PR, Conversation tab.
    await page.goto(`/pr/${encodeURIComponent(BB_KEY)}?tab=conversation`);
    await expect(q("review.header.title")).toContainText("Add session token refresh");
    await page.waitForTimeout(500);
    await shot(page, `${scheme}-review-header`);

    // review-tags-popover: the same popover opened with `l` in the header.
    await soft("review-tags-popover", async () => {
      await page.keyboard.press("l");
      await popover().waitFor({ timeout: 3000 });
    });
    await shot(page, `${scheme}-review-tags-popover`);
    await closePopover();

    // tasks-tab: whatever renders for ?tab=tasks before the tab exists.
    await page.goto(`/pr/${encodeURIComponent(BB_KEY)}?tab=tasks`);
    await expect(q("review.header.title")).toContainText("Add session token refresh");
    await q("review.tasks").waitFor({ timeout: 3000 }).catch(() => {});
    // After: the form open on the PR with some text, as the mockup frame shows it.
    const newTask = q("review.tasks.header.new");
    if (await newTask.isVisible().catch(() => false)) {
      await newTask.click();
      await q("review.tasks.composer.input.field").fill("Check that the proration credit is shown on the invoice preview");
    }
    await page.waitForTimeout(500);
    await shot(page, `${scheme}-tasks-tab`);

    // tasks-list: an open task linked to a comment (shows the quote), form closed.
    const detail = await (await api(page, "GET", `/api/prs/${encodeURIComponent(BB_KEY)}`)).json().catch(() => null);
    const comment = (detail?.comments ?? []).find((c: { body: string; isMine: boolean }) => c.body.length > 20 && !c.isMine) ?? (detail?.comments ?? [])[0];
    if (comment) {
      await api(page, "POST", `/api/prs/${encodeURIComponent(BB_KEY)}/tasks`, { body: SEEDED_TASK, commentId: comment.id });
    }
    await page.goto(`/pr/${encodeURIComponent(BB_KEY)}?tab=tasks`);
    await expect(q("review.header.title")).toContainText("Add session token refresh");
    await q("review.tasks").waitFor({ timeout: 3000 }).catch(() => {});
    await page.waitForTimeout(500);
    await shot(page, `${scheme}-tasks-list`);

    // tasks-edit: the linked task in edit mode.
    const linked = q("review.tasks.item").filter({ hasText: "Round the refresh window" }).first();
    await soft("tasks-edit", async () => {
      await linked.locator('[data-prr="review.tasks.item.text"]').click({ timeout: 3000 });
      await linked.locator('[data-prr="review.tasks.item.actions.edit"]').click({ timeout: 3000 });
      await q("review.tasks.composer").waitFor({ timeout: 2000 });
    });
    await shot(page, `${scheme}-tasks-edit`);
    await soft("tasks-edit cancel", async () => {
      await page.keyboard.press("Escape");
      await page.waitForTimeout(150);
    });

    // tasks-delete-confirm.
    await soft("tasks-delete-confirm", async () => {
      await linked.locator('[data-prr="review.tasks.item.text"]').click({ timeout: 3000 });
      await linked.locator('[data-prr="review.tasks.item.actions.delete"]').click({ timeout: 3000 });
      await q("review.tasks.confirm").waitFor({ timeout: 2000 });
    });
    await shot(page, `${scheme}-tasks-delete-confirm`);

    // tasks-empty: a Bitbucket PR without tasks.
    const emptyKey = bbKeys.find((k) => k !== BB_KEY);
    if (emptyKey) {
      await page.goto(`/pr/${encodeURIComponent(emptyKey)}?tab=tasks`);
      await q("review.header.title").waitFor({ timeout: 10_000 });
      await q("review.tasks.empty").waitFor({ timeout: 3000 }).catch(() => {});
      await page.waitForTimeout(500);
    }
    await shot(page, `${scheme}-tasks-empty`);
    await context.close();
  });
}
