import { expect, test, type BrowserContext, type Page } from "@playwright/test";
import { FAKE_BB_EMAIL, FAKE_BB_TOKEN, FAKE_TOKEN, openApp, origin, type Watch } from "./support";

// Bitbucket next to GitHub, against fake-github and fake-bitbucket: connect, pick repos, inbox with both
// forges, open a PR, comment, draft batch with one forced failure then Retry, merge.
// The file name sorts last so the GitHub-only counts of the other specs stay valid when the whole suite runs.
test.describe.configure({ mode: "serial" });

const bbKey = (repo: string, n: number) => encodeURIComponent(`bitbucket:bitbucket.org/prr-sandbox/${repo}#${n}`);

let context: BrowserContext;
let page: Page;
let w: Watch;

test.beforeAll(async ({ browser }) => {
  ({ context, page, w } = await openApp(browser));
  // GitHub is the other forge in the inbox. Same calls as the other specs, so this file runs alone too.
  const api = (method: "POST" | "PUT", url: string, data: unknown) =>
    page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });
  expect((await api("POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
  expect(
    (await api("PUT", "/api/watched-repos", { repos: [{ forge: "github", owner: "ianwijma", name: "prr-sandbox" }] })).ok(),
  ).toBe(true);
});
test.afterAll(async () => {
  await context.close();
});

const q = (hook: string) => page.locator(`[data-prr="${hook}"]`);
const sidebar = (name: string) => page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: name }).first();
const failNthWrite = async (n: number | null) => {
  const res = await page.request.post(`${process.env.PRR_E2E_FAKE_BB}/__control/fail-nth-write`, { data: { n } });
  expect(res.status()).toBe(204);
};
const openPr = async (repo: string, n: number, tab: string) => {
  await page.goto(`/pr/${bbKey(repo, n)}?tab=${tab}`);
  await expect(q("review.header.title")).toBeVisible();
};

test("connect Bitbucket in Settings > Accounts", async () => {
  await page.goto("/settings/accounts");
  const card = page.locator('[data-prr="settings.accounts.connected.account"][data-forge="bb"]');
  await expect(card).toBeVisible();
  await card.getByLabel("Atlassian email").fill(FAKE_BB_EMAIL);
  await card.getByLabel("API token").fill(FAKE_BB_TOKEN);
  await card.locator('[data-prr$="token.test"]').click();
  await expect(card.locator('[data-prr$="bitbucket.result"]')).toBeVisible();
  await card.getByRole("button", { name: "Connect" }).click();
  await expect(card.locator('[data-prr="settings.accounts.connected.account.status"]')).toHaveText("Connected");
});

test("pick two Bitbucket repos", async () => {
  await page.goto("/settings/repos");
  await q("settings.repos.watched.header.add").click();
  const picker = q("settings.repos.picker");
  await expect(picker).toBeVisible();
  const bb = picker.locator('[data-prr="settings.repos.picker.forge"][data-forge="bb"]');
  await expect(bb.locator('[data-prr="settings.repos.picker.item"]')).toHaveCount(2);
  for (const name of ["prr-sandbox/api", "prr-sandbox/web"]) {
    await bb.locator('[data-prr="settings.repos.picker.item"]').filter({ hasText: name }).locator("input").check();
  }
  await q("settings.repos.picker.actions.save").click();
  await expect(picker).toHaveCount(0);
  const watched = q("settings.repos.watched.forge").locator('[data-prr="settings.repos.watched.item.name"]');
  await expect(watched).toContainText(["ianwijma/prr-sandbox", "prr-sandbox/api", "prr-sandbox/web"]);
});

test("the inbox shows PRs of both forges", async () => {
  await page.goto("/inbox");
  await sidebar("Watched").click();
  const rows = page.locator('[data-prr="inbox.list.row"]');
  await expect(rows.filter({ hasText: "Add session token refresh" })).toHaveCount(1, { timeout: 20_000 });
  await expect(rows.filter({ hasText: "Threads: inline review conversation" })).toHaveCount(1);
  await expect(page.locator('[data-prr="inbox.list.row"][data-forge="bb"]')).not.toHaveCount(0);
  await expect(page.locator('[data-prr="inbox.list.row"][data-forge="gh"]')).not.toHaveCount(0);
});

test("open a Bitbucket PR and post a PR comment", async () => {
  await page.goto("/inbox");
  await sidebar("Watched").click();
  await page.locator('[data-prr="inbox.list.row"]').filter({ hasText: "Add session token refresh" }).click();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/\/pr\/bitbucket%3Abitbucket\.org%2Fprr-sandbox%2Fapi%231/);
  await expect(q("review.header.title")).toContainText("Add session token refresh");

  await openPr("api", 1, "conversation");
  const compose = q("review.conversation.compose");
  await compose.locator("textarea").fill("Looks plausible, one question below.");
  await compose.locator('[data-prr$="action.post"]').click();
  await expect(q("review.conversation.comment").filter({ hasText: "Looks plausible, one question below." })).toHaveCount(1);
});

