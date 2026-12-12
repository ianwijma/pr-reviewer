# Theming reference: tokens

Back to [THEMING.md](../THEMING.md).

Contents: [Page, surfaces, text](#page-surfaces-text) | [Chrome material](#chrome-material) | [Edges and shadows](#edges-and-shadows) | [Controls](#controls) | [Row states](#row-states-inbox-core) | [Accent, status, AI](#accent-status-ai) | [On-colour pairs](#on-colour-pairs) | [Diff and syntax](#diff-and-syntax) | [Forge](#forge) | [Fonts, weights, radii](#fonts-weights-tracking-radii) | [Token to hook map](#token-to-hooks-quick-reverse-map) | [Re-scoping](#tokens-can-be-re-scoped-on-a-hook)

Define all colours on `:root` as `light-dark(<light>, <dark>)`. Rules read tokens: change a token and every hook follows. "Fallback" is what `themes/base.css` or `prr.css` uses when you do not set the token. New tokens always carry a fallback equal to the value they replaced, so an older theme renders the same.

## Page, surfaces, text

| Token | Used by | Fallback |
|---|---|---|
| `--bg` | `app.body` | `Canvas` |
| `--wash-a/b/c` | only the starter's `app.body` rule (copy it, or paint `app.backdrop`) | none |
| `--surface` | list, preview, viewer, review/chat header, findings, dialogs' inner wells, `--ok` fallback text-on | required |
| `--surface-2` | sub-areas: clusters, subbar, quote, draft, inline-comment footer, targets, dialog footer (`--dialog-bar`) | required |
| `--surface-3` | neutral chip, avatar, theme-swatch, meter track, segmented/stepper track (`--track`), toggle off (`--track-strong`), skeleton, disabled bg | required |
| `--raised` | findings, tiles, theme-card, inline-comment, AI message (`--bubble-ai-bg`), draft | required |
| `--card` | `card` | required |
| `--field` | field, search, code-block (`--code-bg`), composer (`--composer-bg`) | required |
| `--text` `--text-2` `--text-3` | primary / secondary / tertiary text. **All three 4.5:1 on `--surface`, chrome, the gutter, selected diff lines and tinted rows** | required |
| `--link` | bare `<a>` (no `data-ui` kind) and `[data-ui="link"]` | `--accent`, then `LinkText` |

The base `a` rule only colours an `<a>` **without** a `data-ui` kind. Nav items, sidebar items and tabs are links with a kind: they inherit their colour. Do not write `a { color }` yourself.

## Chrome material

| Token | Used by | Fallback |
|---|---|---|
| `--glass-fill` | top bar, hint bar, bulk bar, drafts, file header, composer (starter and base) | required |
| `--glass-strong` | the **dialog** fill (through `--dialog-bg`) | required |
| `--glass-solid` | opaque fallback when `prefers-reduced-transparency` or `prefers-contrast: more` | required |
| `--gloss` | image painted on top of glass; `linear-gradient(transparent, transparent)` = none. Must be an **image** | required |
| `--sidebar-fill` | `app.sidebar` (starter), `review.files`, `bulk.clusters` (base). Scope = the sidebar-like panel of each screen | `--glass-fill` |
| `--blur` | `backdrop-filter` on floating panels; `none` = flat | required |
| `--dialog-bg` | dialog background | `--gloss, --glass-strong` |
| `--dialog-blur` | dialog `backdrop-filter` (both prefixes) | `saturate(160%) blur(40px)` |
| `--dialog-radius` | dialog radius | `--r-xl` |
| `--dialog-bar` | strip behind dialog footers and subbars | `--surface-2` |
| `--scrim` | dim behind dialogs. May be an **image** (a dither) | required |
| `--scrim-blur` | scrim `backdrop-filter` | `blur(7px) saturate(115%)` |
| `--composer-bg` | chat composer input | `--gloss, --glass-fill` |
| `--code-bg` | code-block | `--field` |
| `--file-header-shadow` | `review.viewer.file-header`, `chat.file-header` shadow list | 5-part glass shadow (rims, hairline, drop) |
| `--topbar-lights-w` | width of the empty top-bar slot `app.topbar.lights` (`data-ui="lights"`). `0px` = no slot. The compare tool copies it into the reference page, so a theme that reserves room is compared fairly. Aqua uses it for its window dots | `0px` |
| `--app-inset` | space between the window edge and **every outer edge of the app** (top bar, hint bar, sidebar, the last pane on the right, ...), applied by structure (`prr.css`) on every screen (inbox, review, bulk, chat, settings, states). **Unset = classic layout** (each pane keeps its built-in margin); **set = uniform** (all four sides exactly this value). The compare tool copies it into the reference page, so it is not reported as a layout move | unset |
| `--pane-gap` | space between **two adjacent panes** (sidebar / content, files / viewer / findings, viewer / drawer, clusters / detail, content / preview, top bar / body, body / hint bar, ...), each gap written once by structure. **Unset = classic layout** (each pane keeps its built-in margin); **set = uniform** (every gap exactly this value). Copied by the compare tool like `--app-inset`. Set both to float the panes evenly (paint the space between them with `--bg` or `app.backdrop`) | unset |

## Edges and shadows

| Token | Meaning | Fallback |
|---|---|---|
| `--rim-hi` | bright inner top/left edge inside glass shadows. Flat: `transparent` | required (file header) |
| `--rim-lo` | fainter right inner edge (starter and themes; base does not read it) | none |
| `--edge-low` | dark inner edge **and** the inner shadow of field, segmented, toggle, search, meter. `transparent` = flat switch | required |
| `--hairline` | 1px outline used inside shadows | required |
| `--drop` | outer shadow colour | required |
| `--bar-shadow` `--glass-shadow` `--ctl-shadow` `--tint-shadow` `--shadow-card` `--shadow` | `box-shadow` lists: bars, floating bars, buttons, primary/me bubble, cards/tiles/findings, overlays | required |
| `--tint-glow` | glow colour, only used inside `--tint-shadow` | none |
| `--ctl-edge` | ring of field, unchecked checkbox/radio, option, bulk comment | `--border-strong` |
| `--border` `--border-strong` | dividers (structure draws them; `transparent` hides) / outlines | required |
| `--sel-ring` | 1px ring of every `--sel-bg` surface; may be `transparent` for a fill-only selection | required |
| `--invalid-ring` | colour of the `[data-invalid]` ring. The ring is an **outline**, so a field `box-shadow` cannot hide it; a focus outline replaces it while the field is focused | `--bad` |

## Controls

| Token | Used by | Fallback |
|---|---|---|
| `--ctl-top` `--ctl-bot` `--ctl-base` | button and keycap fills. `--ctl-bot` is also the **hover fill** of the default/approve/danger buttons in the starter | required |
| `--tint-fill` | primary button fill (colour or gradient), brand mark, bubble-me and toggle-on fallbacks. Every stop 4.5:1 with `--on-accent` | `--accent-fill` (starter) |
| `--seg-on` + `--seg-on-fg` | selected segment fill and its text colour (set both: the fill and the text are a pair) | fill: `linear-gradient(180deg, --ctl-top, --ctl-bot), --ctl-base`; text: `--text` |
| `--track` `--track-strong` `--thumb` | segmented/stepper groove, toggle off track, thumb | `--surface-3`, `--surface-3`, white gradient |
| `--toggle-on` `--thumb-on` | toggle on: track and thumb | `--tint-fill`, `--accent-fg` |
| `--toggle-disabled-bg` `--thumb-disabled` | **disabled** toggle (`[data-ui="toggle"][data-disabled]`): track and thumb, checked or not. Flat: base removes every shadow and image, and the rule is two `:not([data-never])` deep, so it beats a theme's plain `[data-ui="toggle"][data-checked]` rule. A theme that wants its own look writes its own rule of the same weight, later | `--disabled-bg`, then `--surface-3`; `--disabled-fg`, then `--text-3` |
| `--check-bg` | **checkbox fill** (checked) | `--accent` |
| `--check-edge` | **checked checkbox border** | `--check-bg` |
| `--radio-dot` | checked **radio** ring and dot, and the selected **option** ring | `--check-bg` |
| `--check-fg` | the tick glyph on `--check-bg` | `--accent-fg` |
| `--bubble-me-bg` `--bubble-me-fg` `--bubble-ai-bg` | chat bubbles | `--tint-fill`, `--on-accent`, `--raised` |
| `--ai-btn-bg` `--ai-btn-fg` | AI button (**the theme must write the rule**, see [tips.md](tips.md#flat-themes-what-to-override); the starter has it) | none |
| `--pressed-filter` `--pressed-shift` | button `:active` | `brightness(.94)`, `0px`. They **stack** with your own `:active` rule: set `--pressed-filter: none` when you write one |
| `--disabled-fg` `--disabled-bg` | disabled controls ([tips.md](tips.md#states)) | `--text-3`, `--surface-3` |
| `--scroll-thumb` `--scroll-track` `--scroll-width` `--scroll-color` | scrollbars ([tips.md](tips.md#scrollbars)) | `--border-strong`, `transparent`, `thin`. `--scroll-color` takes the **full `scrollbar-color` value** ("thumb track") when you set it |

## Row states (inbox core)

| Token | Meaning | Fallback |
|---|---|---|
| `--row-hover` | hover | `--surface-2` (starter rule) |
| `--row-current` | current row (`data-current`) | `--accent-bg` (starter rule) |
| `--row-selected` | ticked row (`data-selected`) | `--surface-2` (starter rule) |
| `--current-rule-w` `--current-rule` `--current-rule-inset` | the marker `[data-current]::before` | `0px`, `--accent`, `20%` |
| `--current-ring` | outline colour of the current finding | `--focus` |

These three row tokens are read by the **starter's inbox rules**, not by base.css. Base uses `--sel-bg` for the same idea on every other kind.

The marker `[data-current]::before` also reaches the **top-bar nav** items. A theme with `--current-rule-w: 3px` therefore draws a bar there too. Keep it off with `--current-rule-w: 0px` on `[data-prr="app.topbar.nav.item"]`.

## Accent, status, AI

| Token | Meaning | Used by |
|---|---|---|
| `--accent` | accent **text and lines** | links (via `--link`), `match` underline, files group step number text, `renamed` letter, palette caret, option meter fill, tile selected border+ring, theme-card selected ring, current diff-line marker, selected diff line tint (`--diff-sel`), bulk current step number bg, `--check-bg` fallback, `--current-rule` fallback |
| `--accent-fill` | vivid **fill**: progress fill, post-order highlight number, starter's `--tint-fill` | with `--on-accent` |
| `--accent-fg` | text **on `--accent`** (checkbox tick, bulk current step number) | |
| `--on-accent` | text **on `--accent-fill`/`--tint-fill`**, me bubble, step numbers. A pale accent in dark mode needs a dark value here | |
| `--accent-bg` / `--on-accent-bg` | tint fill / text on it. Used per tone: `chip` tones `info` and `accent`, `banner` tone `info`, files group step, current table row, next-up strip, bot avatar | |
| `--sel-bg` / `--on-sel` | **every selected or current surface**: nav item current, `tab` current, `option` selected, `palette-item` current, `bulk.clusters.item` current, `review.files.file` current, post-order highlight, soft button. Files current and the post-order step keep `--text`, so `--text` must pass on `--sel-bg` too | |
| `--focus` | focus ring colour. Read by the starter's `:focus-visible`, base's `data-focused` and search `:focus-within`, and the current finding ring (via `--current-ring`) | |
| `--mark-fg` | glyph inside the brand mark; must contrast with `--tint-fill` | |
| `--ok --warn --bad --ai` | status **text** colours; `-bg` tinted fills (`--ok-bg`, `--warn-bg`, `--bad-bg`, `--ai-bg`) | chips, status-text, banners, notices, tiles |
| `--ok-fill --warn-fill --bad-fill` | solid bars (bulk cluster bar segments) | |
| `--on-bad-fill` | text on the solid `--bad` marker (failed post tick, failing CI dot in the merge gates, failed bulk rule tick) | `light-dark(#fff, #1a0508)`: white in light, near-black in dark (a light `--bad` in dark mode stays readable). Set it when your `--bad` needs another colour |
| `--ok-solid` / `--on-ok-solid` | solid green behind a glyph: `tick`, done step number. May stay on its fallback (`--ok` / `--on-ok`, then `--surface`) if that passes | |
| `--on-ok` | older single token for the same job | `--surface` |
| `--ai-line` | border of the AI inline comment | `color-mix(in srgb, var(--ai) 45%, var(--border))` |
| `--on-dot-ring` | white ring around the red high-risk ai-dot | `light-dark(#fff, rgb(255 255 255 / .85))` |

**`--on-sel` is narrow.** It sets only the selected element's **own** text colour (tab, option, palette item, cluster item; fallback `--text`). Children that have their own colour rules (status text, `ci`, `stat-*`, `size`, cells, keycaps, meta text, chips) keep theirs. Recolour them in your selected-row rule. Skip `--on-sel` if it equals `--text`.

`--ai` on a **high-risk ai-dot** stays red: it matches the red risk edge of findings (decided, not a bug).

## On-colour pairs

Change one side and you must re-check the other. Most contrast failures after a token change are a pair that drifted.

| Fill | Text/glyph on it | Where |
|---|---|---|
| `--tint-fill` | `--on-accent` | primary button, brand mark (`--mark-fg`) |
| `--accent-fill` | `--on-accent` | progress, post-order highlight number |
| `--accent` | `--accent-fg` | checkbox tick (when `--check-bg` is the fallback), current step number |
| `--ok-solid` | `--on-ok-solid` | tick, done step |
| `--check-bg` | `--check-fg` | checked box, drafts checkbox |
| `--bubble-me-bg` | `--bubble-me-fg` | user chat bubble |
| `--toggle-on` | `--thumb-on` | toggle on |
| `--seg-on` | `--seg-on-fg` | selected segment |
| `--sel-bg` | `--on-sel` (and `--text`) | selected surfaces |
| `--accent-bg` | `--on-accent-bg` | chips, banners |
| `--ai-btn-bg` | `--ai-btn-fg` | AI button (your rule) |
| `--disabled-bg` | `--disabled-fg` | disabled controls |
| `--toggle-disabled-bg` | `--thumb-disabled` | disabled toggle (thumb must stay visible on the track) |

## Diff and syntax

| Token | Meaning | Fallback |
|---|---|---|
| `--diff-add` `--diff-del` (+ `-strong`) `--diff-hunk` | line fills; strong = word marks | required |
| `--gutter` | number/sign column fill (`[data-ui="gutter"]`) | required |
| `--gutter-add` `--gutter-del` | gutter on added/removed lines | `color-mix(in srgb, var(--ok|--bad) 18%, var(--surface))` |
| `--gutter-text` | number and sign colour in the gutter | `--text-3` |
| `--gutter-text-on-tint` | **line numbers only** on add/del rows. The `+`/`-` signs keep `--ok` / `--bad` | `--gutter-text` |
| `--diff-sel` | selected **context** line fill (and hunk row). Add / del lines do **not** use it: they keep their `--diff-add` / `--diff-del` tint | `color-mix(in srgb, var(--accent) 17%, var(--surface))` |
| `--diff-sel-layer` | translucent colour laid **over** a selected add / del line (a `background-image` gradient on top of the tint, so the red / green stays). Keep it translucent; stronger than about 10% can push syntax text under 4.5:1 | `color-mix(in srgb, var(--accent) 6%, transparent)` |
| `--diff-sel-bar` | the 3px inset bar on the left of a selected line (context, add and del) | `--accent` |
| `--syn-kw --syn-str --syn-fn --syn-cm` | syntax colours (four only) | required |

## Forge

`--forge-gh-bg/-fg`, `--forge-bb-bg/-fg`: the GitHub and Bitbucket badges.

## Fonts, weights, tracking, radii

| Token | Default | Notes |
|---|---|---|
| `--font` `--mono` | system stacks | stack rules in [tips.md](tips.md#fonts-and-the-fallback-width-test) |
| `--fw-regular` `--fw-medium` `--fw-semibold` `--fw-heading` `--fw-bold` | **400 500 600 650 700** (set in `prr.css`) | structure reads them: nav and filters = medium, buttons and chips = semibold, headings and current items = heading, badges and caps labels = bold. **These defaults are the only safe values** (font-weight rule in [THEMING.md](../THEMING.md#hard-rules)) |
| `--ls-body` `--ls-heading` `--ls-caps` | `.01em` `-.012em` `.06em` | same rule |
| `--r-xs 3 --r-sm 6 --r-row 9 --r 10 --r-md 12 --r-lg 14 --r-xl 22 --r-pill 999` (px) | | shape only. `--r-pill` also drives chips, tabs, segments, file rows, palette items, so a square theme sets it small |
| `--focus-width` `--focus-offset` | `2px` `2px` | ring geometry (also the `[data-invalid]` ring width). The ring is an outline on the element, so it follows **that element's** radius. A plain block / row without a `data-ui` kind gets `--r-row`, then `--r` from base (zero specificity: your own radius wins). A theme that sets `--r-row: 0` gets square row rings on purpose |

## Token to hooks, quick reverse map

| You want to change | Set |
|---|---|
| every selected/current surface | `--sel-bg`, `--on-sel`, `--sel-ring` |
| checkbox fill, its checked border, its tick | `--check-bg`, `--check-edge`, `--check-fg` |
| radio dot and selected option ring | `--radio-dot` |
| selected segment | `--seg-on`, `--seg-on-fg` |
| the dialog | `--dialog-bg` (or `--glass-strong`), `--dialog-blur`, `--dialog-radius`, `--dialog-bar`, `--scrim`, `--scrim-blur` |
| the sidebar and sidebar-like panels | `--sidebar-fill` |
| user chat bubble | `--bubble-me-bg/-fg` |
| the primary button only | `--tint-fill` + `--on-accent` (this also moves brand mark and toggle-on unless you set `--toggle-on`) |
| line numbers on add/del lines | `--gutter-add/-del`, `--gutter-text`, `--gutter-text-on-tint` |
| invalid field ring | `--invalid-ring` |
| room for window dots in the top bar | `--topbar-lights-w` |
| float the whole app as a card (space to the window edge) | `--app-inset` |
| even space between all panes (set it with `--app-inset` to float the panes evenly) | `--pane-gap` |
| selection on diff lines | `--diff-sel` (context), `--diff-sel-layer` (over add/del), `--diff-sel-bar` |
| disabled toggle | `--toggle-disabled-bg`, `--thumb-disabled` |

## Tokens can be re-scoped on a hook

A hook rule may redefine tokens for its whole subtree. This is the cleanest way to restyle everything inside a dialog or a sidebar:

```css
[data-ui="dialog"] { --surface: light-dark(#f4f4f6, #2b2b30); --field: light-dark(#fff, #1c1c20); }
```

`color-mix()` and `light-dark()` work inside `box-shadow` values. **`light-dark()` does not work inside `filter`**: use two tokens or change a colour instead. A data URI cannot read `light-dark()` either: one URI per mode.
