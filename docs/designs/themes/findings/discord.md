# Findings: Discord theme (`themes/discord.css`)

Result: 11 screens x light/dark, check-theme `--states --compare` = 0 failures, 0 moved hooks; lowest contrast 4.50.
Images: `screenshots/themes/discord/discord-<screen>{,-light,-dark,-states-*}.png`.

## A. Hooks: missing, unclear, awkward (6)

- **`[data-current]::before` marker never shows on nav items / sidebar items.** `prr.css` `.side a::before`, `.nav a::before` set `width:0` with higher specificity than `[data-current]::before`. Works only on rows (equal specificity, later wins). Screens: inbox sidebar, settings sidebars, top nav. Workaround in theme: `[data-prr][data-current]::before { width: var(--current-rule-w); background: var(--current-rule) }`. Structure fix: lower the specificity of the `width:0` rules.
- **Marker shape is fixed in structure** (`border-radius: 0 2px 2px 0`), but the theme may override `[data-current]::before { border-radius }`; that works and gives the pill. Doc should say so.
- **No avatar / header slot in `chat.drawer.message`.** Discord's message layout (avatar, name, time, flat text) cannot be imitated; only block colour and a left rule. Hooks `.author` and `.activity` exist, but avatar is absent.
- **`review.viewer.thread` / `.posted` / `.ai-comment`** are real but not listed in the section 3 hook map (it only says `.ai-comment .thread .posted` loosely). `inbox.preview.section-title` also exists and is not in the map. Use the live `[data-prr]` dump.
- **`data-variant="ai"` buttons appear 3+ times per screen** (review: Ask AI, Start AI review, Open chat). Solid fill breaks "one solid primary per view"; I made them tinted (`--ai-btn-bg: var(--ai-bg)`). A theme author needs a rule about this in the guide.
- **Status/selection colour clashes in structure hooks**: `ai-confirm.footer.start` and `confirm.footer.submit` are `variant=primary`, but the AI header badge wants AI hue; there is no hook that tells "AI action" from "primary" besides `data-variant`. Fine, but unclear which wins.

## B. Tokens that were missing (8)

- `--ai-fill` / `--on-ai`: a solid AI colour (bot avatar `[data-kind="bot"]`, AI progress). Hard-coded `light-dark(#00698c,#08688a)`.
- `--seg-selected` (segmented thumb): had to write `light-dark(#fff,#4e5058)` in a rule. Base builds it from `--ctl-top/--ctl-bot`, which is a gradient meant for buttons.
- `--tick-bg`: base ticks use `background: var(--ok)` + `--on-ok`, but `--ok` is a text colour (dark `#57d28a`), so a themed `--ok-fill` `#23a559` with white fails (3.18). I overrode `[data-ui="tick"]` and bulk step numbers with `#178043`.
- `--link`: Discord links (`#00a8fc`) differ from the brand; links read `--accent`. Hard-coded.
- `--composer-fill` (chat input) and `--code-bg`: both fall on `--field`/`--glass-fill`; Discord needs `#383a40` for the composer and `#1e1f22` for code. Composer was hard-coded.
- `--selected-tint` for ticked rows (Discord mention blurple tint): solved with `--row-selected`, fine, but `--accent-bg` is also used by chips; separate tokens helped.
- `--scrim` has no light/dark split in the starter's description; fine, but add `--modal-bg` (dialog = `#313338`, footer `#2b2d31`): I reused `--glass-strong` for the dialog, which is named for glass.
- `--hover-ai`: no hover token for the tinted AI button; computed with `color-mix`.

## C. THEMING.md wrong, silent or confusing (8)

- **Silent: changing any `--fw-*` or `font-weight` breaks `--compare`.** My first pass (weights 500/600/700 on nav, buttons, headings) gave 50 moved hooks on review; removing every weight override gave 0. Same font family, only weight. Guide says weights are a token you "may" set; add "and it will move boxes".
- **Silent: base.css `[data-ui="dialog"]` has `backdrop-filter: saturate(160%) blur(40px)` and `[data-ui="scrim"]` blur 7px regardless of `--blur: none`.** A flat theme must override both (I did).
- **base.css rules break product rules a theme must undo:** `[data-ui="message"][data-author="me"]` = accent fill (accent should be only selection + primary); `[data-ui="inline-comment"][data-tone="ai"]` has `border-left-color: var(--bad)` (red on an AI element); `[data-ui="tile"][data-selected]` border `var(--ai)` (AI hue used for selection). Guide should list them or fix base.
- **Section 4 says all accent tokens "need `light-dark()` even when both values match".** Plain colours worked everywhere (`--accent-fill: #5865f2`, `--on-accent: #fff`). Wrong or overstated.
- **Section 3 says `[data-current]::before` works on nav items.** It does not (see A1).
- **Section 5 rule 10/layout** "never change border-width": fine, but nothing says box-shadow insets (my left rules) are OK for non-selection things (embeds). I used `inset 4px 0 0` for AI/embed rules; check passes.
- **`--ctl-bot` is described as part of a gradient but used as the hover fill** in the starter; clearer to name it `--ctl-hover`.
- **Palette dialog / confirm dialogs sit over an iframe of the inbox**: the light-mode scrim looks weak in screenshots (`rgba(0,0,0,.7)` computed). Not explained; unsure whether iframe is the cause.

## D. Check-tool problems (7)

