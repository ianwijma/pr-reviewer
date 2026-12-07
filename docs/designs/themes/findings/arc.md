# Findings: Arc theme (arc.css)

Result: 11 screens, light + dark, `--states --compare` = 0 failures, 0 layout moves. Lowest measured contrast 4.55 (inbox dark). Images: `screenshots/themes/arc/arc-<screen>.png` (+ `-light/-dark`, `-states-*`, `before/`).
Sourced from arc.net (fetched): brand blue #3139FB, deep blue #2404AA, offwhite #FFFCEC, focus outline #96C4FF, red #FB3A4D. arc.net is now a farewell page, no product screenshots available (Wikipedia screenshot is 382px). Everything else (washes, surfaces, radii, shadows) is estimated by eye.

## A. Missing / unclear / awkward hooks

- `review.viewer`, `review.findings`, `chat.viewer`: no gap between regions and `overflow` is not clipped, so a card radius is only partly visible (children like the hunk row and `.toolbar` paint square over the corners). Wanted: a "floating card" wrapper like `inbox.content` for review and chat (`review.content`).
- No gutter hook between regions: the Arc "floating card on tinted window" needs margin. Only shadows can fake it. A token `--card-gap` would help.
- `bulk.detail.summary` carries `data-ui="card"`: the generic `[data-ui="card"]` rule (same weight, later in my file) overrode my hook rule. Fix needed `:not([data-never])` to win. Order trap: hook rules must come after the data-ui rules, or be raised.
- `settings.appearance.themes.item.source`: "Yours" uses `data-tone="ai"` and "In use" uses `data-tone="low"` (green). Both break "AI hue only for AI" and "green only for status". Needs its own tones (`outline`/`accent`).
- `review.files.file.ai-dot[data-risk="high"]` base rule makes the dot red: an AI marker should stay the AI hue. Themes must override.
- `inline-comment[data-tone="ai"]` base sets `border-left-color: var(--bad)`: red edge on an AI comment. Severity belongs on the chip; I overrode to `--ai`.
- No hook for the diff line number gutter background when a line is selected (works via `$=` suffix, but only after reading base.css).
- `data-ui="avatar"` has no `data-author="ai"` variant in the HTML; I added a rule that never matches. Request: mark AI avatars.
- No hook on the "Next reviewable" band's rule except `inbox.nextup` box-shadow; fine, but not stated in THEMING.md as the "thin rule" place.
- `app.topbar.nav.item.key` sits on a keycap over a coloured wash: contrast depends on the wash; the keycap fill must be near-opaque (I used .88 alpha dark).

## B. Missing tokens

- `--key-ring` (keycap outline). `--border-strong` is too bright in dark for keycaps and drops text 4.4:1 on the ring pixels ("or" next to a keycap in shortcuts.footer). I defined `--key-ring` locally.
- `--card-lift` (the card shadow stack: ring + wide soft + tight). `--shadow-card` is one flat recipe; floating-card themes need two levels.
- `--keycap-fill`: keycap uses `--ctl-top`, which is translucent in glass themes and unreadable over washes.
- `--on-accent` has no dark variant guidance when `--tint-fill` stops are lighter than `--accent-fill` (the gradient stop failed at 4.31, base accent passed).
- `--ai-fill` (solid AI fill for AI buttons / bubbles): only `--ai`+`--ai-bg` exist, so AI surfaces are always tints.
- `--hunk-fg`, `--syn-*` have no `-bg-selected` guard: selected diff line tint (accent 16%) pushed syntax colours to 4.43; I had to lower it to 9%.

## C. THEMING.md: wrong, silent or confusing

