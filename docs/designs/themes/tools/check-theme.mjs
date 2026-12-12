#!/usr/bin/env node
// prr theme check: renders a screen in light and dark with the given theme, saves PNGs plus one
// side-by-side image (light left, dark right), and measures text contrast (WCAG ratio, needs >= 4.5).
//
//   node check-theme.mjs <theme.css> [screen=inbox|a,b,c|all] [outDir] [flags]
//
//   screen           any D/<screen>.html (inbox, review, chat, bulk, settings-*, palette*, shortcuts, confirm, ai-confirm, states, ...).
//                    A comma list (review,chat) runs those screens; "all" runs every screen (every D/*.html except index.html and files
//                    starting with "_", "states" included). Several screens end with ONE summary table:
//                    screen | light contrast fails | dark contrast fails | worst L | worst D | state fails | layout moves
//                    (worst L / worst D = lowest text contrast ratio on that screen in light / dark) and the overall worst ratio.
//                    A screen that does not exist fails at once with a clear message; nothing is created.
//   outDir           where the PNGs go. Default: <designs>/screenshots/themes/<theme>/ (one folder per theme).
//                    The 3rd positional is taken as outDir ONLY when it contains a path separator (/ or \); otherwise it is an error
//                    (it is most likely a mistyped screen name). Safer: --out-dir=<dir> (or --out-dir <dir>).
//   --out <file>     (also --out=<file>) write everything the tool prints to <file> as well as to stdout. Replaces shell redirects.
//
//   --states         also FORCE hover, active, focus and focus-visible on a sample of buttons, rows, nav items, chips, fields, segments,
//                    toggles, options, theme cards, dialog buttons, search, findings and palette items (Chrome DevTools protocol, no mouse
//                    needed). Per scheme and state the state is forced on EVERY sampled element at once, contrast is re-measured, and one
//                    screenshot <theme>-<screen>-<state>-<scheme>.png is saved. Then the state is cleared. (--list-states prints the sample.)
//   --compare[=ref]  layout guard: render the same screen with a reference theme (default: themes/archive/liquid-glass.css, frozen; the name is
//                    printed) and list every hook whose box (x, y, width, height) differs by more than 1px. A theme must not move things.
//                    Each move is classed "size-only" (x and y equal, width/height differ: text metrics, usually font-family, font-weight or
//                    letter-spacing) or "moved" (x or y differ). Any move > 1px fails.
//                    Reserved slots: before the reference renders, the theme page's computed layout-slot tokens (LAYOUT_SLOT_TOKENS, now
//                    --topbar-lights-w, --app-inset and --pane-gap) are copied into the reference page :root, so a theme that reserves a slot (window lights in the
//                    top bar) is compared fairly. They are printed when non-zero.
//   --no-clip        skip the clipping check (on by default: text or a control cut off by a clipping ancestor, or past the viewport, fails)
//   --all-fails      print every failing layout row instead of the first 20
//   --scrollbars     show real scrollbars (Chrome is launched without --hide-scrollbars). Switched on automatically for screen "states".
//   --block-fonts    abort every font download (web fonts) so the FALLBACK font renders. Use it with --compare to prove the
//                    layout survives when the theme's font is missing or wider/narrower than expected.
//   --list-states    print the forced-state sample and exit
//
// Fonts: after the first render the tool prints the fonts really used (Chrome DevTools CSS.getPlatformFontsForNode on a sample of text:
// body text, a heading, a button, mono code):   fonts used: body=Inter (400) heading=Inter (700) button=... mono=...
// With --block-fonts this shows what the fallback became. In a multi-screen run it is printed once per theme.
//
// A single-screen run ends with one line:  RESULT <theme> <screen>: contrast L/D, states L/D, layout L/D, clip L/D, worst L/D -> PASS|FAIL
// ("-" = not run). Exit code 1 when anything fails.
//
// The theme picker (settings-appearance) is rendered for real: the stub that replaces themes/switch.js also defines window.prrTheme
// (list = the real themes/manifest.js, current = the theme under test), so the theme cards, swatches, mode control and "In use" chip exist
// and are measured. Like the real switch.js the stub honours ?theme=<id> and ?mode=light|dark: a page loaded with ?theme (the preview
// iframes of the theme cards, inbox.html?theme=<id>) loads THAT theme (href from the manifest) so each card shows its own theme;
// only a page without ?theme gets the theme under test.
//
// Examples (no shell redirects, the tool writes the file itself):
//   node check-theme.mjs ../raycast.css all --states --compare --out /tmp/r.txt
//   node check-theme.mjs ../raycast.css review,chat --compare --block-fonts --out /tmp/rf.txt --out-dir=/tmp/shots
//   node check-theme.mjs ../raycast.css settings-appearance ./shots
//
// App matrix (M10, decisions 202 and 205):  node check-theme.mjs --url <app url> [--themes dir|a.css,b.css] [--app-screens all|a,b] [--report-dir dir]
//   checks the REAL app instead of the mockups: contrast, clipping (0 and 12 px for --app-inset / --pane-gap themes), layout vs Raycast and
//   hook coverage, for every theme x light/dark x screen of app-screens.mjs. Needs a seeded server: run it through scripts/check-themes-app.sh.
//   Details: see the "App matrix (--url)" comment above runApp().
//
// Setup (once):  cd themes/tools && npm install && npx playwright-core install chromium
// The tool finds playwright-core and Chromium itself (see findPlaywright/findChrome). Overrides:
//   PLAYWRIGHT_CORE=<path to playwright-core module>   CHROME_PATH=<path to a Chrome/Chromium binary>
// The theme is injected in place of the theme link that themes/switch.js writes, so you see base.css + the theme alone.
//
// Contrast: measured on the REAL composited pixels behind each text element (text is hidden, the page is screenshotted,
// the pixels under every glyph box are sampled; the 5th percentile is reported). Stacked layers (gradient over wash over
// blurred glass over a background layer) are therefore measured as the user sees them. Forced-state checks (--states)
// are measured the same way: the state is forced on all sampled elements, text is hidden, the page is screenshotted and the
// pixels behind the glyphs of the sampled elements are sampled (no layer model, so no false positives from unparsed backgrounds).
// The layer-by-layer model (per gradient stop) is kept only for the gradient warning below.
// A gradient with see-through stops and NO background-color on the same element is reported as a warning:
// give the element an opaque background-color next to the gradient.
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { execSync } from 'node:child_process';
import path from 'node:path';
import fs from 'node:fs';
import os from 'node:os';
import util from 'node:util';

const here = path.dirname(fileURLToPath(import.meta.url));
const designs = path.resolve(here, '..', '..');

function findPlaywright() {
  const tries = [];
  if (process.env.PLAYWRIGHT_CORE) tries.push(process.env.PLAYWRIGHT_CORE);
  tries.push('playwright-core', 'playwright');
  try { tries.push(path.join(execSync('npm root -g', { stdio: ['ignore', 'pipe', 'ignore'] }).toString().trim(), 'playwright-core')); } catch {}
  for (const base of [here, process.cwd()]) {
    const req = createRequire(path.join(base, 'x.js'));
    for (const t of tries) { try { const m = req(t); if (m.chromium) return m.chromium; } catch {} }
  }
  console.error('check-theme: playwright-core not found.\n  Fix: cd ' + here + ' && npm install\n  (or set PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core)');
  process.exit(2);
}

