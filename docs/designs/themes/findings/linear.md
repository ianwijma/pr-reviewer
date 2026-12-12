# Findings: Linear theme (`themes/linear.css`)

Result: 11 screens, light + dark, `check-theme --states --compare` exit 0 on all, 0 layout diffs, lowest contrast 4.73 (bulk dark). Also 0 diffs with `--block-fonts` (review, settings).
Sources: Linear's published CSS custom properties (`static.linear.app/web/_next/static/css/*.css`, grep `--color-`), marketing page screenshots.

## 1. Hooks: missing, unclear, awkward

- `settings.appearance.themes.item.source` (settings-appearance): the page sets `data-tone="ai"` on the "Yours" badge. It is not AI, but themes paint tone=ai in the AI hue. I had to override this one hook back to neutral. Page markup should use `outline`/`info`.
- `review.findings.notice`, `settings.ai.runs.notice`: AI notes, but marked `data-ui="banner" data-tone="info"`, so they get the accent tint. Needed `[data-ui="banner"][data-prr="..."]` overrides (a 1-attribute rule loses to the base 2-attribute rule). A `data-tone="ai"` banner would fix it.
- No single "this is AI" selector. AI elements are spread over `data-tone="ai"`, `data-variant="ai"`, `data-author="ai"`, `ai-dot`, `inline-comment[data-tone=ai]`, `chat.drawer.message.author`, `*.cursor`. Keeping one hue means touching ~10 rules. A shared `data-ai` attribute would be easier.
- `review.files.file.ai-dot[data-risk="high"]` (review): base paints it `--bad` with a white ring, so an AI marker turns red. Overrode to the AI hue.
- `[data-prr$="diff.line.old-number|new-number|sign"]` on add/del lines (review, chat): base mixes 18% status over `--surface` and keeps `--text-3`. In dark this is 4.42:1 (fail). Needed 6 selectors (`:is()` helps) to restyle.
- `[data-ui="dialog"]` and `[data-ui="scrim"]` (all dialogs): base hard-codes `backdrop-filter: blur(...)`; `--blur: none` does not reach them. A flat theme must repeat `backdrop-filter: none` on both.
- `review.files`, `bulk.clusters`, `review.drafts`, `review.viewer.file-header`, `chat.file-header`, `chat.drawer.composer.input` (base "floating glass"): a flat theme has to override background, shadow, radius and backdrop-filter on each. One group token/hook for "floating panel" would help.
- `[data-ui="tab"][data-current]` (review): base draws a 1px `--sel-ring` ring. Quiet themes must flatten it. Same for `palette-item`, `review.files.file`, `bulk.clusters.item` current rings.
- `[data-current]::before` rule marker: I set `--current-rule-w: 2px` and saw it only on inbox rows, not on sidebar nav items or review files (not verified why). The guide says it works on all of them.
- No mockup contains a `data-disabled` button, an empty state, an error field or a loading state. Only "assumed styled" for these; I verified disabled by injecting the attribute.

## 2. Tokens I needed that do not exist

- `--gutter-add` / `--gutter-del`: line-number column on added/removed lines (see hook note above).
- `--ctl-edge`: `--border-strong` is used both for quiet outlines (chips, chat context chips, drafts) and for checkbox/radio outlines. A quiet theme wants the first soft and the second visible. I made a private `--ctl-edge`.
- `--ai-line` (AI hue outline at low strength): I repeated `color-mix(in srgb, var(--ai) 28%, ...)` six times.
- `--tint-fill-hover`: the product's primary gets lighter on hover, but hover is filter-only and a lighter fill breaks `--on-accent` (white on #828fff is 2.9:1). I deepened the base fill instead.
- `--diff-sel` (selected diff line): base uses `color-mix(var(--accent) 17%, var(--surface))`, not a token.
- `--scrim-blur`: dialog blur radius.
- `--syn-num`, `--syn-type`, `--syn-punct`: only 4 syntax tokens exist.
- `--ai-fg` (text on a solid AI fill): `--on-accent` has no AI twin.

## 3. THEMING.md: wrong, silent, confusing

