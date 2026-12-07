# 05 - Liquid Glass: research for the PR reviewer

Date of research: 2026-12-07.
Legend: **[A]** Apple primary source. **[T]** third party. **[?]** unverified or single source.

---

## 0. TL;DR

- Liquid Glass is a **control and navigation layer** that floats above content. It is not a page style.
- Apple says: **no glass in the content layer**. Diff, code, lists and chat text stay solid.
- Glass = blur + brightness shift + bright specular rim + soft shadow + large concentric radii.
- Real refraction (SVG in `backdrop-filter`) only works in Chromium. Use it at most as an optional extra.
- The look that works everywhere: blur + saturate + layered gradients + inset rim highlights + shadow.
- Apple itself walked back transparency twice (26.1 Tinted, 27 slider). Design for **more opaque**, not less.
- For a dense tool: glass on bars, floating panels, overlays, small controls. Solid on everything with lots of text.

---

## 1. What Liquid Glass is

### 1.1 Visual traits

| Trait | What it is | Source |
|---|---|---|
| Lensing | Material bends and concentrates light, instead of only scattering it (old blur). Gives edge definition. | [A] WWDC25-219 |
| Specular highlights | Bright light on edges, reacts to geometry and to interaction. | [A] WWDC25-219 |
| Adaptive shadow | Shadow gets stronger over text, weaker over plain light backgrounds. | [A] WWDC25-219 |
| Tint | A color yields a range of tones mapped to the brightness behind, like stained glass. | [A] WWDC25-219, HIG Color |
| Adaptive light/dark | Small elements (toolbars, tab bars) flip light/dark by content behind. Large elements (sidebars, menus) adapt but do not flip. | [A] WWDC25-219 |
| Opacity by size | Glass looks more opaque on large elements (sidebars) to keep legibility. | [A] HIG Color |
| Interaction glow | Material lights up from within under touch, spreads to nearby glass. | [A] WWDC25-219 |
| Floating | Bars and sidebars float above content as their own layer. Content scrolls and peeks through. | [A] HIG Materials |
| Concentric shapes | Corner radii follow the hardware and the container. Controls are rounder, windows have bigger radii, sheets have bigger radii. | [A] Adopting Liquid Glass |
| Morphing | Buttons morph into menus and popovers. Slider and toggle knobs turn into glass while dragged. | [A] Adopting Liquid Glass |
| Grouped controls | Toolbar items share one glass capsule per group. Do not mix text and icons in one group. | [A] Adopting Liquid Glass |
| Scroll edge effect | Content fades or blurs where it passes under glass. "Soft" by default. "Hard" for pinned column headers. | [A] WWDC25-219 |

### 1.2 Variants

| Variant | Use | Notes |
|---|---|---|
| Regular | Default. Any size, any content. Use for text-heavy parts: alerts, sidebars, popovers. | Blurs and shifts luminosity for legibility. |
| Clear | Only over media-rich backgrounds. | Needs a dimming layer (Apple suggests ~35% dark when content is bright). Never mix with regular. |

For us: **regular only**. We have no media backgrounds.

### 1.3 Versus the pre-2025 Mac look

| Before (macOS 15 and older) | Now (macOS 26) |
|---|---|
| Flat window chrome, thin hairlines | Floating glass bars, capsule button groups |
| Full-height sidebar with vibrancy, attached to edge | Sidebar floats as inset glass panel [T] MacStories |
| Small corner radii | Larger, concentric radii |
| Blur only (vibrancy), no highlights | Rim light, lensing, adaptive shadow |
| Button groups visible only on hover (some) | Group backgrounds always visible [T] MacStories |
| Transparent menu bar optional | Fully transparent menu bar [A] Newsroom |
| List rows tight | Larger row height and padding in lists, tables, forms [A] Adopting |

### 1.4 Later point releases