function findChrome(chromium) {
  const c = [process.env.CHROME_PATH];
  try { c.push(chromium.executablePath()); } catch {}
  const cache = path.join(os.homedir(), '.cache', 'ms-playwright');
  try {
    for (const d of fs.readdirSync(cache).filter(d => /^chromium-\d+/.test(d)).sort().reverse()) {
      c.push(path.join(cache, d, 'chrome-linux64', 'chrome'), path.join(cache, d, 'chrome-linux', 'chrome'));
    }
  } catch {}
  c.push('/usr/bin/google-chrome', '/usr/bin/chromium', '/usr/bin/chromium-browser',
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe');
  const hit = c.find(p => p && fs.existsSync(p));
  if (!hit) { console.error('check-theme: no Chrome/Chromium found.\n  Fix: cd ' + here + ' && npx playwright-core install chromium\n  (or set CHROME_PATH=/path/to/chrome)'); process.exit(2); }
  return hit;
}

// "--out <file>" and "--out-dir <dir>" (space form) are folded into "--out=<file>" first.
const rawArgs = process.argv.slice(2);
const argv = [];
for (let i = 0; i < rawArgs.length; i++) {
  if (['--out', '--out-dir', '--url', '--themes', '--app-screens', '--report-dir', '--reference', '--shots'].includes(rawArgs[i]) && i + 1 < rawArgs.length) argv.push(rawArgs[i] + '=' + rawArgs[++i]);
  else argv.push(rawArgs[i]);
}
const flags = argv.filter(a => a.startsWith('--'));
const pos = argv.filter(a => !a.startsWith('--'));
const has = f => flags.some(x => x === f || x.startsWith(f + '='));
const flagVal = f => { const x = flags.find(y => y.startsWith(f + '=')); return x ? x.slice(f.length + 1) : undefined; };
const [themeArg, screenArg = 'inbox', outArg] = pos;

// --out <file>: everything printed also goes to the file (written with fs, no shell redirect needed).
const outFile = flagVal('--out') ? path.resolve(flagVal('--out')) : null;
if (outFile) {
  fs.mkdirSync(path.dirname(outFile), { recursive: true });
  fs.writeFileSync(outFile, '');
  for (const k of ['log', 'error']) {
    const orig = console[k].bind(console);
    console[k] = (...a) => { orig(...a); fs.appendFileSync(outFile, util.format(...a) + '\n'); };
  }
}
const fail2 = msg => { console.error(msg); process.exit(2); };
// Elements used for forced states: [selector, how many]. First matches only, to keep the run fast.
const STATE_SAMPLE = [['[data-ui="button"]', 4], ['[data-ui="nav-item"]', 3], ['[data-ui="chip"]', 3], ['[data-ui="tab"]', 2], ['[data-ui="field"]', 2],
  ['[data-ui="palette-item"]', 3], ['[data-prr="inbox.list.row"]', 4], ['[data-prr="inbox.list.cluster"]', 1], ['[data-prr="bulk.clusters.item"]', 2], ['[data-prr="review.files.file"]', 2],
  ['[data-ui="segmented"] [data-ui="segment"], [data-ui="segmented"] > span', 2], ['[data-ui="toggle"]', 2], ['[data-ui="option"]', 2], ['[data-ui="theme-card"]', 2],
  ['[data-ui="dialog"] [data-ui="button"]', 3], ['[data-ui="button"][data-variant="ai"]', 2], ['[data-ui="button"][data-variant="primary"]', 2],
  ['[data-ui="search"]', 1], ['[data-prr="review.findings.item"]', 2]];
const STATES = ['hover', 'active', 'focus', 'focus-visible'];
if (has('--list-states')) { console.log(STATE_SAMPLE.map(([s, n]) => `${n} x ${s}`).join('\n') + '\nstates: ' + STATES.join(', ')); process.exit(0); }
const appMode = has('--url');                          // real app instead of the mockups, see "App matrix" at the top
if (!themeArg && !appMode) { console.error('usage: node check-theme.mjs <theme.css> [screen|a,b|all] [outDir] [--out file] [--out-dir dir] [--states] [--compare[=ref.css]] [--all-fails] [--scrollbars] [--block-fonts]\n   or: node check-theme.mjs --url <app url> [--themes dir|a.css,b.css] [--app-screens all|a,b] [--report-dir dir] (app matrix)'); process.exit(2); }
const chromium = findPlaywright();
const chromePath = findChrome(chromium);
const themeFile = themeArg ? path.resolve(themeArg) : null;
if (themeFile && !fs.existsSync(themeFile)) { console.error('check-theme: theme file not found: ' + themeFile); process.exit(2); }
const themeName = themeFile ? path.basename(themeFile, '.css') : 'app';

const allScreens = fs.readdirSync(designs).filter(f => f.endsWith('.html') && f !== 'index.html' && !f.startsWith('_')).map(f => f.replace(/\.html$/, '')).sort();
const screens = screenArg === 'all' ? allScreens : screenArg.split(',').map(s => s.trim()).filter(Boolean);
const allMode = screens.length > 1;                   // several screens: quiet per-screen output and one summary table
if (!appMode) for (const s of screens) if (!allScreens.includes(s)) fail2('check-theme: no such screen: "' + s + '". Screens: ' + allScreens.join(', ') + ', or "all", or a comma list.');
if (outArg && !/[\\/]/.test(outArg)) fail2('check-theme: 3rd argument "' + outArg + '" is not a directory (no path separator). Did you mistype a screen name? Use --out-dir=<dir> or ./' + outArg);
const outDir = path.resolve(flagVal('--out-dir') || outArg || path.join(designs, 'screenshots', 'themes', themeName));
if (!appMode) fs.mkdirSync(outDir, { recursive: true });

// One browser per scrollbar mode (the "states" screen needs real scrollbars, the others hide them as before).
const browsers = {};
const getBrowser = async (scrollbars) => browsers[scrollbars] ??= await chromium.launch({ executablePath: chromePath, ...(scrollbars ? { ignoreDefaultArgs: ['--hide-scrollbars'] } : {}) });
const plainBrowser = await getBrowser(false);

// Stand-in for themes/switch.js: links the theme under test (through active.css) and defines window.prrTheme like the real file,
// so pages that build UI from it (the theme picker in settings-appearance) render the same cards as in the app.
const SWITCH_STUB = (id) => `(function () {
  var list = (window.PRR_THEMES || []).slice();
  var q = new URLSearchParams(location.search), qt = q.get('theme'), qm = q.get('mode'), cur = ${JSON.stringify(id)}, t = null;
  for (var i = 0; i < list.length; i++) if (list[i].id === qt) t = list[i];
  // ?theme=<id> (theme-card previews): load THAT theme. Without ?theme the theme under test (through active.css) is used.
  if (t) { cur = t.id; document.write('<link rel="stylesheet" id="prr-theme" href="' + t.href + '">'); }
  else document.write('<link rel="stylesheet" id="prr-theme" href="themes/active.css">');
  if (qm === 'light' || qm === 'dark') document.documentElement.setAttribute('data-theme', qm);
  document.documentElement.setAttribute('data-theme-id', cur);
  window.prrTheme = { list: list, current: cur, mode: qm === 'light' || qm === 'dark' ? qm : 'system',
    set: function () {}, setMode: function () {}, setModeFor: function () {}, modeOf: function () { return 'system'; } };
})();`;

// `id` = the theme the picker marks "In use". The compare reference gets the id of the theme under test, so both pages build the same cards.
// `rootVars` = {--token: value} injected into :root (reserved layout slots copied from the theme under test, see LAYOUT_SLOT_TOKENS).
async function openPage(browser, cssFile, scheme, screen, id = path.basename(cssFile, '.css'), rootVars = null) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: scheme });
  const page = await ctx.newPage();
  const url = pathToFileURL(cssFile).href;
  await page.route('**/themes/switch.js', r => r.fulfill({ contentType: 'text/javascript', body: SWITCH_STUB(id) }));
  await page.route('**/themes/active.css', r => r.fulfill({ contentType: 'text/css', body: `@import url("${url}");` }));
  if (has('--block-fonts')) await page.route(/\.(woff2?|ttf|otf)(\?.*)?$|fonts\.(googleapis|gstatic)\.com/, r => r.abort());
  await page.goto(pathToFileURL(path.join(designs, `${screen}.html`)).href, { waitUntil: 'load' });
  if (rootVars && Object.keys(rootVars).length) {
    await page.addStyleTag({ content: ':root{' + Object.entries(rootVars).map(([k, v]) => `${k}:${v} !important`).join(';') + '}' });
  }
  await page.waitForTimeout(400);
  return { ctx, page };
}

