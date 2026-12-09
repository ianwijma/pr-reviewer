/**
 * Theme bridge (spec 6.3). `@pierre/diffs` renders its rows inside a shadow root, so the light-DOM
 * theme selectors (`[data-prr$="diff.line"][data-kind="add"]`, ...) cannot reach them. Custom
 * properties do inherit, so:
 *   1. BASE_SHEET maps the library's row and gutter attributes onto the tokens `theme/base.css` uses
 *      for the diff hooks (`--diff-add`, `--gutter`, `--ok`, ...), with the mockup metrics.
 *   2. translateThemeCss rewrites the rules of the active theme stylesheet whose selectors use the
 *      diff vocabulary into the library's attributes. Rules it cannot translate are dropped.
 * The result is passed as the `unsafeCSS` option (injected into the shadow root, last layer).
 */
import { useEffect, useState } from "react";

export const BASE_SHEET = `
:host {
  color-scheme: inherit;
  --diffs-font-family: var(--mono, ui-monospace, monospace);
  --diffs-header-font-family: var(--font, system-ui, sans-serif);
  --diffs-font-size: 12px;
  --diffs-line-height: 1.55;
  --diffs-bg: var(--surface, Canvas);
  --diffs-fg: var(--text, CanvasText);
  --diffs-fg-number: var(--gutter-text, var(--text-3, GrayText));
  --diffs-addition-color-override: var(--ok, green);
  --diffs-deletion-color-override: var(--bad, red);
  --diffs-bg-separator-override: var(--diff-hunk, var(--surface-2, transparent));
  color: var(--text, CanvasText);
}
/* The library pads the code block by its 8px block gap on top: blank space above the first row. */
[data-code] { padding-top: 0; }
[data-gutter], [data-gutter-buffer] { background-color: var(--gutter, var(--surface-2, transparent)); }
[data-column-number] {
  background-color: var(--gutter, var(--surface-2, transparent));
  color: var(--gutter-text, var(--text-3, GrayText));
  padding-inline-end: 8px;
}
[data-line] { color: var(--text, CanvasText); }
[data-line][data-line-type="change-addition"], [data-no-newline][data-line-type="change-addition"] { background-color: var(--diff-add); }
[data-line][data-line-type="change-deletion"], [data-no-newline][data-line-type="change-deletion"] { background-color: var(--diff-del); }
[data-column-number][data-line-type="change-addition"] {
  background-color: var(--gutter-add, var(--diff-add));
  color: var(--gutter-text-on-tint, var(--gutter-text, var(--text-3, GrayText)));
}
[data-column-number][data-line-type="change-deletion"] {
  background-color: var(--gutter-del, var(--diff-del));
  color: var(--gutter-text-on-tint, var(--gutter-text, var(--text-3, GrayText)));
}
[data-line-type="change-addition"] [data-diff-span] { background-color: var(--diff-add-strong, var(--diff-add)); color: inherit; }
[data-line-type="change-deletion"] [data-diff-span] { background-color: var(--diff-del-strong, var(--diff-del)); color: inherit; }
[data-diff-span] { border-radius: 4px; padding: 0 1px; }
[data-separator] { background-color: var(--diff-hunk, var(--surface-2)); color: var(--text-2, inherit); }
[data-separator-wrapper], [data-separator-content] {
  background-color: var(--diff-hunk, var(--surface-2, transparent));
  color: var(--text-2, var(--gutter-text, inherit));
  border-block: 1px solid var(--border, transparent);
}
[data-expand-button] { color: var(--text-2, inherit); background-color: var(--diff-hunk, var(--surface-2, transparent)); }
[data-expand-button]:hover, [data-separator-content]:hover { color: var(--accent, var(--text, inherit)); background-color: var(--accent-bg, var(--surface-2, transparent)); }
[data-separator-error] [data-separator-content] { color: var(--bad, red); }
[data-selected-line][data-line]:not([data-line-type="change-addition"]):not([data-line-type="change-deletion"]) {
  background-color: var(--diff-sel, color-mix(in srgb, var(--accent) 17%, var(--surface)));
  box-shadow: inset 3px 0 0 var(--diff-sel-bar, var(--accent));
}
[data-selected-line][data-line][data-line-type="change-addition"], [data-selected-line][data-line][data-line-type="change-deletion"] {
  background-image: linear-gradient(var(--diff-sel-layer, color-mix(in srgb, var(--accent) 6%, transparent)), var(--diff-sel-layer, color-mix(in srgb, var(--accent) 6%, transparent)));
  box-shadow: inset 3px 0 0 var(--diff-sel-bar, var(--accent));
}
[data-selected-line][data-column-number]:not([data-line-type="change-addition"]):not([data-line-type="change-deletion"]) { background-color: transparent; }
[data-diffs-header] {
  background-color: var(--surface-2, transparent);
  color: var(--text, inherit);
  border-bottom: 1px solid var(--border, transparent);
}
`;

