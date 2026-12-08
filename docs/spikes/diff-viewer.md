# Spike: diff viewer (M0)

Date: 2026-12-08. Plan refs: section 5 "Diff viewer", risk 17, risk 24 (license).

| id | question | answer | confidence |
|----|----------|--------|------------|
| D1.1 | `@pierre/diffs` version and license | 1.7.3 (modified 2026-12-08), Apache-2.0, compatible with AGPL-3.0 | verified by running (`npm view`, package LICENSE.md) + repo page |
| D1.2 | React bindings | Yes: `@pierre/diffs/react`. `PatchDiff`, `FileDiff`, `MultiFileDiff`, `File`, `CodeView`, `Virtualizer` | verified by running (build passes) |
| D1.3 | Line annotations for AI findings / threads | Yes: `lineAnnotations` + `renderAnnotation`; the React node is a real DOM element, slotted at the right line. Also in virtualized `CodeView` (`annotations` per item) | verified by running in headless Chromium ([screenshot](../../spikes/diff-viewer/screenshots/small-annotation.png)) |
| D1.4 | Virtualization | `CodeView` (items = `parsePatchFiles` output) virtualizes: 5,000-line file (about 5,500 rows) renders about 40-50 line elements; scrolling to line 4,000 renders it plus its annotation. 200 files x 25 lines: about 54 line elements | verified by running in headless Chromium ([screenshot](../../spikes/diff-viewer/screenshots/virtual-scrolled.png)) |
| D1.5 | Shiki | Yes, dependency `shiki ^3 \|\| ^4`; languages and themes are lazy chunks; worker pool available (`/worker`) | verified by running (build output) |
| D1.6 | React 19 peers | `react ^18.3.1 \|\| ^19`, installed with React 19.3.1, no peer warning | verified by running |
| D1.7 | Bundle size | Untrimmed: entry chunk about 626 kB, whole `dist` 11.8 MB / 403 files (all Shiki languages and themes lazy chunks) | verified by running |
| D1.8 | Shiki trimming | Yes, no fork: 3 to 6 Vite aliases (`shiki/langs`, `@pierre/theming/themes`, plus stubs for the unused `highlights`/wasm backends). 28 languages + 2 themes (`pierre-dark`/`pierre-light`): `dist` 3.5 MB / 40 files (-70%), about 580 kB gzip over all files. Highlighting and rendering unchanged in browser. Unlisted languages render as plain text (not tested) | verified by running (`pnpm build:trim`, browser run); relies on library internals, may break on upgrade |
| D2 | Fallback `@git-diff-view/react` | 0.1.8, MIT, widget/extend-line API, no virtualization documented | verified from docs/package only |

Verdict: **`@pierre/diffs` works. Keep it, behind our own `DiffView` component. Risk 17 reduced to: young library, internals-dependent bundle trimming, no test yet on real-world diffs (wide lines, many annotations).**

## D1 `@pierre/diffs`

Commands:
- `npm view @pierre/diffs version license peerDependencies dependencies exports --json`
- `npm pack @pierre/diffs`, then read `package/LICENSE.md`, `package/dist/react/*.d.ts`, `package/dist/types.d.ts`
- `cd spikes/diff-viewer && pnpm install && pnpm build` (tsc --noEmit + vite build): exit 0

Results:
- Version 1.7.3. License: Apache-2.0 ("Copyright 2025 Pierre Computer Company", package LICENSE.md). GitHub repo `pierrecomputer/pierre` shows Apache-2.0, 6.7k stars (WebFetch of the repo page, not run locally). Apache-2.0 is compatible with AGPL-3.0 (one direction: we may include it).
- Dependencies: `diff 9.0.0`, `shiki ^3 || ^4`, `lru_map`, `hast-util-to-html`, `@pierre/theme`, `@pierre/theming`, `@pierre/highlights`, `@pierre/patches`. All to be license-checked in CI together with the rest (risk 24; transitive licenses not checked here).
- Export path: `@pierre/diffs/react`. Others: `.`, `./ssr`, `./edit`, `./worker`.
- Components: `PatchDiff` (takes `patch: string`, a git unified patch, our case), `FileDiff`, `MultiFileDiff`, `File`, `CodeView`, `Virtualizer`, `WorkerPoolContextProvider`.
- Annotations: `DiffLineAnnotation<M> = { side: 'deletions'|'additions'; lineNumber: number; metadata: M }`. Props `lineAnnotations` and `renderAnnotation(annotation)` returning any React node. Also `renderGutterUtility` (button in the gutter, fits "add comment"), `selectedLines`, `renderCustomHeader`. Annotation metadata is a type parameter, so one list can hold both AI findings and comment threads (`kind` field).
- Virtualization: `Virtualizer` (React wrapper) and `CodeView` (multi-item view, `items`, `scrollTo({type:'line', id, lineNumber})` via ref). We used `CodeView`; `Virtualizer` not tried.
- Proof: `spikes/diff-viewer/src/main.tsx` (hash routes: none = small, `#virtual`, `#files`) and `src/virtual.tsx`, `src/genPatch.ts` (patch built in memory).
- Caveat: pnpm 10 blocked a dependency build script (`pnpm approve-builds` notice, probably esbuild). Build still passed.
- Bug found in the first proof: it passed a two-file patch with wrong hunk counts to `PatchDiff` and rendered nothing (console errors). `PatchDiff` takes exactly one file; for several files use `parsePatchFiles` + `CodeView`. Fixed; the old "verified by running" for D1.3 only covered typecheck and bundling.

