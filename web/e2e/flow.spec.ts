import { expect, test, type BrowserContext, type Page } from "@playwright/test";
import { FAKE_TOKEN, openApp, type Watch } from "./support";

// connect, repo picker, inbox, filter, sort, done, snooze, keys. One serial flow on one server.
test.describe.configure({ mode: "serial" });

const NEWEST_FIRST = [
  "Threads: inline review conversation",
  "Small change: two files",
  "Many files: 3,100 added files",
  "Big lines: one 30,000 line file",
  "Bump lodash from 4.17.20 to 4.17.21",
];

let context: BrowserContext;
let page: Page;
let w: Watch;

test.beforeAll(async ({ browser }) => {
  ({ context, page, w } = await openApp(browser));
});
test.afterAll(async () => {
  await context.close();
});

const titles = () => page.locator('[data-prr="inbox.list.row.title.text"]').allInnerTexts();
const sidebar = (name: string) => page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: name }).first();
const count = (name: string) => sidebar(name).locator('[data-prr="app.sidebar.item.count"]');
const rowCount = () => page.locator('[data-prr="inbox.list.row"]').count();
const pathname = () => new URL(page.url()).pathname;

test("first run shows the connect screen", async () => {
  await expect(page).toHaveURL(/\/connect$/);
  await expect(page.locator('[data-prr="connect.welcome.title"]')).toHaveText("Welcome to prr");
});

test("Test shows the login and Contents write as optional", async () => {
  await page.locator("#connect-github-token").fill(FAKE_TOKEN);
  await page.locator('[data-prr="connect.github.token.test"]').click();
  const res = page.locator('[data-prr="connect.github.result"]');
  await expect(res.locator('[data-prr="connect.github.result.login"]')).toHaveText("ianwijma");
  await expect(res.locator('[data-prr="connect.github.result.optional.item"]')).toContainText("Contents");
  await expect(res.locator('[data-prr="connect.github.result.optional.item"]')).toContainText("optional");
});

test("repo picker, empty AI step, Finish opens the inbox", async () => {
  await page.getByRole("button", { name: /Next: pick repos/ }).click();
  const sandbox = page.getByRole("checkbox", { name: "ianwijma/prr-sandbox" });
  const widgets = page.getByRole("checkbox", { name: "acme/widgets" });
  await expect(sandbox).toBeVisible();
  // Suggested repos come pre-ticked; make sure both are on and nothing else is.
  if ((await sandbox.getAttribute("aria-checked")) !== "true") await sandbox.click();
  if ((await widgets.getAttribute("aria-checked")) !== "true") await widgets.click();
  await expect(sandbox).toHaveAttribute("aria-checked", "true");
  await expect(widgets).toHaveAttribute("aria-checked", "true");
  await expect(page.getByRole("checkbox", { name: "other-org/lib" })).toHaveAttribute("aria-checked", "false");

  await page.getByRole("button", { name: /Next: check AI/ }).click();
  // No engine on this server (global setup points both at a missing file): both are listed as not installed.
  await expect(page.locator('[data-prr="connect-ai.engines.item"]')).toHaveCount(2);
  await expect(page.locator('[data-prr="connect-ai.engines.item.detail"]').first()).toContainText("not installed");
  await page.getByRole("button", { name: /Finish/ }).click();
  await expect(page).toHaveURL(/\/inbox$/);
});

test("inbox lists PRs newest first with the right section counts", async () => {
  await expect(count("Review requested")).toHaveText("2");
  await expect(count("Changes since my review")).toHaveText("1");
  await expect(count("Mine")).toHaveText("2");
  await expect(count("Watched")).toHaveText("5");
  await expect(count("Done")).toHaveText("0");
  await expect(count("Snoozed")).toHaveText("0");
  await sidebar("Watched").click();
  // The default sort is now "Risk + age"; pick "Updated" for the newest-first order.
  await page.locator('[data-prr="inbox.toolbar.sort-value"]').click();
  await page.getByRole("menuitemradio", { name: /^Updated/ }).click();
  await expect.poll(titles).toEqual(NEWEST_FIRST);
});

test("sort by size puts the biggest first", async () => {
  await page.locator('[data-prr="inbox.toolbar.sort-value"]').click();
  await page.getByRole("menuitemradio", { name: /^Size/ }).click();
  await expect(page.locator('[data-prr="inbox.toolbar.sort-value"]')).toContainText("Size");
  await expect.poll(titles).not.toEqual(NEWEST_FIRST);
  const sizes = await page.locator('[data-prr="inbox.list.row.size"]').evaluateAll((els) =>
    els.map((e) => (e.textContent ?? "").match(/\d[\d,]*/g)?.reduce((a, n) => a + Number(n.replace(/,/g, "")), 0) ?? 0),
  );
  expect(sizes).toHaveLength(5);
  expect(sizes).toEqual([...sizes].sort((a, b) => b - a));
});

test("filter bot leaves only the dependabot PR", async () => {
  await page.getByRole("button", { name: /^Bot ▾/ }).click();
  await page.getByRole("menuitemradio", { name: "Bots only" }).click();
  await expect.poll(titles).toEqual(["Bump lodash from 4.17.20 to 4.17.21"]);
});

test("e marks done and the row moves to Done", async () => {
  await page.locator('[data-prr="inbox.list.row"]').first().click();
  await page.keyboard.press("e");
  await expect(count("Done")).toHaveText("1");
  await expect(count("Watched")).toHaveText("4");
  await sidebar("Done").click();
  await expect.poll(titles).toEqual(["Bump lodash from 4.17.20 to 4.17.21"]);
});

test("snooze until update moves the row to Snoozed", async () => {
  await page.locator('[data-prr="inbox.toolbar.filter-clear"]').click();
  await sidebar("Watched").click();
  await expect.poll(rowCount).toBe(4);
  const target = "Small change: two files";
  await page.locator('[data-prr="inbox.list.row"]').filter({ hasText: target }).click();
  await page.keyboard.press("s");
  await page.getByRole("button", { name: "Until the PR updates" }).click();
  await expect(count("Snoozed")).toHaveText("1");
  await sidebar("Snoozed").click();
  await expect.poll(titles).toEqual([target]);
});

test("Enter opens the review screen", async () => {
  await sidebar("Watched").click();
  await page.locator('[data-prr="inbox.list.row"]').first().click();
  let popup = false;
  context.once("page", () => (popup = true));
  await page.keyboard.press("Enter");
  await expect.poll(pathname).toMatch(/^\/pr\//);
  expect(popup).toBe(false);
  await page.goBack();
  await expect.poll(pathname).toBe("/inbox");
});

test("? opens the shortcut overlay and Mod+K a different palette", async () => {
  await page.locator("body").click({ position: { x: 5, y: 5 } });
  await page.keyboard.press("?");
  await expect(page.locator('[data-prr="shortcuts.header"]')).toBeVisible();
  await expect(page.locator('[data-prr="palette.command"]')).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.locator('[data-prr="shortcuts.header"]')).toHaveCount(0);

  await page.keyboard.press("ControlOrMeta+K");
  await expect(page.locator('[data-prr="palette.command"]')).toBeVisible();
  await expect(page.locator('[data-prr="shortcuts.header"]')).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.locator('[data-prr="palette.command"]')).toHaveCount(0);
});

test("no console errors and no foreign requests", () => {
  expect(w.consoleErrors).toEqual([]);
  expect(w.foreignRequests).toEqual([]);
});
