import { expect, test, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { FAKE_TOKEN, openApp, origin } from "./support";

// Folder picker screenshots. Run alone:
//   UX_SHOT_DIR=<dir> UX_SHOT_TAG=after SHOTS=1 pnpm -C web exec playwright test e2e/folder-picker-shots.spec.ts
// Files: `11-<tag>.png` (default theme), `11b-<tag>.png` (dark), `11c-<tag>.png` (error), `11d-<tag>.png` (empty filter).
// The `before` tag only knows the old dialog, so it takes `11` alone.
const dir = process.env.UX_SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const tag = process.env.UX_SHOT_TAG ?? "before";
const old = tag === "before";

const api = (page: Page, method: "POST" | "PUT", url: string, data: unknown) =>
  page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });

const DAY = 86_400_000;
function makeTree(): { root: string; clone: string } {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "prr-picker-"));
  const base = path.join(root, "projects");
  const names: Array<[string, boolean, number]> = [
    ["api-gateway", true, 2],
    ["archive", false, 190],
    ["design-system", true, 9],
    ["dotfiles", true, 41],
    ["experiments", false, 14],
    ["notes", false, 1],
    ["prr-sandbox", true, 0],
    ["website", true, 5],
    [".cache", false, 3],
    [".config", false, 8],
  ];
  for (const [n, git, ago] of names) {
    const p = path.join(base, n);
    fs.mkdirSync(p, { recursive: true });
    if (git) execFileSync("git", ["init", "-q", p]);
    const t = new Date(Date.now() - ago * DAY);
    fs.utimesSync(p, t, t);
  }
  const clone = path.join(base, "prr-sandbox");
  execFileSync("git", ["-C", clone, "remote", "add", "origin", "https://github.com/ianwijma/prr-sandbox.git"]);
  for (const sub of ["docs", "src", "target"]) fs.mkdirSync(path.join(clone, sub));
  fs.mkdirSync(path.join(base, "empty-dir"));
  return { root, clone };
}

test("@shots folder picker: list, dark theme, error", async ({ browser }) => {
  const { root, clone } = makeTree();
  try {
    for (const scheme of old ? (["light"] as const) : (["light", "dark"] as const)) {
      const { context, page } = await openApp(browser, scheme);
      expect((await api(page, "POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
      expect((await api(page, "PUT", "/api/watched-repos", { repos: [{ owner: "ianwijma", name: "prr-sandbox" }] })).ok()).toBe(true);
      const repos = (await (await page.request.get(`${origin()}/api/checkout/repos`)).json()) as Array<{ repoId: number }>;
      const id = repos[0]!.repoId;
      const put = await api(page, "PUT", `/api/watched-repos/${id}/checkout-path`, { path: clone });
      expect(put.ok(), await put.text()).toBe(true);
      const settings = await (await page.request.get(`${origin()}/api/settings`)).json();
      expect((await api(page, "PUT", "/api/settings", { ...settings, theme: process.env.UX_THEME ?? "raycast", modes: {} })).ok()).toBe(true);
      await page.goto("/settings/repos");
      const browse = page.locator('[data-prr$=".list.item.browse"]').first();
      await expect(browse).toBeVisible({ timeout: 15_000 });
      await browse.click();
      const dlg = page.locator("dialog[open]");
      await expect(dlg).toBeVisible();
      await expect(dlg.getByText("docs", { exact: true })).toBeVisible({ timeout: 10_000 });
      // Up to the folder that holds the clones.
      await page.keyboard.press("Backspace");
      await expect(dlg.getByText("api-gateway", { exact: true })).toBeVisible();
      // Same row highlighted in both versions: the new picker selects the folder it came out of, the old one needs arrows.
      if (old) for (let i = 0; i < 7; i++) await page.keyboard.press("ArrowDown");
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(400);
      fs.mkdirSync(dir, { recursive: true });
      const file = (n: string) => path.join(dir, `${n}-${tag}.png`);
      await page.screenshot({ path: file(scheme === "light" ? "11" : "11b") });
      if (!old && scheme === "light") {
        // Hidden folders on: the list is longer than the dialog, so it scrolls (bottom fade).
        await dlg.getByRole("checkbox", { name: "Show hidden folders" }).check();
        await expect(dlg.getByText(".config", { exact: true })).toBeVisible();
        await page.waitForTimeout(300);
        await page.screenshot({ path: file("11e") });
        await dlg.getByRole("checkbox", { name: "Show hidden folders" }).uncheck();
        await dlg.getByRole("button", { name: "Edit path" }).click();
        const field = dlg.getByRole("textbox", { name: "Path" });
        await field.fill(path.join(root, "projects", "nope"));
        await field.press("Enter");
        await expect(dlg.getByRole("alert")).toBeVisible();
        await page.waitForTimeout(300);
        await page.screenshot({ path: file("11c") });
        await dlg.getByRole("button", { name: "Go to parent folder" }).click();
        await expect(dlg.getByText("api-gateway", { exact: true })).toBeVisible();
        await dlg.getByRole("searchbox", { name: "Filter folders" }).fill("zzz");
        await page.waitForTimeout(300);
        await page.screenshot({ path: file("11d") });
      }
      await context.close();
    }
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});
