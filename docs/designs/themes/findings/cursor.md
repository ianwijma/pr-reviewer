# Findings: cursor theme

Result: 11 screens, light + dark, `check-theme --states --compare`: 0 contrast failures, 0 layout diffs. Lowest ratio 4.65 (inbox/bulk light).
Sourced: cursor.com `--color-theme-*` CSS (bg, fg, card ramp, borders, accent, fonts). Estimated: light syntax, diff tints, AI hue, status text, fonts (CursorGothic absent).

## Missing / unclear / awkward hooks
- `[data-current]::before` marker has width 0 on `app.sidebar.item`, `review.files.file`, and top-bar nav items (screens inbox, review, bulk). Cause: prr.css `.side a::before`, `.nav a::before`, `.tree .f::before` out-weigh `[data-current]::before`. Only `.row`, `.cl`, `.it` work. Workaround: `[data-prr="app.sidebar.item"][data-current]::before { width: var(--current-rule-w) }`. Fix in prr.css.
- Diff lines (`review.viewer.diff.line`, `chat.diff.line`) have no `::before` marker. Gutter cells paint over the line's `inset` box-shadow, so a line marker is invisible. Used `box-shadow` on `...diff.line.old-number` instead. Wanted: marker slot or the same `--current-rule` token for diff lines.
- `ui="inline-comment"[data-tone="ai"]` in base.css hard-codes `border-left-color: var(--bad)` (red on an AI element; breaks "AI = one hue"). Had to override it.
- `base.css` uses `--accent` (orange here) for: selected diff line tint, checkbox checked, radio, option ring, tile ring, step-number current, table current row (`accent-bg`), meter fill, palette match. A near-monochrome theme must override ~10 rules. Wanted tokens `--check-fill`, `--meter-fill`, `--sel-line-bg`.
- `data-ui="banner"/"chip" tone info` and `tone accent` use `--accent-bg`; I had to make it a neutral tint. Doc says "tinted fill: current row". Unclear which uses to expect.
- No hook or token for the AI side of `bulk.detail.summary` and `review.findings.notice`: both are AI content but not `data-tone="ai"`. Styled by hook.
- `review.findings.item[data-current]` uses `outline-color: var(--focus)`: the keyboard cursor looks like a focus ring (thick orange). Reset to neutral. Wanted `--current-ring` token.
- `data-ui="draft"` has no `data-tone`/kind for AI drafts; I wrote a speculative `[data-tone="ai"]` rule that matches nothing. Check if drafts need it.
- Hint: `data-prr$="diff"` exists (mono font). Good. `[data-prr$="diff.line.sign"]` suffix selectors worked well for both review and chat.

## Tokens I needed that do not exist
- `--check-fill`, `--meter-fill`, `--sel-line-bg` (see above).
- `--gutter-add`, `--gutter-del`: base.css computes `color-mix(var(--ok) 18%, var(--surface))`, which gave 4.04:1 for line numbers. I defined private `--cx-gut-add/del`. A guide token pair would help every theme.
- `--sel-line-bg` (neutral selection tint on diff lines). Private `--cx-sel`.
- `--key-ring` for keycaps (private `--cx-key`).
- `--on-ok` exists in base but `--ok-fill` text pair is undocumented: I used `--ok` as fill for ticks/steps to reach 4.5.

