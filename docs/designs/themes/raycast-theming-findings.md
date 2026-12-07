# Raycast theme: theming findings

These came up while theming 11 screens (inbox, review, chat, bulk, palette, shortcuts, confirm, ai-confirm, settings, settings-ai, settings-appearance) with `themes/raycast.css` only.
Each item lists what happened, what I did in the theme, and a suggested fix.

| Type | Count |
|---|---|
| Missing or awkward hook | 9 |
| Missing token | 8 |
| Guide gap or error | 10 |
| Base / tool defect | 6 |

## A. Missing or awkward hooks

| # | Where | Problem | Workaround in raycast.css | Suggested fix |
|---|---|---|---|---|
| A1 | Segmented options (all screens) | Options have no `data-ui` kind. base.css targets them as `[data-ui="segmented"] span` (a tag, which rule 3 forbids). | `[data-ui="segmented"] [data-prr$=".option"]`. This works only because every option hook happens to end in `.option`; the stepper parts (`.minus` `.plus` `.value`) do not. | Add `data-ui="segment"` to each option and `data-ui="stepper-part"` (or similar) to stepper children. |
| A2 | Tables (`bulk.detail.members.table`) | Cells have `data-prr` but no `data-ui`. base.css paints the current and held rows through `td`, `td:first-child`, `td:last-child` (tags). A row fill does not show because cells paint over it. | `[...row][data-current] [data-prr="bulk.detail.members.table.cell"]`. There is no hook-only way to round the first and last cell. | Add `data-ui="cell"` / `data-ui="head-cell"`, plus `data-first` / `data-last` on edge cells (or let the row carry the fill). |
| A3 | Progress fill (`review.tabs.progress.bar.fill`) | base.css targets it as `[data-ui="progress"] > i` (a tag). | Targeted the `data-prr` directly. That is fine here, but there is no shared kind for other progress bars. | `data-ui="progress-fill"`. |
| A4 | Toggle thumb | The thumb is `[data-ui="toggle"]::after`. That is not a slot, so rule 1 technically forbids styling it, yet base.css styles it and a theme must too (checked thumb colour). | Styled `::after` background and shadow only. | Either list `[data-ui="toggle"]::after` as an allowed slot in section 3, or add a thumb element with `data-ui="toggle-thumb"`. |
| A5 | Search-like inputs | The top-bar search, palette input, chat composer and `[data-ui="search"]` are four different hooks with no shared kind. A theme that wants one "search well" look has to list them all. | Listed the four hooks in one selector. | Add `data-ui="search"` (or `data-ui="input-well"`) to `palette.input` and `chat.drawer.composer.input`. |
| A6 | Panels | `data-ui="panel"` is documented, but only `bulk.confirm` uses it. Every other panel (inbox.center, inbox.preview, review.viewer, review.findings, review.files, chat.viewer, chat.drawer, bulk.clusters) needs its own hook. | A 10-hook selector for "the panel material". | Put `data-ui="panel"` on every panel, and `data-ui="floating-bar"` on inbox.bulkbar and review.drafts. |
| A7 | Disabled state | `data-disabled` exists only on buttons. Fields, toggles, options, segmented options, tabs and palette items have no disabled state in any mock, so they cannot be styled or checked. | None possible. | Add a disabled example per control kind (for example a disabled toggle on settings-ai, a disabled option on confirm). |
| A8 | Empty states | No screen shows an empty list (empty inbox, no findings, no drafts, empty chat, no search matches). Only the "AI found nothing" notice exists. | None possible. | Add empty-state mocks with hooks such as `<screen>.<region>.empty` and `data-ui="empty"`. |
| A9 | Theme card source chip (`settings.appearance.themes.item.source`) | User themes get `data-tone="ai"`, so the "Yours" label is painted in the AI hue although it has nothing to do with AI. That breaks the "one hue for AI" rule in every theme. | None (left as is). | Use a new tone such as `user`, or `accent`. |

## B. Missing tokens

| # | Token needed | Why | Workaround |
|---|---|---|---|
| B1 | `--diff-sel` (selected diff line fill) | base.css uses `color-mix(accent 17%, surface)`. With a neutral accent (white in dark, near-black in light) that makes a grey on which syntax colours fail (4.19 and 4.23 before the fix). | Own `--diff-sel` token plus a repeated rule. |
| B2 | `--sel-glow` / one "selected item" recipe | Selection is drawn three different ways in base.css: `--sel-bg` + `--sel-ring` (files, palette, clusters, tabs), `0 0 0 2px var(--accent)` (option, tile, theme-card), and `--row-current` (inbox). A theme must override each one to look consistent. | Own `--sel-glow`, plus rules for every kind. |
| B3 | `--thumb-on` (checked toggle thumb) | base.css uses `--accent-fg` for the checked thumb; there is no token. | Hook rule on `::after`. |
| B4 | `--bubble-me-bg` / `--bubble-me-fg` | base.css paints the user's chat bubble with `--tint-fill` (the primary button fill), so with a bright primary every user message looks like a button. | Own rule with a neutral raised bubble. |
| B5 | `--dialog-blur`, `--scrim-blur` | base.css hard-codes `blur(40px)` on dialogs and `blur(7px)` on the scrim, ignoring `--blur`, so a flat theme cannot turn it off without repeating selectors. | Not needed for Raycast (opaque dialogs hide it), but it costs paint. |
| B6 | `--panel-bg` / `--panel-shadow` | There is no token for the content-panel material, so the inbox card, review panels, chat drawer and settings cards cannot share one look through tokens. | Own tokens plus one long selector (see A6). |
| B7 | `--tick-bg` | Ticks and done steps use `--ok` (a TEXT colour token) as their fill. A light-mode `--ok` that is right for text can be wrong as a fill under white (it failed at 3.23 here). | Own gradient on `[data-ui="tick"]`. |
| B8 | `--hover-*` for non-row items | Rule 11 names hover for rows, nav items and buttons only. Tabs, palette items, files, clusters, options and segmented options all need hover, but there is no token. | Reused `--row-hover` by hand on each kind. |

