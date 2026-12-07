# Findings: chatgpt theme

Theme: `themes/chatgpt.css`. Screens done (light + dark): inbox, review, chat, bulk, palette, shortcuts, confirm, ai-confirm, settings, settings-ai, settings-appearance.
Check result: 0 contrast failures (also forced states), 0 layout diffs vs liquid-glass, `check-hooks` clean. Lowest real-pixel ratio 4.85 (chat, light).
Images: `screenshots/themes/chatgpt/chatgpt-<screen>.png` (light left, dark right).

## 1. Hooks: missing, unclear, awkward

- `review.tabs.progress.bar` / `.bar.fill`: hook list says `.bar` and `.bar.fill`; works, but base has no rule, so the fill is unstyled until a theme sets it. Add to base.
- `chat.drawer.message` is also `data-ui="message"` with `data-author="me|ai"`. Target `[data-ui="message"][data-author=...]`, not the `data-prr`, since `base.css` does.
- `review.findings.item` has no AI marker. Findings are AI content, but the only hue hook is `data-risk` (status colours). A `data-ai` (or `data-tone="ai"`) on findings and `review.drafts.item` would make "AI = one hue" targetable. Workaround: tint the whole item with a violet wash.
- `inline-comment[data-tone="ai"]` has a **red** left border in `base.css` (`border-left-color: var(--bad)`). It breaks "AI is one hue, red only for status". Every theme must override it. Base should use `var(--ai)`.
- `[data-ui="tile"][data-selected]` in base sets `border-color: var(--ai)` (violet on a selection). Same override needed. Selection and AI hue collide.
- `review.files.file` base has `border-radius: var(--r-pill)`; ChatGPT-like rows want `--r`. Needed a hook rule, no token for "list item radius". Suggest `--r-item`.
- No hook for the segmented selected pill other than `[data-ui="segmented"] [data-selected]` (a `span`). Fine, but undocumented in section 3.
- `chat.drawer.message.text.code` and `.code-block` both exist (inline vs block). Doc table lists only `.code`. Add to the hook map.
- `settings.appearance.themes.grid` (the theme cards): see check-tool problems, never rendered in my checks.
- The focus-visible rule in `_starter.css` sets `border-radius: 6px`, which **changes the shape** of pills when focused. Not in the guide's rules; I removed it. Remove it from the starter.

## 2. Missing tokens

- **Selected-segment fill** (`--seg-on`): `base.css` uses a gradient of `--ctl-top/--ctl-bot`. I added a private `--x-seg-on` and a rule. A real token would remove the rule.
- **Control outline colour for unchecked checkbox/radio** (`--ctl-edge`): `--border-strong` serves chips, fields, option tiles, checkboxes and scrollbars. A quiet 20% field ring and a visible 3:1 checkbox edge cannot share it. I added `--x-ctl-edge`.
- **Faint AI wash** (`--ai-bg-soft`): `--ai-bg` is a chip fill; large AI blocks (summary, findings, inline comment) need a much fainter version. I added `--x-ai-tint`.
- **User-bubble fill** (`--bubble-me`): base uses `--tint-fill` (the primary ink), which is a loud black blob in a chat style. Needed a rule on `[data-ui="message"][data-author="me"]`.
- **Composer radius**: `chat.drawer.composer.input` is pill. 28px composer needs a literal in a hook rule.
- **Primary hover colour**: `filter: brightness()` cannot darken a near-white button and cannot lighten pure black well; a `--tint-hover` colour token would be cleaner. I used a background colour per mode instead.
- **Dialog hairline under footer**: a `--dialog-rule` would avoid the `inset 0 1px 0` rules.
- **Link colour** (`--link`): `a`/`[data-ui="link"]` read `--accent`. When accent is neutral ink (selection = ink), links become black. I set links in a rule.

## 3. THEMING.md: wrong, silent or confusing