// Layout slots a theme may reserve (the reference must reserve the same space, or every box next to the slot "moves").
const LAYOUT_SLOT_TOKENS = ['--topbar-lights-w', '--app-inset', '--pane-gap'];
const slotTokens = async page => {
  const got = await page.evaluate(names => { const cs = getComputedStyle(document.documentElement); return Object.fromEntries(names.map(n => [n, cs.getPropertyValue(n).trim()])); }, LAYOUT_SLOT_TOKENS);
  return Object.fromEntries(Object.entries(got).filter(([, v]) => v));   // an explicit 0px counts as set (it switches the uniform layout on); unset = empty = not copied
};

// Fonts really used (CDP CSS.getPlatformFontsForNode) on a sample of text: body text, a heading, a button, mono code.
async function fontsUsed(ctx, page) {
  const roles = await page.evaluate(() => {
    const hasText = el => [...el.childNodes].some(n => n.nodeType === 3 && n.textContent.trim());
    const vis = el => { const r = el.getBoundingClientRect(); const cs = getComputedStyle(el); return r.width > 0 && r.height > 0 && cs.visibility !== 'hidden'; };
    const pick = sel => [...document.querySelectorAll(sel)].find(e => hasText(e) && vis(e));
    const mono = [...document.querySelectorAll('body *')].find(e => hasText(e) && vis(e) && /mono|consolas|courier/i.test(getComputedStyle(e).fontFamily));
    const found = {
      body: pick('p, li, [data-prr$=".body"], span, div'),
      heading: pick('h1, h2, h3, h4, [role="heading"]'),
      button: pick('button, [data-ui="button"]'),
      mono: pick('code, pre, kbd, samp') || mono,
    };
    const out = [];
    for (const [role, el] of Object.entries(found)) if (el) {
      el.setAttribute('data-fontprobe', role);
      const cs = getComputedStyle(el);
      out.push({ role, w: cs.fontWeight + (cs.fontStyle !== 'normal' ? ' ' + cs.fontStyle : '') });
    }
    return out;
  });
  const cdp = await ctx.newCDPSession(page);
  await cdp.send('DOM.enable'); await cdp.send('CSS.enable');
  const { root } = await cdp.send('DOM.getDocument', { depth: 0 });
  const parts = [];
  for (const { role, w } of roles) {
    const { nodeId } = await cdp.send('DOM.querySelector', { nodeId: root.nodeId, selector: `[data-fontprobe="${role}"]` });
    if (!nodeId) continue;
    const { fonts } = await cdp.send('CSS.getPlatformFontsForNode', { nodeId });
    const fam = fonts.length ? fonts.map(f => f.familyName + (f.isCustomFont ? ' [web]' : '')).join('+') : '?';
    parts.push(`${role}=${fam} (${w})`);
  }
  await page.evaluate(() => document.querySelectorAll('[data-fontprobe]').forEach(e => e.removeAttribute('data-fontprobe')));
  await cdp.detach();
  return parts.join(' ');
}

// Contrast measurement, runs in the page. `scope`: only the subtree of the Nth match of that selector (null = whole body).
const measure = (page, scope) => page.evaluate((scope) => {
  const parse = s => {
    let m = s.match(/rgba?\(([^)]+)\)/);
    if (m) { const p = m[1].split(/[ ,/]+/).filter(Boolean).map(Number); return [p[0], p[1], p[2], p[2 + 1] ?? 1]; }
    m = s.match(/color\(srgb ([^)]+)\)/);
    if (m) { const p = m[1].split(/[ /]+/).filter(Boolean).map(Number); return [p[0] * 255, p[1] * 255, p[2] * 255, p[3] ?? 1]; }
    return null;
  };
  const stopsOf = img => [...img.matchAll(/rgba?\([^)]*\)|color\(srgb [^)]*\)/g)].map(m => parse(m[0])).filter(Boolean);
  const over = (top, bot) => { const a = top[3] + bot[3] * (1 - top[3]); return a === 0 ? [0, 0, 0, 0] : [0, 1, 2].map(i => (top[i] * top[3] + bot[i] * bot[3] * (1 - top[3])) / a).concat(a); };
  const lum = c => { const f = v => { v /= 255; return v <= .03928 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; }; return .2126 * f(c[0]) + .7152 * f(c[1]) + .0722 * f(c[2]); };
  const ratio = (a, b) => { const [l1, l2] = [lum(a), lum(b)].sort((x, y) => y - x); return (l1 + .05) / (l2 + .05); };
  let els;
  if (scope) { const r = document.querySelectorAll(scope.sel)[scope.n]; els = r ? [r, ...r.querySelectorAll('*')] : []; }
  else els = [...document.querySelectorAll('body *')];
  const out = [];
  for (const el of els) {
    if (![...el.childNodes].some(n => n.nodeType === 3 && n.textContent.trim())) continue;
    const cs = getComputedStyle(el);
    if (cs.visibility === 'hidden' || cs.display === 'none') continue;
    let variants = [[0, 0, 0, 0]], gradient = false, seeThrough = false;
    for (let n = el; n && variants.some(v => v[3] < 1); n = n.parentElement) {
      const s = getComputedStyle(n);
      const base = parse(s.backgroundColor) || [0, 0, 0, 0];
      const stops = s.backgroundImage !== 'none' ? stopsOf(s.backgroundImage) : [];
      if (stops.length) { gradient = true; if (n === el && base[3] === 0 && stops.some(st => st[3] < 1)) seeThrough = true; }
      const paints = [base, ...stops.map(st => over(st, base))];
      variants = variants.flatMap(v => paints.map(p => over(v, p)));
    }
    variants = variants.map(v => v[3] < 1 ? over(v, [255, 255, 255, 1]) : v);
    const fgRaw = parse(cs.color) || [0, 0, 0, 1];
    let worst = Infinity, wbg = variants[0];
    for (const bg of variants) { const r = ratio(over(fgRaw, bg), bg); if (r < worst) { worst = r; wbg = bg; } }
    out.push({ hook: el.closest('[data-prr]')?.getAttribute('data-prr') ?? '(no hook)', ratio: worst, fg: fgRaw.slice(0, 3).map(Math.round).join(','), bg: wbg.slice(0, 3).map(Math.round).join(','), gradient, seeThrough, text: el.textContent.trim().slice(0, 24) });
  }
  return out;
}, scope);

const boxes = page => page.evaluate(() => {
  const o = {}; const seen = {};
  for (const el of document.querySelectorAll('[data-prr]')) {
    const k = el.getAttribute('data-prr'); seen[k] = (seen[k] || 0) + 1;
    const r = el.getBoundingClientRect();
    o[k + '#' + seen[k]] = [r.x, r.y, r.width, r.height].map(v => Math.round(v * 10) / 10);
  }
  return o;
});

