# Findings: gmail theme (Material 3)

Theme: `themes/gmail.css`. 11 screens x light/dark, check-theme `--states --compare`: 0 below 4.5, 0 layout diffs. Lowest ratio 4.63 (light), 4.70 (dark). check-hooks OK, manifest OK.
Images: `screenshots/themes/gmail/gmail-<screen>.png` (light left, dark right) + `-light`, `-dark`, `-states-*` (inbox).

Tags: [HOOK] [TOKEN] [DOC] [TOOL] [TIP]

## Hooks (missing, unclear, awkward)

- [HOOK] `settings.appearance.themes.item.source` (settings-appearance): markup uses `data-tone="ai"` for "Yours". AI hue on a non-AI element breaks the AI rule. Had to repaint by hook. Should be tone `outline`/`info`.
- [HOOK] `settings.appearance.themes.item.active` ("In use"): `data-tone="low"` (green status) for a selection state. Repainted to `--sel-bg`. Should be `accent`.
- [HOOK] `[data-ui="inline-comment"][data-tone="ai"]` (review ai-comment): base.css gives it `border-left-color: var(--bad)`. Red on AI content. I override to `--ai`. Base should use `--ai`.
- [HOOK] `[data-ui="tile"][data-selected]` (base.css): `border-color: var(--ai)`. AI hue on a selection. Overridden.
- [HOOK] `[data-ui="tab"]` (review.tabs): base draws a pill + ring. Underline look needs `border-bottom-color`, which only works because structure has a border-bottom. Undocumented that tabs have a bottom border.
- [HOOK] `data-ui="search"` inside dialogs (shortcuts search): same bg as dialog in dark -> invisible. Needed `[data-ui="dialog"] [data-ui="search"]`. A `data-ui="field"` would have got base's dialog rule.
- [HOOK] Findings (`review.findings.item`) are `data-ui="tile"`, so tile rules hit them. `data-current` ring comes from `outline-color`, not a hook of its own. Awkward to restyle.
- [HOOK] `review.drafts.item` and `review.files.filter` have no `data-ui`; only the long prr path targets them.
- [HOOK] Disabled state: only buttons carry `data-disabled`. No disabled hook for fields, toggles, options, so "disabled" cannot be themed for those. No empty-state hook either (nothing to style in the mocks).
- [HOOK] Chat bubbles: `message[data-author="ai"]` has no bubble in a Gmail/Gemini look, but the author line colour is set on a separate hook (`chat.drawer.message.author`). Fine, but both must be changed together.
- [HOOK] `data-unread` is reserved and never set. Gmail's bold unread rows could not be done.

## Tokens (needed, missing, awkward)

