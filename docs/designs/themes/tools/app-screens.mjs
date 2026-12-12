// Screens of the real app for the theme matrix (check-theme.mjs --url ...). Plain data and Playwright calls, no checks here.
//
// Each screen has `run(page)`: it takes a page on the app origin (cookie set, seeded server) to the state to measure and returns
// when that state is on screen. A screen that cannot be reached throws; the matrix reports it as a "setup" failure (never skipped
// silently, so a renamed hook or a changed flow shows up in CI).
//
// Seeding (seed): GitHub account, watched repos, one finished fake AI review, so the findings rail, jobs panel and audit log have
// content. The server must be started like web/e2e does: fake-github with PRR_FAKE_CLUSTERS=1 (look-alike PRs for the Bulk screen),
// fake-claude as the Claude CLI, PRR_FAKE_AI_FINDINGS_FILE=fixtures/ai-findings.json and a scenario file that says "findings".
// See scripts/check-themes-app.sh.

export const FAKE_TOKEN = 'ghp_FAKEclassic000000000000000000000000';
export const PR1 = 'github:github.com/ianwijma/prr-sandbox#1';
export const FIXED_NOW = new Date('2026-12-09T15:00:00Z');
const enc = encodeURIComponent;
const REPOS = ['ianwijma/prr-sandbox', 'acme/widgets', 'acme/web', 'acme/api', 'acme/docs', 'acme/infra', 'acme/web-admin', 'acme/mobile']
  .map(r => { const [owner, name] = r.split('/'); return { forge: 'github', owner, name }; });

const q = (p, hook) => p.locator(`[data-prr="${hook}"]`);
const see = async (p, sel, timeout = 20000) => { await p.locator(sel).first().waitFor({ timeout }); };

/** Seed the running app. `request` is a Playwright APIRequestContext that carries the session cookie. */
export async function seed(request, base) {
  const call = async (method, url, data) => {
    const res = await request.fetch(base + url, { method, data, headers: { Origin: base } });
    if (!res.ok()) throw new Error(`seed ${method} ${url}: ${res.status()}`);
    return res;
  };
  await call('POST', '/api/accounts/github', { token: FAKE_TOKEN });
  await call('PUT', '/api/watched-repos', { repos: [REPOS[0]] });
  await call('POST', '/api/ai/reviews', { prKeys: [PR1], engine: 'claude-code', origin: 'pr', rerun: [PR1] });
  for (let i = 0; ; i++) {
    const res = await request.fetch(base + '/api/ai/jobs', { headers: { Origin: base } });
    const jobs = res.ok() ? await res.json() : [];
    const r = jobs.filter(j => j.kind === 'review');
    if (r.length && r.every(j => j.state === 'done')) break;
    if (i > 60) throw new Error('seed: the fake AI review did not finish in 30 s');
    await new Promise(r => setTimeout(r, 500));
  }
  await call('PUT', '/api/watched-repos', { repos: REPOS });   // look-alike PRs for the Bulk screen
}

const watchedInbox = async p => {
  await p.goto('/inbox');
  await q(p, 'app.sidebar.item').filter({ hasText: 'Watched' }).first().click();
  await see(p, '[data-prr="inbox.list.row"]');
};
const review = (tab, ready = '[data-prr="review.header.title"]') => async p => { await p.goto(`/pr/${enc(PR1)}?tab=${tab}`); await see(p, ready); };
const reviewFiles = async p => {
  await review('files')(p);
  await q(p, 'review.files.file').filter({ has: p.locator('[data-prr="review.files.file.name"]', { hasText: /^Row\.tsx$/ }) }).first().click();
  await see(p, '[data-prr="review.findings.item"]');
  await see(p, '[data-prr="review.viewer.ai-comment"]');
};
const route = (url, ready) => async p => { await p.goto(url); await see(p, ready); };
const lodash = async p => {
  await p.goto('/bulk');
  await see(p, '[data-prr="bulk.clusters.item"]');
  await q(p, 'bulk.clusters.item').filter({ hasText: 'lodash' }).first().click();
  await see(p, '[data-prr="bulk.detail.members.table.row"]');
};

