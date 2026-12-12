# Findings: win95 theme (all main screens, light + dark)

Scope: inbox review chat bulk palette shortcuts confirm ai-confirm settings settings-ai settings-appearance. Not done: settings-repos, palette-theme.
Result: 0 contrast failures (normal + forced states), 0 layout moves (`--compare`), `check-hooks` clean. Lowest measured contrast 5.14 (bulk, light).

## A. Hooks: missing, unclear, awkward (H)

- H1 `palette.dialog`: no header hook. The first child is `palette.input`, so the palette cannot get a title bar. confirm, ai-confirm and shortcuts can (`*.header`). Ask: a `palette.header` slot, or an empty `*.dialog.titlebar` slot on every dialog.
- H2 Window controls (min/max/close glyphs) cannot be drawn. The brief mentions a "window-chrome decoration slot"; THEMING.md only has `app.topbar.decoration`. A dialog/card-header decoration slot would allow them (a `::after` on a header needs `position`, which is forbidden).
- H3 `[data-ui="card-header"]` is a title bar everywhere, but panels that are not cards have differently named headers (`review.findings.header`, `bulk.clusters.header`, `bulk.detail.header`, `chat.drawer.header`, `inbox.preview.header`). A shared `data-ui="titlebar"` would save a 5-selector list.
- H4 Cards without a header (`bulk.detail.representative`, `bulk.detail.sampling`) share `data-ui="card"` with titled ones. I told them apart with `:has(> [data-ui="card-header"])`. Works, but a `data-variant` would be cleaner.
- H5 No wrapper around the palette items, so the list-box area cannot be styled (white sunken list). I painted `palette.dialog` white instead and made the input, context and footer rows the exceptions.
- H6 No group-box hook. `data-ui="tile"` and `ai-confirm.facts.item` do the job; `confirm.post-order`, `confirm.drafts` and the settings option groups have no frame hook.
- H7 `review.tabs` has no panel/strip-edge hook, so a property-sheet tab cannot join its page (the current tab should merge into the panel below). I used `box-shadow` on `review.tabs` plus a bottom inset on the current tab. Close, not exact.
- H8 Checkboxes: only the inbox has `.glyph`. Others (`confirm.drafts.item.checkbox`, `data-ui="checkbox"`) draw the tick as text in the box itself, so any bevel pixel lies under the glyph box and fails the contrast probe (see T2).
- H9 Selected/current rows need every child text recoloured by hand (title, repo, author, age, comments, ci, size...). It is 10+ hooks per row type (inbox row, review file, cluster item, table row, palette item, post-order step). A token `--on-current` read by structure would remove this.
- H10 `data-selected` on `[data-ui="tile"]`/`option` and `data-checked` on the radio are set on different elements; "selected tile shows a dot in its radio" needs `[data-ui="tile"][data-selected] [data-ui="radio"]` in addition to `[data-ui="radio"][data-checked]`.

## B. Tokens that were missing (K)

- K1 `--title-bar` / `--title-fg` (and a flag for bold): every theme with real title bars writes the same 8-line list. Used `#000080` and `#fff` literals.
- K2 `--on-current` (text on `--row-current`), see H9.
- K3 `--check-ink` (tick / radio dot / scrollbar arrow colour). I added `--w-ink`.
- K4 Bevel kit. Win95/98/KDE/Gnome/Aqua all need raised/sunken/field/window shadow lists; I defined `--bv-*` (inner), `--bo-*` (outer, see tips) and `--bc-*` (border colours). A shared set would help.
- K5 `--ok-fill` text partner: `--on-ok` exists (optional) but base.css fills `tick` and bulk "done" step number with `--ok` (a TEXT colour, light green in dark themes) and `--on-ok` white = 1.4:1 in dark. I overrode both to `--ok-fill`. base.css should use `--ok-fill`.
- K6 Scrollbar arrows: `--scroll-*` tokens cannot express arrow buttons or a dithered track. Needed theme-private `--w-arr-*` data URIs, one set per mode (a data URI cannot read `light-dark()`).
- K7 `--scrim` as image: base.css uses `background: var(--scrim)`, so an image works, but the guide calls it a colour. I overrode `[data-ui="scrim"]` for a 2px dither.
- K8 `--on-dot-ring` is read by base.css (`review.files.file.ai-dot`) but is not in THEMING.md.

