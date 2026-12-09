import { expect, test, type BrowserContext, type Page } from "@playwright/test";
import { FAKE_TOKEN, openApp, origin, type Watch } from "./support";

// Review screen against the fake GitHub: sandbox #1 (12 files) and #2 (5,000-line file, 3 of 3,200 files).
// Viewed state in the fake is shared by the whole run, so the viewed test puts it back.
test.describe.configure({ mode: "serial" });

const key = (n: number) => encodeURIComponent(`github:github.com/ianwijma/prr-sandbox#${n}`);

let context: BrowserContext;
let page: Page;
let w: Watch;

test.beforeAll(async ({ browser }) => {
  ({ context, page, w } = await openApp(browser));
  const api = (method: "POST" | "PUT", url: string, data: unknown) =>
    page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });
  // The flow spec already did this when it ran first; doing it again keeps this file runnable alone.
  expect((await api("POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
  expect(
    (await api("PUT", "/api/watched-repos", { repos: [{ owner: "ianwijma", name: "prr-sandbox" }, { owner: "acme", name: "widgets" }] })).ok(),
  ).toBe(true);
});
test.afterAll(async () => {
  await context.close();
});

const q = (hook: string) => page.locator(`[data-prr="${hook}"]`);
const rows = () => page.locator("diffs-container [data-line]");
const treeNames = () => q("review.files.file.name").allInnerTexts();
const tree = (name: string) => q("review.files.file").filter({ has: page.locator('[data-prr="review.files.file.name"]', { hasText: new RegExp(`^${name}$`) }) });
const openPr = async (n: number, tab = "files") => {
  await page.goto(`/pr/${key(n)}?tab=${tab}`);
  await expect(q("review.header.title")).toBeVisible();
};

test("Enter on an inbox row opens the review screen and the diff renders", async () => {
  await page.goto("/inbox");
  await page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: "Watched" }).first().click();
  // Sort and filter are saved by the flow spec, so pick the row by its title, not by position.
  const row = page.locator('[data-prr="inbox.list.row"]').filter({ hasText: "Threads: inline review conversation" });
  await expect(row).toBeVisible();
  await row.click();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/\/pr\/github%3Agithub\.com%2Fianwijma%2Fprr-sandbox%232/);
  await expect(q("review.header.title")).toContainText("Threads");
  await expect(q("review.viewer.file-header.path")).toHaveText("crates/big/src/table.rs");
  await expect(rows().first()).toBeVisible();
});

test("large file: under 200 row elements and a paging notice; truncated file shows a notice", async () => {
  await openPr(2);
  await expect(rows().first()).toBeVisible();
  const n = await rows().count();
  expect(n).toBeGreaterThan(0);
  expect(n).toBeLessThan(200);
  await expect(q("review.viewer.paging-notice")).toContainText("3 of 3,200 files shown");
  await tree("huge.json").click();
  await expect(q("review.viewer.notice")).toContainText("Diff too large to show here");
});

test("reload of a review URL keeps working (encoded key with dots)", async () => {
  await openPr(1);
  await page.reload();
  await expect(q("review.header.title")).toBeVisible();
  await expect(q("review.tabs.tab").filter({ hasText: "Files" })).toHaveAttribute("aria-current", "true");
});

test("sandbox #1 files: tree, hidden noise, highlighted rows inside the shadow root", async () => {
  await openPr(1);
  await expect(q("review.files.file")).toHaveCount(8);
  await expect(q("review.files.notice")).toContainText("4 generated and lock files hidden (12 files in total)");
  await expect(rows().first()).toBeVisible();
  // Syntax highlighting: more than one text colour among the tokens of the first rows.
  // Shiki loads its grammar and theme asynchronously, so rows first appear plain: poll until tokens are coloured.
  await expect
    .poll(
      () =>
        page.evaluate(() => {
          const host = document.querySelector("diffs-container");
          const spans = [...(host?.shadowRoot?.querySelectorAll("[data-line] span") ?? [])].slice(0, 200);
          return new Set(spans.map((s) => getComputedStyle(s).color)).size;
        }),
      { timeout: 10_000 },
    )
    .toBeGreaterThan(2);
  // h reveals the noise group.
  await page.keyboard.press("h");
  await expect(q("review.files.file")).toHaveCount(12);
  await page.keyboard.press("h");
  await expect(q("review.files.file")).toHaveCount(8);
});

