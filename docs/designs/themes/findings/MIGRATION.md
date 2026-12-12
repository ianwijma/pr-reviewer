# Migration: adopt the new shared system in each theme

Why: the shared system gained tokens, hooks and bug fixes. Many theme rules now exist only as workarounds for things base now does.
Moving to the new names makes the theme shorter and keeps it from drifting.

Rule: adopt, then run `node themes/tools/check-theme.mjs themes/<t>.css all --states --compare --out <file>` until exit 0.
Then run it again with `--block-fonts` until exit 0. Renders may change only where you intend.
Rows below name the selector or token, never a line number. Search the theme file for it.

Reading the tables: **delete** = the rule or declaration equals the new default. **token** = move the value into a `:root` token. **review** = the render changes; look at the PNG and keep or undo on purpose.

---

## Round 4 (M10, 2026-12-13)

Hooks did not change for themes: the app's hook list is now in `theming/hooks.md` and CI keeps it equal to the app (`scripts/check-hooks-doc.mjs`). Base changes, no theme edit needed (the built-in themes pass the app matrix):

| Change | What a theme may do |
|---|---|
| `[data-disabled]` rules in `base.css` skip `data-disabled="false"` (the command palette sets it on enabled items) | Your own disabled rules: add `:where(:not([data-disabled="false"]))` |
| `--on-bad-fill` default is `light-dark(#fff, #1a0508)` (was white) | Remove a theme workaround for dark mode, or keep your own value |
| Verdict options in the submit dialog use `--disabled-bg` / `--disabled-fg`, no `opacity` | Delete a workaround that restored full opacity |
| `data-ui="quote"` on `review.tasks.item.quote` uses `--field` (the mockup copy of `base.css` now has this rule too) | none |

## Round 2 (2026-12-08)

Everything here is **optional**. Round 2 changed the shared system, and every theme was fixed mechanically so its renders stayed identical, except the intended changes listed at the end. A theme may adopt the new names to get shorter; none must.

### What changed in the shared system, and what a theme may adopt

