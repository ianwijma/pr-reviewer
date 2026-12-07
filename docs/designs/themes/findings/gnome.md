# Findings: GNOME (libadwaita) theme

Theme: `themes/gnome.css`. Screens: inbox, review, chat, bulk, palette, shortcuts, confirm, ai-confirm, settings, settings-ai, settings-appearance; light and dark.
Result: check-theme `--states --compare --block-fonts` = 0 failures, 0 layout diffs on all 11 screens x 2 modes. Lowest contrast 4.77 (white on blue_4 `#1c71d8`, primary button).
Images: `screenshots/themes/gnome/` (`gnome-<screen>.png` light left / dark right, plus `before/`, `*-before-after.png`).

## 1. Missing, unclear or awkward hooks

- `settings.accounts.connected.account`, `settings.ai.engine.item`: nested rows inside a card. No hook says "this is a nested row", so every theme must guess the colour one step off `--card`. A token `--card-inset` would fix it.
- `settings.ai.engine.item`: selected state is not documented. I styled `[data-selected]` and `[data-current]` both; could not confirm which the markup uses (only the screenshot shows the ring). THEMING.md section 3 should list state attributes per hook.
- `settings.accounts.connected.account` expiring/warn tint comes from page markup, not an attribute I can target (no `data-tone`). Guessed `[data-tone="warn"]`; harmless but unverified.
- `settings.appearance.themes.item` is `data-ui="theme-card"` (page JS overwrites `tile`). Section 3 lists both `tile` and `theme-card`: confusing.
- `app.topbar.nav.item` is an `<a>` with `data-ui="nav-item"`. Base `a { color: accent }` leaks into it unless the theme sets `[data-ui="nav-item"] { color }`. Hook-only themes get blue nav text. I hit this (active nav label failed contrast). Base should set nav-item colour.
- `review.findings.item[data-current]`: base only sets `outline-color`; width/offset come from structure. Needed `outline-width`/`outline-offset` to get the Adwaita inside ring.
- `[data-ui="segmented"] span`: no `data-prr` hook per option on every screen (review toolbar uses `span`). I had to target `span` inside a `data-ui` hook. Rule 3 forbids tags, yet base does the same.
- No hook for the dialog **title bar** vs body background (`confirm.header` etc. exist but `shortcuts.header` is a wrapper; I set all to transparent). OK, but a single `dialog.header` data-ui kind would save 4 rules.
- Missing hooks for empty states, disabled fields and loading skeletons: none of the 11 screens shows one, so "empty and disabled states" can only be styled generically (`[data-disabled]` buttons). Not verifiable.
- `inbox.list.row.checkbox.glyph` is documented but no longer the thing that is coloured on checked rows in my render (the checkbox itself carries `color`). Fine, just unclear.

## 2. Tokens I needed that do not exist

- `--card-inset` / `--nested`: surface for a row inside a card (see above). I hard-coded `light-dark(#f7f7f9,#3d3d41)`.
- `--on-ok` is optional but missing from the token table row "Status"; it is in "Control extras". Easy to miss (tick and step numbers use it).
- `--surface-view` vs `--surface-card`: libadwaita has view (big content), card, window, dialog, sidebar, headerbar. prr has `--surface`, `--card`, `--raised`, `--bg`. Dark Adwaita needs view `#1d1d20` < window `#222226` < card `#343437`: three levels. `--surface`/`--raised`/`--card` covered it, but nothing says which hooks read which (base uses `--surface` for dialog inner lists and `--raised` for findings). A table "token -> hooks that read it" is missing.
- `--dialog-bg`: dialogs read `--glass-strong`, a token named for glass. Adwaita dialog_bg differs from window_bg only in dark. I reused `--glass-strong`; a plain `--dialog` token would be clearer.
- `--focus-offset` negative works, but the inbox row rule in the old theme had to be repeated; structure should default rows to the token.
- `--ai-bg` is used for chips, summary blocks, inline comments and the AI button ring. One AI tint cannot be both a chip fill and a large block fill (too strong when large). A second token (`--ai-bg-soft`) would help.
- `--thumb` has no dark variant concern, but the base toggle on-state uses `--accent-fg` for the thumb, which is dark navy in dark mode. Had to override `[data-ui="toggle"][data-checked]::after`.

## 3. THEMING.md: wrong, silent or confusing

