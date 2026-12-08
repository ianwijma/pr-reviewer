#!/usr/bin/env node
// prr hook coverage check. Fails (exit 1) when any element on any screen has no data-prr hook.
//
//   node check-hooks.mjs            check every screen (every *.html next to prr.css)
//   node check-hooks.mjs review     check one screen
//   node check-hooks.mjs --quiet    only print the summary table
//   node check-hooks.mjs --map [screen]   print the hook tree: one line per unique hook (data-prr, data-ui and the state
//                                   attributes present: data-current/selected/checked/disabled/ai/tone/variant/author/alt and
//                                   data-surface=panel|well). No checks.
//   node check-hooks.mjs a,b        a comma list of screens works too (also with --map).
//   --out <file>  (also --out=<file>)   write everything printed to <file> as well as stdout (no shell redirect needed).
//   A screen is any D/*.html (states.html included when it exists). An unknown screen fails with a clear message.
//
//   Examples:  node check-hooks.mjs --quiet --out /tmp/hooks.txt
//              node check-hooks.mjs --map review,chat --out /tmp/map.txt
//
// Rules (see THEMING.md, "Hooks"):
//   1. Every element inside <body> has its own data-prr="<where>.<region>.<part>" (lowercase, dot path, digits and dashes allowed).
//      Exempt: <script>, <style>, <noscript>, <br>, and the children of <svg>.
//   2. The first segment is "app" (shell shared by all screens) or the screen name (review, chat, bulk, ...).
//      The settings-* screens share the family "settings". The review-* screens (PR tabs) share the family "review".
//   3. data-ui, when present, is one of the known component kinds below (incl. ai-badge, lights, decoration).
//      data-surface, when present, is "panel" or "well".
//   4. <html> has data-prr-screen="<screen>" and matches the file name.
//
// Live app mode (decision 82): check the running app instead of a mockup.
//   node check-hooks.mjs --url http://127.0.0.1:PORT/?t=<token> --screen connect [--wait <selector>] [--cookie name=value]
//   --url <url>      load this page (the prr server exchanges ?t=<token> for a cookie and redirects; the redirect is followed
//                    in the same browser context). Needs --screen. Mockup mode is unchanged when --url is absent.
//   --screen <name>  the screen name for rule 2 (required with --url).
//   --wait <selector>  wait until it exists before checking (default: the first [data-prr] element).
//   --cookie name=value  set a cookie on the URL's origin before loading (repeatable).
//   In app mode rule 2 also accepts the shared overlay prefixes palette. and shortcuts., and rule 4 only fails when the page
//   sets data-prr-screen to something other than --screen (the attribute may be absent).
// Setup is the same as check-theme.mjs (playwright-core + Chromium; see that file).
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { execSync } from 'node:child_process';
import path from 'node:path';
import fs from 'node:fs';
import os from 'node:os';
import util from 'node:util';

const here = path.dirname(fileURLToPath(import.meta.url));
const designs = path.resolve(here, '..', '..');
const KINDS = new Set(['ai-badge', 'lights', 'decoration', 'avatar', 'banner', 'button', 'card', 'card-header', 'checkbox', 'chip', 'ci', 'code-block', 'dialog', 'dialog-footer', 'dialog-subbar', 'diff-mark', 'dot', 'draft', 'field', 'field-label', 'forge', 'inline-comment', 'inline-comment-footer', 'keycap', 'link', 'list', 'match', 'message', 'meter', 'nav-item', 'notice', 'option', 'palette-item', 'panel', 'progress', 'quote', 'radio', 'scrim', 'scroll', 'search', 'segmented', 'stat-add', 'stat-del', 'status-text', 'stepper', 'subbar', 'syn', 'tab', 'table', 'theme-card', 'segment', 'cell', 'progress-fill', 'gutter', 'dialog-header', 'panel-header', 'empty', 'skeleton', 'field-error', 'theme-swatch', 'tick', 'tile', 'toggle', 'warn-text', 'chart', 'chart-grid', 'chart-line', 'chart-dot']);