- §4 `--accent-fg` "text on `--accent`" but the inbox checkbox/toggle rules put it on `--accent-fill`. With a light dark-mode accent (`--accent` #8791ff, dark `--accent-fg`) a checked toggle thumb or tick turns dark on indigo. Not stated which foreground pairs with which fill. I forced `#fff` on the toggle thumb.
- §4 says change letter-spacing/weights "only through tokens", §7 says `--compare` must print 0. These conflict: `--ls-body: -.003em` gave 172 differing hooks (text widths). Same for non-default `--fw-*` with a static fallback font. The guide should say: text-width moves are expected; compare tolerates or ignores them.
- §4 `--r-pill` is "shape only", but it drives chips, tabs, segmented, file rows, palette items. A squarish theme (Linear 6px) must set it to 6px; the name suggests pill only.
- §4 `--sel-ring` is used for 1px rings on tabs, file rows, clusters, palette items, but the table only says "its ring".
- §3 hook map does not list `settings.appearance.themes.item.source` tone behaviour, `*.ai-confirm.header.badge`, or that chips with `data-tone="ai"` are used for non-AI things.
- §7 "check renders the theme you give it": true, but it also stubs `switch.js`, so the Appearance cards are never built (see tool notes). Guide is silent on this.
- §10 is stale: it says linear is inbox-only and other screens come from base.css.
- Silent: product rules (approve neutral, one primary, red never on selection, AI hue). A theme has to read them from the brief; they should live in §5.
- Silent: how `filter: brightness()` hover/active on primary interacts with the 4.5:1 rule. Leave margin (I kept white on `#5a66d0` at 4.95:1).
- §2/§7 mention `?theme=` only for the mock; it also works on `settings-appearance.html` and is the only way to see theme cards.

## 4. Check-tool problems

- `settings-appearance`: the theme cards (`ui=theme-card`, `settings.appearance.themes.item.*`, "Theme 0") are empty, because `switch.js` is replaced by a stub. Contrast and look of cards are never tested. I screenshotted the real page with `?theme=linear&mode=` instead.
- `--states` writes a PNG only for inbox (`-states-light/dark.png`); other screens print numbers but no image. The inbox states image looks identical to the normal one, so forced hover cannot be eyeballed.
- State sample is "first N elements" (4 buttons, 3 nav items): mostly topbar. Dialog buttons, primary buttons in review, the AI variant, and disabled are not sampled; `data-disabled` is never forced.
- No non-text contrast (borders, toggle track, checkbox edge, focus ring) is measured.
- Unclear whether forced hover measures `filter` changes (brightness) on gradient/solid primary.
- `--compare` flags text-width moves from font/tracking tokens (see §3). Output is long (~20-170 lines); I had to grep it.
- Shared scratchpad: another agent overwrote my `run.sh` and `shot.mjs` mid-session (same folder name). Use a unique subfolder.

## 5. Tips for the next agent

Order that worked (about 5 runs to green):
1. Fetch the product's real tokens first: `curl` the page, list `href=...css`, concatenate, `grep -o '\-\-color-[a-z0-9-]*:[^;}]*' | sort -u`. Gave exact dark/light ladders, hairlines, accent, status, fonts, weights (510/590/680), radii.
2. Write the full token block (light-dark everywhere) and almost no rules. Run all screens once and read only the failures.
3. Then flatten chrome with hook rules (topbar, sidebar, files, clusters, dialogs, drafts).
4. Then view 1x per-mode images, then 2x crops (own script, `deviceScaleFactor: 2`, `clip`) for details.
5. Rerun everything after every batch; it is fast (about 1 min for 11 screens).