// ---------------------------------------------------------------------------------------------
// Selector translator
// ---------------------------------------------------------------------------------------------

type Role = "diff" | "row" | "old" | "new" | "gutter" | "sign" | "code" | "mark" | "syn";
type Kind = "add" | "del" | "hunk" | "context";

interface Part {
  role?: Role;
  kinds: Kind[];
  notKinds: Kind[];
  flagged: boolean;
  syn?: string;
  pseudo: string;
  ok: boolean;
}

export interface Translated {
  selector: string;
  /** Keep only `color` declarations (the `+` / `-` sign is a `::before`). */
  colorOnly?: boolean;
  /** Token colours are inline styles: `color` needs `!important` to win. */
  important?: boolean;
}

/** A selector is part of the diff vocabulary when it names one of these hooks. */
export const DIFF_VOCAB =
  /diff\.line|diff\.mark|diff\.token|diff-mark|data-ui="gutter"|data-ui="syn"|data-syn|data-prr\$="diff"|data-prr\$="(?:old-number|new-number|sign)"/;

const LINE_TYPE: Record<Exclude<Kind, "hunk">, string[]> = {
  add: ["change-addition"],
  del: ["change-deletion"],
  context: ["context", "context-expanded"],
};

const SYN_VAR: Record<string, string> = {
  keyword: "--syn-kw",
  string: "--syn-str",
  function: "--syn-fn",
  comment: "--syn-cm",
};

function splitTop(s: string, isSep: (ch: string) => boolean): string[] {
  const out: string[] = [];
  let depth = 0;
  let cur = "";
  for (const ch of s) {
    if (ch === "(" || ch === "[") depth++;
    if (ch === ")" || ch === "]") depth--;
    if (depth === 0 && isSep(ch)) {
      if (cur.trim()) out.push(cur.trim());
      cur = "";
    } else cur += ch;
  }
  if (cur.trim()) out.push(cur.trim());
  return out;
}

/** Split a compound selector into its simple selectors: `[attr]`, `:pseudo(...)`, `::pseudo`, other. */
function pieces(compound: string): string[] {
  const out: string[] = [];
  let i = 0;
  while (i < compound.length) {
    const start = i;
    const ch = compound[i];
    if (ch === "[") {
      let depth = 0;
      while (i < compound.length) {
        if (compound[i] === "[") depth++;
        if (compound[i] === "]" && --depth === 0) {
          i++;
          break;
        }
        i++;
      }
    } else if (ch === ":") {
      i++;
      if (compound[i] === ":") i++;
      while (i < compound.length && /[\w-]/.test(compound[i] ?? "")) i++;
      if (compound[i] === "(") {
        let depth = 0;
        while (i < compound.length) {
          if (compound[i] === "(") depth++;
          if (compound[i] === ")" && --depth === 0) {
            i++;
            break;
          }
          i++;
        }
      }
    } else {
      i++;
      while (i < compound.length && !"[:".includes(compound[i] ?? "")) i++;
    }
    out.push(compound.slice(start, i));
  }
  return out;
}

const ATTR = /^\[\s*([\w-]+)\s*(?:(\$=|=)\s*"?([^"\]]*)"?\s*)?\]$/;

const PRR_ROLE: Record<string, Role> = {
  diff: "diff",
  "diff.line": "row",
  "diff.line.old-number": "old",
  "old-number": "old",
  "diff.line.new-number": "new",
  "new-number": "new",
  "diff.line.sign": "sign",
  sign: "sign",
  "diff.line.code": "code",
  "diff.mark": "mark",
  "diff.token": "syn",
};