## C. Guide gaps and errors (THEMING.md)

| # | Section | Problem | Suggested fix |
|---|---|---|---|
| C1 | 7, check tool | `check-theme.mjs` replaces `switch.js`, so `window.prrTheme` is undefined and **settings-appearance renders 0 theme cards**. theme-card, theme-swatch, the mode control, the Use button and the source chip can never be seen or contrast-checked by the tool. | Have the tool stub `prrTheme` (list from manifest.js), or load the page with `?theme=<id>` and the real switch. I rendered it myself with the real switch for the final image (14 cards, worst 5.92). |
| C2 | 5, rule 1 | Says `::before` / `::after` are allowed only in slots and on `[data-current]`. The toggle thumb (`::after`) and `chat.drawer.composer::before` (the fade) also need styling. | List them as allowed pseudo-elements. |
| C3 | 5, rule 3 | Says "no classes, tags or ids", but base.css (which the guide calls the reference) uses `span`, `td`, `th` and `> i`. Agents copying base.css break the rule without knowing. | Fix base.css (see A1 to A3), or state the exception. |
| C4 | 5, rule 11 | Hover is listed only for rows, nav items and buttons. Tabs, files, clusters, palette items, options and segmented options are silent. | Extend the list (and the check tool's state sample). |
| C5 | 3, hook map | "Sidebar (inbox, bulk-less settings)" is unclear: settings uses the sidebar, bulk does not, review has its own `review.files`. | Name exactly which screens show `app.sidebar`. |
| C6 | 1, base.css header | base.css points to the section "How a screen loads a theme", which does not exist (it is now "How it works"). | Fix the reference. |
| C7 | 3, `app.backdrop` | It is not stated that `app.body` keeps its own background and that the backdrop paints above it. Is the backdrop one viewport tall or the full page? (It is `inset:0` on body.) | One line on stacking and size. |
| C8 | 4, tokens | `--sel-bg` and `--row-current` mean the same thing ("current item") on different screens, and the guide does not say which kind uses which. | One token for current, or a table of kind → token. |
| C9 | 4, `--focus` | Says it is "used by structure (:focus-visible)". In practice base.css only uses it for search `:focus-within`, and the finding item uses `outline-color: var(--focus)` with an outline width set in structure. A theme cannot set that width per kind. | List where `--focus` is read; note `--focus-width` is not used by the finding outline. |
| C10 | 5, rule 6 | "Gradients only on chrome; content stays solid" conflicts with asking for glossy panels (a gentle top gradient on list, viewer and card panels). It is unclear whether a panel container counts as content. | Define it: a panel container may carry a subtle gradient; rows, cards, fields, diff and code stay solid. |

## D. Base and tool defects found along the way

| # | File | Problem |
|---|---|---|
| D1 | base.css | `[data-ui="inline-comment"][data-tone="ai"]` sets `border-left-color: var(--bad)`: an AI element gets a red edge by default, against "AI = one hue". Overridden in raycast.css. |
| D2 | base.css | `[data-ui="tile"][data-selected]` uses `border-color: var(--ai)`: selection drawn in the AI hue. Overridden. |
| D3 | base.css | `[data-prr="review.drafts.item"] { max-width: 250px }` is layout inside the "skin only" base file. |
| D4 | base.css | `[data-ui="dialog"] [data-ui="option"][data-selected]` is heavier than the plain option rule, so a theme must repeat that exact selector to restyle selected options in dialogs. |
| D5 | check-theme.mjs | Forced states (`--states`) use the per-stop layer model, not real pixels, so a stacked hover over a gradient can pass the tool and still fail on screen (I hit this in the first pass: 3.9:1 behind a nav label with bloom plus streak). |
| D6 | settings-appearance.html | Each card is created with `data-ui="tile"`, which is then overwritten to `theme-card`. Harmless, but `tile` rules apply for a moment and confuse a reader of the source. |

## What was checked

- `check-theme.mjs <screen> --states --compare` on all 11 screens: 0 contrast failures in light and dark (forced states included), 0 layout moves.
- `--block-fonts --compare` on inbox: 0 moves.
- Lowest ratio: 4.60 (shortcuts, light). Then 4.97 (review and chat, light).
- settings-appearance was also rendered with the real theme switch (cards present): worst 5.92 light, 7.35 dark.