test("u switches to split and the setting is kept", async () => {
  await openPr(1);
  await expect(rows().first()).toBeVisible();
  const unified = await page.locator("diffs-container pre[data-diff-type], diffs-container pre").first().getAttribute("data-diff-type");
  await page.keyboard.press("u");
  await expect(q("review.viewer.toolbar.layout").locator('[data-selected]')).toHaveText("Split");
  await expect.poll(() => page.locator("diffs-container pre").first().getAttribute("data-diff-type")).not.toBe(unified);
  await page.reload();
  await expect(q("review.viewer.toolbar.layout").locator('[data-selected]')).toHaveText("Split");
  await page.keyboard.press("u");
  await expect(q("review.viewer.toolbar.layout").locator('[data-selected]')).toHaveText("Unified");
});

test("threads: inline open thread at its line, multi-line, resolved collapsed, outdated listed above", async () => {
  await openPr(1);
  await tree("lib.rs").click();
  const thread = q("review.viewer.thread");
  await expect(thread).toHaveCount(1);
  await expect(thread).toContainText("Should this be configurable?");
  await expect(thread).toContainText("Open thread");
  await tree("sync.rs").click();
  await expect(q("review.viewer.thread")).toContainText("bob");
  await tree("decisions.md").click();
  const resolved = q("review.viewer.thread");
  await expect(resolved).toHaveAttribute("data-state", "resolved");
  await expect(resolved.locator('[data-prr="review.viewer.thread.toggle"]')).toContainText("Show");
  await tree("InboxPage.tsx").click();
  await expect(q("review.viewer.outdated")).toContainText("outdated · originally line 64");
});

test("w hides the whitespace-only file's changes", async () => {
  await openPr(1);
  await tree("paths.rs").click();
  await expect(rows().first()).toBeVisible();
  await page.keyboard.press("w");
  await expect(q("review.viewer.toolbar").getByText("Whitespace hidden")).toBeVisible();
  // The file becomes noise while whitespace is hidden: 7 files left in the tree.
  await expect(q("review.files.file")).toHaveCount(7);
  await page.keyboard.press("w");
  await expect(q("review.files.file")).toHaveCount(8);
});

test("i shows only the 2 files changed since my review", async () => {
  await openPr(1);
  await page.keyboard.press("i");
  await expect(q("review.files.file")).toHaveCount(2);
  expect((await treeNames()).sort()).toEqual(["Row.tsx", "sync.rs"]);
  await expect(q("review.viewer.toolbar.range")).toContainText("Since my review");
  await page.keyboard.press("i");
  await expect(q("review.files.file")).toHaveCount(8);
});

test("v marks the file viewed and jumps on; the check toggles it back", async () => {
  await openPr(1);
  const progress = q("review.tabs.progress");
  await expect(progress).toContainText("Viewed 1 of 8");
  const firstPath = await q("review.viewer.file-header.path").innerText();
  await page.keyboard.press("v");
  await expect(progress).toContainText("Viewed 2 of 8");
  await expect(q("review.viewer.file-header.path")).not.toHaveText(firstPath);
  // Reload: the fake keeps viewed state.
  await page.reload();
  await expect(q("review.tabs.progress")).toContainText("Viewed 2 of 8");
  // Put it back for the rest of the run.
  const name = firstPath.split("/").pop() ?? "";
  await tree(name).locator('[data-prr="review.files.file.viewed"]').click();
  await expect(q("review.tabs.progress")).toContainText("Viewed 1 of 8");
});