## C. THEMING.md wrong, silent or confusing (D)

- D1 **Scrollbars (important).** Guide says use `scrollbar-width`, `scrollbar-color` OR `::-webkit-scrollbar`. base.css sets `scrollbar-width` and `scrollbar-color` on `[data-ui="scroll"]`, and Chrome ignores every `::-webkit-scrollbar*` rule while either is not `auto`. A theme must reset both to `auto` (also on `:root`) first. Not documented.
- D2 Classic scrollbars are 16px (layout shift in every scroll region vs 8px thin bars). Guide does not say whether `--scroll-width` > thin may change layout; `--compare` does not catch it (T1).
- D3 Guide says blur and `--blur: none` give a flat theme, but base.css hardcodes `backdrop-filter: saturate(160%) blur(40px)` on `[data-ui="dialog"]` and `blur(7px)` on `[data-ui="scrim"]`. `--blur: none` does not reach them; they must be overridden by hook.
- D4 Rule 1 forbids `border-width`, but many boxes carry structural borders (radio 2px, draft/tile/list/finding/thread/filter 1px, finding left 4px, `bulk.confirm.targets` 1px). Inset shadows start INSIDE that border, so bevels drawn with `box-shadow` look 1-2px too deep. The only fix is `border-color` per side (top-left vs bottom-right) plus an inner inset line. The guide should list which hooks have borders and widths, and say per-side `border-color` is allowed.
- D5 Inset shadows on a container are hidden under opaque children (title bars, diff lines, list rows). Not mentioned. Fix: outer-shadow bevels (see tips).
- D6 Guide status section says other themes' inbox-only state; fine. But the section 3 hook list for settings omits `settings.appearance.themes.item.*` children (`.title`, `.controls`, `.active`) that exist in the page.
- D7 Starter/guide say `--focus-width` default 2px. Several structural outlines (composer input) draw solid 2px using it and ignore dotted styles; a theme wanting dotted focus must set `outline` per hook (`chat.drawer.composer.input`).
- D8 `?mode=` plus `switch.js` is the only way to see the real picker; the guide does not say `check-theme` cannot (T3).
- D9 `@name` gives the display name, but the list in `manifest.js` is only rebuilt by `build-manifest.mjs`. My `@name Windows 95` shows as "Win95" until the manifest is rebuilt (I did not touch it).
- D10 Fonts: stack `"MS Sans Serif", Tahoma, system-ui` is safe on Linux because every named face falls through to the same face as the reference (`system-ui`) and `--compare` prints 0. Say this in the guide: a first-choice font that exists on the machine WILL fail `--compare` against liquid-glass.
- D11 Guide forbids `font-weight` except through tokens or "a hook rule". Bold on a CONTAINER (a title-bar header) widens its unbolded siblings (hint text, author names) and `--compare` flags them. Put bold on the title hook only.

## D. Check-tool problems (T)