| Release | Change | Source |
|---|---|---|
| 26.1 (Nov 2025) | New setting: **Clear / Tinted**. Tinted = "increases opacity and adds more contrast". | [A] via [T] Eclectic Light, MacRumors |
| 26.1 reception | Effect small in light mode. Larger in dark mode. Inconsistent in toolbars. Reduce Transparency reportedly weaker in 26.1. | [T] Eclectic Light, Six Colors, OSXDaily |
| HIG update (Sep 2025, Dec 2025) | Materials and Color pages revised for Liquid Glass. | [A] HIG change logs |
| macOS 27 "Golden Gate" (2026) | **Slider** from clear to more opaque and tinted. Even "clearest" is less clear than the WWDC25 original. | [T] MacRumors, TweakTown [?] on slider range |
| macOS 27 | More diffusion of complex content behind glass. Darker edge and brighter specular highlights. | [T] MacRumors |
| macOS 27 | Sidebars **no longer floating**: edge to edge, less shadow, colored icons again. | [T] MacRumors |
| macOS 27 | Uniform toolbars. Tighter, equal window corner radius. Stronger active/inactive window difference. | [T] MacRumors |
| macOS 27 | Apple did not show the slider on stage per one report. Coverage conflicts. | [?] Yanko Design vs others |

Takeaway: Apple's own direction is **less see-through, more diffusion, darker edge, brighter rim, flatter sidebar**. Match macOS 27, not the WWDC25 demo.

---

## 2. Where glass belongs

### 2.1 Apple rules [A]

- "Don't use Liquid Glass in the content layer." Use standard materials instead.
- "Use Liquid Glass effects sparingly" on custom controls. Limit to the most important functional elements.
- Avoid **glass on glass**. Put fills, transparency and vibrancy on top of glass instead.
- Do not mix regular and clear.
- Tint only primary actions. "Refrain from adding color to the background of multiple controls."
- Remove custom backgrounds on bars, split views, sheets, popovers. Let the glass do the work.
- Do not crowd or layer glass. Use standard spacing.
- Exception: transient interactive controls (slider, toggle knob) turn glass while active.
- Use regular glass for text-heavy surfaces: alerts, sidebars, popovers.
- Group glass elements (GlassEffectContainer) for performance.

### 2.2 Map to our app

| Layer | Elements | Treatment |
|---|---|---|
| Navigation / control (glass) | App toolbar, inbox filter bar, diff file header bar (sticky), tab/segmented controls, floating action buttons, chat composer bar, popovers, menus, command palette, dialogs, toasts, tooltips | Regular glass |
| Sidebar-ish | Inbox list container | Glass or semi-solid frosted panel. Rows inside stay solid-ish. Follow macOS 27: flatter, edge to edge, little shadow. |
| Content (solid) | Diff lines and gutters, code blocks, file tree rows, chat message text, inbox row text, comment threads, tables | Opaque surface. No blur. No gradients. |
| Selected / hover row | Row highlight | Solid tint fill. Not glass. |
| Accent action | "Approve", "Send" | One tinted glass button per view. |

---

## 3. Light, dark, and accent tints

- Glass over light content gets lighter. Over dark content it gets darker. [A] HIG Materials
- Small bars may flip light/dark based on what scrolls under. Large panels do not flip. [A] WWDC25-219
- Default glass has no color. It takes color from behind. Accent tint is an opt-in for prominent buttons. [A] HIG Color
- Provide light, dark and increased-contrast variants for every custom color. Even a single-theme app should. [A] HIG Color
- Increased contrast: label on tinted glass turns black (light and dark). Tint turns darker in light, lighter in dark. [A] HIG Color images
- Apple system accents differ per mode. Blue light `#0088FF`, dark `#0091FF`. Increased contrast light `#1E6EF4`, dark `#5CB8FF`. [A] HIG Color tables
- Do not hard-code system color values as truth. They change per release. [A]
- Dark mode: the rim highlight is the main cue. Fill is dark and low-alpha, edge light does the work. [T] consensus in CSS recreations [?]

---

## 4. Legibility and accessibility

### 4.1 Criticism