- Section 10 says layout compare "must print 0", but font-weight and letter-spacing tokens change text widths, so a theme that sets `--fw-*`, `--ls-*` or a different `--font` fails compare. I kept defaults to get 0 (Adwaita buttons are really bold 700, I checked `_buttons.scss`; default 600 is the nearest zero-diff). The guide should say which tokens are compare-safe.
- Section 4 says tokens are the way to change weight, section 5 rule 2 allows hook rules. Neither mentions that this moves boxes in `--compare`.
- "Every element has a hook (2,336)" but section 3 hook map lists only prefixes; I needed `grep -o 'data-prr="..."' screen.html` per screen to find real names (e.g. `settings.ai.runs.option`, `confirm.post-order.list.step`). Ship a generated `hooks.txt` per screen.
- Silent: tokens can be **re-scoped** on a hook (`[data-ui="dialog"] { --surface: ...; --field: ...; }`). Works perfectly and is the cleanest way to restyle everything inside a dialog. Not mentioned.
- Silent: `color-mix()` in rules works with the contrast tool; `light-dark()` inside `box-shadow` works.
- Silent: which tokens must be "real" colours versus decoration. Useful rule (used here): text and primary-button fills pass 4.5:1; switch track, progress fill, selection ring may use the true brand colour (Adwaita `#3584e4`, 3.9:1 with white, would fail as a button fill).
- Section 7 says `--states` samples buttons, rows, nav, chips, tabs, fields, palette items. It never forces **focus ring colour** checks beyond text; ring contrast is not verified.
- `data-variant="ai"` rule 13 says "colour and background only"; product rule says AI never a button fill. I used text colour + inset ring in purple at 45% (box-shadow). Rule 13 should allow box-shadow rings.
- Section 3 says `data-selected` on tiles/cards, but theme-card selected uses it and `option`; both documented in base only.
- Section 2: `?mode=` is remembered; `check-theme` is not affected. OK.

## 4. Check-tool problems

- **`check-theme settings-appearance` renders an empty theme grid** ("Theme 0"): the tool replaces `switch.js` with a stub, so `window.prrTheme` is undefined and the page script bails. Theme cards, swatches, selected state, "In use" chip and mode segmented controls can never be checked. Workaround: a scratch Playwright script loading `settings-appearance.html?theme=gnome&mode=dark` through the real pipeline (need the theme in `manifest.js`). The tool should define a minimal `prrTheme` stub or load real `switch.js` with a route to the theme file.
- `--compare` compares to liquid-glass boxes: sensitive to font/weight/tracking (see section 3). Add `--compare-structure` (ignore text boxes) or a tolerance.
- `--compare` ignores the font stack mismatch unless `--block-fonts` is used; I ran every screen with all three flags.
- `--states` samples few elements on some screens (shortcuts: 6 measurements, review: 84) and saves only one image (`-states-<scheme>.png`, a hover on the first inbox row). The image is not very informative; a grid image of all forced states per variant would help.
- The tool writes into `screenshots/themes/` by default; when 10 agents run at once pass an out dir. Also **the scratchpad directory is shared between agents**: another agent overwrote my `run.sh` (same filename). Use a unique sub-folder (I used `scratchpad/gnome-work/`).
- Output lists only the 6 worst contrast rows per mode; the 5th-percentile measure often flags keycap borders that overlap neighbouring labels (`shortcuts.footer.close.label` "or" failed at 3.9 because the adjacent keycap ring, white 28%, overlapped the text box). Real pixels, so correct, but surprising: soften keycap `box-shadow` rings.
- Exit code is 1 for any state failure; the first lines print before screens are done, easy to lose in long output. A one-line summary per screen would help.
- `build-manifest.mjs --check` and `check-hooks.mjs` ran clean (14 themes, all hooks valid).

## 5. Tips and tricks (order of work that worked)