// REAL-PIXEL contrast. Stacked backgrounds (gradients over washes over blurred glass over an image) cannot be reasoned
// about layer by layer, so: hide all text, take a screenshot, and for every text element sample the pixels that are
// actually behind its glyph boxes. The ratio reported is the 5th percentile over those samples (a lone border pixel
// from a neighbour does not decide the result, a real dark corner of a gradient does).
// `scopes` (optional): [{sel, n}] = only text inside those elements (used for the forced-state pass).
async function measurePixels(page, scopes = null) {
  const items = await page.evaluate((scopes) => {
    const roots = scopes ? scopes.map(s => document.querySelectorAll(s.sel)[s.n]).filter(Boolean) : null;
    const parse = s => { const m = s.match(/rgba?\(([^)]+)\)|color\(srgb ([^)]+)\)/); if (!m) return [0, 0, 0, 1];
      const p = (m[1] || m[2]).split(/[ ,/]+/).filter(Boolean).map(Number); return m[2] ? [p[0] * 255, p[1] * 255, p[2] * 255, p[3] ?? 1] : [p[0], p[1], p[2], p[3] ?? 1]; };
    const out = [];
    // text that an overflow-clipping ancestor hides completely (a scrolled-away row, a cut-off line) is not on screen: its pixels belong to something else
    const moves = c => c.transform !== 'none' || c.filter !== 'none' || c.perspective !== 'none' || /paint|layout|strict|content/.test(c.contain) || /transform|filter/.test(c.willChange);
    const cbOf = el => {
      const cs = getComputedStyle(el);
      if (cs.position === 'fixed') { for (let a = el.parentElement; a; a = a.parentElement) if (moves(getComputedStyle(a))) return a; return null; }
      if (cs.position === 'absolute') { for (let a = el.parentElement; a; a = a.parentElement) { const c = getComputedStyle(a); if (c.position !== 'static' || moves(c)) return a; } return null; }
      return el.parentElement;
    };
    // Text cut at the edge of a clipping or scrolling ancestor: less than 60% of its glyph box visible = not measured (its pixels belong to
    // something else); otherwise only the visible part is sampled. Returns the visible [left, top, right, bottom] or null.
    const visiblePart = (el, b) => {
      let L0 = b.left, T0 = b.top, R0 = b.right, B0 = b.bottom;
      for (let a = el; a && a !== document.body && a !== document.documentElement; a = cbOf(a)) {
        const c = getComputedStyle(a);
        if (c.display === 'inline' || c.display === 'contents' || !(/paint|strict|content/.test(c.contain) || ['overflowX', 'overflowY'].some(k => c[k] !== 'visible'))) continue;
        const r = a.getBoundingClientRect(), L = r.left + a.clientLeft, T = r.top + a.clientTop;
        L0 = Math.max(L0, L); T0 = Math.max(T0, T); R0 = Math.min(R0, L + a.clientWidth); B0 = Math.min(B0, T + a.clientHeight);
      }
      if (R0 <= L0 || B0 <= T0 || (R0 - L0) * (B0 - T0) < 0.6 * b.width * b.height) return null;
      return [L0, T0, R0 - L0, B0 - T0];
    };
    for (const el of document.querySelectorAll('body *')) {
      const cs = getComputedStyle(el);
      if (cs.visibility === 'hidden' || cs.display === 'none') continue;
      if (roots && !roots.some(r => r.contains(el))) continue;
      const rects = [];
      for (const n of el.childNodes) if (n.nodeType === 3 && n.textContent.trim()) {
        const r = document.createRange(); r.selectNodeContents(n);
        for (const b of r.getClientRects()) if (b.width > 1 && b.height > 1 && b.right > 0 && b.bottom > 0 && b.left < innerWidth && b.top < innerHeight) { const v = visiblePart(el, b); if (v) rects.push(v); }
      }
      if (!rects.length) continue;
      let op = 1; for (let n = el; n; n = n.parentElement) op *= parseFloat(getComputedStyle(n).opacity);
      const fg = parse(cs.color); fg[3] *= op;
      out.push({ hook: el.closest('[data-prr]')?.getAttribute('data-prr') ?? '(no hook)', fg, rects, text: el.textContent.trim().slice(0, 24) });
    }
    return out;
  }, scopes);
  const style = await page.addStyleTag({ content: '*,*::before,*::after{color:transparent!important;-webkit-text-fill-color:transparent!important;text-shadow:none!important;caret-color:transparent!important}' });
  const shot = await page.screenshot();
  await style.evaluate(n => n.remove());
  const helper = await page.context().newPage();
  await helper.setContent('<canvas id=c></canvas>');
  const res = await helper.evaluate(async ({ b64, items }) => {
    const img = new Image(); img.src = 'data:image/png;base64,' + b64; await img.decode();
    const c = document.getElementById('c'); c.width = img.width; c.height = img.height;
    const g = c.getContext('2d', { willReadFrequently: true }); g.drawImage(img, 0, 0);
    const lum = v => { v /= 255; return v <= .03928 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; };
    const L = c => .2126 * lum(c[0]) + .7152 * lum(c[1]) + .0722 * lum(c[2]);
    const rows = [];
    for (const it of items) {
      const ratios = []; let worstBg = null, worst = Infinity;
      for (const [x, y, w, h] of it.rects) {
        // glyph boxes include line-height slack above and below the ink: sample the middle band only
        const ix = w * .05, iy = h * .2;
        const x0 = Math.max(0, Math.floor(x + ix)), y0 = Math.max(0, Math.floor(y + iy));
        const w0 = Math.min(img.width - x0, Math.ceil(w - 2 * ix)), h0 = Math.min(img.height - y0, Math.ceil(h - 2 * iy));
        if (w0 < 1 || h0 < 1) continue;
        const d = g.getImageData(x0, y0, w0, h0).data;
        const stepX = Math.max(1, Math.floor(w0 / 24)), stepY = Math.max(1, Math.floor(h0 / 6));
        for (let yy = 0; yy < h0; yy += stepY) for (let xx = 0; xx < w0; xx += stepX) {
          const i = (yy * w0 + xx) * 4, bg = [d[i], d[i + 1], d[i + 2]], a = it.fg[3];
          const fg = [0, 1, 2].map(k => it.fg[k] * a + bg[k] * (1 - a));
          const [l1, l2] = [L(fg), L(bg)].sort((p, q) => q - p); const r = (l1 + .05) / (l2 + .05);
          ratios.push(r); if (r < worst) { worst = r; worstBg = bg; }
        }
      }
      if (!ratios.length) continue;
      ratios.sort((p, q) => p - q);
      rows.push({ hook: it.hook, ratio: ratios[Math.floor(ratios.length * .05)], fg: it.fg.slice(0, 3).map(Math.round).join(','), bg: worstBg.join(','), gradient: false, seeThrough: false, text: it.text });
    }
    return rows;
  }, { b64: shot.toString('base64'), items });
  await helper.close();
  return res;
}