| Source | Point |
|---|---|
| NN/g, Oct 2025 | Controls become "light, airy, and often invisible". Text over images has low contrast. Overlapping text turns into a mess. Floating bars compete with content. Looping motion distracts. Targets shrink and move. |
| MacStories | Music and Photos controls over busy art are hard to read. Finder and Safari style (more opaque control layer) works better. |
| TechRadar | Transparent icons hard to tell apart. |
| Apple's own answer | 26.1 Tinted, 27 slider, more diffusion. |

### 4.2 System accessibility behaviour [A]

| Setting | Effect |
|---|---|
| Reduce Transparency | Glass gets frostier, hides more behind it. |
| Increase Contrast | Elements go mostly black or white with a contrasting border. |
| Reduce Motion | Fewer effects, no elastic behaviour. |

Quirks [T]: on 26.1 either accessibility setting disables the Clear/Tinted choice. Reduce Transparency felt weaker in 26.1 (OSXDaily, "likely a bug").
WebKit bug: glass material did not respect accessibility settings on macOS [T] [?].

### 4.3 Keeping dense text readable

- Text lives on solid surfaces. Glass carries chrome only.
- Put labels on glass in **vibrant, high-contrast** colors (primary label level). Avoid tertiary/quaternary labels on thin glass. [A]
- Thicker (more opaque) material = better contrast for fine text. [A]
- Use scroll edge fade under sticky bars so rows do not run into bar text. [A]
- Keep a floor: glass fill alpha high enough that text on it passes WCAG AA 4.5:1 against the **worst** background (white diff add-line and black code). [ours]
- Honor `prefers-reduced-transparency`, `prefers-contrast: more`, `prefers-reduced-motion` in CSS.
- Do not rely on color alone for state (diff add/remove keep +/- glyphs). [A] Inclusive color

---

## 5. Reproducing it on the web

### 5.1 Layer recipe (works in Chrome, Firefox, Safari)

From back to front for one glass element:

1. Backdrop: `backdrop-filter: blur(Npx) saturate(S) brightness(B)`.
2. Fill: semi-transparent base color (alpha 0.55 to 0.8 for text-bearing glass).
3. Gloss gradient: faint white-to-clear linear gradient, top-left light.
4. Rim: 1px inset highlights. Bright top and left, dim bottom and right.
5. Inner glow: soft inset shadow to fake thickness.
6. Outer shadow: soft, low-opacity, plus a tight contact shadow.
7. Optional: noise or none. Skip it in dense UI.

### 5.2 Base snippet (all browsers) - starting values, **untested in our app [?]**

```css
:root {
  --glass-blur: 20px;
  --glass-sat: 1.8;
  --glass-fill: rgb(255 255 255 / 0.62);
  --glass-rim-hi: rgb(255 255 255 / 0.85);
  --glass-rim-lo: rgb(255 255 255 / 0.25);
  --glass-edge: rgb(0 0 0 / 0.10);
  --glass-shadow: 0 8px 28px rgb(0 0 0 / 0.14), 0 1px 3px rgb(0 0 0 / 0.10);
}
:root[data-theme="dark"] {
  --glass-fill: rgb(40 42 48 / 0.62);
  --glass-rim-hi: rgb(255 255 255 / 0.28);
  --glass-rim-lo: rgb(255 255 255 / 0.06);
  --glass-edge: rgb(0 0 0 / 0.45);
  --glass-shadow: 0 10px 32px rgb(0 0 0 / 0.5), 0 1px 3px rgb(0 0 0 / 0.5);
}

.glass {
  border-radius: 16px;
  background:
    linear-gradient(160deg, rgb(255 255 255 / 0.30) 0%, rgb(255 255 255 / 0) 40%),
    var(--glass-fill);
  -webkit-backdrop-filter: blur(var(--glass-blur)) saturate(var(--glass-sat));
          backdrop-filter: blur(var(--glass-blur)) saturate(var(--glass-sat));
  box-shadow:
    inset 1px 1px 0 var(--glass-rim-hi),       /* top-left specular rim */
    inset -1px -1px 0 var(--glass-rim-lo),     /* bottom-right dim rim  */
    inset 0 0 0 1px var(--glass-edge),         /* hairline edge         */
    inset 0 -8px 16px -8px rgb(255 255 255 / 0.15), /* inner glow      */
    var(--glass-shadow);
}
```