test("the dismissed file shows as not viewed with a note", async () => {
  await openPr(1);
  await expect(tree("lib.rs").locator('[data-prr="review.files.file.note"]')).toHaveText("changed");
});

test("Overview: description markdown, linked issue, empty AI boxes", async () => {
  await openPr(1, "overview");
  await expect(q("review.overview.description.markdown")).toContainText("Shows the header, the file tree and the diff of a pull request.");
  await expect(q("review.overview.description.markdown").locator("script, iframe")).toHaveCount(0);
  await expect(q("review.overview.issue.item")).toContainText("#7");
  await expect(q("review.overview.issue.item")).toContainText("Show viewed state in the file tree");
});

test("Conversation: timeline with reviews, comments and threads; actions disabled", async () => {
  await openPr(1, "conversation");
  await expect(q("review.conversation.header.count")).toContainText("9");
  await expect(q("review.conversation.body")).toContainText("Could you split the lockfile change out?");
  await expect(q("review.conversation.body")).toContainText("Should this be configurable?");
  await expect(q("review.conversation.body")).toContainText("originally line 64");
  await page.keyboard.press("2");
  await expect(page).toHaveURL(/tab=files/);
});

test("Checks: failing first, then pending, then the rest; counts and test evidence", async () => {
  await openPr(1, "checks");
  const states = await q("review.checks.table.row").evaluateAll((els) => els.map((e) => e.getAttribute("data-state")));
  expect(states).toHaveLength(7);
  expect(states[0]).toBe("fail");
  expect(states[1]).toBe("pending");
  expect(states.slice(2)).not.toContain("fail");
  expect(states.slice(2)).not.toContain("pending");
  await expect(q("review.checks.summary")).toContainText("1 failed");
  await expect(q("review.evidence")).toContainText("No test changes");
});

test("diff: no gap above the first row, hunk separators, expand context and full file", async () => {
  await openPr(1);
  await tree("lib.rs").click();
  const sep = page.locator("diffs-container [data-separator]");
  await expect(sep.first()).toBeVisible();
  // Hunk separators: one above the first hunk (lines 1-27 hidden) and one between hunks, with the hidden count.
  await expect(sep.first()).toContainText("27 unmodified lines");
  expect(await sep.count()).toBeGreaterThan(1);
  // No blank space: the first row starts at the top edge of the scroll area.
  const gap = await page.evaluate(() => {
    const top = document.querySelector('[data-prr="review.viewer.diff"]')!.getBoundingClientRect().top;
    const first = document.querySelector("diffs-container")!.shadowRoot!.querySelector("[data-separator], [data-line]")!;
    return first.getBoundingClientRect().top - top;
  });
  expect(gap).toBeLessThanOrEqual(1);
  // Expanding a separator fetches both file sides and reveals hidden lines.
  await expect(page.locator("diffs-container").getByText("// unchanged line 27")).toHaveCount(0);
  await page.locator("diffs-container [data-expand-button]").first().click();
  await expect(page.locator("diffs-container").getByText("// unchanged line 27")).toBeVisible();
  // Full file: the whole file with the changes marked, no separators.
  await q("review.file.action.fullfile").click();
  await expect(sep).toHaveCount(0);
  await expect(page.locator("diffs-container").getByText("// unchanged line 1", { exact: true })).toBeVisible();
  await expect(page.locator('diffs-container [data-line-type="change-addition"]').first()).toBeVisible();
  // A file without fixture content falls back to the patch: the toggle reports it, the rows stay.
  await tree("sync.rs").click();
  await q("review.file.action.fullfile").click();
  await expect(q("review.file.fullfile-error")).toBeVisible();
  await expect(rows().first()).toBeVisible();
});