- T1 Playwright starts Chromium headless with `--hide-scrollbars`: scrollbar styling is invisible in every tool screenshot and the 16px width never enters `--compare`. I rendered scrollbars separately (launch with `ignoreDefaultArgs: ['--hide-scrollbars']`). The tool should do the same.
- T2 Contrast probe false positives: (a) a checkbox glyph box contains its own bevel pixels (ratio 1.06); (b) an outer 1px ring on a keycap (`0 0 0 1px`) overlaps the box of the neighbouring text ("or" between two keycaps, 1.06). Glyph boxes should be trimmed, or the tool should say which pixels failed. Fix on my side: thin bevel, no spill.
- T3 `settings-appearance`: the tool swaps `switch.js` for a stub, so `window.prrTheme` is undefined and the theme grid renders empty ("Theme 0"). The 14 theme tiles (`settings.appearance.themes.item.*`) are never rendered, measured or compared. I built that side-by-side by hand with the real `switch.js`. Fix: keep a stub that still defines `prrTheme.list`.
- T4 Third positional argument = output dir is not in THEMING.md section 7 (only in the tool header). Needed for before/after folders.
- T5 `--compare` against liquid-glass mixes font effects and layout effects; with a non-system font it prints hundreds of moves with no way to tell which are font-caused. A `--compare-font-neutral` (force the same font) would help.
- T6 Forced states cannot sample the scrollbar buttons or disabled elements; I found none disabled on these screens, so etched disabled text is untested.

## E. Tips for the next agent (P)

- P1 Order that worked: tokens first (surfaces, text, accent, status, fonts, radii 0) -> run all 11 screens with `--states` in parallel (`&` + `wait`, 1 min total) -> fix contrast -> chrome -> widgets (button, chip, checkbox, radio, toggle, segmented, tab) -> windows (dialogs, cards, title bars) -> per-screen lists/tables -> scrollbars -> then three look-and-fix passes on full-size PNGs.
- P2 Read the 98.css source (23 KB, `sed 's/}/}\n/g'` to read it) for exact bevel shadows; real screenshots (Wikimedia Commons, via its API) settled the title bar: Win95 is a SOLID navy (the gradient is Win98), default button has a black frame, radio is a sunken circle.
- P3 Four bevel lists cover 90% of Win95: raised, sunken, field (deep sunken), window. Define them once as `--bv-*` custom properties and reuse; three tokens `--w-hi/face/shadow/frame` re-colour all of them for dark.
- P4 Dark mode: keep the SAME navy (`#000080`) for title bars and selection and the same bevel logic; just move the ramp (hi `#707070`, face `#565656`, shadow `#1c1c1c`, frame `#000`, button `#404040`). Text-colour accents (`--accent`) must go light in dark, fills stay navy.
- P5 Selected state without colour: a 2px dither (`repeating-conic-gradient(var(--w-dith) 0 25%, var(--w-btn) 0 50%) 0 0 / 2px 2px`) is the authentic pressed toggle (segmented selected, option selected, tile selected, current nav item). Needs an opaque `background-color`? Not here: the gradient is opaque. Contrast probe handles it.
- P6 Sunken fields whose children are opaque (diff, messages, findings list): use outer bevels `-1px -1px 0 frame, -2px -2px 0 shadow, 1px 1px 0 face, 2px 2px 0 hi`. Needs a 2px gap to the neighbour; the app has it. Windows with a title bar: same idea with the window ramp.
- P7 `box-shadow` bevel on elements with structural borders: set `border-color: shadow hi hi shadow` and add a 1px inset for the inner line (see D4). Radio: border-color per side on a `border-radius: 50%` gives a proper 3D circle.
- P8 Radio dot: `inset 0 0 0 3.5px var(--field), inset 0 0 0 9px var(--w-ink)` on top of the inner bevel; works at 14 and 16px.
- P9 Toggle: Win95 has no switch. A sunken slot + raised square thumb, navy slot = on, reads well and keeps `--thumb`.
- P10 Progress: navy blocks = `repeating-linear-gradient(90deg, transparent 0 8px, var(--field) 8px 10px)` over `background-color: navy`. Works on `option.meter.fill` and `progress > i`.
- P11 Recolour selection text with one `:is(...)` list per row type; chips and forge badges keep their own fills.
- P12 AI hue: findings get `color-mix(in srgb, var(--ai-bg) 50%, var(--raised))` so they carry the AI tint on a neutral frame while risk keeps the left border; the "current" finding switches to the accent tint with a dotted rect.
- P13 "Next reviewable" band: do not use tooltip yellow (it reads as amber = status). A sunken silver strip is calm.
- P14 Pitfalls: `a { text-decoration: underline }` underlines every nav item (sidebar items are links); use `[data-ui="link"]`. `span:not([data-ui])` in a title bar also hits segmented option spans and search labels (white on white). Whole-container `font-weight` breaks `--compare`.
- P15 Quick crops: a 25-line Playwright script (element screenshot at 2x/3x, `ignoreDefaultArgs: ['--hide-scrollbars']`, optional `evaluate` to force `max-height` on a scroll region) beats staring at 2000px side-by-sides.

