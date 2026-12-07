# Theme findings: consolidated

Source: the 11 author logs (`findings/*.md` + `../raycast-theming-findings.md`), deduped.
Columns: **#** reported by how many themes. **Decision**: `now` = done in this round (what), `guide` = done as a THEMING.md rule or tip, `later` = sound but not now, `reject` = with reason.
Themes: Aq Aqua, Ar Arc, Cg ChatGPT, Cu Cursor, Di Discord, Gm Gmail, Gn GNOME, Kd KDE, Li Linear, W9 Windows 95, Rc Raycast.

## Totals

| Type | Items | now | guide | later | reject |
|---|---|---|---|---|---|
| hook | 54 | 18 | 14 | 18 | 4 |
| token | 39 | 17 | 2 | 11 | 9 |
| base bug | 14 | 11 | 2 | 0 | 1 |
| guide | 41 | 0 | 40 | 0 | 1 |
| tool | 23 | 12 | 5 | 5 | 1 |
| tip | 50 | 0 | 50 | 0 | 0 |
| **all** | **221** | **58** | **113** | **34** | **16** |

`now` + `guide` = 171 done this round.

## Rules decided in this round

- **Layout compare and fonts.** `--compare` must report 0 moves, both with and without `--block-fonts`. Keep `--fw-*`, `--ls-*` and `font-weight` at their defaults on any text whose box size comes from its content. Use colour for emphasis. A weight change is fine only where compare still reports 0, for example a fixed-width cell. End font stacks with `system-ui, sans-serif` and `ui-monospace, monospace`. The tool now labels each move `size-only` (text metrics) or `moved`.
- **AI marker.** Every AI-made element carries `data-author="ai"`. `data-ai` stays the inbox row's AI status, which has values.
- **New tokens always have a fallback** equal to the old value, so older themes render the same.
- **Layout reference** for `--compare` is the frozen `themes/archive/liquid-glass.css`.

## Hooks

