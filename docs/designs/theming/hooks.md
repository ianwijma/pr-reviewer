# Theming reference: hooks

Back to [THEMING.md](../THEMING.md).

Contents: [Scheme](#scheme-and-hook-map-command) | [data-ui kinds](#data-ui-kinds) | [Tag selectors](#tag-selectors-base-still-uses) | [State attributes](#state-and-variant-attributes-never-classes) | [data-author](#data-author-who-wrote-it) | [data-surface](#data-surface) | [Selection model](#selection-model) | [Hook map](#hook-map-prefixes) | [Slots and pseudo-elements](#slots-and-allowed-pseudo-elements) | [App-only hook areas](#hook-areas-added-by-the-app-m2-m10)

## Scheme and hook map command

`data-prr="<where>.<region>.<part>[.<subpart>]"`: lowercase, dot path, hyphens inside words. First segment: `app` (shell shared by all screens) or the screen name. **Screen name = file name**: `inbox review chat bulk palette palette-theme shortcuts confirm ai-confirm settings settings-ai settings-repos settings-appearance states`. (Hook prefix for the three settings-* screens is `settings`.)

Every element on every screen has a hook (about 2,900 elements, enforced by `check-hooks.mjs`). Hooks never depend on a CSS class. `app.shell` carries `data-screen="<file name>"`, so you can scope a rule to one screen without `:has()`: `[data-screen="settings"] [data-prr="app.sidebar"]`. To scope the four settings screens at once: `[data-screen^="settings"]`.

**Get the exact hook list of a screen** (do this before writing screen rules). `--map` prints one line per unique hook with its `data-ui`, state attributes, `data-author` and `data-surface`:

```sh
node themes/tools/check-hooks.mjs --map review --out <scratch>/map-review.txt
node themes/tools/check-hooks.mjs --map review,chat --out <scratch>/map.txt
node themes/tools/check-hooks.mjs --map --out <scratch>/map-all.txt     # every screen
```

| Attribute | Meaning | Example selector |
|---|---|---|
| `data-prr` | location path, one per element | `[data-prr="app.topbar"]`, `[data-prr^="inbox.list.row"]`, `[data-prr$="diff.line"]` |
| `data-ui` | component kind, shared across screens | `[data-ui="button"]` |
| `data-text` | text role: `secondary`, `tertiary` | `[data-text="secondary"]` |

Suffix selectors (`$=`) let one rule serve review **and** chat: `[data-prr$="diff.line.sign"]`.

## data-ui kinds

| Group | Kinds |
|---|---|
| Controls | `button` `checkbox` `radio` `toggle` `field` `field-label` `search` `segmented` `segment` `stepper` `option` `tab` `nav-item` `palette-item` `keycap` `link` |
| Content | `chip` `avatar` `forge` `ci` `dot` `tick` `stat-add` `stat-del` `status-text` `warn-text` `syn` `match` `diff-mark` `code-block` `quote` `message` `ai-badge` |
| Containers | `card` `card-header` `panel` `panel-header` `tile` `theme-card` `theme-swatch` `list` `draft` `inline-comment` `inline-comment-footer` `subbar` `scroll` `table` `cell` |
| Overlays | `dialog` `dialog-header` `dialog-footer` `dialog-subbar` `scrim` |
| Feedback | `banner` `notice` `meter` `progress` `progress-fill` `empty` `skeleton` `field-error` |
| Charts | `chart` (an `svg`), `chart-grid` (grid and axis lines), `chart-line` (a series; tone `muted` = secondary series), `chart-dot` (a point; tone `solid` = the latest point). Metrics screen. |
| Diff | `gutter` (old number, new number and sign cells), `diff-mark` |
| Slots | `lights` (top-bar window-dots slot), `decoration` (top-bar layer) |

Kinds and what they replace:

| Kind | Where | Use it instead of |
|---|---|---|
| `segment` | every option of a `segmented` (review toolbar, chat engine, settings, theme-card mode) | `[data-ui="segmented"] span` |
| `cell` | table body cells, with `data-first` / `data-last` on the edge cells (row rounding) | `td`, `td:first-child`, `td:last-child` |
| `progress-fill` | the fill of `progress`, the review tabs bar, **and the bulk cluster bar segments**. Style the plain fill with `[data-ui="progress-fill"]:not([data-tone])`. The settings meter fill is **not** one: it is `option.meter.fill` (`[data-prr$="option.meter.fill"]`) | `[data-ui="progress"] > i` |
| `gutter` | diff line number and sign cells | `[data-prr$="diff.line.old-number"]` lists |
| `dialog-header` | header of confirm, ai-confirm, shortcuts, palette, palette-theme. **Not** `palette.input`: that is a search well (see data-surface) | five `*.header` hooks |
| `panel-header` | `review.findings.header`, `bulk.clusters.header`, `chat.drawer.header` | three header hooks |
| `empty` | empty list blocks (title, hint, optional button) | n/a, see `states.html` |
| `skeleton` | loading placeholder rows | n/a |
| `field-error` | error text under a field (pairs with `data-invalid` on the field) | n/a |
| `ai-badge` | the small "AI" mark inside the inbox **Start AI review** button (`inbox.bulkbar.action.ai-review.badge`). Base draws it as a `currentColor` outline (`inset 0 0 0 1px currentColor`, transparent fill), so it follows the button text colour on any primary. **Do not fill it purple.** The button itself is the solid primary in the theme accent | n/a |
| `lights` | `app.topbar.lights`, first child of the top bar. Zero width until the theme sets `--topbar-lights-w` | n/a |

## Tag selectors base still uses

A theme should target the kinds above instead; base keeps these for older themes: `a:where(:not([data-ui]))` (link colour; an `<a>` that carries a `data-ui` kind inherits), `[data-ui="segmented"] span`, `[data-ui="table"] th`, `td` (current and held table rows), `[data-ui="progress"] > i`, `[data-ui="stepper"] > [data-prr$="minus"]`. Hard rule 6 in THEMING.md still applies: no tags, classes or ids in your file. Do **not** write `a { color }`: use `[data-ui="link"]` or set `--link`.

## State and variant attributes (never classes)

| Attribute | Values | Used by |
|---|---|---|
| `data-current` | present | keyboard cursor, **one per list**: nav items (also top-bar nav), tabs, inbox row, review file, cluster, finding, palette item, table row, diff line, bulk step |
| `data-selected` | present | many allowed: inbox rows (ticked), `segment`, `option`, `tile`, `theme-card`, diff lines (add / del lines keep their tint: selection is the overlay `--diff-sel-layer` plus the bar `--diff-sel-bar`, see [tokens.md](tokens.md#diff-and-syntax)) |
| `data-checked` | present | `checkbox`, `toggle`, `radio` (the checked element itself) |
| `data-expanded` | present | inbox cluster rows and their toggle |
| `data-disabled` | present | `button`, `field`, `search`, `chip`, `option`, `tab`, `palette-item`, `segment`, `nav-item`, `checkbox`, `radio`, `toggle` |
| `data-focused` | present | static focus look: `button`, `field`, `search`, rows. Also `:focus-visible`, and `:focus-within` on search |
| `data-invalid` | present | `field` (pairs with a `field-error` text). Base draws an **outline** (`--invalid-ring`), not a box-shadow, so you do not need to repeat `[data-ui="field"][data-invalid]` in your file |
| `data-held` | present | held bulk members table rows |
| `data-highlight` | present | the highlighted post-order step in `confirm.post-order.list.step` |
| `data-alt` | present | every second row of a repeated list (zebra): inbox rows, bulk members rows, review findings, palette items, drafts, settings repos rows |
| `data-unread` | present | two inbox rows (pure hook; base paints nothing) |
| `data-first` `data-last` | present | first / last `cell` of a table row |
| `data-author` | `ai` or `me` | who **wrote** a content block. See the next section |
| `data-surface` | `panel` `well` | shared second kind. See below |
| `data-ai` | `findings clean running queued unreviewed` | **not** the AI marker: the inbox row's AI status only |
| `data-author-kind` | `human bot` | inbox rows |
| `data-risk` | `high med low none` | rows, findings, tiles, ai-dots |
| `data-forge` | `gh bb` | rows, `forge` badges |
| `data-ci` | `pass fail run` | rows, `ci` icons |
| `data-kind` | sidebar items `view repo section`; avatar `bot`; diff lines and marks `add del context hunk` | items |
| `data-status` | `added modified renamed` | review file status letters |
| `data-state` | `done current` | bulk steps, connect wizard steps (`connect*.steps.step`) |
| `data-syn` | `keyword string function comment` | `syn` tokens |
| `data-size` | `sm` | buttons |
| `data-variant` | button: `primary soft approve danger ghost ai text` (none = default; `text` = a button that looks like an underlined link, e.g. "Skip Bitbucket") | buttons |
| `data-tone` | see below | per kind |

`data-tone` per kind:

| Kind | Tones |
|---|---|
| `chip` | `high med low ai accent warn outline filter info` |
| `dot` | `warn bad` |
| `tile` | `warn` |
| `notice`, `status-text` | `bad ok warn` |
| `banner` | `info warn bad muted` |
| `inline-comment` | `ai` |
| bulk cluster bar segment (`progress-fill`) | `ok warn bad none` |
| blocking row `merge-blocked.gates.item`; failed or waiting post `confirm-progress.list.item` | `bad` (red tint, 4px left bar, filled marker; uses `--bad` and `--on-bad-fill`); `muted` (waiting, neutral marker) |

Which chip tone means what: `high/med/low` = risk, `ai` = AI content, `accent` = a count or selection hint, `outline` = neutral label ("Yours", "Built-in"), `filter` = a toggle-like filter, `info` = the "In use" chip, `warn` = an expiry or caution.

**`data-disabled="false"` is not disabled.** Some components (the command palette) set the attribute to `"false"` when the item is enabled. Base matches `[data-disabled]:where(:not([data-disabled="false"]))`; write your own disabled rules the same way (or `:not([data-disabled="false"])`), otherwise every palette item looks disabled. Disabled controls use the tokens `--disabled-bg` / `--disabled-fg`, never `opacity`.

**Disabled and variants.** `data-disabled` rules may need extra specificity to beat your own variant rules (a `[data-variant="ai"]` background wins over base's disabled look). Pattern: `[data-ui="button"][data-variant][data-disabled]`.

## data-author: who wrote it

`data-author="me|ai"` says who **wrote a content block**. It is a **selector hook only**: base paints nothing from it, except the chat message rules (`[data-ui="message"][data-author="me|ai"]`).

- **Always combine it with a kind**: `[data-ui="tile"][data-author="ai"]`, `[data-ui="draft"][data-author="ai"]`. A bare `[data-author="ai"]` also hits the chat bubbles and avatars and paints them too.
- **Controls never carry it.** Buttons use `data-variant="ai"`, chips and inline comments use `data-tone="ai"`.
- **On findings with a risk edge**: the left edge stays the **risk colour**. Show AI with a tint or background, not with the edge.

Elements that carry it (from the mock HTML; `check-hooks --map` is the truth):

| Value | Hook (kind) |
|---|---|
| `ai` | `review.findings.item` (tile), `review.findings.notice` (banner), `review.drafts.item` (draft), `review.viewer.ai-comment` (inline-comment), `review.files.file.ai-dot` (dot), `inbox.preview.summary`, `inbox.preview.airun`, `bulk.detail.summary`, `settings.ai.runs.notice`, `chat.drawer.message` (message, AI bubbles) and `chat.drawer.message.text` |
| `me` | `chat.drawer.message` (the user's bubbles), `review.header.reviewers.avatar` and `review.viewer.posted.avatar` (avatar) |

## data-surface

A second, shared kind next to `data-ui`. Base paints nothing from it; it lets one rule reach the same sort of region on every screen.

| Value | Meaning | Hooks |
|---|---|---|
| `panel` | floating or side framed region | `bulk.clusters`, `bulk.confirm`, `chat.drawer`, `inbox.preview`, `review.drafts`, `review.files`, `review.findings`, `review.viewer` |
| `well` | search or input well | `app.topbar.search`, `chat.drawer.composer.input`, `palette.input`, `shortcuts.header.search`, `states.disabled.search.*` |

`palette.input` is a **well**, not a dialog-header.

## Selection model

**Current** = keyboard cursor, one, moves with j/k. **Selected** = ticked, many. **Checked** = on the control. **Highlight / held** = special rows. Current wins when a row is both. The `confirm.drafts.item.checkbox` is always checked and has no state attribute (base paints it with `--check-bg`).

## Hook map (prefixes)

| Screen | Region | Hook prefix |
|---|---|---|
| all | Page | `app.body` `app.backdrop` `app.shell` `app.main` |
| all | Top bar | `app.topbar` -> `.decoration` `.lights` `.brand` (`.mark` `.name`) `.nav` (`.item` + `.label` `.key`) `.search` `.status` (`.github-rate` `.bitbucket-rate` `.sync` `.ai-jobs` `.theme-toggle` `.queue` `.prev` `.next`) |
| inbox, settings, settings-ai, settings-repos, settings-appearance, states | Sidebar (`app.sidebar`) | `.heading` `.tip` `.item` (`.label` `.count` `.key` `.forge`) |
| review, bulk, chat | Sidebar-like glass panels | `review.files`, `bulk.clusters` (take `--sidebar-fill`) |
| all with a hint bar | Hint bar | `app.hintbar` -> `.item` (`.key` `.label`) `.spacer` `.note` |
| inbox | Content | `inbox.content` (wraps list + preview), `inbox.center` (toolbar + next-up + list + bulk bar; clips its children), `inbox.toolbar`, `inbox.nextup` |
| inbox | List | `inbox.list` -> `.header` `.cluster` `.cluster-more` `.row` -> `.checkbox` (`.glyph`) `.forge` `.title` (`.repo` `.text`) `.author` `.size` `.risk` `.ci` `.ai` `.age` `.comments` |
| inbox | Bulk bar, preview | `inbox.bulkbar` (`.action.ai-review` with `.badge`), `inbox.preview` (`.header` `.body` `.section-title` `.airun` `.summary` `.reasons` `.finding` `.checks` `.actions`) |
| review | Header, tabs | `review.header` -> `.title-row` `.meta-row` `.action.*` `.branches` `.checks` `.reviewers` `.ai-status` `.stats`; `review.tabs` -> `.tab` `.progress` (`.bar` `.bar.fill`) |
| review | Files | `review.files` -> `.group` (`.step` `.title` `.count` `.note`) `.file` (`.status` `.name` `.viewed` `.ai-dot` `.added` `.comments`) `.filter` `.notice` |
| review | Viewer | `review.viewer` -> `.toolbar` `.file-header` `.diff` (`.line` + `.old-number` `.new-number` `.sign` `.code`) `.ai-comment` (`inline-comment`) `.thread` (`inline-comment`) `.posted` (`inline-comment`) |
| review | Findings, drafts | `review.findings` -> `.header` `.engine-row` `.filters` `.list` `.item` (`tile`) `.notice` `.rejected` `.footer`; `review.drafts` -> `.title` `.list` `.item` (`draft`) `.discard` `.submit` |
| chat | | `chat.header` `chat.file-header` `chat.diff` `chat.drawer` -> `.header` `.context` `.engine-note` `.messages` `.message` (`.author` `.activity` `.text` with `.code` and `.code-block`) `.composer` (`.suggestions` `.input` `.footer`) |
| bulk | | `bulk.clusters` -> `.header` `.item` (`.bar` `.bar.segment` `.title` `.meta` `.status` `.kind`); `bulk.detail` -> `.header` `.steps` `.step` `.summary` `.representative` `.sampling` `.members` (`.table` `.row` `.cell`); `bulk.confirm` -> `.rule` `.targets` `.held` `.comment` `.actions` |
| dialogs | | `palette.*` `palette-theme.*` `shortcuts.*` `confirm.*` `ai-confirm.*`, each with `.scrim` `.stage` `.dialog` `.header` `.body` `.footer` |
| settings | | `settings.content`; `settings.accounts.*` `settings.ai.*` `settings.repos.*` `settings.appearance.*` -> cards (`.header` `.body`), `.option` (`.text` `.hint` `.toggle` `.meter` `.value`), `.themes.item` (`.preview` `.name` `.source` `.mode` `.use`; a `theme-card`, not a `tile`) |
| states | | `states.disabled` `states.empty` `states.loading` `states.error` `states.focus` `states.scrollbars`, each a `card` |
| connect | | `connect`, `connect-repos`, `connect-ai` (first run, 3 steps): `.steps` `.step` (`.number` `.label`), forge cards, footer actions |
| merge, bulk dialogs | | `merge`, `merge-blocked`, `bulk-confirm`, `bulk-run`: dialogs over the inbox (same pattern as `confirm`). `bulk-run.progress.bar.segment` takes `data-tone` `ok` / `bad`; tables use the generic `table` / `cell` rules (`tr[data-current]`, `tr[data-held]`) |
| panels | | `ai-jobs` (`.panel` `.drawer`), `metrics` (cards, `.precision.bar`), `audit` (table), `banners` (banner list, stale marker) |
| settings tabs | | `settings.review.*` `settings.keyboard.*` `settings.disclosure.*` `settings.data.*` |
| PR review tabs | | `review-overview`, `review-conversation`, `review-checks` share the family `review.` with the Files tab (`review.header.*`, `review.tabs.*`, `review.drafts.*`); tab bodies are `review.overview.*`, `review.conversation.*` (timeline `event`, `thread`, `posted`), `review.checks.*` (`table`, `summary`), `review.evidence.*`. `check-hooks` maps `review-*` to `review.` |
| submit progress | | `confirm-progress`: dialog over `review` (same pattern as `confirm`): `.summary.bar`, `.list.item` (`.icon` `.title` `.detail` `.state` `.retry`) |
| inbox | Toolbar, states, snooze (M1 app) | `inbox.toolbar` -> `.search` (`.input` `.key`) `.filter` `.filter-clear` `.group-label` `.group-value` `.sort-label` `.sort-value` (`.menu` `.menu.item`) `.stale` `.spacer`; `inbox.list.scroll` (virtual rows); `inbox.list.state` -> `.loading` (`.row`, `skeleton`) `.empty` (`.title` `.hint` `.action`) `.error` (`.title` `.message` `.action`); `inbox.snooze` (popover, `card` `raised`) -> `.item` |
| connect (M1 app) | | `connect`, `connect-repos`, `connect-ai`: `.panel` `.steps` (`.step` `.counter`) `.body` `.footer` (`.skip` `.back` `.next` `.finish`, each with `.key`). Step 1 `connect.github` (`.header` `.token` `.help` `.needed` `.extra` `.result` (`.row` `.login` `.host` `.scopes` `.missing` `.optional` `.warning`) `.error` `.save-error`), `connect.bitbucket` (disabled card, same parts), `connect.storage`. Step 2 `connect-repos` -> `.layout` `.list` (`.header` `.search`) `.loading` `.error` `.empty` `.groups` `.group` (`.title` `.repo` + `.checkbox` `.forge` `.name` `.meta`) `.summary` (`.list` `.row` `.note` `.error`). Step 3 `connect-ai.engines` (empty box) `.welcome` |
| palette (M1 app) | | `palette.scrim` `.stage` `.dialog` `.title` `.input` (`.query` `.shortcut` `.close-key`) `.context` (`.badge`) `.list` `.group-title` `.item` (`.icon` `.label` `.match` `.ref` `.forge` `.badge` `.keys`) `.empty` `.footer` (`.item` `.close`, each with `.key` `.label`) |
| shortcuts (M1 app) | | `shortcuts.scrim` `.stage` `.dialog` `.header` (`.title` `.scope` `.context` `.search` `.spacer` `.close-key`) `.groups` -> `.group` (`.title` `.rows` `.row` + `.label` `.keys` `.later`) `.empty` `.footer` (`.search` `.close`) |
| settings (M1 app) | | `settings.content` (with `data-tab`); `settings.accounts` -> `.connected.account` (`.forge` `.name` `.host` `.token` `.scopes` `.status`) `.add` `.storage`; `settings.repos` -> `.watched` (`.header` `.body` `.item` + `.forge` `.name` `.open` `.remove` `.empty`) `.picker` (`.filter` `.list` `.group` `.item` `.actions`); `settings.appearance` -> `.themes.item` (`.preview.frame` `.mode.option` `.use` `.source`) `.folder` `.guide`; `settings.keyboard.<group>` -> `.row` (`.label` `.keys` `.later`); `settings.<slug>` empty "later" box for ai, review, disclosure, data, repos.checkout, repos.rules (`.header.title` `.body.text`) |
| app shell (M1 app) | | `app.topbar.status.github-rate` (`.dot` `.label` `.popover` -> `.title` `.remaining` `.reset` `.note`), `.sync`, `.theme-toggle` (`.label` `.key`), `app.topbar.nav.item.key`, `app.hintbar.item`, `app.error` (`.title`), `app.header`; dev `preview.card.*` |
| banners (M1 app) | | `app.banners` -> `.item` (`.title` `.text` `.body` `.actions` `.actions.main`), `data-ui="banner"`, `data-tone` per kind (token-invalid, rate-limited, offline, sso-required) |
| review (M2 app) | Header, tabs | `review.header` also has `.updated` (button), `.risk`, `.mode`, `.draft`, `.state`, `.forge`, `.ref`, `.author`, `.mergeable`, `.reviewers` (`.item` `.avatar` `.name` `.state` `.none`); `review.tabs.tab` -> `.label` `.count` `.key`; `review.body` and `review.grid` wrap the active tab. Top bar on review: `app.topbar.status.queue` `.prev` `.next` (disabled, later) |
| review (M2 app) | Files, viewer | `review.files` -> `.mode` (`.switch` `.option`, Folder / Concern, the selected one has `data-selected`) `.folder` `.group` `.file` (+ `.viewed` `.status` `.name` `.added` `.removed` `.comments` `.note`) `.filter` (`.input` `.key`) `.notice` (`.key` `.text` `.action`) `.empty`; `review.viewer` -> `.toolbar` (`.layout` `.range` `.whitespace` `.noise` `.continuous`, each option or chip with `.key`) `.range-notice` `.paging-notice` `.notice` (`.title` `.hint` `.action`) `.file-header` (`.dismissed`) `.outdated` (`.thread`) `.diff` (`.view` wrapper, `.layer` scroll layers and `.file` per-file `diffs-container`, both built by `@pierre/diffs` and tagged in `DiffView`) |
| review (M2 app) | States | `review.state.loading` (`.rows` `.row`) `.error` (`.title` `.message` `.action`) `.not-found` (`.title` `.hint` `.action`) `.empty` `.noise` (`.title` `.hint` `.action`) |
| review (M2 app) | Threads, markdown | Thread box (viewer, conversation, outdated): `<prefix>.head` (`.avatar` `.author` `.time` `.outdated`) `.body` (`.markdown`, `.empty`) `.disclosure` `.footer` (`.reply` `.resolve`, disabled) `.toggle` `.more`. Markdown is rendered with `<prefix>.markdown` plus hooked `p` `a` `code` `pre` `ul` `ol` `li` `blockquote` `table` elements; images become links |
| review (M2 app) | Overview, conversation, checks, evidence, drafts | `review.overview` -> `.description` (`.header` `.body` `.markdown` `.empty`) `.summary` `.risk` `.intent` (AI intent check, see the Guided order row) `.issue` (`.item` `.link` `.ref` `.title` `.state`); `review.conversation` -> `.header` `.event` (`.lane` `.icon` `.head` `.author` `.time` `.text` `.box` `.commits` `.commit` `.file` `.line` `.outdated`) `.comment` (`.body` `.disclosure` `.actions`, disabled) `.thread`; `review.checks` -> `.header` `.summary` `.table` (`.head` `.row` `.cell` `.icon` `.link` `.required`) `.empty`; `review.evidence` -> `.header` `.body` `.sources` `.tests` `.note` (the "Gap" warning); `review.drafts` (empty tray, disabled actions) |
| Bitbucket (M4 app) | App shell, inbox | `app.topbar.status.repo-cap` (per-forge repo cap text, next to the rate chip); `app.topbar.status.bitbucket-rate` takes the same parts as `github-rate`. Forge logos use `app.sidebar.item.forge`, `inbox.list.row.forge`, `audit.table.forge` |
| Bitbucket (M4 app) | Credentials form | Shared `BitbucketForm` under `connect.bitbucket` and `settings.accounts.connected.account.bitbucket`: `.email` (`.label` `.input` `.input.value`) `.token` (`.label` `.input` `.input.value` `.input.spacer` `.test`) `.help` (`.link`) `.needed` (`.scope`) `.write-note` `.result` (`.row` `.tick` `.login` `.nickname` `.host` `.workspaces` + `.label` `.none` `.item`) `.error` (`.title`) `.save-error` (`.title` `.text`). Settings card also `.needed.scope`, `.token.replace` |
| Bitbucket (M4 app) | Settings repos | `settings.repos.picker.forge` (`.title`) and `settings.repos.watched.forge` (`.header` -> `.title` `.count` `.cap`; `.empty`): one group per forge, with `data-forge="gh|bb"` |
| Bitbucket (M4 app) | Review | `review.conversation.reply` (native PR-comment reply: `.head` `.author` `.time` `.body` `.disclosure` `.actions`) and `review.conversation.comment.reply-box`; `review.header.more.menu.withdraw-verdict` (inline confirm: `.text` `.actions` `.yes` `.no` `.error`); `review.viewer.patch-loading` (`.row`) and `review.viewer.patch-error` (`.title` `.action`) for lazy per-file patches; `confirm.post-order.list.step.note` |
| Bitbucket (M4 app) | Tasks tab | `review.tasks` (decision 102, variant B; hooks as `docs/designs/review-tasks.html`): `.header` (`.title` `.open` `.resolved` `.spacer` `.new` `.new.key`), `.body` (scroll), `.error` (`.text` `.retry`), `.list`, `.composer` (`.header` -> `.title` `.kind` `.spacer` `.key`; `.context` -> `.text` `.unlink`; `.input` -> `.input.field`; `.actions` -> `.create` / `.save` (`.key`) `.cancel` `.spacer` `.note`; `data-link="comment|pr"`, `data-mode="edit"`), `.item` (`data-state` `data-link` `data-current` `data-saving`; `.check` (`.check.mark`) `.text` `.actions` -> `.resolve` `.reopen` `.edit` `.delete` (each with `.key` where a key exists); `.meta` -> `.avatar` `.who` `.kind` `.link` `.saving`; `.quote`), `.confirm` (`.text` `.actions` -> `.delete` `.cancel` `.cancel.key`), `.resolved-toggle` (`.arrow` `.label` `.spacer` `.show`), `.resolved-list`, `.empty` (`.title` `.hint` `.action` `.action.key`). Tab: `review.tabs.tab.count` as a `warn` chip with the open count on the Tasks tab. Timeline: `review.conversation.event.task` and `.kind` (task created / resolved). Comment actions: `review.conversation.comment.actions.task`, `review.conversation.reply.actions.task`, `review.conversation.thread.footer.task` and the same under `review.viewer.thread.footer.task` ("Create task", `.key`). Grid: `review.grid` with the `tasks` modifier class. Header: `review.header.mergeable.warn` ("N open tasks", `data-ui="warn-text"`, only above zero). Comment with its tasks: `review.conversation.event.tasks` (the "N task" chip in the event head) and the linked list `review.conversation.comment.tasks` / `review.conversation.thread.tasks` -> `.item` (`.check` `.check.mark` `.text` `.spacer` `.link` = "Go to task") |
| Local tags (M4 app) | Inbox, review header, popover | Hooks as `docs/designs/tags.html` (decision 101). Inbox row: `inbox.list.row.tags` (`.tag` `.label` `.more`), each chip has `.glyph` / `.text` inside (`.tag.glyph`, `.tag.text`, `.label.text`) and the label dot is `.label.dot` (the dot colour is the forge's raw colour in the custom property `--lc`, not a theme token). Toolbar: `inbox.toolbar.filter-tag` (chip, `Tag: N` when active). Filter popover `tags.filter`: `.input` (`.input.field` `.input.glyph`), `.list`, `.item` (`.checkbox` `.checkbox.glyph` `.chip` `.label` `.count`), `.empty`, `.footer` (`.item` `.clear`). Review header: `review.header.tag-row` -> `.label` `.tag` `.add` (`.add.key`) `.sep` `.label-chip`. Popover `tags.popover` (`data-ui="dialog"`): `.header` (`.title` `.ref` `.spacer` `.key`), `.input` (`.input.field` `.input.glyph` `.input.count`), `.error`, `.note`, `.group-title` (`.spacer` `.note`), `.list` (scroll), `.item` (`data-current`, `data-tag`; `.checkbox` with `data-checked` / `data-mixed` and `.checkbox.glyph`; `.chip` and its `.match`; `.count`; `.actions` = the "⋯" button, visible on hover or on the current row), `.item-create` (`.icon` `.label` `.chip` `.key` `.key.cap` / `.note` when disabled), `.more` (`.arrow` `.text`), `.labels` (`.chip`, GitHub only), `.empty` (`.title` `.hint` `.key`), `.footer` (`.item` `.item.key` `.item.note`). Manage (decision 106): `.menu` (`.item` `.item.label` `.item.keys` `.item.key`), rename in the row `.rename` (`.glyph` `.value` `.count`, `data-invalid`), `.delete-confirm` (`data-ui="notice"`, `.text` `.chip` `.count` `.actions` `.cancel` (`.key`) `.confirm` (`.key`)) |
| AI engines (M5 app, WP11) | Connect step 3 | `connect-ai.engines` -> `.item` (`data-engine` `data-selected`; `.radio` `.info` `.name` `.badge` `.detail` `.state` `.warning` `.code` `.actions` `.docs` `.recheck` (`.key`)) `.error` (`.title`) `.select` (`.label` `.options` -> `.option`, `data-ui="segment"`) `.help`; `connect-ai.summary.row.badge` (AI chip: the only AI-coloured part of the step) |
| AI engines (M5 app, WP11) | Settings > AI engines | `settings.ai.engine` -> `.header` (`.title` `.spacer` `.recheck` (`.key`)) `.body` `.select` (`.label` `.options` -> `.option`) `.help` `.item` (`data-engine` `data-selected`; `.radio` `.info` `.name` `.badge` `.detail` (`.checking` while the engine check runs) `.state` `.warning` `.code` `.model` (`.label` `.select` (`.option`))); `settings.ai.runs` -> `.header` `.body` `.notice` (`.key`, `data-author="ai"`) `.verify` / `.handover` / `.mcp` (each `.text` `.hint` (`.code`) `.toggle`; verify toggle is disabled until M6) `.concurrent` (`.text` `.select` (`.option`)); `settings.ai.limits` -> `.header` `.body` `.help` and four rows `.review-turns` `.review-minutes` `.chat-turns` `.chat-minutes` (each `.text` `.input` `.unit`); `settings.ai.loading` (`.body` `.text`). Toggles are `data-ui="toggle"` with `role="switch"`, `data-checked`, `data-disabled` |
| AI engines (M5 app, WP11) | Settings > Repos | `settings.repos.ai-rules` (decision 126): `.header` (`.title` `.badge`) `.body` `.help` `.empty` `.item` (`data-forge` `data-alt`; `.forge` `.name` `.spacer` `.path` (input) `.toggle`) |
| Path rules (M6 app, WP9) | Settings > Repos | `settings.repos.rules` (decision 142; one card per watched repo, `data-forge`): `.header.title` "Path rules for <repo>"; `.body` -> `.sensitive` (`.label` `.globs` (`.item` chip with `title` = raw glob, `.item.remove` button; `.add` chip button; `.input` shown while adding) `.reset` button "Reset to defaults"). `word:auth` shows as "auth (word)" |
| Verify note (M6 app, WP9) | PR screen findings rail, diff | `.verify-note` (decision 143): under the header of the rail card (`review.findings.item.verify-note`) and first in the inline body (`review.viewer.ai-comment.verify-note`); secondary text, 2-line clamp, full text in `title`; absent without a note |
| AI engines (M5 app, WP11) | Banners | `app.banners.item` with `data-kind="aiEngineMissing"` (`data-tone="warn"`; actions `.settings` link, `.main` Re-check) and `data-kind="aiLimit"` (`data-tone="warn"`; action `.main` links to AI jobs); title and body as for the other banners |
| Update notice (M10 app, WP9b) | Banners, Settings > Data | `app.banners.update` (`data-ui="banner"` `data-tone="info"` `data-kind="update"`, next to `app.banners.item`) -> `.text` (`.title` `.body` `.notes` link) `.actions` -> `.install` (primary) `.skip` `.later` for a new version; `.restart` (primary) `.later` after the install; no buttons while it says "Restarting prr". Settings > Data: `settings.data.updates` (`.header.title`, `.item` -> `.text` `.hint` `.toggle` (a `role="switch"`), `.version` -> `.number` `.command`, `.error`) |
| AI confirm (M5 app, WP12) | `ai-confirm` dialog (inbox bulk bar, `Shift+I` on the PR screen, Run again in the jobs drawer) | Hooks as `ai-confirm.html`, plus: `ai-confirm.title` (sr-only dialog title); `.engine.row` (engine control + model select) `.engine.model` (native select, `data-ui="select"`) with `.model.option`; `.prs.list.item.secrets` (`data-ui="notice"` `data-tone="warn"`, one per PR with hits; no value, only paths) with `.title` `.text` `.files`; `.reviewed` -> `.label` `.list` `.item` (`.tick` native `data-ui="checkbox"`, `.ref` `.title` `.spacer` `.action`) for PRs already reviewed at their head ("Run again" tick); `.error` (`data-tone="bad"`) with `.title` `.message`; `.footer.problem` (engine cannot run, replaces `.footer.note`). After start the body is `.result` -> `.label` `.facts` `.queued` `.skipped` (each `.label` `.value`) `.list.item` (`.ref` `.spacer` `.reason`) and the footer has `.jobs` (Open AI jobs) and `.close` (with `.key`) instead of `.cancel` / `.start` |
| AI jobs (M5 app, WP12) | `ai-jobs` panel and drawer | Hooks as `ai-jobs.html`, plus: `ai-jobs.header.pause` (label flips to Resume queue); a fourth `ai-jobs.summary.item` (Uses today: "N runs today", no cap); `ai-jobs.table-wrap` (scroll wrapper of the table); `ai-jobs.table.error` (`data-tone="bad"`; `.title` `.message` `.action`) `ai-jobs.table.empty`; `ai-jobs.table.row` carries `data-current` and `data-job`; `ai-jobs.table.retry` on failed / cancelled rows; drawer: `ai-jobs.drawer.header.close-key` is a button, `ai-jobs.drawer.counts` -> `.masked` `.dropped` (chips), `ai-jobs.drawer.context.empty`, `ai-jobs.drawer.stream.empty` (-> `.text`, "Logs are not kept after a run." after a restart, decision 125), `ai-jobs.drawer.footer` -> `.cancel` (with `.key`) `.retry` `.run-again` |
| Inbox bulk bar (M5 app, WP12) | `inbox.bulkbar` | `inbox.bulkbar.action.ai-review` is live (selection or whole list); `inbox.list.row.checkbox` is a clickable `data-ui="checkbox"` (`data-checked` when ticked) with `.glyph` |
| Inbox bulk (M7 app, WP5) | `inbox.bulkbar`, `inbox.list` | Bulk bar buttons `inbox.bulkbar.action.done` / `.snooze` / `.tag` (with `.key`) / `.approve` / `.request-changes` / `.comment`, disabled until a row is ticked; no Merge. `inbox.bulkbar.hint` is the short status line (for example "This PR is not in a cluster"). Header checkbox "select all visible": `inbox.list.header.checkbox` (`data-checked`, `aria-checked` `mixed` when some rows are ticked) with `.glyph`. Row cluster badge `inbox.list.row.title.cluster` (`title` lists every cluster) -> `.text` (first cluster title), `.more` (`+N`). Group by Cluster: toggle chip `inbox.toolbar.group-value` (`aria-pressed`); group heading `inbox.list.cluster` (`data-cluster` = cluster id or `none`) -> `.badge` `.title` `.meta` `.spacer` `.key`. A row is listed under each of its clusters; PRs in none go under "Not in a cluster". Keys `x` (tick) and `c` (open the cluster) are live in the inbox. Group headings also carry `.toggle` (chevron button, `aria-expanded`; heading has `data-expanded` while open), `.action` (Review as group…, with `.action.key` `⇧G`) and `.state` (open); `inbox.list.cluster-more` (`data-cluster`) -> `.indent` `.label` `.spacer` `.key` `.action` (see all N) shows after the first 4 rows of a bigger group. Key `⇧G` opens the focused row's first cluster. The header checkbox edge uses `--text-3` (unchecked) so it shows on dark themes. |
| AI chat (M5 app, WP14) | PR screen chat drawer (fixed over the findings rail) | Hooks as `chat.html`, plus: `chat.drawer.header` -> `.clear` (Clear chat button) `.close-key` (the Esc keycap, a button); `chat.drawer.sessions` -> `.item` (`role="tab"`, `data-selected` on the open session; one per engine session, decision 133) `.new`; `chat.drawer.context` -> `.remove` (the x inside a selection or finding chip) `.model` (native select, `data-ui="select"`) with `.model.option`; `chat.drawer.messages` -> `.empty` `.error`; `chat.drawer.message` -> `.selection` (L40-58 label on a user message), the Markdown parts of `.message.text` (`.paragraph` `.list` `.item` ...), `.message.duration` (the "· streaming…" label next to the author while an answer runs), `.message.text.status` (inline "Draft saved" note after Make draft), `.message.text.actions` -> `.draft` (Make draft) `.copy`; `chat.drawer.composer.suggestions.item` are buttons; `chat.drawer.composer.footer` -> `.usage` ("This chat: est. $0.01") `.spacer` `.stop` (shows only while an answer runs) `.send` (with `.key`). No disclosure line in the drawer: nothing is posted from it |
| AI findings (M5 app, WP13) | PR screen findings rail | `review.findings` as `review.html`, plus: `.engine-row.start` is a live button that opens the AI confirm for this PR (same as `Shift+I`; `.key` inside; disabled on a closed PR); `.header.count` reads "N open"; `.header.key`; `.filters.severity` and `.filters.status` (native selects, `data-ui="field"`, with `.option`) `.filters.verified` (live toggle, `aria-pressed` and `data-selected` when on, M6); `.rejected` (`N finding(s) rejected by verify pass ·`, only when the verify pass rejected any) with `.rejected.action` (button "show" / "hide"); `.entry` (wrapper of one card); `.loading` (`.row`) `.error` `.empty` (`.title` `.hint`) `.action-error`. Card `.item` (`tile`, `data-risk` `data-current` `data-alt` `data-author="ai"` `data-status` `data-finding-id`) -> `.header` `.severity` `.category` `.not-in-diff` `.outdated` `.file` `.spacer` `.verified` (`data-verified="valid"` "✓ verified", `"unsure"` "unverified", `"invalid"` "rejected" when shown; absent when not checked; also on the inline `.ai-comment`) `.title` `.location` `.body` `.confidence` `.warning` (`data-ui="notice"` `data-tone="warn"`; `.text` `.confirm` `.cancel`) `.actions` -> `.accept` `.edit` `.ask` `.reopen` `.accepted` `.dismissed` (each button with `.key`) and `.dismiss` (`.button` `.button.key` `.menu` (`role="menu"`) `.menu.reason` `.menu.other` (`.note` field, `.confirm`)) |
| AI findings (M5 app, WP13) | Diff, file top | `review.viewer.ai-comment` (`inline-comment` `data-tone="ai"` `data-author="ai"` `data-finding-id` `data-status` `data-current` `data-placement` `line`/`top`) -> `.header` `.badge` `.severity` `.not-in-diff` `.outdated` `.file` `.title` `.spacer` `.confidence` `.verified` `.body` (`.location` for top placement, `.markdown`, `.body.quote`) `.warning` (`.text` `.confirm` `.cancel`) `.footer` -> `.accept` `.edit` `.ask` `.reopen` `.accepted` `.dismissed` `.dismiss` (as the card) `.error`; `review.viewer.file-findings` (wrapper of the findings at the top of the current file) |
| AI findings (M5 app, WP13) | Drafts, overview, secrets | AI drafts: `review.viewer.draft.origin` reads "AI-accepted", `review.viewer.draft.outdated` and `review.drafts.row.outdated` (`data-ui="notice"` `data-tone="warn"`, the outdated warning of decision 118), `review.drafts.row.source` reads "AI-accepted". Overview AI card `review.overview.summary` -> `.header` (`.badge` `.title` `.spacer` `.outdated` `.run`) `.body` (`.markdown` or `.empty`). Secrets warning `review.secrets` (`data-ui="banner"` `data-tone="warn"`) -> `.text` -> `.title` `.note` `.list` `.item` (`.kind`); never shows a value |
| Risk and queue (M6 app, WP2) | inbox, review, top bar | `inbox.list.row.risk` is a chip (`High` / `Med` / `Low`, `data-tone` `high` `med` `low`, `title` = reasons) or a `—` span when the PR has no score; the row `data-risk` is `high` `med` `low` `none`; `inbox.toolbar.filter` Risk is live; `inbox.toolbar.sort-value.menu.item` has `Risk + age` first; `inbox.nextup` shows the next reviewable PR (`.target.ref` `repo #n`, then ` · <Tier> risk`), reads `Nothing left to review` and gets `data-disabled` when there is none; `review.header.risk` reads `<Tier> risk` (`data-tone`, `title` = reasons); `review.overview.risk` -> `.header` (`.title` `.chip`) `.body` `.list` `.item` (`data-kind`; `.chip` `.text`) `.body.empty` `.body.note` (replaces the empty box); `app.topbar.status.queue` reads `<i> of <n> in queue`, `.prev.button` and `.next.button` are live (disabled at the ends); the chip and both buttons are absent when the PR was not opened from a list |
| Draft with AI (M6 app, WP5) | Submit dialog | `confirm.summary.draft-ai` is a live button (`data-variant="ai"`, `data-state` `idle` or `drafting`; reads `Drafting…` and is disabled while the run is queued or running; disabled with the engine problem in `title` when the saved engine cannot run). The result fills the empty summary box, or is appended after a blank line; it is never posted by itself. `confirm.summary.error` (`data-ui="notice"` `data-tone="bad"`, `role="alert"`) sits under the box and shows the run's error. The AI jobs panel kind reads `Draft text` |
| Checkout mode (M8 app) | Review, chat, confirm, jobs, Settings > Repos and Data | Mode chip: `review.header.mode` reads `Checkout` (`data-tone="low"`) or `API only` (`data-tone="outline"`), `title` = the tooltip with the reason; `chat.drawer.context.item` reads `Checkout: yes` / `Checkout: no`; `ai-confirm.facts.item.value` reads `Checkout (worktree)`, `API only, no checkout` or `Checkout for N of M`; `ai-jobs.table.cell` (Mode column) and `ai-jobs.drawer.meta.item` read `Checkout` / `API only`. Banner `review.checkout-banner` (`data-ui="banner"` `data-tone="info"`, `role="status"`, as `banners.list.checkout`) -> `.text` (`.title` `.body`) `.actions` (`.dismiss` `.main` = Set up checkout, a link to Settings > Repos); between the header and the tab body, only when the PR is API-only and not dismissed. Settings > Repos card `settings.repos.checkout` (as `settings-repos.html`): `.header` (`.title` `.badge` `.spacer` `.off` `.toggle` `.on`) `.body` `.help` `.list` (`data-ui="list"`) -> `.item` (`data-forge`) -> `.row` (`data-alt`; `.forge` `.name` `.spacer` `.detected` (button "Use <path>") `.path` (input, placeholder "no path set") `.sparse` `.mode` (chip, `title` = reason)) and `.error` (`data-ui="notice"` `data-tone="bad"`, the server's reason); `.list.empty`; `.option` (`.text` `.hint` `.value` = the cleanup select, `.value.option`). Settings > Data (worktree rows only): `settings.data.column` -> `.db` (`.header.title`, `.body`, `.part` (`.label` `.size`), `.paths.worktrees`) and `.actions` (`.header.title`, `.body`, `.item` (`.text` `.hint` `.button`), `.result`, `.error`) |
| Guided order (M6 app, WP10) | review tree, viewer, overview, settings | `review.files.group.step` (the concern number) exists only on concern groups, whose `.title` is the concern text (folder groups keep the mono path); the last concern-mode groups read `Other` and `Generated and lock files` (no step); `review.files.mode.option` Folder / Concern are live, the selected one has `data-selected` (Concern shows a `title` hint and the tree stays by folder while no summary for this head lists files per concern); `review.viewer.file-header.position` reads `File n of m` and, in a concern group, ` · concern k: <concern>`; `review.overview.intent` -> `.header` (`.badge` `.title`) `.body` `.result` (`.row` -> `.verdict` chip, `data-tone` `low` Matches description / `med` Does more than described / `outline` Unclear; `.text` the note), absent when the summary has no intent; `settings.review.diff` -> `.header` `.body` `.order` (`.label` `.options` -> `.option` radio, `data-selected`; `.help`) |
| Bulk dialog (M7 app, WP6) | `bulk-confirm` form phase, `bulk-run` running and result phase (`BulkDialog`, `data-phase` `form` or `run` on the dialog) | Hooks as `bulk-confirm.html` and `bulk-run.html`, plus: `bulk-confirm.content`, `.loading`, `.error` (preview or start refused), `.targets.empty`, `.targets.table.risk-none`, `.excluded.none`, `.comment.input.text` (the shared comment textarea) `.comment.input.disclosure`, `.posts.none`, `.typed.input` (the typed confirm field, only above 10 targets; `.typed.label.code` then holds the phrase `approve N` / `request changes N` / `comment N`). The run button `bulk-confirm.footer.run` has `data-variant="primary"` for Request changes and Comment and is neutral (no variant) for Approve (decision 39). Run phase: `bulk-run.content` (`data-state` `running` `finished` `interrupted`), `.header.unknown` (chip "N to check"), `.interrupted` (`data-ui="notice"` `data-tone="warn"`: `.title` `.text`), `.error`, `.held.item`, `.results.table.row` (`data-state` = item state), `.results.table.result.check` (Check button, only on `unknown` rows). Chip tones in the result column: `low` posted, `high` failed, `med` unknown, `outline` waiting or posting |
| Audit bulk retry (M7 app, WP6) | `audit.header` | `audit.header.retry` is a small button "Retry bulk-NNNN", shown while the Bulk run filter names a run with failed or unknown items; it opens the `bulk-run` dialog for that run |
| Metrics (M9 app) | `metrics.content` | Hooks as `docs/designs/metrics.html`, minus the Export button (decision 195). `metrics.content` carries `data-state="stale"` while a new period or filter loads over the old data. `.toolbar` -> `.title` `.period` (`.option`, `data-selected`) `.key` (`[` `]`) `.forge` and `.repo` (`.label` `.select` `.option`, native selects in a filter chip) `.spacer` `.range`. `.tile` -> `.label` `.value` `.delta`. `.trend` and `.depth` (cards: `.header` `.body`) hold `.legend` (`.item` `.item.swatch` `.item.swatch.line` `.item.label`, trend only) and `.chart` (`data-ui="chart"`) -> `.frame` `.viewport` `.canvas` (Recharts wrappers, tagged at run time) `.tooltip-frame`; svg shapes use `chart-grid`, `chart-line`, `chart-dot`. Tooltips: `.trend.tooltip` (`.day` `.p75` `.p50`), `.depth.tooltip` (`.title` `.ref` `.time` `.depth` `.comments`; comments per 100 lines, decision 194). `.precision` -> `.rows` `.cat` `.engine` `.bar` (`meter`) `.bar.fill` `.value` (`.n`) `.gap`, `.alarm` (`data-ui="warn-text"`, over 70 % dismissed, decision 193), `.none`. `.reverts` -> `.summary` (`.value` `.text`) `.list.item` (`.forge` `.ref` `.title` `.spacer` `.kind` `.other` `.when`, `data-kind` revert or fixup) `.window-title` `.window.item` (`.forge` `.ref` `.title` `.spacer` `.when`). States: `.loading.tile` (`.label` `.value` `.delta`) and `.loading.card` (`.header.title` `.body.row`) with `data-ui="skeleton"`; `.state.empty` (`data-ui="empty"`; `.title` `.hint`); `.state.error` (`data-ui="notice"` `data-tone="bad"`; `.title` `.message` `.action`) |
| top nav | | `app.topbar.nav.item` now has six items on every screen: Inbox, Bulk, AI jobs, Metrics, Audit log, Settings (decision 58) |

This table is a map, not the truth. **The truth is `check-hooks --map <screen>`.**

Dialog screens (palette, shortcuts, confirm, ai-confirm) show the inbox in an iframe behind the dialog. The scrim blurs it.

## Slots and allowed pseudo-elements

Structure fixes their position; you paint them. All are empty or invisible by default.

| Hook / pseudo | What it is | Typical use |
|---|---|---|
| `app.backdrop` | full-window layer **behind** the app (absolute, `z-index:-1`, no clicks). It paints above `app.body`'s background, so keep `app.body` a flat `--bg` and put washes here | wallpaper, light streaks, mesh |
| `app.topbar.decoration` | layer covering the top bar, behind its content, clipped to its rounding | title-bar stripes, glow |
| `app.topbar.lights` (`data-ui="lights"`) | first child of the top bar, **zero width** until you set `--topbar-lights-w`. It reserves room, so window dots do not overlap the brand. Paint it with a background (Aqua: window dots). Never takes space otherwise | window dots |
| `inbox.content` | wrapper around list + preview | one card around both |
| `[data-ui="scroll"]` | every scroll region | scrollbars ([tips.md](tips.md#scrollbars)) |
| `[data-current]::before` | **selection marker**: an empty left-edge bar on rows, nav items (also **top-bar nav**), sidebar items, clusters, files, palette items. Width `--current-rule-w` (default 0 = hidden), colour `--current-rule` (default `--accent`), vertical inset `--current-rule-inset`. Works on every row-like item (zero-weight `:where()` structure). Set `--current-rule-w: 0px` on `app.topbar.nav.item` to keep it off the top bar | the "left rule" look without `box-shadow`. You may set its `border-radius` for a pill |
| `[data-ui="toggle"]::after` | the toggle **thumb** | thumb colour and shadow (`--thumb`, `--thumb-on`) |
| `[data-prr="chat.drawer.composer"]::before` | the fade above the composer | base paints a surface gradient; recolour it to match your composer |
| `app.topbar.brand.mark::after` | the brand glyph | `border-color: var(--mark-fg)` |
| `app.topbar.search:focus-within`, `[data-focused]` | search / static focus | ring |
| `inbox.list.row.checkbox.glyph` | the tick inside a checked inbox checkbox | colour |
| `::before` / `::after` **inside** a slot or `decoration` | decoration only | patterns |

Rows have **no diff-line marker slot**: base draws `inset 3px 0 0 var(--accent)` on the current and selected diff line (the gutter cells paint over a line's shadow, so recolour the gutter or the line, not the marker).

## M7 Bulk screen (`/bulk`, `/bulk/:id`)

Built from `bulk.html`; the hooks of that mockup are unchanged. Added by the app (every one is a `data-prr`, nothing a theme must use):

| Hook | What it is | State attributes |
| --- | --- | --- |
| `bulk.clusters.empty` | text in the list when no cluster exists | |
| `bulk.clusters.item` | one cluster; now an `<a href="/bulk/:id">` | `data-current`, `data-status` = `not_started representative_reviewed sampled done` |
| `bulk.detail.header.bump` | `package from → to` of a bot-bump cluster, next to `.header.risk` (Patch / Minor / Major / Version change: `low med high outline`) | |
| `bulk.detail.summary` | the pattern box: signature always, AI text only when I started it. **AI colour lives only here**: the `AI` badge (`.header.badge`) and `data-author="ai"` appear only with an AI text or a running run | `data-author="ai"`, `data-state` = `none running done failed` |
| `bulk.detail.summary.action` | "Summarize with AI" / "Summarizing…" / "Run again" (opens the AI confirm) | |
| `bulk.detail.summary.body` -> `.text` `.differences` (`.item` `.item.ref`) `.empty` `.working` `.error` | the AI answer and its states | |
| `bulk.detail.summary.meta` | "AI · engine · model · age" line | |
| `bulk.detail.summary.stale` | stale marker: the representative moved after the run | `[data-tone="warn"]` chip |
| `bulk.detail.summary.signature` -> `.item` | deterministic signature chips (outline): the cluster key and size, then the shared pattern (`files: ...`, `title: <template>`, `diff shape: ±N lines`; a chip is left out when its part is unknown) | `data-kind` = `key size files title diff` |
| `bulk.detail.sampling.stepper.minus` `.plus` | now real buttons | `:disabled` |
| `bulk.detail.sampling.suggested.action` `bulk.detail.sampling.picked.repick` | Use suggested, Re-pick | |
| `bulk.detail.members.header.check` | Check equivalence button | |
| `bulk.detail.members.scroll` | scroll box around the table | |
| `bulk.detail.members.table.checkbox` | `x` selection of a row | |
| `bulk.detail.members.table.sample` `.action` `.note` `.equivalence-note` | sample state text, "Review separately" link, Note cell (draft, mine, Done, Snoozed, also in N clusters), `(rep)` | `tr` has `data-selected`, `data-held`, `data-current`, `data-alt` |
| `bulk.confirm.rule` `.rule.tick` | one safety check | `data-ok` on the rule; `data-state="ok|fail"` on the tick |
| `bulk.confirm.targets.empty` | "Nothing is eligible yet" | |
| `bulk.confirm.actions.remove` (`.key`) | Remove from cluster `Del`; `bulk.confirm.actions.done` is Mark done | |
| `ai-confirm.cluster` -> `.label` `.text` (`.title` `.note`) `.error` | the cluster block of the AI confirm before a summary | |
| `review.header.cluster` -> `.title` `.back` | review screen cluster mode: "Cluster: <title> · Back to cluster" | |
| `app.hintbar.item` on `/bulk` | j k move, o, ⏎, x, [ ], ⇧A, Del | |

`app.topbar.search` also shows on `/bulk` (placeholder "Filter clusters…", `/` focuses it; filters `bulk.clusters.item` by title, kind, signature and forge). `bulk.detail.members.table.cell` of the Note column has class `note-cell` and wraps. `bulk-confirm.stage` and `bulk-run.stage` carry class `bstage` (90px from the top, as in the mockups). The pacing line `bulk.confirm.pacing` says the shared comment is entered in the confirm step.

`bulk.confirm.held` and `bulk.confirm.targets.item` now list the real held and eligible members. The shared-comment box of the mockup (`bulk.confirm.comment`) is not on the screen: the comment is typed in the bulk confirm dialog (`bulk-confirm`).

## Hook areas added by the app (M2-M10)

The app has more hooks than the mockups. This table lists every area a mockup does not cover (first two segments, then the parts). **`node scripts/check-hooks-doc.mjs` fails (CI `hooks` job) when this file and the app differ**: an app area that this file never writes in backticks, or a documented area the app does not render. After you add a hook in `web/src`, add its area here. `check-hooks --map` and `scripts/check-hooks-app.sh` check the other half: every element carries a hook.

| Area | Where | Parts |
| --- | --- | --- |
| `bulk-confirm.header` | bulk confirm dialog, header | `.title` `.count` `.gh-count` `.bb-count` `.forge-gh` `.forge-bb` `.spacer` |
| `bulk-confirm.targets` | eligible members | `.label` `.empty` `.list`; `.table` -> `.head` (`.row` `.cell`) `.body` `.row` `.cell` `.forge` `.risk` `.risk-none` `.ci` |
| `bulk-confirm.excluded` | members left out | `.label` `.none` `.list` `.item` (`.forge` `.ref` `.reason` `.spacer`) |
| `bulk-confirm.posts` | what will be posted | `.label` `.none` `.list` `.item` (`.forge` `.text`) |
| `bulk-confirm.comment` | shared comment box | `.label` `.input` (`.text` `.disclosure`) |
| `bulk-confirm.typed` | typed confirmation | `.label` (`.code`) `.input` |
| `bulk-run.header` | bulk run dialog, header | `.title` `.done` `.failed` `.unknown` `.spacer` |
| `bulk-run.results` | result table | `.table` -> `.head` `.body` `.row` `.cell` `.forge` `.result` (`.check` `.chip` `.detail`) |
| `bulk-run.held` `bulk-run.failed` `bulk-run.interrupted` | held list, failed block, interrupted notice | `.held.item`; `.failed` -> `.title` `.text` `.retry` (`.key`) `.spacer`; `.interrupted` -> `.title` `.text` |
| `bulk-run.footer` | footer actions | `.audit` (`.key`) `.close` (`.key`) `.note` `.spacer` |
| `confirm-progress.header` | submit progress dialog | `.title` `.forge` `.state` `.spacer` |
| `confirm-progress.summary` | progress summary | `.count` `.note` `.bar` (`.fill`) |
| `confirm-progress.error` | load error | `.title` `.message` `.reload` |
| `confirm-progress.footer` | footer | `.close` (`.key`) `.retry` (`.key`) `.link` `.note` `.spacer` |
| `merge.header` `merge.footer` | merge dialog | `.header` -> `.title` `.forge`; `.footer` -> `.cancel` `.merge` (`.key`) `.spacer` |
| `merge.error` `merge.result` | merge dialog states | `.error` -> `.title` `.message` `.retry` `.reload`; `.result` -> `.title` `.warning` |
| `connect.topbar` | first-run top bar | `.badge` |
| `inbox.truncated` | notice when the list was cut | `.title` `.text` `.body` |
| `review.composer` | inline comment composer | `.title.text` `.input.field` `.gutter` `.suggest` `.disclosure` `.error` `.action` (`.cancel` `.draft` `.post`) |
| `review.file` | viewer file actions (not the tree `review.files`) | `.action.comment` (`.key`) `.action.fullfile` `.fullfile-error` |
| `review.freshness` | header freshness marker | `.stale` (the stale marker) |
| `review.stale` | stale-drafts block | `.title` `.text` `.body` `.list` `.item` (`.location` `.text`) `.move` `.discard` (`.ask` `.yes` `.no`) `.actions` `.result` `.error` |
| `metrics.toolbar` | metrics filters | `.title` `.period` (`.option`) `.range` `.repo` (`.select` `.option`) `.spacer` `.stale` `.key` `.export` and one `.<filter>` (`.label` `.select` `.option`) per filter |
| `metrics.tile` | KPI tile | `.label` `.value` `.delta` |
| `metrics.trend` | trend chart | `.chart` `.legend` `.tooltip` (`.day` `.p50` `.p75`) |
| `metrics.depth` | review depth chart | `.chart` `.tooltip` (`.title` `.ref` `.time` `.comments` `.depth`) |
| `metrics.precision` | AI precision | `.engine` `.cat` `.rows` `.bar` (`.fill`) `.value` (`.n`) `.gap` `.alarm` `.none` |
| `metrics.reverts` | reverted merges | `.summary` (`.text` `.value` `.pending`) `.list` (`.item` -> `.title` `.kind` `.when` `.other` `.spacer`) `.window` (`.item`, `.window-title`, `.more`) |
| `metrics.state` | empty and error state | `.empty` (`.title` `.hint`) `.error` (`.title` `.message` `.action`) |
| `metrics.loading` | loading skeleton | `.card` (`.header.title` `.body.row`) `.tile` (`.label` `.value` `.delta`) |