| Change | What it means | A theme may |
|---|---|---|
| Base `a` rule | Base colours only `a:where(:not([data-ui]))` and `[data-ui="link"]`. An `<a>` with its own kind (`nav-item`, sidebar item, tab) inherits its colour (zero-weight `a:where([data-ui]) { color: inherit }`). | Delete rules that only un-blue nav items. Set `--link` for real links. |
| `data-author` | One meaning: who WROTE a content block. It sits only on content blocks (chat AI messages, findings items and notice, drafts items, AI inline comments, `bulk.detail.summary`, `settings.ai.runs.notice`, inbox AI summary and run boxes, ai-dot). It is **removed from buttons and chips**: buttons keep `data-variant="ai"`, chips keep `data-tone="ai"`. | Keep repaints on `[data-author="ai"]` for content. Delete any such rule that targeted a button or chip (use `data-variant` / `data-tone`). |
| `--check-edge`, `--radio-dot` | Split from `--check-bg`. `--check-bg` is now the checkbox **fill** only. `--check-edge` = checked checkbox border (falls back to `--check-bg`). `--radio-dot` = checked radio ring and dot, and the selected option ring (falls back to `--check-bg`). | Set them when edge or dot should differ from the fill (a white-fill checkbox with a dark edge, KDE style). |
| `--seg-on-fg` | Text colour of the selected segment (falls back to `--text`). | Replace `[data-ui="segmented"] [data-selected] { color }` rules. |
| `--gutter-text-on-tint` | Gutter number colour on add and del rows (falls back to `--gutter-text`). The +/- sign keeps `--ok` / `--bad`. | Set it when `--gutter-text` fails contrast on `--gutter-add` / `--gutter-del`. |
| Invalid ring | `[data-invalid]` is an **outline** (`--focus-width`, colour `--invalid-ring`, falls back to `--bad`, offset 1px). A field `box-shadow` can no longer hide it. | Delete the `box-shadow` repeats on `[data-invalid]` / `field-invalid`. Set `--invalid-ring` for the colour. Intended render change on `states.html`, every theme. |
| `data-surface="panel"` / `"well"` | A second kind next to `data-ui`. `panel` = floating or side framed region (review files, findings, drafts, viewer; chat viewer, drawer; bulk clusters, detail, confirm; inbox preview; settings content panels). `well` = search or input well (`app.topbar.search`, `palette.input`, `chat.drawer.composer.input`, every `[data-ui="search"]`). Base paints nothing from it. | Replace long hook lists with `[data-surface="panel"]` and `[data-surface="well"]`. Raycast's well list is the first candidate. |
| `palette.input` | No longer `data-ui="dialog-header"` (an input is not a header). | Win95, GNOME and KDE rely on the old kind: mechanical `[data-prr="palette.input"]` selectors were added next to `[data-ui="dialog-header"]`. Tidy them: use `[data-surface="well"]` or write the input look on its own. |
| Lights slot | New first child of the top bar: `[data-prr="app.topbar.lights"]` (`data-ui="lights"`), width `--topbar-lights-w` (default `0px`, so no gap, no layout change). | Set `--topbar-lights-w` and paint window dots on the slot. Aqua did (see below). `check-theme --compare` copies the slot width into the reference, so the slot is compared fairly. |
| Palette-theme chips | `palette-theme.html` now matches `settings-appearance`: "Yours" = `outline`, "In use" = `info` (were `ai` and `low`). | Delete repaints of the old tones there. Intended render change on the `palette-theme` screen, every theme. |
| New screens (connect*, merge*, bulk-confirm, bulk-run, ai-jobs, metrics, audit, banners, settings-review/keyboard/disclosure/data) | Base gained: `banner` tones `bad` and `muted`; kinds `chart` `chart-grid` `chart-line` `chart-dot` (`check-hooks` KINDS too); wizard steps (`[data-prr$="steps"]`, `.step`, `.step.number`, `data-state`); generic `table` row states (`tr[data-current]`, `tr[data-held]`); `ai-jobs.panel` / `ai-jobs.drawer` surfaces; `bulk-run.progress.bar` segments. Only Raycast is styled so far. | Other themes: check the new screens with `check-theme`, repaint banner tones `bad`/`muted`, steps and table row states if the base look does not fit. Existing screens must not change. |
| Round 2: review-overview / -conversation / -checks, confirm-progress; nav has six items (Audit log added); merge-blocked red rows | Base gained: button `data-variant="text"`; `[data-prr$="gates.item"][data-tone="bad"]` and `confirm-progress.list.item` tone `bad` / `muted` rules; `review.overview.summary.concern.step` shares the `review.files.group.step` rule; `check-hooks` family `review-*`. Raycast gained the token `--on-bad-fill` and the shared step rule. | Other themes: add `--on-bad-fill`, repaint the `bad` rows (marker must keep 4.5:1; use `--bad`, not a light fill, for white text), the text button and the concern step. Nav is wider: check the top bar for clipping. |
| Inbox "Start AI review" | `data-variant="primary"` (solid, theme accent) plus a small badge inside: `<span data-ui="ai-badge">AI</span>` (`inbox.bulkbar.action.ai-review.badge`). Base: transparent, inherits the button text colour, 1px ring in `currentColor`, `--r-xs`. It passes contrast on any fill. | Leave it. Restyle `[data-ui="ai-badge"]` only for shape. Intended render change on `inbox`, every theme. |
| Font-weight rule | Unchanged but now checked by the fonts report: keep `--fw-*`, `--ls-*` and `font-weight` at their defaults on text whose box size comes from content. Use colour for emphasis. A weight change is fine only where `--compare` still reports 0 (a fixed-width cell). | Remove weight overrides that cause `size-only` moves. |
| Docs in code | `base.css` header documents `data-author`, `--on-sel` (sets only the selected element's own text colour; children with their own colour rules keep them), `[data-ui="gutter"]`, `progress-fill` on bulk cluster segments (style the plain fill with `[data-ui="progress-fill"]:not([data-tone])`), and `option.meter.fill` (the settings meter fill, not a `progress-fill`). `_starter.css` has commented examples of every new token. | Copy from the starter. |

### Tool changes (check-theme, check-hooks, build-manifest)

| Change | Use |
|---|---|
| `--out <file>` or `--out=<file>` on all three tools (also `check-hooks --map`) | The tool writes everything it prints to that file too. No shell redirects. `build-manifest` keeps `--write` for `manifest.js`. |
| `--out-dir=<dir>` | Names the render folder. A 3rd positional is accepted as the out dir only if it contains a path separator. |
| Screens | A comma list (`review,chat`) or `all`. An unknown screen name fails with a message and creates no stray folder. |
| `all` summary | Columns `worst L` and `worst D` (worst contrast ratio per screen) and the overall worst on the final line. A single-screen `RESULT` line prints them too. |
| Theme-card previews | A page loaded with `?theme=<id>` loads that theme (`?mode=` respected). Only the top page gets the theme under test. Cards on `settings-appearance` differ per theme. |
| Fonts report | `fonts used: <family> (weight/style) ...` from the browser, for body text, a heading, a button and mono code. Printed once per theme in `all` mode, also with `--block-fonts`. |
| `check-hooks` | Accepts kinds `ai-badge`, `lights`, `decoration` and `data-surface` values `panel` / `well` in `--map` output. |

Example: `node themes/tools/check-theme.mjs themes/raycast.css all --states --compare --out scratch/r.txt`

### Mechanical fixes made this round (renders unchanged)

| Theme | Fix | Tidy option |
|---|---|---|
| Win95 | `[data-prr="palette.input"]` added next to `[data-ui="dialog-header"]` in the navy title-bar rule, its child text rule (`h1, h2, b, [data-text]`) and the outline-chip rule; the `palette.input` white text rule remains. | Move the title-bar look onto `palette.input` alone. |
| Win95 | "Yours" chip on the current palette row: rule `[data-ui="palette-item"][data-current] [data-ui="chip"][data-tone="outline"]` (grey bevel chip, not transparent on navy). It now fires for "Yours" since the tone is `outline`. | Keep. |
| GNOME | `[data-prr="palette.input"]` added next to `[data-ui="dialog-header"]` (`background: transparent`). | Use `[data-surface="well"]` or drop it. |
| KDE | `[data-prr="palette.input"]` added next to `[data-ui="dialog-header"]` (`box-shadow: inset 0 -1px 0 var(--border-strong)`); a separate `palette.input` rule also sets `--field` and the same shadow. | Merge the two rules. |
| Aqua | Window dots moved from the brand mark to `[data-prr="app.topbar.lights"]`, with `--topbar-lights-w: 44px`. Intended: dots no longer overlap the brand. | none |
| Aqua | "Yours" chip on selected rows: the chip-recolour rule (`:is(option, tile, clusters, files, palette-item) [data-ui="chip"]:is([data-tone="outline"] ...)`) covers the current palette row. | Keep. |
| Raycast, Discord, Aqua, Arc, Cursor, ChatGPT, Linear, Gmail | `palette.input` has its own rule (no `dialog-header` dependency): nothing needed. | none |
| All themes | Rules relying on `[data-author="ai"]` on buttons or chips: none found (grep). | none |

### Intended render changes this round

| Change | Where visible |
|---|---|
| Base `a` rule | Only a theme that left nav items uncoloured: they now inherit instead of link-blue |
| Invalid ring is an outline | `states.html`, every theme |
| "Yours" outline, "In use" info | `palette-theme`, every theme |
| Lights slot | Aqua top bar, every screen |
| Start AI review: primary plus AI badge | `inbox`, every theme. Check for two primary buttons on the screen and decide. |

---

## 1. For every theme

### 1.1 New tokens (always have a fallback = old behaviour)

| Token | Replaces which workaround |
|---|---|
| `--link` | Private rule on `a, [data-ui="link"]` that only sets `color` |
| `--on-sel` | Per-hook `color` rules on current/selected rows, nav, tabs, palette items, clusters (text on `--sel-bg`). Sets only the element's own text colour. |
| `--ok-solid`, `--on-ok-solid` | Rules on `[data-ui="tick"]` and bulk step number `[data-state="done"]` that set a green fill. **`--on-ok` is replaced by `--on-ok-solid` for ticks and done steps** (base falls back to `--on-ok`, so an unchanged theme looks the same). Delete the old rules and any `--on-ok` override that only served them. |
| `--check-bg`, `--check-fg`, `--check-edge`, `--radio-dot` | Rules on `[data-ui="checkbox"][data-checked]`, `inbox.list.row.checkbox[data-checked]`, `confirm.drafts.item.checkbox`, checked radio/option dot colour. `--check-bg` is the checkbox fill only. |
| `--ctl-edge` | `border-color` on checkbox, radio, option ring (was `--border-strong`) |
| `--seg-on`, `--seg-on-fg` | Rule on `[data-ui="segmented"] [data-selected]` that only sets `background` / `color` |
| `--toggle-on`, `--thumb-on` | Rules on `[data-ui="toggle"][data-checked]` and its `::after` |
| `--bubble-me-bg`, `--bubble-me-fg`, `--bubble-ai-bg` | Rules on `[data-ui="message"][data-author="me"]` / `"ai"` that set colours |
| `--dialog-bg`, `--dialog-radius` | `background` and `border-radius` in the `[data-ui="dialog"]` rule |
| `--dialog-blur`, `--scrim-blur` | `backdrop-filter: none; -webkit-backdrop-filter: none` pairs on `[data-ui="dialog"]` and `[data-ui="scrim"]`. Use `--dialog-blur: none; --scrim-blur: none` |
| `--code-bg` | `background` on `[data-ui="code-block"]` when it is not `--field` |
| `--composer-bg` | `background` on `[data-prr="chat.drawer.composer.input"]` (the input; the composer container stays transparent) |
| `--file-header-shadow` | `box-shadow` on `review.viewer.file-header`, `chat.file-header` |
| `--ai-line` | `border-color` on `inline-comment[data-tone="ai"]` |
| `--current-ring` | `outline-color` on `review.findings.item[data-current]` |
| `--gutter-add`, `--gutter-del`, `--gutter-text`, `--gutter-text-on-tint` | Long `:is(old-number, new-number, sign)` rules for add/del lines and gutter text |
| `--diff-sel` | `background` on `diff.line[data-selected]` |
| `--scroll-color: auto` + `--scroll-width: auto` | Rules like `[data-ui="scroll"] { scrollbar-width: auto; scrollbar-color: auto }` that switch the `::-webkit-scrollbar` rules back on |
| `--disabled-fg`, `--disabled-bg` | Disabled looks you would write by hand (do not use `opacity` on text) |
| `--invalid-ring` | Colour of the invalid outline (default `--bad`) |
| `--topbar-lights-w` | Width of the top-bar lights slot (default `0px`) |

### 1.2 New hooks (attributes now in the screens)

| Hook | Use it instead of |
|---|---|
| `data-ui="segment"` | `[data-ui="segmented"] [data-prr$=".option"]`, `[data-ui="segmented"] span` |
| `data-ui="cell"` + `data-first` / `data-last` | `td`, `table.cell` selectors, `:first-child` / `:last-child` on cells |
| `data-ui="progress-fill"` | `[data-ui="progress"] > i`, `[data-prr$="option.meter.fill"]`, `review.tabs.progress.bar.fill` |
| `data-ui="gutter"` | The three `old-number / new-number / sign` suffix selectors |
| `data-ui="dialog-header"` | Per-dialog header hooks (not `palette.input`, since round 2) |
| `data-ui="panel-header"` | `review.findings.header`, `bulk.clusters.header`, `chat.drawer.header` listed one by one |
| `data-surface="panel"` / `"well"` | Long lists of panel hooks or search-well hooks |
| `data-author="ai"` | AI repaints by hook (`review.findings.item`, `review.drafts.item`, `bulk.detail.summary`, `settings.ai.runs.notice`, AI avatar, AI chat text). Content blocks only; never on buttons or chips. `data-ai` stays the inbox row status. |
| `data-ui="ai-badge"` | Styling the "AI" mark inside Start AI review |
| `data-alt` on all lists | `:nth-child(even)` stripes (bulk members, findings, palette items, repos rows, confirm drafts) |
| `data-screen="<file>"` on `app.shell` | `:has([data-prr="settings.content"])` scopes |
| `data-unread` on two inbox rows | Style by colour only. Never change weight (moves boxes). |

### 1.3 `states.html` must look designed

Open `states.html` in light and dark. Base gives a readable default; make it yours.

- Disabled: every control with `data-disabled` next to its twin. Use `--disabled-fg` / `--disabled-bg`. No `opacity` on text.
- Empty: `empty` blocks (title, hint, button).
- Loading: progress bar, skeleton rows, status text.
- Error: bad notice, warn banner, `data-invalid` field + `field-error`. The ring is an outline now: set `--invalid-ring`, do not repeat it as a `box-shadow`.
- Focus: button, field and row with `data-focused`.
- Scrollbars: the `scroll` box (thumb, track, corner, arrows if any).

### 1.4 Everything else to check

- Theme cards on `settings-appearance` are now measured. Check card, swatches, mode control, "In use" chip.
- Chip tone change on `settings-appearance` and `palette-theme`: "Yours" is `outline` (was `ai`), "In use" is `info` (was `low`). Delete repaints of the old tones. Review every theme.
- Bug fixes that make old overrides obsolete:
  - BB-01: AI inline comment edge is `--ai` (was `--bad`). Remove `border-left-color: var(--ai)` workarounds where the same rule does not reset `border-color`.
  - BB-02: selected `tile` border is `--accent` (was `--ai`).
  - BB-08: `[data-current]::before` now works on nav, sidebar and file tree (`:where()` in `prr.css`). Check you want a marker there. Hacks that force the width can go.
  - BB-11: `:where([data-ui="dialog"]) [data-ui="option"][data-selected]`. A plain `[data-ui="option"][data-selected]` rule now wins in dialogs.
  - BB-04: dialog and scrim blur via tokens.
  - BB-14: scrollbars via `--scroll-color: auto`.
- Do not edit `base.css` or `prr.css`. Do not add `font-weight` or `letter-spacing` on text whose size comes from content.

---

## 2. Per theme

Legend for the note column: D delete, T token, R review.

### 2.1 Raycast (`raycast.css`, log `raycast-theming-findings.md`)

| Workaround now in the file | Replace with | Note |
|---|---|---|
| `[data-ui="scroll"] { scrollbar-width: var(--scroll-width); scrollbar-color: ... }` | nothing | D. Base does the same (BB-14). The scroll tokens in `:root` stay. |
| `[data-ui="segmented"] [data-prr$=".option"]` (+ its comment) | `[data-ui="segment"]` | Both rules. |
| `[data-ui="segmented"] [data-selected] { background: linear-gradient(var(--ctl-top)...) }` | drop `background` (equals `--seg-on` default) | Keep `color`, `box-shadow`. |
| checkbox `border-color: var(--border-strong)`, checked `background: var(--accent-fill)` | `--ctl-edge` (default is `--border-strong`: D), `--check-bg: var(--accent-fill)`, `--check-fg: var(--accent-fg)` | T. Keep `confirm.drafts.item.checkbox` only if it still differs. |
| toggle checked `background` and `::after` gradient | `--toggle-on: var(--tint-fill) var(--accent-fill)`, `--thumb-on: <gradient>` | T. Keep the shadows. |
| `[data-prr$="option.meter.fill"], [data-prr="review.tabs.progress.bar.fill"]` | `[data-ui="progress-fill"]` | Check which fills got the kind. `option.meter.fill` is not a `progress-fill`: keep its own selector. |
| `[data-ui="tick"]` gradient over `var(--ok)` | `--ok-solid` can hold the gradient (it is used as `background`); `--on-ok-solid` for the text | Optional. R if you move it. |
| `[data-ui="option"][data-selected], [data-ui="dialog"] [data-ui="option"][data-selected]` | plain `[data-ui="option"][data-selected]` only | BB-11. R: dialogs now take the plain rule. |
| file header `box-shadow: 0 0 0 1px var(--hairline), inset ..., 0 6px 14px ...` | `--file-header-shadow: <same list>` | T. Keep background and radius. |
| `review.findings.item[data-current] { outline-color: var(--sel-ring) ... }` | `--current-ring: var(--sel-ring)` | T. Keep the `box-shadow` glow. |
| `inline-comment[data-tone="ai"] { border-color: var(--ai-line); border-left-color: var(--ai) }` | drop both colours; `--ai-line` already exists in `:root` | BB-01 makes the left edge `--ai`. The same token also feeds the AI chip, AI button and `inbox.preview.summary` rules. |
| `diff.line[data-selected] { background: var(--diff-sel) ... }` | drop `background` | `--diff-sel` is defined in `:root` and base now uses it. Keep the `box-shadow`. |
| `message[data-author="me"]` / `"ai"` colours | `--bubble-me-bg`, `--bubble-me-fg`, `--bubble-ai-bg` | T. The `ai` `background: var(--raised)` is the default: D. Keep radii and shadow. |
| `members.table.row[data-current] [data-prr="...table.cell"]` | `[data-ui="cell"]` | Use `[data-first]`/`[data-last]` if you want rounded ends. |
| `[data-ui="scrim"]`, `[data-ui="dialog"]` | `--dialog-bg: var(--gloss), linear-gradient(...)`, drop `border-radius: var(--r-xl)` (default) | T. Blur stays at base default. R: BB-11. |
| `[data-prr="app.topbar.search"], [data-prr="palette.input"], [data-ui="search"], [data-prr="chat.drawer.composer.input"]` (the well rule) | `[data-surface="well"]` | Optional. `palette.input` is no longer a dialog header: nothing else to do. |

Visible changes to review: BB-11 dialogs, BB-01 AI comment edge, chip tones ("Yours" now outline, "In use" now info, on `settings-appearance` and `palette-theme`), Start AI review (primary plus badge).

States to design: disabled filled buttons on the Raycast glass, disabled keycap, search fields, empty blocks on glass, skeleton on `--surface-3`, focus ring on pills (`--sel-ring` glow), invalid field (outline via `--invalid-ring`), the `scroll` box with the thin warm thumb.

### 2.2 Linear (`linear.css`, log `findings/linear.md`)

| Workaround now in the file | Replace with | Note |
|---|---|---|
| `--ctl-edge` in `:root` with comment "theme-private" | same name, keep value | `--ctl-edge` is now shared. Fix the comment: remove "theme-private". |
| `border-color: var(--ctl-edge)` on checkbox and radio | nothing | D. Base uses `--ctl-edge`. |
| checkbox checked `background: var(--accent-fill)` | `--check-bg: var(--accent-fill)`, `--check-fg: var(--on-accent)` | T. `confirm.drafts.item.checkbox` too. |
| `[data-ui="tick"] { background: var(--ok); color: var(--on-ok) }` | nothing | D. Equals the `--ok-solid` / `--on-ok-solid` fallback chain. |
| bulk step `[data-state="done"]` number, same colours | nothing | D. |
| `[data-ui="link"], [data-prr$="disclosure"] { color: var(--accent) }` | keep `disclosure`, drop `[data-ui="link"]` | `--link` falls back to `--accent`. |
| `segmented [data-selected] { background: var(--ctl-top) ... }` | `--seg-on: var(--ctl-top)` | T. Keep `color`, `box-shadow`. |
| `[data-ui="segmented"] span` | `[data-ui="segment"]` | Hook swap. |
| `settings.appearance.themes.item.source[data-tone="ai"]` repaint | nothing | D. Tone is `outline` now (the `outline` chip rule handles it). |
| `tile[data-selected], theme-card[data-selected] { background: var(--accent-bg); box-shadow: 0 0 0 1px var(--accent-fill) }` | keep | R: BB-02. The tile border (not covered by the shadow) is now `--accent`. |
| the scrim and dialog block (comment, `[data-ui="scrim"]`, `[data-ui="dialog"]` `backdrop-filter: none` pairs) | `--dialog-blur: none; --scrim-blur: none` | T. Keep `background: var(--glass-strong)` as `--dialog-bg`. `border-radius: var(--r-xl)` is the default: D. |
| `[data-ui="dialog"] [data-ui="option"][data-selected] { background: var(--accent-bg) }` | plain `[data-ui="option"][data-selected]` | BB-11. |
| `old-number / new-number / sign` colour + add/del tints | `--gutter-text`, `--gutter-add`, `--gutter-del`, `--gutter-text-on-tint` | T. Tints fail with `--text-3` in the old formula; set tokens to the values you want. |
| `diff.line[data-selected] { background: color-mix(...) }` | `--diff-sel` | T. |
| `inline-comment[data-tone="ai"] { border-color: color-mix(ai 35%...); border-left-color: var(--ai) }` | `--ai-line: color-mix(in srgb, var(--ai) 35%, var(--border))` | T. Drop `border-left-color` (BB-01). `[data-ui="card"][data-author="ai"]` and `message[data-author="ai"]` already read `--ai-line`. |
| `findings.item[data-current] { outline-color: var(--focus) }` | nothing | D. Equals `--current-ring` default. |
| bubbles `message[data-author="me"]` / `"ai"` | `--bubble-me-bg: var(--surface-3)`, `--bubble-me-fg: var(--text)`; the `ai` `background: var(--raised)` is the default: D | T. |
| composer `background: var(--field)` | `--composer-bg: var(--field)` | T. Keep `backdrop-filter: none` (panel). |
| `code-block { background: var(--surface-2) }` | `--code-bg: var(--surface-2)` | T. |
| `members.table.row[...] td` | `[data-ui="cell"]` | Hook swap. |
| `--current-rule-w: 2px` marker | keep | R: BB-08. The indigo 2px rule now also shows on nav items, sidebar items and file-tree rows. |
| `[data-ui="chip"][data-tone="accent"], [data-ui="chip"][data-tone="info"]` | keep | "In use" (info) now reads as accent. |

Visible changes to review: BB-08 marker on nav/sidebar/tree, BB-02 tile border, chip tones ("In use" is info, was green), Start AI review (primary plus badge).

States to design: disabled on the flat `--ctl-top` buttons, disabled tab/nav item, empty blocks, skeleton, `data-invalid` ring (`--invalid-ring`), focus ring, scroll box (thin thumb; the scroll tokens in `:root`).

### 2.3 Gmail (`gmail.css`, log `findings/gmail.md`)

| Workaround now in the file | Replace with | Note |
|---|---|---|
| `[data-ui="scroll"] { scrollbar-width: thin; scrollbar-color: ... }` + `::-webkit-scrollbar-thumb` rules | `--scroll-color: auto; --scroll-width: auto` and keep the webkit rules, or delete the webkit rules and keep thin | R. The `::-webkit-scrollbar` rules were dead while `scrollbar-color` was set. Pick one on purpose. |
| `tick` and bulk step done: `background: var(--ok-fill); color: var(--on-ok)` | `--ok-solid: var(--ok-fill)`; `--on-ok-solid: var(--on-ok)` | T. D both rules. |
| `segmented [data-selected] { background: var(--sel-bg); color: var(--on-accent-bg) ... }` | `--seg-on: var(--sel-bg)`, `--seg-on-fg: var(--on-accent-bg)` | T. |
| checkbox `border-color: var(--text-2)`, checked `accent-fill`, radio ring, `confirm.drafts.item.checkbox` | `--ctl-edge: var(--text-2)`, `--check-bg: var(--accent-fill)`, `--check-fg: var(--accent-fg)`, `--radio-dot` if the dot differs | T. Radio ring uses `--text-2` too. |
| `color: var(--on-accent-bg)` on current/selected rules (sidebar, option, tab, nav, palette item, clusters) | `--on-sel: var(--on-accent-bg)` | T. Keep only rules that change more than text colour. |
| `findings.item[data-current] { outline-color: var(--accent) }` | `--current-ring: var(--accent)` | T. |
| `inline-comment[data-tone="ai"] { border-color: transparent; border-left-color: var(--ai) }` | keep | Same rule resets `border-color`, so the left edge is still needed. |
| `old-number / new-number / sign { color: ... }` | `--gutter-text` | T. |
| `code-block { background: var(--surface-2) }` | `--code-bg: var(--surface-2)` | T. |
| bubbles | `--bubble-me-bg: var(--sel-bg)`, `--bubble-me-fg: var(--on-accent-bg)`, `--bubble-ai-bg: transparent` | T. Keep radii. |
| scrim and dialog `backdrop-filter: none`, `border-radius: 28px` | `--dialog-blur: none; --scrim-blur: none; --dialog-radius: 28px; --dialog-bg: var(--glass-strong)` | T. |
| `[data-ui="dialog"] [data-ui="option"][data-selected]` | plain option rule | BB-11. |
| `members.table.row ... td` | `[data-ui="cell"]` | Hook swap. |
| the `settings.appearance.themes.item` comment "Yours is ai, In use is low" + the `source` and `active` repaints | delete the `source` repaint (outline now); keep the `active` repaint only if you want selection blue instead of info | D. Update the comment. |
| `tile`, `theme-card` selected rules | keep | No BB-02 change: borders are transparent. |
| `[data-unread]` (not styled) | add a colour-only rule | Hook now set on two inbox rows. |

Visible changes to review: chip tones ("In use" info vs your `active` repaint), scrollbar choice, Start AI review (primary plus badge). BB-01 not visible (border reset).

States to design: disabled pill buttons and chips, disabled text field (underline vs ring), disabled checkbox and radio (`--text-2` edge), empty blocks, skeleton, invalid field in a dark dialog (HK-27: search inside dark dialog), focus ring (state layer), scroll box.

### 2.4 Arc (`arc.css`, log `findings/arc.md`)

| Workaround now in the file | Replace with | Note |
|---|---|---|
| `scrollbar-width: thin; scrollbar-color` on scroll, `inbox.list`, `inbox.preview`, `app.sidebar` + 8px `::-webkit-scrollbar` rules | `--scroll-color: auto; --scroll-width: auto` (webkit rules then apply; both already in `:root`) or delete the thin rules | R. Webkit rules were dead. The `:root` scroll tokens stay. |
| `[data-ui="avatar"][data-author="ai"], [data-ui="avatar"][data-ai]` | `[data-ui="avatar"][data-author="ai"]` | `data-ai` is the inbox row status; drop it from this rule. |
| `[data-ui="link"] { color: var(--accent) }` | nothing | D. Default of `--link`. |
| `diff.line[data-selected] { background: color-mix(...) }` | `--diff-sel` | T. |
| `inline-comment[data-tone="ai"] { border-color: color-mix(ai 40%...); border-left-color: var(--ai) }` | `--ai-line: color-mix(in srgb, var(--ai) 40%, var(--border))`; drop `border-left-color` | T. |
| bubbles `var(--tint-fill) var(--accent-fill)` | D for `me` (equals defaults); the `ai` `--raised` is the default: D | Keep radii and shadows. |
| `code-block { background: var(--surface-2) }` | `--code-bg: var(--surface-2)` | T. |
| composer `background: var(--field)` | `--composer-bg: var(--field)` | T. Keep `backdrop-filter: none`. |
| `members.table.row ... td` | `[data-ui="cell"]` | Hook swap. |
| scrim `backdrop-filter: blur(8px) saturate(120%)` (+ webkit) | `--scrim-blur: blur(8px) saturate(120%)` | T. |
| dialog `backdrop-filter: saturate(160%) blur(40px)` (+ webkit) | nothing | D. Equals `--dialog-blur` default. |
| `[data-ui="dialog"] [data-ui="option"][data-selected] { background: var(--sel-bg) }` | plain option rule | BB-11. R. |
| `[data-prr^="ai-confirm"] [data-ui="chip"][data-tone="ai"]` | nothing | D. Same as the plain AI chip rule. |
| toggle checked `tint-fill` + `#ffffff` thumb | `--toggle-on: var(--tint-fill) var(--accent-fill)`, `--thumb-on: #ffffff` | T. |
| `segmented [data-selected] { background: var(--ctl-bot) ... }` | `--seg-on: var(--ctl-bot)` | T. |
| `progress > i` | `[data-ui="progress-fill"]` | Hook swap. |
| `theme-card[data-selected], tile[data-selected] { box-shadow: 0 0 0 2px var(--sel-ring) }`, `themes.item` | keep | R: BB-02 tile border is `--accent` now. Cards are measured now. |
| `backdrop-filter: var(--blur)` on glass panels (sidebar, preview, drawer, composer) | keep | Not covered by the new tokens. Could use `[data-surface="panel"]` as the selector. |

Visible changes to review: BB-02 tile in the selected state, BB-11 dialogs, scrollbar width, Start AI review (primary plus badge). BB-01 left edge not visible: still `--ai`.

States to design: disabled glass buttons and pills, empty blocks on glass, skeleton, `data-invalid` ring, focus ring, scroll box (thin vs 8px).

### 2.5 Cursor (`cursor.css`, log `findings/cursor.md`)

| Workaround now in the file | Replace with | Note |
|---|---|---|
| private `--cx-gut-add`, `--cx-gut-del` | `--gutter-add`, `--gutter-del` (same values) | T. Rename. |
| `old-number / new-number / sign { background: var(--gutter); color: var(--text-3) }` | drop `color` (default `--gutter-text` is `--text-3`) | D (part). |
| add/del `:is(old-number, new-number, sign)` `background` | delete the `background`; keep `color: var(--text-2)` or set `--gutter-text-on-tint` | D (part). Use the tokens. |
| selected-gutter hacks using `--cx-sel` | keep | `--cx-sel` stays private. |
| `diff.line[data-selected] { background: var(--cx-sel) }` | `--diff-sel: var(--cx-sel)` | T. Keep `box-shadow`. |
| `a, [data-ui="link"] { color: var(--text); text-decoration-color ... }` | `--link: var(--text)`; keep the underline decoration | T. |
| the comment + `app.sidebar.item[data-current]::before, review.files.file[data-current]::before { width: var(--current-rule-w) }` | delete the two `::before` width rules | BB-08. Keep the rule that hides the marker on top-bar nav. R. |
| `tick` and bulk step done `background: var(--ok); color: var(--on-ok)` | nothing | D. Equals the `--ok-solid` / `--on-ok-solid` fallback chain. |
| checkbox/radio `border-color: var(--border-strong)` | nothing | D. Equals `--ctl-edge`. |
| checked `background: var(--text)`, `confirm.drafts.item.checkbox` | `--check-bg: var(--text)`, `--check-fg: var(--accent-fg)` | T. |
| `option[data-selected] [data-ui="radio"]` and its dialog copy | delete the dialog copy | Same rule twice. |
| toggle thumb `var(--accent-fg)` | nothing | D. Default of `--thumb-on`. |
| `[data-ui="progress"] > i` and `option.meter.fill` | `[data-ui="progress-fill"]` for the first; `option.meter.fill` keeps its own selector | Hook swap. |
| `draft[data-tone="ai"], draft[data-kind="ai"]` | `[data-author="ai"]` | AI repaint by hook. Confirm `review.drafts.item` carries it. |
| file header `box-shadow: inset 0 -1px 0 var(--border-strong)` | `--file-header-shadow` | T. |
| `inline-comment[data-tone="ai"] { border-color: color-mix(ai 35%...); border-left-color: var(--ai) }` | `--ai-line: color-mix(in srgb, var(--ai) 35%, var(--border))`; drop left edge | T. |
| `findings.item[data-current] { outline-color: var(--cx-ring) }` | `--current-ring: var(--cx-ring)` | T. Keep `background`. |
| bubbles | `--bubble-me-bg: var(--surface-3)`, `--bubble-me-fg: var(--text)`, `--bubble-ai-bg: var(--surface)` | T. Keep radius and ring. |
| composer `background: var(--field)` | `--composer-bg: var(--field)` | T. |
| `members.table.row ... td` | `[data-ui="cell"]` | Hook swap. |
| scrim and dialog `backdrop-filter: none` pairs, `border-radius: var(--r-xl)` | `--dialog-blur: none; --scrim-blur: none`; drop radius (default) | T. |
| `option[data-selected]` plain rule | keep | R: BB-11. Plain rule now wins in dialogs. |
| `tile[data-selected]` | keep | No BB-02 change (border transparent). |

Visible changes to review: BB-11 dialog options, BB-08 marker now on sidebar and tree (it was forced already, so same), chip tones, Start AI review (primary plus badge). BB-01 not visible.

States to design: disabled warm-grey buttons, disabled tab, empty blocks, skeleton, invalid field, `data-focused` ring (orange `--sel-ring`), scroll box.

### 2.6 ChatGPT (`chatgpt.css`, log `findings/chatgpt.md`)

| Workaround now in the file | Replace with | Note |
|---|---|---|
| private `--x-ctl-edge` (+ its three `border-color` uses on checkbox, radio, option ring) | `--ctl-edge` | T. Rename, then D the three `border-color` declarations. |
| private `--x-seg-on` (+ its use in the segmented rule) | `--seg-on` | T. Rename; the rule then keeps only `color`, `box-shadow`. |
| `--x-ai-tint` | keep private | Used by the AI tint rule on `tile, card, banner, draft, inline-comment` `[data-author="ai"]` and the AI inline comment. Repaints by hook there: `[data-author="ai"]`. |
| `[data-ui="link"], a { color: light-dark(#0169cc, #6cb2ff) }` | `--link: light-dark(#0169cc, #6cb2ff)` | T. D the rule. |
| toggle checked `tint-fill`, thumb `accent-fg` | nothing | D (backgrounds). Keep `box-shadow: none`. |
| `[data-ui="progress"]`, `review.tabs.progress.bar.fill` | `[data-ui="progress-fill"]` | Hook swap. |
| add/del `:is(old-number, new-number, sign)` rules | `--gutter-add`, `--gutter-del` | T. |
| `diff.line[data-selected]` colour mixes | `--diff-sel: color-mix(in srgb, var(--accent) 9%, var(--surface))` | T. Keep the add/del variants. |
| `inline-comment[data-tone="ai"] { border-color: color-mix(ai 30%, transparent); border-left-color: var(--ai) }` | `--ai-line: color-mix(in srgb, var(--ai) 30%, transparent)`; drop left edge | T. |
| bubbles | `--bubble-me-bg`, `--bubble-me-fg`; `--bubble-ai-bg: transparent` | T. Keep radius. |
| composer `background` | `--composer-bg` | T. |
| `members.table.row ... td` | `[data-ui="cell"]` | Hook swap. |
| scrim and dialog `backdrop-filter: none` pairs, `border-radius: var(--r-xl)` | `--dialog-blur: none; --scrim-blur: none`; drop radius | T. |
| `[data-ui="dialog"] [data-ui="option"][data-selected] { background: var(--sel-bg) }` | plain option rule (it has `inset 0 0 0 1.5px var(--accent)`) | BB-11. R. |
| repaints by AI hook | `[data-author="ai"]` | One selector. |
| chip `outline` rule | keep | "Yours" now uses it. |

Visible changes to review: BB-11 dialog options, chip tones, Start AI review (primary plus badge). BB-01 not visible.

States to design: disabled soft-grey buttons, disabled composer, empty blocks (ChatGPT has no bubble chrome), skeleton, `data-invalid` ring, focus ring (`--sel-ring` is transparent: needs own), scroll box (no scroll rules yet).

### 2.7 Discord (`discord.css`, log `findings/discord.md`)

| Workaround now in the file | Replace with | Note |
|---|---|---|
| the comment + `[data-prr][data-current]::before { width: ...; background: ... }` | delete both; keep the radius rule next to it | BB-08. R: the 4px pill now shows on nav/sidebar/tree (the hack already forced it). |
| `tick` and bulk step done `background: #178043; color: #ffffff` | `--ok-solid: #178043; --on-ok-solid: #ffffff` | T. D both rules. |
| `[data-ui="link"], a { color: light-dark(#0058c4, #00a8fc) }` | `--link: light-dark(#0058c4, #00a8fc)` | T. D the rule. |
| checkbox/radio `border-color: var(--text-3)` | `--ctl-edge: var(--text-3)` | T. D the `border-color`s. |
| checked `accent-fill` | `--check-bg: var(--accent-fill)`, `--check-fg: #ffffff` | T. `confirm.drafts.item.checkbox` `color: #ffffff`: D. |
| toggle checked `accent-fill` and `#ffffff` thumb | D the checked background (default `--tint-fill` is `--accent-fill`); `--thumb-on: #ffffff` | T. |
| `segmented [data-selected] { background: light-dark(#ffffff, #4e5058) ... }` | `--seg-on: light-dark(#ffffff, #4e5058)` | T. Keep shadow. |
| `review.tabs.progress.bar.fill`, `progress > i` | `[data-ui="progress-fill"]` | Hook swap. `--ok-fill` fill stays. |
| gutter text + add/del `:is(...)` | `--gutter-text`, `--gutter-add`, `--gutter-del` | T. |
| `diff.line[data-selected]` and its gutter | `--diff-sel` | T. |
| `inline-comment[data-tone="ai"] { border-color: transparent; border-left-color: var(--ai); box-shadow: inset 4px 0 0 var(--ai) }` | keep | Same rule resets `border-color`. |
| bubbles | `--bubble-me-bg: var(--surface-3)`, `--bubble-me-fg: var(--text)`; the `ai` `--raised` is the default | T. Keep `inset 4px 0 0 var(--ai)`. |
| composer `background: light-dark(#ebedef, #383a40)` | `--composer-bg: light-dark(#ebedef, #383a40)` | T. Keep `backdrop-filter: none`. |
| `members.table.row ... td` | `[data-ui="cell"]` | Hook swap. |
| scrim and dialog `backdrop-filter: none` pairs | `--dialog-blur: none; --scrim-blur: none` | T. The dialog `border-radius: var(--r-md)` becomes `--dialog-radius: var(--r-md)`. |
| `[data-ui="dialog"] [data-ui="option"][data-selected]` | plain option rule | BB-11. |
| `--row-selected` | keep private | Stays a theme token. |
| `tile[data-selected]` | keep | Border transparent: no BB-02 change. |
| `chat.header.mode`, `chat.file-header.selection` | `[data-author="ai"]` only if they are AI | Review. |
| `[data-prr="palette.input"] { background: var(--field); border-radius: var(--r) }` | keep | Own rule; no `dialog-header` dependency. |

Visible changes to review: BB-08 marker (4px pill on nav, sidebar, tree), BB-11 dialogs, chip tones, `--on-ok-solid`, Start AI review (primary plus badge).

States to design: disabled dark-surface buttons, disabled field, disabled option, empty blocks, skeleton on `--surface-3`, `data-invalid` ring, focus ring, scroll box (track `light-dark(#f2f3f5, #2b2d31)`).

### 2.8 Windows 95 (`win95.css`, log `findings/win95.md`)

| Workaround now in the file | Replace with | Note |
|---|---|---|
| `--ok-fill` override (`#008000`) | add `--ok-solid` with the same value, and `--on-ok-solid` if the text colour differs; keep `--ok-fill` for the dots | T. |
| `[data-ui="tick"]` and bulk step done `background: var(--ok-fill); color: var(--on-ok)` | nothing | D `background`/`color`. Keep what differs from base: `[data-ui="tick"] { border-radius: 0 }` and the done-step `box-shadow: none`. |
| `--scroll-width/-thumb/-track: auto` in `:root` and `[data-ui="scroll"], :root { scrollbar-width: auto; scrollbar-color: auto }` | `--scroll-color: auto; --scroll-width: auto` | T. D the `scrollbar-*` rule and its comment. Keep the `::-webkit-scrollbar` rules. |
| `[data-ui="link"] { color: var(--accent); text-decoration: underline }` | keep `text-decoration`; drop `color` | `--link` falls back to `--accent`. |
| toggle checked `--w-navy` and `--w-btn` thumb | `--toggle-on: var(--w-navy)`, `--thumb-on: var(--w-btn)` | T. Keep shadows. |
| `progress > i`, `option.meter.fill` | `[data-ui="progress-fill"]` for the first; `option.meter.fill` keeps its own selector | Hook swap. |
| `segmented [data-selected] { ... }` | `--seg-on: <your dither>` | T. Check the dither stays. |
| radio checked rule | `--check-bg`, `--check-fg: var(--w-ink)`, `--radio-dot` | T. |
| `[data-ui="card"]:not(:has(> [data-ui="card-header"]))` | keep | No kind for "card without header" yet. |
| `tile[data-selected]` dither (and its dialog copy) | keep | Border set explicitly: no BB-02 change. |
| `inline-comment[data-tone="ai"] { border-color: var(--bc-raised); border-left-color: var(--ai) ... }` | keep | Rule sets border colours. |
| `[data-ui="dialog"] [data-ui="option"][data-selected]`, `dialog tile[data-selected]` | plain option rule | BB-11. R. |
| composer input `background: var(--field)` | `--composer-bg: var(--field)` | T. Keep `backdrop-filter: none`. |
| bubbles | `--bubble-me-bg: var(--w-navy)`, `--bubble-me-fg: #ffffff`; the `ai` `--raised` default: D | T. |
| `bulk.detail.header [data-ui="link"] { color: #ffffff }` | scope the token: `[data-prr="bulk.detail.header"] { --link: #ffffff }` | Optional. |
| scrim and dialog `backdrop-filter: none` pairs, `border-radius: 0` | `--dialog-blur: none; --scrim-blur: none; --dialog-radius: 0; --dialog-bg: var(--w-btn)` | T. |
| file header `box-shadow: var(--bv-out)` and drafts `box-shadow: var(--bv-window)` | `--file-header-shadow: var(--bv-out)` | T for the header. |
| `diff.line[data-selected]` | `--diff-sel` | T. |
| `[data-ui="table"] td`, `members.table.row[...] td` | `[data-ui="cell"]` | Hook swap. The selection recolour of children: `--on-sel: #ffffff` covers the base ones. |
| chips: the `outline` rule and its four siblings | keep | Tones now `outline` / `info`. |
| `[data-ui="dialog-header"], [data-ui="panel-header"], [data-prr="bulk.detail.header"], [data-prr="palette.input"]` title-bar rule (+ child text and outline-chip rules) | keep; tidy `palette.input` out of the `dialog-header` group when convenient | Mechanical fix from round 2 (see top). |

Visible changes to review: BB-11 dialog options, chip tones, whether your selection recolours of children are still needed with `--on-sel`, Start AI review (primary plus badge on grey bevel).

States to design: disabled text with the etched shadow (`--w-off`; no opacity), disabled buttons in grey bevel, disabled checkbox and radio, empty blocks as plain text on `--field`, skeleton as a dither, progress as the blue blocks, `data-invalid` red outline, dotted focus rectangle, the classic scrollbar (already present).

### 2.9 Aqua (`aqua.css`, log `findings/aqua.md`)

| Workaround now in the file | Replace with | Note |
|---|---|---|
| `--scroll-color: auto; --scroll-width: auto` in `:root` | done | Round 2 or earlier: webkit rules apply. Nothing to do. |
| `tick` and bulk step done gradient | `--ok-solid: <gradient>` (used as `background`), `--on-ok-solid: #ffffff` | T, optional. R if moved. |
| selected rules with `:is(option, tile, clusters, files, palette-item)` and child recolours | `--on-sel: #ffffff`, `--seg-on`, keep gel | Recolour of children stays if it is more than text colour. |
| `segmented [data-selected]` `var(--g-sel-gel)` | `--seg-on: var(--g-sel-gel) #2a65cc` | T. Keep the inset shadow. |
| toggle checked gel and thumb | `--toggle-on: var(--g-sel-gel) #2a65cc`, `--thumb-on: <white gel>` | T. |
| `progress`, `option.meter`, `progress > i`, `option.meter.fill` | `[data-ui="progress-fill"]` for the fills; `option.meter.fill` keeps its own selector | Hook swap. |
| `[data-ui="link"], a { color: var(--accent) }` | nothing | D. |
| `old-number / new-number { color; background: var(--gut...) }` | `--gutter-text`, `--gutter-add`, `--gutter-del` | T. |
| `diff.line[data-selected]` | `--diff-sel` | T. |
| file header `background: var(--g-head)` | keep; add `--file-header-shadow` if it sets a shadow | R. |
| `inline-comment[data-tone="ai"]` gradient + `border-color` | `--ai-line` for the colour | T. Left edge: BB-01 now `--ai`. |
| composer `background: transparent` | `--composer-bg: transparent` | T. |
| bubbles | `--bubble-me-bg: var(--g-sel-gel) #2a65cc`, `--bubble-me-fg: #ffffff`, `--bubble-ai-bg` | T. Keep radius and gloss. |
| `members.table.row:nth-child(even) td`, `[data-current] td`, `[data-held] td` | `[data-alt] [data-ui="cell"]`, `[data-ui="cell"]` | Hook swap. `data-alt` is on the rows now. |
| scrim and dialog `backdrop-filter: none` pairs | `--dialog-blur: none; --scrim-blur: none` | T. `--dialog-bg: var(--pinstripe)` keeps `background-color: var(--bg)` in the rule. |
| `[data-ui="dialog"] [data-ui="option"]` / `[data-selected]` | plain option rules | BB-11. R. |
| `tile[data-selected]` | keep | R: BB-02. The tile border is now `--accent` (was `--ai`). |
| `[data-prr="app.topbar.lights"]` window dots + `--topbar-lights-w: 44px` | done (round 2) | The dots live in the slot, not on the brand mark. |

Visible changes to review: BB-02 selected tile, BB-11 dialog options, striping source (now `data-alt`), chip tones, Start AI review (primary plus badge on the blue gel).

States to design: disabled gel as `--g-gel-off` (flat, no gloss), disabled blue default button, disabled tab/segment, empty blocks on pinstripes, skeleton on `--g-groove`, `data-invalid` red outline, focus glow, scroll box (the blue pill thumb with `--scroll-color: auto`).

### 2.10 GNOME (`gnome.css`, log `findings/gnome.md`)

| Workaround now in the file | Replace with | Note |
|---|---|---|
| `[data-ui="scroll"] { scrollbar-width: thin }` | nothing | D. Same as base default (`--scroll-width: thin`). |
| `[data-ui="link"] { color: var(--accent) }` | nothing | D. |
| toggle checked `#3584e4`, white thumb | `--toggle-on: #3584e4`, `--thumb-on: #ffffff` | T. |
| `segmented [data-selected] { background: light-dark(#ffffff, #56565b) ... }` | `--seg-on: light-dark(#ffffff, #56565b)` | T. Keep the rest. |
| `[data-ui="tick"] { border-radius: 50% }` and bulk step done `background: var(--ok); color: var(--on-ok)` | nothing | D all. Equals the `--ok-solid` / `--on-ok-solid` fallback chain and base is already round. (Win95 keeps its rule only because `border-radius: 0` differs from base.) |
| `progress > i { background: #3584e4 }` | `[data-ui="progress-fill"]` | Hook swap. |
| `diff.line[data-selected]` | `--diff-sel` | T. |
| `inline-comment[data-tone="ai"] { border-color: transparent; border-left-color: var(--ai) }` | keep | Rule resets the border. |
| file header | `--file-header-shadow` for the shadow | T. |
| bubbles | `--bubble-me-bg: var(--accent-bg)`, `--bubble-me-fg: var(--on-accent-bg)`; the `ai` `--raised` default | T. Keep radii. |
| `members.table.row ... td` | `[data-ui="cell"]` | Hook swap. |
| scrim and dialog `backdrop-filter: none` pairs, `border-radius: var(--r-xl)` | `--dialog-blur: none; --scrim-blur: none`; drop radius | T. |
| `[data-ui="dialog"] [data-ui="option"]` and `[data-selected]` | plain option rule | BB-11. R. |
| `tile[data-selected] { border-color: transparent; ... }` | keep | No BB-02 change. |
| `[data-ui="dialog-header"], [data-prr="palette.input"] { background: transparent }` | keep; drop the `palette.input` selector or use `[data-surface="well"]` | Mechanical fix from round 2. |

Visible changes to review: BB-11 dialog options, chip tones, Start AI review (primary plus badge). Scrollbar unchanged.

States to design: disabled Adwaita buttons (flat, not opacity), disabled switch, empty blocks as status pages, skeleton, invalid entry (red outline), focus ring (2px blue), overlay scrollbar look in the `scroll` box.

### 2.11 KDE (`kde.css`, log `findings/kde.md`)

| Workaround now in the file | Replace with | Note |
|---|---|---|
| `[data-prr="app.shell"]:has([data-prr="settings.content"]) [data-prr="app.sidebar"]` | `[data-prr="app.shell"][data-screen^="settings"] [data-prr="app.sidebar"]` | Four settings screens exist (`settings`, `settings-ai`, `settings-repos`, `settings-appearance`), so use `^=`. A plain `="settings"` matches one. |
| toggle checked `--kde-blue`, thumb `var(--thumb)` | `--toggle-on: var(--kde-blue)`, `--thumb-on: var(--thumb)` | T. Keep ring shadow. |
| `segmented [data-selected] { background: var(--btn-checked) ... }` | `--seg-on: var(--btn-checked)` | T. Keep the inset ring. |
| checkbox/radio borders `--text-2`, checked `--field` bg | `--ctl-edge: var(--text-2)`, `--check-bg: var(--field)`, `--check-fg: var(--text)`, `--check-edge` / `--radio-dot` if the edge or dot differs from the fill | T. |
| `progress > i` | `[data-ui="progress-fill"]` | Hook swap. |
| gutter colours, add/del `:is` rules, `diff.line[data-selected]` | `--gutter-text`, `--gutter-add`, `--gutter-del`, `--diff-sel` | T. |
| `inline-comment[data-tone="ai"] { border-left-color: var(--ai); box-shadow: ... }` | drop `border-left-color` | D. BB-01. |
| file header `background: var(--glass-fill)`, shadow | `--file-header-shadow: inset 0 -1px 0 var(--border-strong)` | T. |
| bubbles | `--bubble-me-bg: var(--accent-bg)`, `--bubble-me-fg: var(--on-accent-bg)`; the `ai` rule keeps its ring | T. |
| composer input `background: transparent` | `--composer-bg: transparent` | T. |
| `members.table.row ... td` | `[data-ui="cell"]` | Hook swap. |
| scrim and dialog `backdrop-filter: none` pairs | `--dialog-blur: none; --scrim-blur: none; --dialog-bg: var(--bg); --dialog-radius: var(--r-md)` | T. |
| `[data-ui="dialog"] [data-ui="option"][data-selected]` | plain option rule | BB-11. |
| `[data-ui="link"], a { color: var(--accent) }` | nothing | D. |
| `tile[data-selected] { border-color: var(--kde-blue) ... }` | keep | Border set: no BB-02 change. |
| `--current-rule-w: 0px` | keep | BB-08 changes nothing here. |
| `[data-ui="dialog-header"], [data-prr="palette.input"] { box-shadow: ... }` and the separate `[data-prr="palette.input"]` rule | merge into the single `palette.input` rule | Mechanical fix from round 2. |

Visible changes to review: BB-11 dialog options, chip tones (`info` / `outline` rules), `:has` replacement on all four settings screens, Start AI review (primary plus badge).

States to design: disabled Breeze buttons (grey text, flat), disabled checkbox/radio (field + faded ring), empty blocks with the muted icon style, skeleton, `data-invalid` red outline, focus frame (`--kde-blue`), scroll box (thin thumb).

### 2.12 Twitch user theme (`user/twitch.css`)

Written from the starter, so it carries few workarounds. It is the example for what a short theme looks like.

| Workaround now in the file | Replace with | Note |
|---|---|---|
| `[data-ui="dialog"] { background: var(--glass-strong); backdrop-filter: none; box-shadow; border-radius: var(--r-xl) }` | `--dialog-bg: var(--glass-strong); --dialog-blur: none`; drop radius (default) | T. It misses `-webkit-backdrop-filter`. |
| `[data-ui="scrim"] { backdrop-filter: none; -webkit-backdrop-filter: none }` | `--scrim-blur: none` | T. D the rule. |
| file header `box-shadow: 0 0 0 1px var(--hairline)` | `--file-header-shadow: 0 0 0 1px var(--hairline)` | T. |
| composer `background: var(--field)` | `--composer-bg: var(--field)` | T. |
| checkbox `border-color: var(--border-strong)`, checked `accent-fill` | D the edge (default); `--check-bg: var(--accent-fill)`, `--check-fg: var(--on-accent)` | T. |
| `--current-rule-w: 3px` in `:root` | keep | R: BB-08. The 3px purple marker now shows on nav, sidebar and tree. |
| no `data-tone="info"` rule (grep: 0) | add `[data-ui="chip"][data-tone="info"]` | R. "In use" chip now uses `info`; without a rule it falls back to the base chip. |
| `[data-prr="inbox.list.row"][data-alt]` | extend to other lists with `[data-alt]` | Hook now on all lists. |

States to design: disabled purple primary (grey, not faded), empty blocks, skeleton, `data-invalid` (set `--invalid-ring`), focus ring in `--sel-ring`, scroll box (no rules yet: base default).

---

## 3. Common review list

| Change | Themes where it is visible |
|---|---|
| BB-08 current marker on nav, sidebar, tree | Linear (2px), Discord (4px), Cursor (2px, already forced), Twitch (3px) |
| BB-02 selected tile border | Aqua, Arc, Linear |
| BB-11 dialog option rule | Arc, ChatGPT, Cursor, Raycast (also check the others in the tables) |
| Chip tones on `settings-appearance` and `palette-theme` | All 12 (Linear and Gmail repaint the old tones: delete) |
| BB-14 scrollbars | Arc, Gmail (dead webkit rules come alive if you pick `auto`), Win95, Aqua (token done) |
| BB-01 AI comment edge | None visible where the rule resets `border-color` (Gmail, Discord, GNOME, Win95); safe delete elsewhere |
| Invalid ring as outline | `states.html`, all 12 |
| Start AI review: primary plus AI badge | `inbox`, all 12 |
| Lights slot | Aqua only |
