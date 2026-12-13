import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";
import { queryKeys, useThemes } from "../../api/hooks";
import { builtinThemes, themeHref, useTheme, type Mode } from "../../theme/switch";

const MODES: ReadonlyArray<{ mode: Mode; label: string }> = [
  { mode: "light", label: "Light" },
  { mode: "dark", label: "Dark" },
  { mode: "system", label: "System" },
];

/**
 * A small live preview: the app's own stylesheets plus the theme's file, in a frame of its own,
 * so every card shows its theme in its mode without touching the page you are on.
 */
function previewDoc(href: string, mode: Mode): string {
  const sheets = Array.from(document.head.querySelectorAll('link[rel="stylesheet"], style'))
    .filter((el) => el.id !== "prr-theme")
    // The sandboxed frame has an opaque origin: a `crossorigin` stylesheet would need CORS headers and fail.
    .map((el) => el.outerHTML.replace(/\scrossorigin(="[^"]*")?/g, ""))
    .join("");
  const attr = mode === "system" ? "" : ` data-theme="${mode}"`;
  const abs = new URL(href, document.baseURI).href;
  return `<!doctype html><html${attr}><head><meta charset="utf-8">${sheets}<link rel="stylesheet" href="${abs}"></head>
<body data-prr="app.body"><div data-prr="app.backdrop" aria-hidden="true"></div>
<div class="app" data-prr="app.shell" data-screen="inbox">
<header class="topbar" data-prr="app.topbar"><span data-prr="app.topbar.lights" data-ui="lights" aria-hidden="true"></span><span data-prr="app.topbar.decoration" aria-hidden="true"></span><div class="brand" data-prr="app.topbar.brand"><i data-prr="app.topbar.brand.mark"></i><span data-prr="app.topbar.brand.name">prr</span></div>
<nav class="nav" data-prr="app.topbar.nav"><a data-ui="nav-item" data-current data-prr="app.topbar.nav.item">Inbox</a><a data-ui="nav-item" data-prr="app.topbar.nav.item">Bulk</a><a data-ui="nav-item" data-prr="app.topbar.nav.item">AI jobs</a><a data-ui="nav-item" data-prr="app.topbar.nav.item">Settings</a></nav>
<div class="spacer" data-prr="app.topbar.spacer"></div><div class="status" data-prr="app.topbar.status"><span data-prr="app.topbar.status.github-rate"><i class="dot" data-ui="dot" data-prr="app.topbar.status.github-rate.dot"></i>GH 4,820 left</span><span class="chip ai" data-ui="chip" data-tone="ai" data-prr="app.topbar.status.ai-jobs">AI jobs</span><span class="chip filter" data-ui="chip" data-tone="filter" data-prr="app.topbar.status.theme-toggle">Theme</span></div></header>
<div class="main" data-prr="app.main"><aside class="side" data-prr="app.sidebar">${PREVIEW_SIDE}</aside>
<div class="content" data-prr="inbox.content"><section class="center" data-prr="inbox.center">
<div class="toolbar" data-prr="inbox.toolbar"><span class="chip filter" data-ui="chip" data-tone="filter" data-prr="inbox.toolbar.filter">Repo ▾</span><span class="chip filter" data-ui="chip" data-tone="filter" data-prr="inbox.toolbar.filter">CI ▾</span><span class="chip acc" data-ui="chip" data-tone="accent" data-prr="inbox.toolbar.filter">Author: alice ▾</span><span class="spacer" data-prr="inbox.toolbar.spacer"></span><span class="chip outline" data-ui="chip" data-tone="outline" data-prr="inbox.toolbar.sort-value">Risk + age ▾</span></div>
<div class="list" data-ui="scroll" data-prr="inbox.list"><div class="colh" data-prr="inbox.list.header"><span></span><span></span><span>Pull request</span><span>Author</span><span>Size</span><span>Risk</span><span>CI</span><span>AI review · me</span><span style="text-align:right">Age</span><span></span></div>${PREVIEW_ROWS}</div>
<div class="card" data-ui="card" style="margin:8px 6px;padding:8px 10px;display:flex;gap:6px;justify-content:flex-end" data-prr="inbox.bulkbar"><button class="btn sm" data-ui="button" data-size="sm" data-prr="inbox.bulkbar.action">Snooze</button><button class="btn sm" data-ui="button" data-size="sm" data-prr="inbox.bulkbar.action">Done</button><button class="btn sm primary" data-ui="button" data-variant="primary" data-size="sm" data-prr="inbox.bulkbar.action">Approve…</button></div>
</section></div></div></div></body></html>`;
}

/** Fake inbox content for the theme frames: enough surfaces, chips and an accent row to read a theme at a glance. */
const PREVIEW_SIDE = [
  ["Review requested", "23", true],
  ["Changes since my review", "4", false],
  ["Mine", "6", false],
  ["Watched", "122", false],
  ["Snoozed", "9", false],
]
  .map(
    ([label, n, cur]) =>
      `<a data-ui="nav-item" data-kind="view"${cur ? " data-current" : ""} data-prr="app.sidebar.item"><span data-prr="app.sidebar.item.label">${label}</span> <span class="n" data-prr="app.sidebar.item.count">${n}</span></a>`,
  )
  .join("");

const PREVIEW_ROWS = [0, 1, 2]
  .flatMap((round) =>
    (
  [
    ["acme/api #4412", "Rework session refresh and token rotation", "MV", "m.vries", "+412", "−187", "high", "High", "pass", "✓", "3 findings", "3 d", true],
    ["payco/billing #902", "Add proration to plan downgrade", "JK", "j.kuiper", "+244", "−61", "high", "High", "run", "●", "2 findings", "1 d", false],
    ["acme/infra #318", "Open port 5432 on staging", "SA", "s.amrani", "+9", "−2", "med", "Med", "pass", "✓", "1 finding", "5 h", false],
    ["acme/web #2290", "Checkout: split address form", "LD", "l.dekker", "+301", "−144", "low", "Low", "fail", "✕", "3 findings", "2 d", false],
    ["acme/docs #77", "Fix broken links in the guide", "NB", "n.bos", "+12", "−12", "low", "Low", "pass", "✓", "no findings", "4 d", false],
    ["acme/web #2288", "Bump reviewdog to v0.20", "RB", "renovate", "+8", "−8", "low", "Low", "pass", "✓", "no findings", "6 d", false],
  ] as const
).map((r) => [...r, round] as const),
  )
  .map(
  ([repo, title, ini, who, add, del, tone, risk, ci, glyph, ai, age, first, round]) => {
    const cur = first && round === 0;
    return `<div class="row${cur ? " cur" : ""}"${cur ? " data-current" : ""} data-ci="${ci}" data-prr="inbox.list.row"><span class="cb" data-ui="checkbox"></span><span class="forge gh" data-ui="forge" data-forge="gh">GH</span><div class="title"><span class="ttl"><span class="repo">${repo}</span><b>${title}</b></span></div><div class="who"><span class="avatar" data-ui="avatar">${ini}</span><span>${who}</span></div><div class="sz"><span class="add" data-ui="stat-add">${add}</span> <span class="del" data-ui="stat-del">${del}</span></div><span class="chip ${tone}" data-ui="chip" data-tone="${tone}">${risk}</span><span class="ci ${ci}" data-ui="ci" data-ci="${ci}">${glyph}</span><div><span class="chip ai" data-ui="chip" data-tone="ai">${ai}</span></div><span class="age">${age}</span><span class="age mini">💬 2</span></div>`;
  },
  )
  .join("");

/**
 * Sandbox of the preview frames: `allow-same-origin` and NOTHING else (never `allow-scripts`).
 * Verified cause (Firefox 159, decision 214): with `sandbox=""` the srcdoc frame has an opaque origin, and
 * Firefox then sends `Origin: null` on its plain stylesheet requests. The server's Origin guard
 * (crates/server/src/security.rs, `origin_ok`) answers 403 to anything but the app's own origin, so the app
 * CSS and every theme file failed ("NS_ERROR_CORRUPTED_CONTENT") and all previews showed unstyled text.
 * Chromium sends no Origin on such requests, which is why it looked fine there. The opaque origin also drops
 * the SameSite=Strict session cookie (`/themes/user/*` would 403) and breaks CORS-mode loads (fonts).
 * Keeping the page's origin makes them ordinary same-origin requests. Without scripts the frame cannot run
 * anything, and its content is generated here from our own markup and CSS.
 */
const PREVIEW_SANDBOX = "allow-same-origin";

/** Larger preview in a native modal dialog (Escape closes it, focus stays inside). */
function ThemeDialog(props: { name: string; doc: string; active: boolean; onUse: () => void; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = ref.current;
    if (d && !d.open) {
      if (typeof d.showModal === "function") d.showModal();
      else d.setAttribute("open", "");
    }
  }, []);
  const p = "settings.appearance.themes.dialog";
  return (
    <dialog
      ref={ref}
      className="pvbig"
      data-ui="dialog"
      aria-label={`${props.name} preview`}
      onClose={props.onClose}
      onClick={(e) => {
        if (e.target === ref.current) props.onClose();
      }}
      data-prr={p}
    >
      <div className="pvh" data-prr={`${p}.header`}>
        <span data-prr={`${p}.name`}>{props.name}</span>
        <span className="spacer" data-prr={`${p}.spacer`} />
        {props.active ? (
          <span className="chip info" data-ui="chip" data-tone="info" data-prr={`${p}.active`}>In use</span>
        ) : (
          <button type="button" className="btn sm primary" data-ui="button" data-variant="primary" data-size="sm" onClick={props.onUse} data-prr={`${p}.use`}>Use this theme</button>
        )}
        <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={props.onClose} data-prr={`${p}.close`}>Close</button>
      </div>
      <iframe title={`${props.name} large preview`} sandbox={PREVIEW_SANDBOX} srcDoc={props.doc} data-prr={`${p}.frame`} />
    </dialog>
  );
}

export function AppearanceTab() {
  const themes = useThemes();
  const theme = useTheme();
  const qc = useQueryClient();
  const list = useMemo(
    () => themes.data?.themes ?? builtinThemes.map((t) => ({ ...t, builtin: true })),
    [themes.data],
  );
  const folder = themes.data?.userFolder ?? "";
  const [big, setBig] = useState<string | null>(null);
  const bigTheme = big ? list.find((t) => t.id === big) : undefined;

  return (
    <>
      <div className="card wide" data-ui="card" data-prr="settings.appearance.themes">
        <div className="ch" data-ui="card-header" data-prr="settings.appearance.themes.header">
          <h2 data-prr="settings.appearance.themes.header.title">Theme</h2>
          <span className="chip" data-ui="chip" data-prr="settings.appearance.themes.header.count">{list.length}</span>
          <span className="spacer" data-prr="settings.appearance.themes.header.spacer" />
          <span data-text="secondary" style={{ fontSize: 12 }} data-prr="settings.appearance.themes.header.hint">Each theme remembers its own light, dark or system mode.</span>
        </div>
        <div className="cb" data-prr="settings.appearance.themes.body">
          <div className="themes" data-ui="scroll" data-prr="settings.appearance.themes.grid">
            {list.map((t) => {
              const active = t.id === theme.theme;
              const mode: Mode = theme.modes[t.id] ?? "system";
              const p = "settings.appearance.themes.item";
              return (
                <div key={t.id} className="tc" data-ui="theme-card" data-selected={active ? "" : undefined} data-theme-id={t.id} data-prr={p}>
                  <div
                    className="pv"
                    data-ui="theme-swatch"
                    role="button"
                    tabIndex={0}
                    aria-label={`Enlarge ${t.name} preview`}
                    onClick={() => setBig(t.id)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        setBig(t.id);
                      }
                    }}
                    data-prr={`${p}.preview`}
                  >
                    <iframe
                      title={`${t.name} preview`}
                      tabIndex={-1}
                      sandbox={PREVIEW_SANDBOX}
                      srcDoc={previewDoc(themeHref(t.id), mode)}
                      data-prr={`${p}.preview.frame`}
                    />
                  </div>
                  <div className="nm" data-prr={`${p}.title`}>
                    <span data-prr={`${p}.name`}>{t.name}</span>
                    <span className="spacer" data-prr={`${p}.spacer`} />
                    <span className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${p}.source`}>{t.builtin ? "Built-in" : "Yours"}</span>
                  </div>
                  <div className="row2" data-prr={`${p}.controls`}>
                    <div className="seg" role="radiogroup" aria-label={`${t.name} mode`} data-ui="segmented" data-prr={`${p}.mode`}>
                      {MODES.map((m) => (
                        <span
                          key={m.mode}
                          role="radio"
                          aria-checked={m.mode === mode}
                          tabIndex={0}
                          className={m.mode === mode ? "on" : undefined}
                          data-selected={m.mode === mode ? "" : undefined}
                          data-ui="segment"
                          onClick={() => theme.setModeFor(t.id, m.mode)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter" || e.key === " ") {
                              e.preventDefault();
                              theme.setModeFor(t.id, m.mode);
                            }
                          }}
                          data-prr={`${p}.mode.option`}
                        >
                          {m.label}
                        </span>
                      ))}
                    </div>
                    <span className="spacer" data-prr={`${p}.spacer`} />
                    {active ? (
                      <span className="chip info" data-ui="chip" data-tone="info" data-prr={`${p}.active`}>In use</span>
                    ) : (
                      <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => theme.setTheme(t.id)} data-prr={`${p}.use`}>Use</button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      </div>

      {bigTheme && (
        <ThemeDialog
          name={bigTheme.name}
          doc={previewDoc(themeHref(bigTheme.id), theme.modes[bigTheme.id] ?? "system")}
          active={bigTheme.id === theme.theme}
          onUse={() => {
            theme.setTheme(bigTheme.id);
            setBig(null);
          }}
          onClose={() => setBig(null)}
        />
      )}

      <div className="card" data-ui="card" data-prr="settings.appearance.folder">
        <div className="ch" data-ui="card-header" data-prr="settings.appearance.folder.header">
          <h2 data-prr="settings.appearance.folder.header.title">Your themes folder</h2>
        </div>
        <div className="cb" data-prr="settings.appearance.folder.body">
          <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr="settings.appearance.folder.help">
            Drop a <span className="mono" data-prr="settings.appearance.folder.help.code">.css</span> file in this folder and it becomes a theme. The name is the file name.
          </div>
          <div className="path" data-ui="field" data-prr="settings.appearance.folder.path">{folder}</div>
          <div style={{ display: "flex", gap: 6 }} data-prr="settings.appearance.folder.actions">
            {/* Inert for now (decision 85): the server has no route that opens a folder. */}
            <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled data-disabled="" aria-disabled="true" data-prr="settings.appearance.folder.actions.open">Open folder</button>
            <button type="button" className="btn sm soft" data-ui="button" data-variant="soft" data-size="sm" onClick={() => void qc.invalidateQueries({ queryKey: queryKeys.themes })} data-prr="settings.appearance.folder.actions.reload">Reload themes</button>
          </div>
        </div>
      </div>

      <div className="card" data-ui="card" data-prr="settings.appearance.guide">
        <div className="ch" data-ui="card-header" data-prr="settings.appearance.guide.header">
          <h2 data-prr="settings.appearance.guide.header.title">Make your own</h2>
        </div>
        <div className="cb" data-prr="settings.appearance.guide.body">
          <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr="settings.appearance.guide.help">
            Colours, surfaces, radii, shadows and fonts only. Layout never changes. The guide <span className="mono" data-prr="settings.appearance.guide.help.code">docs/designs/THEMING.md</span> lists every token and hook, so an AI assistant can write a theme for you in one go.
          </div>
          {/* Inert link (decision 85): the guide file is not served by prr. */}
          <div data-prr="settings.appearance.guide.links">
            <a href="#" data-ui="link" aria-disabled="true" onClick={(e) => e.preventDefault()} data-prr="settings.appearance.guide.link">Open THEMING.md ↗</a>
          </div>
        </div>
      </div>
    </>
  );
}
