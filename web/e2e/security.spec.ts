import { expect, request, test } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { configDir, FAKE_TOKEN, openApp, origin } from "./support";

test("/api/inbox without a cookie is 403", async () => {
  const ctx = await request.newContext();
  const res = await ctx.get(`${origin()}/api/inbox`);
  expect(res.status()).toBe(403);
  await ctx.dispose();
});

test("a foreign Origin is 403 even with the cookie", async ({ browser }) => {
  const { context, w } = await openApp(browser);
  const ok = await context.request.get(`${origin()}/api/inbox`, { headers: { Origin: origin() } });
  expect(ok.status()).toBe(200);
  const bad = await context.request.get(`${origin()}/api/inbox`, { headers: { Origin: "http://evil.example" } });
  expect(bad.status()).toBe(403);
  expect(bad.headers()["access-control-allow-origin"]).toBeUndefined();
  expect(w.foreignRequests).toEqual([]);
  await context.close();
});

// Audit row 5 (WP2): a user theme is plain CSS from the themes folder. The CSP (`style-src 'self'`, `img-src 'self' data:`
// and the avatar host) keeps it from loading anything remote, and `url(javascript:)` never runs.
const EVIL_THEME = `@import url("https://evil.example/theme.css");
@import "https://evil.example/second.css";
body { background: url("https://evil.example/pixel.png"); }
.row { background-image: url(javascript:window.__xss=1); cursor: url(https://evil.example/c.cur), auto; }
@font-face { font-family: x; src: url(https://evil.example/f.woff2); }
:root { --accent: #ff00aa; }
`;

test("a user theme with remote @import and url() cannot load anything past the CSP", async ({ browser }) => {
  const { context, page, w } = await openApp(browser);
  const api = (method: "POST" | "PUT", url: string, data: unknown) =>
    page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });
  const dir = path.join(configDir(), "themes");
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, "evil-sec.css"), EVIL_THEME);
  const settings = await (await page.request.get(`${origin()}/api/settings`)).json();
  try {
    // The theme route serves it as text/css, and only that route.
    const css = await page.request.get(`${origin()}/themes/user/evil-sec.css`);
    expect(css.status()).toBe(200);
    expect(css.headers()["content-type"]).toMatch(/^text\/css/);
    expect(css.headers()["x-content-type-options"]).toBe("nosniff");
    expect((await page.request.get(`${origin()}/themes/user/..%2f..%2fsettings.css`)).status()).toBe(404);
    expect((await page.request.get(`${origin()}/themes/user/evil-sec.txt`)).status()).toBe(404);

    const refused: string[] = [];
    page.on("console", (m) => {
      if (/Content Security Policy|Refused to/i.test(m.text())) refused.push(m.text());
    });
    expect((await api("PUT", "/api/settings", { ...settings, theme: "user:evil-sec.css", modes: {} })).ok()).toBe(true);
    await page.goto("/inbox");
    await expect(page.locator("link#prr-theme")).toHaveAttribute("href", "/themes/user/evil-sec.css");
    // The theme's own rule applies, so the file was parsed and used ...
    await expect.poll(() => page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--accent").trim())).toBe("#ff00aa");
    // ... and every remote reference was refused by the CSP before it left the browser.
    await expect.poll(() => refused.some((t) => t.includes("evil.example"))).toBe(true);
    expect(w.foreignRequests).toEqual([]);
    expect(await page.evaluate(() => (window as unknown as { __xss?: number }).__xss)).toBeUndefined();
  } finally {
    await api("PUT", "/api/settings", { ...settings, theme: settings.theme, modes: settings.modes });
    fs.rmSync(path.join(dir, "evil-sec.css"), { force: true });
    await context.close();
  }
});