### D1.3 / D1.4 browser run

Commands (from `spikes/diff-viewer`): `pnpm build`, `pnpm exec vite preview --port 4173`, then a Playwright script (`playwright-core` 1.x installed outside the repo, headless Chromium 1255 shell, viewport 1100x700, warm cache, localhost) opening `/`, `/#virtual`, `/#files`. Server stopped afterwards. The script itself is not committed (scratch only).

| view | rows rendered in DOM | annotations | first line shown | first annotation shown |
|------|----------------------|-------------|------------------|------------------------|
| small (1 file, 4 lines) | 5 `[data-line]` | 1 at additions line 3 (between line 3 and 4), text correct | 126-258 ms | 17-100 ms later |
| 5,000-line file, annotations at 10 and 4,000 | 39 at top, 49 after scroll | both present as DOM nodes | about 160-210 ms | same time |
| 200 files x 25 lines | 54 (2 `diffs-container`s) | line 10 of file 1 | about 160-210 ms | same time |

- `scrollTo({type:'line', lineNumber: 4000})`: line 4000 (addition) rendered about 750-980 ms later; scroll height 110,140 px, scrollTop 88,068. Screenshot: `spikes/diff-viewer/screenshots/virtual-scrolled.png`.
- DOM structure: one `<diffs-container>` custom element with an open shadow root holding the rows (`div[data-line][data-line-type]`); annotations are light-DOM children with `slot="annotation-additions-3"`. Playwright locators pierce it; our own tests and any CSS must account for the shadow DOM (theme via CSS variables).
- Observed: both annotation nodes exist in the light DOM even when their line is off-screen (React renders every annotation; only the rows are windowed). Fine for hundreds, untested for thousands.
- Observed: on first paint the rows have no token colors; highlighting arrives shortly after (async Shiki). Not measured.
- Not tested: `diffStyle: "split"`, very long lines, real repo diffs, resize, `Virtualizer` alone, worker pool, memory.
- Timings are one headless run on this machine, indicative only.

### D1.8 Shiki trimming

Cause: `@pierre/diffs` does `import("shiki/langs")` (all about 330 grammars as lazy chunks), `@pierre/theming/themes` (Pierre + about 60 Shiki themes) and ships two other backends (`@pierre/highlights` about 590 kB, oniguruma wasm 212 kB) that are only used when `preferredHighlighter` is `highlights` or `shiki-wasm` (default `shiki-js`). Found by reading `dist/highlighter/languages/resolveLanguage.js` and `themes/themeResolver.js`; the library has no option for this.

Fix (no fork): Vite `resolve.alias` in `spikes/diff-viewer/vite.config.ts`, active with `TRIM=1` (`pnpm build:trim`, output `dist/trim`):
- `shiki/langs` to `src/trim/langs.ts`: 28 languages (typescript, tsx, javascript, jsx, json, jsonc, css, scss, html, markdown, yaml, toml, rust, go, python, java, c, cpp, csharp, shellscript, sql, diff, ruby, php, kotlin, swift, dockerfile, xml) plus aliases (ts, js, md, yml, rs, py, sh, bash).
- `@pierre/theming/themes` to `src/trim/themes.ts`: `pierre-dark`, `pierre-light` (needs `@pierre/theme` and `shiki` as direct dependencies, added to package.json).
- `@pierre/highlights/themes/loader`, `@pierre/highlights`, `shiki/wasm`, `shiki/engine/oniguruma` to small stubs.

| build | `dist` size | files |
|-------|-------------|-------|
| full (default) | 11,815,061 B | 403 |
| trimmed | 3,524,224 B | 40 |

Trimmed build re-run in the browser (same script): no console errors, annotations, virtualization and highlighting (token spans present) identical. Biggest remaining chunks: entry 836 kB (242 kB gzip), `cpp` 797 kB (drop it to save about 0.8 MB), `typescript`/`jsx`/`tsx`/`javascript` about 175-180 kB each. Total gzip of all assets about 580 kB.