function findPlaywright() {
  const tries = [];
  if (process.env.PLAYWRIGHT_CORE) tries.push(process.env.PLAYWRIGHT_CORE);
  tries.push('playwright-core', 'playwright');
  try { tries.push(path.join(execSync('npm root -g', { stdio: ['ignore', 'pipe', 'ignore'] }).toString().trim(), 'playwright-core')); } catch {}
  for (const base of [here, process.cwd()]) {
    const req = createRequire(path.join(base, 'x.js'));
    for (const t of tries) { try { const m = req(t); if (m.chromium) return m.chromium; } catch {} }
  }
  console.error('check-hooks: playwright-core not found.\n  Fix: cd ' + here + ' && npm install\n  (or set PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core)');
  process.exit(2);
}
function findChrome(chromium) {
  const c = [process.env.CHROME_PATH];
  try { c.push(chromium.executablePath()); } catch {}
  const cache = path.join(os.homedir(), '.cache', 'ms-playwright');
  try { for (const d of fs.readdirSync(cache).filter(d => /^chromium-\d+/.test(d)).sort().reverse()) c.push(path.join(cache, d, 'chrome-linux64', 'chrome')); } catch {}
  c.push('/usr/bin/google-chrome', '/usr/bin/chromium', '/usr/bin/chromium-browser');
  const hit = c.find(p => p && fs.existsSync(p));
  if (!hit) { console.error('check-hooks: no Chrome/Chromium found. Set CHROME_PATH or run: npx playwright-core install chromium'); process.exit(2); }
  return hit;
}