What worked / pitfalls:
- Dark add/del tints: mix the status colour 10% (line) and 22% (strong) over `--surface`; give numbers `--text-2` on the strong tint.
- Do not dim keycaps with `opacity` inside the primary button: contrast fell to 4.07. Use a border only.
- `--ok-fill` with white text fails (3.17). Tick and done-step use `--ok` (darker) plus `--on-ok`.
- Light-mode `--text-3` of the product (#6f6e77) fails on grey surfaces; I darkened to #63626b.
- Pick the AI hue away from the accent (indigo) and status colours: orchid. Then move syntax keyword colour off violet (teal) so code does not look like AI content.
- Make the selection language consistent: current = neutral fill + thin accent rule, ticked = tinted accent fill, option/theme card = 1px accent ring. User chat bubble neutral, so Send stays the only solid indigo.
- Keep `--ls-*` and `--fw-*` default if you need `--compare` = 0 (static fallback fonts widen).
- Inter is not installed here, so everything renders in the fallback; `--block-fonts` passed with 0 diffs, so the stack is safe.
- Test states the mockups lack by injecting `data-disabled` with a short Playwright script.
- Use `:is()` to group the six gutter selectors; use `[data-ui="banner"][data-prr="x"]` to beat base banner rules.
- Own screenshot script with the real `switch.js` (`?theme=x&mode=dark`) is the only way to see Appearance cards.

## 6. Adoption pass (MIGRATION.md 2.2 + THEMING.md update)

Result after adoption: 12 screens incl. `states`, light + dark, exit 0, 0 layout moves (also with `--block-fonts`), lowest contrast 4.69 (review, light). The file is about 45 lines shorter.

Applied: `--ctl-edge` shared; `--check-bg/-fg`, `--link`, `--seg-on`, `--toggle-on/--thumb-on`, `--bubble-me-*`, `--dialog-blur/--scrim-blur: none`, `--code-bg`, `--composer-bg`, `--file-header-shadow`, `--ai-line`, `--gutter-add/-del/-text`, `--diff-sel`, `--disabled-fg/-bg` (no opacity); `segment`, `cell`, `progress-fill`, `data-author="ai"` hooks; dropped tick/step-done, "Yours", dialog option, findings current ring, inline AI comment, dialog/scrim rules; removed `--fw-*` overrides.
Skipped: `--ok-solid` (fallback `--ok` + `--on-ok` equals my old rule), `--current-ring` (default `--focus` is right), `data-alt`, `data-screen`, `data-ui="gutter"`/`panel-header`/`dialog-header` (no rule needed any more).

Problems in the guide or migration note:
- `data-author="ai"` (MIGRATION 1.2): reads as if base repaints AI content; base paints nothing for it, it is only a selector. I added `[data-ui="banner"][data-author="ai"]` and `[data-ui="card"][data-author="ai"]` myself.
- THEMING 5 rule 2 (weights at defaults) is stricter than the tool: Linear's 510/590 gave compare 0. MIGRATION 2.2 does not say to drop them. I dropped them; the product look loses a little.
- `--gutter-text` is one token for plain and tinted gutters: to keep 4.5:1 on add/del I had to make `--gutter-add/-del` very light. A second token (`--gutter-text-on-tint`) would allow a stronger tint.
- States: `[data-ui="field"]` box-shadow rules in a theme beat base's `[data-invalid]` ring (same weight, theme later). A theme must repeat `[data-ui="field"][data-invalid]`. Not in THEMING 7.
- States: `nav-item` in `states.html` has no hook colour, so it shows the link colour (indigo) until the theme sets `[data-ui="nav-item"] { color }`. Not in THEMING 7.
- BB-08: the new marker also lands on the top-bar nav. Fixed by re-scoping `--current-rule-w: 0px` on `app.topbar.nav.item`; the guide mentions re-scoping but not this use.
- MIGRATION 2.2 line numbers are stale (as warned). Row "273 Yours repaint" is right; "In use" is now `info` (indigo tint), fine for Linear.
- The check tool still shows keycap "spill" risk only for outer rings; I switched keycap rings to inset as advised.

## 7. M10 hardening pass (app matrix)

- Fixed (hard rules): disabled own-PR verdict option in the submit dialog (the app dims it with `opacity: .55`; the theme keeps it at full opacity so `--disabled-fg` is measured), and `--on-bad-fill` (dark glyph on the light dark-mode `--bad`).
- Advice, left as is: `prr theme check` warns that dark `--row-hover` (#121314) is 1.02:1 against `--surface` (#0f1011) and there is no ring. Linear's own hover is that quiet; the neutral fill is the Linear look. A theme may break advice (decision 39); raise `--row-hover` a step if hover must be visible.

## Counts

Hooks 10, tokens 8, doc 10, tool 7, tips 12 (items above).
