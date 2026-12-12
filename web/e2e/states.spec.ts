import { expect, test, type Browser, type Page } from "@playwright/test";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import readline from "node:readline";
import { FAKE_TOKEN } from "./support";

// Error states (plan 3.14, M10 WP4): forge down, offline, sync failed, stale marker.
// This spec starts its own prr behind a small proxy to the fake GitHub, so it can make the forge fail on demand
// and leaves the shared prr of the other specs alone.
// Screenshots: `SHOTS=1 STATES_PHASE=before|after SHOT_DIR=<dir> pnpm -C web exec playwright test states`.
test.describe.configure({ mode: "serial", timeout: 60_000 });
// The forge client retries a 5xx a few times (about 6 s) before the sync fails.
const slow = expect.configure({ timeout: 25_000 });

const root = path.resolve(import.meta.dirname, "..", "..");
const PR_KEY = "github:github.com/ianwijma/prr-sandbox#2";
type Mode = "ok" | "down" | "offline" | "bad";

let mode: Mode = "ok";
let proxy: http.Server;
let prr: ChildProcess;
let base: string;
let origin: string;
let configDir: string;
let prrBin: string;

function startProxy(target: string): Promise<string> {
  const t = new URL(target);
  proxy = http.createServer((req, res) => {
    if (mode === "offline") {
      req.socket.destroy();
      return;
    }
    if (mode === "down") {
      res.writeHead(503, { "content-type": "text/plain" });
      res.end("Service Unavailable");
      return;
    }
    if (mode === "bad") {
      res.writeHead(422, { "content-type": "application/json" });
      res.end(JSON.stringify({ message: "Validation Failed" }));
      return;
    }
    const up = http.request({ host: t.hostname, port: t.port, path: req.url, method: req.method, headers: req.headers }, (r) => {
      res.writeHead(r.statusCode ?? 502, r.headers);
      r.pipe(res);
    });
    up.on("error", () => req.socket.destroy());
    req.pipe(up);
  });
  return new Promise((resolve) => proxy.listen(0, "127.0.0.1", () => resolve(`http://127.0.0.1:${(proxy.address() as { port: number }).port}`)));
}

function firstLine(child: ChildProcess): Promise<string> {
  return new Promise((resolve, reject) => {
    const rl = readline.createInterface({ input: child.stdout! });
    const timer = setTimeout(() => reject(new Error("prr printed no URL in 20 s")), 20_000);
    rl.once("line", (l) => {
      clearTimeout(timer);
      resolve(l.trim());
    });
    child.once("exit", (c) => reject(new Error(`prr exited early (${c})`)));
  });
}

const env = (): NodeJS.ProcessEnv => ({
  ...process.env,
  PRR_CONFIG_DIR: configDir,
  PRR_SECRETS: "file",
  PRR_GITHUB_API_URL: base,
  // The update check asks the fake, never the real GitHub (test-only variable, decision 196).
  PRR_RELEASES_API_URL: base,
  PRR_BITBUCKET_API_URL: process.env.PRR_E2E_FAKE_BB,
  PRR_CLAUDE_BIN: path.join(configDir, "no-such-claude"),
  PRR_CODEX_BIN: path.join(configDir, "no-such-codex"),
});

test.beforeAll(async () => {
  const fake = process.env.PRR_E2E_FAKE;
  if (!fake) throw new Error("PRR_E2E_FAKE missing: global setup did not run");
  base = await startProxy(fake);
  configDir = fs.mkdtempSync(path.join(os.tmpdir(), "prr-e2e-states-"));
  prrBin = process.env.STATES_PRR_BIN ?? process.env.PRR_BIN ?? path.join(root, "target", "debug", "prr");
  prr = spawn(prrBin, ["--no-open"], { env: env(), stdio: ["ignore", "pipe", "inherit"] });
  const url = await firstLine(prr);
  origin = new URL(url).origin;
  process.env.STATES_URL = url;
});

test.afterAll(() => {
  spawnSync(prrBin, ["stop"], { env: env(), stdio: "ignore" });
  prr?.kill();
  proxy?.close();
  fs.rmSync(configDir, { recursive: true, force: true });
});

