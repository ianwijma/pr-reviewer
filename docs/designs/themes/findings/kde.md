# Findings: kde theme (Breeze Light/Dark)

Theme: `themes/kde.css`. Images: `screenshots/themes/kde/` (per screen `kde-<screen>.png` = light left, dark right; `-light`/`-dark` full size). Before images: `screenshots/themes/kde-before/`.
Result: 11 screens, light and dark, 0 contrast failures (lowest 4.55:1), 0 layout moves vs liquid-glass, forced states pass, `check-hooks` ok.

## 1. Hooks: missing, unclear, awkward
- `app.sidebar` (settings): same hook on inbox and settings. KDE needs View colour on settings, Window on inbox. Workaround: `[data-prr="app.shell"]:has([data-prr="settings.content"]) [data-prr="app.sidebar"]`. A per-screen attribute on `app.shell` or `app.body` (`data-screen`) would be cleaner.
- Checkbox glyph: `inbox.list.row.checkbox` has `.glyph` in the guide but the check colour follows `color`; `data-ui="checkbox"` has no documented glyph hook. Had to guess by test. State it in THEMING.md.
- `data-ui="inline-comment"` vs hooks `review.viewer.ai-comment` / `.thread` / `.posted`: guide does not say which has `data-ui="inline-comment"`. I styled by `data-ui`; worked.
- `data-ui="message"` has asymmetric "tail" radii set in base.css; to get uniform Breeze radius I had to restate `border-radius` for both authors.
- No hook for the **disabled** state of fields, only buttons (`data-disabled`). Empty states have no hook at all (no empty list or empty findings screen exists in the mock).
- `data-ui="toggle"` thumb is `::after`; not listed in the guide. Only discoverable in base.css.
- `settings.ai.engine.item` has `data-selected`? The guide lists selected for "tiles/cards" only; I relied on `[data-ui="option"][data-selected]`. Say which kind each engine row is.
- Table: `bulk.detail.members.table.row` has no zebra attribute (inbox has `data-alt`). KDE lists use alternating rows; a general `data-alt` on every list/table would help.
- `review.drafts.item`: base sets `max-width: 250px`, a layout value in the base skin (not reachable from a theme).
- `shortcuts.footer.close.label` text box overlaps neighbouring keycap frame pixels (see check tool).

## 2. Tokens I needed that do not exist
- A **checked/pressed control fill** (Breeze "Button BackgroundAlternate", `#a3d4fa` / `#1e5774`). I added private `--btn-checked`. Candidate token: `--ctl-checked`.
- A **frame colour for controls** distinct from `--border-strong` (`--frame`, 30% text). `--ctl-shadow` is close but is a whole shadow, not a colour.
- `--hl` (hover frame colour, accent at 45-55%) used by rows, nav, tabs, cards. Every theme that does "accent outline on hover" repeats this. Candidate: `--hover-ring`.
- `--zebra` (alternate row fill) for `data-alt`; starter only comments the rule.
- `--on-ok` is one value for both `--ok` text tone and `--ok-fill`; they need different contrasts (see section 3).
- Separate `--accent-line` (hard `#3daee9` for outlines) vs `--accent` (text-safe, darkened in light). `--sel-ring` and `--focus` partly cover it, but the brand blue appears in many hand-written rules, so I made `--kde-blue`.
- Text-on-status-fill token (`--on-ok-fill`).
- `--r-*` has no "control" vs "container" split; fine for Breeze (all 4-5px) but a theme with round buttons and square cards cannot express it.