## F. Adoption pass (new system)

- Applied: dialog/scrim/composer/file-header/seg/toggle/bubble/check/link/on-sel/diff-sel/disabled/ok-solid tokens; `segment`, `cell`, `gutter`, `progress-fill`, `dialog-header`, `panel-header`, `data-author="ai"`; scroll reset via `--scroll-color/-width`; BB-11 dialog option rules deleted; palette and palette-theme titled via `dialog-header` (`*.input`); states, settings-repos, palette-theme themed. Result: all 14 screens PASS (states + compare, also `--block-fonts`).
- M1 MIGRATION 2.8 says delete `tick`/step fill rules: true, but the `--on-ok` token I had must go too (replaced by `--on-ok-solid`).
- M2 `--check-bg` is also the checkbox fill, so a theme with a white box + black tick must set `--check-bg: var(--field)` and draw the radio dot itself (the token cannot serve both). Guide should say so.
- M3 `--on-sel` does NOT recolour children with their own colour (status-text, ci in the current table row) and my own `[data-ui="cell"]` colour overrides it: the 4 failures came back until I re-added the child rule. MIGRATION says "`--on-sel` covers the base ones".
- M4 `data-ui="progress-fill"` also marks bulk cluster bar segments (`data-tone`), so a blocks pattern on it must be `:not([data-tone])`.
- M5 `dialog-header` on palette is the query row. A navy title bar there works but is a design choice (typed text in the title bar); the guide could mention it.
- M6 `[data-ui="list"]` is shared by confirm, ai-confirm and settings-repos lists: one sunken-list-box rule serves all; the guide should list this kind among containers that need a frame.
- M7 Base disabled rules use a 4-5 attribute chain (`:not([data-never])` x2 + `:is(:hover,:active)`); re-adding a bevel needs the same chain x3. Documented only as "repeat that to win".
- M8 `check-theme all` prints no per-screen contrast ratios; to read the lowest ratio run a single screen.

## Real-app matrix round (M10 WP7)

- Outline chips on a navy selected row (inbox, files, clusters) are black on navy: they become silver raised buttons, like in the palette. Keycaps and ghost buttons in a navy title bar get the same treatment (silver key, white glyph).
- cmdk puts `data-disabled="false"` on every palette item and base reads `[data-disabled]` as disabled: the current palette row lost its navy. Theme fix with four `:not([data-never])`; better in base or `Palette.tsx`.
- `write.css` dims the disabled verdict option with `opacity: .55`; theme sets `opacity: 1`. Better to drop it in structure.
- Connect page step number: base paints `--accent` (pale periwinkle in dark) with white; now navy with white.
- Token `--on-bad-fill` added.

## Counts

Hooks 10 · Tokens 8 · Doc 11 · Tool 6 · Tips 15 · Total 50.

## Sourced vs estimated

Sourced: 98.css v0.1.20 (bevel recipes, dotted focus, emboss on disabled, scrollbar arrows and 2px dither, tab and table-header bevels, checkbox/radio geometry); real Win95 dialog screenshots (Commons). Estimated: all dark values, the dither pressed toggle, navy progress blocks, maroon `#800000` text, disabled grey `#4a4a4a` (the original `#808080` is 3.8:1), scrim dither, fonts (no MS Sans Serif / Tahoma installed here).