| ID | # | Item | Decision |
|---|---|---|---|
| HK-01 | 1 Aq | No free slot for window dots in top bar | later: needs a layout slot |
| HK-02 | 2 Aq W9 | No decoration/title slot on dialog, card, hintbar, file header | later: needs new elements |
| HK-03 | 2 Aq Kd | `data-alt` only on inbox rows | now: `data-alt` on bulk members, findings, palette items, repos rows, confirm drafts |
| HK-04 | 2 Aq Cg | user and AI chat text share `data-ui="message"` | guide: target `[data-author]` |
| HK-05 | 1 Aq | tab count chip has no tone or kind | later |
| HK-06 | 1 Aq | inbox list header has no column cells | later: markup change |
| HK-07 | 1 Aq | selected state spread over 8 attributes | reject: an alias adds a 9th name. Guide gets a state table |
| HK-08 | 1 Aq | `app.backdrop` hidden by opaque body | guide |
| HK-09 | 1 Ar | no gap between viewer/findings; children paint over card corners | reject: needs layout change; themes must not move boxes |
| HK-10 | 1 Ar | `bulk.detail.summary` is also a card; generic rule wins | guide (specificity tip) |
| HK-11 | 1 Ar | avatars have no AI variant | now: avatars carry `data-author` (no AI avatar exists in the mocks) |
| HK-12 | 1 Ar | "next reviewable" rule only via box-shadow, undocumented | guide |
| HK-13 | 4 Ar Gm Li Rc | "Yours" chip uses AI tone | now: tone `outline` |
| HK-14 | 2 Ar Gm | "In use" chip uses green `low` tone | now: tone `info` |
| HK-15 | 2 Cg Cu | AI content has no AI marker | now: `data-author="ai"` |
| HK-16 | 2 Cu Li | AI notices are `banner tone="info"` | now: `data-author="ai"` added; tone kept. A dedicated AI banner tone is later |
| HK-17 | 1 Li | no single AI selector | now: `[data-author="ai"]` |
| HK-18 | 1 Gm | findings item is a tile; current ring is only outline-color | guide |
| HK-19 | 2 Gm Cu | drafts item / files filter have no `data-ui` | later: a kind would pull base styles in. `data-author="ai"` added |
| HK-20 | 2 Cu Gn | findings current outline uses `--focus` | now: `--current-ring` |
| HK-21 | 1 Cu | diff lines have no marker slot | later |
| HK-22 | 2 Li Ar | gutter cells have no kind | now: `data-ui="gutter"` |
| HK-23 | 1 Di | chat message has no avatar/header slot | later |
| HK-24 | 1 Di | AI buttons appear 3+ times per screen | guide: tinted AI buttons (see QUESTION) |
| HK-25 | 1 Di | AI start/submit buttons are `primary` | QUESTION (see end) |
| HK-26 | 2 Gm Cu | tab underline relies on an undocumented bottom border | guide |
| HK-27 | 1 Gm | search inside dark dialog invisible | guide (re-scope tokens on dialog) |
| HK-28 | 3 Rc Gn Cg | segmented options and stepper parts have no kind | now: `data-ui="segment"` |
| HK-29 | 1 Rc | table cells lack kind; base paints via `td` | now: `data-ui="cell"`, `data-first`, `data-last` |
| HK-30 | 2 Rc Cg | progress fill has no kind | now: `data-ui="progress-fill"` |
| HK-31 | 2 Rc Kd | toggle thumb is `::after` | reject: a new element changes structure. `::after` is documented as the thumb slot |
| HK-32 | 1 Rc | four search-like inputs, no shared kind | later |
| HK-33 | 1 Rc | `data-ui="panel"` used once | later: adding it would restyle themes that target it |
| HK-34 | 5 Gm Kd Gn Rc Li | no disabled state on any control in the mocks | now: `states.html` with `data-disabled` on every control; base defaults |
| HK-35 | 4 Gm Gn Rc Li | no empty/error/loading state | now: `states.html` (`empty`, `skeleton`, `field-error`, `data-invalid`, notices) |
| HK-36 | 1 W9 | palette has no header | later: new element |
| HK-37 | 1 Gn | no shared dialog header kind | now: `data-ui="dialog-header"` |
| HK-38 | 1 W9 | panel title bars named differently | now: `data-ui="panel-header"` |
| HK-39 | 1 W9 | cards with/without header share a kind | later |
| HK-40 | 1 W9 | no wrapper around palette items | later |
| HK-41 | 1 W9 | no group-box hook | later |
| HK-42 | 1 W9 | tab strip has no panel/edge hook | later |
| HK-43 | 3 W9 Kd Gn | checkbox glyph only on inbox rows | later |
| HK-44 | 1 W9 | selected rows need every child recoloured | now: `--on-sel` for base selections. `--on-current` for inbox core rows is later |
| HK-45 | 1 W9 | `data-selected` vs `data-checked` on different elements | guide (state table) |
| HK-46 | 2 Gn Kd | which state attribute per kind | guide (state table) |
| HK-47 | 2 Gn Rc | appearance card is `theme-card`, guide says tile | guide |
| HK-48 | 1 Gn | expiry warning has no tone | now: `data-tone="warn"` |
| HK-49 | 1 Kd | `app.sidebar` same hook on two screens | now: `data-screen` on the shell |
| HK-50 | 1 Kd | message tail radii asymmetric | guide |
| HK-51 | 1 Kd | which hook carries `inline-comment` | guide (hook map via `check-hooks --map`) |
| HK-52 | 1 Ar | keycap on a wash: contrast depends on wash | guide (tip) |
| HK-53 | 1 Gm | `data-unread` never set | now: set on two inbox rows |
| HK-54 | 1 Gm | AI message bubble has no own token | now: `--bubble-ai-bg` |

## Tokens