## 3. THEMING.md wrong, silent, confusing
- Section 3 table says `data-checked` exists on "checkboxes, toggles, radios", but does not say `confirm.drafts.item.checkbox` has no state (always checked) and base paints it filled with `--accent`.
- `--tint-fill` rule says "every stop 4.5:1 with `--on-accent`". With a flat brand colour that is bright (Plasma blue `#3daee9`, 2.4:1 with white) the answer is dark text; the guide never says dark `--on-accent` on a light accent is allowed and how `--accent-fg`, `--on-accent` and `--mark-fg` then differ. Add one sentence.
- `--on-ok` default is used by `tick` (`--ok` bg) AND my wish for `--ok-fill`; base uses `--ok` (text tone) as fill for ticks and done steps. A theme that lightens `--ok` in dark must set `--on-ok` dark. Not stated.
- Section 5 rule 1 forbids `overflow`, `padding` etc., but several themes need `outline-offset` and `box-shadow inset` on focus; this is allowed but not listed in the allowed-properties list. Add `outline`, `box-shadow`, `filter`, `font-style` to the "you may" list.
- Rule 2: `font-style` (italic comments in code) is not mentioned. I used it on `[data-ui="syn"][data-syn="comment"]`; no layout effect.
- `:focus-visible` rule in the starter sets `border-radius` on any focused element: this changes shape of every focused element (rows, inputs). Starter comment should warn.
- Section 4 "Chrome material" says `--glass-strong` is "overlay fill"; it is also the bulk bar fill. For flat themes that means dialogs and the bulk bar share one colour. Documented only in base.css.
- Section 10 says other themes' names are derived from the first comment. I changed `@name` and the **manifest keeps the old name until rebuilt**; the picker showed "KDE Plasma 6" while the file said otherwise. State that a name change needs `build-manifest` (mock only).
- Mock `?theme=` section lists `?mode=` but the Appearance page mock only renders cards when the real `switch.js` runs (see check tool).
- The hint "Other agents' themes ... were not edited" in section 10 is stale text once themes are finished.
- `--pressed-filter` default is `brightness(.94)` but pressed rules in the starter do not use it; I wrote my own `:active` rules. The token seems unused by structure for non-ghost buttons.

## 4. Check tool problems
- **`settings-appearance`: theme grid is empty** ("Theme 0"). The tool replaces `themes/switch.js` with a stub, so `window.prrTheme` is undefined and the page script bails. Theme cards, theme swatches, mode segmented and "In use" chip are therefore never checked or screenshotted. Workaround: a scratch Playwright script that loads the real `?theme=kde&mode=light|dark`. Contrast of those cards was only checked by eye.
- `--states` writes `-states-` images only for inbox (other screens print measurements but save no image). Confirm with `ls`.
- `--compare` flags **text width** differences of right-aligned or flexible items. Example: `settings.appearance.themes.header.hint` moved 20px because I had bold on `card-header` (inherited). Real cause is easy to miss; the log only shows boxes. Printing the font-weight/family of the moved element would help.
- `--compare` flags **mono line-height**: `Noto Sans Mono` is taller (17px line) than the reference (14px), moving 58 hooks on inbox and 150+ on bulk. Fix was ordering the stack `"Hack", "DejaVu Sans Mono", ...` (Hack is DejaVu-based, same metrics). Not documented anywhere: mono stacks must keep the same line height as the reference.
- Contrast sampling attributes pixels of a neighbour to a text box: `shortcuts.footer.close.label` ("or") sits between keycaps and the sample (5th percentile) hit the keycap frame (162,164,166) giving 4.07. Fix: stronger text colour on that label. Maybe pad the sampled box or ignore 1px edges.
- Tool exit code 1 for compare diffs makes a font-only difference look like a contrast fail; summary line would help ("contrast ok, layout 2").
- `outDir` is a positional argument (third); not obvious when running many themes (images of different themes share `screenshots/themes/`). I used a per-theme folder.
- Worst-ratio output lists only the lowest few per screen; a flag for "all below 5.0" would help the polish pass.

