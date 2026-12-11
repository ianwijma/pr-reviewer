import { expect, test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { FAKE_TOKEN, openApp, origin } from "./support";

// Screenshots for the visual check. Run alone: `SHOTS=1 pnpm -C web exec playwright test`.
// Output folder: SHOT_DIR, default web/e2e/.shots. Needs a fresh server (connect step 1 comes first).
test.describe.configure({ mode: "serial" });

const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const shot = async (page: Page, name: string) => {
  fs.mkdirSync(dir, { recursive: true });
  // Let fonts and the theme preview frames settle.
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(dir, `${name}.png`) });
};

const api = (page: Page, method: "POST" | "PUT", url: string, data: unknown) =>
  page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });

const rows = (page: Page) => page.locator('[data-prr="inbox.list.row"]');

test("@shots raycast light: connect, inbox, settings, palette theme step, shortcuts", async ({ browser }) => {
  const { context, page, w } = await openApp(browser, "light");
  await expect(page.locator('[data-prr="connect.welcome.title"]')).toBeVisible();
  await shot(page, "raycast-light-connect");

  expect((await api(page, "POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
  expect(
    (await api(page, "PUT", "/api/watched-repos", { repos: [{ owner: "ianwijma", name: "prr-sandbox" }, { owner: "acme", name: "widgets" }] })).ok(),
  ).toBe(true);

  await page.goto("/inbox");
  await expect(rows(page).first()).toBeVisible();
  await shot(page, "raycast-light-inbox");

  await page.goto("/settings/appearance");
  await expect(page.locator("[data-theme-id]").first()).toBeVisible();
  await shot(page, "raycast-light-settings-appearance");

  await page.goto("/inbox");
  await expect(rows(page).first()).toBeVisible();
  await page.keyboard.press("ControlOrMeta+K");
  await page.getByRole("option", { name: /Switch theme/ }).click();
  await expect(page.getByRole("option", { name: /Theme: Linear/ })).toBeVisible();
  await shot(page, "raycast-light-palette-theme");
  await page.keyboard.press("Escape");

  await page.keyboard.press("?");
  await expect(page.locator('[data-prr="shortcuts.header"]')).toBeVisible();
  await shot(page, "raycast-light-shortcuts");

  expect(w.consoleErrors).toEqual([]);
  expect(w.foreignRequests).toEqual([]);
  await context.close();
});

// M6b: a group with one watched person; the fake GitHub answers the `author:` search with two PRs.
test("@shots raycast light: people inbox section and settings tab", async ({ browser }) => {
  const { context, page, w } = await openApp(browser, "light");
  const state = (await (await page.request.get(`${origin()}/api/state`)).json()) as { accounts: { id: number; forge: string }[] };
  const accountId = state.accounts.find((a) => a.forge === "github")!.id;
  const made = await api(page, "POST", "/api/people/groups", { accountId, name: "Platform team" });
  expect(made.ok()).toBe(true);
  const group = (await made.json()) as { id: number };
  expect((await api(page, "POST", `/api/people/groups/${group.id}/people`, { login: "ada-l" })).ok()).toBe(true);

  await page.goto("/inbox");
  const people = page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: "People" });
  await expect(people).toBeVisible();
  await people.click();
  await expect(rows(page).first()).toBeVisible({ timeout: 20_000 });
  await expect(page.locator('[data-prr="inbox.list.row.title.watched"]').first()).toContainText("Platform team");
  await shot(page, "raycast-light-inbox-people");

  await page.goto("/settings/people");
  await expect(page.locator('[data-prr="settings.people.group"]').first()).toBeVisible();
  await expect(page.locator('[data-prr="settings.people.person"]').first()).toBeVisible();
  await shot(page, "raycast-light-settings-people");

  expect(w.consoleErrors).toEqual([]);
  await context.close();
});

// Screenshot-only tweak of the inbox answer (the fake GitHub has no draft PR): the first People row becomes a draft,
// and the first review-requested row also gets watched chips (two groups). With `opts.realistic` the titles of those
// two rows are long, like real PR titles; without it the rows keep the fixture titles (like-for-like with main).
type Opts = { realistic: boolean };
async function decorateInbox(page: Page, opts: Opts) {
  await page.route("**/api/inbox*", async (route) => {
    const res = await route.fetch();
    const body = (await res.json()) as {
      prs: { title: string; sections: string[]; draft: boolean; watchedBy: { group: string; person: string; personId: string }[] }[];
    };
    const people = body.prs.filter((p) => p.sections.includes("watchedAuthor"));
    const both = body.prs.find((p) => p.sections.includes("reviewRequested") && !p.sections.includes("watchedAuthor"));
    if (opts.realistic && people[0]) {
      people[0].draft = true;
      people[0].title = "Tune the diff cache for large monorepo checkouts";
    }
    if (both) {
      both.watchedBy = [
        { group: "Platform engineering", person: "Ada Lovelace", personId: "U_kgDOada" },
        { group: "Friends", person: "Ada Lovelace", personId: "U_kgDOada" },
      ];
      if (opts.realistic) both.title = "Add widget cache invalidation when tags change";
    }
    await route.fulfill({ response: res, json: body });
  });
}

async function peopleShots(page: Page, theme: "light" | "dark") {
  const opts: Opts = { realistic: false };
  await decorateInbox(page, opts);
  await page.goto("/inbox");
  await expect(rows(page).first()).toBeVisible();
  await expect(page.locator('[data-prr="inbox.list.row.title.watched"]').first()).toBeVisible();
  await shot(page, `raycast-${theme}-inbox-likeforlike`);
  opts.realistic = true;
  await page.goto("/inbox");
  await expect(page.locator('[data-prr="inbox.list.row.title.watched"]').first()).toBeVisible();
  await shot(page, `raycast-${theme}-inbox-both-chips`);
  await page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: "People" }).click();
  await expect(page.locator('[data-prr="inbox.list.row.title.draft"]').first()).toBeVisible({ timeout: 20_000 });
  await shot(page, `raycast-${theme}-inbox-people-draft`);
  await page.goto("/settings/people");
  await expect(page.locator('[data-prr="settings.people.person"]').first()).toBeVisible();
  await shot(page, `raycast-${theme}-settings-people-polished`);
}

