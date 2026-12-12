# Theming reference: check tools and theme files

Back to [THEMING.md](../THEMING.md).

Contents: [App tools](#app-tools-prr-theme-check-and-the-matrix) | [Setup](#setup) | [check-theme](#check-theme) | [Reading the output](#reading-the-output) | [check-hooks](#check-hooks) | [build-manifest](#build-manifest) | [Recipes](#recipes) | [Theme folders and the picker](#theme-folders-and-the-picker)

Paths are relative to `docs/designs/` (D), unless they start with `scripts/` (repo root). **No shell redirects anywhere**: every tool has `--out <file>` and writes the file itself.

## App tools: prr theme check and the matrix

Two kinds of tool. The **mockup tools** below (`check-theme`, `check-hooks`, `build-manifest`) render `docs/designs/*.html`. The **app tools** check the real app and the binary.

| Tool | Checks | Needs |
|---|---|---|
| `prr theme check <file>...` | Static: required tokens, contrast of token pairs (light and dark), layout properties, remote CSS, layout tokens are lengths, hook names the app does not render. `FAIL` = hard rule (exit 1), `WARN` = advice. Full table: [THEMING.md](../THEMING.md#prr-theme-check) | the `prr` binary only |
| `bash scripts/check-themes-app.sh` | The matrix: every theme x light/dark x 33 screens and overlays against the running app (fake GitHub with look-alike PRs, fake claude): contrast on real pixels, clipping, layout vs Raycast (`--reference`), hook coverage, and the asset check | `target/debug/{prr,fake-github,fake-claude}`, a built web UI, `npm ci --prefix docs/designs/themes/tools`, Chromium |
| `node docs/designs/themes/tools/check-theme-assets.mjs <file>...` | Asset rule (decision 205): no `@font-face`, `@import`, external `url()`, large or text-carrying inline SVG | node |
| `bash scripts/check-hooks-app.sh` | Every element of the running app has a valid hook; then `check-hooks-doc.mjs` | same as the matrix |
| `node scripts/check-hooks-doc.mjs [--list]` | [hooks.md](hooks.md) names every hook area of the app and no area the app and the mockups both lack. `--list` prints the app's areas | node |

`check-themes-app.sh` flags: `--themes a.css,b.css` (files or folders; default `web/public/themes`), `--screens a,b` (default `all`), `--shots DIR` (a PNG of every screen: `<theme>-<screen>-<mode>.png`), `--report-dir DIR` (default `target/themes-app`: `failures.json`, `failures.md`, `matrix.log`, `assets.txt`), `--reference file.css` (layout reference, default Raycast), `--self-test` (the broken fixture `themes/tools/fixtures/broken.css` must fail the asset check, contrast, clipping and layout). Screen names are in `themes/tools/app-screens.mjs`. A full run takes about 11 minutes on one process; use `--themes` and `--screens` while you work.

Reading the report: `failures.md` has one row per theme with the failure count per check (`contrast`, `clip` with `clip0` and `clip12`, `layout`, `hooks`, `setup`), then a list `theme / mode / screen / check` with the elements and details (first 8 per group; all of them in `failures.json`). The asset check writes `assets.txt`. The table also goes to the job summary in CI.

**CI** (`.github/workflows/ci.yml`): job `themes` runs `--self-test`, then the full matrix. It runs on a pull request or a push to `main` that touches `web/**` or `docs/designs/themes/**`, and nightly. Job `hooks` runs `check-hooks-app.sh`. Job `binary` runs `prr theme check` on the shipped themes. The report folder is uploaded as the artifact `theme-matrix`.

## Setup

Once (Node 18+): `cd themes/tools && npm install && npx playwright-core install chromium`. The tools find playwright-core and Chromium themselves and print the fix if not. Overrides: `PLAYWRIGHT_CORE=<module path>`, `CHROME_PATH=<binary>`.

```sh
node themes/tools/check-theme.mjs <theme.css> [screen|a,b|all] [outDir] [flags]
node themes/tools/check-hooks.mjs [screen|a,b] [--quiet] [--map [screen]] [--out <file>]
node themes/tools/check-hooks.mjs --url <app url> --screen <name> [--wait <selector>] [--cookie n=v] [--quiet] [--map]
node themes/tools/build-manifest.mjs [--check | --write] [--out <file>]
```

## check-theme

It renders **the theme you give it** (it replaces the theme link that `switch.js` writes) plus `base.css`, never another theme. The stub also defines `window.prrTheme` (list = the real manifest, current = your theme), so the **theme cards, swatches, mode control and "In use" chip on `settings-appearance` render for real** and are measured. Like the real `switch.js` it honours `?theme=<id>` and `?mode=`: the **theme-card previews** (iframes of `inbox.html?theme=<id>`) load that card's own theme, so each card shows its own look.

| Argument / flag | Effect |
|---|---|
| `screen` | any file name in D (`inbox review chat bulk palette palette-theme shortcuts confirm ai-confirm settings settings-ai settings-repos settings-appearance states`), a comma list (`review,chat`), or **`all`**: every `D/*.html` except `index.html` and `_*` (`states` included). Several screens end with one summary table. An unknown screen fails at once |
| `outDir` (3rd positional) | taken as a directory only if it contains a path separator. Default `screenshots/themes/<theme>/`. Safer: `--out-dir=<dir>` (or `--out-dir <dir>`) |
| `--out <file>` (also `--out=<file>`) | write everything printed to `<file>` as well as stdout. **Replaces shell redirects** |
| `--states` | **forces** `:hover`, `:active`, `:focus`, `:focus-visible` (Chrome DevTools, no mouse) on a sample of buttons, rows, nav items, chips, tabs, fields, segments, toggles, options, theme cards, dialog buttons, AI and primary buttons, search, findings, palette items. State is forced on **every** sampled element at once, contrast is re-measured **on the real pixels behind the glyphs** (text hidden, screenshot, sample), and one PNG per state and scheme is saved |
| `--list-states` | print the sample and exit |
| `--compare[=ref.css]` | layout guard against a reference (default `themes/archive/liquid-glass.css`; the name is printed). Lists every hook whose box differs by more than 1px. Any move fails |
| `--no-clip` | skip the [clipping check](#clipping-check) (on by default, both schemes, every screen) |
| `--all-fails` | print every failing layout row (default: first 20) |
| `--block-fonts` | abort every font download so the fallback renders. Use with `--compare` |
| `--scrollbars` | show real scrollbars (Chrome without `--hide-scrollbars`; automatic on `states`) |

Examples:

```sh
node themes/tools/check-theme.mjs themes/user/mine.css all --out <scratch>/mine/base.txt
node themes/tools/check-theme.mjs themes/user/mine.css all --states --compare --out <scratch>/mine/run.txt --out-dir <scratch>/mine/shots
node themes/tools/check-theme.mjs themes/user/mine.css all --states --compare --block-fonts --out <scratch>/mine/run-bf.txt --out-dir <scratch>/mine/shots-bf
node themes/tools/check-theme.mjs themes/user/mine.css review,chat --compare --block-fonts --out <scratch>/mine/rc.txt
```

**Reserved slots.** Before the reference renders, the theme page's computed layout-slot tokens (now `--topbar-lights-w`, `--app-inset` and `--pane-gap`) are copied into the reference page `:root`, so a theme that reserves room for window dots is compared fairly. They are printed when non-zero.

### Output files

Default folder `screenshots/themes/<theme>/` (or `--out-dir`):

| File | Content |
|---|---|
| `<theme>-<screen>.png` | side by side, light left, dark right (2880 wide, shown downscaled: **too small to judge details**) |
| `<theme>-<screen>-light.png`, `-dark.png` | 1440x900 per mode. **Look at these** (the per-mode PNGs) |
| `<theme>-<screen>-<state>-<scheme>.png` | one per forced state (`hover active focus focus-visible`) and scheme |

## Reading the output

**Contrast** is measured on the **real composited pixels**: text is hidden, the page screenshotted, and the pixels under every glyph box sampled (5th percentile reported). Stacked layers (gradient over wash over blurred glass over a backdrop) are measured as seen. A failing row prints `ratio  hook  fg(...) worst-bg(...)  "text"`. The sampling includes the 1px ring of a neighbouring keycap (a `0 0 0 1px` shadow spills into the text box of the " or " between two keycaps): use **inset** rings on keycaps.

### Clipping check

Runs on every screen render, light and dark (also in `all`). Candidates: every visible text node (its glyph boxes) and every control (`button chip keycap tab field search segment toggle nav-item option theme-card palette-item`). A candidate **fails** when:

- an ancestor that clips (`overflow` hidden/clip/auto/scroll, or `contain: paint`) cuts it by **more than 1px** (for absolute/fixed items only their containing block counts), or
- it extends past the **viewport** (1440x900) by more than 1px, or
- a text element overflows **its own box** while its `overflow` is not visible.

**Info, not a failure:** the clipper has `text-overflow: ellipsis` or `-webkit-line-clamp` (deliberate truncation). Printed as `info`.

**Ignored:** invisible things (display none, visibility hidden, opacity 0, 1px boxes), everything inside `[data-ui="scroll"]` (this covers the states.html scrollbar demo), and **vertical** clipping by an ancestor that really scrolls vertically (`overflow-y` auto/scroll with content taller than its box). Horizontal clipping is never allowed.

Rows: `hook  clipped by <ancestor hook>  Npx  "text"` (`(viewport)` or `(self)` instead of an ancestor). `N px` = how far the box sticks out past the clipping edge; the hook is the text's or control's `data-prr`, the ancestor is the clipper's. Per scheme `clipping: N` is printed; the `all` summary has a `clip` column and the RESULT line `clip L/D`. Any row fails (exit 1). Typical fixes are structural (`flex-wrap`, `min-width: 0`, flexible gaps), not smaller fonts. A theme that sets `--app-inset` / `--pane-gap` must show `clip 0` with any value 0..12px.

**Scroll edges.** Text (not a control) cut **vertically** at the edge of a scrolling region or list (`overflow-y` auto/scroll, `data-ui="scroll"` or `"list"`) is normal content scrolled past the edge: it is not flagged. Controls (button, chip, keycap, tab, field, segment, toggle ...) cut horizontally, or cut by a non-scrolling container, still fail.

Contrast follows the same idea: text with **less than 60%** of its glyph box visible (cut by any clipping ancestor) is not measured, because the pixels there belong to something else; with 60% or more only the visible part is sampled.

`--compare` copies the theme's layout-slot tokens to the reference when they are **set**, also an explicit `0px` (it switches the uniform layout on); unset tokens are not copied.

**Gradient warning**: "gradient with see-through stops and no background-color": add an opaque `background-color`.

**Worst L / worst D.** The summary table has the columns `screen | light contrast | dark contrast | worst L | worst D | state fails | layout moves | clip`, plus the overall worst ratio. Worst L / worst D = the lowest text contrast ratio on that screen in light / dark. Run **one** screen, or read these two columns, to see how close you are to 4.5 without scrolling the whole log.

**Fonts used line.** After the first render the tool prints `fonts used: body=Inter (400) heading=Inter (700) button=... mono=...` (Chrome DevTools `CSS.getPlatformFontsForNode` on a sample: body text, a heading, a button, mono code). With `--block-fonts` it shows what the fallback became, and the line is marked `(web fonts blocked)`. In a multi-screen run it is printed once per theme. Check it whenever you changed a font stack or a weight.

**`--compare` labels.**

| Label | Meaning | Usual cause |
|---|---|---|
| `size-only` | x and y equal, width/height differ | text metrics: `font-weight`, `letter-spacing`, a font that is installed locally, mono line height |
| `moved` | x or y differ | a real layout change (padding, border-width, display, a taller line) |

A hint line is printed when `size-only` moves exist. Fix those by removing weight/tracking overrides or fixing the stack, not by changing sizes. **size-only** is usually a font or weight problem; **moved** is a real layout change.

**Ending lines.** A single-screen run ends with:

```
RESULT <theme> <screen>: contrast L/D, states L/D, layout L/D, clip L/D, worst L/D -> PASS|FAIL
```

("-" = not run). `all` ends with the SUMMARY table and `RESULT <theme> all: PASS|FAIL`. Exit code 1 on any failure.

## check-hooks

Fails (exit 1) when any element on any screen has no `data-prr` hook, a bad `data-ui` kind, a bad `data-surface` value, or a `data-prr-screen` that does not match the file name.

| Flag | Effect |
|---|---|
| (none) | check every screen |
| `<screen>` or `a,b` | check one screen or a comma list |
| `--quiet` | only the summary table |
| `--map [screen]` | print the hook tree instead of checking: one line per unique hook with `data-ui` and the state attributes (`data-current/selected/checked/disabled/ai/tone/variant/author/alt`, `data-surface`) |
| `--out <file>` | write everything printed to the file too |
| `--url <url>` | **live app mode** (decision 82): check the running app instead of `D/<screen>.html`. Needs `--screen`. A URL with `?t=<token>` works: the server sets the cookie and redirects, and the redirect is followed in the same browser context. Works with `--map` and `--quiet` too |
| `--screen <name>` | with `--url` (required): the screen name for the screen-name rule, e.g. `connect`, `inbox`, `settings` |
| `--wait <selector>` | with `--url`: wait (15 s) for this selector before checking. Default: the first `[data-prr]` element. Exit 2 on timeout |
| `--cookie name=value` | with `--url`: set a cookie on the URL's origin first (repeatable), for a URL without `?t=` |

```sh
node themes/tools/check-hooks.mjs --quiet --out <scratch>/hooks.txt
node themes/tools/check-hooks.mjs --map review,chat --out <scratch>/map.txt
node themes/tools/check-hooks.mjs --url "http://127.0.0.1:<port>/?t=<token>" --screen connect --out <scratch>/app-connect.txt
```

**App mode rules.** Same rules as the mockups, with two differences: the first hook segment may be `app`, the `--screen` name (or its family: `settings-*` gives `settings`, `review-*` gives `review`), or the shared overlay prefixes `palette` and `shortcuts`; and `<html data-prr-screen>` may be absent (it only fails when set to something other than `--screen`). The tool prints the token in no message. Each `--screen` run loads the URL once, so a screen that needs navigation or state must be reached by the URL itself (or `--cookie`), one run per screen.

A theme never breaks `check-hooks`; it must stay clean.

## build-manifest

Mock-only wrapper that prints (or checks) `themes/manifest.js`. Needs no packages.

| Flag | Effect |
|---|---|
| (none) | print the manifest |
| `--write` | regenerate `themes/manifest.js` |
| `--check` | exit 1 when the manifest lists other ids, names or sources than the folders hold |
| `--out <file>` | also write what is printed to the file |

A changed `@name` or a new file needs `--write`, then `--check`:

```sh
node themes/tools/build-manifest.mjs --write
node themes/tools/build-manifest.mjs --check --out <scratch>/manifest-check.txt
```

## Recipes

**Scratch folder per theme.** Use `<scratchpad>/<theme>/` for scripts, logs and output. Other agents share the scratchpad and overwrite same-named files (`run.sh`, logs) mid-run, so **never use shared file names** and keep one folder per theme. Write scripts with `Write`/`Edit` only.

```sh
# full pass, one theme, all screens, with and without the web font
node themes/tools/check-theme.mjs themes/user/mine.css all --states --compare --out <scratch>/mine/run.txt --out-dir <scratch>/mine/shots
node themes/tools/check-theme.mjs themes/user/mine.css all --states --compare --block-fonts --out <scratch>/mine/run-bf.txt --out-dir <scratch>/mine/shots-bf
grep -E "^   [0-9]|RESULT|SUMMARY|FAIL" <scratch>/mine/run.txt

# one screen, fast loop (also shows the worst ratio on that screen)
node themes/tools/check-theme.mjs themes/user/mine.css review --states --compare --out <scratch>/mine/review.txt
```

**Parallel runs.** Several screens at once (about 1 minute for 11 screens with `--states --compare`). Give every run its own `--out` and `--out-dir` so they never share a file:

```sh
for s in inbox review chat bulk palette shortcuts confirm ai-confirm settings settings-ai settings-appearance; do
  node themes/tools/check-theme.mjs themes/user/mine.css $s --states --compare --out <scratch>/mine/run-$s.txt --out-dir <scratch>/mine/shots-$s &
done; wait; grep -h "^   [0-9]\|layout.*: [1-9]" <scratch>/mine/run-*.txt
```

- Screens with large output: write to a file and grep. Only look at lines that start with a ratio.
- A changed `@name` or a new file: `build-manifest --write`, then `--check`.

## Theme folders and the picker

**Rule: every `*.css` file in a themes folder is a theme.**

| Folder | Source | Notes |
|---|---|---|
| `themes/` | built-in | files starting with `_` are not themes (`_starter.css`); `active.css`, `base.css`, `prr.css` are not themes |
| `themes/user/` (mockup only) | `user` | a user theme with the same id as a built-in one replaces it. **In the app** the user's folder is `~/.config/prr/themes/` and the **file name is the theme name** (no `@name`); a user theme never replaces a built-in one, it is listed next to it |
| `themes/archive/` | none | never scanned. Frozen reference only. Never edit |

- **id** = file name without `.css`.
- **Display name**: `@name Some Name` in the first `/* ... */` comment (used exactly as written); else `prr theme: Some Name` in it (text up to the first `.`, `,`, `(` or ` - `; ALL CAPS or all lower case becomes Title Case); else the file name in Title Case. `@name` overrides everything.
- The server scans on start and on file change. In the mock, `themes/manifest.js` is the list: see build-manifest above.
- The user picks a theme and, per theme, a mode: light, dark or system. Switching = swapping the one `<link>` and setting `<html data-theme>`.
- Picker UI: **Settings > Appearance** (`settings-appearance.html`: a card per theme with a live preview, mode control, Use button) and the command palette (`palette-theme.html`: "Theme: Name", "Theme mode: ..."). `⇧T` cycles the mode.
- **Default theme** = `raycast` (`DEFAULT` in `switch.js`; `themes/active.css` imports it for the no-JS fallback).
- Mock URLs: `?theme=<id>` and `?mode=light|dark|system` choose for this load and are remembered. Pages in an iframe follow the URL and never save. Console: `prrTheme.list`, `.set(id)`, `.setMode(m)`.
- `themes/user/twitch.css` is a finished user theme to read. `themes/raycast.css` is the most complete built-in one.
