#!/usr/bin/env node
// Theme asset check (decision 205): themes ship no vendor logos, fonts or images.
//
//   node check-theme-assets.mjs <theme.css>... [--json <file>]
//
// Fails (exit 1, one line per finding "<file>:<line> <rule>: <detail>") on:
//   font-face      any @font-face (a theme must use the fonts the system has)
//   import         any @import (no remote or bundled CSS, fonts or images through it)
//   url-external   url(...) that is not an inline data:image/svg+xml (file, http(s), relative path, data: raster or font)
//   url-large      an inline SVG data URL longer than MAX_DATA_URL characters (a texture or dither pattern is small; a logo is not)
//   svg-embedded   an inline SVG that embeds a raster (<image>) or text (<text>, a wordmark)
// Inline SVG data URLs up to MAX_DATA_URL are allowed: grain, dither and gradient patterns (arc, raycast, win95).
// A fragment-only url(#id) / url(%23id) is a reference to an inline filter and is allowed.
import fs from 'node:fs';
import path from 'node:path';

const MAX_DATA_URL = 2000;
const args = process.argv.slice(2);
const jsonAt = args.indexOf('--json');
const jsonFile = jsonAt >= 0 ? args.splice(jsonAt, 2)[1] : null;
if (!args.length) { console.error('usage: node check-theme-assets.mjs <theme.css>... [--json file]'); process.exit(2); }

const findings = [];
for (const file of args) {
  if (!fs.existsSync(file)) { console.error('check-theme-assets: not found: ' + file); process.exit(2); }
  const css = fs.readFileSync(file, 'utf8').replace(/\/\*[\s\S]*?\*\//g, m => m.replace(/[^\n]/g, ' ')); // comments out, line numbers kept
  const theme = path.basename(file, '.css');
  const lineOf = at => css.slice(0, at).split('\n').length;
  const add = (at, rule, detail) => findings.push({ theme, file, line: lineOf(at), rule, detail });
  for (const m of css.matchAll(/@font-face\b/gi)) add(m.index, 'font-face', '@font-face: themes ship no fonts');
  for (const m of css.matchAll(/@import\b[^;]*/gi)) add(m.index, 'import', m[0].trim().slice(0, 80));
  for (const m of css.matchAll(/url\(\s*("([^"]*)"|'([^']*)'|([^)]*))\s*\)/gi)) {
    const u = (m[2] ?? m[3] ?? m[4] ?? '').trim();
    if (/^(#|%23)/.test(u)) continue;
    const svg = /^data:image\/svg\+xml/i.test(u);
    if (!svg) { add(m.index, 'url-external', 'url(' + u.slice(0, 60) + (u.length > 60 ? '...' : '') + ')'); continue; }
    if (u.length > MAX_DATA_URL) add(m.index, 'url-large', `inline SVG of ${u.length} characters (max ${MAX_DATA_URL})`);
    let body = u;
    try { body = decodeURIComponent(u); } catch {}
    if (/<\s*(image|text|foreignObject)\b/i.test(body)) add(m.index, 'svg-embedded', 'inline SVG embeds <image>, <text> or <foreignObject>');
  }
}

for (const f of findings) console.log(`${f.file}:${f.line} ${f.rule}: ${f.detail}`);
console.log(`asset check: ${args.length} themes, ${findings.length} findings -> ${findings.length ? 'FAIL' : 'PASS'}`);
if (jsonFile) fs.writeFileSync(jsonFile, JSON.stringify(findings, null, 2) + '\n');
process.exit(findings.length ? 1 : 0);