| ID | # | Item | Decision |
|---|---|---|---|
| TK-01 | 3 Aq Gm Ar | primary fill/text tied to `--tint-fill`/`--on-accent` | now (partial): `--bubble-me-*` and `--toggle-on` split off the other `--tint-fill` uses. `--primary-bg/fg` later |
| TK-02 | 7 Aq Di Gn Kd Li Rc W9 | `--ok` (text colour) used as tick/step fill | now: `--ok-solid` + `--on-ok-solid` |
| TK-03 | 3 Aq Gm W9 | no text-on-selection token | now: `--on-sel`. `--on-current` later |
| TK-04 | 1 Aq | two-stop control gradient only | reject: private theme tokens cover it (pattern in guide) |
| TK-05 | 2 Cg Di | no segmented thumb token | now: `--seg-on` |
| TK-06 | 1 Aq | no rim colour token | reject: private token |
| TK-07 | 2 Aq W9 | scroll tokens are colours only | now: `--scroll-color: auto` + `--scroll-width: auto` hands over to `::-webkit-scrollbar` |
| TK-08 | 2 Ar Cu | keycap ring/fill | later (keycap is theme core) |
| TK-09 | 4 Cg Gm Kd Li | `--border-strong` shared by controls and other borders | now: `--ctl-edge` |
| TK-10 | 2 Ar Gm | one card shadow level | later |
| TK-11 | 3 Ar Cg Gn | `--ai-bg` too strong for big blocks | later. Guide: use `color-mix()` |
| TK-12 | 3 Ar Di Li | no solid AI fill / on-AI text | later |
| TK-13 | 1 Li | no AI outline token | now: `--ai-line` |
| TK-14 | 4 Cg Di Gn Rc | user bubble uses the loud primary fill | now: `--bubble-me-bg`, `--bubble-me-fg` |
| TK-15 | 2 Cg Di | no link token | now: `--link` |
| TK-16 | 3 Cu Li Cg | no gutter add/del tokens | now: `--gutter-add`, `--gutter-del`, `--gutter-text` |
| TK-17 | 5 Cg Ar Cu Li Rc | selected diff line tint not tunable | now: `--diff-sel` |
| TK-18 | 1 Li | only 4 syntax tokens | later |
| TK-19 | 1 Aq | no focus glow | reject: the focus rule is theme-owned; any glow is allowed |
| TK-20 | 1 Kd | no `--accent-line` | reject: private token |
| TK-21 | 1 Kd | no hover-ring token | reject: private token |
| TK-22 | 3 Kd Cu W9 | no checked/tick ink tokens | now: `--check-bg`, `--check-fg` |
| TK-23 | 1 Kd | no zebra token | later (`data-alt` now on all lists) |
| TK-24 | 1 Gm | no state-layer tokens | reject: private tokens (Gmail pattern in guide) |
| TK-25 | 4 Cg Di Li Rc | no hover tokens (primary, AI, non-row) | later |
| TK-26 | 1 Cg | no dialog rule token | reject: use `--border` |
| TK-27 | 2 Di Gn | dialog fill named for glass | now: `--dialog-bg` |
| TK-28 | 1 Gm | no dialog radius | now: `--dialog-radius` |
| TK-29 | 4 Cg Kd Li Gm | `--r-pill` drives too many kinds | later (`--r-control` / `--r-item`) |
| TK-30 | 1 Di | no composer / code token | now: `--composer-bg`, `--code-bg` |
| TK-31 | 1 Gn | no nested-row surface | later |
| TK-32 | 2 Di Cu | `--accent-bg` shared by chips and selection | later |
| TK-33 | 1 Rc | selection drawn 3 ways | later |
| TK-34 | 1 Rc | no panel material tokens | later |
| TK-35 | 3 Gn Li Rc | checked toggle thumb uses `--accent-fg` | now: `--thumb-on` |
| TK-36 | 1 W9 | no title-bar tokens | reject: one theme; private token |
| TK-37 | 1 W9 | no bevel kit | reject: private kit (pattern in guide) |
| TK-38 | 1 W9 | `--scrim` is used as a background | guide: may be an image |
| TK-39 | 1 Gm | no warn outline | reject: one theme; private token |