- Section 3 says first segments include `settings`, but check-theme needs the **file** name (`settings-ai`, `settings-appearance`) as the screen. Say so once next to the tool usage.
- "One accent for selection **and** the one solid primary" (product rule) vs tokens `--accent` (text/lines) and `--accent-fill` (primary): the guide never says to set them to the same ink for a neutral theme. Works well, but non-obvious: `--accent` drives radios, meters, selected-tile rings, checkbox fills, palette match underline, step numbers, `renamed` file letter.
- `--sel-ring` can be `transparent`; the guide implies a visible ring. A flat theme needs that for a fill-only selection.
- `--edge-low` is described as "dark bottom inner edge" but base uses it as the inner shadow of fields, segmented, toggles and search. Setting it `transparent` is the flat switch. Document.
- Rule 8 and `--blur: none`: the dialog and scrim in `base.css` hard-code `backdrop-filter: blur(40px)` / `blur(7px)` and do not read `--blur`. A flat theme must override `[data-ui="dialog"]` and `[data-ui="scrim"]` explicitly. Silent in the guide.
- Section 10 says ten themes "style the inbox hooks; other screens come from base" but does not list which base rules a flat theme must override. My list: dialog, scrim, segmented, toggle, field, file-header, drafts, chat drawer, inline-comment ai, tile selected.
- `--compare` default reference is liquid-glass, whose `--mono` resolves to DejaVu Sans Mono here. A theme that lists "Liberation Mono" (the SDK mono stack) moves 20 to 150 hooks by 1 to 2px on a machine that has it. The guide does not say the compare is font-stack-sensitive. I dropped Liberation Mono from the stack.
- Section 4 says `--text-3` must pass 4.5:1 "on surface and chrome"; it must also pass on the **diff gutter tints** (add/del number columns). Base mixes `--ok`/`--bad` 18% into the gutter, which failed (4.1 to 4.4) with a mid grey text-3. Fix by setting number colour to `--text-2` or lowering the mix, in the theme.
- `data-selected` diff lines in base mix `--accent` 17% over `--surface`. With an ink accent the add/del colour disappears into grey. Needed per-kind rules.
- Guide says a theme "gets a complete app from tokens". True, but a flat theme with only tokens still has glass-looking dialogs, neumorphic inner shadows and a gloss file header. Say "complete, glass-flavoured".

## 4. Check-tool problems