function emptyPart(): Part {
  return { kinds: [], notKinds: [], flagged: false, pseudo: "", ok: true };
}

/** One compound selector to its alternatives (`:where(a, b)` and `:is(a, b)` expand). */
function parseCompound(ps: string[]): Part[] {
  const listAt = ps.findIndex((p) => /^:(?:where|is)\(/.test(p));
  if (listAt >= 0) {
    const p = ps[listAt] ?? "";
    const inner = p.slice(p.indexOf("(") + 1, -1);
    const rest = ps.filter((_, i) => i !== listAt);
    return splitTop(inner, (c) => c === ",").flatMap((item) => parseCompound([...pieces(item), ...rest]));
  }
  const part = emptyPart();
  for (const p of ps) {
    if (p.startsWith(":not(")) {
      for (const q of pieces(p.slice(5, -1))) {
        const m = ATTR.exec(q);
        if (m?.[1] === "data-kind" && m[3] && m[3] in { add: 1, del: 1, hunk: 1, context: 1 }) part.notKinds.push(m[3] as Kind);
        else part.ok = false;
      }
    } else if (p.startsWith(":")) {
      part.pseudo += p;
    } else if (p.startsWith("[")) {
      const m = ATTR.exec(p);
      if (!m) {
        part.ok = false;
        continue;
      }
      const [, name, op, value] = m;
      if (name === "data-prr" && op === "$=") {
        const role = PRR_ROLE[value ?? ""];
        if (role && !part.role) part.role = role;
        else part.ok = false;
      } else if (name === "data-ui") {
        const role = ({ gutter: "gutter", "diff-mark": "mark", syn: "syn" } as Record<string, Role>)[value ?? ""];
        if (role && !part.role) part.role = role;
        else part.ok = false;
      } else if (name === "data-kind" && value && ["add", "del", "hunk", "context"].includes(value)) {
        part.kinds.push(value as Kind);
      } else if (name === "data-syn" && value) {
        part.syn = value;
      } else if ((name === "data-current" || name === "data-selected") && op === undefined) {
        part.flagged = true;
      } else part.ok = false;
    } else if (p === "*" || p === "") {
      // nothing
    } else part.ok = false;
  }
  return [part];
}

function lineTypeSelector(kinds: Kind[], notKinds: Kind[]): string {
  let out = "";
  const wanted = kinds.filter((k) => k !== "hunk");
  if (wanted.length) {
    const sels = wanted.flatMap((k) => LINE_TYPE[k as Exclude<Kind, "hunk">]).map((t) => `[data-line-type="${t}"]`);
    out += sels.length === 1 ? (sels[0] ?? "") : `:is(${sels.join(",")})`;
  }
  for (const k of notKinds) {
    if (k === "hunk") continue;
    for (const t of LINE_TYPE[k]) out += `:not([data-line-type="${t}"])`;
  }
  return out;
}

const flagSelector = (flagged: boolean) => (flagged ? "[data-selected-line]" : "");

const hasHunk = (p: Part) => p.kinds.includes("hunk");

function single(p: Part): Translated[] | null {
  const lt = lineTypeSelector(p.kinds, p.notKinds);
  const flag = flagSelector(p.flagged);
  switch (p.role) {
    case "diff":
      return [{ selector: `:host${p.pseudo}` }];
    case "row":
      if (hasHunk(p)) return p.kinds.length === 1 ? [{ selector: `[data-separator]${p.pseudo}` }] : null;
      return [
        { selector: `[data-line]${lt}${flag}${p.pseudo}` },
        { selector: `[data-column-number]${lt}${flag}${p.pseudo}` },
      ];
    case "old":
    case "new":
    case "gutter":
      return hasHunk(p) ? null : [{ selector: `[data-column-number]${lt}${flag}${p.pseudo}` }];
    case "sign":
      return hasHunk(p) ? null : [{ selector: `[data-line]${lt}${flag}::before`, colorOnly: true }];
    case "code":
      return hasHunk(p) ? null : [{ selector: `[data-line]${lt}${flag}${p.pseudo}` }];
    case "mark": {
      const kind = p.kinds.find((k) => k === "add" || k === "del");
      const line = kind ? lineTypeSelector([kind], []) : "";
      return [{ selector: `${line ? `[data-line]${line} ` : ""}[data-diff-span]${p.pseudo}` }];
    }
    case "syn": {
      const v = p.syn ? SYN_VAR[p.syn] : undefined;
      if (p.syn && !v) return null;
      return [{ selector: `[data-line] [style*="${v ?? "--syn-"}"]${p.pseudo}`, important: true }];
    }
    default:
      return null;
  }
}

/** `row x` where x is a descendant hook: fold the row's kind into the library's own attribute. */
function merged(row: Part, x: Part): Translated[] | null {
  if (hasHunk(row) || hasHunk(x)) return null;
  const kinds = [...row.kinds, ...x.kinds];
  const notKinds = [...row.notKinds, ...x.notKinds];
  const lt = lineTypeSelector(kinds, notKinds);
  const flag = flagSelector(row.flagged || x.flagged);
  switch (x.role) {
    case "old":
    case "new":
    case "gutter":
      return [{ selector: `[data-column-number]${lt}${flag}${x.pseudo}` }];
    case "sign":
      return [{ selector: `[data-line]${lt}${flag}::before`, colorOnly: true }];
    case "code":
      return [{ selector: `[data-line]${lt}${flag}${x.pseudo}` }];
    case "mark": {
      const markKind = x.kinds.find((k) => k === "add" || k === "del");
      const line = lineTypeSelector(row.kinds.length ? row.kinds : markKind ? [markKind] : [], row.notKinds);
      return [{ selector: `[data-line]${line}${flagSelector(row.flagged)} [data-diff-span]${x.pseudo}` }];
    }
    case "syn": {
      const v = x.syn ? SYN_VAR[x.syn] : undefined;
      if (x.syn && !v) return null;
      return [{ selector: `[data-line]${lt}${flagSelector(row.flagged)} [style*="${v ?? "--syn-"}"]${x.pseudo}`, important: true }];
    }
    default:
      return null;
  }
}

/**
 * Translate one (comma free) selector of the diff vocabulary into the library's attributes.
 * Returns `null` when it cannot be translated (the rule is dropped).
 */
export function translateSelector(selector: string): Translated[] | null {
  const compounds = splitTop(selector.trim(), (c) => c === " " || c === ">" || c === "+" || c === "~" || c === "\n" || c === "\t");
  if (compounds.length === 0 || compounds.length > 2) return null;
  const alts = compounds.map((c) => parseCompound(pieces(c)));
  const out: Translated[] = [];
  if (compounds.length === 1) {
    for (const p of alts[0] ?? []) {
      if (!p.ok) return null;
      const t = single(p);
      if (!t) return null;
      out.push(...t);
    }
  } else {
    for (const a of alts[0] ?? []) {
      for (const b of alts[1] ?? []) {
        if (!a.ok || !b.ok || a.role !== "row") return null;
        const t = merged(a, b);
        if (!t) return null;
        out.push(...t);
      }
    }
  }
  return out.length ? out : null;
}

// ---------------------------------------------------------------------------------------------
// Stylesheet translator
// ---------------------------------------------------------------------------------------------

interface Block {
  prelude: string;
  body: string;
}

function blocks(css: string): Block[] {
  const out: Block[] = [];
  let i = 0;
  while (i < css.length) {
    const open = css.indexOf("{", i);
    if (open < 0) break;
    const prelude = css.slice(i, open).trim();
    let depth = 1;
    let j = open + 1;
    while (j < css.length && depth > 0) {
      if (css[j] === "{") depth++;
      else if (css[j] === "}") depth--;
      j++;
    }
    out.push({ prelude: prelude.replace(/^[;}\s]+/, ""), body: css.slice(open + 1, j - 1) });
    i = j;
  }
  return out;
}