test("comments: a line comment from the gutter + goes to the drafts, not to GitHub; it survives a reload and can be deleted", async () => {
  const writes: string[] = [];
  const track = (r: import("@playwright/test").Request) => {
    if (r.method() !== "GET" && r.url().includes("/api/prs/")) writes.push(`${r.method()} ${new URL(r.url()).pathname.split("/").slice(4).join("/")}`);
  };
  page.on("request", track);
  await openPr(1);
  await tree("lib.rs").click();
  await expect(rows().first()).toBeVisible();
  await expect(rows().nth(3)).toBeVisible();
  // The "+" belongs to the hovered line: the diff library moves it there after the pointer arrives,
  // and the click reads the hovered line, so a click before that does nothing. Wait until the button
  // sits on the row we hover, then click it.
  const row = rows().nth(3);
  await row.scrollIntoViewIfNeeded();
  const gutter = q("review.composer.gutter");
  await expect(async () => {
    await row.hover({ position: { x: 8, y: 8 } });
    const [r, g] = [await row.boundingBox(), await gutter.first().boundingBox()];
    expect(r).not.toBeNull();
    expect(g).not.toBeNull();
    const mid = g!.y + g!.height / 2;
    expect(mid).toBeGreaterThanOrEqual(r!.y);
    expect(mid).toBeLessThanOrEqual(r!.y + r!.height);
  }).toPass();
  await gutter.first().click();
  await expect(q("review.composer")).toBeVisible();
  await expect(q("review.composer.title.text")).toContainText("Comment on crates/server/src/lib.rs:");
  await expect(q("review.composer.disclosure")).toContainText("Posted with prr");
  await q("review.composer.input.field").fill("This could be a const.");
  await q("review.composer.action.draft").click();
  await expect(q("review.composer")).toHaveCount(0);
  await expect(q("review.viewer.draft")).toContainText("This could be a const.");
  expect(writes.filter((w) => !w.startsWith("POST drafts") && !w.startsWith("PUT viewed"))).toEqual([]);

  await page.reload();
  await tree("lib.rs").click();
  await expect(q("review.viewer.draft")).toContainText("This could be a const.");
  await q("review.viewer.draft.footer.delete").click();
  await expect(q("review.viewer.draft")).toHaveCount(0);
  page.off("request", track);
});