## 5. Tips and tricks (for the next agent)
- **Order of work that worked:** (1) fetch the real colour file (`curl` of `invent.kde.org/plasma/breeze/-/raw/master/colors/BreezeLight.colors`) and write tokens from it; (2) run check-theme on all screens once with `--states --compare` into a `-before` folder; (3) fix tokens only; (4) add hook rules by area; (5) look at full-size per-mode PNGs, not the 2000px side-by-side; (6) re-run everything after every batch (11 screens take about 3 minutes; use a loop script in the scratchpad).
- Reference screenshots: Wikimedia Commons API (`action=query&prop=imageinfo&iiprop=url`) gives real Plasma 6 screenshots (webp). `PIL` converts them to png for `Read`. Dolphin/System Settings pages on kde.org blocked me with HTML.
- **Dark selected-row tint decides contrast.** Breeze's `Selection alt` `#1e5774` makes amber/red status text fall to 3.3-3.6:1 (file status letter `M`, `Request changes` while pressed, grey cell text in the current table row). A darker tint (`#183f54`, `#14323f` for row-current) fixed all of them and still reads as Plasma blue.
- Light amber text: Breeze neutral `#f67400` needs a darkened tone (`#964500`) to pass on the light-blue row tint (`#c9e6f7`).
- Pressed state: for danger buttons do NOT use the blue pressed fill (red text on blue fails at 3.4:1); use `--ctl-bot`.
- Checkboxes: real Breeze is a neutral frame with a text-coloured check, no fill. Matching that and dropping the accent fill keeps the "one accent" rule (selection is the row tint, not the box).
- Real Breeze buttons are flat: no gradient, accent frame on hover and focus, light-blue (`Button alternate`) when pressed or checked. Segmented selected part uses the same fill.
- Kate colours (memory, not fetched): keyword bold neutral, function blue `#0057ae`, "Others" green for strings, red strings avoided on purpose (red must stay status).
- Dialogs: set `[data-ui="dialog"] { background: var(--bg); backdrop-filter: none }` to kill base's blur+gloss; set `[data-ui="scrim"]` backdrop-filter none too.
- Flat chrome: `--glass-shadow` and `--shadow` as `0 0 0 1px var(--hairline), ...` gives the Breeze framed look. Also `review.viewer.file-header`, `chat.file-header`, `review.drafts`, `chat.drawer.composer.input` are all glass in base and each needs its own `background` + `backdrop-filter: none`.
- Both `-webkit-backdrop-filter` and `backdrop-filter` are in base; override both or only the standard one works in Chrome (it is enough there, I set both).
- When a text box is wider than its text (labels between keycaps) contrast reports pixels of neighbours: avoid frames darker than ~30% alpha on small keycaps.
- Keep `font-weight` rules on hooks that own a text node only (`inbox.list.header`, `table th`); setting it on a container such as `card-header` is inherited by hint text and widens it.
- `:has()` in a hook selector works for per-screen tweaks without classes.
- Pitfall: `@name` on line 1 must match the manifest name or the picker looks stale until `build-manifest` is run.
- Estimated vs sourced: see the header comment of `kde.css`. Sourced: Breeze colour sets. Estimated: alphas, tints, AA-adjusted tones, purple AI family, zebra, Kate palette.

## 6. Adoption pass (MIGRATION.md)
Applied: `data-screen^="settings"` sidebar scope; tokens `--toggle-on/--thumb-on`, `--seg-on`, `--check-bg/--check-fg`, `--ctl-edge`, `--dialog-bg/-radius/-blur`, `--scrim-blur`, `--composer-bg`, `--file-header-shadow`, `--ai-line`, `--current-ring`, `--link`, `--on-sel`, `--ok-solid/--on-ok-solid`, `--bubble-me-*`, `--gutter-text/-add/-del`, `--diff-sel`, `--disabled-fg/-bg`; hooks `segment`, `progress-fill`, `cell` (+ `data-alt` zebra on bulk and repos rows), `dialog-header`, `panel-header`; BB-01/BB-11 rules deleted; focus rule no longer sets `border-radius`; `opacity` disabled rule deleted; states screen themed (muted empty text, skeleton, red invalid frame, faded disabled frames). Skipped: `--on-sel` rules (fallback `--text` is right), `data-author="ai"` swaps for summary/airun (those two have no `data-author`).
Problems found in MIGRATION/guide:
- `--check-bg` also colours the checked **border** and the **radio dot**. With a field-coloured `--check-bg` (Breeze) the checked box lost its frame and the dot vanished; I had to re-add `border-color: var(--ctl-edge)` and keep a hand-written dot. Say so in the token table, or add `--check-edge` and `--radio-dot`.
- MIGRATION 2.11 says drop the `composer background` row 408 for `--composer-bg`; line 408 was the container (base already transparent), the input needs the token.
- Field rule `[data-ui="field"] { box-shadow }` hides `[data-invalid]` (same weight, theme later): needs an explicit invalid rule; the guide says base paints it.
- check-theme prints no worst ratio when all pass; a run with two screens before the outDir argument creates a folder named after the second screen in `docs/designs/` (happened once; deleted).

## Counts
Hooks 9, tokens 7, guide 11, tool 7, tips 15.