function declarations(body: string): string[] {
  return splitTop(body, (c) => c === ";").filter((d) => d.includes(":"));
}

function emit(selectors: string[], decls: string[]): string {
  return decls.length && selectors.length ? `${[...new Set(selectors)].join(",\n")} { ${decls.join("; ")}; }\n` : "";
}

export interface BridgeResult {
  css: string;
  /** Diff-vocabulary selectors that could not be translated. */
  dropped: string[];
}

const stripComments = (css: string) => css.replace(/\/\*[\s\S]*?\*\//g, "");

function translateBlocks(css: string, dropped: string[]): string {
  let out = "";
  for (const { prelude, body } of blocks(css)) {
    if (prelude.startsWith("@")) {
      const name = /^@([\w-]+)/.exec(prelude)?.[1] ?? "";
      if (name === "media" || name === "supports" || name === "container") {
        const inner = translateBlocks(body, dropped);
        if (inner.trim()) out += `${prelude} {\n${inner}}\n`;
      } else if (name === "layer" && body.includes("{")) {
        out += translateBlocks(body, dropped);
      }
      continue;
    }
    const alts = splitTop(prelude, (c) => c === ",");
    if (!alts.some((a) => DIFF_VOCAB.test(a))) continue;
    if (body.includes("{")) {
      dropped.push(...alts.filter((a) => DIFF_VOCAB.test(a)));
      continue;
    }
    const plain: string[] = [];
    const colorOnly: string[] = [];
    const important: string[] = [];
    for (const alt of alts) {
      if (!DIFF_VOCAB.test(alt)) continue;
      const t = translateSelector(alt);
      if (!t) {
        dropped.push(alt);
        continue;
      }
      for (const x of t) (x.colorOnly ? colorOnly : x.important ? important : plain).push(x.selector);
    }
    const decls = declarations(body);
    out += emit(plain, decls);
    out += emit(
      colorOnly,
      decls.filter((d) => /^color\s*:/.test(d)),
    );
    out += emit(
      important,
      decls.map((d) => (/^color\s*:/.test(d) && !/!important/.test(d) ? `${d} !important` : d)),
    );
  }
  return out;
}

/** Rewrite the diff rules of a theme stylesheet (text) into rules for the shadow root. */
export function translateThemeCss(themeCss: string): BridgeResult {
  const dropped: string[] = [];
  const css = translateBlocks(stripComments(themeCss), dropped);
  return { css, dropped: [...new Set(dropped.map((d) => d.replace(/\s+/g, " ")))] };
}

/** Every distinct selector of the diff vocabulary in a stylesheet (for tests and the hooks check). */
export function diffSelectors(themeCss: string): string[] {
  const found = new Set<string>();
  const walk = (css: string) => {
    for (const { prelude, body } of blocks(css)) {
      if (prelude.startsWith("@")) {
        walk(body);
        continue;
      }
      for (const alt of splitTop(prelude, (c) => c === ",")) if (DIFF_VOCAB.test(alt)) found.add(alt.replace(/\s+/g, " "));
    }
  };
  walk(stripComments(themeCss));
  return [...found];
}

export const buildDiffCss = (themeCss: string): string => `${BASE_SHEET}\n${translateThemeCss(themeCss).css}`;

// ---------------------------------------------------------------------------------------------
// Runtime: keep the sheet in step with the active theme and mode
// ---------------------------------------------------------------------------------------------

const textCache = new Map<string, Promise<string>>();

function themeText(href: string): Promise<string> {
  let p = textCache.get(href);
  if (!p) {
    p = fetch(href, { credentials: "same-origin" }).then((r) => {
      if (!r.ok) throw new Error(`theme ${r.status}`);
      return r.text();
    });
    p.catch(() => textCache.delete(href));
    textCache.set(href, p);
  }
  return p;
}

/**
 * The `unsafeCSS` for the diff: base sheet plus the translated active theme. Re-runs when the theme
 * link changes (theme switch) and when the mode attribute changes (light / dark).
 */
export function useDiffThemeCss(): string {
  const [css, setCss] = useState(BASE_SHEET);
  useEffect(() => {
    let alive = true;
    let seq = 0;
    const run = () => {
      const mine = ++seq;
      const href = (document.getElementById("prr-theme") as HTMLLinkElement | null)?.href;
      if (!href) {
        setCss(BASE_SHEET);
        return;
      }
      themeText(href).then(
        (text) => alive && mine === seq && setCss(buildDiffCss(text)),
        () => alive && mine === seq && setCss(BASE_SHEET),
      );
    };
    run();
    const observer = new MutationObserver(run);
    const link = document.getElementById("prr-theme");
    if (link) {
      observer.observe(link, { attributes: true, attributeFilter: ["href"] });
      link.addEventListener("load", run);
    }
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "data-prr-theme"] });
    return () => {
      alive = false;
      observer.disconnect();
      link?.removeEventListener("load", run);
    };
  }, []);
  return css;
}