## THEMING.md wrong, silent or confusing
- "`--compare` must print 0" is silent about fonts and weights: a different font fallback order, or `font-weight: 500` on chips, moves boxes (hundreds of hooks, text widths). Only `--font` stack ending `... "Segoe UI", system-ui, sans-serif` matched liquid-glass here (Helvetica/Arial resolve to Liberation Sans via fontconfig). Weight rules on chip/button/nav broke the compare. Guide lists weights as allowed; it should say weights must equal the reference or compare fails. I removed all `font-weight` rules (so Cursor's medium-weight feel is lost).
- Guide says `data-selected` on segmented options and `data-current` on tabs; both fine. But `settings-ai` / `settings-appearance` are listed as screens, while `check-theme` accepts them as names: guide should say so.
- Section 4 says `--focus-width` default 2px "used by structure"; `:focus-visible` is only in the starter, not prr.css. Themes must write the rule.
- Guide says current-rule works on "rows, nav items, clusters, files and palette items": not true for nav items and files (see bug above).
- Rule 10 (no border widths) vs `outline`: `outline-width` is structure; colour only is possible.
- `app.sidebar` "bulk-less settings" wording is unclear.
- Status section says other themes only style inbox; base.css is much bigger now (233 lines vs the 251 I read first): it changed during my work. Re-read it before the final run.

## Check-tool problems
- `settings-appearance`: theme cards are built by JS after load; the tool screenshots before they exist ("Theme 0", 53 text elements). Theme-card contrast and states are never checked. I made `cursor-settings-appearance-cards.png` by hand (14 cards, rendered fine).
- Keycap shadows with spread (`0 0 0 1px`) leak 1px into the neighbouring text node box (` or ` between two keycaps, `shortcuts.footer.close.label`): false 3.2:1 failure. Fix: use `inset` shadows on keycaps. The measure uses the text node box including spaces.
- `--compare` prints 265 diffs for a font change, with no hint that fonts are the cause. A summary of "which property" would help (width only vs. y moved).
- `--states` image only shows one forced state (hover on first row); `-states-` PNG looks identical to the normal one.
- Output dir name collides if several agents share a scratchpad: my `before.log` was overwritten by another agent's run (it showed `chatgpt` rows). Use a unique dir name.
- Gradient warning never fired (no gradients used).

## Tips for the next agent
- Order that worked: (1) tokens from the real site CSS (curl the site's stylesheet, grep `--color-`), (2) run check on all screens to get a baseline, (3) fix contrast and `--compare` by tokens/fonts first, (4) hook overrides for base.css rules that use `--accent`, (5) zoom with 2x element crops.
- Make a `run.sh` that loops all 11 screens with `--states --compare` and greps only failures.
- Write a small playwright crop script (`deviceScaleFactor: 2`, `clip`) for zoom passes. The full 1440 view hides 2px markers.
- Probe computed styles with `getComputedStyle(el, '::before').width` to debug marker problems.
- Near-monochrome themes: set `--accent-bg` neutral, override `--accent` uses (checkbox, radio, option, meter, step) with `--text` / `--accent-fill`.
- Diff: set `--gutter`, add/del gutters, number colour `--text-2` on tinted lines, signs `--ok`/`--bad` darkened. Dark `--ok` #3fa266 failed 4.26 on tinted rows; #56b88a passes.
- Selected diff lines: neutral warm tint plus orange 2px marker; orange tint reads as red/brown next to red deletions.
- Amber vs orange: use yellow (#6b5700 / #e3bf3b) for `--warn`.
- Pitfall: `[data-ui="tab"]` base rule draws an all-around ring (`sel-ring`); replace with `inset 0 -2px 0` for an editor-tab underline.
- Pitfall: dialogs in base.css have a hard 40px `backdrop-filter`; `--blur: none` does not reach it. Override `[data-ui="dialog"]` and `[data-ui="scrim"]`.
- Pitfall: `[data-prr="review.viewer.file-header"]` in base has a heavy 10px drop shadow; flatten it for flat themes.

## Real-app matrix round (M10 WP7)

- Pitfall: `[data-prr$="diff"]` also matches the `settings.review.diff` section, so the mono font moved settings labels (8 layout moves vs Raycast). Name the real diff hooks (`review.viewer.diff`, `chat.diff`).
- `opacity: .8` on a keycap in a button is text opacity: it failed 4.5:1 on the disabled Approve key. Keep the glyph at full strength, dim only the ring.
- `write.css` dims the disabled verdict option with `opacity: .55`; theme sets `opacity: 1`. Better to drop it in structure.
- Token `--on-bad-fill` added (dark glyph on the light dark-mode `--bad`).
