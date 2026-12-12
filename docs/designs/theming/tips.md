# Theming reference: tips and tricks for AI theme authors

Back to [THEMING.md](../THEMING.md).

Contents: [Detailed rules](#detailed-rules) | [Fonts](#fonts-and-the-fallback-width-test) | [Flat themes](#flat-themes-what-to-override) | [States](#states) | [Scrollbars](#scrollbars) | [Tips](#tips-and-tricks-for-ai-theme-authors) (order of work, real values, zoom, contrast, patterns, pitfalls, what not to do) | [Tips from adoption](#tips-from-adoption-round-2) | [Skeleton theme file](#skeleton-theme-file)

New tip? See "How to add a finding" in [THEMING.md](../THEMING.md#how-to-add-a-finding). Keep tips as one line: problem, fix, theme.

## Detailed rules

The hard rules are in [THEMING.md](../THEMING.md#hard-rules). Details:

**May change:** `color`, `background` (colour, gradient), `border-color` (also per side), `border-radius`, `box-shadow` (including inset rings), `outline` (colour, style, and width through `--focus-width`), `filter`, `backdrop-filter`, `font-family`, `font-style` (italic comments), `text-decoration`, `opacity` on **non-text** elements, `::before`/`::after` in the slots of [hooks.md](hooks.md#slots-and-allowed-pseudo-elements).

**Must not change:** `display`, `position`, `margin`, `padding`, `width`, `height`, `gap`, `grid-*`, `flex-*`, `overflow`, `border-width`, `font-size`, `line-height`, `text-transform`, `transform`. Do not hide anything (`display:none`, `opacity:0`, `font-size:0`). Do not change text.

1. **Target only** `[data-prr]`, `[data-ui]`, `[data-text]`, state attributes and tokens. No classes, tags or ids.
2. **Light and dark both required**, tested separately. Dark is a design, not an inversion.
3. **Contrast: text is at least 4.5:1 against the real pixels behind it**, in both schemes, including hover, active, focus, the line-number gutter and **selected diff lines**. Gradients: every stop, and the hover filter.
4. **Glass, blur and gradients on chrome** (bars, sidebar, bulk bar, floating panels, buttons, dialogs). A panel container may carry a subtle gradient; rows, cards, fields, diff and code stay solid.
5. **A gradient needs an opaque `background-color` on the same element** (the fallback under see-through stops). The check warns when it is missing. The `background` **shorthand resets the colour**: in hover rules use `background-image`.
6. Under blur: fall back to `--glass-solid` for `prefers-reduced-transparency` and `prefers-contrast: more` (base does it for its own rules; repeat it for yours).
7. **No remote CSS**, no required images, and **no vendor logos, fonts or images** (decision 205; `check-theme-assets.mjs` fails on `@font-face`, `@import`, external `url()` and large or text-carrying inline SVG). Small inline SVG data URLs for grain or dither are fine.
8. **Borders**: set `border-color` and `border-radius`, never width or style. Boxes with structural borders (the width is fixed, you paint the colour): radio 2px; draft, tile, list, finding, thread, files filter, `bulk.confirm.targets` 1px; finding left edge 4px; tab bottom edge; list header and row dividers. An inset `box-shadow` starts **inside** that border, so a bevel looks 1-2px deep. For a 3D bevel set `border-color` per side (top-left / bottom-right) and add a 1px inset line.
9. **Hover on every list-like hook**, not only buttons. Base has none; add them: inbox row, `nav-item`, `tab`, `palette-item`, `option`, `theme-card`, `review.files.file`, `bulk.clusters.item`, bulk table rows (exclude held), `segment`, `chip` (filter), `draft`, findings, `button` per variant. Change only background, colour, box-shadow or `filter`; never size, position or `transform`. Exclude `[data-current]` and `[data-disabled]`. One hover rule **per button variant**, so one variant's hover never overrides another (the starter shows it). A single 8% overlay colour for all neutral items is the easiest consistent recipe.
10. **Focus**: the theme owns `:focus-visible`. The starter has the rule. **Do not set `border-radius` in it** (it reshapes pills and rows). Any ring is allowed (glow, inset, dotted). The ring on a rounded element follows its radius.
11. **`data-variant="approve"` and `"ai"` look like the default button unless you style them.** Do it with colour, background and a ring. Base does not apply the AI rule for you.
12. `data-author="ai"` content keeps **one AI hue** ([hooks.md](hooks.md#data-author-who-wrote-it)). It is a recommended convention, see THEMING.md.
13. **Weights and tracking: leave `--fw-*` and `--ls-*` at the defaults** (400 500 600 650 700). See the next section.

## Fonts and the fallback-width test

- **Weight rule (hard).** The safe weights are the default `--fw-*` values from `prr.css`: **regular 400, medium 500, semibold 600, heading 650, bold 700**, and the default `--ls-*`. Any other weight is unsafe: the width of a text box depends on **which font faces the reader has installed**. A 600 or 650 that passes on your machine may pass only because the fallback font has just 400 and 700; on another machine it is wider and wraps. If you change a weight anyway, `--compare` must pass **both with and without `--block-fonts`**, and you must check the `fonts used` line ([tools.md](tools.md#reading-the-output)). Prefer **colour** for emphasis.
- Keep `--fw-*`, `--ls-*` and `font-weight` at their defaults on any text whose box size comes from its content. A weight change is fine only where `--compare` still reports 0 in both runs, for example a fixed-width cell.
- Put bold on the title hook, not on a container: a bold `card-header` widens its unbolded siblings.
- **Font stacks**: a web font may come first, but end with a fallback of similar width: `"Inter", system-ui, sans-serif` and `"JetBrains Mono", ui-monospace, monospace`. Do not list a face that exists on the machine but not in the reference (it moves boxes). Browsers fake a missing bold, which is wider.
- Use installed fonts. Never rely on one font being present.
- Run `--compare --block-fonts`. It aborts every font download so the fallback renders. Text must not wrap, clip or push neighbours.
- A first-choice font that **is** installed locally will move boxes against the reference. That is a real finding: pick a fallback with the same metrics, or drop it.
- Mono stacks must keep the reference line height (a taller mono moves bulk and inbox).
- Real adwaita bold (`--fw-semibold` / `--fw-heading` at 700) is only allowed under this caveat: it passed `--compare` in both runs.

### Rounding the toolbar and list as one card

`inbox.content` wraps list + preview; `inbox.center` wraps toolbar, next-up, list and bulk bar and clips its children. Put radius, background and shadow on one of them and leave children square:

```css
[data-prr="inbox.center"] { background: var(--surface); border-radius: var(--r-lg); box-shadow: var(--shadow-card); }
```

## Flat themes: what to override

Base is glass-flavoured: "complete" means glass. A flat theme sets the tokens, then overrides these. Tokens first:

| Token | Flat value |
|---|---|
| `--gloss` | `linear-gradient(transparent, transparent)` |
| `--blur` | `none` |
| `--rim-hi` `--rim-lo` | `transparent` |
| `--edge-low` | `transparent` (flattens field, segmented, toggle, search, meter in one line) |
| `--dialog-blur` `--scrim-blur` | `none` (otherwise a flat theme still blurs 40px and 7px) |
| `--dialog-bg` | a plain surface (dialogs read `--glass-strong` otherwise) |
| `--file-header-shadow` | `0 0 0 1px var(--hairline)` |
| `--composer-bg` | `var(--field)` |
| `--seg-on` (+ `--seg-on-fg`) | a flat colour |
| `--sel-ring` | `transparent` for a fill-only selection |
| `--shadow-card` `--bar-shadow` `--glass-shadow` | rings, no big drops |

Then rules for the glass bits base still draws. `review.files`, `bulk.clusters`, `review.drafts`, `review.viewer.file-header`, `chat.file-header` and `chat.drawer.composer.input` are glass in base: each needs its own `background`, `box-shadow`, `border-radius` and `backdrop-filter: none` (set both `backdrop-filter` and `-webkit-backdrop-filter`, or at least the standard one in Chrome).

| Base rule | Why a flat theme overrides it |
|---|---|
| `[data-ui="dialog"]`, `[data-ui="scrim"]` | blur (if you did not set the tokens), radius, shadow |
| `review.files`, `bulk.clusters` (glass panels, radius `--r-xl`) | flatten, or set `--sidebar-fill` and the radius |
| `review.drafts`, file headers, `chat.drawer`, composer | flatten |
| `[data-ui="segmented"] [data-selected]` | gradient from `--ctl-top/--ctl-bot`; set `--seg-on` |
| `[data-ui="toggle"]` and `::after` | inner shadows, white thumb gradient |
| `[data-ui="field"]`, `search` | neumorphic inner shadow (`--edge-low`) |
| `[data-ui="inline-comment"]` | raised card with shadow |
| `[data-ui="tile"]`, `card` | shadow level (`--shadow-card`) |
| `[data-ui="message"]` | bubbles: me uses `--tint-fill` (a loud primary blob); set `--bubble-me-*` |
| `[data-ui="tab"][data-current]` | all-round pill ring; an underline needs `box-shadow: inset 0 -2px 0` and the tab bottom border colour |

## States

The mocks show no disabled, empty, loading, error or focus state, so `states.html` does. Style it and check it (`check-theme <file> states --states`).

| Section | Content | Hooks |
|---|---|---|
| Disabled | each control, enabled next to disabled: button (default, primary, ghost, danger, ai, soft), field, search, checkbox, radio, toggle (on/off), segmented, option, tab, chip, palette-item, nav-item | `data-disabled` |
| Empty | inbox, findings, search, chat | `data-ui="empty"` with title, hint, optional action |
| Loading | progress bar, skeleton rows, a "Loading" status | `progress` + `progress-fill`, `skeleton`, `status-text` |
| Error | notice, banner, invalid field | `notice` tone `bad`, `banner` tone `warn`, `field` `data-invalid` + `field-error` |
| Focus | button, field, row with a static focus | `data-focused` |
| Scrollbars | a 260x120 `data-ui="scroll"` box that scrolls both ways | [Scrollbars](#scrollbars) |

**Base defaults** (so a theme with zero state rules is readable):

| State | Base default |
|---|---|
| `[data-disabled]` | `color: var(--disabled-fg, var(--text-3))`, `cursor: default` |
| filled disabled controls (button, field, search, chip, option, tab, palette-item, segment, checkbox, radio, toggle) | `background: var(--disabled-bg, var(--surface-3))`, no `background-image`, no shadow, no filter, `opacity: 1` |
| disabled + hover/active | the same look (one notch more specific than a theme's `:hover`) |
| disabled nav-item | transparent, muted text |
| `[data-ui="empty"]` | hint `--text-2`, title (`b`, `h3`) `--text` |
| `[data-ui="skeleton"]` | `--surface-3`, `--r-sm` |
| `[data-ui="field-error"]` | `--bad` |
| `[data-invalid]` | an **outline** `var(--focus-width) solid var(--invalid-ring, var(--bad))`, offset 1px. A box-shadow on the field cannot hide it; a focus outline replaces it while focused |
| `[data-focused]` | `outline: var(--focus-width) solid var(--focus)`. A plain row (no `data-ui`) also gets `border-radius: var(--r-row, var(--r))` at zero specificity so the ring follows a radius |
| disabled toggle | track `var(--toggle-disabled-bg, var(--disabled-bg, var(--surface-3)))`, thumb `var(--thumb-disabled, var(--disabled-fg, var(--text-3)))`, no shadow or image, also when checked |
| selected diff line | context: `--diff-sel` fill. Add / del: keep tint, overlay `--diff-sel-layer`. All: inset bar `--diff-sel-bar` |

How to theme each: set `--disabled-fg` and `--disabled-bg` (one pair covers all controls), or write per-kind rules above base's weight (they use `:not([data-never])`; repeat that to win). **Disabled rules may need extra specificity to beat your variant rules**: a `[data-ui="button"][data-variant="ai"]` background beats base's disabled look. Pattern: `[data-ui="button"][data-variant][data-disabled]`. **Disabled is never `opacity` on text**: dimmed text fails contrast. Mute the colour instead (an etched or engraved look is a text-shadow and a colour). If your starter copy still has an old `[data-ui="button"][data-disabled] { opacity: .6; }` line, delete it.

Forced `data-focused` makes the composer on `chat` look focused in every screenshot. That is expected.

## Scrollbars

Every `[data-ui="scroll"]` gets, from base:

```css
scrollbar-width: var(--scroll-width, thin);
scrollbar-color: var(--scroll-color, var(--scroll-thumb, var(--border-strong)) var(--scroll-track, transparent));
```

| Want | Do |
|---|---|
| a coloured thin bar | set `--scroll-thumb` and `--scroll-track` |
| width | `--scroll-width: auto` or `thin` (standard property) |
| a styled bar (gel thumb, arrows, border, rounded ends), overlay or `::-webkit-scrollbar` | set **both** `--scroll-color: auto` **and** `--scroll-width: auto`, and write `::-webkit-scrollbar`, `-thumb`, `-track`, `-button`, `-corner` rules on `[data-ui="scroll"]` |

- `--scroll-color` otherwise takes the **full `scrollbar-color` value**: `"thumb track"`, for example `--scroll-color: #888 transparent`.
- Why both: Chrome ignores every `::-webkit-scrollbar` rule while `scrollbar-width` **or** `scrollbar-color` is not `auto`. Set only one and your pseudo-element rules do nothing, and nothing says why.
- Classic bars are **16px** and take layout width inside the scroll region (thin bars are about 8px). Check it with `--scrollbars`; do not rely on a headless screenshot.
- `--scrollbars` launches Chrome without `--hide-scrollbars` (automatic on screen `states`). The mocks' real screens hide their bars otherwise.
- Look at `states` (`#scrollbars`): one box that scrolls both ways, so you see the corner too.
- Arrow buttons and dithered tracks: draw them with data URIs, one set per mode (no `light-dark()` inside a URI).

## Tips and tricks for AI theme authors

Distilled from 11 themes. Concrete values included.

### Order of work

1. Read THEMING.md, `base.css`, `_starter.css`, `prr.css`. **Re-read `base.css` before your final run**: it changes.
2. Run the starter (or your first draft) on **all screens** and keep the logs. The failing hooks tell you which base rules paint what.
3. Write the **whole token block first**, light and dark. Tokens give about 85% of the look.
4. Run all screens. Look at the base result **before** writing a rule. Write rules only for what the picture shows is wrong.
5. Then rules per screen: widgets, chrome, inbox, review, chat, bulk, dialogs, settings, scrollbars.
6. Then `--states --compare`, then `--block-fonts`.
7. Then 2-3 look-and-fix passes on the **per-mode 1440x900 PNGs**, not the side-by-side.
8. **Test every screen.** `chat`, `review`, `confirm` and `bulk` hold the worst pixels (gutters, selected lines, held rows, bubbles). Inbox passes while chat fails.

Tokens-only plus a few rules usually gets exit 0. A weight or tracking override is the usual cause of a failing `--compare`.

### Source real values

Best to worst:

| Source | How the authors used it |
|---|---|
| The product's published CSS custom properties | `curl` the page, list `href=...css`, concatenate, `grep -o '\-\-color-[a-z0-9-]*:[^;}]*' \| sort -u`. Linear (`static.linear.app/web/_next/static/css/*.css`) gave exact light and dark ladders, hairlines, accent, weights (510/590/680) and radii. Cursor (`cursor.com` `--color-theme-*`) and Raycast (raycast.com CSS) the same |
| npm design-system tarballs | `npm view <pkg>`, download `registry.npmjs.org/<pkg>/-/<name>-<ver>.tgz` into a **new empty directory**; `dist/es/styles/variables-primitive.css` and `-semantic.css` hold light and dark values (ChatGPT: `@openai/apps-sdk-ui`) |
| Source repos, raw URLs | GNOME: libadwaita `src/stylesheet/_colors.scss`, `widgets/_buttons.scss`, `_switch.scss`, `_entries.scss`, `_lists.scss`, `_dialogs.scss` (GitLab raw URLs, no auth; the source says buttons are **bold**, see the font weight rule above). KDE: Breeze `colors/BreezeLight.colors` and `BreezeDark.colors` (`invent.kde.org/plasma/breeze/-/raw/master/colors/`). Gmail: material-web `tokens/versions/v0_192/_md-sys-shape.scss`, `_md-ref-palette.scss` (shape and role structure; do not hunt for screenshots). Win95: 98.css v0.1.20 source (bevels, dotted focus, emboss on disabled, scrollbar arrows, 2px dither; read it with a line break after each `}`) |
| Reference screenshots | Wikimedia Commons (`Special:FilePath/<file>` works when the API rate-limits; the API `action=query&prop=imageinfo&iiprop=url` gives real Plasma 6 screenshots, Win95 dialogs, Aqua "Firefox 3.0.3 running on Mac Tiger"). Convert webp to png before `Read` |
| Memory | last resort; mark values as estimated in the file header |

Write a **Sourced vs estimated** note in the theme's header comment. Live-product screenshots are often login-gated; the CSS is enough.

Pitfall: **a product grey may fail 4.5:1.** Linear's light `--text-3` (#6f6e77) failed on grey surfaces and was darkened to #63626b. Discord's `#808080` disabled grey is 3.8:1 and was darkened to #4a4a4a. Darken until it passes; keep the true brand colour only for non-text fills (progress, switch track, selection ring).

### Zoom and probe

- The 2880px side-by-side hides rings, gel and 2px markers. Use the per-mode PNGs.
- Write a 25-line scratch Playwright script that screenshots an element at `deviceScaleFactor: 2` with `clip`. It found marker and gel problems in minutes.
- Probe pseudo-elements: `getComputedStyle(el, '::before').width`.
- Check the picker for real: `settings-appearance.html?theme=<id>&mode=dark` through the real `switch.js` (it needs the theme in `manifest.js`).
- Write scripts with `Write`/`Edit` only (no heredocs, no shell redirects); running `node` loops is fine. Keep them in your per-theme scratch folder.

### Keeping contrast

| Trap | Rule |
|---|---|
| **Dark selected tint decides status contrast** | KDE: Breeze `#1e5774` dropped amber and red status text to 3.3-3.6:1 (file letter `M`, "Request changes", grey cell text in the current table row). A darker tint (`#183f54`, row-current `#14323f`) fixed all of it and still reads as Plasma blue. Pick the dark tint first, then derive the status colours |
| **Gutter and selected diff lines** | `--text-3` that passes on `--surface` fails on the 18% add/del gutter (4.0-4.4) and on selected lines. Set `--gutter-text: var(--text-2)` (or `--gutter-text-on-tint`), define `--gutter-add/-del`, or lower the mix. Dark numbers: `--text-2` on the strong tint. Dark comments on added lines need a lifted `--syn-cm` (Discord `#bcc1c9`; 4.28 otherwise) |
| **Selected diff lines with an ink accent** | with a neutral accent, `--diff-sel` becomes a grey that kills add/del colour and syntax (4.19, 4.23 seen). Base now keeps the add / del tint under selection (overlay `--diff-sel-layer`), so this only concerns context lines: set `--diff-sel` explicitly; with an orange accent a warm neutral tint plus a 2px marker reads better (an orange tint looks red next to deletions); Arc lowered the mix from 16% to 9% |
| **`--text-3`** | it must pass on gutter, selected rows and **dialog fills** (`--glass-strong`), not only `--surface` |
| **Keycaps on washes** | translucent fills fail over a coloured wash. Use near-opaque fills (Arc: `.88` alpha in dark). Define a keycap fill/ring token of your own |
| **Never `opacity` on text** | a keycap at `.8` inside a button dropped 4.6 to 3.3; at `.85` hid a 3.80. Use `color` or a border. Same for disabled text |
| **`color: inherit` in selected rows** | the Aqua "selected = deep blue + white text" trick recolours status text too. Re-add `ci`, `size.added/removed`, `stat-*` colours after it. `--on-sel` alone does not do this: it only sets the selected element's own colour and its children keep theirs (see tokens.md) |
| **On-colour pairs after a token change** | the usual cause of new failures (`--on-accent` vs `--tint-fill`: 2.68 and 1.32 on step numbers and the me bubble in the Gmail first run). Re-run **all** screens. Pairs: [tokens.md](tokens.md#on-colour-pairs) |
| **Tonal primary** (pale fill, dark text) | `--on-accent` is also used by the me bubble and step numbers. Keep `--tint-fill` solid, set the primary button's colours by hook (`--g-tonal`, `--g-on-tonal` private tokens) |
| **`--ok` as a fill** | `--ok` is a text colour; as a tick or done-step fill with white it failed (3.17, 3.18, 3.23, 1.4 in dark). Set `--ok-solid` and `--on-ok-solid` (a deep green), or leave both on their fallback when that passes |
| **Gradients and hover** | check **every stop and the hover**. Arc's gradient passed idle at 4.48 and failed hover (`brightness(1.05)`) at 4.31: darken both stops to about 5:1. A lighter hover can break the white text (Linear: `#828fff` is 2.9:1). A near-white button cannot be darkened or lightened well by `filter`: set a hover `background` per mode (ChatGPT) |
| **Pixel sampler and glyphs** | a shine radial under a tick glyph measures as 1.5:1. Flat deep gradient + white glyph passes in both modes |
| **Pixel sampler and bevels** | a checkbox glyph box contains its own bevel pixels (1.06). Thin bevel, no spill |
| **Backdrop-filter under text** | the check measures the worst pixel of a busy blurred backdrop. Set `backdrop-filter: none` on an opaque window-like dialog (Aqua) |

### Patterns that worked

**Surface maps.**
- GNOME: `--bg` = window, `--surface` = view, `--card` = card, `--raised` = card on view, `--surface-2` = secondary sidebar, `--glass-fill` = window (header bar blends), `--sidebar-fill` = sidebar, `--glass-strong` = dialog. Flatten dark alpha cards by hand: card `#343437` over window `#222226`.
- Discord dark steps: `#1e1f22`, `#2b2d31`, `#313338`, `#383a40`, `#404249`. Chat on `--surface`, sidebars and cards on `--surface-2`/`--raised`, inputs on `--field`.
- **Dark is steps, not inversion**: three or four near steps, a lighter dialog than the page (ChatGPT dark: page `#212121`, dialog `#2f2f2f`; wells inside dialogs take `--surface` for an inset look for free).
- Re-scope tokens inside `[data-ui="dialog"]` to lift cards, fields and buttons in one rule.

**Neutral / ink-accent themes (ChatGPT, Cursor, Raycast).**
- Set `--accent` = `--accent-fill` = the ink. Selection, radios, meters, toggles, progress, steps, checkbox and the primary become one neutral accent. Blue stays on `--focus`, links and syntax. No per-widget rules.
- `--sel-ring: transparent` and a grey `--sel-bg` give a soft selection everywhere in one line.
- Cursor/near-monochrome: set `--accent-bg` neutral and override `--check-bg`, the option ring (`--radio-dot`) and the meter fill with `--text` / `--accent-fill`.
- Links turn ink: set `--link`.

**Flat, sheen-free recipe.** `--gloss` none, `--blur: none`, `--rim-*` transparent, `--edge-low` transparent, `--dialog-blur: none`, `--scrim-blur: none`, shadows as `0 0 0 1px var(--hairline)` rings. Three flat steps per variant for buttons (rest, hover, active) as flat hex, not filters. Flat work order: tokens, then the list above, then per screen.

**Gloss/gel recipe (Aqua).**
- Four stops with a hard split: light `#fff 0, #efefef 49%, #bfbfbf 50%, #e4e4e4 100%`; dark `#54585f, #484b52, #26282c, #3b3e44`. Add `inset 0 -4px 5px rgb(255 255 255 / .8)` and `inset 0 1px 0 #fff`.
- A 3-4% split is invisible ("too subtle"); a 25% luminance difference between halves reads as gel.
- Tall elements (a chat bubble): no `%` split (the line cuts the text). Use a fixed-height band: `... 0 12px, transparent 12px`.
- Chips with a gloss: stack `linear-gradient(180deg, rgb(255 255 255 / .6) 0 50%, transparent 50%), var(--x-bg)` over the status colour, with `background-color` set.
- Dark text on light-blue gel is authentic and passes (6+:1). White on gel needs top stops `#2a68d0` or darker.
- Candy window dots: paint them on the **lights slot** `app.topbar.lights` and set `--topbar-lights-w`: six `radial-gradient` layers with `background-size`/position, `closest-side`, ending in `transparent`. The slot reserves room, so they no longer overlap the brand mark.
- Pinstripe: `repeating-linear-gradient(0deg, a 0 2px, b 2px 4px)` on `app.body` **plus** `background-color`. Reuse tinted on dialogs and sidebars.
- Scrollbar thumb: `border`, `border-radius`, a 90deg gradient (dark edge, light centre band); `:horizontal` uses 180deg.

**Bevel kit (Windows 95).**
- Four inner lists cover most of it: raised, sunken, field (deep sunken), window. Define them once as private `--bv-*` custom properties; four colour tokens (`--w-hi/face/shadow/frame`) recolour all of them for dark.
- Dark: the **same** navy `#000080` for title bars and selection; move the ramp (hi `#707070`, face `#565656`, shadow `#1c1c1c`, frame `#000`, button `#404040`). Text-colour accents go light in dark; fills stay navy.
- Sunken fields with opaque children (diff, messages, findings): inset shadows are hidden under opaque children. Use **outer** bevels: `-1px -1px 0 frame, -2px -2px 0 shadow, 1px 1px 0 face, 2px 2px 0 hi`. Needs a 2px gap to the neighbour (the app has it).
- Structural borders: `border-color: shadow hi hi shadow` plus a 1px inner line. A radio with per-side `border-color` and `border-radius: 50%` gives a 3D circle.
- Selected without colour: a 2px dither `repeating-conic-gradient(var(--w-dith) 0 25%, var(--w-btn) 0 50%) 0 0 / 2px 2px` (segment, option, tile, current nav item). It is opaque, so the sampler is fine.
- Checkbox: `--check-bg: var(--field)` gives the white box with a black tick (the tick colour `--check-fg` stays dark).
- Radio dot: `inset 0 0 0 3.5px var(--field), inset 0 0 0 9px var(--w-ink)`.
- Toggle: a sunken slot with a raised square thumb; navy slot = on.
- Progress: `repeating-linear-gradient(90deg, transparent 0 8px, var(--field) 8px 10px)` over `background-color: navy` on `option.meter.fill` and the progress fill (`progress-fill:not([data-tone])`).
- Title bar is solid navy (gradient is Win98). Cards with and without a header share `card`: tell them apart with `:has(> [data-ui="card-header"])`.
- Do not use tooltip yellow for neutral bands (reads as warn): a sunken silver strip is calm.
- Scrollbar arrows and the dither track need data URIs, one per mode.

**Selection patterns.**

| Theme | Current | Selected (ticked) | Notes |
|---|---|---|---|
| Discord | grey fill + blurple pill (marker tokens) | blurple tint (`--row-selected`) | posted and own comments stay neutral grey |
| Linear | neutral fill + thin accent rule | tinted accent fill | option / theme card: 1px accent ring; user bubble neutral so Send is the only solid indigo |
| Cursor | warm neutral tint + 2px orange marker | same family | marker on diff lines through the gutter cell's `box-shadow` |
| Gnome / KDE | `--sel-bg` fill | row tint | KDE checkbox is a neutral frame with a text-coloured check, no fill |
| Win95 | navy fill, white text | dither | recolour children with one `:is(...)` list per row type |
| Aqua | deep blue + white | same | `color: inherit` pitfall above |
| ChatGPT | grey fill, no ring | same | `--sel-ring: transparent` |

Use `--current-rule-w: 3px` (or 2px) for a left rule; `border-radius` on the marker gives a pill. The marker also shows on the top-bar nav: set `--current-rule-w: 0px` on `app.topbar.nav.item` to keep it off there.

**AI hue and tint.**
- Pick the AI hue **first** and keep it far from the accent: Arc used azure `#2461ee` for AI because brand blue `#3139FB` is too close to violet; Linear: orchid vs indigo accent; Raycast: blue for AI.
- Then move the syntax keyword off the AI hue (teal; Linear) so code does not look like AI content. Avoid the AI hue in avatars, washes near chrome, syntax.
- Tinted AI: use `color-mix(in srgb, var(--ai) N%, transparent)` for rings (28-45%), and an `inset 4px 0 0 var(--ai)` left rule for the Discord "embed" cue **on content that has no risk edge**. `--ai-bg` is too strong for large blocks (summary, findings, inline comment): mix it down, e.g. `color-mix(in srgb, var(--ai-bg) 50%, var(--raised))` on a neutral frame. Lighten the dark `--ai-bg` (GNOME `#2f2638`).
- **Findings keep the risk colour on their left edge.** Show AI on a finding with a tint or background (`[data-ui="tile"][data-author="ai"]`), never by recolouring the edge. Win95: findings keep the risk left border; the current finding gets the accent tint with a dotted rect.
- AI button: a normal button with `--ai-btn-bg: var(--ai-bg); --ai-btn-fg: var(--ai)` or an inset ring in the AI hue at 45%. Three or more AI buttons per screen (Ask AI, Start AI review, Open chat) must not be solid.
- **Inbox "Start AI review"** is the solid primary in the theme accent with an `ai-badge` inside. Base draws the badge as a `currentColor` outline; do not fill it purple.
- Chat me bubble: `--bubble-me-bg: var(--accent-bg)` and `--bubble-me-fg: var(--on-accent-bg)` (GNOME) or a neutral `--raised`; otherwise the view has two solid accent elements next to Send. ChatGPT look: assistant message transparent, user bubble `--field`, composer `--field` at a 28px radius.
- **Avoid yellow for neutral bands** (it reads as amber = status): use a sunken grey or `--surface-2`. Amber vs orange: for `--warn` use yellow (`#6b5700` light, `#e3bf3b` dark; Cursor).

**Hover.**
- One overlay for every list-like hook (Gmail: 8% overlay for neutral items; one accent overlay for outlined buttons; one red overlay for danger). Pressed 12%.
- Darken **both** gradient stops for a hover that stays 4.5:1.
- Hover rules per variant; a generic `:active` filter looked wrong on outlined buttons: use an overlay.
- Danger pressed: do not use a blue pressed fill (red on blue fails at 3.4:1).

**Rings and focus.**
- `color-mix(in srgb, var(--ai) 40%, transparent)` works in `box-shadow` for soft tinted rings and is measured fine.
- `outline` on a `border-radius: 999px` element follows the radius (a pill glow): no extra shadow needed.
- Keycap ring through `currentColor`: `box-shadow: 0 0 0 1px currentColor` on a keycap inside a button, with `background: transparent; color: inherit`. Use **inset** rings on keycaps so they never spill into neighbouring text (contrast false positives otherwise).

**Real fonts.**
- Fonts that are not installed render as the fallback: `"Lucida Grande", "Lucida Sans Unicode", Verdana, system-ui, sans-serif` resolves to `system-ui` and `--compare` prints 0. Win95: `"MS Sans Serif", Tahoma, system-ui` is safe on Linux for the same reason. That is exactly why a passing run on one machine proves little: check the `fonts used` line and run `--block-fonts`.
- A mono stack must resolve to the same line height as the reference: KDE had to order `"Hack", "DejaVu Sans Mono"` (same metrics) instead of Noto Sans Mono (17px line vs 14px: 58 hooks on inbox, 150+ on bulk).

**Preference groups (GNOME).** Cards with a header divider, nested rows and hairlines between `:not(:first-child)` rows get close to a preferences group without moving structure. Nested rows inside a card: pick a colour one step off `--card` (private token).

**Private token sets for gaps.** When a theme needs something no token covers (a rim colour, an elevation level, a keycap fill, a gel gradient, tonal primary pair), define private tokens with a theme prefix (`--g-elev-1`, `--w-hi`, `--x-ai-tint`, `--g-gel-*`) and reference them in your rules. Keeps light and dark in one place. Do not wait for a base token.

**Non-text fills.** Progress fill, switch track and selection ring may use the true brand colour (Adwaita `#3584e4` is 3.9:1 with white and would fail as a button fill). Text and primary fills must pass 4.5:1.

### Common pitfalls

| Pitfall | Fix |
|---|---|
| `background` shorthand in a hover rule resets `background-color` to transparent; the tool then measures the stripe behind (1.3 on a button) | use `background-image` in hover rules |
| `--pressed-filter` (default `brightness(.94)`) stacks with your own `:active` rule | set `--pressed-filter: none` when you write one |
| a specificity fight: base `[data-ui="card"]` or `tile` beats a hook rule (Arc: `bulk.detail.summary` is also a card) | raise with `:not([data-never])`, or `[data-ui="banner"][data-prr="x"]`, or `[data-prr][data-prr$="x"]`. Hook rules must come **after** the `data-ui` rules in your file |
| a one-attribute rule loses to base's two-attribute rule (findings notice and settings runs notice are `banner tone="info"`) | repeat the two attributes and add the hook |
| a bare `[data-author="ai"]` rule also paints chat bubbles and avatars | combine it with a kind: `[data-ui="tile"][data-author="ai"]` |
| `a { text-decoration: underline }` underlines every nav item | use `[data-ui="link"]` |
| `span:not([data-ui])` in a title bar also hits segment spans and search labels | target the kinds |
| `color: inherit` in selected rows recolours status text | re-add the status colours after it |
| `--on-sel` set but status text, `ci`, `stat-*`, `size` and cells in the selected row keep their own colours | recolour them in your selected-row rule |
| a base rule you did not know about hits you (dialog blur, scrim blur, file-header drop shadow, gloss, tile selected ring, message tail radii, current-tab ring) | read the flat-theme table above; probe with `getComputedStyle` |
| a field box-shadow "hides" the invalid ring | it cannot: the ring is an outline (`--invalid-ring`) |
| a font installed locally moves `--compare` | see the font weight rule and stack rules above |
| `--compare` passes but the page wraps without the web font | run with `--block-fonts` as well |
| `::-webkit-scrollbar` rules do nothing | set both `--scroll-color: auto` and `--scroll-width: auto` |
| forced `data-focused` on the composer looks focused in every `chat` screenshot | expected |
| `--wash-a/b/c` set but the page is flat | base does not read them; copy the starter's `app.body` rule or paint `app.backdrop` |
| `app.backdrop` invisible | `app.body` is opaque and the backdrop paints above its background: keep `app.body` a flat `--bg` |
| `:focus-visible { border-radius }` reshapes pills | do not set radius in the focus rule |
| `--r-pill` is not only pills | a square theme sets `--r-pill` small (chips, tabs, segments, file rows, palette items) |
| `--ctl-bot` is the **hover fill** of default buttons, not just a gradient stop | keep it a sensible hover colour |
| `--accent-fg` is text on `--accent`, but a checked toggle thumb falls back to it | a light accent in dark mode leaves a dark thumb: set `--thumb-on` |
| `light-dark()` in `filter` | not allowed; use two tokens |
| a changed `@name` still shows the old name | `build-manifest --write` |
| the always-checked drafts checkbox | style `confirm.drafts.item.checkbox` through `--check-bg/-fg` |

### What not to do

- Do not change layout, sizes or font weights/tracking to match a look. Use colour.
- Do not use `opacity` on text, and never `opacity` to dim a disabled control.
- Do not edit `base.css`, `prr.css`, `switch.js`, the archive, or other themes.
- Do not target classes, tags or ids.
- Do not use remote CSS, images, logos or font files (decision 205).
- Do not skip dark mode, or invert light to get it.
- Do not run only inbox: run `all`.
- Do not ship a gradient without an opaque `background-color`.
- Do not rely on one font being installed.
- Do not trust a looks-fine screenshot over the contrast table, and vice versa.
- Recommended conventions (not hard rules, see THEMING.md): do not paint the AI hue on non-AI content, or red on selection; do not give AI buttons a solid fill or make a second solid primary.

## Tips from adoption (round 2)

One line each: problem, fix, theme.

- Cell rows need rounding but `td` is off limits: use `[data-ui="cell"]` with `[data-first]` / `[data-last]` for the edge radii (all).
- Zebra rows on bulk and repos: `[data-alt]` is on every second row of those lists (GNOME, KDE).
- Four settings screens share rules: scope with `[data-screen^="settings"]` instead of four selectors.
- The invalid ring is an outline now: do not repeat `[data-ui="field"][data-invalid]` to beat your field box-shadow.
- A keycap ring at `0 0 0 1px` spills into neighbouring text and fails: make keycap rings **inset** (Aqua, Win95).
- The `progress-fill` plain fill also sits on bulk cluster bar segments: use `progress-fill:not([data-tone])` for the blocks pattern; `option.meter.fill` is the settings meter (Win95).
- To read the worst ratio, check one screen or read the `worst L` / `worst D` summary columns instead of the whole log (all).
- Skip `--on-sel` when it would equal `--text`: the fallback already does it (Raycast, ChatGPT).
- `--ok-solid` and `--on-ok-solid` may stay on their fallback when that already passes (Gmail).
- `--fw-semibold` / `--fw-heading` at the real Adwaita bold (700) only under the weight caveat above: `--compare` with and without `--block-fonts`, and check the `fonts used` line (GNOME).
- Win95 white checkbox with a black tick: `--check-bg: var(--field)`; border via `--check-edge`, radio ring and dot via `--radio-dot`.
- Selected segment text has its own token `--seg-on-fg`: set it with `--seg-on`.
- Line numbers on add/del rows: `--gutter-text-on-tint` (numbers only; the signs stay `--ok` / `--bad`).
- Top-bar window dots: reserve room with `--topbar-lights-w` and paint `app.topbar.lights` (Aqua).
- Inbox Start AI review: solid primary + `ai-badge` outline; do not fill the badge purple (all).
- `data-author` selectors combine with a kind, and the finding risk edge stays the risk colour; show AI with a tint.

## Validation lessons (round 3)

Check these last and in this order, in **both modes**, with `--states --compare` and again with `--block-fonts`:

- **Appearance cards.** Open `settings-appearance` and look at the selected card: the "In use" / "Built-in" chips must keep at least 8px to the card edge. Structure now guarantees it (one fixed column, padding, wrapping); a theme must not add padding-free borders, wider chips or its own `.tc`-like rules that undo it.
- **States screen.** Look at disabled toggles (checked and unchecked), the focused row, field and button (rings follow the radius), invalid and empty. It exposes what the inbox hides.
- **Solid primary.** The primary button must look **solid** in every mode: a fill, not a tint or an outline. A pale accent in dark mode needs a dark `--on-accent`.
- **Keep the AI hue away from the accent.** If `--ai` and `--accent` are near each other, AI comments, chips and the AI button read as selection. Pick an AI hue at least ~60 degrees from the accent.
- **Selection must not hide diff colours.** Selected add / del lines keep their tint; selection is a layer on top. Never write `background:` on `[data-selected]` diff lines; use `--diff-sel-layer` (translucent) and `--diff-sel-bar`. `--diff-sel` is for context lines only.

New tokens, usage:

- `--app-inset: 12px` (window edge to every outer edge) and `--pane-gap: 12px` (between all panes) in `:root`. Unset = classic layout (each pane keeps its built-in margin); set = uniform. To float the panes evenly set **both** (e.g. 8px and 8px), and paint the space between them with `--bg` / `app.backdrop`. Run `--compare`: it copies both tokens, so 0 moves is expected.
- `--diff-sel-layer: color-mix(in srgb, var(--accent) 14%, transparent)` and `--diff-sel-bar: var(--accent)` for diff selection; `--diff-sel` only for context lines.
- `--toggle-disabled-bg` / `--thumb-disabled` for disabled toggles. Do not repeat a disabled toggle rule unless you need a different look (Win95 keeps its bevel).
- Focus rings: do not put the outline on a wrapper. It lives on the element, so set the element's radius (or `--r-row` for plain rows).

## Lessons from the app matrix (M10)

Found by `scripts/check-themes-app.sh` on the real app. Run it on your theme before you call it done (`--themes my.css`, [tools.md](tools.md#app-tools-prr-theme-check-and-the-matrix)).

- **Palette items looked disabled.** cmdk sets `data-disabled="false"` on every enabled item. A rule on `[data-disabled]` hits them all. Use `[data-disabled]:where(:not([data-disabled="false"]))` (base does).
- **Disabled = colour, not opacity.** Dimmed text fails contrast. Use `--disabled-fg` / `--disabled-bg`. The verdict options of the submit dialog used `opacity: .55`; they now use the tokens.
- **Text on a solid `--bad` marker.** `--on-bad-fill` defaults to white in light and near-black in dark. A theme with a dark `--bad` in dark mode sets its own.
- **Layout vs Raycast.** The matrix compares every theme with Raycast. A 1px move on a hook is a failure; fix it with colour, not with a size.
- **Overlays count.** The merge, submit, palette, update and AI-confirm dialogs are matrix screens. Look at the dialog PNGs (`--shots DIR`), not only the inbox.
- **No assets.** A theme with a logo, a font file or a bitmap fails the asset check. Draw with gradients and tiny inline SVG.

## Skeleton theme file

```css
/* @name My Theme */
/* Sourced: <where the values came from>. Estimated: <what you guessed>. */
:root {
  color-scheme: light dark;

  /* page + surfaces */
  --bg:        light-dark(#f6f7f9, #0e1014);
  --surface:   light-dark(#ffffff, #15181e);
  --surface-2: light-dark(#f3f4f6, #1b1f27);
  --surface-3: light-dark(#e5e7eb, #2a303b);
  --raised: light-dark(#ffffff, #1b1f27);  --card: var(--raised);  --field: light-dark(#ffffff, #0e1014);

  /* chrome (flat) */
  --glass-fill: var(--surface);  --glass-strong: light-dark(#ffffff, #1b1f27);  --glass-solid: var(--surface);
  --gloss: linear-gradient(transparent, transparent);  --blur: none;
  --rim-hi: transparent;  --rim-lo: transparent;  --edge-low: transparent;
  --dialog-blur: none;  --scrim-blur: none;
  --sidebar-fill: var(--surface-2);

  /* text and lines */
  --text:   light-dark(#1a1d23, #e8eaee);
  --text-2: light-dark(#3b414c, #c3c8d0);
  --text-3: light-dark(#55606f, #a0a8b4);
  --border: light-dark(rgb(0 0 0 / .09), rgb(255 255 255 / .09));
  --border-strong: light-dark(rgb(0 0 0 / .30), rgb(255 255 255 / .30));
  --hairline: light-dark(rgb(0 0 0 / .14), rgb(255 255 255 / .14));
  --drop: light-dark(rgb(0 0 0 / .10), rgb(0 0 0 / .50));

  /* accent and on-colour pairs */
  --accent: light-dark(#1f5fbf, #6aa8ff);
  --accent-fill: light-dark(#1f5fbf, #2f6fdb);  --on-accent: #ffffff;  --accent-fg: light-dark(#ffffff, #0a1020);
  --tint-fill: var(--accent-fill);  --mark-fg: #ffffff;
  --accent-bg: light-dark(#e3edfb, #1b2f52);  --on-accent-bg: light-dark(#174a97, #b5d3ff);
  --sel-bg: var(--accent-bg);  --on-sel: var(--text);  --sel-ring: light-dark(#1f5fbf, #6aa8ff);
  --focus: light-dark(#0b57d0, #8ab4ff);
  --check-bg: var(--accent);  --check-fg: var(--accent-fg);
  --ok-solid: light-dark(#1b6b34, #1b6b34);  --on-ok-solid: #ffffff;

  /* status and AI (AI hue far from the accent) */
  --ok:   light-dark(#1b6b34, #6fd49a);  --ok-bg:   light-dark(#e1f3e7, #143324);
  --warn: light-dark(#7a4a00, #ffcf87);  --warn-bg: light-dark(#fdf0d5, #38290f);
  --bad:  light-dark(#b3122a, #ffaaa6);  --bad-bg:  light-dark(#fce8eb, #3f1f26);
  --ai:   light-dark(#5b34b5, #d7c6ff);  --ai-bg:   light-dark(#eee8fb, #2c2554);
  --ai-btn-bg: var(--ai-bg);  --ai-btn-fg: var(--ai);
  --ok-fill: light-dark(#2e9e52, #34c25f);  --warn-fill: light-dark(#e09a1c, #f2aa30);  --bad-fill: light-dark(#d9434a, #ee5a5a);

  /* controls, rows, states */
  --ctl-top: light-dark(#ffffff, #232833);  --ctl-bot: light-dark(#f3f4f6, #1d222b);  --ctl-base: var(--ctl-bot);
  --ctl-shadow: 0 0 0 1px var(--hairline);  --tint-shadow: none;
  --row-hover: var(--surface-2);  --row-current: var(--accent-bg);  --row-selected: light-dark(#eef3fc, #17243d);
  --current-rule-w: 3px;
  --disabled-fg: var(--text-3);  --disabled-bg: var(--surface-3);
  --scroll-thumb: var(--border-strong);

  /* diff */
  --diff-add: light-dark(#e2f6e9, #10301f);  --diff-del: light-dark(#fde7e8, #371a1f);
  --diff-add-strong: light-dark(#b0e6c4, #1f6038);  --diff-del-strong: light-dark(#f6babf, #722d34);
  --diff-hunk: light-dark(#eef1f6, #1a2030);  --gutter: light-dark(rgb(0 0 0 / .04), rgb(255 255 255 / .04));
  --gutter-text: var(--text-2);  --diff-sel: light-dark(#e6edf9, #1c2a47);
  --syn-kw: light-dark(#a1239b, #f09ae8);  --syn-str: light-dark(#0a6b3d, #8fe0b0);
  --syn-fn: light-dark(#1c4fc4, #8fb4ff);  --syn-cm: light-dark(#475365, #a6b2c6);

  --forge-gh-bg: light-dark(#24292f, #e6edf3);  --forge-gh-fg: light-dark(#ffffff, #1b1f24);
  --forge-bb-bg: light-dark(#0c55cc, #6aa2ff);  --forge-bb-fg: light-dark(#ffffff, #06163a);

  --shadow-card: 0 0 0 1px var(--hairline);
  --bar-shadow:  0 0 0 1px var(--hairline);
  --glass-shadow: 0 0 0 1px var(--hairline), 0 6px 16px var(--drop);
  --shadow: 0 0 0 1px var(--hairline), 0 16px 40px var(--drop);
  --scrim: light-dark(rgb(0 0 0 / .25), rgb(0 0 0 / .55));

  --font: system-ui, -apple-system, "Segoe UI", sans-serif;
  --mono: ui-monospace, "SF Mono", Menlo, Consolas, monospace;
  --r-xs: 3px; --r-sm: 4px; --r-row: 6px; --r: 6px; --r-md: 8px; --r-lg: 10px; --r-xl: 12px; --r-pill: 6px;
}
:root[data-theme="light"] { color-scheme: light; }
:root[data-theme="dark"]  { color-scheme: dark; }

/* the theme owns focus: no border-radius here */
:focus-visible, [data-focused] { outline: var(--focus-width) solid var(--focus); outline-offset: var(--focus-offset); }

/* chrome */
[data-prr="app.topbar"], [data-prr="app.hintbar"] { background: var(--glass-fill); box-shadow: var(--bar-shadow); border-radius: var(--r-md); }

/* buttons: one hover rule per variant; AI is tinted, not solid */
[data-ui="button"][data-variant="primary"] { background: var(--tint-fill); color: var(--on-accent); }
[data-ui="button"][data-variant="ai"] { background: var(--ai-btn-bg); color: var(--ai-btn-fg); }
[data-ui="button"][data-variant="primary"]:hover:not([data-disabled]) { filter: brightness(1.08); }

/* flat overrides of base glass (see "Flat themes") */
[data-prr="review.files"], [data-prr="bulk.clusters"], [data-prr="review.drafts"],
[data-prr="review.viewer.file-header"], [data-prr="chat.file-header"], [data-prr="chat.drawer.composer.input"] {
  backdrop-filter: none; -webkit-backdrop-filter: none;
}
/* ...then add rules ONLY for what the screenshots show is wrong. */
```

Copy the full block (and the rest of the hook skin) from `themes/_starter.css`: that file is the working base.
