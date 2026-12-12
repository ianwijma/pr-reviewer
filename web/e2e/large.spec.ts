import { expect, test, type BrowserContext, type Page } from "@playwright/test";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import readline from "node:readline";
import { FAKE_TOKEN, openApp, origin, type Watch } from "./support";

// M10 WP3: large inputs, all generated in code (crates/testkit/src/large.rs).
// - inbox: 5,000 PRs over 200 repos on a prr of its own (the fake answers it with PRR_FAKE_LARGE_INBOX=1)
// - review: PR 3001 (3,001 files), 20000 (one 20,000-line file), 500 (500 review threads) on the shared prr
test.describe.configure({ mode: "serial" });

const root = path.resolve(import.meta.dirname, "..", "..");
const bin = (name: string, env: string): string => {
  const p = process.env[env] ?? path.join(root, "target", "debug", name);
  if (!fs.existsSync(p)) throw new Error(`large.spec: ${name} not found at ${p}`);
  return p;
};
const firstLine = (child: ChildProcess, what: string): Promise<string> =>
  new Promise((resolve, reject) => {
    const rl = readline.createInterface({ input: child.stdout! });
    const timer = setTimeout(() => reject(new Error(`${what} printed no URL in 20 s`)), 20_000);
    rl.once("line", (l) => {
      clearTimeout(timer);
      resolve(l.trim());
    });
    child.once("exit", (c) => {
      clearTimeout(timer);
      reject(new Error(`${what} exited early (code ${c})`));
    });
  });

const key = (n: number) => encodeURIComponent(`github:github.com/ianwijma/prr-sandbox#${n}`);
const numbers = (s: string) => Number(s.replace(/[^0-9]/g, ""));

test.describe("inbox with 5,000 PRs over 200 repos", () => {
  let fake: ChildProcess;
  let prr: ChildProcess;
  let prrEnv: NodeJS.ProcessEnv;
  let dir: string;
  let context: BrowserContext;
  let page: Page;
  let w: Watch;
  let appUrl: string;

  test.beforeAll(async ({ browser }) => {
    dir = fs.mkdtempSync(path.join(os.tmpdir(), "prr-e2e-large-"));
    fake = spawn(bin("fake-github", "FAKE_GITHUB_BIN"), [], {
      env: { ...process.env, PRR_FAKE_LARGE_INBOX: "1" },
      stdio: ["ignore", "pipe", "inherit"],
    });
    const fakeUrl = await firstLine(fake, "fake-github (large)");
    prrEnv = {
      ...process.env,
      PRR_CONFIG_DIR: dir,
      PRR_SECRETS: "file",
      PRR_GITHUB_API_URL: fakeUrl,
      // The update check asks the fake, never the real GitHub (test-only variable, decision 196).
      PRR_RELEASES_API_URL: fakeUrl,
      PRR_BITBUCKET_API_URL: process.env.PRR_E2E_FAKE_BB ?? fakeUrl,
      PRR_CLAUDE_BIN: path.join(dir, "no-such-claude"),
      PRR_CODEX_BIN: path.join(dir, "no-such-codex"),
    };
    prr = spawn(bin("prr", "PRR_BIN"), ["--no-open"], { env: prrEnv, stdio: ["ignore", "pipe", "inherit"] });
    appUrl = await firstLine(prr, "prr (large)");
    ({ context, page, w } = await openApp(browser, "light", appUrl));
    const base = new URL(appUrl).origin;
    const api = (method: "POST" | "PUT", url: string, data: unknown) =>
      page.request.fetch(`${base}${url}`, { method, data, headers: { Origin: base } });
    expect((await api("POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
    const repos = Array.from({ length: 200 }, (_, i) => ({ owner: "bulk-org", name: `svc-${String(i).padStart(3, "0")}` }));
    expect((await api("PUT", "/api/watched-repos", { repos })).ok()).toBe(true);
  });
  test.afterAll(async () => {
    await context?.close();
    if (prrEnv) spawnSync(bin("prr", "PRR_BIN"), ["stop"], { env: prrEnv, stdio: "ignore" });
    prr?.kill();
    fake?.kill();
    if (dir) fs.rmSync(dir, { recursive: true, force: true });
  });

  test("the list holds fewer than 200 row elements and scrolls", async () => {
    await page.goto("/inbox");
    await page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: "Watched" }).first().click();
    const rows = page.locator('[data-prr="inbox.list.row"]');
    const t = Date.now();
    await expect(rows.first()).toBeVisible({ timeout: 25_000 });
    // The sync fills the cache in about a second; wait for all of it, not only the first page.
    await expect
      .poll(async () => numbers(await page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: "Watched" }).first().innerText()), { timeout: 25_000 })
      .toBeGreaterThanOrEqual(5000);
    console.log(`LARGE e2e inbox: first row and 5,000 count after ${Date.now() - t} ms`);
    expect(await rows.count()).toBeLessThan(200);

    const firstBefore = await rows.first().getAttribute("data-key");
    const scroll = page.locator('[data-prr="inbox.list.scroll"]');
    const t2 = Date.now();
    await scroll.evaluate((el) => {
      el.scrollTop = el.scrollHeight;
    });
    await expect.poll(async () => rows.first().getAttribute("data-key")).not.toBe(firstBefore);
    console.log(`LARGE e2e inbox: scrolled to the end in ${Date.now() - t2} ms`);
    expect(await rows.count()).toBeLessThan(200);
    // The last row of the list is reachable.
    await scroll.evaluate((el) => {
      el.scrollTop = el.scrollHeight;
    });
    await expect(rows.last()).toBeVisible();
    expect(w.consoleErrors).toEqual([]);
  });
});

