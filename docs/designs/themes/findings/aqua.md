# Findings: aqua theme (`themes/aqua.css`)

Result: 11 screens (inbox review chat bulk palette shortcuts confirm ai-confirm settings settings-ai settings-appearance), light + dark, `--states --compare --block-fonts`: 0 contrast failures, 0 layout moves. Lowest measured ratio 4.59 (real pixels); forced states 0 below 4.5. Images: `screenshots/themes/aqua/`.

## 1. Hooks: missing, unclear, awkward

- **No free spot for window dots.** `app.topbar.decoration` covers the whole bar, but brand, nav, search and status fill it on every screen. I could only draw 7px dots in the top-left corner above the brand mark (they touch it). A real traffic-light needs reserved left space (e.g. a 56px empty `app.topbar.lights` slot) or a decoration slot that is allowed to claim padding.
- **No decoration slot on dialogs, cards, file header or the hint bar.** Aqua sheets/panels want a title strip, grip lines, or dots; only `::before/::after` on the topbar slot is allowed. Wanted: `*.decoration` on `[data-ui="dialog"]`, `app.hintbar`, `[data-ui="card"]`.
- **`data-alt` exists only on `inbox.list.row`.** Bulk member table rows, findings, drafts, palette items, settings option rows have no stripe state. I used `tr:nth-child(even)` on `bulk.detail.members.table.row`. Wanted: `data-alt` on every striped-capable list/table row.
- **Same hook, different meaning.** `chat.drawer.message` is the *user* bubble and `chat.drawer.message.text` the *AI* bubble (both `data-ui="message"`). Target `[data-ui="message"][data-author=...]`, not the prr path.
- **`data-ui="tab"` children are chips and keycaps** (`review.tabs.tab.count` is a chip, no tone). On a blue current tab they need their own override; a `data-ui="count"` kind would be cleaner.
- **No hook for column dividers in `inbox.list.header`** (one bar, no per-column cells), so a gradient header with column separators (Aqua list header) is not possible there. Tables have `head.cell`, lists do not.
- **Selected state is spread over 8 attributes** (`data-current` on nav/tab/file/palette/cluster/row, `data-selected` on option/tile/theme-card/segmented, `data-highlight` on steps). One selector list per colour treatment was needed. A single `data-active` alias would remove ~15 duplicated selectors.
- **Slot `app.backdrop` is invisible behind opaque `app.body` background** unless the theme drops the body background; not obvious. I did not need it.
- Hooks all fine otherwise: `data-ui` kinds covered everything (scroll, segmented, stepper, toggle, radio, tick, dot, table, th).

## 2. Missing tokens

- **Text colour on the primary button** (`--on-tint`). `--tint-fill` is documented as "carries `--on-accent`". Aqua's default button is *light-blue gel with black text*. I had to keep `--tint-fill` deep (for toggles, bubbles that use `--on-accent`) and override `[data-variant="primary"]` by hand.
- **`--ink-rim` / control rim colour.** Every theme re-invents the 1px outline inside `--ctl-shadow`. Also wanted: `--ctl-top/--ctl-bot` are two stops only; gel needs 4 stops (hard split). I added private `--g-gel*` gradient vars (fine, but a `--ctl-fill` image token would let base.css apply it to segmented, tabs, steppers, chips automatically).
- **`--tab-*` / `--seg-selected-*` tokens**: base paints `[data-ui="tab"][data-current]` and segmented selected with `--sel-bg` + `--text`. A theme whose selection is deep blue + white text must override ~12 hook rules. A `--on-sel` (text on `--sel-bg`) token fixes all of them at once. **Biggest source of contrast failures in the first run** (base used `--text` on my deep-blue `--sel-bg`: tabs, options, palette item, cluster, file, step highlight).
- **`--on-ok` is single-valued but `--ok` is light in dark mode** and dark in light mode, so a white glyph on `--ok` can never pass in both. Use `light-dark()` in the token docs, or add `--ok-solid`. I painted ticks with a literal deep green.
- **Highlight/gloss token for tinted pills** (`--gl-top`): chips with status tones need a translucent top-half layer; I made it private.
- `--scroll-thumb/--scroll-track` are colours only; they cannot describe a gel thumb with border and rounded ends. The token is useless for anything beyond a flat bar; webkit pseudo rules are required (see 3).
- `--focus-width/--focus-offset` were enough for a glow ring; a `--focus-glow` shadow would be nicer than an outline.

## 3. THEMING.md wrong, silent or confusing