test("resolve a task on the Tasks tab, it stays resolved after a reload", async () => {
  await openPr("api", 1, "tasks");
  await expect(q("review.tasks.header.open")).toHaveText("1 open");
  await expect(q("review.tabs.tab.count").filter({ hasText: /^1$/ })).toHaveCount(1);
  const row = q("review.tasks.item").filter({ hasText: "Update the changelog" });
  await expect(row).toHaveAttribute("data-state", "open");
  const patch = page.waitForResponse((r) => /\/tasks\/\d+$/.test(r.url()) && r.request().method() === "PATCH");
  await row.locator('[data-prr="review.tasks.item.actions.resolve"]').click();
  expect((await patch).status()).toBe(200);
  await expect(q("review.tasks.item").filter({ hasText: "Update the changelog" })).toHaveAttribute("data-state", "resolved");
  await expect(q("review.tasks.header.resolved")).toHaveText("2 resolved");

  await page.reload();
  await expect(q("review.tasks.header.open")).toHaveText("0 open");
  await expect(q("review.tasks.item").filter({ hasText: "Update the changelog" })).toHaveAttribute("data-state", "resolved");
  const audit = (await (await page.request.get(`${origin()}/api/audit?limit=100`)).json()) as { entries: { action: string }[] };
  expect(audit.entries.some((e) => e.action.startsWith("task"))).toBe(true);
});

test("draft batch: one forced failure stops the run, Retry posts only the rest", async () => {
  const pk = bbKey("api", 1);
  const base = `${origin()}/api/prs/${pk}`;
  const { headSha } = (await (await page.request.get(base)).json()) as { headSha: string };
  for (const [line, body] of [
    [3, "Duration import is only used in one place."],
    [12, "Should due() be inclusive?"],
  ] as const) {
    const res = await page.request.fetch(`${base}/drafts`, {
      method: "POST",
      headers: { Origin: origin() },
      data: { subject: "line", path: "src/auth/refresh.rs", side: "right", line, body, origin: "human", expectedHeadSha: headSha },
    });
    expect(res.status(), await res.text()).toBe(200);
  }
  await openPr("api", 1, "overview");
  await expect(q("review.drafts.title")).toContainText("Drafts 2");

  await page.keyboard.press("Shift+S");
  await expect(q("confirm.dialog")).toBeVisible();
  await page.keyboard.press("a");
  await expect(q("confirm.header.forge-name")).toHaveText("Bitbucket Cloud");
  await q("confirm.summary.input.text").fill("Two small notes.");

  // The second write of the run fails: draft 1 is posted, draft 2 is not.
  await failNthWrite(2);
  await page.keyboard.press("Control+Enter");
  await expect(q("confirm-progress.header.state")).toHaveText("Failed");
  await expect(q("confirm-progress.footer.retry")).toBeVisible();
  const states = await q("confirm-progress.list.item.state").allInnerTexts();
  expect(states).toContain("Failed");
  expect(states.some((s) => /posted/i.test(s))).toBe(true);

  await q("confirm-progress.footer.retry").click();
  await expect(q("confirm-progress.header.state")).toHaveText("Posted");
  await q("confirm-progress.footer.close").click();
  await expect(q("review.drafts.title")).toContainText("Drafts 0");

  // Every draft exists once on the PR: Retry did not post draft 1 again.
  const detail = JSON.stringify(await (await page.request.get(base)).json());
  expect(detail.split("Duration import is only used in one place.").length - 1).toBe(1);
  expect(detail.split("Should due() be inclusive?").length - 1).toBe(1);
  const audit = (await (await page.request.get(`${origin()}/api/audit?limit=100`)).json()) as { entries: { action: string }[] };
  expect(audit.entries.map((e) => e.action)).toEqual(expect.arrayContaining(["review.approve", "comment.line"]));
});

test("merge a Bitbucket PR with a strategy the destination allows", async () => {
  await openPr("web", 1, "overview");
  await page.keyboard.press("Shift+M");
  await expect(q("merge.dialog")).toBeVisible();
  await expect(q("merge.strategy.option.name")).toHaveText(["Create a merge commit", "Squash and merge"]);
  await expect(q("merge.footer.merge")).toBeEnabled();
  const merge = page.waitForResponse((r) => r.url().endsWith("/merge") && r.request().method() === "POST");
  await page.keyboard.press("Control+Enter");
  expect((await merge).status()).toBe(200);
  await expect(q("merge.dialog")).toHaveCount(0);
});

test("lazy diff: the 555 file shows the too-large notice", async () => {
  await openPr("api", 1, "files");
  await expect(page.locator("diffs-container [data-line]").first()).toBeVisible();
  await q("review.files.file").filter({ hasText: "huge-export.json" }).click();
  await expect(q("review.viewer.notice")).toContainText("Diff too large to show here");
});

test("no console errors and no foreign requests", () => {
  // The browser logs the expected 422 of the too-large file (Bitbucket 555) as a console error.
  const unexpected = w.consoleErrors.filter((e) => !/status of 422 .*files\/patch\?path=data%2Fhuge-export\.json/.test(e));
  expect(unexpected).toEqual([]);
  expect(w.foreignRequests).toEqual([]);
});