// CLIPPING. Runs in the page (both schemes, every screen). Candidates: every visible text node (its glyph boxes) and every control
// (CLIP_CONTROLS). A candidate FAILS when
//   - an ancestor in its containing-block chain clips (overflow hidden/clip/auto/scroll, or contain: paint) and cuts it by more than 1px, or
//   - it extends past the viewport (1440x900) by more than 1px, or
//   - a text element overflows its own box while its overflow is not visible (the element itself is the clipper).
// Allowed (listed as "info", not counted): the clipper has text-overflow: ellipsis or -webkit-line-clamp (deliberate truncation).
// Ignored: invisible things (display none, visibility hidden, opacity 0, 1px boxes), everything inside [data-ui="scroll"], and VERTICAL clipping by an
// ancestor that really scrolls vertically (overflow-y auto/scroll with content taller than its box). Horizontal clipping is never allowed.
const CLIP_CONTROLS = '[data-ui="button"], [data-ui="chip"], [data-ui="keycap"], [data-ui="tab"], [data-ui="field"], [data-ui="search"], [data-ui="segment"], [data-ui="toggle"], [data-ui="nav-item"], [data-ui="option"], [data-ui="theme-card"], [data-ui="palette-item"]';
const measureClip = page => page.evaluate((CONTROLS) => {
  const VW = innerWidth, VH = innerHeight;
  const clipsOv = v => v === 'hidden' || v === 'clip' || v === 'auto' || v === 'scroll';
  const hookOf = e => e.closest('[data-prr]')?.getAttribute('data-prr') ?? (e.tagName.toLowerCase() + (typeof e.className === 'string' && e.className ? '.' + e.className.split(/\s+/)[0] : ''));
  const moves = c => c.transform !== 'none' || c.filter !== 'none' || c.perspective !== 'none' || /paint|layout|strict|content/.test(c.contain) || /transform|filter/.test(c.willChange);
  const cbOf = el => {                                   // the element that clips it: its containing block (absolute/fixed skip static ancestors)
    const cs = getComputedStyle(el);
    if (cs.position === 'fixed') { for (let a = el.parentElement; a; a = a.parentElement) if (moves(getComputedStyle(a))) return a; return null; }
    if (cs.position === 'absolute') { for (let a = el.parentElement; a; a = a.parentElement) { const c = getComputedStyle(a); if (c.position !== 'static' || moves(c)) return a; } return null; }
    return el.parentElement;
  };
  // also: a box of 1px or less that clips (the usual visually-hidden / sr-only pattern) is not on screen
  const invisible = el => { for (let n = el; n; n = n.parentElement) { const c = getComputedStyle(n); if (c.display === 'none' || c.visibility === 'hidden' || parseFloat(c.opacity) === 0) return true;
    if (c.overflowX !== 'visible' || c.clip !== 'auto') { const r = n.getBoundingClientRect(); if (r.width <= 1 && r.height <= 1) return true; } } return false; };
  const fails = new Map(), info = new Map();
  // rect: {left, top, right, bottom}; startAtSelf: a text element's own overflow clips its own text
  const check = (el, rect, startAtSelf, label, isControl = false) => {
    let worst = null, ell = null, vScroll = false;
    let cur = el;
    for (let a = startAtSelf ? el : cbOf(el); a; cur = a, a = cbOf(a)) {
      if (a === document.body || a === document.documentElement) break;
      const cs = getComputedStyle(a);
      if (cs.display === 'inline' || cs.display === 'contents') continue;
      const paint = /paint|strict|content/.test(cs.contain);
      const ox = paint || clipsOv(cs.overflowX), oy = paint || clipsOv(cs.overflowY);
      if (!ox && !oy) continue;
      const r = a.getBoundingClientRect();
      const L = r.left + a.clientLeft, T = r.top + a.clientTop, R = L + a.clientWidth, B = T + a.clientHeight;
      if (a.clientWidth === 0 && a.clientHeight === 0) continue;
      if ((cs.overflowY === 'auto' || cs.overflowY === 'scroll') && a.scrollHeight > a.clientHeight + 1) vScroll = true;
      // text (not a control) cut vertically at the edge of a scrolling region or a list is normal: content scrolled past the pane edge
      const listy = cs.overflowY === 'auto' || cs.overflowY === 'scroll' || /^(scroll|list)$/.test(a.getAttribute('data-ui') || '');
      const vOk = oy && !vScroll && !(!isControl && listy);
      const px = Math.max(ox ? Math.max(L - rect.left, rect.right - R) : 0, vOk ? Math.max(T - rect.top, rect.bottom - B) : 0);
      if (px <= 1) continue;
      const deliberate = cs.textOverflow === 'ellipsis' || (cs.webkitLineClamp && cs.webkitLineClamp !== 'none');
      const rec = { by: a === el ? '(self)' : hookOf(a), px: Math.round(px) };
      if (deliberate) { if (!ell || px > ell.px) ell = rec; } else if (!worst || px > worst.px) worst = rec;
    }
    if (!worst && !ell && !vScroll) {                     // viewport (not for things inside a vertical scroll region)
      const px = Math.max(-rect.left, rect.right - VW, -rect.top, rect.bottom - VH);
      if (px > 1) worst = { by: '(viewport)', px: Math.round(px) };
    }
    const hook = hookOf(el), text = label.trim().replace(/\s+/g, ' ').slice(0, 24);
    if (worst) { const k = `${hook}  clipped by ${worst.by}  ${worst.px}px  "${text}"`; fails.set(k, 1); }
    else if (ell) { const k = `${hook}  ellipsis (${ell.by})  ${ell.px}px  "${text}"`; info.set(k, 1); }
  };
  const seen = new Set();
  for (const el of document.querySelectorAll('body *')) {
    if (el.closest('[data-ui="scroll"]')) continue;
    if (el.matches(CONTROLS)) {
      const r = el.getBoundingClientRect();
      if (r.width > 1 && r.height > 1 && !invisible(el)) check(el, r, false, el.textContent, true);
    }
    const nodes = [...el.childNodes].filter(n => n.nodeType === 3 && n.textContent.trim());
    if (!nodes.length || seen.has(el) || invisible(el)) continue;
    seen.add(el);
    for (const n of nodes) {
      const rg = document.createRange(); rg.selectNodeContents(n);
      for (const b of rg.getClientRects()) if (b.width > 1 && b.height > 1) check(el, b, true, n.textContent);
    }
  }
  return { fails: [...fails.keys()], info: [...info.keys()] };
}, CLIP_CONTROLS);

// ---- App matrix (--url) ------------------------------------------------------------------------------------------------------------
// Runs the REAL app (built binary + fake forges, see scripts/check-themes-app.sh) under every theme, light and dark, on every screen
// in app-screens.mjs. Checks per theme x mode x screen:
//   contrast  real-pixel text contrast >= 4.5 (measurePixels)
//   clip      text or a control cut off (measureClip). Themes that mention --app-inset or --pane-gap run twice, with both tokens forced
//             to 0px and to 12px (check "clip0" / "clip12"); every other theme runs once ("clip").
//   layout    box of every [data-prr] hook compared with the SAME screen under the reference theme (default raycast.css next to the
//             themes, slot tokens copied like --compare); a move of more than 1px fails. Not run for the reference itself.
//   hooks     an element in <body> without data-prr (theme independent: checked once per screen, under the first theme, light; reported as theme "(app)")
//   setup     the screen could not be reached (hook renamed, flow changed)
// The theme file is served in place of the app's main-frame theme request /themes/<id>.css (theme-card preview frames keep their own).
// Foreign requests (web fonts, avatars) are aborted, so the fallback font renders the same everywhere. Time is fixed (2026-12-09T15:00Z).
//   --url <url>           the app URL with ?t=<token> (first run exchanges it for the session cookie)
//   --themes <dir|a.css,b.css>   default: web/public/themes next to the repo root. A comma list may mix files.
//   --reference <theme.css>      layout reference (default: raycast.css in the themes dir, else the first theme)
//   --app-screens all|a,b        default all (names in app-screens.mjs)
//   --shots <dir>                also save <theme>-<screen>-<mode>.png of every screen reached
//   --report-dir <dir>    writes failures.json, failures.md (one table per theme) and matrix.log there. Default: <tmp>/prr-themes-app
// Exit 1 on any failure.
const failKey = f => [f.theme, f.mode, f.screen, f.check, f.element].join('|');
const hookGaps = page => page.evaluate(() => {
  const out = [];
  const label = el => el.tagName.toLowerCase() + (typeof el.className === 'string' && el.className ? '.' + el.className.trim().split(/\s+/)[0] : '');
  for (const el of document.querySelectorAll('body *')) {
    const t = el.tagName.toLowerCase();
    if (['script', 'style', 'noscript', 'br'].includes(t)) continue;
    if (el.closest('svg') && t !== 'svg') continue;
    if (el.hasAttribute('data-prr')) continue;
    // Radix puts two empty focus-guard spans next to a modal's portal in <body>. Third-party, invisible (0x0, no text), not themeable.
    if (el.hasAttribute('data-radix-focus-guard')) continue;
    out.push(`${label(el)} in ${el.parentElement?.closest('[data-prr]')?.getAttribute('data-prr') ?? '(none)'} "${(el.textContent || '').trim().slice(0, 20)}"`);
  }
  return [...new Set(out)];
});