Risks: depends on internal import paths of 1.7.3; re-check on each upgrade. A language outside the list is not tested (expected: plain text or an error from `resolveLanguage`, which throws "not found"; wrap in our `DiffView`).

Consequence for plan:
- Plan section 5 row stays. Edit risk 17 to "annotations, virtualization and React bindings verified in M0 in a browser; bundle trimmed by Vite aliases, re-verify on upgrades".
- Use the trimming in the first UI milestone; binary growth from the UI about 3.5 MB (or about 2.7 MB without `cpp`).
- Follow-ups for M1: real-repo diffs, split view, unlisted-language behaviour, annotation count in the thousands.

## D2 Fallback `@git-diff-view/react`

Docs/package only; no proof built (D1 did not fail).

- Commands: `npm view @git-diff-view/react version license peerDependencies dependencies`; WebFetch of `github.com/MrWangJustToDo/git-diff-view` README.
- Version 0.1.8 (published 2026-10-15), MIT, 744 stars. Peers `react ^16.8 .. ^19`.
- Annotation API: `extendData` (per-line data) with `renderExtendLine`, and widget API (`diffViewAddWidget`, `renderWidgetLine`, `onAddWidgetClick`).
- Virtualization: not documented in the README. Highlighting is `highlight.js`/`lowlight`, not Shiki.
- Consequence: usable as fallback for annotations, weaker for long diffs. Our `DiffView` wrapper keeps the swap possible.

## M2 real-diff run (2026-12-09)

Closes B22 / decision 84 ("`@pierre/diffs` on real diffs"). Run: the real app (`prr` + `fake-github`, built `web/dist`, `@pierre/diffs` 1.7.3 through our `DiffView`) driven by Playwright (Chromium headless, 1440x900). Real patches from this repo's git history (sandbox PR #1) plus a 5,000-line generated patch (PR #2). Wide line, unlisted language and many annotations are synthetic files that a scratch script mixed into the files and detail responses of PR #1 (the fake has no such file). Row counts are `[data-line]` elements in the shadow root.

| Check | Input | Result (observed) |
| --- | --- | --- |
| Wide lines | one added line of 20,016 chars | **Bug found, fixed.** With the library default `tokenizeMaxLineLength` (1,000) the row held only 1,000 chars: the rest of the line was cut with no notice. With `tokenizeMaxLineLength: 0` (set in `DiffView`) the row holds all 20,016 chars (row 147,231 px wide) and scrolls horizontally inside the diff (`overflow: scroll`). Render of the file about 1.3 s either way, 4 rows, highlighted (3 token colours). |
| Rename with changes | `uiStore.tsx` to `keys/ui.tsx` (+5 -2) | Header "R old -> new", 25 rows, 4 token colours, no errors. |
| Pure rename | `docs/research/names.md` to `docs/spikes/names.md` | No patch: `DiffView` not used; our notice "No content changes". In the tree only after `h` (noise group). |
| Lockfile | `Cargo.lock` (+45) | Renders, 38 rows, plain text (no `lock` grammar, 1 colour). Hidden by default (noise). |
| Generated file | `web/src/generated/Settings.ts` | Renders highlighted (4 colours), hidden by default (noise). |
| Binary | PNG, no patch | No `DiffView`; our notice "Binary file not shown" + Open on GitHub. |
| Split view | `u` on small, 300-row and wide files | Split renders both columns (402 px each), no errors; setting survives reload. 300-row file: 39 rows, 200 annotations kept. |
| Many annotations | 200 threads (every fifth resolved) on one 300-line file | All 200 thread nodes exist in the light DOM, 38-39 rows in the shadow root, no console errors, file opens in about 1.3 s. Thousands untested. |
| Unlisted language | `main.zig` (not in the trimmed catalog) | Falls back to `text`: 5 rows, 1 token colour, no console error or warning. `langFor` maps every unlisted extension to `text`, so `resolveLanguage` is never asked. |
| 5,000-line file | PR #2 `table.rs` (+5,000) | 36 rows in the DOM at the top, 35 after jumping to the end (limit in B6: 200). Scroll height 99,931 px. The thread at line 4,000 is in the light DOM as 1 annotation; scrolling to that line was not repeated here (the M0 spike did it). 0 console errors. |
| Theme in shadow root | Raycast light and dark | Row tints, gutters and token colours follow the theme (`prr` Shiki theme + `unsafeCSS` bridge). |
| Bad patch input | blank context lines without the leading space (the fixture patches have them) | Library logged `parseLineType: Invalid firstChar` and miscounted the hunk. Fixed in `toGitPatch` (an empty line in a hunk becomes a blank context line). GitHub itself always sends the space. |

Not covered: patches over 5,000 lines in one file, thousands of annotations, memory, worker pool, a real GitHub response (live token check is Ian's, decision 86).
