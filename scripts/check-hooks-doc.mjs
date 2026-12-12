#!/usr/bin/env node
// Guide vs app (M10, WP8): docs/designs/theming/hooks.md must name every hook area the app renders, and only those.
//
//   node scripts/check-hooks-doc.mjs [--list]
//
// The app's hooks come from the same scan as `prr theme check` (crates/cli/build.rs): every string literal in
// web/src/**/*.ts(x) made only of hook characters (a-z 0-9 . - and `${...}` holes) with a dot is a hook or a hook template.
// An AREA is the first two segments of a hook (`review.tasks`, `settings.data`, `app.banners`). A hook whose first
// segment is a run-time part is skipped (it is a fragment joined with a prefix). The check:
//   1. missing   an app area that hooks.md never writes as `area` or `area.something` in backticks
//   2. unknown   an area hooks.md writes in backticks that no app source and no mockup under docs/designs/*.html uses
// Exit 1 on either. `--list` prints the app's areas and exits 0.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const docFile = path.join(root, 'docs/designs/theming/hooks.md');
const mockDir = path.join(root, 'docs/designs');

function walk(dir, out) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) { if (e.name !== 'node_modules' && e.name !== 'e2e') walk(p, out); }
    else if (/\.tsx?$/.test(e.name) && !e.name.includes('.test.') && !e.name.includes('.spec.')) out.push(p);
  }
}

// Port of crates/cli/build.rs `scan` and `pattern`.
function scan(text, out) {
  let flat = '';
  for (let i = 0; i < text.length;) {
    if (text[i] === '$' && text[i + 1] === '{') {
      let depth = 0, j = i + 1;
      for (; j < text.length; j++) {
        if (text[j] === '{') depth++;
        else if (text[j] === '}' && --depth === 0) break;
      }
      flat += '*';
      i = j + 1;
    } else flat += text[i++];
  }
  const isHook = c => /[a-z0-9.\-*]/.test(c);
  for (let i = 0; i < flat.length;) {
    if (!'"\'`'.includes(flat[i])) { i++; continue; }
    let j = i + 1;
    while (j < flat.length && isHook(flat[j])) j++;
    if (j < flat.length && flat[j] === flat[i] && j > i + 1) {
      const run = flat.slice(i + 1, j);
      if (run.includes('.') && /^[a-z*.]/.test(run) && (run.match(/[a-z]/g) || []).length >= 2) out.add(run);
      i = j + 1;
    } else i++;
  }
}

const files = [];
walk(path.join(root, 'web/src'), files);
const hooks = new Set();
for (const f of files) scan(fs.readFileSync(f, 'utf8'), hooks);

// First segments of dotted string literals that are not hooks: TextMate scopes of the syntax theme, test names, domain names.
// Shortcut ids look like hooks (`inbox.section.1`, `review.tab.2`): they are not.
const NOT_HOOK_AREAS = new Set(['inbox.section', 'review.tab']);
const NOT_HOOK_ROOTS =new Set(['constant', 'entity', 'keyword', 'punctuation', 'string', 'storage', 'support', 'variable', 'markup', 'meta', 'comment', 'foo', 'test', 'github', 'bitbucket']);
const areaOf = h => {
  const s = h.split('.');
  // 3+ segments: command ids (`inbox.approve`), tokenizer scopes and file names have two and are not hooks
  if (s.length < 3 || !s[0] || s[0].includes('*') || !s[1] || s[1].includes('*')) return null;
  if (NOT_HOOK_ROOTS.has(s[0]) || NOT_HOOK_AREAS.has(s[0] + '.' + s[1])) return null;
  return s[0] + '.' + s[1];
};
const appAreas = new Set([...hooks].map(areaOf).filter(Boolean));
if (process.argv.includes('--list')) { console.log([...appAreas].sort().join('\n')); process.exit(0); }

// Areas the mockups use count as known too: hooks.md also documents the shared kit (`app.body`, `states.*`).
const mockAreas = new Set();
for (const f of fs.readdirSync(mockDir).filter(n => n.endsWith('.html'))) {
  for (const m of fs.readFileSync(path.join(mockDir, f), 'utf8').matchAll(/data-prr="([a-z0-9.\-]+)"/g)) { const a = areaOf(m[1]); if (a) mockAreas.add(a); }
}

const doc = fs.readFileSync(docFile, 'utf8');
const docAreas = new Set();
for (const m of doc.matchAll(/`([^`\n]+)`/g)) {
  for (const t of m[1].matchAll(/(?<![a-z0-9.\-])([a-z][a-z0-9-]*)\.([a-z][a-z0-9-]*)(?![a-z0-9\-])/g)) docAreas.add(t[1] + '.' + t[2]);
}

// `palette.*` in the guide covers every area under that first segment
const docRoots = new Set([...doc.matchAll(/`([a-z][a-z0-9-]*)\.\*`/g)].map(m => m[1]));
const missing = [...appAreas].filter(a => !docAreas.has(a) && !docRoots.has(a.split('.')[0])).sort();
let failed = false;
if (missing.length) {
  failed = true;
  console.error(`hooks.md is missing ${missing.length} hook area(s) the app renders:`);
  for (const a of missing) console.error('  ' + a);
}
// A documented first segment must be a real screen or family: check "unknown" for areas whose first segment the app uses,
// so file names (`prr.css`, `check-theme.mjs`) and tokens never count.
const firstSegs = new Set([...appAreas, ...mockAreas].map(a => a.split('.')[0]));
// a hook template (`bulk-*.stage`, `*` = run-time part) is a regex; a documented area is known when some hook starts with it
const appHooks = [...hooks].map(h => new RegExp('^' + h.replace(/[.]/g, '\\.').replace(/\*/g, '[a-z0-9.-]*') + '$'));
const inApp = a => appAreas.has(a) || [...hooks].some(h => h.startsWith(a + '.')) || appHooks.some(re => re.test(a));
const unknown = [...docAreas]
  .filter(a => !/\.(html|css|mjs|js|md|ts|tsx|json)$/.test(a))   // file names
  .filter(a => firstSegs.has(a.split('.')[0]) && !inApp(a) && !mockAreas.has(a)).sort();
if (unknown.length) {
  failed = true;
  console.error(`hooks.md names ${unknown.length} hook area(s) that neither the app nor a mockup renders:`);
  for (const a of unknown) console.error('  ' + a);
}
if (failed) { console.error('Fix docs/designs/theming/hooks.md (the app is the truth: `node scripts/check-hooks-doc.mjs --list`).'); process.exit(1); }
console.log(`hooks.md matches the app: ${appAreas.size} hook areas, ${hooks.size} hook patterns`);