Notes:
- `saturate()` offsets color drain from blur. [T] DEV "6 ways"
- Safari needs `-webkit-backdrop-filter` in older versions. Keep the prefix. [T] [?] current need
- An ancestor with `overflow:hidden` can clip the backdrop. `backdrop-filter` also makes a containing block for `position:fixed` children. [T]
- Backdrop only sees what is painted behind it in the same stacking context. Put glass and the content it blurs in the same root stacking context.

### 5.3 Rim highlight with a gradient border (more "glossy")

```css
.glass-rim {
  position: relative;
}
.glass-rim::before {
  content: "";
  position: absolute; inset: 0;
  border-radius: inherit;
  padding: 1px;
  background: linear-gradient(145deg,
    rgb(255 255 255 / 0.9), rgb(255 255 255 / 0.1) 35%,
    rgb(255 255 255 / 0.05) 65%, rgb(255 255 255 / 0.5));
  -webkit-mask: linear-gradient(#000 0 0) content-box, linear-gradient(#000 0 0);
  -webkit-mask-composite: xor;
          mask-composite: exclude;
  pointer-events: none;
}
```
Works in current Chrome, Firefox, Safari (mask-composite with the prefixed fallback) [?] verify in test.

### 5.4 Accessibility and fallback gates

```css
/* Floor: solid when blur is unavailable */
.glass { background-color: var(--glass-solid, Canvas); }
@supports ((-webkit-backdrop-filter: blur(1px)) or (backdrop-filter: blur(1px))) {
  .glass { background-color: var(--glass-fill); }
}
@media (prefers-reduced-transparency: reduce) {
  .glass { -webkit-backdrop-filter: none; backdrop-filter: none;
           background: var(--glass-solid); }
}
@media (prefers-contrast: more) {
  .glass { background: var(--glass-solid);
           box-shadow: inset 0 0 0 1.5px CanvasText; }
}
@media (prefers-reduced-motion: reduce) {
  .glass, .glass * { transition: none; animation: none; }
}
```
Support note: `prefers-reduced-transparency` is not in all browsers [?]. Verify on MDN before relying on it. Always offer an in-app "Reduce glass" toggle as well.

### 5.5 Refraction with SVG (optional, Chromium only)

| Technique | Chrome/Edge | Safari | Firefox |
|---|---|---|---|
| `backdrop-filter: blur() saturate()` | yes | yes | yes (103+) [T] |
| `backdrop-filter: url(#svgFilter)` (displacement) | **yes** | no, parsed but renders nothing | no, declaration accepted but surface can turn transparent |
| `filter: url(#svg)` on the element itself | yes | yes | yes |
| `-apple-visual-effect: -apple-system-glass-material` | no | iOS 26 Safari only, private, undocumented | no |

Sources: [T] DEV "6 ways", DEV "ladder", kube.io, Mozilla Connect, WebKit bug 313914.
`@supports` **cannot** detect the failure: Safari parses the value and draws nothing. Gate with a Chromium check and a DOM-attached filter. [T]

How the realistic version works (kube.io) [T]:
- Height profile of the bezel: convex squircle `y = (1-(1-x)^4)^(1/4)`.
- Surface normal via derivative. Refraction by Snell's law, glass index 1.5.
- Bake a displacement map (R = 128 + x*127, G = 128 + y*127) into an `feImage` data URL.
- `feDisplacementMap` with `xChannelSelector="R" yChannelSelector="G"` and `scale` = max displacement in px.
- Specular rim = a second `feImage` blended in with `feBlend`. Light angle about -60 degrees.
- Map must match element size. Resize = rebuild map = expensive. Author says experimental.