- **"`--scroll-width`/`scrollbar-width`" breaks `::-webkit-scrollbar`.** `base.css` always sets `scrollbar-width` and `scrollbar-color` on `[data-ui="scroll"]`. In Chrome any standard scrollbar property disables the `::-webkit-scrollbar` rules. A theme must reset `scrollbar-width: auto; scrollbar-color: auto` itself. THEMING.md says nothing; it also does not mention the pseudo-elements work at all after that reset.
- **Scrollbars never show in the mocks or in `check-theme`.** Every `[data-ui="scroll"]` in the HTML is `overflow: hidden`, and Playwright's headless Chromium adds `--hide-scrollbars`. A scrollbar theme can not be verified with the tool. Workaround: scratch script with `ignoreDefaultArgs: ['--hide-scrollbars']` and `addStyleTag('[data-ui="scroll"]{overflow:scroll!important}')`. Wanted: `check-theme --scrollbars` that does exactly this and saves `<x>-<screen>-scroll-<scheme>.png`.
- **Rule 2 vs fonts.** Rule says fonts only through `--font`; but `--compare` (reference liquid-glass, `system-ui` => Noto Sans here) flags 250+ hooks as moved as soon as the first *installed* font in your stack differs in width (my first run: Lucida/Verdana fall to Liberation Sans). Working recipe: finish the stack with `system-ui` *before* `sans-serif`, and keep `--fw-*` at defaults. Same for `--mono`: end with `ui-monospace`. Not written in the guide.
- **Weights are not free.** The guide says range 400 to 800 "keep text from wrapping", but compare fails on any weight change that widens text (any `font-weight` hook rule). Lucida Grande only has 400/700, so I kept the defaults.
- **Sec. 3 "striped-row state"** is `data-alt`, only on the inbox. Guide implies generic.
- **`--sel-bg` is described as "selected nav fill"** but base uses it for tabs, options, tiles, palette items, bulk clusters, files, steps, tile selection, with `--text` on top (see tokens). The guide should say "every selected surface" and that `--text` must pass on it.
- **`--glass-strong` is the dialog fill** and `--dialog-bar` the footer; the guide lists both only in "extras". Dark dialogs failed (text-3 on `#4a4d54`) because the guide says text-3 must pass on `--surface` and chrome, not on `--glass-strong`.
- **`--tint-fill` gradient rule** says every stop must pass with `--on-accent`; it does not cover buttons that set their own `color`. Both are possible; say so.
- **Hover rules: `background` shorthand resets `background-color`.** A hover rule `background: <gradient>` sets the colour to transparent, and the check tool then measures the pinstripe/parent behind it (looked like contrast 1.3 on a button). Use `background-image:` in hover rules. Rule 12's "needs opaque background-color" is easy to violate by accident this way.
- Sec. 10 Status: lists aqua as "styles the inbox only"; stale after this work. `settings-ai`, `settings-appearance` are named in the screens list but `check-theme` screen names are file names (`settings-ai`), which the guide does say only in the example.
- `--pressed-filter` default `brightness(.94)` stacks with a theme's own `:active` rule; set it to `none` when you write your own pressed look.

## 4. Check-tool problems

- **Cannot see scrollbars** (see 3). Biggest gap for this theme.
- **`--states` forces `:focus`, not `:focus-visible`.** A theme that styles the ring with `:focus-visible` shows no ring in the forced-focus shots, and the screenshot `*-states-*.png` only shows hover on the first inbox row. To see all states I wrote a scratch script (CDP `forcePseudoState` + `data-focused`). Suggest the tool force both, and screenshot the buttons it forced.
- **`--states` sample is small on dialogs** (4 buttons): ai-confirm/confirm only test footer buttons; tabs/segmented/toggle/checkbox/radio are never forced.
- **Forced-state check uses a layer model**: a transparent `background-color` falls through to parents (my hover bug above), so the number reported (e.g. 1.32) is not what the user sees. The message does not say "no opaque bg on this element".
- **`--compare` default reference is liquid-glass**; font differences alone fail it (see 3). A `--compare --font-neutral` (set `font-family` identical in both) would separate font width from real layout moves.
- Settings-appearance renders **no theme cards** in `check-theme` (the grid is filled by JS that needs `switch.js`, which the tool stubs). `[data-ui="theme-card"]`, `theme-swatch`, `source`, `use` button styling is **unverified** for every theme.
- The side-by-side filename is `<x>-<screen>.png`; the old `<x>-side-by-side.png` in the folder is stale. Fine but confusing.
- Output dir arg works well (`screenshots/themes/aqua`); there is no flag to silence the 30+ per-state lines, I redirected to log files.
- Shortcuts screen: contrast measured 3.7 on a footer "or" label because the 1px grey rim of the neighbouring keycap is inside its sampled box (rim `#7d7d7d`). Sampling includes neighbours' 1px borders; lighten rims.

## 5. Tips and tricks