- **`settings-appearance` renders `Theme 0`**: the theme grid is empty because the cards come from the manifest/server (file:// plus the route that replaces `switch.js`), so the cards, previews, `theme-card` and `theme-swatch` are never contrast-checked or visible. I styled them from tokens blind.
- `--states` saves `<theme>-<screen>-states-<scheme>.png` for the **inbox only** in my runs; for other screens only numbers are printed. The saved states image I opened looked identical to the normal render (no visible forced hover), so it is not useful for a look pass.
- `--states` sample is small (4 buttons, 3 chips, 2 fields) and the 4 first buttons only. Review/chat primary and AI buttons are mostly not sampled, so hover contrast of `data-variant="ai"` and primary-in-drafts was unverified. I hand-checked the colours (ink on white, violet on tint).
- Console output mixes `light:` / `dark:` lines with the file path; a failing line is indented below. A one-line `--summary` (screens x modes, fails, min ratio) would save a lot of grep. I wrote the loop myself.
- **Scratchpad dir is shared between agents** (same session path): another agent's `run.log` and a `ref/` folder were already there and my first run appended into their log. Always use a unique subfolder, and do not trust a log you did not create this run.
- `--compare` has no way to tolerate legit font differences; see section 3.
- Static forced focus (`data-focused`) on the composer shows in every screenshot; it is correct but makes the chat image look "focused". Mention in the guide.
- No check for non-text contrast (borders of checkbox/radio/field vs surface). I used #8f8f8f / #767676 from the SDK scale.

## 5. Tips for the next agent

Order that worked:
1. Read the SDK or product tokens first (`npm view <pkg>`, then download the tarball from `registry.npmjs.org/<pkg>/-/<name>-<ver>.tgz` into a **new empty dir**; `dist/es/styles/variables-primitive.css` and `-semantic.css` hold every colour for light and dark). Good for exact greys; screenshots of the live product were not needed (login-gated).
2. Set tokens only; run all screens; look at the base result before writing any rule. Write rules only for what the picture shows is wrong.
3. Fix the same ten things in every flat theme: dialog blur, scrim blur, inline-comment ai red border, tile selected violet border, segmented gradient, toggle shadows, field inner shadow, file-header glass, drafts glass, chat bubbles.
4. Run `--states --compare` last, on all screens, in one loop; read only lines that start with a ratio.

What worked:
- `--accent` = ink makes selection, radios, meters, toggles, progress, steps and the primary all one neutral accent; blue stays on `--focus`, links and syntax. No per-widget rules.
- `--sel-ring: transparent` + `--sel-bg` grey gives the soft ChatGPT selection everywhere (tabs, files, clusters, palette items) in one line.
- `--edge-low: transparent` flattens fields, segmented, toggles and search with no hook rules.
- Dark `--glass-strong` (#2f2f2f) lighter than `--surface` (#212121): dialog sheets stand out and wells inside them (`[data-ui="dialog"] [data-ui="field"]`) take `--surface`, giving the inset look for free.
- Assistant message transparent + user bubble `--field` is the whole chat look; composer is `--field` at 28px radius.
- Primary hover: set `background` (light #2e2e2e, dark #fff), not `filter`; `filter` on a near-white button clips.

What failed / pitfalls:
- A grey `--text-3` that passes on surface fails on tinted gutters and selected diff lines; test review and chat first, they hold the worst pixels.
- A theme-wide `:focus-visible { border-radius }` reshapes pills.
- Listing a mono font that exists on the machine but not in the reference breaks `--compare`.
- Check scripts print thousands of lines for layout diffs; always write to a log and grep.
- `light-dark()` is not allowed inside `filter`; use two tokens or change `background`.
- Tools cannot write images or sources from the shell here: build theme through Write/Edit only, loops with `node check-theme` in bash are fine.

## 6. Sourced vs estimated

- Sourced: grey ramp, text-2, primary ink, outline ring alpha, purple 600/500/50, blue 500/400, red/green/orange, radii, weights, stacks (`@openai/apps-sdk-ui` 0.2.2).
- From memory of the product: dark page/sidebar/composer greys, user bubble, assistant text without bubble, 28px composer.
- Estimated: row-state fills, status text hues, AI tints, diff tints, syntax colours, scrollbar thumb, light sidebar shade.

## 7. Adoption pass (migration 2.6)

Applied: `--ctl-edge`, `--seg-on`, `--link`, `--bubble-me-bg/-fg`, `--bubble-ai-bg`, `--dialog-bg`, `--dialog-blur`, `--scrim-blur`, `--composer-bg`, `--code-bg`, `--file-header-shadow`, `--ai-line`, `--current-ring`, `--gutter-add/-del/-text`, `--diff-sel`, `--disabled-fg/-bg`, `--on-sel`, `--toggle-on/--thumb-on`; hooks `segment`, `progress-fill`, `cell`, `data-author="ai"`; deleted toggle, checkbox, dialog-option, scrim and dialog blur, gutter, inline-comment edge, finding ring and button-opacity rules. Added `states.html` look (disabled tokens, ink progress, nav-item text fix).
Skipped: `--x-ai-tint` stays private (no shared "AI wash" token). `--check-bg/-fg`, `--ok-solid` left at fallbacks (already right for an ink accent).
Problems in guide/migration:
- `a { color: var(--link) }` also colours **nav-items** (they are anchors): states.html showed "Metrics" blue. Base should exclude `[data-ui="nav-item"]` from the `a` rule, or the guide should say so.
- Migration says repaint AI blocks with `[data-author="ai"]`; one bare selector also hits chat messages, chips, buttons and avatars. Needed `:is(tile, card, banner, draft, inline-comment)[data-author="ai"]`. Say so.
- Migration line numbers (132, 219 ...) were stale against the file; a rule-name list would age better.
- `--scroll-color` is described as only the `auto` switch, but its fallback syntax takes a full "thumb track" value; unclear, I kept `--scroll-thumb/-track`.
- Segment hook: `[data-ui="segment"][data-selected]` still needs a `color` rule; `--seg-on` has no text pair token.
