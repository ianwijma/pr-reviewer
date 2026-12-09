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

    await page.goto(`/pr/${key(2)}?tab=overview`);
    await expect(q("review.header.title")).toBeVisible();
    await page.keyboard.press("Shift+M");
    await expect(q("merge-blocked.footer.merge")).toBeVisible();
    await shot(page, `merge-blocked${sfx}`);
    await context.close();
  });
}