test("comments: Escape closes the box, c opens it again with the keyboard, Mod+Enter adds the draft", async () => {
  await openPr(1);
  await tree("lib.rs").click();
  await expect(rows().first()).toBeVisible();
  await page.keyboard.press("c");
  await expect(q("review.composer")).toBeVisible();
  await expect(q("review.composer.input.field")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(q("review.composer")).toHaveCount(0);
  await page.keyboard.press("s");
  await expect(q("review.composer.input.field")).toHaveValue(/^```suggestion\n/);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Shift+C");
  await expect(q("review.viewer.file-comments").locator('[data-prr="review.composer"]')).toBeVisible();
  await q("review.composer.input.field").fill("About the whole file");
  await page.keyboard.press("Control+Enter");
  await expect(q("review.viewer.draft")).toContainText("About the whole file");
  await q("review.viewer.draft.footer.delete").click();
  await expect(q("review.viewer.draft")).toHaveCount(0);
});

test("comments: reply and resolve on a thread reach GitHub (fake) and show in the audit log; a PR comment posts from the conversation", async () => {
  await openPr(1);
  await tree("lib.rs").click();
  await expect(q("review.viewer.thread")).toHaveCount(1);
  const reply = page.waitForResponse((r) => r.url().includes("/replies") && r.request().method() === "POST");
  await q("review.viewer.thread.footer.reply").click();
  await q("review.composer.input.field").fill("Good point, will do.");
  await q("review.composer.action.post").click();
  expect((await reply).status()).toBe(200);
  await expect(q("review.composer")).toHaveCount(0);

  const resolve = page.waitForResponse((r) => r.url().endsWith("/resolved") && r.request().method() === "PUT");
  await q("review.viewer.thread.footer.resolve").click();
  expect((await resolve).status()).toBe(200);

  await openPr(1, "conversation");
  await page.keyboard.press("g");
  await page.keyboard.press("c");
  await expect(q("review.conversation.compose").locator("textarea")).toBeFocused();
  const post = page.waitForResponse((r) => r.url().endsWith("/comments") && r.request().method() === "POST");
  await q("review.conversation.compose").locator("textarea").fill("Overall this looks fine.");
  await page.keyboard.press("Control+Enter");
  expect((await post).status()).toBe(200);
  await expect(q("review.conversation.compose").locator("textarea")).toHaveValue("");

  const audit = await page.request.get(`${origin()}/api/audit?limit=50`);
  const body = (await audit.json()) as { entries: { action: string }[] };
  const actions = body.entries.map((e) => e.action);
  expect(actions).toEqual(expect.arrayContaining(["comment.reply", "thread.resolve", "comment.pr"]));
});

test("submit a review with one draft, then merge from the dialog", async () => {
  const pk = key(1);
  // The head the UI would be showing: a draft is made on it, and a submit says which head it saw.
  const { headSha } = (await (await page.request.get(`${origin()}/api/prs/${pk}`)).json()) as { headSha: string };
  const created = await page.request.fetch(`${origin()}/api/prs/${pk}/drafts`, {
    method: "POST",
    headers: { Origin: origin() },
    data: { subject: "line", path: "crates/server/src/lib.rs", side: "right", line: 3, body: "Is this lock needed?", expectedHeadSha: headSha },
  });
  expect(created.status()).toBe(200);

  await openPr(1, "overview");
  await expect(q("review.drafts.title")).toHaveText("Drafts 1");
  await q("review.drafts.toggle").click();
  await expect(q("review.drafts.row.disclosure")).toHaveText("Posted with prr · AI-assisted review");
  await q("review.drafts.toggle").click();
  await page.keyboard.press("Shift+S");
  await expect(q("confirm.dialog")).toBeVisible();
  // Sandbox #1 is the viewer's own PR: only a plain comment review is allowed.
  await expect(q("confirm.verdict.option").first()).toHaveAttribute("aria-disabled", "true");
  await q("confirm.summary.input.text").fill("One question, see the draft.");
  const submit = page.waitForResponse((r) => r.url().endsWith("/review") && r.request().method() === "POST");
  await page.keyboard.press("Control+Enter");
  const answer = (await (await submit).json()) as { ok: boolean; items: { ok: boolean }[] };
  expect(answer.ok).toBe(true);
  expect(answer.items).toHaveLength(1);
  await expect(q("confirm-progress.header.state")).toHaveText("Posted");
  await q("confirm-progress.footer.close").click();
  await expect(q("confirm-progress.dialog")).toHaveCount(0);
  await expect(q("review.drafts.title")).toHaveText("Drafts 0");

  await page.keyboard.press("Shift+M");
  await expect(q("merge.dialog")).toBeVisible();
  await expect(q("merge.strategy.option.name")).toHaveText(["Create a merge commit", "Squash and merge"]);
  await expect(q("merge.footer.merge")).toBeEnabled();
  const merge = page.waitForResponse((r) => r.url().endsWith("/merge") && r.request().method() === "POST");
  await page.keyboard.press("Control+Enter");
  expect((await merge).status()).toBe(200);
  await expect(q("merge.dialog")).toHaveCount(0);

  const audit = (await (await page.request.get(`${origin()}/api/audit?limit=50`)).json()) as { entries: { action: string }[] };
  expect(audit.entries.map((e) => e.action)).toEqual(expect.arrayContaining(["review.comment", "pr.merge"]));
});

test("the merge dialog lists what blocks a merge and disables Merge", async () => {
  await openPr(2, "overview");
  await page.keyboard.press("Shift+M");
  await expect(q("merge-blocked.dialog")).toBeVisible();
  await expect(q("merge-blocked.gates.item").first()).toContainText("Review required");
  await expect(q("merge-blocked.footer.merge")).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(q("merge-blocked.dialog")).toHaveCount(0);
});

test("no console errors and no foreign requests", () => {
  expect(w.consoleErrors).toEqual([]);
  expect(w.foreignRequests).toEqual([]);
});