- Screenshots are **viewport only (1440x900)**: nothing below the fold is measured (inbox list, review diff tail).
- **`settings-appearance` theme cards are never rendered**: the tool stubs `switch.js`, which also defines `prrTheme`, so the grid says "Theme 0" and its cards/segmented/"In use" chip are unchecked. I rendered them separately with the real switch (`?theme=discord&mode=dark`) and looked by eye.
- `--states` samples only 4 buttons, 3 chips, 4 rows etc. from the top of the page; it found `confirm.summary.draft-ai` hover (AI button) but could not reach `data-current`/selected states, tabs in chat, or `data-variant=ai` on review.
- No **non-text contrast** (focus ring, selection pill, checkbox border, input border, toggle track) and no check of AI-hue uniqueness or "one solid primary".
- The **side-by-side is 2880 px wide** and displays downscaled; small defects are only visible in the per-mode PNGs. Needed my own clip+2x screenshot script for zoom.
- Printed failures are deduplicated by `hook|fg|bg`; fixes need one run to reveal the next one (opacity on keycaps hid a 3.80, `fg(255,255,255)` at opacity .85).
- `--compare` output lists only 20 hooks and the reference's font must match; here both resolve to Noto Sans, so only weights/letter-spacing mattered.

## E. Tips and tricks (what helps another agent)

1. **Order**: tokens first (surfaces, text, accent, status, AI), run all screens, look at the per-mode PNGs, only then add hook rules. Tokens alone got ~85% of the look.
2. **Run all screens in parallel**: `for s in ...; do (node check-theme.mjs ... > run-$s.txt) & done; wait` takes about a minute for 11 screens with `--states --compare`; grep the logs for `^   [0-9]` and `layout.*: [1-9]`.
3. **Never set `font-weight`, `--fw-*`, or `--ls-*`** if `--compare` must be 0. Express emphasis with colour.
4. **Specificity bumps**: when base/structure wins, prefix `[data-prr]` (e.g. `[data-prr][data-prr$="members.table.action"]`); `[data-ui="link"]` and structure `::before` rules beat single-attribute rules.
5. **Opacity kills contrast**: never put `opacity` on text-bearing elements (keycaps inside buttons) - use colour.
6. **Keycaps in primary buttons** inherit the button colour via `box-shadow: 0 0 0 1px currentColor`; white on `#5865f2` is 4.6:1 only if nothing lowers it.
7. **Solid vs tinted AI**: use the tint (`--ai-bg` + `--ai`) for AI buttons, chips, notices; keep the left rule (`inset 4px 0 0 var(--ai)`) as the Discord "embed" cue. Solid fills compete with the one primary.
8. **Selection model that read well**: current = grey fill + blurple pill (marker tokens), ticked = blurple tint, hover = grey. Posted/own comments stay neutral grey, not accent.
9. **Zoom tooling**: a 30-line Playwright script (clip + `deviceScaleFactor: 2`, stub `switch.js` like check-theme) and one that prints computed style (`getComputedStyle(el, '::before')`) found the marker bug in minutes.
10. **Dark is not an inversion**: Discord dark uses four near steps (`#1e1f22`, `#2b2d31`, `#313338`, `#383a40/#404249`); put chat on `--surface`, sidebars/cards on `--surface-2`/`--raised`, inputs on `--field`.
11. **Light diff tints**: `#dcf3e5` / `#fde4e4` pass with text; dark add/del need `#2a4535` / `#4a2f33` and `--syn-cm` lifted to `#bcc1c9` or comments fail on added lines (4.28).
12. **Sources**: a live fetch of community Discord theme pages did not return the default client variables (they list custom overrides), so Discord's palette values are recalled from the client variable set, not verified against a download. No screenshots were downloaded; comparison was against remembered Discord UI.

## Sourced vs estimated

- Recalled client values: `#1e1f22 #2b2d31 #313338 #232428 #111214 #383a40 #404249 #4e5058`, text `#f2f3f5 #dbdee1 #b5bac1`, light `#fff #f2f3f5 #e3e5e8 #ebedef #060607`, brand `#5865f2 #4752c4 #949cf7`, status `#23a559 #f0b232 #f23f43`, link `#00a8fc`, scrollbar `#1a1b1e`, shadows (elevation low/high).
- Estimated: hover/selected/current mixes, light-theme fills, AI cyan-blue family (`#62d2f5` / `#006585`), diff tints, `gg sans` fallback (Noto Sans).

## Adoption pass (MIGRATION.md 2.7 + general)

Applied: BB-08 hack removed (pill works from base), `--ok-solid/--on-ok-solid`, `--link`, `--ctl-edge`, `--check-bg/-fg`, `--toggle-on/--thumb-on`, `--seg-on`, `--bubble-me-*`, `--composer-bg`, `--code-bg`, `--dialog-*`/`--scrim-blur`, `--ai-line`, `--current-ring`, `--gutter-text`, `--diff-sel`, `--file-header-shadow`, `--disabled-fg/-bg`, hooks `segment`, `cell`+`data-first`, `progress-fill`, `gutter`, `data-author="ai"` (drafts). states.html themed. Result: all 14 screens PASS, also `--block-fonts`; lowest contrast 4.50.
Skipped: `--on-sel` kept at `--text` (equals fallback); `inline-comment[data-tone=ai]` keeps its rule (resets border); `option.meter.fill` rule kept as fallback beside `progress-fill`; `tile[data-selected]` kept.
Guide/migration problems: (1) MIGRATION 2.7 line numbers were already stale after other edits; (2) it does not say `data-author="ai"` is on `review.findings.item` but giving it an AI tint would conflict with the red/amber risk edge; (3) `[data-ui="gutter"]` also needs `color` by `--gutter-text` only if base reads it, unclear; (4) nav-item with no colour rule renders link-blue on `states` (base `a` colour): themes must set `[data-ui="nav-item"] { color }`; (5) scratch dir is shared: another agent overwrote my `shot.mjs`, use theme-prefixed script names.

## Counts

Hooks 6, tokens 8, THEMING.md 8, check tool 7, tips 12.