Order that worked (about 3 iterations):
1. Read THEMING.md, `base.css`, `_starter.css`, `prr.css` fully; run the *old* theme on all screens first and save the logs (the failing hooks tell you which base rules paint `--sel-bg`/`--text`).
2. Write tokens + gel gradient vars first, then the hook skin grouped by screen. Do the "selected = deep blue + white" treatment once with a big `:is(...) :not(chip,forge,keycap...) { color: inherit }`.
3. Run all screens with `--states --compare`; fix with tokens; then look at **full-size per-mode PNGs** (the 2880px side-by-side is downscaled and hides gloss/gel).
4. Zoom crops (PIL `resize` x3) of buttons, bars and scrollbars; compare with a real reference crop at the same scale.

Specifics:
- **Gel recipe that is clearly visible at 24 to 28px:** 4 stops with a hard split: `#fff 0, #efefef 49%, #bfbfbf 50%, #e4e4e4 100%` (light), `#54585f, #484b52, #26282c, #3b3e44` (dark), plus `inset 0 -4px 5px rgb(255 255 255/.8)` glow and `inset 0 1px 0 #fff`. A 3 to 4 % split is invisible (reported "too subtle"); 25 % luminance difference between halves reads as gel.
- **Dark text on light-blue gel is authentic** (Aqua default button) and gives 6+:1 on every stop; white-on-gel needs top stops <= `#2a68d0`.
- **Tall elements: do not use a % split** (a chat bubble with a hard 50 % line cuts through text). Use a fixed-height highlight band (`... 0 12px, transparent 12px`).
- Gloss on tinted chips: stack a translucent top-half layer (`linear-gradient(180deg, rgb(255 255 255/.6) 0 50%, transparent 50%), var(--x-bg)`) over the status background colour; keep `background-color` set.
- Tick/step glyphs in a status circle: do not put the shine radial under the glyph; the pixel sampler sees the pale highlight (1.5:1). Flat deep gradient + white glyph passes in both modes.
- Candy dots from the decoration slot: 6 `radial-gradient` layers with `background-size`/position, `closest-side` circles ending in `transparent`; no extra elements needed.
- Scrollbar thumb: `border` + `border-radius` + 90deg gradient (dark edge, light centre band). Track: 1px left edge line. Works on `::-webkit-scrollbar-thumb:horizontal` with 180deg.
- Pinstripe: `repeating-linear-gradient(0deg, a 0 2px, b 2px 4px)` on `app.body` + `background-color` (opaque fallback). Reuse for dialogs and sidebars (tinted).
- Fonts: stack `"Lucida Grande", "Lucida Sans Unicode", Verdana, system-ui, sans-serif`; the browser then picks `system-ui` here and `--compare` prints 0.
- Sources used: Wikimedia Commons "Firefox 3.0.3 running on Mac Tiger" and "DrJava on OS X" (traffic lights, unified toolbar, gel buttons, blue scrollbar, segmented tabs); `Special:FilePath` works when the API rate-limits (shared agent traffic).
- Pitfall: `outline` on `:focus-visible` plus a `border-radius: 999px` gives a pill-shaped glow in Chrome; fine, no `box-shadow` needed.
- Pitfall: `[data-ui="dialog"]` in base has backdrop-filter; set `backdrop-filter: none` when the dialog is an opaque pinstripe window (otherwise contrast measuring includes blurred page behind).
- Pitfall: `color: inherit` inside selected rows also recolours status text; re-add the pale green/red for `ci`, `size.added/removed`, `stat-*` after it.

## Real-app matrix round (M10 WP7)

- cmdk puts `data-disabled="false"` on every palette item and base reads `[data-disabled]` as disabled: the current palette row lost its blue. Fix in the theme (four `:not([data-never])`); better in base (`[data-disabled]:not([data-disabled="false"])`) or in `Palette.tsx`.
- `write.css` dims the disabled verdict option with `opacity: .55`, which defeats `--disabled-fg`. Theme sets `opacity: 1` on it; better to drop the opacity in structure.
- Tokens: `--on-bad-fill` (dark glyph on the light dark-mode `--bad`), `--disabled-fg` must reach 4.5:1 on the mid-grey half of a gel (stepper).
- Outline chips inside a blue selected inbox row become white pills (same as options, files, clusters).
- Dark avatar gloss of .18 white lifted the reviewers row to 4.4:1: .06.

## Counts

| Type | Count |
|---|---|
| Hook missing / unclear / awkward | 8 |
| Token missing | 7 |
| THEMING.md wrong / silent / confusing | 11 |
| Check-tool problems | 8 |
| Tips and tricks | 13 |

Not verified: theme cards in settings-appearance (empty in the tool), scrollbars on the real screens (checked on a forced-overflow render only), real Lucida Grande metrics (not installed; fallback `system-ui`).
