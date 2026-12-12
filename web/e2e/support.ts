import type { Browser, BrowserContext, Page } from "@playwright/test";
import fs from "node:fs";

export const appUrl = (): string => {
  const u = process.env.PRR_E2E_URL;
  if (!u) throw new Error("PRR_E2E_URL missing: global setup did not run");
  return u;
};
export const origin = (): string => new URL(appUrl()).origin;
export const configDir = (): string => process.env.PRR_E2E_CONFIG ?? "";

/** Fake token that the fake GitHub accepts (classic, with scopes header). */
export const FAKE_TOKEN = "ghp_FAKEclassic000000000000000000000000";

/** Fake Bitbucket credentials (Atlassian email + API token). */
export const FAKE_BB_EMAIL = "tester@example.invalid";
export const FAKE_BB_TOKEN = "ATATT-FAKEvalid00000000000000000000000";

/** The image hosts the CSP allows (GitHub avatars; Atlassian avatars for Bitbucket, decision 209). */
const AVATAR_HOSTS = ["avatars.githubusercontent.com", "avatar-management--avatars.us-west-2.prod.public.atl-paas.net"];

export interface Watch {
  consoleErrors: string[];
  foreignRequests: string[];
}

/** Collect console errors and requests to hosts other than the local server. Avatars are blocked. */
export async function watch(context: BrowserContext, url: string = appUrl()): Promise<Watch> {
  const w: Watch = { consoleErrors: [], foreignRequests: [] };
  const local = new URL(url).host;
  await context.route("**/*", (route) => {
    const u = new URL(route.request().url());
    if (u.protocol === "data:" || u.protocol === "blob:" || u.protocol === "about:") return route.continue();
    if (u.host === local) return route.continue();
    if (AVATAR_HOSTS.includes(u.hostname)) return route.abort();
    w.foreignRequests.push(route.request().url());
    return route.abort();
  });
  const hook = (page: Page) => {
    page.on("console", (m) => {
      if (m.type() !== "error") return;
      // Playwright's own injected script is refused in the sandboxed theme preview frames. Not an app error.
      if (/^Blocked script execution in 'about:srcdoc'/.test(m.text())) return;
      w.consoleErrors.push(`${m.text()} (${m.location().url})`);
    });
    page.on("pageerror", (e) => w.consoleErrors.push(`pageerror: ${e.message}`));
  };
  context.pages().forEach(hook);
  context.on("page", hook);
  return w;
}

/** New context, open the app URL once: the server swaps ?t=<token> for a cookie. */
export async function openApp(browser: Browser, colorScheme: "light" | "dark" = "light", url: string = appUrl()) {
  const context = await browser.newContext({ baseURL: new URL(url).origin, viewport: { width: 1440, height: 900 }, colorScheme });
  const w = await watch(context, url);
  const page = await context.newPage();
  await page.goto(url);
  return { context, page, w };
}

/** The second prr of the run: it has the fake `claude` and `codex` CLIs (see global setup) and its own fake GitHub. */
export const aiAppUrl = (): string => {
  const u = process.env.PRR_E2E_AI_URL;
  if (!u) throw new Error("PRR_E2E_AI_URL missing: global setup did not run");
  return u;
};

/** Which scenario the fake CLIs play on their next run (the file is read on every run). */
export const setAiScenario = (name: string): void => {
  const f = process.env.PRR_E2E_AI_SCENARIO_FILE;
  if (!f) throw new Error("PRR_E2E_AI_SCENARIO_FILE missing: global setup did not run");
  fs.writeFileSync(f, `${name}\n`);
};