Gated snippet (Chromium only):
```html
<svg width="0" height="0" style="position:absolute" aria-hidden="true">
  <filter id="lens" x="-10%" y="-10%" width="120%" height="120%"
          color-interpolation-filters="sRGB">
    <feImage href="data:image/png;base64,..." result="map"/>
    <feDisplacementMap in="SourceGraphic" in2="map" scale="24"
      xChannelSelector="R" yChannelSelector="G"/>
  </filter>
</svg>
```
```js
// set only after the filter is in the DOM and engine is Chromium
if (navigator.userAgentData?.brands?.some(b => /Chromium/.test(b.brand)))
  document.documentElement.dataset.liquidGlass = "1";
```
```css
html[data-liquid-glass] .glass--lens {
  backdrop-filter: blur(6px) url(#lens) saturate(1.6);
}
```
Never reference `url(#lens)` unconditionally. Chromium can flash transparent if the SVG is not in the DOM yet. [T]

Recommended ladder [T, adapted]:
1. Solid opaque surface (floor, also for reduced transparency).
2. Blur + saturate + gradients + rims (the main look, all browsers).
3. Optional lens on a few small, signature elements, Chromium, fine pointer, no reduced motion.

Our judgment: **skip tier 3 for a dense tool.** Displacement on text-bearing panels distorts content. Use it, if at all, on a small floating button or the command palette edge.

### 5.6 Performance

- Static blur over static page: cheap. Blur over scrolling content: re-filtered every frame. [T]
- Cost scales with blurred area and blur radius. Stacked "gradual blur" layers multiply it (20 layers was slow on mid-range phones). [T]
- Apple groups glass in a container for that reason. [A]
- SVG displacement in backdrop costs real GPU time. Rebuilding the map on resize is worse. [T]
- Rules for us:
  - Max ~6 simultaneous backdrop-filter elements on screen.
  - Never put `backdrop-filter` on scrolling list rows or diff lines.
  - Blur radius 12-24px. Avoid >30px.
  - Avoid animating blur radius. Animate opacity or transform.
  - Use `will-change: transform` only on animated glass.
  - Profile in Chrome DevTools (Layers, Paint flashing) with a 5k-line diff open. [ours]

### 5.7 Reference CSS/JS recreations

| Link | Note |
|---|---|
| https://dev.to/devyatov/liquid-glass-on-the-web-6-ways-to-build-it-with-css-and-svg-3m07 | Six approaches, support notes, Apple private property |
| https://dev.to/dimonb19a/liquid-glass-needs-a-ladder-394j | Fallback ladder, feature gating |
| https://kube.io/blog/liquid-glass-css-svg/ | Physics-based refraction, displacement map |
| https://blog.logrocket.com/how-create-liquid-glass-effects-css-and-svg/ | Tutorial |
| https://medium.com/ekino-france/liquid-glass-in-css-and-svg-839985fcb88d | Tutorial |
| https://codepen.io/devyatov/pen/XJpOMPm | Apple glass material with fallback |
| https://github.com/naughtyduk/liquidGL | Refraction library (WebGL). Landing-page oriented. |

---

## 6. Examples in dense / pro apps

| App | What to look at | Evidence |
|---|---|---|
| Finder (macOS 26) | Sidebar and toolbar translucent, toolbar buttons stay more opaque than the bar. Author finds depth helps. | [T] MacStories review p.2 |
| Safari (macOS 26) | Layering sets chrome apart from page. Pill tabs. | [T] MacStories |
| Reminders | Handles transparency well. Text faintly behind toolbar. | [T] MacStories |
| Music, Photos | **Counter-examples**: transparent controls over busy art are hard to read. | [T] MacStories |
| Xcode 26 | Updated chrome. No hands-on dense-layout review found. | [?] unverified |
| Mail (macOS 26) | No review found. | [?] unverified |
| Web apps | No notable dense developer web app with proper Liquid Glass found. Only demos, landing pages, libraries. | [T] search |

Screenshots (MacStories review, Sep 2025; open the review page for captions):
- https://www.macstories.net/stories/macos-26-tahoe-the-macstories-review/2/
- https://cdn.macstories.net/cleanshot-2025-09-03-at-13-24-14-2x-1756920310469.png
- https://cdn.macstories.net/cleanshot-2025-09-03-at-13-35-54-2x-1756920982278.png
- https://cdn.macstories.net/cleanshot-2025-09-03-at-13-49-01-2x-1756921798573.png
- Which image shows which app was not checked [?].

