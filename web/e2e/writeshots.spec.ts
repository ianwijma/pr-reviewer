import { expect, test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { FAKE_TOKEN, openApp, origin } from "./support";

// Screenshots of the M3 write UI (draft tray, submit dialog, merge dialog, header), raycast light and dark.
// Run alone: `SHOTS=1 SHOT_DIR=<dir> pnpm -C web exec playwright test writeshots`.
// HEADER_SHOT=review-header-before takes only the header shot (used once before the header change).
test.describe.configure({ mode: "serial" });

const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const only = process.env.HEADER_SHOT;
const shot = async (page: Page, name: string) => {
  fs.mkdirSync(dir, { recursive: true });
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(dir, `${name}.png`) });
};
const key = (n: number) => encodeURIComponent(`github:github.com/ianwijma/prr-sandbox#${n}`);
const api = (page: Page, method: string, url: string, data?: unknown) =>
  page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });

for (const scheme of ["light", "dark"] as const) {
  test(`@shots write UI ${scheme}: header, tray, submit and merge dialogs`, async ({ browser }) => {
    const sfx = scheme === "dark" ? "-dark" : "";
    const { context, page } = await openApp(browser, scheme);
    await api(page, "POST", "/api/accounts/github", { token: FAKE_TOKEN });
    await api(page, "PUT", "/api/watched-repos", { repos: [{ owner: "ianwijma", name: "prr-sandbox" }] });
    const q = (hook: string) => page.locator(`[data-prr="${hook}"]`);

    await page.goto(`/pr/${key(1)}?tab=overview`);
    await expect(q("review.header.title")).toBeVisible();
    if (only) {
      await shot(page, only);
      await context.close();
      return;
    }
    await shot(page, `review-header-after${sfx}`);

    const pk = key(1);
    const { headSha } = (await (await api(page, "GET", `/api/prs/${pk}`)).json()) as { headSha: string };
    const draft = (body: string, line: number, ai = false) =>
      api(page, "POST", `/api/prs/${pk}/drafts`, { subject: "line", path: "src/lib.rs", side: "right", line, body, origin: ai ? "ai" : "human", expectedHeadSha: headSha });
    for (const res of [
      await draft("Old token stays valid after rotate(); revoke it first.", 78, true),
      await draft("Lock around rotate() so two tabs cannot race.", 41),
    ]) {
      expect(res.status(), await res.text()).toBe(200);
    }
    await page.reload();
    await expect(q("review.drafts.title")).toContainText("Drafts 2");
    await q("review.drafts.toggle").click();
    await expect(q("review.drafts.row")).toHaveCount(2);
    await shot(page, `draft-tray${sfx}`);
    await q("review.drafts.toggle").click();

    // Drafts that were written on an older head (the fake cannot push a commit, so the list answer is marked).
    const staleList = /\/api\/prs\/[^/]+\/drafts$/;
    await page.route(staleList, async (route) => {
      if (route.request().method() !== "GET") return route.continue();
      const res = await route.fetch();
      const list = (await res.json()) as Array<Record<string, unknown>>;
      return route.fulfill({ response: res, json: list.map((d) => ({ ...d, stale: true })) });
    });
    await page.reload();
    await expect(q("review.stale")).toBeVisible();
    await shot(page, `stale-drafts-banner${sfx}`);
    await page.unroute(staleList);
    await page.reload();
    await expect(q("review.drafts.title")).toContainText("Drafts 2");

    // The comment box on a line: its Add to drafts is the only filled button on the screen.
    await page.goto(`/pr/${pk}?tab=files`);
    await expect(q("review.header.title")).toBeVisible();
    await expect(page.locator("diffs-container [data-line]").first()).toBeVisible();
    await page.locator("body").click({ position: { x: 5, y: 5 } });
    await page.keyboard.press("c");
    await expect(q("review.composer")).toBeVisible();
    await q("review.composer.input.field").fill("Could this be a const?");
    await shot(page, `composer-line${sfx}`);
    await page.keyboard.press("Escape");
    await page.goto(`/pr/${pk}?tab=overview`);
    await expect(q("review.drafts.title")).toContainText("Drafts 2");

    await page.keyboard.press("Shift+S");
    await expect(q("confirm.dialog")).toBeVisible();
    await page.keyboard.press("m");
    await q("confirm.summary.input.text").fill("Two notes on token rotation, see the drafts.");
    await shot(page, `submit-dialog${sfx}`);
    await page.keyboard.press("Control+Enter");
    await expect(q("confirm-progress.header.state")).toHaveText("Posted");
    await shot(page, `submit-progress${sfx}`);
    await q("confirm-progress.footer.close").click();

    await page.keyboard.press("Shift+M");
    await expect(q("merge.footer.merge")).toBeVisible();
    await shot(page, `merge-dialog${sfx}`);
    await page.keyboard.press("Escape");

    // The options describe a newer head than the one on screen (answer rewritten in the browser).
    const optsUrl = /\/api\/prs\/[^/]+\/merge-options$/;
    await page.route(optsUrl, async (route) => {
      const res = await route.fetch();
      const body = (await res.json()) as Record<string, unknown>;
      return route.fulfill({ response: res, json: { ...body, headSha: "9".repeat(40) } });
    });
    await page.keyboard.press("Shift+M");
    await expect(q("merge-blocked.gates.item.reload")).toBeVisible();
    await shot(page, `merge-head-changed${sfx}`);
    await page.keyboard.press("Escape");
    await page.unroute(optsUrl);

    await page.goto(`/pr/${key(2)}?tab=overview`);
    await expect(q("review.header.title")).toBeVisible();
    await page.keyboard.press("Shift+M");
    await expect(q("merge-blocked.footer.merge")).toBeVisible();
    await shot(page, `merge-blocked${sfx}`);
    await page.keyboard.press("Escape");

    // Sandbox #4: the viewer approved it, so the More menu offers to withdraw the approval.
    await page.goto(`/pr/${key(4)}?tab=overview`);
    await expect(q("review.header.title")).toBeVisible();
    await q("review.header.action.more").click();
    await q("review.header.more.menu.withdraw").click();
    await expect(q("review.header.more.menu.withdraw.dialog")).toBeVisible();
    await q("review.header.more.menu.withdraw.input").fill("Found a problem in the retry loop, withdrawing until it is fixed.");
    await shot(page, `withdraw-dialog${sfx}`);
    await context.close();
  });
}