async function runApp() {
  const t0 = Date.now();
  const repoRoot = path.resolve(designs, '..', '..');
  const { SCREENS, seed, FIXED_NOW } = await import(pathToFileURL(path.join(here, 'app-screens.mjs')).href);
  const reportDir = path.resolve(flagVal('--report-dir') || path.join(os.tmpdir(), 'prr-themes-app'));
  fs.mkdirSync(reportDir, { recursive: true });
  const logFile = path.join(reportDir, 'matrix.log');
  fs.writeFileSync(logFile, '');
  const log = (...a) => { console.log(...a); fs.appendFileSync(logFile, util.format(...a) + '\n'); };

  const themesArg = flagVal('--themes') || path.join(repoRoot, 'web', 'public', 'themes');
  const themes = themesArg.split(',').flatMap(p => fs.statSync(p).isDirectory()
    ? fs.readdirSync(p).filter(f => f.endsWith('.css')).sort().map(f => path.join(p, f)) : [p]).map(f => path.resolve(f));
  const shippedRaycast = path.join(repoRoot, 'web', 'public', 'themes', 'raycast.css');
  const refFile = path.resolve(flagVal('--reference') || themes.find(f => path.basename(f) === 'raycast.css') || (fs.existsSync(shippedRaycast) ? shippedRaycast : themes[0]));
  const want = (flagVal('--app-screens') || 'all');
  const screensToRun = want === 'all' ? SCREENS : want.split(',').map(n => {
    const s = SCREENS.find(x => x.name === n.trim());
    if (!s) fail2('check-theme: no such app screen: "' + n + '". Screens: ' + SCREENS.map(x => x.name).join(', '));
    return s;
  });

  const browser = await getBrowser(false);
  const boot = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const bp = await boot.newPage();
  await bp.goto(flagVal('--url'));
  const base = new URL(bp.url()).origin;
  const state = await boot.storageState();
  await seed(boot.request, base);
  await boot.close();

  const themeCss = new Map();
  const cssOf = f => themeCss.get(f) ?? themeCss.set(f, fs.readFileSync(f, 'utf8')).get(f);
  const open = async (file, scheme) => {
    const ctx = await browser.newContext({ baseURL: base, viewport: { width: 1440, height: 900 }, colorScheme: scheme, storageState: state });
    await ctx.route('**/*', route => {
      const req = route.request(), u = new URL(req.url());
      if (/^(data|blob|about):/.test(u.protocol)) return route.continue();
      if (u.origin !== base) return route.abort();
      if (/^\/themes\/[^/]+\.css$/.test(u.pathname) && req.frame().parentFrame() === null) return route.fulfill({ contentType: 'text/css', body: cssOf(file) });
      return route.continue();
    });
    const page = await ctx.newPage();
    await page.clock.setFixedTime(FIXED_NOW);
    return { ctx, page };
  };
  const refs = {};                                         // scheme -> page under the reference theme
  const refBoxes = new Map();                              // scheme|screen|slots -> boxes

  const failures = [];
  const seen = new Set();
  const add = (theme, mode, screen, check, element, detail = '') => {
    const f = { theme, mode, screen, check, element, detail };
    if (!seen.has(failKey(f))) { seen.add(failKey(f)); failures.push(f); }
  };
  const hooksDone = new Set();
  const setup = async (page, s, theme, mode) => {
    try { await s.run(page); await page.waitForTimeout(350); return true; }
    catch (e) {
      if (/ERR_CONNECTION_REFUSED/.test(e.message)) { console.error('check-theme: the app is gone (connection refused). Aborting, the result would be meaningless.'); process.exit(2); }
      add(theme, mode, s.name, 'setup', s.name, String(e.message).split('\n')[0].slice(0, 160));
      await page.screenshot({ path: path.join(reportDir, `setup-${theme}-${mode}-${s.name}.png`) }).catch(() => {});   // what the page showed instead
      return false;
    }
  };

  const perTheme = [];
  for (const file of themes) {
    const theme = path.basename(file, '.css');
    const tt = Date.now();
    const css = cssOf(file);
    const tokened = /--app-inset|--pane-gap/.test(css);
    for (const mode of ['light', 'dark']) {
      const { ctx, page } = await open(file, mode);
      if (file !== refFile && !refs[mode]) refs[mode] = await open(refFile, mode);
      for (const s of screensToRun) {
        if (!(await setup(page, s, theme, mode))) continue;
        if (flagVal('--shots')) {   // --shots <dir>: a PNG of every screen reached (before/after comparisons)
          fs.mkdirSync(path.resolve(flagVal('--shots')), { recursive: true });
          await page.screenshot({ path: path.join(path.resolve(flagVal('--shots')), `${theme}-${s.name}-${mode}.png`) });
        }
        // An overlay with a scrim darkens everything behind it: measure and compare only what the overlay owns (its hooks start with `<ns>.`).
        const ns = s.overlay ? s.overlay + '.' : null;
        const mine = k => !ns || k.startsWith(ns);
        const rows = (await measurePixels(page, s.overlay ? [{ sel: `[data-prr="${s.overlay}.stage"]`, n: 0 }] : null)).filter(r => r.ratio < 4.5).sort((p, q) => p.ratio - q.ratio);
        for (const r of rows) add(theme, mode, s.name, 'contrast', r.hook, `${r.ratio.toFixed(2)} fg(${r.fg}) bg(${r.bg}) "${r.text}"`);   // worst row of a hook first, the rest dedupe away
        const passes = tokened ? [['clip0', ':root{--app-inset:0px !important;--pane-gap:0px !important}'], ['clip12', ':root{--app-inset:12px !important;--pane-gap:12px !important}']] : [['clip', null]];
        for (const [check, forced] of passes) {
          const tag = forced ? await page.addStyleTag({ content: forced }) : null;
          if (tag) await page.waitForTimeout(150);
          for (const c of (await measureClip(page)).fails) {   // "<hook>  clipped by <by>  <n>px  "<text>"": one failure per hook and clipper
            const m = c.match(/^(.*?)  clipped by (.*?)  (\d+px)  (".*")$/s);
            if (m && mine(m[1])) add(theme, mode, s.name, check, `${m[1]} clipped by ${m[2]}`, `${m[3]} ${m[4]}`);
            else if (!m) add(theme, mode, s.name, check, c);
          }
          if (tag) await tag.evaluate(n => n.remove());
        }
        if (file !== refFile) {
          // The reference reserves exactly the slots of the theme under test. A slot the theme leaves unset is reset to `initial` (unset)
          // on the reference, or Raycast's own --app-inset and --pane-gap would move every box of a theme that has none.
          const set = await slotTokens(page);
          const slots = Object.fromEntries(LAYOUT_SLOT_TOKENS.map(k => [k, set[k] ?? 'initial']));
          const key = `${mode}|${s.name}|${JSON.stringify(slots)}`;
          if (!refBoxes.has(key)) {
            let b = null;
            if (await setup(refs[mode].page, s, '(reference)', mode)) {
              if (Object.keys(slots).length) await refs[mode].page.addStyleTag({ content: ':root{' + Object.entries(slots).map(([k, v]) => `${k}:${v} !important`).join(';') + '}' });
              await refs[mode].page.waitForTimeout(150);
              b = await boxes(refs[mode].page);
            }
            refBoxes.set(key, b);
          }
          const b = refBoxes.get(key), a = await boxes(page);
          if (b) for (const k of Object.keys(a)) {
            const x = a[k], y = b[k]; if (!mine(k) || !y || !x.some((v, i) => Math.abs(v - y[i]) > 1)) continue;
            const kind = Math.abs(x[0] - y[0]) <= 1 && Math.abs(x[1] - y[1]) <= 1 ? 'size-only' : 'moved';
            add(theme, mode, s.name, 'layout', `${k.replace(/#\d+$/, '')} [${kind}]`, `${y.join(',')} -> ${x.join(',')}`);
          }
        }
        if (mode === 'light' && !hooksDone.has(s.name)) {
          hooksDone.add(s.name);
          for (const g of await hookGaps(page)) add('(app)', 'any', s.name, 'hooks', g);
        }
      }
      await ctx.close();
    }
    const n = failures.filter(f => f.theme === theme).length;
    perTheme.push({ theme, seconds: (Date.now() - tt) / 1000, failures: n });
    log(`${theme.padEnd(10)} ${((Date.now() - tt) / 1000).toFixed(1).padStart(6)} s  ${String(n).padStart(4)} failures`);
  }
  for (const r of Object.values(refs)) await r.ctx.close();

  // Reports: JSON for tools, Markdown for the job summary (first 8 rows per theme x mode x screen x check, all in the JSON).
  fs.writeFileSync(path.join(reportDir, 'failures.json'), JSON.stringify(failures, null, 2) + '\n');
  const total = (Date.now() - t0) / 1000;
  const checks = ['contrast', 'clip', 'clip0', 'clip12', 'layout', 'hooks', 'setup'];
  const md = [`## Theme matrix (app): ${failures.length ? failures.length + ' failures' : 'pass'}`, '',
    `${themes.length} themes x light/dark x ${screensToRun.length} screens, ${total.toFixed(0)} s (reference for layout: ${path.basename(refFile)})`, '',
    ['theme', ...checks, 'total', 'seconds'].join(' | ').replace(/^/, '| ').replace(/$/, ' |'), '|' + ' --- |'.repeat(checks.length + 3)];
  for (const t of [...perTheme.map(p => p.theme), '(app)']) {
    const mine = failures.filter(f => f.theme === t);
    if (t === '(app)' && !mine.length) continue;
    md.push(`| ${t} | ${checks.map(c => mine.filter(f => f.check === c).length || '-').join(' | ')} | ${mine.length} | ${perTheme.find(p => p.theme === t)?.seconds.toFixed(0) ?? '-'} |`);
  }
  const groups = new Map();
  for (const f of failures) { const k = `${f.theme} / ${f.mode} / ${f.screen} / ${f.check}`; (groups.get(k) ?? groups.set(k, []).get(k)).push(f); }
  if (groups.size) md.push('', '### Failures (theme / mode / screen / check: element)', '');
  for (const [k, list] of groups) {
    md.push(`- **${k}** (${list.length})`);
    for (const f of list.slice(0, 8)) md.push(`  - ${f.element}${f.detail ? '  ' + f.detail : ''}`);
    if (list.length > 8) md.push(`  - ... ${list.length - 8} more in failures.json`);
  }
  fs.writeFileSync(path.join(reportDir, 'failures.md'), md.join('\n') + '\n');
  log(`\nAPP MATRIX ${themes.length} themes x 2 modes x ${screensToRun.length} screens: ${failures.length} failures in ${total.toFixed(1)} s -> ${failures.length ? 'FAIL' : 'PASS'}  (${reportDir})`);
  for (const b of Object.values(browsers)) await b.close();
  process.exit(failures.length ? 1 : 0);
}
if (appMode) await runApp();