Apple material with images: HIG Materials, Adopting Liquid Glass, Newsroom (links in section 9).

Good pattern to copy: **Finder/Safari style** = more opaque control layer, content stays solid, buttons more opaque than the bar.

---

## 7. Pitfalls for a high-density tool

| Pitfall | Why it hurts | Fix |
|---|---|---|
| Glass on diff/code | Blur behind text, busy highlights, low contrast | Solid surfaces, no gradients, no blur in the content layer |
| Glass on glass | Muddy, expensive, Apple says avoid | One glass layer at a time. Popover over bar: popover gets a more opaque fill, bar loses blur while open [ours] |
| Too transparent | Diff colors bleed into toolbar text (NN/g "text on text") | Fill alpha floor 0.6 on text-bearing glass. Scroll-edge fade under sticky bars |
| Big radii eat space | Rounded corners, padding growth hurt density | Keep layout fixed. Only radii on chrome. Row radius small (6-8px) |
| Capsule groups waste width | Group padding adds width | Group icon buttons in one capsule. Do not add per-button capsules |
| Heavy shadows | Visual noise in lists | Shadows only on floating layers (popover, palette, dialog). Not on inline bars |
| Many accent tints | Apple: tint only primary actions | One tinted button per view. Selection stays neutral |
| Hover rim glow everywhere | Noise, repaint cost | Rim highlight only on press and focus-visible for small controls |
| Keyboard focus lost in glass | Soft rims hide focus rings | Keep a solid 2px accent focus ring, outside the rim |
| Blur on scroll | Jank on long diffs | Blur only on fixed/sticky bars. Test 5k-line diff |
| Dark mode muddiness | Glass over dark = dark mush, no separation | Brighter rim, darker edge hairline, slightly lighter fill than the page |
| Reduce-transparency users | Glass without a fallback is unreadable | Solid tokens, `prefers-*` media queries, in-app toggle |
| Chromium-only effects | Inconsistent look between browsers | Keep the main look in plain CSS. Lens is bonus only |
| Animated morph | Distracting, NN/g criticism | Short fade/scale only, respect reduced motion |

---

## 8. Styling brief (checklist for the designer)

All values are **starting points, [?] not yet tested in the app**. Tune with before/after screenshots in both themes.

### 8.1 Principles
- [ ] Glass = chrome. Solid = content. No exceptions for diff, code, chat text, inbox row text.
- [ ] Follow macOS 27 direction: more diffuse, darker edge, brighter rim, less see-through.
- [ ] One glass layer at a time. No glass on glass.
- [ ] Layout and density do not change. Only color, radius, border, shadow, blur.

### 8.2 Which elements get what

| Element | Treatment |
|---|---|
| App toolbar / title bar | Glass, regular, full width, soft edge fade below |
| Inbox filter / search bar | Glass capsule, inset from list edges |
| Inbox list container | Frosted panel (blur 16-20, alpha 0.7), flatter and low shadow. Rows solid |
| Inbox rows | Solid. Hover: neutral tint fill. Selected: accent tint fill (solid alpha), 8px radius |
| Diff file header (sticky) | Glass, hard scroll-edge style (strong separation) |
| Diff body, gutters, code | Solid. No blur, no gradient. Keep add/remove colors, with +/- glyphs |
| Chat panel container | Solid or very light frost |
| Chat messages | Solid bubbles. No glass |
| Chat composer | Glass capsule, floating, with scroll fade above it |
| Segmented control, tabs | Glass track, selected segment = brighter glass pill with rim |
| Icon buttons | Grouped in one capsule per group |
| Primary button | Tinted glass, accent. One per view |
| Secondary / destructive buttons | Neutral glass, destructive gets red label only |
| Popovers, menus, command palette | Glass, more opaque (alpha 0.78), large radius, strongest shadow |
| Dialogs / sheets | Glass, alpha 0.85, big radius, dim backdrop scrim |
| Toasts, tooltips | Glass, small radius |
| Scrollbars | Slim, solid-ish, neutral |
| Text inputs | Solid inset field with hairline. Focus = accent ring |
| Badges, status chips | Solid tinted fills, not glass |