// Audit row 5: text from the forge (title, branch names, file names, diff lines) is shown as text.
test("HTML in a title, branch, file name and diff line is shown as text, nothing runs", async ({ browser }) => {
  const { context, page, w } = await openApp(browser);
  const api = (method: "POST" | "PUT", url: string, data: unknown) =>
    page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });
  expect((await api("POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
  expect(
    (await api("PUT", "/api/watched-repos", { repos: [{ owner: "ianwijma", name: "prr-sandbox" }, { owner: "acme", name: "widgets" }] })).ok(),
  ).toBe(true);
  const evil = '<img src=x onerror="window.__xss=1">';
  await page.route("**/api/prs/*", async (route) => {
    const url = route.request().url();
    if (route.request().method() !== "GET" || /\/prs\/[^/]+\/./.test(url)) return route.fallback();
    const res = await route.fetch();
    const body = await res.json();
    body.summary.title = evil;
    body.headRef = evil;
    body.baseRef = "<b>main</b>";
    await route.fulfill({ response: res, json: body });
  });
  await page.route(/\/api\/prs\/[^/]+\/files(\?|$)/, async (route) => {
    const res = await route.fetch();
    const body = await res.json();
    // A file the tree shows by default (not noise, not binary), so the test sees it without toggles.
    const f = body.files.find((x: { noise?: string; binary: boolean; path: string }) => !x.noise && !x.binary && x.path.endsWith(".rs"));
    f.path = `src/${evil}.ts`;
    f.patch = `@@ -1,1 +1,3 @@\n a\n+${evil}\n+<script>window.__xss=1</script>\n`;
    f.lazy = false;
    await route.fulfill({ response: res, json: body });
  });
  const key = encodeURIComponent("github:github.com/ianwijma/prr-sandbox#1");
  await page.goto(`/pr/${key}?tab=files`);
  await expect(page.locator('[data-prr="review.header.title"]')).toHaveText(evil);
  await expect(page.locator('[data-prr="review.header.branches.head"]')).toHaveText(evil);
  await expect(page.locator('[data-prr="review.header.branches.base"]')).toHaveText("<b>main</b>");
  await expect(page.locator('[data-prr="review.files.file.name"]').filter({ hasText: "<img" })).toHaveCount(1);
  await page.locator('[data-prr="review.files.file"]').filter({ hasText: "<img" }).click();
  await expect(page.locator("diffs-container [data-line]").first()).toBeVisible();
  const diff = () =>
    page.evaluate(() => {
      const host = document.querySelector("diffs-container");
      const root = host?.shadowRoot ?? host;
      return {
        img: root?.querySelectorAll("img, script, [onerror]").length ?? -1,
        text: root?.textContent ?? "",
      };
    });
  await expect.poll(async () => (await diff()).text).toContain("<img src=x");
  expect((await diff()).img).toBe(0);
  expect(await page.locator("img[onerror], script:not([src])[data-x]").count()).toBe(0);
  expect(await page.locator('[data-prr="review.header"] img').count()).toBe(0);
  expect(await page.evaluate(() => (window as unknown as { __xss?: number }).__xss)).toBeUndefined();
  expect(w.foreignRequests).toEqual([]);
  await context.close();
});

// Decision 203: the external contributor chip on the fake forge (authorAssociation of the fixtures).
test("the external contributor chip shows next to the author on inbox rows of outside authors only", async ({ browser }) => {
  const { context, page, w } = await openApp(browser);
  const api = (method: "POST" | "PUT", url: string, data: unknown) =>
    page.request.fetch(`${origin()}${url}`, { method, data, headers: { Origin: origin() } });
  expect((await api("POST", "/api/accounts/github", { token: FAKE_TOKEN })).ok()).toBe(true);
  expect(
    (await api("PUT", "/api/watched-repos", { repos: [{ owner: "ianwijma", name: "prr-sandbox" }, { owner: "acme", name: "widgets" }] })).ok(),
  ).toBe(true);
  await page.goto("/inbox");
  await page.locator('[data-prr="app.sidebar.item"]').filter({ hasText: "Watched" }).first().click();
  const row = (title: string) => page.locator('[data-prr="inbox.list.row"]').filter({ hasText: title });
  const chip = '[data-prr="inbox.list.row.author.external"]';
  // #4 is FIRST_TIME_CONTRIBUTOR, #1 is OWNER, #2 is MEMBER.
  await expect(row("Big lines")).toBeVisible();
  await expect(row("Big lines").locator(chip)).toBeVisible();
  await expect(row("Big lines").locator(chip)).toHaveAttribute("aria-label", "External contributor");
  await row("Big lines").locator(chip).hover();
  await expect(page.locator('[data-prr="inbox.list.row.author.external.tooltip"]')).toBeVisible();
  await expect(row("Small change").locator(chip)).toHaveCount(0);
  await expect(row("Threads: inline").locator(chip)).toHaveCount(0);
  expect(w.foreignRequests).toEqual([]);
  await context.close();
});