## Base and structure bugs

| ID | # | Item | Decision |
|---|---|---|---|
| BB-01 | 6 Cg Cu Di Gm Rc Ar | AI inline comment has red left edge | now: `--ai` |
| BB-02 | 4 Cg Di Gm Rc | selected tile border in AI hue | now: `--accent` |
| BB-03 | 2 Ar Li | high-risk AI dot is red | reject: risk colour is intended (it matches the red risk edge on findings). Documented |
| BB-04 | 9 Aq Cg Cu Di Gm Kd Li Rc W9 | dialog/scrim blur hard-coded | now: `--dialog-blur`, `--scrim-blur` |
| BB-05 | 5 Cg Cu Kd Li Ar | glass floating panels in flat themes | now (partial): `--file-header-shadow`, `--composer-bg`, `--dialog-*`. Flat-theme override list in guide |
| BB-06 | 2 Cu Kd | `--accent` drives many controls | now: `--check-bg/fg`. Guide lists every `--accent` user |
| BB-07 | 3 Cu Gm Li | current tab has an all-round ring | guide (underline recipe) |
| BB-08 | 3 Cu Di Li | `[data-current]::before` dead on nav/side/tree | now: `:where()` in prr.css |
| BB-09 | 2 Gn W9 | `a` colour hits nav items | guide |
| BB-10 | 2 Kd Rc | layout `max-width` in base.css | now: moved to prr.css |
| BB-11 | 1 Rc | dialog option rule outranks theme | now: `:where([data-ui="dialog"])` |
| BB-12 | 3 Cg Kd Gm | starter focus rule sets border-radius | now: removed |
| BB-13 | 3 Cu Li Cg | gutter tint formula fails with `--text-3` | now: gutter tokens |
| BB-14 | 2 Aq W9 | base scrollbar props kill `::-webkit-scrollbar` | now: `--scroll-color` |

## Guide (THEMING.md)

All `guide` = written into THEMING.md this round, except GD-32.

| ID | # | Item | Decision |
|---|---|---|---|
| GD-01 | 2 Aq W9 | scrollbar section wrong | guide |
| GD-02 | 8 | installed fonts move `--compare` | guide (font rule) |
| GD-03 | 7 | weight / letter-spacing move boxes | guide (rule above) |
| GD-04 | 1 Aq | `--sel-bg` means every selected surface | guide |
| GD-05 | 1 Aq | striping scope | guide |
| GD-06 | 1 Aq | gradient rule for custom-coloured buttons | guide |
| GD-07 | 4 Aq Di Gn Kd | `--glass-strong` is the dialog fill | guide (+ `--dialog-bg`) |
| GD-08 | 1 Aq | `background` shorthand resets colour | guide |
| GD-09 | 2 Aq Kd | `--pressed-filter` stacks | guide |
| GD-10 | 3 Aq Cg Cu | screen names vs file names | guide |
| GD-11 | 5 | status section stale | guide |
| GD-12 | 2 Cg Li | `--sel-ring` / `--edge-low` meaning | guide |
| GD-13 | 1 Cg | neutral theme: accent = accent-fill | guide |
| GD-14 | 2 Ar Aq | `app.backdrop`, washes | guide |
| GD-15 | 3 Ar Cu Rc | sidebar fill scope | guide |
| GD-16 | 6 | allowed properties (rings, filter, font-style) | guide |
| GD-17 | 3 Rc Gn W9 | base uses tag selectors | guide (exceptions listed; new kinds added) |
| GD-18 | 2 Rc Gm | hover list too short | guide |
| GD-19 | 1 Rc | gradients on panels | guide |
| GD-20 | 1 Rc | stale section reference | now (base.css header fixed) + guide |
| GD-21 | 2 Rc Gn | token-to-hook table | guide |
| GD-22 | 3 Rc Cu W9 | focus rule is theme-owned | guide |
| GD-23 | 2 Rc Kd | allowed pseudo-elements | guide |
| GD-24 | 1 Ar | `data-held` | guide |
| GD-25 | 4 Gm Li Kd Di | on-colour pairs | guide |
| GD-26 | 2 Gm Cg | "complete from tokens" overclaims | guide |
| GD-27 | 3 Gm Di Gn | AI buttons need a theme rule | guide |
| GD-28 | 1 Gm | approve vs primary | guide |
| GD-29 | 1 Kd | always-checked draft checkbox | guide |
| GD-30 | 2 Kd W9 | `@name` needs build-manifest | guide |
| GD-31 | 3 Cu Di Li | current marker claim | guide (now true after BB-08) |
| GD-32 | 1 Di | `--ctl-bot` used as hover fill | reject: a rename breaks 11 themes. Meaning documented |
| GD-33 | 5 | hook map incomplete | guide + `check-hooks --map` |
| GD-34 | 1 Gn | token re-scope on a hook | guide |
| GD-35 | 3 Li | product colour rules missing | guide (marked "conventions"; see QUESTION) |
| GD-36 | 3 Li W9 Kd | real switch.js needed for cards | guide (tool now renders the cards) |
| GD-37 | 1 Cg | `--text-3` on gutter/selected lines | guide |
| GD-38 | 3 Cg Cu Di | flat-theme override list | guide |
| GD-39 | 1 Cu | tones per `--accent-bg` | guide |
| GD-40 | 1 W9 | which hooks have structural borders | guide |
| GD-41 | 1 W9 | `--on-dot-ring` | guide |