const summary = [];
let anyFail = false;
let fontsDone = false;                                   // fonts are reported once per run (= once per theme)
const fmt = v => v === null || v === undefined ? '-' : v.toFixed(2);

async function runScreen(screen) {
  const say = allMode ? () => {} : console.log;       // headline lines; failing rows are always printed
  const browser = await getBrowser(has('--scrollbars') || screen === 'states');
  const res = { contrast: [], states: [], layout: [], worst: [], clip: [] };
  const pngs = {};
  for (const scheme of ['light', 'dark']) {
    const { ctx, page } = await openPage(browser, themeFile, scheme, screen);
    const png = path.join(outDir, `${themeName}-${screen}-${scheme}.png`);
    await page.screenshot({ path: png });
    pngs[scheme] = png;

    const layered = await measure(page, null);     // layer-by-layer model: only used for the gradient warning below
    const rows = await measurePixels(page);         // real composited pixels behind the text: this decides pass or fail
    const bad = new Map();
    for (const r of rows) if (r.ratio < 4.5) bad.set(`${r.hook}|${r.fg}|${r.bg}`, r);
    const worstRatio = rows.length ? Math.min(...rows.map(r => r.ratio)) : null;
    res.worst.push(worstRatio);
    say(`${scheme}: ${rows.length} text elements, worst ratio ${worstRatio === null ? '-' : worstRatio.toFixed(2)}, ${bad.size} below 4.5  -> ${png}`);
    if (!fontsDone) { fontsDone = true; console.log('fonts used: ' + (await fontsUsed(ctx, page)) + (has('--block-fonts') ? '   (web fonts blocked)' : '')); }
    if (allMode && bad.size) console.log(`${screen} ${scheme}: ${bad.size} contrast below 4.5`);
    for (const r of bad.values()) console.log(`   ${r.ratio.toFixed(2)}  ${r.hook}  fg(${r.fg}) worst-bg(${r.bg})${r.gradient ? ' [gradient: worst stop]' : ''}  "${r.text}"`);
    res.contrast.push(bad.size);
    if (!has('--no-clip')) {
      const cl = await measureClip(page);
      say(`${scheme} clipping: ${cl.fails.length}` + (cl.info.length ? ` (+${cl.info.length} deliberate ellipsis, info)` : ''));
      if (allMode && cl.fails.length) console.log(`${screen} ${scheme}: ${cl.fails.length} clipping`);
      for (const r of cl.fails) console.log('   clip  ' + r);
      for (const r of cl.info) console.log('   info  ' + r);
      res.clip.push(cl.fails.length);
    }
    const warn = new Set(layered.filter(r => r.seeThrough).map(r => r.hook));
    for (const h of warn) console.log(`   WARN ${h}: gradient with see-through stops and no background-color. Add an opaque background-color next to the gradient.`);

    if (has('--states')) {
      const cdp = await ctx.newCDPSession(page);
      await cdp.send('DOM.enable'); await cdp.send('CSS.enable');
      const stateBad = new Map(); let checked = 0;
      for (const state of STATES) {
        // find every sampled element once, force the state on all of them at once, measure each, screenshot, clear
        const { root } = await cdp.send('DOM.getDocument', { depth: 0 });
        const targets = [];
        for (const [sel, count] of STATE_SAMPLE) {
          const { nodeIds } = await cdp.send('DOM.querySelectorAll', { nodeId: root.nodeId, selector: sel });
          nodeIds.slice(0, count).forEach((nodeId, i) => { if (nodeId) targets.push({ sel, i, nodeId }); });
        }
        for (const t of targets) await cdp.send('CSS.forcePseudoState', { nodeId: t.nodeId, forcedPseudoClasses: [state] });
        // REAL pixels on the page with the state forced (text hidden, screenshot, sample behind glyph boxes), text inside the sampled elements only
        const m = await measurePixels(page, targets.map(t => ({ sel: t.sel, n: t.i })));
        checked += m.length;
        for (const r of m) if (r.ratio < 4.5) stateBad.set(`${state}|${r.hook}|${r.fg}|${r.bg}`, { ...r, state });
        await page.screenshot({ path: path.join(outDir, `${themeName}-${screen}-${state}-${scheme}.png`) });
        for (const t of targets) await cdp.send('CSS.forcePseudoState', { nodeId: t.nodeId, forcedPseudoClasses: [] });
      }
      say(`${scheme} forced states (${STATES.join(', ')}): ${checked} measurements, ${stateBad.size} below 4.5`);
      if (allMode && stateBad.size) console.log(`${screen} ${scheme}: ${stateBad.size} forced-state contrast below 4.5`);
      for (const r of stateBad.values()) console.log(`   ${r.ratio.toFixed(2)}  [${r.state}] ${r.hook}  fg(${r.fg}) worst-bg(${r.bg})  "${r.text}"`);
      res.states.push(stateBad.size);
    }

    if (has('--compare')) {
      const ref = path.resolve(flagVal('--compare') || path.join(designs, 'themes', 'archive', 'liquid-glass.css'));
      const a = await boxes(page);
      const slots = await slotTokens(page);
      if (Object.keys(slots).length) console.log(`   reserved slots copied to reference (${scheme}): ` + Object.entries(slots).map(([k, v]) => `${k}: ${v}`).join(', '));
      const { ctx: c2, page: p2 } = await openPage(browser, ref, scheme, screen, themeName, slots);
      const b = await boxes(p2);
      await c2.close();
      const rowsMoved = new Map();
      for (const k of Object.keys(a)) {
        const x = a[k], y = b[k]; if (!y) continue;
        if (!x.some((v, i) => Math.abs(v - y[i]) > 1)) continue;
        const kind = Math.abs(x[0] - y[0]) <= 1 && Math.abs(x[1] - y[1]) <= 1 ? 'size-only' : 'moved';
        const line = `[${kind}] ${k.replace(/#\d+$/, '')}  ${y.join(',')} -> ${x.join(',')}`;
        if (!rowsMoved.has(line)) rowsMoved.set(line, kind);
      }
      const uniq = [...rowsMoved.keys()];
      const nSize = [...rowsMoved.values()].filter(v => v === 'size-only').length, nMoved = uniq.length - nSize;
      say(`${scheme} layout vs ${path.basename(ref)} (reference): ${uniq.length} hooks with a box that differs by more than 1px (size-only ${nSize}, moved ${nMoved})`);
      if (allMode && uniq.length) console.log(`${screen} ${scheme}: ${uniq.length} layout moves vs ${path.basename(ref)} (size-only ${nSize}, moved ${nMoved})`);
      const shown = has('--all-fails') ? uniq : uniq.slice(0, 20);
      for (const m of shown) console.log('   ' + m);
      if (uniq.length > shown.length) console.log(`   ... and ${uniq.length - shown.length} more (use --all-fails)`);
      if (nSize) console.log('   hint: size-only moves usually come from font-weight, letter-spacing or a font that is not installed');
      res.layout.push(uniq.length);
    }
    await ctx.close();
  }

  // side-by-side: light left, dark right
  const b64 = f => 'data:image/png;base64,' + fs.readFileSync(f).toString('base64');
  const sbs = path.join(outDir, `${themeName}-${screen}.png`);
  const sp = await (await plainBrowser.newContext({ viewport: { width: 2880, height: 940 } })).newPage();
  await sp.setContent(`<body style="margin:0;background:#888;font:600 16px system-ui;color:#fff"><div style="display:flex;gap:0">
    <div><div style="height:40px;line-height:40px;padding-left:12px">${themeName} - light</div><img src="${b64(pngs.light)}" width="1440" height="900"></div>
    <div><div style="height:40px;line-height:40px;padding-left:12px">${themeName} - dark</div><img src="${b64(pngs.dark)}" width="1440" height="900"></div></div></body>`);
  await sp.screenshot({ path: sbs, clip: { x: 0, y: 0, width: 2880, height: 940 } });
  await sp.context().close();
  say('side-by-side (light left, dark right): ' + sbs);

  const sum = a => a.reduce((p, q) => p + q, 0);
  const fail = sum(res.contrast) + sum(res.states) + sum(res.layout) + sum(res.clip) > 0;
  if (fail) anyFail = true;
  const pair = a => a.length ? a.join('/') : '-';
  summary.push({ screen, res, fail });
  if (!allMode) console.log(`RESULT ${themeName} ${screen}: contrast ${pair(res.contrast)}, states ${pair(res.states)}, layout ${pair(res.layout)}, clip ${pair(res.clip)}, worst ${fmt(res.worst[0])}/${fmt(res.worst[1])} -> ${fail ? 'FAIL' : 'PASS'}`);
}