async function open(browser: Browser, scheme: "light" | "dark" = "light", theme = "raycast") {
  const context = await browser.newContext({ baseURL: origin, viewport: { width: 1440, height: 900 }, colorScheme: scheme });
  const page = await context.newPage();
  await page.goto(process.env.STATES_URL!);
  const post = (url: string, data: unknown, method: "POST" | "PUT" = "POST") =>
    page.request.fetch(`${origin}${url}`, { method, data, headers: { Origin: origin } });
  const accounts = await (await page.request.get(`${origin}/api/state`)).json();
  if (!accounts.accounts?.length) {
    expect((await post("/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
    expect((await post("/api/watched-repos", { repos: [{ owner: "ianwijma", name: "prr-sandbox" }] }, "PUT")).ok()).toBe(true);
  }
  const settings = await (await page.request.get(`${origin}/api/settings`)).json();
  expect((await post("/api/settings", { ...settings, theme, modes: {} }, "PUT")).ok()).toBe(true);
  return { context, page, post };
}

/** The inbox with the event stream connected (events before that are not replayed, only banners are). */
async function inbox(page: Page) {
  await page.goto("/inbox");
  await expect(page.locator('[data-prr="app.topbar.status.sync"]')).toBeVisible();
  await page.waitForTimeout(1000);
}

const banner = (page: Page) => page.locator('[data-prr="app.banners.item"]');
const retry = (page: Page) => page.locator('[data-prr="app.banners.item.actions.main"]');

test("a healthy forge syncs and shows no banner", async ({ browser }) => {
  mode = "ok";
  const { context, page, post } = await open(browser);
  expect((await post("/api/sync", {})).ok()).toBe(true);
  await inbox(page);
  await expect(page.locator('[data-prr="app.topbar.status"]')).toContainText("Synced");
  await expect(banner(page)).toHaveCount(0);
  await context.close();
});

test("forge down (5xx) is its own banner with the forge, the reason and Retry", async ({ browser }) => {
  const { context, page, post } = await open(browser);
  await inbox(page);
  mode = "down";
  expect((await post("/api/sync", {})).ok()).toBe(true);
  await slow(banner(page)).toHaveAttribute("data-kind", "forgeDown");
  await expect(page.locator('[data-prr="app.banners.item.title"]')).toContainText("GitHub is down");
  await expect(page.locator('[data-prr="app.banners.item.body"]')).toContainText("503");
  mode = "ok";
  await retry(page).click();
  await expect(banner(page)).toHaveCount(0);
  await context.close();
});

test("offline is a different banner from forge down", async ({ browser }) => {
  const { context, page, post } = await open(browser);
  await inbox(page);
  mode = "offline";
  expect((await post("/api/sync", {})).ok()).toBe(true);
  await slow(banner(page)).toHaveAttribute("data-kind", "offline");
  await expect(page.locator('[data-prr="app.banners.item.title"]')).toContainText("Offline");
  mode = "ok";
  await retry(page).click();
  await expect(banner(page)).toHaveCount(0);
  await context.close();
});

test("another sync failure shows a banner with the reason, not only text in the top bar", async ({ browser }) => {
  const { context, page, post } = await open(browser);
  await inbox(page);
  mode = "bad";
  expect((await post("/api/sync", {})).ok()).toBe(true);
  await slow(banner(page)).toHaveAttribute("data-kind", "syncFailed");
  await expect(banner(page)).toHaveAttribute("role", "alert");
  await expect(page.locator('[data-prr="app.banners.item.title"]')).toContainText("Sync with GitHub failed");
  await expect(page.locator('[data-prr="app.topbar.status"]')).toContainText("Sync failed");
  mode = "ok";
  await retry(page).click();
  await expect(banner(page)).toHaveCount(0);
  await context.close();
});

/** Fail the PR detail refresh in the browser, then let two minutes pass on the page clock. */
async function goStale(page: Page) {
  await page.clock.install();
  await page.goto(`/pr/${encodeURIComponent(PR_KEY)}?tab=overview`);
  await expect(page.locator('[data-prr="review.header.title"]')).toBeVisible();
  await expect(page.locator('[data-prr="review.freshness.stale"]')).toHaveCount(0);
  await page.route("**/api/prs/*", (route) =>
    route.request().method() === "GET" && !route.request().url().includes("/files") ? route.fulfill({ status: 502, json: { error: "offline" } }) : route.fallback(),
  );
  await page.clock.fastForward("02:00");
}

test("review screen: stale marker after failed refreshes, gone after Retry", async ({ browser }) => {
  mode = "ok";
  const { context, page } = await open(browser);
  await goStale(page);
  const chip = page.locator('[data-prr="review.freshness.stale"]');
  await expect(chip).toContainText("Stale · refresh failed");
  await expect(chip).toHaveAttribute("data-tone", "bad");
  // The data stays visible.
  await expect(page.locator('[data-prr="review.header.title"]')).toBeVisible();
  await page.unroute("**/api/prs/*");
  await page.locator('[data-prr="review.freshness.stale.action"]').click();
  await expect(chip).toHaveCount(0);
  await context.close();
});

// ---- screenshots -------------------------------------------------------------------------------
const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const phase = process.env.STATES_PHASE ?? "after";

test("@shots error states, raycast light and dark", async ({ browser }) => {
  test.setTimeout(240_000);
  fs.mkdirSync(dir, { recursive: true });
  for (const scheme of ["light", "dark"] as const) {
    const { context, page, post } = await open(browser, scheme);
    const name = (what: string) => path.join(dir, `${phase}-raycast-${scheme}-${what}.png`);
    const settle = async () => {
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(300);
    };
    await inbox(page);
    for (const [m, what] of [["down", "forge-down"], ["bad", "sync-error"], ["offline", "offline"]] as const) {
      mode = m;
      await post("/api/sync", {});
      // The client retries a 5xx a few times before it gives up (about 6 s).
      await page.waitForTimeout(9000);
      await settle();
      await page.screenshot({ path: name(what), clip: { x: 0, y: 0, width: 1440, height: 220 } });
    }
    mode = "ok";
    await post("/api/sync", {});
    await page.waitForTimeout(1000);
    await goStale(page);
    await page.waitForTimeout(800);
    await settle();
    await page.screenshot({ path: name("stale-review"), clip: { x: 0, y: 0, width: 1440, height: 320 } });
    await context.close();
  }
});