### 8.3 Tokens

| Token | Light | Dark |
|---|---|---|
| `--surface-content` | `#FFFFFF` | `#1C1C1E` |
| `--surface-content-alt` | `#F5F5F7` | `#232326` |
| `--surface-app-bg` | `#ECECF0` | `#101012` |
| `--glass-fill` | `rgb(255 255 255 / .62)` | `rgb(44 44 48 / .62)` |
| `--glass-fill-strong` (popover, dialog) | `rgb(255 255 255 / .80)` | `rgb(40 40 44 / .82)` |
| `--glass-solid` (fallback) | `#F6F6F8` | `#2A2A2E` |
| `--glass-blur` | `20px` | `24px` |
| `--glass-saturate` | `1.8` | `1.6` |
| `--rim-hi` (top/left inset) | `rgb(255 255 255 / .85)` | `rgb(255 255 255 / .28)` |
| `--rim-lo` (bottom/right inset) | `rgb(255 255 255 / .25)` | `rgb(255 255 255 / .06)` |
| `--edge-hairline` | `rgb(0 0 0 / .10)` | `rgb(0 0 0 / .50)` |
| `--gloss-top` | `rgb(255 255 255 / .30)` to 0 | `rgb(255 255 255 / .10)` to 0 |
| `--shadow-bar` | `0 1px 3px rgb(0 0 0 / .08)` | `0 1px 3px rgb(0 0 0 / .4)` |
| `--shadow-float` | `0 8px 28px rgb(0 0 0 / .14), 0 1px 3px rgb(0 0 0 / .10)` | `0 10px 32px rgb(0 0 0 / .5), 0 1px 3px rgb(0 0 0 / .5)` |
| `--text-primary` | `#1D1D1F` | `#F5F5F7` |
| `--text-secondary` | `rgb(60 60 67 / .72)` | `rgb(235 235 245 / .68)` |
| `--accent` | `#0A84FF` or Apple light blue `#0088FF` [A] | `#0A84FF` / `#0091FF` [A] |
| `--accent-glass-fill` | accent at .85 alpha + gloss | accent at .80 alpha + gloss |
| `--accent-on` | `#FFFFFF` | `#FFFFFF` |
| `--focus-ring` | `2px solid var(--accent)`, offset 2px | same |

Check: text on every glass token must pass 4.5:1 over both pure white and pure black backdrops. [ours]

### 8.4 Radii (concentric)

| Element | Radius |
|---|---|
| Window / main container | 14-16px (macOS 27 is tighter than Tahoe) |
| Floating bar, panel | 14px |
| Popover, menu | 12px |
| Dialog / sheet | 18-20px |
| Button, input | 8-10px, capsule (999px) for toolbar groups and segmented |
| Row highlight | 6-8px |
| Chip | 999px |
Rule: inner radius = outer radius minus padding.

### 8.5 Rim and shadow rules
- Light: bright top/left rim, faint bottom/right rim, 1px hairline outside.
- Dark: dimmer rim, **darker** hairline (macOS 27 "darkened edge"), stronger shadow.
- Only floating layers get big shadows. Inline bars get a hairline plus a faint shadow.
- Press state: rim brightens and fill lightens 6%. No bounce.

### 8.6 Tint rules
- Accent only on primary action, selected tab pill, focus ring, key status.
- Selection in lists: accent at 14-18% alpha solid fill, not glass.
- Provide light, dark and increased-contrast values for every accent.

### 8.7 Accessibility and fallbacks
- [ ] `prefers-reduced-transparency` and an in-app "Reduce glass" toggle: swap to `--glass-solid`, no blur.
- [ ] `prefers-contrast: more`: solid fill, 1.5px visible border, black or white labels.
- [ ] `prefers-reduced-motion`: no morph, no animated highlight.
- [ ] No `backdrop-filter` support: solid fill.
- [ ] Optional lens: Chromium only, off by default, off on reduced motion.
- [ ] Focus ring is never inside the rim.