1. Read `_colors.scss` first (GitLab raw URL `.../libadwaita/-/raw/main/src/stylesheet/_colors.scss`). Then `widgets/_buttons.scss`, `_switch.scss`, `_entries.scss`, `_lists.scss`, `_dialogs.scss` (all fetchable with curl, no auth). Real values beat memory: I assumed buttons are regular weight; the source says bold.
2. Write the **whole token block first** (light + dark), run all 11 screens, fix contrast with tokens only, **then** hook rules.
3. Surface mapping that worked for Adwaita: `--bg`=window, `--surface`=view, `--card`=card, `--raised`=card on view, `--surface-2`=secondary sidebar, `--glass-fill`=window (header bar blends), `--sidebar-fill`=sidebar, `--glass-strong`=dialog.
4. Dark Adwaita card is `white 8%` over window: flatten by hand (`#343437` over `#222226`, `#2f2f32` over view). Do the arithmetic, do not reuse the window colour.
5. **Re-scope tokens inside `[data-ui="dialog"]`** so cards, fields and buttons in a dialog get lifted colours without touching each hook.
6. Reduce AI hue to a marker: AI summary/chips use a very low-alpha tint token, the AI button is a normal button with an inset 45% ring. Large `--ai-bg` blocks in dark look loud; lighten the dark value (`#2f2638`).
7. Chat "me" bubbles: use `--accent-bg` + `--on-accent-bg`, not solid blue. Otherwise the view has two solid blue elements next to the primary Send button.
8. Hover/pressed colours: three steps (rest / hover / active) as flat hex per variant. The checker's `--states` catches the dark hover failures (e.g. accent text on `#4a4a4f`).
9. Do not set `opacity` on text-bearing children (keycap in buttons at .8 dropped 4.6 -> 3.3). Use `color`.
10. Keep keycap rings subtle; they overlap neighbouring labels in the contrast sample.
11. Never target `a`, tags or classes; I added `a { color }` once and the nav labels turned blue. Rule 3 exists for a reason.
12. Always view the **per-mode full-size PNG**, not the side-by-side (scaled to 2000px wide, 1.44x shrink hides dividers and ring weights).
13. Settings screens: cards with header divider + nested rows + hairlines between `:not(:first-child)` rows gets close to AdwPreferencesGroup without moving structure.
14. Run the tool with `--block-fonts` always; this machine has only Noto Sans, so Adwaita Sans/Cantarell are never seen. All widths measured on the fallback.
15. For a theme with a different font weight: do not. See section 3.

## 6. Sourced versus estimated

- Sourced (fetched): all `_colors.scss` values listed in the theme header, button bold weight, switch geometry, card shadow recipe, dialog/popover colours.
- From memory (not re-fetched): GNOME palette steps (blue_1..5, purple, green, yellow, red, orange).
- Estimated: flattened alpha mixes, hover/pressed steps, row/chip tints, syntax colours (GtkSourceView Adwaita scheme not fetched), 18px dialog radius, text colours nudged for 4.5:1, nested-row colours, scrollbar thumb alpha.
- Not done: no reference screenshots of GNOME Settings/Files/Software were downloaded or compared side by side; comparison was against stylesheet values and the HIG-style anatomy from memory. Not verifiable on these screens: empty and disabled field states, scrollbar rendering (no overflowing scroll region in the screenshots), focus-ring visual (only forced by the checker).

## 7. Adoption pass (MIGRATION.md 2.10 + general)

Applied: scroll rule and link rule deleted; `--toggle-on/--thumb-on`, `--seg-on`, `--check-bg/-fg`, `--ctl-edge`, `--ok-solid/--on-ok-solid`, `--diff-sel`, `--file-header-shadow`, `--bubble-*`, `--composer-bg`, `--dialog-bg/--dialog-blur/--scrim-blur`, `--ai-line`, `--current-ring`, `--disabled-*`, `--link`, `--on-sel`, `--code-bg` as tokens; hooks `segment`, `progress-fill`, `cell` (+`data-first/last`), `dialog-header`, `panel-header`; dialog option special case removed (BB-11). states.html themed (invalid ring, status-page actions, overlay scrollbars via `--scroll-color: auto` + webkit rules). Weights: `--fw-semibold/--fw-heading: 700` (real Adwaita bold) pass compare with 0 moves.
Skipped: `data-author="ai"` generic repaint (my 2 AI-block rules are per hook and differ from chat/buttons); `--gutter-*` (defaults already pass 4.5); `data-alt`/`data-screen` (not used by this theme); `[data-ui="tick"]` colours dropped but radius kept.
Problems in guide/migration: line numbers in the note were stale after edits (re-grep); the note says `--on-ok` is "older" but 2.10 still lists it; weight 650/600 vs 700 compare-passes only because the fallback font (Noto Sans) has just 400/700 faces, so the "compare is safe" result depends on the machine; `states.html` scrollbars need `--scroll-color: auto` AND `--scroll-width: auto`, easy to miss when `--scroll-width` already exists in the old theme.

## Count

| Type | Count |
|---|---|
| Hooks (missing/unclear/awkward) | 10 |
| Tokens missing | 7 |
| THEMING.md wrong/silent/confusing | 9 |
| Check-tool problems | 8 |
| Tips and tricks | 15 |
