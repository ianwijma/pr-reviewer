import { expect, test, type Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { aiAppUrl, FAKE_TOKEN, openApp } from "./support";

// M9 Metrics screen. Run: `SHOTS=1 SHOT_DIR=<dir> pnpm -C web exec playwright test m9shots`.
// Files: `m9-metrics-light.png`, `m9-metrics-dark.png`, `m9-metrics-empty.png` (Raycast theme).
// There is no product seed route, so the shots seed ~30 days of data straight into the running prr's SQLite file
// with Node's built-in `node:sqlite`. The plain test (no @shots tag) only checks that the screen renders.
test.describe.configure({ mode: "serial" });

const dir = process.env.SHOT_DIR ?? path.resolve(import.meta.dirname, ".shots");
const q = (page: Page, hook: string) => page.locator(`[data-prr="${hook}"]`);
const base = () => new URL(aiAppUrl()).origin;
const api = (page: Page, method: string, url: string, data?: unknown) =>
  page.request.fetch(`${base()}${url}`, { method, data, headers: { Origin: base() } });
const connect = (page: Page) => api(page, "POST", "/api/accounts/github", { token: FAKE_TOKEN });

const shot = async (page: Page, name: string) => {
  fs.mkdirSync(dir, { recursive: true });
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(600);
  await page.screenshot({ path: path.join(dir, `m9-metrics-${name}.png`) });
};

// ---- Seeding -------------------------------------------------------------------------------------------------

const DAY = 86_400_000;
const iso = (ms: number) => new Date(ms).toISOString().replace(/\.\d+Z$/, "Z");

/** Small deterministic generator, so every run draws the same screen. */
const rng = (seed: number) => () => {
  seed = (seed * 1_664_525 + 1_013_904_223) % 4_294_967_296;
  return seed / 4_294_967_296;
};

const REPOS = [
  { forge: "github", repo: "github.com/acme/api", titles: ["Cache session lookups", "Retry on 502 from billing", "Paginate the audit endpoint", "Drop legacy token path", "Move rate limiter", "Index orders by tenant"] },
  { forge: "github", repo: "github.com/acme/web", titles: ["Debounce the search box", "Keyboard nav in the table", "Fix dark mode contrast", "Lazy load charts", "Split the settings page"] },
  { forge: "bitbucket", repo: "bitbucket.org/payco/billing", titles: ["Prorate mid-cycle upgrades", "Invoice PDF fonts", "Tax rounding per line", "Webhook signature check"] },
];

function seedMetrics(dbFile: string) {
  const db = new DatabaseSync(dbFile);
  db.exec("PRAGMA busy_timeout = 10000; PRAGMA foreign_keys = ON;");
  const now = Date.now();
  const r = rng(9);
  const pick = <T,>(xs: T[]): T => xs[Math.floor(r() * xs.length)]!;
  const event = db.prepare("INSERT INTO metric_event (pr_key, kind, visible_ms, path, detail, at) VALUES (?, ?, ?, ?, ?, ?)");
  const prRow = db.prepare(
    "INSERT INTO metric_pr (pr_key, forge, repo, number, title, url, files_total, lines_changed, first_seen_at, approved_at, merged_at, closed_at, merge_checked_at, followup_checked_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
  );
  const run = db.prepare(
    "INSERT INTO ai_run (pr_key, head_sha, engine, kind, mode, priority, state, queued_at, started_at, finished_at) VALUES (?, ?, ?, 'review', 'api', 1, 'done', ?, ?, ?)",
  );
  const finding = db.prepare(
    "INSERT INTO ai_finding (run_id, pr_key, path, side, anchor, start_line, end_line, severity, category, title, body, evidence, confidence, in_diff, status, created_at, updated_at) VALUES (?, ?, ?, 'RIGHT', 'line', ?, ?, ?, ?, ?, ?, ?, 0.7, 1, ?, ?, ?)",
  );
  const followup = db.prepare(
    "INSERT INTO metric_followup (pr_key, kind, other_pr_key, other_title, other_url, other_created_at, found_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
  );

  const merged: { key: string; mergedAt: number; repo: (typeof REPOS)[number]; n: number }[] = [];
  const approvedKeys: { key: string; at: number }[] = [];
  db.exec("BEGIN");
  for (let i = 0; i < 44; i++) {
    const repo = REPOS[i % 3 === 2 ? 2 : i % 2]!;
    const n = 100 + i * 7;
    const key = `${repo.forge}:${repo.repo}#${n}`;
    const seen = now - (29.5 - (i * 29) / 43) * DAY + r() * 3_600_000 * 6;
    const filesTotal = 2 + Math.floor(r() * 24);
    const lines = 20 + Math.floor(r() * 900);
    const approve = r() < 0.72;
    const opened = seen + 60_000 * (1 + r() * 90);
    const verdictAt = opened + 60_000 * (5 + r() * 70 * (i % 5 === 0 ? 3 : 1));
    if (verdictAt > now - 3_600_000) continue;
    const viewed = Math.max(1, Math.round(filesTotal * (0.35 + r() * 0.65)));
    event.run(key, "open", null, null, null, iso(opened));
    for (let k = 0; k < 3; k++) event.run(key, "focus", Math.round(60_000 * (1 + r() * (lines / 60))), null, null, iso(opened + k * 600_000));
    for (let f = 0; f < viewed; f++) event.run(key, "fileView", null, `src/module${f}/file${f}.ts`, null, iso(opened + 30_000 * (f + 1)));
    const comments = Math.floor(r() * (lines / 120 + 1));
    for (let c = 0; c < comments; c++) event.run(key, "comment", null, null, null, iso(opened + 120_000 * (c + 2)));
    event.run(key, "verdict", null, null, approve ? "approve" : pick(["request_changes", "comment"]), iso(verdictAt));
    const approvedAt = approve ? verdictAt : null;
    const mergedAt = approve && r() < 0.8 ? verdictAt + 3_600_000 * (2 + r() * 40) : null;
    const closedAt = !approve && r() < 0.3 ? verdictAt + 86_400_000 : null;
    const mergedOk = mergedAt !== null && mergedAt < now ? mergedAt : null;
    prRow.run(
      key, repo.forge, repo.repo, n, pick(repo.titles), null, filesTotal, lines, iso(seen),
      approvedAt === null ? null : iso(approvedAt), mergedOk === null ? null : iso(mergedOk), closedAt === null ? null : iso(closedAt),
      iso(now - 3_600_000), iso(now - 3_600_000),
    );
    if (approvedAt !== null) approvedKeys.push({ key, at: approvedAt });
    if (mergedOk !== null) merged.push({ key, mergedAt: mergedOk, repo, n });
  }

  // One revert and one fix-up on PRs I approved and that merged in the period.
  const [a, b] = [merged[2], merged[merged.length - 3]];
  if (a) followup.run(a.key, "revert", `${a.repo.forge}:${a.repo.repo}#${a.n + 1000}`, "Revert the cached lookups", `https://${a.repo.repo}/pull/${a.n + 1000}`, iso(a.mergedAt + 3 * DAY), iso(now));
  if (b) followup.run(b.key, "fixup", `${b.repo.forge}:${b.repo.repo}#${b.n + 1000}`, "Fix follow-up for the previous change", null, iso(Math.min(b.mergedAt + DAY, now - 60_000)), iso(now));

  // AI reviews: findings spread over categories and both engines, one (engine, category) pair mostly dismissed.
  const plan: { engine: string; category: string; accepted: number; dismissed: number }[] = [
    { engine: "claude-code", category: "correctness", accepted: 14, dismissed: 3 },
    { engine: "claude-code", category: "security", accepted: 6, dismissed: 1 },
    { engine: "claude-code", category: "error-handling", accepted: 7, dismissed: 4 },
    { engine: "claude-code", category: "tests", accepted: 4, dismissed: 5 },
    { engine: "codex", category: "correctness", accepted: 9, dismissed: 4 },
    { engine: "codex", category: "performance", accepted: 5, dismissed: 3 },
    { engine: "codex", category: "concurrency", accepted: 3, dismissed: 2 },
    { engine: "codex", category: "maintainability", accepted: 2, dismissed: 9 },
    { engine: "codex", category: "docs", accepted: 1, dismissed: 3 },
  ];
  let sha = 0;
  for (const row of plan) {
    const keys = approvedKeys.length > 0 ? approvedKeys : [{ key: "github:github.com/acme/api#100", at: now - 5 * DAY }];
    const total = row.accepted + row.dismissed;
    const runs = Math.ceil(total / 4);
    let left = { accepted: row.accepted, dismissed: row.dismissed };
    for (let k = 0; k < runs; k++) {
      const target = keys[(sha * 3 + k) % keys.length]!;
      const at = Math.min(target.at + 600_000, now - 60_000);
      const res = run.run(target.key, `sha${String(++sha).padStart(4, "0")}`, row.engine, iso(at - 120_000), iso(at - 90_000), iso(at));
      const runId = Number(res.lastInsertRowid);
      for (let f = 0; f < 4 && left.accepted + left.dismissed > 0; f++) {
        const status = left.accepted > 0 && (left.dismissed === 0 || (f + k) % 2 === 0 || left.accepted >= left.dismissed) ? "accepted" : "dismissed";
        left = { ...left, [status]: left[status] - 1 };
        const line = 10 + f * 20;
        finding.run(
          runId, target.key, "src/module0/file0.ts", line, line + 1, pick(["high", "medium", "low"]), row.category,
          `${row.category} finding ${runId}.${f}`, "Seeded finding for the metrics screenshot.", "evidence", status, iso(at), iso(at + 3_600_000 > now ? at : at + 3_600_000),
        );
      }
    }
  }
  db.exec("COMMIT");
  db.close();
}

// ---- Tests ---------------------------------------------------------------------------------------------------

test("metrics screen renders and `g m` reaches it", async ({ browser }) => {
  const ctx = await openApp(browser, "light", aiAppUrl());
  const p = ctx.page;
  await connect(p);
  await p.goto("/inbox");
  await q(p, "inbox.list.row").first().waitFor({ timeout: 20_000 });
  await p.keyboard.press("g");
  await p.keyboard.press("m");
  await expect(p).toHaveURL(/\/metrics/);
  await expect(q(p, "metrics.toolbar")).toBeVisible();
  await expect(q(p, "metrics.toolbar.period").first()).toBeVisible();
  await ctx.context.close();
});

test("@shots m9 empty state", async ({ browser }) => {
  // Runs before the seeding: a fresh database has no reviewed PR.
  const ctx = await openApp(browser, "light", aiAppUrl());
  const p = ctx.page;
  await connect(p);
  await p.goto("/metrics");
  await q(p, "metrics.state.empty").waitFor({ timeout: 15_000 });
  await shot(p, "empty");
  await ctx.context.close();
});

test("@shots m9 seed the database", async () => {
  const cfg = process.env.PRR_E2E_AI_CONFIG;
  if (!cfg) throw new Error("PRR_E2E_AI_CONFIG missing: global setup did not run");
  seedMetrics(path.join(cfg, "prr.db"));
});

for (const theme of ["light", "dark"] as const) {
  test(`@shots m9 ${theme}: metrics with 30 days of data`, async ({ browser }) => {
    const ctx = await openApp(browser, theme, aiAppUrl());
    const p = ctx.page;
    // Taller than the default viewport, so the AI precision card and the window list show in full.
    await p.setViewportSize({ width: 1440, height: 1250 });
    await connect(p);
    await p.goto("/metrics");
    await q(p, "metrics.tile").first().waitFor({ timeout: 15_000 });
    await expect(q(p, "metrics.state.empty")).toHaveCount(0);
    await shot(p, theme);
    await ctx.context.close();
  });
}
