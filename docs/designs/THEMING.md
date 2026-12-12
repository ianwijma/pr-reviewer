# prr theming guide (for AI agents)

Goal: write **one CSS file** that gives prr a new look, for example "make it look like Linear".
You change **colours, surfaces, borders, radii, shadows, fonts, materials**. You never change layout.
Drop the file in a folder and it is a theme. Nothing else to register (the app: [see below](#your-theme-in-the-shipped-app); the mock needs `build-manifest --write` when you set `@name`).

Why this exists: every element has a stable hook (decision 31), so a Markdown guide is enough for an AI to create a style on request.

Built-in themes (decision 36): **Raycast** (default, decision 38), Linear, Gmail, Arc, Cursor, ChatGPT, Discord, Windows 95, Mac OS X Aqua, GNOME, KDE. They ship in the binary (`web/public/themes/*.css`).
Liquid Glass and Glass Square are archived in `themes/archive/`: a frozen layout reference for `--compare`, not selectable.

Paths below are relative to `docs/designs/` (called D), unless they start with `scripts/`, `crates/` or `web/` (repo root).

## Your theme in the shipped app

| Step | What |
|---|---|
| Where | `~/.config/prr/themes/<name>.css` (the config dir; `PRR_CONFIG_DIR` moves it). Settings > Appearance shows the path under **Your themes folder** |
| Name | The **file name** (without `.css`) is the theme name. `@name` is only for the mockup picker. File names may use letters, digits, space, `.`, `_`, `-` |
| Pick it | Settings > Appearance, press **Reload themes**, then choose the card. Light, dark or system is a per-theme setting |
| Check it | `prr theme check my-theme.css` (see below) |
| Same name as a built-in | Both are listed: the user theme is its own entry |
| Assets | A theme is **one CSS file**. No vendor logos, no fonts, no images (decision 205): the asset rule below |

### prr theme check

`prr theme check <file>...` is the static part of `check-theme.mjs`. It needs no browser and no repo. It reads the CSS, resolves the tokens for light and dark, and prints `FAIL`, `WARN` and a `RESULT <file>: PASS|FAIL (n failures, n warnings)` line per file. Exit 1 when any file has a failure.

| Level | What | Rule |
|---|---|---|
| FAIL | A required token is missing, light or dark (`bg surface surface-2 surface-3 raised card field text text-2 text-3 accent accent-fill on-accent accent-bg sel-bg focus ok warn bad ai ok-bg warn-bg bad-bg ai-bg border border-strong diff-add diff-del gutter`) | Tokens |
| FAIL | A hard contrast pair is under 4.5:1 (text on its surface, on-accent, chips, banners, bubbles, disabled text, ...) | Hard rule 1 |
| FAIL | A layout property in a hook rule (`display position margin padding width height gap overflow border-width font-size line-height text-transform transform inset flex order z-index ...`) | Hard rule 2 |
| FAIL | `@import` or a remote `url(http...)` | Hard rule 5 |
| FAIL | `--topbar-lights-w`, `--app-inset` or `--pane-gap` that is not a length (`0px`, `12px`) | Layout tokens |
| WARN | A contrast pair under 4.5:1 that is advisory, or a gradient stop that fails while its average passes; a colour the tool cannot read; `--focus` under 3:1; `--row-hover` unset; a selected or hover tone too close to the surface; `--seg-on` without `--seg-on-fg` | Advice |
| WARN | `@font-face`, a font weight outside the defaults, a selector on a class or id | Hard rules 3, 6 |
| WARN | `unknown hook [data-prr...]`: the app renders no such hook (harmless, the rule never matches; usually a typo) | Hooks |

Failures are the hard rules; warnings are advice. The check does **not** measure rendered pixels, clipping or layout moves (use `check-theme.mjs` and the matrix below for those), and it does not test the asset rule.

### The two layout tokens

`--app-inset` and `--pane-gap` are the only layout a theme may touch, and only as lengths on `:root`. Unset = the classic layout. Set = a uniform value on every screen (the app floats as a card, panes get an even gap). A third slot, `--topbar-lights-w`, reserves room in the top bar for window dots. Table: [tokens.md](theming/tokens.md#chrome-material). The matrix checks clipping at `0` and at `12px` for themes that set them (Arc, Raycast).

### Asset rule (decision 205)

A theme ships **no vendor logos, fonts or images**. `scripts/check-themes-app.sh` runs `docs/designs/themes/tools/check-theme-assets.mjs` on every built-in theme. It fails on `@font-face`, `@import`, any `url(...)` that is not an inline `data:image/svg+xml`, an inline SVG over 2000 characters (a logo, not a texture) and an inline SVG with `<image>`, `<text>` or `<foreignObject>`. Small SVG data URLs for grain, dither and gradients are fine, as is `url(#id)`. Name a font stack and let the system supply the font.

### Repo tools and CI

| Tool | Use | CI |
|---|---|---|
| `scripts/check-themes-app.sh` | The matrix against the real app: 11 themes x light/dark x every screen and overlay (33): contrast, clipping, layout vs Raycast, hook coverage, asset check. `--themes a.css,b.css`, `--screens a,b`, `--shots DIR`, `--report-dir DIR`, `--self-test` (the broken fixture must fail every check). Needs a built web UI, `target/debug/{prr,fake-github,fake-claude}`, `npm ci --prefix docs/designs/themes/tools` and Chromium. Report: `target/themes-app/failures.md` | job `themes`: on PRs that touch `web/**` or `docs/designs/themes/**`, on pushes to `main`, and nightly |
| `scripts/check-hooks-app.sh` | Every element of the running app has a hook, and `hooks.md` matches the app (`scripts/check-hooks-doc.mjs`) | job `hooks` |
| `prr theme check` | The static check above, on the shipped themes | job `binary` |
| `check-theme.mjs`, `check-hooks.mjs`, `build-manifest.mjs` | The mockup tools: [tools.md](theming/tools.md) | none |

Both copies of `base.css` (`web/src/theme/base.css` and `docs/designs/themes/base.css`) and of every built-in theme (`web/public/themes/` and `docs/designs/themes/`) must stay equal.

## Reference files

| File | Holds |
|---|---|
| [theming/hooks.md](theming/hooks.md) | `data-prr` scheme, `data-ui` kinds, state attributes, `data-author`, `data-surface`, slots and pseudo-elements, the hook map command, every hook area of the app (CI keeps it equal to the app) |
| [theming/tokens.md](theming/tokens.md) | every token table, on-colour pairs, token to hook map, re-scoping |
| [theming/tools.md](theming/tools.md) | `prr theme check`, the app matrix, `check-theme`, `check-hooks`, `build-manifest`: all flags, reading the output, parallel runs, theme folders and the picker |
| [theming/tips.md](theming/tips.md) | detailed rules, fonts, flat themes, states, scrollbars, tips and tricks, the skeleton theme file |

## Quick start

Every step names what to do. `<S>` is **your own scratch folder**: `<scratchpad>/<theme>/`.

1. **Read** this file once. Skim `themes/base.css` (what is already painted) and `themes/_starter.css` (what to copy).
2. **Copy the starter**: `themes/_starter.css` to `themes/user/<name>.css` with `Write`. Put `/* @name My Theme */` first. Keep the whole token block.
3. **Baseline**: run the starter on every screen and keep the log: `node themes/tools/check-theme.mjs themes/user/<name>.css all --out <S>/base.txt`. The failing hooks show which base rules paint what.
4. **Tokens**: set all tokens, light and dark ([tokens.md](theming/tokens.md)). Gather real values first ([tips.md](theming/tips.md#source-real-values)). Tokens give about 85% of the look.
5. **Hooks per screen**: add hook rules **only for what the screenshots show is wrong** ([hooks.md](theming/hooks.md); `check-hooks --map <screen> --out <S>/map.txt` lists the exact hooks). Order: widgets, chrome, inbox, review, chat, bulk, dialogs, settings, scrollbars.
6. **States screen**: style and check `states.html` (disabled, empty, loading, error, focus, scrollbars): `check-theme <file> states --states --out <S>/states.txt` ([tips.md](theming/tips.md#states)).
7. **Flat theme?** Then work through the flat-theme list: tokens first, then the base glass rules to override ([tips.md](theming/tips.md#flat-themes-what-to-override)).
8. **Layout guard, twice**: `check-theme <file> all --states --compare --out <S>/run.txt --out-dir <S>/shots`, then the same with `--block-fonts` (`--out <S>/run-bf.txt --out-dir <S>/shots-bf`). Fix every contrast failure with tokens first, then rules. Read the `worst L / worst D` columns and the `fonts used` line.
9. **Look at the pictures**: open the **per-mode PNGs** (`<theme>-<screen>-light.png` and `-dark.png`, 1440x900) of inbox, review, chat, bulk, confirm and settings-appearance, not the side-by-side. Fix, re-run, repeat 2-3 times. If you changed `@name` or added the file, run `node themes/tools/build-manifest.mjs --write`, then `--check`.
10. **Done** = every command exits 0: `check-theme <file> all --states --compare` (light and dark), the same with `--block-fonts`, `check-hooks.mjs`, and `build-manifest.mjs --check`.

Edit files **only with the file tools** (`Write`/`Edit`). No shell redirects, no `sed`/`awk`: the tools have `--out <file>` and `--out-dir <dir>` instead.

Paste-ready task text: [Prompt for an agent](#prompt-for-an-agent).

## Hard rules

These always apply. A check fails or a reader on another machine sees a broken layout if you break them.

1. **Contrast: text is at least 4.5:1** against the real pixels behind it, in light **and** dark, on **every screen**, including the states (hover, active, focus, focus-visible), the line-number gutter, selected diff lines, tinted rows and every gradient stop. The tool measures it (`--states` for the forced states). Non-text contrast is not measured: judge borders, toggle track and rings by eye.
2. **Never change layout.** Allowed: `color`, `background`, `border-color`, `border-radius`, `box-shadow`, `outline` colour/style, `filter`, `backdrop-filter`, `font-family`, `text-decoration`, `opacity` on non-text. Not allowed: `display position margin padding width height gap grid-* flex-* overflow border-width font-size line-height text-transform transform`; hiding anything; changing text. `--compare` must report **0 moves**, with and without `--block-fonts`.
3. **Font weight rule.** The only safe weights are the defaults from `prr.css`: `--fw-regular 400`, `--fw-medium 500`, `--fw-semibold 600`, `--fw-heading 650`, `--fw-bold 700` (and `--ls-*` `.01em / -.012em / .06em`). Any other weight is unsafe: the box width depends on which font faces the reader has installed, so a 600 or 650 that passes on your machine may pass only because the fallback font has just 400 and 700. If you change a weight anyway, `--compare` must pass **both with and without `--block-fonts`** and you must check the `fonts used` line. **Prefer colour for emphasis.** Font stacks end with a fallback of similar width. Details: [tips.md](theming/tips.md#fonts-and-the-fallback-width-test).
4. **A gradient needs an opaque `background-color`** on the same element. In hover rules use `background-image` (the `background` shorthand resets the colour).
5. **No remote CSS**, no required images. **No vendor logos, fonts or images at all** (decision 205, the [asset rule](#asset-rule-decision-205)). Font weights: rule 3.
6. **Target only** `[data-prr]`, `[data-ui]`, `[data-text]`, state attributes and tokens. No classes, tags or ids.
7. **Light and dark both**, tested separately. Dark is a design, not an inversion.
8. **Write/Edit only, no shell redirects.** Every tool takes `--out`.

More rules (borders, hover on every list-like hook, focus, approve/ai variants): [tips.md](theming/tips.md#detailed-rules).

## Recommended conventions

Decision 39. The five colour conventions below are **recommended**. The built-in themes follow them; a custom theme **may break them** (a green Approve, a solid AI button). **Contrast and never-change-layout stay hard rules.** The tools do not check conventions.

- **AI colour only on AI content.** Keep the AI hue far from the accent. Do not use it for selection, "Yours" or "In use".
- **Red never for selection.** Red is for risk and errors.
- **One main button per view.** Other buttons stay neutral, ghost or soft.
- **Approve looks neutral.** The `approve` variant is not green.
- **AI buttons are only lightly tinted**, not solid (`--ai-bg` + `--ai`, or an inset ring). A solid fill competes with the primary.

Decision 40: in the inbox, **"Start AI review"** is the **solid primary in the theme accent** with a small AI badge, hook `data-ui="ai-badge"` (`inbox.bulkbar.action.ai-review.badge`). Base draws the badge as a `currentColor` outline. Do not fill it purple.

`data-author="me|ai"` says who **wrote** a content block (findings, drafts, AI comments, summaries, chat bubbles). It is a selector hook; base paints nothing from it except chat messages. Always combine it with a kind (`[data-ui="tile"][data-author="ai"]`). On a finding the **left edge stays the risk colour**; show AI with tint or background. Controls use `data-variant="ai"` / `data-tone="ai"`. Details: [hooks.md](theming/hooks.md#data-author-who-wrote-it).

## How it works

| Layer | File | Owns | You may edit |
|---|---|---|---|
| Structure | `prr.css`, `settings.css`, each page's `<style>` | layout, spacing, sizes, density, type scale, marker/slot geometry | never |
| Base skin | `themes/base.css` | token-driven default skin for every hook outside the inbox core, plus readable state defaults | never (override it from your theme) |
| Theme | `themes/<name>.css` or `themes/user/<name>.css` | tokens + hook rules | **yes, this is your file** |
| Switch | `themes/switch.js` + `themes/manifest.js` | picks the one theme file a page loads | no |

**Load order** on every page: `prr.css` (structure), the page's own layout `<style>`, `themes/base.css` (skin), `themes/manifest.js`, then `themes/switch.js`, which writes **one** `<link id="prr-theme">` as the last stylesheet. The theme comes last, so it wins every tie of equal weight.

- `base.css` reads only tokens, with fallbacks. A theme that sets the tokens gets a complete, readable app on every screen. "Complete" means **glass-flavoured**: a flat theme must still override the base rules listed in [tips.md](theming/tips.md#flat-themes-what-to-override).
- New tokens always carry a fallback equal to the old value, so an older theme renders the same.
- If a base rule beats yours, repeat its selector in your file (yours loads later and wins an equal tie), or raise yours with `:not([data-never])`.
- **Light and dark** come from `light-dark()` plus `color-scheme: light dark` on `:root`. `<html data-theme="light|dark">` forces one (the picker sets it); no attribute = follow the system. Keep `:root[data-theme="light"] { color-scheme: light; }` and the dark twin (the starter has them).
- Theme folders, ids, `@name`, the picker and mock URLs: [tools.md](theming/tools.md#theme-folders-and-the-picker). Every `*.css` file in a themes folder is a theme.

## Diff theming in the app (the bridge)

The real diff (`@pierre/diffs`, M2) renders inside a shadow root, so a theme's light-DOM selectors cannot reach its rows. Write diff rules exactly as in the mockups (`[data-prr$="diff.line"][data-kind="add"]`, `diff.line.sign`, `[data-ui="syn"][data-syn="keyword"]`, `diff-mark`, `--diff-add`, `--gutter`, `--syn-*`, ...). `web/src/diff/themeBridge.ts` does two things at runtime:

- A base sheet maps the library's rows onto the diff tokens (custom properties inherit into the shadow root, and code colours come from the `prr` Shiki theme as `var(--syn-*)`), so a theme that only sets tokens already looks right.
- It rewrites the **diff rules of the active theme file** into the library's attributes and injects them into the shadow root (re-run on theme and light/dark change).

Rules it cannot map are dropped (known: descendants of a `data-kind="hunk"` row). Hook rules for line numbers and gutters work, sign rules keep only `color`, syntax rules need no `!important` (the bridge adds it). A unit test checks every diff selector in `themes/*.css`: a new theme with a diff selector the bridge cannot translate fails `pnpm -C web test`.

## How to add a finding

Decision 41: this guide is the **living place for tips**. When you learn something while theming (a trap, a trick, a token that did not do what you expected), add it.

1. **Where**: [tips.md](theming/tips.md) for a trick or pitfall, or the matching reference file when it is a fact about a hook ([hooks.md](theming/hooks.md)), token ([tokens.md](theming/tokens.md)) or tool ([tools.md](theming/tools.md)).
2. **Format**: one line: **problem, fix, theme** (which theme hit it). Example: `a keycap ring at 0 0 0 1px spills into neighbouring text: make it inset (Aqua)`.
3. **When the system must change instead** (a missing hook or token, a base rule that fights every theme): do not write a tip. Change the system, **update all built-in themes** that are affected, and add an entry to `themes/findings/MIGRATION.md`. Then fix the reference text here.
4. **Findings logs** stay in `themes/findings/` (one per theme, plus `CONSOLIDATED.md` and `MIGRATION.md`). Do not move them into this guide.

Remove or correct a tip that turned false in the same change.

## Prompt for an agent

Paste this, replace `<app>` and `<name>`:

> Read `docs/designs/THEMING.md` fully (and the reference files it links when you need them), then skim `docs/designs/themes/base.css` and `docs/designs/themes/_starter.css`. Create `docs/designs/themes/user/<name>.css` that makes prr look like **<app>**, in light and dark. Start by copying `_starter.css`; put `/* @name <Name> */` first. Source real values first (the product's published CSS variables or design-system package) and write a "Sourced vs estimated" note in the file header. Set all tokens, then run `node docs/designs/themes/tools/check-theme.mjs <file> all --states --compare --out <scratch>/<name>/run.txt --out-dir <scratch>/<name>/shots`, write hook rules only for what the screenshots show is wrong, and fix every contrast failure and layout move it reports. Do not change layout, sizes, font weights or letter-spacing. Follow the recommended colour conventions unless the brief says otherwise. Finish only when `check-theme <file> all --states --compare` exits 0 with and without `--block-fonts`, `check-hooks.mjs` is clean and `build-manifest.mjs --write` then `--check` pass. Look at the per-mode PNGs of inbox, review, chat, bulk, confirm and settings-appearance, and report what you could not verify. Edit files only with the file tools; never use shell redirects, use `--out`.

## Status

Last updated 2026-12-13 (M10).

- **Themes**: 11 built-in (Raycast default, Linear, Gmail, Arc, Cursor, ChatGPT, Discord, Windows 95, Mac OS X Aqua, GNOME, KDE) plus the user sample `themes/user/twitch.css`. User themes in the app: `~/.config/prr/themes/<name>.css`. Archived (frozen layout reference): Liquid Glass and Glass Square in `themes/archive/`.
- **Screens**: the mockups `inbox review chat bulk palette palette-theme shortcuts confirm ai-confirm settings settings-ai settings-repos settings-appearance states`. The app matrix covers 33 screens and overlays (all of the above plus merge, checks, bulk, jobs, metrics, audit, update notice, connect, all settings tabs). `check-hooks.mjs` reports every element on every screen hooked.
- **Tools**: `prr theme check` (static), `scripts/check-themes-app.sh` (app matrix, asset rule, self-test), `check-theme.mjs` (all or a screen list, `--states` on real pixels, `--compare`, `--block-fonts`, `--scrollbars`, `--all-fails`, `--list-states`, `--out`, `--out-dir`, RESULT line, worst L/D columns, fonts-used line, rendered theme cards), `check-hooks.mjs` (`--map`, `--out`), `check-hooks-doc.mjs` (hooks.md vs the app), `build-manifest.mjs` (`--check`, `--write`, `--out`).
- **Not checked by any tool**: non-text contrast (borders, toggle track, checkbox edge, ring), the recommended colour conventions, anything below the fold (screens are fixed 1440x900), forced hover and focus states in the app matrix (the mockup tool still has `--states`).
- **Decided**: colour conventions are recommended, not required (39); inbox Start AI review is the solid primary with an AI badge (40); this guide is the living place for tips (41).
- **Open**: whether the AI start button in `ai-confirm` should be `variant="ai"` or stay `primary` (suggested: stay `primary`).
- **Deferred findings** (no hook or token yet): decoration slots on dialogs/cards/file header, column cells in the inbox list header, a wrapper around palette items, a group-box hook, `--on-current` for inbox core rows, `--primary-bg/fg`, `--hover-*` for non-row items, a split of `--r-pill`, extra syntax tokens. Write private tokens and hook rules instead ([tips.md](theming/tips.md#patterns-that-worked)). (The window-controls slot and the palette header are done: `app.topbar.lights`, `dialog-header`.)
- Findings and decisions: `themes/findings/CONSOLIDATED.md` (221 items, decisions per item) and the 11 author logs next to it; migration notes for the system changes: `themes/findings/MIGRATION.md`.