// Update notice (decisions 196 to 198). The offer is answered inside the browser (GET /api/update), so the matrix needs no release
// server and the other screens stay as they are. The answer is used once (`times: 1`): the page loads it once, and a page that is
// reused for another screen (the reference page is) must not keep showing the notice.
const updateNotice = view => async p => {
  await p.unroute('**/api/update').catch(() => {});
  await p.route('**/api/update', r => r.request().method() === 'GET' ? r.fulfill({ json: view }) : r.fallback(), { times: 1 });
  await watchedInbox(p);
  await see(p, '[data-prr="app.banners.update"]');
};
const UPDATE_OFFER = { current: '0.1.0', available: { version: '0.2.0', prerelease: false, notesUrl: 'https://github.com/ianwijma/pr-reviewer/releases/tag/v0.2.0' }, canInstall: true };
const UPDATE_RESTART = { current: '0.1.0', available: null, canInstall: true, installed: '0.2.0' };

const settings = ['accounts', 'ai', 'repos', 'review', 'appearance', 'keyboard', 'people', 'disclosure', 'data']
  .map(tab => ({ name: `settings-${tab}`, run: route(`/settings/${tab}`, `[data-prr="settings.content"][data-tab="${tab}"]`) }));

export const SCREENS = [
  { name: 'connect', run: route('/connect', '[data-prr^="connect."]') },
  { name: 'inbox', run: watchedInbox },
  { name: 'inbox-selected', run: async p => {
    await watchedInbox(p);
    for (let i = 0; i < 3; i++) await q(p, 'inbox.list.row').nth(i).locator('[data-prr="inbox.list.row.checkbox"]').click();
    await see(p, '[data-prr="inbox.bulkbar.action.ai-review"]');
  } },
  { name: 'ai-confirm-bulk', overlay: 'ai-confirm', run: async p => {
    await watchedInbox(p);
    for (let i = 0; i < 2; i++) await q(p, 'inbox.list.row').nth(i).locator('[data-prr="inbox.list.row.checkbox"]').click();
    await q(p, 'inbox.bulkbar.action.ai-review').click();
    await see(p, '[data-prr="ai-confirm.dialog"]');
  } },
  { name: 'inbox-grouped', run: async p => {
    await watchedInbox(p);
    await q(p, 'inbox.toolbar.group-value').first().click();
    await see(p, '[data-prr="inbox.list.cluster"]');
  } },
  { name: 'review-overview', run: review('overview', '[data-prr="review.overview.summary.markdown"]') },
  { name: 'review-files', run: review('files', '[data-prr="review.files.file"]') },
  { name: 'review-files-findings', run: reviewFiles },
  { name: 'review-conversation', run: review('conversation') },
  { name: 'review-checks', run: review('checks') },
  { name: 'submit-dialog', overlay: 'confirm', run: async p => {
    // No accepted finding here: accepting changes the server, and the next theme would find one finding less.
    await reviewFiles(p);
    await p.keyboard.press('Shift+S');
    await see(p, '[data-prr="confirm.dialog"]');
  } },
  { name: 'merge-dialog', overlay: 'merge', run: async p => { await review('overview')(p); await p.keyboard.press('Shift+M'); await see(p, '[data-prr="merge.dialog"]'); } },
  { name: 'ai-confirm-pr', overlay: 'ai-confirm', run: async p => { await review('overview')(p); await p.keyboard.press('Shift+I'); await see(p, '[data-prr="ai-confirm.dialog"]'); } },
  { name: 'chat-drawer', run: async p => { await reviewFiles(p); await p.keyboard.press('.'); await see(p, '[data-prr="chat.drawer.header"]'); } },
  { name: 'palette', overlay: 'palette', run: async p => { await watchedInbox(p); await p.keyboard.press('ControlOrMeta+K'); await see(p, '[data-prr^="palette."]'); } },
  { name: 'palette-theme', overlay: 'palette', run: async p => {
    await watchedInbox(p);
    await p.keyboard.press('ControlOrMeta+K');
    await p.getByRole('option', { name: /Switch theme/ }).click();
    await see(p, '[data-prr^="palette."]');
  } },
  { name: 'shortcuts', overlay: 'shortcuts', run: async p => { await watchedInbox(p); await p.keyboard.press('?'); await see(p, '[data-prr^="shortcuts."]'); } },
  ...settings,
  { name: 'bulk', run: route('/bulk', '[data-prr="bulk.clusters.item"]') },
  { name: 'bulk-cluster', run: lodash },
  { name: 'jobs', run: route('/jobs', '[data-prr="ai-jobs.table.row"]') },
  { name: 'metrics', run: route('/metrics', '[data-prr="metrics.toolbar"]') },
  { name: 'audit', run: route('/audit', '[data-prr="audit.header.title"]') },
  { name: 'update-notice', run: updateNotice(UPDATE_OFFER) },
  { name: 'update-restart', run: updateNotice(UPDATE_RESTART) },
];
