import { expect, request, test } from "@playwright/test";
import { openApp, origin } from "./support";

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