## Tools

| ID | # | Item | Decision |
|---|---|---|---|
| TL-01 | 11 | appearance cards empty in check-theme | now: stub provides `window.prrTheme` |
| TL-02 | 3 Aq W9 Gn | scrollbars never shown | now: `--scrollbars` (automatic on `states`) |
| TL-03 | 2 Aq Gn | `:focus-visible` never forced | now |
| TL-04 | 4 Cg Di Gn Li | no non-text contrast check | later |
| TL-05 | 7 | state sample too small | now: tabs, toggles, segments, options, theme cards, dialog/AI/primary buttons, search, findings |
| TL-06 | 8 | one states PNG, inbox only | now: one PNG per state and scheme |
| TL-07 | 8 | compare floods on font/weight changes | now: `size-only` vs `moved` + rule |
| TL-08 | 1 Ar | compare reference may change | now: frozen archive copy |
| TL-09 | 3 Gm Gn Li | compare misses substituted fonts | guide: run with and without `--block-fonts` |
| TL-10 | 1 Gm | `findChrome` path variant | now |
| TL-11 | 6 | shared scratch files overwritten | guide: own subfolder |
| TL-12 | 6 | shared default output dir | now: `screenshots/themes/<theme>/` |
| TL-13 | 6 | side-by-side too wide to read | guide: use per-mode PNGs |
| TL-14 | 1 Di | viewport only | reject: screens are fixed 1440x900 apps; nothing lives below the fold |
| TL-15 | 6 | contrast box includes neighbour pixels | later |
| TL-16 | 4 Aq Ar Rc Li | forced states use the layer model | now: real pixels |
| TL-17 | 7 | no summary; partial lists | now: `RESULT` line, `all` table, `--all-fails` |
| TL-18 | 2 Gm Di | dialog screens sample over inbox iframe | later |
| TL-19 | 3 Gm Li W9 | disabled never forced | now: `states.html` |
| TL-20 | 2 Ar Di | no product-rule check | later |
| TL-21 | 1 Aq | stale side-by-side files | now (per-theme folder) |
| TL-22 | 1 Cg | forced `data-focused` composer looks focused | guide |
| TL-23 | 1 Cu | gradient warning untested | later |