- [TOKEN] Tonal primary. `--on-accent` is "text on `--accent-fill`" AND used by base for chat "me" bubble, step numbers, toggles. A tonal button (pale fill, dark text) needs a pale `--tint-fill` but a dark `--on-accent`, which breaks those other uses (first run: 2.68 and 1.32 contrast failures on step numbers and chat bubble). Fix used: keep `--tint-fill` = solid blue, define own `--g-tonal`/`--g-on-tonal`, set primary button colours by hook. Needed: `--primary-bg` / `--primary-fg` tokens separate from accent.
- [TOKEN] State layers (hover 8%, pressed 12%) are alpha overlays. No token. I made `--g-state-hover`, `--g-state-press`. Suggest `--hover-overlay`, `--press-overlay`.
- [TOKEN] Elevation levels (M3 1/2/3). Only `--shadow-card`, `--glass-shadow`, `--shadow`. Added `--g-elev-1..3`. Suggest `--elev-1..3`.
- [TOKEN] No token for outlined control colour vs divider colour. `--border-strong` is used for both fields and checkboxes; M3 wants outline (#747775) for fields and outline-variant (#c4c7c5) for chips.
- [TOKEN] No `--on-sel` (text on `--sel-bg`). I use `--on-accent-bg`, but base uses `--text` on `--sel-bg`; tonal selection with coloured text needs per-hook overrides.
- [TOKEN] No `--dialog-radius`. `--r-xl` is shared with sidebar and drafts tray; M3 dialog is 28px, rail 24px. Used a literal 28px.
- [TOKEN] No token for dialog backdrop blur. base.css hardcodes `blur(40px)` on `[data-ui="dialog"]` and `blur(7px)` on scrim; `--blur: none` does not reach them. Flat themes must repeat both rules.
- [TOKEN] `--focus` needed one value for ring on tonal bg AND on white; fine in light and dark with Google blue.
- [TOKEN] Warn tile / banner / notice colours come from `--warn-bg` and `--warn`; dark-mode amber tile looked heavy. A separate `--warn-outline` would help.

## THEMING.md (wrong, silent, confusing)

- [DOC] Section 3 says "(2,336 elements)", fine, but screen list says `settings-ai` etc. use `settings`; real hook prefix for settings-appearance cards is `settings.appearance.themes.item.*` (works).
- [DOC] Section 4: `--on-accent` described as "text on `--accent-fill`". Base also uses it for the chat "me" bubble (`--tint-fill`). The doc should say "on `--tint-fill` and `--accent-fill`" so tonal themes know both must agree.
- [DOC] Section 5 rule 11 says hover "never transform" but says nothing about pressed ripple or elevation change; elevation via box-shadow works fine and is allowed.
- [DOC] Silent: `base.css` hardcodes backdrop blur on dialogs and scrim (see token item). Not mentioned in section 1/5 (rule 8 only mentions reduced transparency).
- [DOC] Silent: tabs have a bottom border you can colour. Silent: segmented `span` is the option element (no hook name given for the base rule).
- [DOC] Section 10 says other themes "style the inbox hooks"; the old gmail.css was inbox-only, and still produced 2 contrast failures on other screens. The "token-only theme gets a full app" claim holds only if `--on-accent` fits `--tint-fill`.
- [DOC] `--ai-btn-bg/-fg`: doc says base does NOT apply it; true, so every theme must add the `[data-variant="ai"]` rule. Easy to miss.
- [DOC] The doc does not list that `data-variant="approve"` is used with `data-prr` "Approve…" buttons in review header and that "Approve 6 eligible…" in bulk is `primary`, not `approve`. "Approve neutral" rule therefore applies only to the `approve` variant.
- [DOC] Section 7 "any screen name works": `settings-ai`, `settings-appearance` work; theme cards on settings-appearance do not render (see tool).

## Check tool

- [TOOL] Output paths: arg 3 is an outDir; without it everything goes to `screenshots/themes/` and collides with other themes' files in a shared run. Always pass an outDir.
- [TOOL] `settings-appearance` under check-theme shows "Theme 0": `switch.js` is replaced by a stub, so `prrTheme.list` is empty and theme cards (`theme-card`, `theme-swatch`, mode segmented, "In use" chip) are never rendered, measured or compared. I verified them with a scratch playwright script opening `?theme=gmail&mode=...` with the real switch.js.
- [TOOL] `--states` samples only 4 buttons, 3 nav items, 3 chips, 4 rows etc., and saves only one states PNG (inbox hover on a row). Toggles, segmented options, tabs of the second kind, findings, table rows, draft items, files rows beyond 2 are not forced.
- [TOOL] No disabled state forced; `[data-disabled]` opacity is measured only as-is.
- [TOOL] Contrast for `opacity`-faded text: unclear whether opacity is applied; `[data-disabled]` at .6 passed.
- [TOOL] Dialog screens (palette, shortcuts, confirm, ai-confirm) measure text only inside the dialog sensibly, but the blurred inbox iframe behind is large; slow and noisy. No option to hide the backdrop.
- [TOOL] Shared scratchpad: other agents may write the same filenames in the scratchpad dir. Use a unique subfolder (`gmail-work/`); my first log was overwritten by another agent's output.
- [TOOL] Chromium path: `findChrome` looks for `chrome-linux64`; a script of my own that assumed `chrome-linux` failed. Set `CHROME_PATH`.
- [TOOL] Side-by-side PNG is 2880x940 (scaled to ~2000 when viewed) so small text cannot be judged on it; use the per-mode 1440x900 files for look-and-fix.
- [TOOL] `--compare` printed 0 on every run, so it does not catch non-layout surprises like wrapping from a different font because fonts are not installed (Google Sans/Roboto absent; renders Noto Sans).

## Tips and tricks (for the next agent)

- [TIP] Order that worked: tokens first (light+dark), run all screens, read the log for failures, then hook rules by group (widgets, inbox, review, chat, bulk, dialogs, settings), then 3 look-and-fix rounds at 1440x900.
- [TIP] Contrast failures after a token change come from `--on-accent` / `--on-ok` mismatches. Run all 11 screens, not just inbox: the inbox passed while chat, confirm and bulk failed.
- [TIP] Build your own tokens for things the guide lacks (`--g-*`) and reference them in hook rules; keeps light/dark in one place.
- [TIP] Dark is a design: Google dark selection is #004a77-ish, not the vivid primary container (#0842a0). The vivid value looked loud on options, banners, nav and rows. For dark tonal primary, a pale #c2e7ff button with dark text reads as the single primary and separates from selection.
- [TIP] Hover = one 8% overlay colour for neutral things (rows, nav, tabs, palette items, segmented spans, table rows, chips, drafts), one accent overlay for outlined buttons, one red overlay for danger. Fewer colours, more consistent.
- [TIP] Add a hover rule for every list-like hook (files, clusters, palette items, options, theme cards, tabs); base has none.
- [TIP] Pitfall: `:focus-visible` rule with `border-radius` changes the radius of focused elements; keep it equal to the element's own radius or skip it.
- [TIP] Pitfall: `[data-ui="button"]` rules must be repeated per variant for hover AND active; a generic `:active` filter on outlined buttons looked wrong, use an overlay instead.
- [TIP] Pitfall: `color-mix(in srgb, var(--ai) 40%, transparent)` works in box-shadow for soft tinted outlines and is measured fine.
- [TIP] The AI rule needs auditing: grep base.css for `--ai` and `--bad` used outside their meaning (found two: inline-comment border, tile selected).
- [TIP] Real references: no screenshot of Gmail could be fetched (Wikimedia Commons has only logos and 2010-era boxes). Use the material-web repo (`tokens/versions/v0_192/_md-sys-shape.scss`, `_md-ref-palette.scss`) for shape and role structure. Do not spend time searching for screenshots.
- [TIP] Fonts: nothing Google is installed, so widths come from Noto Sans. Keep font stack with Roboto fallback; check `--block-fonts` is moot here.

## Sourced vs estimated

- Sourced: M3 shape scale (4/8/12/16/28/full), role structure, error #b3261e/#f2b8b5, state layer percentages, Google neutrals and blues listed in the file header (kept from the earlier version).
- Estimated: selected row #c2dbff, dark selection #004a77 / accent-bg #0f3b5c, dark row tints, all shadows, diff and syntax colours, status and AI hues, hover tints.

## Counts

Hooks 11, tokens 9, doc 9, tool 10, tips 11.