for (const s of screens) {
  if (allMode) console.log(`\n== ${s} ==`);
  await runScreen(s);
}

if (allMode) {
  const w = Math.max(...summary.map(r => r.screen.length), 6);
  const cell = a => a === undefined ? '-' : String(a);
  console.log(`\nSUMMARY ${themeName}`);
  console.log('screen'.padEnd(w) + '  light contrast  dark contrast  worst L  worst D  state fails  layout moves  clip');
  let overall = null;
  for (const { screen, res, fail } of summary) {
    const st = res.states.length ? String(res.states[0] + res.states[1]) : '-';
    const ly = res.layout.length ? String(res.layout[0] + res.layout[1]) : '-';
    const cp = res.clip.length ? String(res.clip[0] + res.clip[1]) : '-';
    for (const [i, v] of res.worst.entries()) if (v !== null && (overall === null || v < overall.v)) overall = { v, screen, scheme: i ? 'dark' : 'light' };
    console.log(screen.padEnd(w) + '  ' + cell(res.contrast[0]).padStart(14) + '  ' + cell(res.contrast[1]).padStart(13) + '  ' + fmt(res.worst[0]).padStart(7) + '  ' + fmt(res.worst[1]).padStart(7) + '  ' + st.padStart(11) + '  ' + ly.padStart(12) + '  ' + cp.padStart(4) + (fail ? '  FAIL' : '  ok'));
  }
  const worstTxt = overall ? ` (worst contrast ${overall.v.toFixed(2)} on ${overall.screen} ${overall.scheme})` : '';
  console.log(`\nRESULT ${themeName} ${screenArg}: ${anyFail ? 'FAIL' : 'PASS'}${worstTxt}`);
}
for (const b of Object.values(browsers)) await b.close();
process.exit(anyFail ? 1 : 0);