test.describe("big PRs on the review screen", () => {
  let context: BrowserContext;
  let page: Page;
  let w: Watch;

  test.beforeAll(async ({ browser }) => {
    ({ context, page, w } = await openApp(browser));
    const api = (method: "POST" | "PUT", url: string, data: unknown) =>
      page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });
    expect((await api("POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
    expect(
      (await api("PUT", "/api/watched-repos", { repos: [{ owner: "ianwijma", name: "prr-sandbox" }, { owner: "acme", name: "widgets" }] })).ok(),
    ).toBe(true);
  });
  test.afterAll(async () => {
    await context.close();
  });

  const q = (hook: string) => page.locator(`[data-prr="${hook}"]`);
  const lines = () => page.locator("diffs-container [data-line]");

  test("3,001 files: 3,000 listed and the cap notice says so", async () => {
    const t = Date.now();
    await page.goto(`/pr/${key(3001)}?tab=files`);
    await expect(q("review.header.title")).toBeVisible();
    await expect(q("review.viewer.paging-notice")).toContainText("3,000 of 3,001 files shown");
    await expect(lines().first()).toBeVisible();
    console.log(`LARGE e2e 3,001 files: review screen ready after ${Date.now() - t} ms, ${await q("review.files.file").count()} tree rows in the DOM`);
    await expect(q("review.files.file").first()).toBeVisible();
  });

  test("a file without patch shows the notice, the other files still render", async () => {
    await page.goto(`/pr/${key(3002)}?tab=files`);
    await expect(q("review.header.title")).toBeVisible();
    await expect(lines().first()).toBeVisible();
    await page.locator('[data-prr="review.files.file"]').filter({ hasText: "file-0007.txt" }).click();
    await expect(q("review.viewer.notice")).toBeVisible();
  });

  test("one 20,000-line file opens, stays under 200 line elements and scrolls", async () => {
    const t = Date.now();
    await page.goto(`/pr/${key(20000)}?tab=files`);
    await expect(q("review.header.title")).toBeVisible();
    await expect(lines().first()).toBeVisible({ timeout: 20_000 });
    console.log(`LARGE e2e 20,000-line file: first lines after ${Date.now() - t} ms`);
    expect(await lines().count()).toBeLessThan(200);
    const t2 = Date.now();
    // The scroller is the nearest ancestor of the diff that overflows; scroll it to the end.
    const scrolled = await page.evaluate(() => {
      for (let el = document.querySelector("diffs-container")?.parentElement; el; el = el.parentElement) {
        if (el.scrollHeight > el.clientHeight + 100) {
          el.scrollTop = el.scrollHeight;
          return el.scrollHeight;
        }
      }
      return 0;
    });
    expect(scrolled).toBeGreaterThan(20_000 * 10);
    await expect(page.locator("diffs-container").getByText("ROW_20000").first()).toBeVisible({ timeout: 10_000 });
    console.log(`LARGE e2e 20,000-line file: scrolled to the end in ${Date.now() - t2} ms`);
    expect(await lines().count()).toBeLessThan(200);
  });

  test("500 review threads render", async () => {
    const t = Date.now();
    await page.goto(`/pr/${key(500)}?tab=files`);
    await expect(q("review.header.title")).toBeVisible();
    await expect(lines().first()).toBeVisible({ timeout: 20_000 });
    await expect(q("review.viewer.thread").first()).toBeVisible({ timeout: 20_000 });
    console.log(`LARGE e2e 500 threads: first thread after ${Date.now() - t} ms, ${await q("review.viewer.thread").count()} thread elements in the DOM`);
    expect(w.consoleErrors).toEqual([]);
  });
});