## Tips (all `guide`: distilled into THEMING.md "Tips and tricks for AI theme authors")

| ID | # | Tip (short) |
|---|---|---|
| TP-01 | 9 | Order: read guide, base, starter. Baseline all screens. Tokens, then hooks per screen, then `--states --compare`, then per-mode looks |
| TP-02 | 3 | Tokens give about 85% of the look; write rules only for what looks wrong |
| TP-03 | 9 | Source real values: product CSS, npm design-system tarballs, `_colors.scss`, Breeze `.colors`, 98.css, material-web |
| TP-04 | 5 | Reference screenshots from Wikimedia Commons (`Special:FilePath`) |
| TP-05 | 6 | Zoom with your own clip script at 2x; probe `getComputedStyle(el,'::before')` |
| TP-06 | 5 | Run all screens in parallel; grep failing lines |
| TP-07 | 4 | Test all screens: chat, review, confirm, bulk hold the worst pixels |
| TP-08 | 6 | Selection patterns that worked |
| TP-09 | 1 | Aqua gel recipe |
| TP-10 | 1 | Aqua scrollbar, candy dots, pinstripes |
| TP-11 | 1 | Win95 bevel kit |
| TP-12 | 4 | Dark mode: step surfaces, don't invert |
| TP-13 | 2 | Dark washes and selection |
| TP-14 | 3 | Keep AI hue far from accent |
| TP-15 | 4 | Tinted AI, inset rule, color-mix rings |
| TP-16 | 3 | Never `opacity` on text |
| TP-17 | 2 | Near-opaque fills on washes |
| TP-18 | 4 | Check every gradient stop and hover filter |
| TP-19 | 5 | Specificity tricks |
| TP-20 | 1 | `color: inherit` in selected rows recolours status text |
| TP-21 | 1 | Keycap ring via `currentColor` |
| TP-22 | 1 | Dark selected tint decides status contrast |
| TP-23 | 1 | Breeze specifics |
| TP-24 | 3 | Flatten dialogs |
| TP-25 | 1 | One hover overlay for every list-like hook |
| TP-26 | 1 | Private token set for gaps |
| TP-27 | 1 | material-web token files |
| TP-28 | 1 | After token changes, check on-colour pairs |
| TP-29 | 1 | Three flat steps per variant |
| TP-30 | 1 | Surface map |
| TP-31 | 1 | Non-text fills may use true brand colour |
| TP-32 | 1 | Preference groups recipe |
| TP-33 | 1 | Ink accent for neutral themes |
| TP-34 | 1 | Flat sheen-free recipe |
| TP-35 | 1 | Flat-theme work order |
| TP-36 | 2 | Write files with Write/Edit only |
| TP-37 | 2 | Diff selection and status colours |
| TP-38 | 1 | Suffix selectors for review + chat |
| TP-39 | 1 | Dark add/del mixes |
| TP-40 | 1 | Inject attributes to test states (now `states.html`) |
| TP-41 | 1 | Product grey may fail; darken |
| TP-42 | 1 | Diff tints and comment colour |
| TP-43 | 1 | Discord surface steps |
| TP-44 | 1 | Darken both stops for hover |
| TP-45 | 1 | AI tint on neutral frame |
| TP-46 | 1 | Avoid yellow for neutral bands |
| TP-47 | 1 | Radio dot via inset shadows |
| TP-48 | 1 | Re-read base.css before the final run |
| TP-49 | 1 | Font fallback check |
| TP-50 | 1 | `outline` on rounded elements follows radius |

## Open product questions

- QUESTION: Should the AI start button in ai-confirm (`ai-confirm.footer.start`) use `variant="ai"` or stay `primary`? Suggested: stay `primary` (one primary per dialog) and show AI through the badge.
- QUESTION: Should these colour conventions become product rules in THEMING.md: AI hue only on AI content; red never for selection; one primary per view; approve looks neutral; AI buttons tinted, never solid? Suggested: yes, all five.