const args = [];
for (const a of process.argv.slice(2)) {
  if (args[args.length - 1] === '--out') args[args.length - 1] = '--out=' + a; else args.push(a);
}
const quiet = args.includes('--quiet');
const mapMode = args.includes('--map');
const outOpt = (args.find(a => a.startsWith('--out=')) || '').slice(6);
if (outOpt) {
  const outFile = path.resolve(outOpt);
  fs.mkdirSync(path.dirname(outFile), { recursive: true });
  fs.writeFileSync(outFile, '');
  for (const k of ['log', 'error']) {
    const orig = console[k].bind(console);
    console[k] = (...a) => { orig(...a); fs.appendFileSync(outFile, util.format(...a) + '\n'); };
  }
}
// Options with a value: `--opt value` or `--opt=value`.
function optValues(name) {
  const v = [];
  for (let i = 0; i < args.length; i++) {
    if (args[i] === name) { v.push(args[i + 1]); args.splice(i, 2); i--; }
    else if (args[i].startsWith(name + '=')) { v.push(args[i].slice(name.length + 1)); args.splice(i, 1); i--; }
  }
  return v;
}
const urlOpt = optValues('--url').pop();
const screenOpt = optValues('--screen').pop();
const waitOpt = optValues('--wait').pop();
const cookieOpts = optValues('--cookie');
const appMode = !!urlOpt;
if (appMode && !screenOpt) { console.error('check-hooks: --url needs --screen <name> (used for the screen-name rule)'); process.exit(2); }
if (!appMode && (screenOpt || waitOpt || cookieOpts.length)) { console.error('check-hooks: --screen, --wait and --cookie only work with --url'); process.exit(2); }
const APP_EXTRA = ['palette', 'shortcuts'];   // overlay prefixes the app shares across screens (app mode only)
const all = appMode ? [screenOpt] : fs.readdirSync(designs).filter(f => f.endsWith('.html')).map(f => f.replace(/\.html$/, ''));
const only = appMode ? [screenOpt] : args.filter(a => !a.startsWith('--')).flatMap(a => a.split(',')).filter(Boolean);
const bad = only.filter(s => !all.includes(s));
if (bad.length) { console.error('check-hooks: no such screen: ' + bad.join(', ') + '. Screens: ' + all.sort().join(', ')); process.exit(2); }
const screens = (only.length ? only : all).sort();
const chromium = findPlaywright();
const browser = await chromium.launch({ executablePath: findChrome(chromium) });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
if (appMode) {
  const origin = new URL(urlOpt).origin;
  const cookies = cookieOpts.map(c => { const i = c.indexOf('='); return { name: c.slice(0, i), value: c.slice(i + 1), url: origin }; });
  if (cookies.length) await ctx.addCookies(cookies);
}
// Open a screen: the mockup file, or the live app URL (follows the ?t= redirect, then waits for the app to render).
async function openScreen(page, s) {
  if (!appMode) { await page.goto(pathToFileURL(path.join(designs, s + '.html')).href, { waitUntil: 'load' }); return; }
  await page.goto(urlOpt, { waitUntil: 'load' });
  try { await page.waitForSelector(waitOpt || '[data-prr]', { timeout: 15000 }); }
  catch { console.error('check-hooks: timed out waiting for ' + (waitOpt || '[data-prr]') + ' at ' + page.url().replace(/([?&]t=)[^&#]*/, '$1***')); await browser.close(); process.exit(2); }
}
const STATE_ATTRS = ['data-current', 'data-selected', 'data-checked', 'data-disabled', 'data-ai', 'data-tone', 'data-variant', 'data-author', 'data-alt', 'data-surface'];
if (mapMode) {
  for (const s of screens) {
    if (!appMode && !fs.existsSync(path.join(designs, s + '.html'))) { console.error('no such screen: ' + s); process.exit(2); }
    const page = await ctx.newPage();
    await openScreen(page, s);
    const lines = await page.evaluate((stateAttrs) => {
      const seen = new Map();
      for (const el of document.body.querySelectorAll('[data-prr]')) {
        const parts = [el.getAttribute('data-prr')];
        const ui = el.getAttribute('data-ui'); if (ui) parts.push('ui=' + ui);
        for (const a of stateAttrs) if (el.hasAttribute(a)) { const v = el.getAttribute(a); parts.push(a.replace('data-', '') + (v ? '=' + v : '')); }
        const line = parts.join('  ');
        seen.set(line, (seen.get(line) || 0) + 1);
      }
      return [...seen].map(([l, n]) => l + (n > 1 ? '  x' + n : ''));
    }, STATE_ATTRS);
    console.log('# ' + s + ' (' + lines.length + ' unique hooks)');
    for (const l of lines) console.log(l);
    await page.close();
  }
  await browser.close();
  process.exit(0);
}
const rows = [];
let failures = 0;
for (const s of screens) {
  if (!appMode && !fs.existsSync(path.join(designs, s + '.html'))) { console.error('no such screen: ' + s); process.exit(2); }
  const page = await ctx.newPage();
  await openScreen(page, s);
  const r = await page.evaluate(({ kinds, app, want, extra }) => {
    const SKIP = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'BR']);
    const re = /^[a-z0-9-]+(\.[a-z0-9-]+)+$/;
    const problems = [];
    let total = 0, hooked = 0;
    const attr = document.documentElement.getAttribute('data-prr-screen');
    const screen = app && !attr ? want : attr;
    const fam = (n) => (n || '').startsWith('settings-') ? 'settings' : (n || '').startsWith('review-') ? 'review' : n;   // settings-* share the "settings." family, review-* (the PR tabs) share "review."
    const family = fam(screen);
    const allowed = new Set(['app', screen, family, ...(app ? [want, fam(want), ...extra] : [])]);
    for (const el of document.body.querySelectorAll('*')) {
      if (SKIP.has(el.tagName) || el.closest('svg') && el.tagName.toLowerCase() !== 'svg') continue;
      total++;
      const h = el.getAttribute('data-prr');
      const desc = el.tagName.toLowerCase() + (el.className && typeof el.className === 'string' ? '.' + el.className.trim().replace(/\s+/g, '.') : '') + ' "' + (el.textContent || '').trim().slice(0, 28) + '"';
      if (!h) { problems.push('missing data-prr: ' + desc); continue; }
      hooked++;
      if (!re.test(h)) problems.push('bad hook name "' + h + '": ' + desc);
      else { const first = h.split('.')[0]; if (!allowed.has(first)) problems.push('hook "' + h + '" must start with ' + [...allowed].filter(Boolean).join('. or ') + '.'); }
      const ui = el.getAttribute('data-ui');
      if (ui && !kinds.includes(ui)) problems.push('unknown data-ui "' + ui + '" on ' + h);
      const sf = el.getAttribute('data-surface');
      if (sf !== null && sf !== 'panel' && sf !== 'well') problems.push('data-surface "' + sf + '" on ' + h + ' must be panel or well');
    }
    return { total, hooked, screen, problems };
  }, { kinds: [...KINDS], app: appMode, want: s, extra: APP_EXTRA });
  if (r.screen !== s) r.problems.unshift('<html data-prr-screen> is "' + r.screen + '", expected "' + s + '"');
  rows.push([s, r.total, r.hooked, r.problems.length]);
  failures += r.problems.length;
  if (!quiet) for (const p of r.problems.slice(0, 25)) console.log(`  ${s}: ${p}`);
  if (!quiet && r.problems.length > 25) console.log(`  ${s}: ... and ${r.problems.length - 25} more`);
  await page.close();
}
await browser.close();
const w = Math.max(...rows.map(r => r[0].length), 6);
console.log('\nscreen'.padEnd(w + 1) + '  elements  hooked  problems');
for (const [s, t, h, p] of rows) console.log(s.padEnd(w) + '  ' + String(t).padStart(8) + '  ' + String(h).padStart(6) + '  ' + String(p).padStart(8) + (p ? '  FAIL' : '  ok'));
console.log(failures ? `\n${failures} problem(s). Every element needs a data-prr hook.` : '\nall elements on all screens have a valid hook');
process.exit(failures ? 1 : 0);