### 8.8 Performance budget
- [ ] 6 or fewer backdrop-filter elements visible.
- [ ] No backdrop-filter in virtualized rows.
- [ ] Blur 12-24px.
- [ ] Test with a long diff and the chat open, in Chrome, Firefox, Safari.

### 8.9 Review process
- [ ] Before/after screenshot, light and dark, side by side, for: inbox, diff, chat, command palette, dialog.
- [ ] Test over worst-case backdrops: white add-line, red remove-line, dark code.
- [ ] Test with Reduce Transparency and Increase Contrast on.

---

## 9. Sources

Apple (primary) [A]
- HIG Materials: https://developer.apple.com/design/human-interface-guidelines/materials
- HIG Color (Liquid Glass color): https://developer.apple.com/design/human-interface-guidelines/color
- Adopting Liquid Glass: https://developer.apple.com/documentation/technologyoverviews/adopting-liquid-glass
- Liquid Glass overview: https://developer.apple.com/documentation/technologyoverviews/liquid-glass
- WWDC25 219, Meet Liquid Glass: https://developer.apple.com/videos/play/wwdc2025/219/
- WWDC25 356, Get to know the new design system: https://developer.apple.com/videos/play/wwdc2025/356/
- Newsroom, new software design (Jun 2025): https://www.apple.com/newsroom/2025/06/apple-introduces-a-delightful-and-elegant-new-software-design/

Third party [T]
- NN/g critique (Oct 2025): https://www.nngroup.com/articles/liquid-glass/
- MacStories, macOS 26 review: https://www.macstories.net/stories/macos-26-tahoe-the-macstories-review/2/
- Eclectic Light, 26.1 appearance: https://eclecticlight.co/2025/11/05/appearance-revisited-get-tahoe-26-1-looking-in-better-shape/
- Six Colors, 26.1: https://sixcolors.com/post/2025/11/soaping-up-liquid-glass-less-transparency-more-contrast/
- MacRumors, macOS 26.1: https://www.macrumors.com/2025/11/03/apple-releases-macos-tahoe-26-1/
- MacRumors, macOS 27 Liquid Glass: https://macrumors.com/2026/06/09/macos-golden-gate-liquid-glass/
- MacRumors, iOS 27 changes: https://www.macrumors.com/2026/06/10/how-liquid-glass-is-changing-in-ios-27/
- TweakTown, slider: https://www.tweaktown.com/news/112090/apple-is-adding-a-liquid-glass-slider-in-ios-27-after-a-year-of-user-complaints-about-readability/index.html
- OSXDaily, Reduce Transparency in 26.1: https://osxdaily.com/2025/11/04/reduce-transparency-does-not-work-in-macos-tahoe-26-1/
- WebKit bug, glass vs a11y / backdrop-filter: https://bugs.webkit.org/show_bug.cgi?id=313914
- Mozilla Connect, SVG in backdrop-filter: https://connect.mozilla.org/t5/ideas/support-svg-filters-in-backdrop-filter-for-advanced-glass/idc-p/98505
- Apple private CSS glass property write-up: https://hn.jakechampion.name/reader/https://alastair.is/apple-has-a-private-css-property-to-add-liquid-glass-effects-to-web-content/
- CSS recreations: see section 5.7

## 10. Unverified / open items

- Xcode 26 and Mail on macOS 26: no hands-on source or screenshot found. Do not cite as good examples yet.
- macOS 27 slider range and whether it was shown at WWDC26: sources conflict.
- Exact browser support of `prefers-reduced-transparency`, unprefixed `backdrop-filter` in Safari, `mask-composite`: check MDN/caniuse before shipping.
- Which MacStories image shows which app: not checked.
- All CSS values in sections 5 and 8: our starting points, not Apple numbers. Apple publishes no CSS or pixel values for glass.
- Dark-mode behaviour on the web (rim stronger, fill lighter): inferred from recreations and Apple's description, not measured.
- WebKit bug 313914 content was only seen via search summary.
