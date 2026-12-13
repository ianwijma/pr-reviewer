import { defineConfig } from "@playwright/test";

// Screenshots live in the same folder but run alone: `SHOTS=1 playwright test`.
const shots = !!process.env.SHOTS;

export default defineConfig({
  testDir: "./e2e",
  globalSetup: "./e2e/global-setup.ts",
  // One prr server for the whole run, so everything runs in one worker, in file order.
  workers: 1,
  fullyParallel: false,
  forbidOnly: !!process.env.CI,
  retries: 0,
  timeout: 30_000,
  expect: { timeout: 7_000 },
  reporter: process.env.CI ? [["list"], ["html", { open: "never" }]] : "list",
  grep: shots ? /@shots/ : undefined,
  grepInvert: shots ? undefined : /@shots/,
  use: {
    viewport: { width: 1440, height: 900 },
    trace: "retain-on-failure",
  },
  projects: [
    { name: "chromium", use: { browserName: "chromium" } },
    // Other engines run only the cross-browser spec (decision 214): they differ in what a sandboxed frame sends.
    { name: "firefox", use: { browserName: "firefox" }, testMatch: /theme-previews\.spec\.ts/ },
    { name: "webkit", use: { browserName: "webkit" }, testMatch: /theme-previews\.spec\.ts/ },
  ],
});