- Section 3 table lists `data-prr="app.backdrop"` as a slot, but the starter and base.css do not paint it; wash tokens only reach the page through the body rule in the starter. Say: "put washes on `app.backdrop`, keep `app.body` a flat `--bg`".
- "Glass only on chrome": review `file-header`, `drafts`, chat `composer.input` are glass in base.css. Unclear if themes should keep that. I flattened the file header and chat input.
- Section 7 says check-theme "renders base.css plus the theme". It also replaces `switch.js`, so `window.prrTheme` is undefined and **settings-appearance theme cards (`tile`, `theme-swatch`, mode `segmented`, Use/In use) are never rendered** (header says "Theme 0"). They cannot be checked for contrast. Workaround: a Playwright script that opens `settings-appearance.html?theme=arc&mode=dark` with the real switch.js (see tips).
- `--compare` default reference is `liquid-glass.css`, a file other agents may edit. During parallel work I got 152 differing hooks once, then 0 on rerun with identical CSS. Say so, or pin a reference snapshot.
- States: doc says data-current wins over selected; fine. But no word on `data-held` hover (`bulk members` rows): I added hover that excludes held.
- Sidebars: "Sidebar (inbox, bulk-less settings)" is cryptic. Review and bulk use glass panels (`review.files`, `bulk.clusters`) that are not mentioned in section 3 as "sidebar-like", they take `--sidebar-fill` from base.css.
- Section 5 rule 1 forbids `border-width`, yet `box-shadow: inset 0 0 0 1px` is the only way to make rings: say rings via box-shadow are OK.
- `--wash-a/b/c` are listed as tokens but nothing in base.css reads them (only the starter body rule does).

## D. Check-tool issues

- Shared scratchpad: another agent overwrote my `run.sh` while it was running (bash reads scripts lazily), corrupting a run. Use a private subfolder per agent.
- Output goes to one flat folder; passing an outDir like `screenshots/themes/arc` works, but the side-by-side is only 2000px wide display (2880x940 file): hard to read text. Per-mode PNGs (1440x900) are the right ones to inspect.
- `--states` forces hover/active/focus on a *sample*; the sample picked the same inbox row for the saved image, so states images look identical to the normal one. A per-state sheet would help.
- Gradient + translucent glass: the forced-state model uses per-gradient-stop worst case. My first primary gradient passed idle (4.48 shown as fail) and failed hover at 4.31: hover filter `brightness(1.05)` is not in the idle measure but is in states.
- Contrast sampling counts keycap box-shadow pixels near text: text next to a keycap fails because of the ring, not the text colour.
- Exit code 1 only prints the first few offenders; I had to grep the log.
- No check that a theme paints `app.backdrop`, nor for purple-in-non-AI (hue rules) or red-on-selection: product rules are unchecked.

## E. Tips for the next agent

- Order that worked: (1) tokens, (2) `app.backdrop` + chrome, (3) widgets (button/chip/keycap/avatar), (4) per screen: inbox, review, chat, bulk, dialogs, settings, (5) `--states`, (6) look at per-mode PNGs at full size.
- Run baseline on all screens first and save to `before/`: it shows which screens the old theme left to base.css (review/chat/bulk/dialogs were mostly unthemed).
- Pick the AI hue first and keep it far from the accent: azure (#2461ee) vs violet (#6a2fc4). Brand blue #3139FB is too close to violet; I used azure.
- Avoid violet in syntax colours, avatars, washes near chrome: otherwise AI content stops being distinct. Syntax: teal keyword, amber string, azure function.
- Dark mode: raise wash alpha (0.34 to 0.44) or the window looks flat black; contrast was still fine because content cards are solid.
- Keycaps, chips and pills sitting on coloured washes: use near-opaque fills; translucent fills are what fail contrast.
- Primary gradient: check both stops with white AND the hover filter (`brightness(.92)` darkens, `1.05` lightens; mine failed with lightening). Darken both stops until ~5:1.
- Raise specificity with `:not([data-never])` when a generic `[data-ui=...]` rule wins by order.
- Use `color-mix(in srgb, var(--ai) N%, transparent)` for AI rings instead of adding tokens.
- Do not put `backdrop-filter` on elements that contain text with measured contrast if the backdrop is busy: the check measures real pixels and finds the worst spot.
- Quick sanity commands: `check-hooks.mjs`, and `--compare --block-fonts` (fallback font: 0 moves with Marlin Soft SQ missing).
- With `--app-inset: 8px` the bulk right column gets narrower: `bulk.confirm.comment` (fixed height) now lets its disclosure line cross the box edge (contrast fail on the field ring). Theme workaround: no ring on that box. Structure fix wanted (min-height).
- A later generic `[data-ui="field"], [data-prr=...]` rule in the same file beat my hook rule: use `:not([data-never])` or order hook rules last.
- Settings-appearance preview: scratch Playwright script (Write tool only) loading `?theme=<id>&mode=<m>` and waiting ~1.8 s for iframes.