test("@shots raycast light: people draft row, both chips, long group name", async ({ browser }) => {
  const { context, page, w } = await openApp(browser, "light");
  await peopleShots(page, "light");
  expect(w.consoleErrors).toEqual([]);
  await context.close();
});

test("@shots raycast dark: people inbox section and settings tab", async ({ browser }) => {
  const { context, page, w } = await openApp(browser, "dark");
  await peopleShots(page, "dark");
  expect(w.consoleErrors).toEqual([]);
  await context.close();
});

test("@shots raycast dark: inbox", async ({ browser }) => {
  const { context, page } = await openApp(browser, "dark");
  await page.goto("/inbox");
  await expect(rows(page).first()).toBeVisible();
  await shot(page, "raycast-dark-inbox");
  await context.close();
});

// Review screen of sandbox #1 (decision 85 boxes included). The server already has the account from the first test.
const REVIEW_URL = `/pr/${encodeURIComponent("github:github.com/ianwijma/prr-sandbox#1")}`;

async function openReview(page: Page, tab: string) {
  await page.goto(`${REVIEW_URL}?tab=${tab}`);
  await expect(page.locator('[data-prr="review.header.title"]')).toBeVisible();
}

for (const scheme of ["light", "dark"] as const) {
  test(`@shots raycast ${scheme}: review files`, async ({ browser }) => {
    const { context, page, w } = await openApp(browser, scheme);
    await openReview(page, "files");
    // lib.rs carries the open thread on line 32.
    await page.locator('[data-prr="review.files.file"]').filter({ hasText: "lib.rs" }).click();
    await expect(page.locator('[data-prr="review.viewer.thread"]').first()).toBeVisible();
    await expect(page.locator("diffs-container [data-line]").first()).toBeVisible();
    await shot(page, `raycast-${scheme}-review`);
    if (scheme === "light") {
      await page.keyboard.press("i");
      await expect(page.locator('[data-prr="review.files.file"]')).toHaveCount(2);
      await shot(page, "raycast-light-review-interdiff");
    }
    expect(w.consoleErrors).toEqual([]);
    await context.close();
  });
}

test("@shots raycast light: review overview, conversation, checks", async ({ browser }) => {
  const { context, page, w } = await openApp(browser, "light");
  for (const tab of ["overview", "conversation", "checks"]) {
    await openReview(page, tab);
    await page.waitForTimeout(300);
    await shot(page, `raycast-light-review-${tab}`);
  }
  expect(w.consoleErrors).toEqual([]);
  await context.close();
});

test("@shots linear light and dark: inbox", async ({ browser }) => {
  for (const scheme of ["light", "dark"] as const) {
    const { context, page } = await openApp(browser, scheme);
    const settings = await (await page.request.get(`${origin()}/api/settings`)).json();
    expect((await api(page, "PUT", "/api/settings", { ...settings, theme: "linear", modes: {} })).ok()).toBe(true);
    await page.goto("/inbox");
    await expect(page.locator("link#prr-theme")).toHaveAttribute("href", "/themes/linear.css");
    await expect(rows(page).first()).toBeVisible();
    await shot(page, `linear-${scheme}-inbox`);
    await context.close();
  }
});
